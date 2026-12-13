use std::fs;
use std::path::{Path, PathBuf};

use game_core::battle::{BattleEngine, BattleInitState};
use game_core::{generate_pet, ArtifactInstance, ArtifactLoadout, BattlePetEntry, DeterministicRng};
use game_data::{GameData, Grade};
use shared_proto::{BattleContext, BattleSide, UnitRef};
use xianarena::dataset::ingest::ShardFormat;
use xianarena::loadout::{build_hero_loadout, GearTierPreset, TeamCompPreset};
use xianarena::search::{
    evaluate_neural_mcts_scaling_curve, reanalyze_trajectories_with_neural_mcts,
    NeuralGuidanceContext, NeuralIsMctsConfig, NeuralIsMctsSolver, NeuralReanalyzeConfig,
    NeuralSmMctsConfig, NeuralSmMctsSolver, OpponentBeliefTracker,
};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn build_mirror_engine(data: &GameData, seed: u64, alt_enemy_hidden: bool) -> BattleEngine {
    let specs_a = TeamCompPreset::FlexLingxu.build_team_specs(GearTierPreset::PotentialLv8);
    let specs_b = TeamCompPreset::FlexTianjian.build_team_specs(GearTierPreset::PotentialLv8);
    let mut units = Vec::with_capacity(10);
    for (slot, spec) in specs_a.iter().enumerate() {
        units.push(
            build_hero_loadout(data, BattleSide::TeamA, slot as u8, spec, seed + slot as u64)
                .expect("hero A")
                .unit_init,
        );
    }
    for (slot, spec) in specs_b.iter().enumerate() {
        let mut init = build_hero_loadout(
            data,
            BattleSide::TeamB,
            slot as u8,
            spec,
            seed + 100 + slot as u64,
        )
        .expect("hero B")
        .unit_init;
        if alt_enemy_hidden && slot == 0 {
            // Mutate ONLY hidden opponent artifacts & hidden bench pet slots (slots 1..4).
            // Public front-row hero + starter pet remain 100% identical!
            let mut art = ArtifactLoadout::new();
            let inst = ArtifactInstance {
                item_id: 99991,
                artifact_id: "art_guixu_gourd".to_string(),
                grade: Grade::Jia,
                charges: 3,
                max_charges: 3,
                equipped_slot: Some(0),
            };
            let _ = art.equip(data, inst, 0);
            init.artifacts = art;

            let mut prng = DeterministicRng::new(seed ^ 0xDEAD_BEEF);
            for entry in init.pet_roster.iter_mut().skip(1) {
                if let Ok(p) = generate_pet(data, 77770 + entry.loadout_slot as u64, "pet_moyu_golem", Grade::Jia, &mut prng) {
                    *entry = BattlePetEntry::new(entry.loadout_slot, p);
                }
            }
        }
        units.push(init);
    }
    let init = BattleInitState::new(
        24_001,
        BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M08".into(),
        },
        seed,
        units,
    );
    BattleEngine::new(init, data).expect("engine")
}

