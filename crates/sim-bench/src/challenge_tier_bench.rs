//! Pure-functional XianTier `7×7` Monte Carlo 10v10 combat matrix (`>= 9,800` battles)
//! paired with 10-epoch macro-economy calibration.

use game_ai::{
    build_hexagram_sovereign_squad_with_star, build_star_mansion_squad_with_star,
    decide_hexagram_sovereign_turn_with_star, decide_star_mansion_turn_with_star, CombatProfile,
    HexagramEncounterKind, PlayerTelemetryTracker, StarMansionFormation, TeamDecisionPlanner,
};
use game_core::{assemble_tiered_npc_unit, compute_character_base_stats, BattleEngine, BattleInitState, BattleUnitInit};
use game_data::{ChallengeStar, ClassId, FormationPos, GameData, PartyEffectKind};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleContext, BattleSide, TalentAllocation, UnitRef};
use xiantier::BPS_SCALE;

pub use crate::challenge_tier_economy::{
    format_challenge_tier_bench_markdown, run_10_epoch_tier_economy_sim, ChallengeTierEconomyEpoch,
    ChallengeTierEconomyReport,
};

const MAX_BATTLE_TURNS: u16 = 16;

/// Aggregated combat telemetry for one `(player_tier, enemy_star)` cell in the `7×7` matrix.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChallengeTierMatrixCell {
    pub player_tier: u8,
    pub player_label: String,
    pub enemy_star: u8,
    pub enemy_label: String,
    pub battles: usize,
    pub player_wins: usize,
    pub win_rate_pct: f64,
    pub avg_turns: f64,
}

/// Complete reproducible XianTier combat + economy calibration benchmark report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChallengeTierBenchReport {
    pub battles_per_cell: usize,
    pub total_battles: usize,
    pub seed: u64,
    pub matrix: Vec<ChallengeTierMatrixCell>,
    pub diagonal_win_rates_pct: Vec<f64>,
    pub diagonal_avg_turns: Vec<f64>,
    pub star1_vs_wu_win_rate_pct: f64,
    pub max_undergeared_2plus_win_rate_pct: f64,
    pub star7_top_team_win_rate_pct: f64,
    pub combat_redlines_passed: bool,
    pub economy: ChallengeTierEconomyReport,
    pub all_gates_passed: bool,
}

/// Run the full `7×7` real-`BattleEngine` 10v10 combat matrix and 10-epoch economy benchmark.
pub fn run_challenge_tier_full_bench(
    data: &GameData,
    battles_per_cell: usize,
    seed: u64,
) -> ChallengeTierBenchReport {
    let stars = ChallengeStar::all();
    let pairs: Vec<(ChallengeStar, ChallengeStar)> = stars
        .iter()
        .flat_map(|&p| stars.iter().map(move |&e| (p, e)))
        .collect();

    let matrix: Vec<ChallengeTierMatrixCell> = pairs
        .into_par_iter()
        .map(|(player_star, enemy_star)| {
            simulate_matrix_cell(data, player_star, enemy_star, battles_per_cell, seed)
        })
        .collect();

    let diagonal_cells: Vec<&ChallengeTierMatrixCell> = matrix
        .iter()
        .filter(|c| c.player_tier == c.enemy_star)
        .collect();
    let diagonal_win_rates_pct: Vec<f64> = diagonal_cells.iter().map(|c| c.win_rate_pct).collect();
    let diagonal_avg_turns: Vec<f64> = diagonal_cells.iter().map(|c| c.avg_turns).collect();

    let diagonal_ok = diagonal_cells.iter().all(|c| {
        (55.0..=78.0).contains(&c.win_rate_pct) && (6.0..=14.0).contains(&c.avg_turns)
    });

    let star1_vs_wu_win_rate_pct = matrix
        .iter()
        .find(|c| c.player_tier == 2 && c.enemy_star == 1)
        .map_or(0.0, |c| c.win_rate_pct);
    let star1_friendly_ok = star1_vs_wu_win_rate_pct >= 85.0;

    let max_undergeared_2plus_win_rate_pct = matrix
        .iter()
        .filter(|c| c.enemy_star >= c.player_tier.saturating_add(2))
        .map(|c| c.win_rate_pct)
        .fold(0.0f64, f64::max);
    let undergeared_ok = max_undergeared_2plus_win_rate_pct < 15.0;

    let star7_top_team_win_rate_pct = matrix
        .iter()
        .find(|c| c.player_tier == 7 && c.enemy_star == 7)
        .map_or(0.0, |c| c.win_rate_pct);
    let star7_ok = (55.0..=72.0).contains(&star7_top_team_win_rate_pct);

    let combat_redlines_passed = diagonal_ok && star1_friendly_ok && undergeared_ok && star7_ok;
    let economy = run_10_epoch_tier_economy_sim(data, 1_000, seed ^ 0x5EED_EC01);
    let all_gates_passed = combat_redlines_passed && economy.economy_guardrails_passed;

    ChallengeTierBenchReport {
        battles_per_cell,
        total_battles: matrix.iter().map(|c| c.battles).sum(),
        seed,
        matrix,
        diagonal_win_rates_pct,
        diagonal_avg_turns,
        star1_vs_wu_win_rate_pct,
        max_undergeared_2plus_win_rate_pct,
        star7_top_team_win_rate_pct,
        combat_redlines_passed,
        economy,
        all_gates_passed,
    }
}

