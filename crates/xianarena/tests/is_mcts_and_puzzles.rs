use std::fs;

use game_ai::{BattlePolicy, DecisionBudget, FallbackGuardedPolicy, PartialBattleView};
use game_core::battle::{BattleEngine, BattleInitState};
use game_core::{ArtifactInstance, ArtifactLoadout, DeterministicRng};
use game_data::GameData;
use shared_proto::{BattleContext, BattleEvent, BattleSide, TurnCommand, UnitRef};
use xianarena::loadout::{build_hero_loadout, GearTierPreset, TeamCompPreset};
use xianarena::search::{
    build_sixty_tactical_puzzles, evaluate_puzzle_suite, export_puzzle_suite_manifest,
    IsMctsConfig, IsMctsPolicy, IsMctsSolver, OpponentBeliefTracker, PuzzleCategory,
    PuzzleEvalPolicy,
};

fn build_fog_pair_engines(data: &GameData) -> (BattleEngine, BattleEngine) {
    let specs = TeamCompPreset::FlexLingxu.build_team_specs(GearTierPreset::SafeLv6);
    let mut units_1 = Vec::with_capacity(10);
    for (slot, spec) in specs.iter().enumerate() {
        units_1.push(
            build_hero_loadout(data, BattleSide::TeamA, slot as u8, spec, 100 + slot as u64)
                .unwrap()
                .unit_init,
        );
        units_1.push(
            build_hero_loadout(data, BattleSide::TeamB, slot as u8, spec, 200 + slot as u64)
                .unwrap()
                .unit_init,
        );
    }
    let eng_1 = BattleEngine::new(
        BattleInitState::new(
            1,
            BattleContext::GuildWar {
                war_epoch: 1,
                map_id: "M08".into(),
            },
            2026_1501,
            units_1,
        ),
        data,
    )
    .unwrap();

    // Clone engine and MUTATE ALL HIDDEN OPPONENT STATE (unrevealed bench pets, unrevealed artifacts, pending commands)!
    let mut eng_2 = eng_1.clone();
    let mut rng = DeterministicRng::new(999_999);
    for slot in 0..5u8 {
        let enemy_ref = UnitRef {
            side: BattleSide::TeamB,
            slot,
        };
        if let Some(u) = eng_2.unit_mut(enemy_ref) {
            // Completely swap unrevealed artifact loadout to totally different artifacts
            let mut alt_loadout = ArtifactLoadout::new();
            for (idx, aid) in ["art_xuanjia_shield", "art_suiyue_hammer", "art_cangqiong_drum"]
                .iter()
                .enumerate()
            {
                let spec = data.artifact(aid).unwrap();
                let inst = ArtifactInstance::new(
                    data,
                    77_000 + slot as u64 * 10 + idx as u64,
                    *aid,
                    spec.max_grade,
                    3,
                )
                .unwrap();
                alt_loadout.equip(data, inst, idx).unwrap();
            }
            u.artifacts = alt_loadout;

            // Replace hidden reserve bench pets (slots 1..5) with completely different archetypes
            for entry in u.pet_roster.iter_mut().skip(1) {
                entry.pet = game_core::generate_pet(
                    data,
                    88_000 + slot as u64 * 10 + entry.loadout_slot as u64,
                    "pet_xuanjia_turtle",
                    game_data::Grade::Ding,
                    &mut rng,
                )
                .unwrap();
            }
        }
        // Also submit hidden pending commands on TeamB!
        let _ = eng_2.submit_command(enemy_ref, TurnCommand::Defend);
    }

    (eng_1, eng_2)
}