#[test]
fn neural_is_mcts_has_strict_zero_hidden_state_leakage_and_valid_pv() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let model_path = workspace_root().join("data/models/league_psro_v1/main_agent_fp32.xamodel");
    assert!(model_path.exists(), "missing PSRO champion model");
    let guidance = NeuralGuidanceContext::from_model_path(&model_path, &data).expect("guidance");

    // 1. Verify NeuralSmMctsSolver emits valid legal commands, normalized π_MCTS, and PV
    let eng_a = build_mirror_engine(&data, 2026_2401, false);
    let mut sm_cfg = NeuralSmMctsConfig::light_realtime(2026_2402);
    sm_cfg.max_iterations = if cfg!(debug_assertions) { 14 } else { 48 };
    sm_cfg.max_duration_ms = 5_000;
    let sm_res = NeuralSmMctsSolver::search(&eng_a, &data, &guidance, BattleSide::TeamA, &sm_cfg);
    assert!(sm_res.iterations_completed >= 10);
    assert!(!sm_res.chosen_commands.is_empty());
    assert!(!sm_res.principal_variation.is_empty());
    let pi_sum: f32 = sm_res.root_actions.iter().map(|a| a.policy_prob).sum();
    assert!((pi_sum - 1.0).abs() < 1e-2, "π_MCTS must sum to 1, got {pi_sum}");
    assert!(
        (0.0..=1.0).contains(&sm_res.root_value),
        "root_value must be in [0,1]"
    );

    // 2. Verify NeuralIsMctsSolver has STRICT ZERO hidden-state leakage when opponent hidden
    //    artifacts & unrevealed bench pets change!
    let eng_b = build_mirror_engine(&data, 2026_2401, true);
    let mut belief_a = OpponentBeliefTracker::new(BattleSide::TeamA);
    belief_a.init_from_public_board(&eng_a);
    let mut belief_b = OpponentBeliefTracker::new(BattleSide::TeamA);
    belief_b.init_from_public_board(&eng_b);

    let mut is_cfg = NeuralIsMctsConfig::fast_fog(2026_2403);
    is_cfg.num_worlds = 2;
    is_cfg.parallel_worlds = false;
    is_cfg.per_world_mcts.max_iterations = 10;
    is_cfg.per_world_mcts.max_duration_ms = 5_000;

    let res_a =
        NeuralIsMctsSolver::search(&eng_a, &data, &guidance, BattleSide::TeamA, &belief_a, &is_cfg);
    let res_b =
        NeuralIsMctsSolver::search(&eng_b, &data, &guidance, BattleSide::TeamA, &belief_b, &is_cfg);

    assert_eq!(
        res_a.chosen_commands, res_b.chosen_commands,
        "NeuralIsMctsSolver MUST produce bit-identical commands when only hidden opponent state changes!"
    );
    assert!(
        (res_a.expected_value - res_b.expected_value).abs() < 1e-5,
        "expected_value must be strictly invariant to hidden opponent state"
    );
    for (u, _) in &res_a.chosen_commands {
        assert_eq!(u.side, BattleSide::TeamA);
        assert!(u.slot < 10);
    }
    let _ = UnitRef {
        side: BattleSide::TeamA,
        slot: 0,
    };
}