fn simulate_matrix_cell(
    data: &GameData,
    player_star: ChallengeStar,
    enemy_star: ChallengeStar,
    battles: usize,
    base_seed: u64,
) -> ChallengeTierMatrixCell {
    let cell_seed = base_seed
        ^ (u64::from(player_star.as_u8()).wrapping_mul(0x9E37_79B9_7F4A_7C15))
        ^ (u64::from(enemy_star.as_u8()).wrapping_mul(0xBF58_476D_1CE4_E5B9));

    let (wins, total_turns) = (0..battles)
        .into_par_iter()
        .map(|idx| {
            let bseed = cell_seed.wrapping_add((idx as u64).wrapping_mul(0x94D0_49BB_1331_11EB));
            let (won, turns) = run_single_10v10_battle(data, player_star, enemy_star, idx, bseed);
            (usize::from(won), u64::from(turns))
        })
        .reduce(|| (0usize, 0u64), |a, b| (a.0 + b.0, a.1 + b.1));

    let denom = battles.max(1) as f64;
    ChallengeTierMatrixCell {
        player_tier: player_star.as_u8(),
        player_label: format!("{}★ {}", player_star.as_u8(), player_star.zh_badge()),
        enemy_star: enemy_star.as_u8(),
        enemy_label: format!("{}★ {}", enemy_star.as_u8(), enemy_star.zh_badge()),
        battles,
        player_wins: wins,
        win_rate_pct: ((wins as f64) * 100.0 / denom * 100.0).round() / 100.0,
        avg_turns: ((total_turns as f64) / denom * 100.0).round() / 100.0,
    }
}

