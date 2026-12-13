use game_ai::{
    BattlePolicy, DecisionBudget, DifficultyNpcPolicy, DifficultyTier, FallbackGuardedPolicy,
    PartialBattleView,
};
use game_core::battle::{BattleEngine, BattleInitState};
use game_data::GameData;
use rayon::prelude::*;
use shared_proto::{BattleContext, BattleSide};
use xianarena::loadout::{build_hero_loadout, GearTierPreset, TeamCompPreset};
use xianarena::opponents::{ArenaController, PolicySpec};

fn win_indicator(winner: Option<BattleSide>, swapped: bool) -> f64 {
    match (winner, swapped) {
        (Some(BattleSide::TeamA), false) | (Some(BattleSide::TeamB), true) => 1.0,
        (Some(BattleSide::TeamB), false) | (Some(BattleSide::TeamA), true) => 0.0,
        (None, _) => 0.5,
    }
}

fn hp_tiebreak(engine: &BattleEngine) -> Option<BattleSide> {
    let mut hp_a = 0u64;
    let mut hp_b = 0u64;
    for slot in 0..5u8 {
        if let Some(u) = engine.unit(shared_proto::UnitRef {
            side: BattleSide::TeamA,
            slot,
        }) {
            if u.alive {
                hp_a += u.hp as u64;
            }
        }
        if let Some(u) = engine.unit(shared_proto::UnitRef {
            side: BattleSide::TeamB,
            slot,
        }) {
            if u.alive {
                hp_b += u.hp as u64;
            }
        }
    }
    if hp_a > hp_b {
        Some(BattleSide::TeamA)
    } else if hp_b > hp_a {
        Some(BattleSide::TeamB)
    } else {
        None
    }
}

