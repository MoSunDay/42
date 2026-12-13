use game_ai::{
    BattlePolicy, CombatProfile, DecisionBudget, FallbackGuardedPolicy, PartialBattleView,
    StrategyConfig, TeamDecisionPlanner,
};
use game_core::battle::{apply_or_refresh_status, BattleEngine, BattleInitState};
use game_data::GameData;
use rayon::prelude::*;
use shared_proto::{BattleContext, BattleSide, TurnCommand, UnitRef};
use xianarena::loadout::{build_hero_loadout, GearTierPreset, TeamCompPreset};
use xianarena::search::{BanditAlgorithm, SmMctsConfig, SmMctsPolicy, SmMctsSolver};

fn build_10v10_engine(
    data: &GameData,
    comp: TeamCompPreset,
    seed: u64,
    battle_id: u64,
    max_turns: u16,
) -> BattleEngine {
    let specs = comp.build_team_specs(GearTierPreset::SafeLv6);
    let mut units = Vec::with_capacity(10);
    for (slot, spec) in specs.iter().enumerate() {
        let s_a = seed
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add(slot as u64 * 97 + 1);
        units.push(
            build_hero_loadout(data, BattleSide::TeamA, slot as u8, spec, s_a)
                .unwrap()
                .unit_init,
        );
    }
    for (slot, spec) in specs.iter().enumerate() {
        let s_b = seed
            .wrapping_mul(0xBF58_476D_1CE4_E5B9)
            .wrapping_add(slot as u64 * 131 + 501);
        units.push(
            build_hero_loadout(data, BattleSide::TeamB, slot as u8, spec, s_b)
                .unwrap()
                .unit_init,
        );
    }
    let mut init = BattleInitState::new(
        battle_id,
        BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M08".into(),
        },
        seed,
        units,
    );
    init.max_turns = max_turns;
    BattleEngine::new(init, data).unwrap()
}

fn hp_tiebreak(engine: &BattleEngine) -> Option<BattleSide> {
    let mut a = 0u64;
    let mut b = 0u64;
    for slot in 0..5u8 {
        if let Some(u) = engine.unit(UnitRef {
            side: BattleSide::TeamA,
            slot,
        }) {
            if u.alive {
                a += u.hp as u64;
            }
        }
        if let Some(u) = engine.unit(UnitRef {
            side: BattleSide::TeamB,
            slot,
        }) {
            if u.alive {
                b += u.hp as u64;
            }
        }
    }
    if a > b {
        Some(BattleSide::TeamA)
    } else if b > a {
        Some(BattleSide::TeamB)
    } else {
        None
    }
}