fn run_single_10v10_battle(
    data: &GameData,
    player_star: ChallengeStar,
    enemy_star: ChallengeStar,
    match_idx: usize,
    seed: u64,
) -> (bool, u16) {
    let mut units = build_standard_player_squad(data, player_star, match_idx, seed);
    let is_hexagram = match_idx % 3 == 2;

    let formations = [
        StarMansionFormation::AzureDragonControl,
        StarMansionFormation::WhiteTigerBurst,
        StarMansionFormation::VermilionBirdMagic,
        StarMansionFormation::BlackTortoiseCounter,
    ];
    let form = formations[(match_idx / 3) % formations.len()];
    let hex_kinds = [
        HexagramEncounterKind::QianHeaven,
        HexagramEncounterKind::KunEarth,
        HexagramEncounterKind::JiJiHarmony,
        HexagramEncounterKind::DaYouBlaze,
    ];
    let hex_kind = hex_kinds[(match_idx / 3) % hex_kinds.len()];

    let enemy_units = if is_hexagram {
        build_hexagram_sovereign_squad_with_star(
            data,
            hex_kind,
            enemy_star,
            BattleSide::TeamB,
            seed ^ 0xBEEF,
        )
    } else {
        build_star_mansion_squad_with_star(
            data,
            form,
            enemy_star,
            BattleSide::TeamB,
            seed ^ 0xCAFE,
        )
    };
    let mut enemy_units = enemy_units;
    if enemy_star.as_u8() >= 5 {
        for (idx, u) in enemy_units.iter_mut().enumerate() {
            u.formation_pos = Some(FormationPos::default_for_slot(idx as u8));
            u.party_effect = PartyEffectKind::DamageReduction;
        }
    }
    units.extend(enemy_units);

    let mut init = BattleInitState::new(
        seed,
        BattleContext::PveActivity {
            activity_id: if is_hexagram { "hexagram_trials" } else { "star_mansions" }.into(),
            stage: 1,
        },
        seed,
        units,
    );
    init.max_turns = MAX_BATTLE_TURNS;
    let mut engine = BattleEngine::new(init, data).expect("valid 10v10 battle");
    let mut tracker = PlayerTelemetryTracker::default();
    let mut turns_played = 0u16;
    let mut winner = None;

    for _ in 0..MAX_BATTLE_TURNS {
        if engine.is_finished() {
            break;
        }
        let p_profile = CombatProfile::Balanced;
        let plan_a = TeamDecisionPlanner::decide_team_turn(
            &engine,
            data,
            BattleSide::TeamA,
            p_profile,
        );
        let plan_b = if is_hexagram {
            decide_hexagram_sovereign_turn_with_star(
                &engine,
                data,
                BattleSide::TeamB,
                &tracker,
                enemy_star,
            )
        } else {
            decide_star_mansion_turn_with_star(&engine, data, BattleSide::TeamB, form, enemy_star)
        };
        for (u, act) in plan_a.decisions {
            let _ = engine.submit_command(u, act.command);
        }
        for (u, act) in plan_b.decisions {
            let _ = engine.submit_command(u, act.command);
        }
        match engine.resolve_turn(data) {
            Ok(outcome) => {
                turns_played = outcome.turn;
                tracker.observe_turn(BattleSide::TeamB, turns_played, &outcome.events);
                if outcome.finished {
                    winner = outcome.winner;
                    break;
                }
            }
            Err(_) => break,
        }
    }

    let won = match winner {
        Some(BattleSide::TeamA) => true,
        Some(BattleSide::TeamB) => false,
        None => {
            let hp_a: u64 = (0..5u8)
                .filter_map(|slot| engine.unit(UnitRef { side: BattleSide::TeamA, slot }))
                .filter(|u| u.alive)
                .map(|u| u64::from(u.hp))
                .sum();
            let hp_b: u64 = (0..5u8)
                .filter_map(|slot| engine.unit(UnitRef { side: BattleSide::TeamB, slot }))
                .filter(|u| u.alive)
                .map(|u| u64::from(u.hp))
                .sum();
            hp_a >= hp_b
        }
    };
    (won, turns_played)
}

fn role_artifact_priority(cid: ClassId) -> [&'static str; 10] {
    match cid {
        ClassId::Lingxu => [
            "art_suohun_bell", "art_chengfeng_seal", "art_hanyu_pendant", "art_liangyi_mirror",
            "art_xuanhuang_bell", "art_taiqing_vase", "art_suxue_cup", "art_guixu_gourd",
            "art_ganlin_chalice", "art_pojun_sword",
        ],
        ClassId::Tianjian => [
            "art_pojun_sword", "art_guanri_cone", "art_xuanhuang_bell", "art_hanyu_pendant",
            "art_liangyi_mirror", "art_suohun_bell", "art_suxue_cup", "art_taiqing_vase",
            "art_guixu_gourd", "art_ganlin_chalice",
        ],
        ClassId::Xuanlei => [
            "art_lihuo_lamp", "art_liangyi_mirror", "art_suxue_cup", "art_chengfeng_seal",
            "art_xuanhuang_bell", "art_suohun_bell", "art_taiqing_vase", "art_ganlin_chalice",
            "art_hanyu_pendant", "art_guixu_gourd",
        ],
        ClassId::Jishi => [
            "art_taiqing_vase", "art_ganlin_chalice", "art_guixu_gourd", "art_xuanhuang_bell",
            "art_liangyi_mirror", "art_suxue_cup", "art_hanyu_pendant", "art_suohun_bell",
            "art_chengfeng_seal", "art_lihuo_lamp",
        ],
    }
}

