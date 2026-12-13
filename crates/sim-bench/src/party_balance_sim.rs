//! High-throughput `rayon`-parallel 5v5 (+5v5 starter pets) Party 5-Effect Round-Robin
//! Monte Carlo balance simulator (`Balanced` / `Offense` / `DamageReduction` / `Speed` / `Vitality`
//! + `ClassicMixed`) driving real `game-core::BattleEngine` + `game-ai::TeamDecisionPlanner`.

use std::collections::BTreeMap;

use game_ai::{CombatProfile, StrategyConfig, TeamDecisionPlanner};
use game_core::{
    apply_preset_positions, generate_pet, BattleEngine, BattleInitState, BattleUnitInit,
    DeterministicRng,
};
use crate::combat_sim::{build_geared_unit, GearTier};
use game_data::{ClassId, FormationPos, GameData, Grade, PartyEffectKind};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleContext, BattleSide};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PartyEffectArchetype {
    AllBalanced,
    AllOffense,
    AllDamageReduction,
    AllSpeed,
    AllVitality,
    ClassicMixed,
}

impl PartyEffectArchetype {
    pub const ALL: [Self; 6] = [
        Self::AllBalanced,
        Self::AllOffense,
        Self::AllDamageReduction,
        Self::AllSpeed,
        Self::AllVitality,
        Self::ClassicMixed,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::AllBalanced => "all_balanced",
            Self::AllOffense => "all_offense",
            Self::AllDamageReduction => "all_damage_reduction",
            Self::AllSpeed => "all_speed",
            Self::AllVitality => "all_vitality",
            Self::ClassicMixed => "classic_mixed",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::AllBalanced => "全员均衡 (5×均衡)",
            Self::AllOffense => "全员输出 (5×输出)",
            Self::AllDamageReduction => "全员减伤 (5×减伤)",
            Self::AllSpeed => "全员速度 (5×速度)",
            Self::AllVitality => "全员血牛 (5×血牛)",
            Self::ClassicMixed => "经典混搭 (速/攻/攻/防/血)",
        }
    }

    pub const fn is_homogeneous(self) -> bool {
        !matches!(self, Self::ClassicMixed)
    }

    pub const fn preset_id(self) -> &'static str {
        match self {
            Self::AllBalanced => "line_balanced",
            Self::AllOffense => "spearhead_rush",
            Self::AllDamageReduction => "iron_shell",
            Self::AllSpeed => "crane_surge",
            Self::AllVitality => "plum_blossom",
            Self::ClassicMixed => "twin_wings",
        }
    }

    pub const fn hero_effects(self) -> [PartyEffectKind; 5] {
        match self {
            Self::AllBalanced => [PartyEffectKind::Balanced; 5],
            Self::AllOffense => [PartyEffectKind::Offense; 5],
            Self::AllDamageReduction => [PartyEffectKind::DamageReduction; 5],
            Self::AllSpeed => [PartyEffectKind::Speed; 5],
            Self::AllVitality => [PartyEffectKind::Vitality; 5],
            Self::ClassicMixed => [
                PartyEffectKind::Speed,           // Lingxu
                PartyEffectKind::Offense,         // Tianjian
                PartyEffectKind::Offense,         // Xuanlei
                PartyEffectKind::DamageReduction, // Jishi
                PartyEffectKind::Vitality,        // Flex Tianjian
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartyMatchupStat {
    pub archetype_a: String,
    pub archetype_b: String,
    pub matches: usize,
    pub a_wins: usize,
    pub b_wins: usize,
    pub draws: usize,
    pub a_winrate_pct: f64,
    pub avg_turns: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartyEffectBalanceReport {
    pub matches_per_pair: usize,
    pub total_battles: usize,
    pub archetype_winrates_pct: BTreeMap<String, f64>,
    pub matchups: Vec<PartyMatchupStat>,
    pub pet_neutrality_verified: bool,
    /// True when every homogeneous 5× effect stays in `35%..=65%` overall win rate
    /// (confirms mutual trade-offs with zero dominant auto-win effect).
    pub balanced_no_dominant_effect: bool,
}

const STANDARD_CLASSES: [ClassId; 5] = [
    ClassId::Lingxu,
    ClassId::Tianjian,
    ClassId::Xuanlei,
    ClassId::Jishi,
    ClassId::Tianjian,
];

fn build_side_units(
    data: &GameData,
    side: BattleSide,
    archetype: PartyEffectArchetype,
    seed: u64,
) -> Vec<BattleUnitInit> {
    let mut rng = DeterministicRng::new(seed);
    let positions = apply_preset_positions(data, archetype.preset_id(), 5)
        .unwrap_or_else(|_| (0..5).map(FormationPos::default_for_slot).collect());
    let effects = archetype.hero_effects();
    let mut units = Vec::with_capacity(10);

    for slot in 0..5u8 {
        let cls = STANDARD_CLASSES[slot as usize];
        let pos = positions[slot as usize];
        let eff = effects[slot as usize];
        let mut u = build_geared_unit(
            data,
            side,
            slot,
            cls,
            GearTier::SafeLv6,
            seed.wrapping_add(slot as u64 * 97 + 1),
        )
        .with_formation(pos, eff);

        if let Some(tmpl) = data
            .pets
            .archetypes
            .get((slot as usize) % data.pets.archetypes.len().max(1))
        {
            if let Ok(pet) = generate_pet(data, 1000 + slot as u64, &tmpl.id, Grade::Bing, &mut rng)
            {
                u = u.with_pet_roster(vec![pet]);
            }
        }
        units.push(u);
    }
    units
}

fn simulate_single_party_battle(
    data: &GameData,
    arch_a: PartyEffectArchetype,
    arch_b: PartyEffectArchetype,
    seed: u64,
) -> (Option<BattleSide>, u16, bool) {
    let mut units = build_side_units(data, BattleSide::TeamA, arch_a, seed ^ 0x1111_2222);
    units.extend(build_side_units(
        data,
        BattleSide::TeamB,
        arch_b,
        seed ^ 0x3333_4444,
    ));

    let init = BattleInitState::new(
        seed,
        BattleContext::PvpWild {
            map_id: "M06".into(),
        },
        seed,
        units,
    );
    let mut engine = BattleEngine::new(init, data).expect("init party sim battle");

    // Verify ironclad pet neutrality on battle entry ("宠跟人走", zero effect modifiers on pets)
    let pets_neutral = engine.snapshot().units.iter().filter(|u| u.is_pet).all(|p| {
        p.party_effect == PartyEffectKind::Balanced
            && engine
                .unit(p.unit_ref)
                .is_some_and(|bu| {
                    (bu.party_damage_dealt_mult() - 1.0).abs() < 1e-6
                        && (bu.party_damage_taken_mult() - 1.0).abs() < 1e-6
                })
    });

    let strat = StrategyConfig::from_profile(CombatProfile::Balanced);
    let mut winner = None;
    for _ in 0..32 {
        let plan_a =
            TeamDecisionPlanner::decide_team_turn_with_strategy(&engine, data, BattleSide::TeamA, &strat);
        let plan_b =
            TeamDecisionPlanner::decide_team_turn_with_strategy(&engine, data, BattleSide::TeamB, &strat);
        for (uref, dec) in plan_a.decisions {
            let _ = engine.submit_command(uref, dec.command);
        }
        for (uref, dec) in plan_b.decisions {
            let _ = engine.submit_command(uref, dec.command);
        }
        let res = engine.resolve_turn(data).expect("resolve party sim turn");
        if res.winner.is_some() {
            winner = res.winner;
            break;
        }
    }
    let turns = engine.snapshot().turn;
    (winner, turns, pets_neutral)
}

/// Run full 6-archetype round-robin Monte Carlo balance simulation (`15` distinct pairs).
pub fn run_party_effect_balance_sim(
    data: &GameData,
    matches_per_pair: usize,
    base_seed: u64,
) -> PartyEffectBalanceReport {
    let matches_per_pair = matches_per_pair.max(2);
    let mut pairs = Vec::new();
    for i in 0..PartyEffectArchetype::ALL.len() {
        for j in (i + 1)..PartyEffectArchetype::ALL.len() {
            pairs.push((PartyEffectArchetype::ALL[i], PartyEffectArchetype::ALL[j]));
        }
    }

    let mut score_wins: BTreeMap<PartyEffectArchetype, f64> = BTreeMap::new();
    let mut score_games: BTreeMap<PartyEffectArchetype, usize> = BTreeMap::new();
    let mut matchups = Vec::with_capacity(pairs.len());
    let mut all_pets_neutral = true;
    let mut total_battles = 0usize;

    for (pair_idx, (a, b)) in pairs.into_iter().enumerate() {
        let half = matches_per_pair / 2;
        let outcomes: Vec<(Option<BattleSide>, u16, bool, bool)> = (0..matches_per_pair)
            .into_par_iter()
            .map(|k| {
                let swapped = k >= half;
                let seed = base_seed
                    .wrapping_add((pair_idx as u64 + 1) * 100_003)
                    .wrapping_add(k as u64 * 7_919);
                let (w, turns, neutral) = if !swapped {
                    simulate_single_party_battle(data, a, b, seed)
                } else {
                    simulate_single_party_battle(data, b, a, seed)
                };
                (w, turns, neutral, swapped)
            })
            .collect();

        let mut a_wins = 0usize;
        let mut b_wins = 0usize;
        let mut draws = 0usize;
        let mut turn_sum = 0u64;
        for (w, turns, neutral, swapped) in outcomes {
            all_pets_neutral &= neutral;
            turn_sum += turns as u64;
            match (w, swapped) {
                (Some(BattleSide::TeamA), false) | (Some(BattleSide::TeamB), true) => a_wins += 1,
                (Some(BattleSide::TeamB), false) | (Some(BattleSide::TeamA), true) => b_wins += 1,
                (None, _) => draws += 1,
            }
        }
        total_battles += matches_per_pair;
        *score_wins.entry(a).or_default() += a_wins as f64 + 0.5 * draws as f64;
        *score_wins.entry(b).or_default() += b_wins as f64 + 0.5 * draws as f64;
        *score_games.entry(a).or_default() += matches_per_pair;
        *score_games.entry(b).or_default() += matches_per_pair;

        let a_wr = ((a_wins as f64 + 0.5 * draws as f64) / matches_per_pair as f64) * 100.0;
        matchups.push(PartyMatchupStat {
            archetype_a: a.id().to_string(),
            archetype_b: b.id().to_string(),
            matches: matches_per_pair,
            a_wins,
            b_wins,
            draws,
            a_winrate_pct: (a_wr * 100.0).round() / 100.0,
            avg_turns: ((turn_sum as f64 / matches_per_pair as f64) * 100.0).round() / 100.0,
        });
    }

    let mut archetype_winrates_pct = BTreeMap::new();
    let mut balanced_no_dominant_effect = true;
    for arch in PartyEffectArchetype::ALL {
        let wins = score_wins.get(&arch).copied().unwrap_or(0.0);
        let games = score_games.get(&arch).copied().unwrap_or(1).max(1);
        let wr = ((wins / games as f64) * 10000.0).round() / 100.0;
        if arch.is_homogeneous() && !(35.0..=65.0).contains(&wr) {
            balanced_no_dominant_effect = false;
        }
        archetype_winrates_pct.insert(arch.id().to_string(), wr);
    }

    PartyEffectBalanceReport {
        matches_per_pair,
        total_battles,
        archetype_winrates_pct,
        matchups,
        pet_neutrality_verified: all_pets_neutral,
        balanced_no_dominant_effect,
    }
}

pub fn format_party_balance_markdown(rep: &PartyEffectBalanceReport) -> String {
    let mut md = String::new();
    md.push_str("# 五人组队 5 效果循环赛蒙特卡洛平衡报告 (`sim-bench --party-balance`)\n\n");
    md.push_str(&format!(
        "- **每组对阵场次**: {} | **总场次**: {} | **灵兽 0% 零加成校验**: `{}` | **无单一最优解达标 (35%~65%)**: `{}`\n\n",
        rep.matches_per_pair,
        rep.total_battles,
        rep.pet_neutrality_verified,
        rep.balanced_no_dominant_effect
    ));
    md.push_str("| 阵法效果流派 | 循环赛综合胜率 (%) |\n| :--- | :---: |\n");
    for arch in PartyEffectArchetype::ALL {
        let wr = rep.archetype_winrates_pct.get(arch.id()).copied().unwrap_or(0.0);
        md.push_str(&format!("| {} (`{}`) | {:.2}% |\n", arch.label(), arch.id(), wr));
    }
    md.push_str("\n| 对阵 A | 对阵 B | 场次 | A 胜 | B 胜 | 平局 | A 胜率 (%) | 平均回合 |\n| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: |\n");
    for m in &rep.matchups {
        md.push_str(&format!(
            "| `{}` | `{}` | {} | {} | {} | {} | {:.2}% | {:.2} |\n",
            m.archetype_a, m.archetype_b, m.matches, m.a_wins, m.b_wins, m.draws, m.a_winrate_pct, m.avg_turns
        ));
    }
    md
}
