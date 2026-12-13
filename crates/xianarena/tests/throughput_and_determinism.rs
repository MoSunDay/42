use game_core::{BattleEngine, replay_and_verify};
use game_data::GameData;
use shared_proto::BattleSide;
use xianarena::arena::{
    build_match_init, run_batch_10v10, run_headless_10v10_match, run_single_10v10_match,
    ArenaMatchConfig,
};
use xianarena::bench::{build_bench_configs, run_throughput_bench, BenchConfig};
use xianarena::loadout::{GearTierPreset, TeamCompPreset};
use xianarena::opponents::{ArenaController, PolicySpec};

#[test]
fn resolve_turn_fast_and_headless_match_full_resolve_and_sha256_replay_bit_identically() {
    let data = GameData::load_embedded().unwrap();
    let comps = [
        TeamCompPreset::FlexLingxu,
        TeamCompPreset::FlexTianjian,
        TeamCompPreset::FlexXuanlei,
        TeamCompPreset::FlexJishi,
    ];

    for i in 0..8usize {
        let mut cfg = ArenaMatchConfig::guild_war(
            i as u64 + 1,
            2026_4100 + i as u64 * 131,
            comps[i % 4].build_team_specs(GearTierPreset::SafeLv6),
            comps[(i + 1) % 4].build_team_specs(GearTierPreset::SafeLv6),
        );
        cfg.max_turns = 20;

        // 1. Full recorded + SHA-256 verified match (uses `BattleRecorder::resolve_turn`)
        let mut full_cfg = cfg.clone();
        full_cfg.record_replay = true;
        full_cfg.verify_replay = true;
        let full = run_single_10v10_match(&data, &full_cfg).unwrap();
        let replay = full.replay.as_ref().unwrap();
        let verified = replay_and_verify(replay, &data).unwrap();
        assert_eq!(verified.final_digest, replay.final_digest);

        // 2. Non-recorded arena match (uses `resolve_turn_headless` + `observe_events`)
        let fast = run_single_10v10_match(&data, &cfg).unwrap();
        assert_eq!(full.telemetry.turns, fast.telemetry.turns);
        assert_eq!(full.telemetry.winner, fast.telemetry.winner);
        assert_eq!(
            full.telemetry.team_a.total_damage_dealt,
            fast.telemetry.team_a.total_damage_dealt
        );
        assert_eq!(
            full.telemetry.team_b.total_damage_dealt,
            fast.telemetry.team_b.total_damage_dealt
        );
        assert_eq!(full.telemetry.hero_skill_casts, fast.telemetry.hero_skill_casts);
        assert_eq!(full.telemetry.pet_skill_casts, fast.telemetry.pet_skill_casts);
        assert_eq!(full.telemetry.artifact_casts, fast.telemetry.artifact_casts);
        assert_eq!(full.telemetry.medicine_uses, fast.telemetry.medicine_uses);

        // 3. Direct engine parity: `resolve_turn` vs `resolve_turn_fast` vs `resolve_turn_headless`
        let (init, _, _) = build_match_init(&data, &cfg).unwrap();
        let mut eng_full = BattleEngine::new(init.clone(), &data).unwrap();
        let mut eng_fast = BattleEngine::new(init.clone(), &data).unwrap();
        let mut eng_head = BattleEngine::new(init, &data).unwrap();

        let mut ca1 = ArenaController::new(PolicySpec::UtilityGuildWar, BattleSide::TeamA, cfg.seed);
        let mut cb1 = ArenaController::new(PolicySpec::UtilityGuildWar, BattleSide::TeamB, cfg.seed ^ 7);
        let mut scratch = Vec::with_capacity(64);

        for _ in 0..10 {
            if eng_full.is_finished() {
                break;
            }
            let cmds_a = ca1.decide_turn(&eng_full, &data);
            let cmds_b = cb1.decide_turn(&eng_full, &data);
            for (u, cmd) in cmds_a.iter().chain(cmds_b.iter()) {
                let _ = eng_full.submit_command(*u, cmd.clone());
                let _ = eng_fast.submit_command(*u, cmd.clone());
                let _ = eng_head.submit_command(*u, cmd.clone());
            }
            let r_full = eng_full.resolve_turn(&data).unwrap();
            let r_fast = eng_fast.resolve_turn_fast(&data).unwrap();
            let r_head = eng_head.resolve_turn_headless(&data, &mut scratch).unwrap();

            assert_eq!(r_full.turn, r_fast.turn);
            assert_eq!(r_full.turn, r_head.turn);
            assert_eq!(r_full.winner, r_fast.winner);
            assert_eq!(r_full.winner, r_head.winner);
            assert_eq!(r_full.events, r_fast.events);
            assert_eq!(r_full.events, scratch);
            assert_eq!(eng_full.snapshot(), eng_fast.snapshot());
            assert_eq!(eng_full.snapshot(), eng_head.snapshot());
        }

        // 4. Headless rollout matches full match winner and turn count
        let (headless_out, _) = run_headless_10v10_match(&data, &cfg).unwrap();
        assert_eq!(headless_out.turns, full.telemetry.turns);
        assert_eq!(headless_out.winner, full.telemetry.winner);
    }
}

#[test]
fn single_thread_and_multi_thread_batch_execution_are_bit_identical() {
    let data = GameData::load_embedded().unwrap();
    let cfg = BenchConfig {
        battles: 16,
        threads: 1,
        max_turns: 24,
        tier: GearTierPreset::SafeLv6,
        seed: 2026_4200,
        headless: false,
        clone_samples: 50,
        determinism_checks: 2,
    };
    let configs = build_bench_configs(&cfg);

    let p1 = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let p4 = rayon::ThreadPoolBuilder::new().num_threads(4).build().unwrap();

    let (rep1, tel1) = p1.install(|| run_batch_10v10(&data, &configs).unwrap());
    let (rep4, tel4) = p4.install(|| run_batch_10v10(&data, &configs).unwrap());

    assert_eq!(
        serde_json::to_string(&rep1).unwrap(),
        serde_json::to_string(&rep4).unwrap(),
        "single-thread and 4-thread batch reports must be 100% identical"
    );
    assert_eq!(
        serde_json::to_string(&tel1).unwrap(),
        serde_json::to_string(&tel4).unwrap(),
        "per-battle telemetry order and contents must be 100% identical across thread counts"
    );
}

#[test]
fn bench_harness_validates_metrics_and_determinism_gate() {
    let data = GameData::load_embedded().unwrap();
    let cfg = BenchConfig {
        battles: 12,
        threads: 4,
        max_turns: 24,
        tier: GearTierPreset::SafeLv6,
        seed: 2026_4300,
        headless: true,
        clone_samples: 200,
        determinism_checks: 3,
    };
    let rep = run_throughput_bench(&data, &cfg).expect("bench must pass determinism gate");
    assert_eq!(rep.battles, 12);
    assert_eq!(rep.determinism_checks_passed, 3);
    assert!(rep.battles_per_sec > 0.0);
    assert!(rep.turns_per_sec > 0.0);
    assert!(rep.engine_clones_per_sec > 0.0);
    assert!(rep.turn_latency_us_p99 >= rep.turn_latency_us_p50);
}