type BenchHeroSpec = (ClassId, &'static str, &'static [(&'static str, u8)], &'static str);

fn build_standard_player_squad(
    data: &GameData,
    tier: ChallengeStar,
    match_idx: usize,
    seed: u64,
) -> Vec<BattleUnitInit> {
    let flex: BenchHeroSpec = match match_idx % 3 {
        0 => (ClassId::Tianjian, "破军副剑", &[("tj_single_focus", 3), ("tj_execute_fury", 2)], "pet_cangyuan_chi"),
        1 => (ClassId::Xuanlei, "惊蛰副雷", &[("xl_aoe_focus", 3), ("xl_mana_burn", 2)], "pet_jiuwei_fox"),
        _ => (ClassId::Lingxu, "副控灵虚", &[("lx_seal_medicine", 2), ("lx_speed_mastery", 3)], "pet_yunling"),
    };
    let roster: [BenchHeroSpec; 5] = [
        (ClassId::Lingxu, "灵虚控师", &[("lx_seal_artifact", 2), ("lx_speed_mastery", 3)], "pet_yunling"),
        (ClassId::Tianjian, "青云剑主", &[("tj_single_focus", 3), ("tj_execute_fury", 2)], "pet_cangyuan_chi"),
        (ClassId::Xuanlei, "紫霄法尊", &[("xl_aoe_focus", 3), ("xl_mana_burn", 2)], "pet_jiuwei_fox"),
        (ClassId::Jishi, "济世圣医", &[("js_group_heal", 3), ("js_phys_immune_ward", 2)], "pet_xuanjia_turtle"),
        flex,
    ];

    roster
        .iter()
        .enumerate()
        .map(|(slot, &(cid, name, talents, pet_id))| {
            let allocs: Vec<TalentAllocation> = talents
                .iter()
                .map(|&(tid, pts)| TalentAllocation {
                    talent_id: tid.to_string(),
                    rank: pts,
                })
                .collect();
            let arts = role_artifact_priority(cid);
            let unit_seed = seed.wrapping_add((slot as u64 + 1) * 101);
            let mut unit = assemble_tiered_npc_unit(
                data,
                UnitRef { side: BattleSide::TeamA, slot: slot as u8 },
                name,
                cid,
                &allocs,
                &arts,
                &[(700_000 + slot as u64, pet_id)],
                tier,
                BPS_SCALE,
                unit_seed,
            )
            .expect("assemble player benchmark unit");
            // Fresh novice squad at 1★ tier wears 0-gem Wu gear with modest player offensive baseline
            if tier == ChallengeStar::Star1WuMinus {
                if let Ok(base) = compute_character_base_stats(data, cid) {
                    unit.stats.patk = unit.stats.patk.max((base.patk * 92) / 100);
                    unit.stats.matk = unit.stats.matk.max((base.matk * 92) / 100);
                    unit.stats.spd = unit.stats.spd.max((base.spd * 90) / 100);
                }
            }
            unit.initial_rage = 45;
            unit.formation_pos = Some(FormationPos::default_for_slot(slot as u8));
            unit.party_effect = if tier.as_u8() >= 5 || cid == ClassId::Jishi {
                PartyEffectKind::DamageReduction
            } else {
                PartyEffectKind::Balanced
            };
            unit
        })
        .collect()
}