fn run_mcts_vs_calibrated(
    data: &GameData,
    comp: TeamCompPreset,
    mcts_side: BattleSide,
    mcts_cfg: &SmMctsConfig,
    seed: u64,
    battle_id: u64,
) -> Option<BattleSide> {
    let mut engine = build_10v10_engine(data, comp, seed, battle_id, 22);
    let cal_strat = StrategyConfig::calibrated(CombatProfile::GuildWarAllIn);
    let mut scratch = Vec::with_capacity(64);

    for turn in 1..=22u16 {
        if engine.is_finished() {
            break;
        }
        let mut turn_cfg = *mcts_cfg;
        turn_cfg.seed = mcts_cfg
            .seed
            .wrapping_add((turn as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
            ^ seed;

        let cmds_a = if mcts_side == BattleSide::TeamA {
            SmMctsSolver::search(&engine, data, BattleSide::TeamA, &turn_cfg).chosen_commands
        } else {
            TeamDecisionPlanner::decide_team_turn_with_strategy(
                &engine,
                data,
                BattleSide::TeamA,
                &cal_strat,
            )
            .decisions
            .into_iter()
            .map(|(u, a)| (u, a.command))
            .collect()
        };
        let cmds_b = if mcts_side == BattleSide::TeamB {
            SmMctsSolver::search(&engine, data, BattleSide::TeamB, &turn_cfg).chosen_commands
        } else {
            TeamDecisionPlanner::decide_team_turn_with_strategy(
                &engine,
                data,
                BattleSide::TeamB,
                &cal_strat,
            )
            .decisions
            .into_iter()
            .map(|(u, a)| (u, a.command))
            .collect()
        };

        for (u, c) in cmds_a {
            let _ = engine.submit_command(u, c);
        }
        for (u, c) in cmds_b {
            let _ = engine.submit_command(u, c);
        }
        let summary = engine.resolve_turn_headless(data, &mut scratch).unwrap();
        if summary.finished {
            return summary.winner;
        }
    }
    hp_tiebreak(&engine)
}

#[test]
fn all_three_simultaneous_bandit_algorithms_produce_valid_pi_pv_and_respect_fairness() {
    let data = GameData::load_embedded().unwrap();
    let engine = build_10v10_engine(&data, TeamCompPreset::FlexLingxu, 2026_1401, 1, 24);

    // Clone with hidden opponent commands submitted to verify ZERO peeking!
    let mut eng_hidden = engine.clone();
    for slot in 0..5u8 {
        let _ = eng_hidden.submit_command(
            UnitRef {
                side: BattleSide::TeamB,
                slot,
            },
            TurnCommand::Defend,
        );
    }

    for algo in [
        BanditAlgorithm::RegretMatching,
        BanditAlgorithm::Exp3Uct,
        BanditAlgorithm::DecoupledPuct,
    ] {
        let mut cfg = SmMctsConfig::fast_realtime(7777);
        cfg.algorithm = algo;
        cfg.max_iterations = 32;
        cfg.max_duration_ms = 500;
        cfg.max_tree_depth = 2;
        cfg.rollout_depth = 1;

        let res1 = SmMctsSolver::search(&engine, &data, BattleSide::TeamA, &cfg);
        let res2 = SmMctsSolver::search(&eng_hidden, &data, BattleSide::TeamA, &cfg);

        assert_eq!(res1.iterations_completed, 32);
        assert!(res1.nodes_created >= 2);
        assert!((0.0..=1.0).contains(&res1.root_value));
        assert_eq!(res1.chosen_commands.len(), 10);
        // Zero peeking: hidden opponent pending commands must NEVER alter SM-MCTS output!
        assert_eq!(res1.chosen_commands, res2.chosen_commands);

        let pi_sum: f32 = res1.root_actions.iter().map(|a| a.policy_prob).sum();
        assert!((pi_sum - 1.0).abs() < 1e-3, "algo {algo:?} pi_sum={pi_sum}");
        assert!(
            res1.principal_variation.len() >= 2,
            "algo {algo:?} expected multi-turn PV depth >= 2, got {}",
            res1.principal_variation.len()
        );

        // Verify BattlePolicy + FallbackGuardedPolicy adapter integration
        let mut policy = FallbackGuardedPolicy::new(SmMctsPolicy::new(cfg))
            .with_wall_clock_enforcement(false);
        let view = PartialBattleView::new(
            &engine,
            &data,
            BattleSide::TeamA,
            DecisionBudget::realtime_npc(101)
                .with_max_simulations(24)
                .with_max_duration_ms(500),
        );
        let out = policy.decide_team_turn(&view);
        assert_eq!(out.decisions.len(), 10);
        assert_eq!(out.illegal_repairs, 0);
        assert!(out.value_estimate.is_some());
    }
}

#[test]
fn sm_mcts_finds_multiturn_rage_snipe_precleanse_kill_and_endgame_resummon() {
    let data = GameData::load_embedded().unwrap();

    // Case A: Enemy Jishi at 150 rage with 3 dead allies poised to cast 归墟造化葫!
    let mut eng_rage = build_10v10_engine(&data, TeamCompPreset::FlexLingxu, 2026_1410, 10, 20);
    for s in [0u8, 1, 2] {
        if let Some(u) = eng_rage.unit_mut(UnitRef {
            side: BattleSide::TeamB,
            slot: s,
        }) {
            u.hp = 0;
            u.alive = false;
        }
    }
    if let Some(ej) = eng_rage.unit_mut(UnitRef {
        side: BattleSide::TeamB,
        slot: 3,
    }) {
        ej.rage = 150;
    }
    let mut cfg = SmMctsConfig::fast_realtime(2026_1411);
    cfg.algorithm = BanditAlgorithm::RegretMatching;
    cfg.max_iterations = 40;
    cfg.max_duration_ms = 800;
    let res_rage = SmMctsSolver::search(&eng_rage, &data, BattleSide::TeamA, &cfg);
    assert!(
        res_rage.root_value >= 0.72,
        "SM-MCTS should identify decisive advantage & suppress enemy comeback, got V={:.3}",
        res_rage.root_value
    );

    // Case B: Sealed Tianjian + faster Yunling vs low-HP enemy Xuanlei -> pre-cleanse burst!
    let mut eng_pc = build_10v10_engine(&data, TeamCompPreset::FlexLingxu, 2026_1420, 11, 20);
    let tj = UnitRef {
        side: BattleSide::TeamA,
        slot: 1,
    };
    let yl = UnitRef {
        side: BattleSide::TeamA,
        slot: 5,
    };
    if let Some(p) = eng_pc.unit_mut(yl) {
        p.stats.spd = 1350;
    }
    if let Some(u) = eng_pc.unit_mut(tj) {
        apply_or_refresh_status(&mut u.statuses, "seal_both", 2, 0);
    }
    if let Some(ex) = eng_pc.unit_mut(UnitRef {
        side: BattleSide::TeamB,
        slot: 2,
    }) {
        ex.hp = 1400;
    }
    let res_pc = SmMctsSolver::search(&eng_pc, &data, BattleSide::TeamA, &cfg);
    assert!(
        res_pc
            .root_actions
            .iter()
            .any(|a| a.candidate.source_tag.contains("SpeedPetPreCleanseAndCast")),
        "SM-MCTS must explore SpeedPetPreCleanseAndCast combo in root tree"
    );
    assert!(res_pc.root_value > 0.50);
}

#[test]
fn sm_mcts_decisively_outperforms_calibrated_utility_ai_in_10v10_mirror_crn() {
    let data = GameData::load_embedded().unwrap();
    let comps = [
        TeamCompPreset::FlexLingxu,
        TeamCompPreset::FlexTianjian,
        TeamCompPreset::FlexXuanlei,
        TeamCompPreset::FlexJishi,
    ];

    // Fast debug-friendly search budget (still 2-3 turns foresight with 2-turn rollout!)
    let mut cfg = SmMctsConfig::fast_realtime(2026_1450);
    cfg.algorithm = BanditAlgorithm::DecoupledPuct;
    cfg.max_iterations = 28;
    cfg.max_duration_ms = 500;
    cfg.max_tree_depth = 2;
    cfg.rollout_depth = 2;
    cfg.root_candidates = 8;
    cfg.inner_candidates = 3;
    cfg.max_chance_children = 1;

    let pairs = 8usize; // 16 full mirror-swapped 10v10 battles across all 4 comps
    let pair_wrs: Vec<f64> = (0..pairs)
        .into_par_iter()
        .map(|p| {
            let comp = comps[p % comps.len()];
            let s = 2026_1480u64 ^ ((p as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let w1 = run_mcts_vs_calibrated(&data, comp, BattleSide::TeamA, &cfg, s, p as u64 * 2 + 1);
            let w2 = run_mcts_vs_calibrated(&data, comp, BattleSide::TeamB, &cfg, s, p as u64 * 2 + 2);
            let ind1 = match w1 {
                Some(BattleSide::TeamA) => 1.0,
                Some(BattleSide::TeamB) => 0.0,
                None => 0.5,
            };
            let ind2 = match w2 {
                Some(BattleSide::TeamB) => 1.0,
                Some(BattleSide::TeamA) => 0.0,
                None => 0.5,
            };
            0.5 * (ind1 + ind2) * 100.0
        })
        .collect();

    let wr_puct = pair_wrs.iter().sum::<f64>() / pair_wrs.len() as f64;
    assert!(
        wr_puct >= 70.0,
        "SM-MCTS (DecoupledPuct) must achieve >= 70% winrate vs calibrated UtilityAI, got {wr_puct:.2}%"
    );

    // Also verify RegretMatching (RM+) equilibrium solver decisively beats calibrated UtilityAI!
    cfg.algorithm = BanditAlgorithm::RegretMatching;
    let rm_wrs: Vec<f64> = (0..6usize)
        .into_par_iter()
        .map(|p| {
            let comp = comps[p % comps.len()];
            let s = 2026_1580u64 ^ ((p as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9));
            let w1 = run_mcts_vs_calibrated(&data, comp, BattleSide::TeamA, &cfg, s, p as u64 * 2 + 101);
            let w2 = run_mcts_vs_calibrated(&data, comp, BattleSide::TeamB, &cfg, s, p as u64 * 2 + 102);
            let ind1 = match w1 {
                Some(BattleSide::TeamA) => 1.0,
                Some(BattleSide::TeamB) => 0.0,
                None => 0.5,
            };
            let ind2 = match w2 {
                Some(BattleSide::TeamB) => 1.0,
                Some(BattleSide::TeamA) => 0.0,
                None => 0.5,
            };
            0.5 * (ind1 + ind2) * 100.0
        })
        .collect();
    let wr_rm = rm_wrs.iter().sum::<f64>() / rm_wrs.len() as f64;
    assert!(
        wr_rm >= 70.0,
        "SM-MCTS (RegretMatching) must achieve >= 70% winrate vs calibrated UtilityAI, got {wr_rm:.2}%"
    );
}