#[test]
fn is_mcts_has_strict_zero_hidden_state_leakage_and_updates_bayesian_beliefs() {
    let data = GameData::load_embedded().unwrap();
    let (eng_1, eng_2) = build_fog_pair_engines(&data);

    let mut b1 = OpponentBeliefTracker::new(BattleSide::TeamA);
    b1.init_from_public_board(&eng_1);
    let mut b2 = OpponentBeliefTracker::new(BattleSide::TeamA);
    b2.init_from_public_board(&eng_2);

    let mut cfg = IsMctsConfig::fast_fog(2026_1510);
    cfg.num_worlds = 3;
    cfg.parallel_worlds = false;
    cfg.per_world_mcts.max_iterations = 18;
    cfg.per_world_mcts.rollout_depth = 1;

    let res_1 = IsMctsSolver::search(&eng_1, &data, BattleSide::TeamA, &b1, &cfg);
    let res_2 = IsMctsSolver::search(&eng_2, &data, BattleSide::TeamA, &b2, &cfg);

    // STRICT ZERO-LEAKAGE: completely different hidden opponent bench pets, unrevealed artifacts,
    // and unrevealed pending commands MUST produce 100% BIT-IDENTICAL IS-MCTS output!
    assert_eq!(res_1.chosen_commands, res_2.chosen_commands);
    assert!((res_1.expected_value - res_2.expected_value).abs() < 1e-6);
    assert_eq!(res_1.worlds_sampled, 3);
    assert!(res_1.total_iterations >= 54);

    // Verify Bayesian belief updates from public events
    let prior_yunling = b1.unit_beliefs[&0].bench_archetype_posterior["pet_yunling"];
    let events = vec![
        BattleEvent::ArtifactCast {
            actor: UnitRef {
                side: BattleSide::TeamB,
                slot: 0,
            },
            artifact_id: "art_suohun_bell".into(),
            rage_spent: 40,
            pvp_charge_consumed: true,
            remaining_charges: 14,
        },
        BattleEvent::UnitDefeated {
            unit: UnitRef {
                side: BattleSide::TeamB,
                slot: 5,
            },
        },
    ];
    b1.observe_turn(&eng_1, &data, 1, &events);
    assert!(b1.unit_beliefs[&0].revealed_artifacts.contains("art_suohun_bell"));
    assert!(
        b1.unit_beliefs[&0].bench_archetype_posterior["pet_yunling"] < prior_yunling,
        "defeated pet archetype posterior must strictly decay via Bayesian elimination"
    );

    // Verify IsMctsPolicy plugs cleanly into FallbackGuardedPolicy with 0 illegal repairs
    let mut pol = FallbackGuardedPolicy::new(IsMctsPolicy::new(BattleSide::TeamA, cfg))
        .with_wall_clock_enforcement(false);
    let view = PartialBattleView::new(
        &eng_1,
        &data,
        BattleSide::TeamA,
        DecisionBudget::realtime_npc(77).with_max_duration_ms(500).with_max_simulations(100),
    );
    let out = pol.decide_team_turn(&view);
    assert_eq!(out.decisions.len(), 10);
    assert_eq!(out.illegal_repairs, 0);
}

#[test]
fn sixty_puzzle_benchmark_suite_ranks_is_mcts_above_legacy_and_exports_artifacts() {
    let data = GameData::load_embedded().unwrap();
    let puzzles = build_sixty_tactical_puzzles(&data);
    assert_eq!(puzzles.len(), 60, "suite must contain exactly 60 puzzles");
    for cat in PuzzleCategory::all() {
        assert!(
            puzzles.iter().any(|p| p.descriptor.category == cat),
            "missing puzzle category {cat:?}"
        );
    }

    // Evaluate Legacy UtilityAI, Calibrated UtilityAI, and IS-MCTS across all 60 puzzles!
    let rep_legacy = evaluate_puzzle_suite(&data, PuzzleEvalPolicy::Legacy, None, 2026_1520);
    let rep_cal = evaluate_puzzle_suite(&data, PuzzleEvalPolicy::Calibrated, None, 2026_1520);
    let rep_ismcts = evaluate_puzzle_suite(&data, PuzzleEvalPolicy::IsMcts, None, 2026_1520);

    assert_eq!(rep_ismcts.total_puzzles, 60);
    assert_eq!(rep_ismcts.categories.len(), 8);
    assert!(
        rep_ismcts.top1_hit_rate_pct >= 85.0,
        "IS-MCTS must achieve >= 85% Top-1 hit rate across 60 puzzles, got {:.2}%",
        rep_ismcts.top1_hit_rate_pct
    );
    assert!(
        rep_ismcts.top1_hit_rate_pct > rep_legacy.top1_hit_rate_pct,
        "IS-MCTS ({:.2}%) must outperform Legacy UtilityAI ({:.2}%)",
        rep_ismcts.top1_hit_rate_pct,
        rep_legacy.top1_hit_rate_pct
    );
    assert!(
        rep_ismcts.mean_q_loss < rep_legacy.mean_q_loss
            && rep_ismcts.mean_q_loss < rep_cal.mean_q_loss,
        "IS-MCTS Q-loss ({:.4}) must strictly beat Legacy ({:.4}) and Calibrated ({:.4})",
        rep_ismcts.mean_q_loss,
        rep_legacy.mean_q_loss,
        rep_cal.mean_q_loss
    );

    let out_dir = std::env::temp_dir().join("xianarena_test_puzzles_out");
    let exported = export_puzzle_suite_manifest(&data, &out_dir).unwrap();
    assert_eq!(exported, 60);
    rep_ismcts.write_artifacts(&out_dir, "is_mcts").unwrap();
    assert!(out_dir.join("manifest.json").exists());
    assert!(out_dir.join("puzzle_eval_is_mcts.md").exists());
    let _ = fs::remove_dir_all(&out_dir);
}