fn duel_tiers_mirror_crn(
    data: &GameData,
    higher: DifficultyTier,
    lower: DifficultyTier,
    pairs: usize,
    seed: u64,
) -> (f64, u64) {
    let comps = [
        TeamCompPreset::FlexLingxu,
        TeamCompPreset::FlexTianjian,
        TeamCompPreset::FlexXuanlei,
        TeamCompPreset::FlexJishi,
    ];
    let obs: Vec<(f64, u64)> = (0..pairs)
        .into_par_iter()
        .map(|p| {
            let comp = comps[p % comps.len()];
            let s = seed ^ ((p as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let (w1, max_us1) = run_one_tier_battle(data, comp, higher, lower, s, p as u64 * 2 + 1);
            let (w2, max_us2) = run_one_tier_battle(data, comp, lower, higher, s, p as u64 * 2 + 2);
            let win_higher = 0.5 * (win_indicator(w1, false) + win_indicator(w2, true));
            (win_higher * 100.0, max_us1.max(max_us2))
        })
        .collect();
    let wr = obs.iter().map(|(w, _)| *w).sum::<f64>() / obs.len().max(1) as f64;
    let max_us = obs.iter().map(|(_, u)| *u).max().unwrap_or(0);
    (wr, max_us)
}

fn run_one_tier_battle(
    data: &GameData,
    comp: TeamCompPreset,
    tier_a: DifficultyTier,
    tier_b: DifficultyTier,
    seed: u64,
    battle_id: u64,
) -> (Option<BattleSide>, u64) {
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
    init.max_turns = 24;
    let mut engine = BattleEngine::new(init, data).unwrap();

    let mut pol_a = FallbackGuardedPolicy::new(DifficultyNpcPolicy::new(tier_a))
        .with_wall_clock_enforcement(false);
    let mut pol_b = FallbackGuardedPolicy::new(DifficultyNpcPolicy::new(tier_b))
        .with_wall_clock_enforcement(false);
    let mut scratch = Vec::with_capacity(64);
    let mut max_us = 0u64;

    for turn in 1..=24u16 {
        if engine.is_finished() {
            break;
        }
        let b_a = DecisionBudget::realtime_npc(seed ^ (turn as u64 * 31 + 1))
            .with_max_duration_ms(tier_a.profile().default_budget_ms);
        let b_b = DecisionBudget::realtime_npc(seed ^ (turn as u64 * 37 + 2))
            .with_max_duration_ms(tier_b.profile().default_budget_ms);
        let out_a = pol_a.decide_team_turn(&PartialBattleView::new(
            &engine,
            data,
            BattleSide::TeamA,
            b_a,
        ));
        let out_b = pol_b.decide_team_turn(&PartialBattleView::new(
            &engine,
            data,
            BattleSide::TeamB,
            b_b,
        ));
        assert_eq!(out_a.illegal_repairs, 0, "tier {tier_a:?} emitted illegal command");
        assert_eq!(out_b.illegal_repairs, 0, "tier {tier_b:?} emitted illegal command");
        max_us = max_us.max(out_a.elapsed_us).max(out_b.elapsed_us);

        for (u, c) in out_a.into_commands() {
            let _ = engine.submit_command(u, c);
        }
        for (u, c) in out_b.into_commands() {
            let _ = engine.submit_command(u, c);
        }
        let res = engine.resolve_turn_headless(data, &mut scratch).unwrap();
        pol_a.observe_turn(BattleSide::TeamA, res.turn, &scratch);
        pol_b.observe_turn(BattleSide::TeamB, res.turn, &scratch);
        if res.finished {
            return (res.winner, max_us);
        }
    }
    (hp_tiebreak(&engine), max_us)
}

#[test]
fn five_tier_npc_difficulty_ladder_exhibits_strict_monotonic_strength_ordering() {
    let data = GameData::load_embedded().unwrap();

    // Verify ArenaController wires PolicySpec::NpcDifficulty cleanly
    let ctrl = ArenaController::new(
        PolicySpec::NpcDifficulty {
            tier: DifficultyTier::Master,
        },
        BattleSide::TeamA,
        42,
    );
    assert_eq!(ctrl.spec().label(), "NpcDifficulty(Master)");

    // Adjacent-pair mirror CRN ladder: Standard > Novice, Elite > Standard, Master > Elite, Grandmaster >= Master
    let (wr_std_vs_nov, _) = duel_tiers_mirror_crn(
        &data,
        DifficultyTier::Standard,
        DifficultyTier::Novice,
        24,
        2026_1210,
    );
    let (wr_eli_vs_std, _) = duel_tiers_mirror_crn(
        &data,
        DifficultyTier::Elite,
        DifficultyTier::Standard,
        24,
        2026_1220,
    );
    let (wr_mas_vs_eli, _) = duel_tiers_mirror_crn(
        &data,
        DifficultyTier::Master,
        DifficultyTier::Elite,
        36,
        2026_1230,
    );
    let (wr_gm_vs_mas, _) = duel_tiers_mirror_crn(
        &data,
        DifficultyTier::Grandmaster,
        DifficultyTier::Master,
        32,
        2026_1240,
    );
    let (wr_gm_vs_nov, _) = duel_tiers_mirror_crn(
        &data,
        DifficultyTier::Grandmaster,
        DifficultyTier::Novice,
        16,
        2026_1250,
    );

    assert!(
        wr_std_vs_nov > 55.0,
        "Standard must clearly beat Novice, got {wr_std_vs_nov:.2}%"
    );
    assert!(
        wr_eli_vs_std > 55.0,
        "Elite must clearly beat Standard, got {wr_eli_vs_std:.2}%"
    );
    assert!(
        wr_mas_vs_eli > 55.0,
        "Master (calibrated_v1) must clearly beat Elite (legacy), got {wr_mas_vs_eli:.2}%"
    );
    assert!(
        wr_gm_vs_mas > 55.0,
        "Grandmaster (sovereign + 1-ply lookahead) must clearly beat Master, got {wr_gm_vs_mas:.2}%"
    );
    assert!(
        wr_gm_vs_nov >= 90.0,
        "Grandmaster must dominate Novice (>=90%), got {wr_gm_vs_nov:.2}%"
    );
}