#[test]
fn neural_mcts_scaling_curve_archive_and_muzero_reanalyze_pass() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let root = workspace_root();
    let model_path = root.join("data/models/league_psro_v1/main_agent_fp32.xamodel");
    let scaling_json = root.join("benchmarks/neural_mcts/scaling_curve_report.json");
    let scaling_md = root.join("benchmarks/neural_mcts/scaling_curve_report.md");

    assert!(scaling_json.exists(), "missing scaling_curve_report.json");
    assert!(scaling_md.exists(), "missing scaling_curve_report.md");

    // 1. Verify archived release 3-tier Time-Strength Scaling Curve & 60-Puzzle Optimal-Play record
    let rep: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&scaling_json).expect("read scaling json"))
            .expect("parse scaling json");
    let tiers = rep["tiers"].as_array().expect("tiers array");
    let find_tier = |id: &str| {
        tiers
            .iter()
            .find(|t| t["tier_id"].as_str() == Some(id))
            .unwrap_or_else(|| panic!("missing tier {id}"))
    };
    let t_direct = find_tier("pure_neural_direct");
    let t_heur = find_tier("heuristic_sm_mcts");
    let t_light = find_tier("neural_mcts_light");
    let t_deep = find_tier("neural_mcts_deep");

    let elo_direct = t_direct["relative_elo"].as_f64().unwrap();
    let elo_heur = t_heur["relative_elo"].as_f64().unwrap();
    let elo_light = t_light["relative_elo"].as_f64().unwrap();
    let elo_deep = t_deep["relative_elo"].as_f64().unwrap();

    let lat_direct = t_direct["avg_turn_latency_ms"].as_f64().unwrap();
    let lat_light = t_light["avg_turn_latency_ms"].as_f64().unwrap();
    let pz_heur = t_heur["puzzle_top1_pct"].as_f64().unwrap();
    let pz_light = t_light["puzzle_top1_pct"].as_f64().unwrap();
    let ql_light = t_light["puzzle_mean_q_loss"].as_f64().unwrap();

    println!(
        "[Neural-MCTS Scaling Curve] Elo: Direct={elo_direct:.1} < HeurMCTS={elo_heur:.1} < Light48={elo_light:.1} < Deep512={elo_deep:.1} | Lat: Direct={lat_direct:.2}ms Light={lat_light:.2}ms | 60-PZ Best={pz_light:.2}% (Q-loss={ql_light:.4} vs Heur {pz_heur:.2}%)"
    );
    assert!(
        lat_direct < 10.0,
        "Pure Neural Direct must run < 10ms/turn, got {lat_direct:.2}ms"
    );
    assert!(
        lat_light < 80.0,
        "Light Neural-MCTS (48 sims) must run < 80ms/turn, got {lat_light:.2}ms"
    );
    assert!(
        elo_light > elo_direct && elo_deep > elo_light && elo_deep > elo_heur,
        "Elo must scale strictly monotonically: Direct({elo_direct:.1}) < Light({elo_light:.1}) < Deep({elo_deep:.1}) and beat Heuristic({elo_heur:.1})"
    );
    assert!(
        pz_light >= 95.0 && pz_light >= pz_heur && ql_light < 0.035,
        "Neural-MCTS must set project-highest 60-puzzle Top-1 ({pz_light:.2}%) and lowest Q-loss ({ql_light:.4})"
    );

    // Check head-to-head dominance directly from archived 32-battle Mirror CRN matchups
    let matchups = rep["matchups"].as_array().expect("matchups array");
    let find_wr = |a: &str, b: &str| -> f64 {
        matchups
            .iter()
            .find(|m| m["agent_a"].as_str() == Some(a) && m["agent_b"].as_str() == Some(b))
            .unwrap()["winrate_a_pct"]
            .as_f64()
            .unwrap()
    };
    assert!(find_wr("neural_mcts_light", "pure_neural_direct") >= 60.0);
    assert!(find_wr("neural_mcts_deep", "pure_neural_direct") >= 60.0);
    assert!(find_wr("neural_mcts_deep", "heuristic_sm_mcts") >= 55.0);
    assert!(find_wr("neural_mcts_deep", "calibrated_utility") >= 75.0);

    // 2. Verify MuZero-style Neural-MCTS Reanalyze runs live on real teacher_mcts_v1 shards
    let guidance = NeuralGuidanceContext::from_model_path(&model_path, &data).expect("guidance");
    let tmp_out = std::env::temp_dir().join("xianarena_test_neural_reanalyze");
    let _ = fs::remove_dir_all(&tmp_out);
    let mut mcfg = NeuralSmMctsConfig::light_realtime(2026_2425);
    mcfg.max_iterations = if cfg!(debug_assertions) { 12 } else { 32 };
    mcfg.max_duration_ms = 5_000;
    let rcfg = NeuralReanalyzeConfig {
        in_dir: root.join("data/datasets/teacher_mcts_v1"),
        out_dir: tmp_out.clone(),
        mcts_cfg: mcfg,
        max_battles: 2,
        turn_stride: 3,
        format: ShardFormat::Bincode,
    };
    let r_rep = reanalyze_trajectories_with_neural_mcts(&data, &guidance, "main_g3", &rcfg)
        .expect("reanalyze");
    assert_eq!(r_rep.battles_reanalyzed, 2);
    assert!(r_rep.turns_reanalyzed >= 2);
    assert!(r_rep.unit_steps_reanalyzed >= 20);
    assert!(tmp_out.join("reanalyzed_shard_0000.xatrj").exists());
    assert!(tmp_out.join("reanalyze_report.json").exists());
    let _ = fs::remove_dir_all(&tmp_out);

    // Reference `evaluate_neural_mcts_scaling_curve` symbol cleanly so compiler checks its API
    #[allow(clippy::type_complexity)]
    let _fn_ptr: fn(
        &GameData,
        &Path,
        usize,
        u32,
        u32,
        u64,
        Option<&Path>,
    ) -> Result<xianarena::search::NeuralMctsScalingReport, String> =
        evaluate_neural_mcts_scaling_curve;
}
