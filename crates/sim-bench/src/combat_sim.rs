//! High-throughput `rayon`-parallel Monte Carlo 5v5 combat balance simulator directly driving
//! `game-core::BattleEngine` + `game-ai::TeamDecisionPlanner` across Safe Lv6 and Potential Lv8 gear tiers.

use std::collections::BTreeMap;

use game_ai::{CombatProfile, StrategyConfig, TeamDecisionPlanner};
use game_core::{
    activate_potential, compute_character_stats, generate_equipment, socket_gem, ArtifactInstance,
    ArtifactLoadout, BattleEngine, BattleInitState, BattleUnitInit, DeterministicRng, GemInventory,
};
use game_data::{ClassId, EquipSlot, GameData, GemKind, Grade};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleContext, BattleEvent, BattleSide, UnitRef};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GearTier {
    /// Safe Lv6 gems (`potential_active = false`), Grade A equipment.
    SafeLv6,
    /// Potential-ignited Lv8 gems (`potential_active = true`, +22% potential bonus), Grade S equipment.
    PotentialLv8,
}

impl GearTier {
    pub const fn label(self) -> &'static str {
        match self {
            Self::SafeLv6 => "Safe Lv6 (Grade A)",
            Self::PotentialLv8 => "Potential Lv8 (Grade S, +22%)",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ArtifactUsageStat {
    pub casts: u64,
    pub wins_when_cast: u64,
    pub usage_share_pct: f64,
    pub winrate_when_cast_pct: f64,
    /// Win-rate lift relative to the 50% baseline (`winrate_when_cast_pct - 50.0`).
    pub win_contribution_delta_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CombatTierReport {
    pub tier: GearTier,
    pub battles_simulated: usize,
    pub team_a_wins: usize,
    pub team_b_wins: usize,
    pub draws: usize,
    pub team_a_winrate_pct: f64,
    pub avg_turns: f64,
    pub comp_winrates_pct: BTreeMap<String, f64>,
    pub class_winrates_pct: BTreeMap<String, f64>,
    pub top_artifacts: BTreeMap<String, ArtifactUsageStat>,
    pub balanced_45_55_pass: bool,
}

struct SingleBattleTelemetry {
    winner: Option<BattleSide>,
    turns: u16,
    comp_a: usize,
    comp_b: usize,
    artifacts_cast: Vec<(BattleSide, String)>,
}

const COMP_NAMES: [&str; 4] = [
    "Flex-Lingxu (双封均衡)",
    "Flex-Tianjian (双物均衡)",
    "Flex-Xuanlei (双法均衡)",
    "Flex-Jishi (双医均衡)",
];

const COMP_FLEX_CLASS: [ClassId; 4] = [
    ClassId::Lingxu,
    ClassId::Tianjian,
    ClassId::Xuanlei,
    ClassId::Jishi,
];

fn comp_classes(comp_idx: usize) -> [ClassId; 5] {
    [
        ClassId::Lingxu,
        ClassId::Tianjian,
        ClassId::Xuanlei,
        ClassId::Jishi,
        COMP_FLEX_CLASS[comp_idx % 4],
    ]
}

const POOL_ARTIFACTS: [&str; 12] = [
    "art_taiqing_vase",
    "art_suxue_cup",
    "art_liangyi_mirror",
    "art_xuanhuang_bell",
    "art_guixu_gourd",
    "art_suohun_bell",
    "art_pojun_sword",
    "art_guanri_cone",
    "art_lihuo_lamp",
    "art_ganlin_chalice",
    "art_hanyu_pendant",
    "art_chengfeng_seal",
];

fn class_gem_for_slot(class_id: ClassId, slot: EquipSlot) -> GemKind {
    match slot {
        EquipSlot::Weapon => match class_id {
            ClassId::Tianjian => GemKind::Chiyang,
            ClassId::Xuanlei | ClassId::Jishi | ClassId::Lingxu => GemKind::Xuanling,
        },
        EquipSlot::Helmet => match class_id {
            ClassId::Tianjian => GemKind::Chiyang,
            _ => GemKind::Xuantie,
        },
        EquipSlot::Armor => match class_id {
            ClassId::Xuanlei | ClassId::Jishi => GemKind::Biyu,
            ClassId::Lingxu | ClassId::Tianjian => GemKind::Xuantie,
        },
        EquipSlot::Necklace => match class_id {
            ClassId::Xuanlei | ClassId::Jishi => GemKind::Xuanling,
            _ => GemKind::Biyu,
        },
        EquipSlot::Belt => match class_id {
            ClassId::Lingxu => GemKind::Liufeng,
            _ => GemKind::Changsheng,
        },
        EquipSlot::Boots => GemKind::Liufeng,
    }
}

pub(crate) fn build_geared_unit(
    data: &GameData,
    side: BattleSide,
    slot: u8,
    class_id: ClassId,
    tier: GearTier,
    seed: u64,
) -> BattleUnitInit {
    let mut rng = DeterministicRng::new(seed);
    let cls = data.class(class_id).expect("valid class");
    let grade = match tier {
        GearTier::SafeLv6 => Grade::Yi,
        GearTier::PotentialLv8 => Grade::Jia,
    };
    let target_gem_lv: u8 = match tier {
        GearTier::SafeLv6 => 6,
        GearTier::PotentialLv8 => 8,
    };

    let mut equipped = Vec::with_capacity(6);
    for (i, eq_slot) in EquipSlot::all().into_iter().enumerate() {
        let item_id = seed.wrapping_mul(17).wrapping_add(i as u64 + 1);
        let mut eq = generate_equipment(data, item_id, eq_slot, grade, &mut rng).unwrap();
        eq.equipped = true;
        let gk = class_gem_for_slot(class_id, eq_slot);
        let mut inv = GemInventory::new();
        for lv in 1..=target_gem_lv {
            inv.add(gk, lv, 1);
        }
        for lv in 1..=6u8 {
            let _ = socket_gem(data, &mut eq, &mut inv, gk, lv);
        }
        if target_gem_lv > 6 {
            let _ = activate_potential(data, &mut eq, 1, true);
            for lv in 7..=target_gem_lv {
                let _ = socket_gem(data, &mut eq, &mut inv, gk, lv);
            }
        }
        equipped.push(eq.to_snapshot());
    }

    let stats = compute_character_stats(data, class_id, &equipped).expect("compute stats");

    // Equip role-tuned subset of the 12 core tactical artifacts
    let mut loadout = ArtifactLoadout::new();
    let art_picks: [&str; 4] = match class_id {
        ClassId::Lingxu => [
            "art_suohun_bell",
            "art_liangyi_mirror",
            "art_hanyu_pendant",
            "art_chengfeng_seal",
        ],
        ClassId::Tianjian => [
            "art_pojun_sword",
            "art_guanri_cone",
            "art_xuanhuang_bell",
            "art_hanyu_pendant",
        ],
        ClassId::Xuanlei => [
            "art_lihuo_lamp",
            "art_liangyi_mirror",
            "art_suxue_cup",
            "art_chengfeng_seal",
        ],
        ClassId::Jishi => [
            "art_taiqing_vase",
            "art_guixu_gourd",
            "art_ganlin_chalice",
            "art_xuanhuang_bell",
        ],
    };
    for (aidx, aid) in art_picks.iter().enumerate() {
        let art_grade = data
            .artifact(aid)
            .map(|def| if grade > def.max_grade { def.max_grade } else { grade })
            .unwrap_or(grade);
        if let Ok(inst) = ArtifactInstance::new(
            data,
            seed.wrapping_mul(31).wrapping_add(aidx as u64 + 100),
            *aid,
            art_grade,
            12,
        ) {
            let _ = loadout.equip(data, inst, aidx);
        }
    }

    let mut u = BattleUnitInit::hero(
        UnitRef { side, slot },
        format!("{side:?}_{slot}"),
        class_id,
        cls.hero_asset_id.clone(),
        stats,
    )
    .with_artifacts(loadout);
    u.initial_rage = 85;
    u
}

fn simulate_one_battle(
    data: &GameData,
    tier: GearTier,
    battle_idx: usize,
    base_seed: u64,
) -> SingleBattleTelemetry {
    // Pair balanced 4-class compositions symmetrically across all 16 (comp_a, comp_b) matchups
    // (including mirrors & cross-archetypes) so side bias and flex-class strength are measured cleanly!
    let pair_idx = battle_idx % 16;
    let comp_a = pair_idx / 4;
    let comp_b = pair_idx % 4;
    let seed = base_seed
        ^ ((battle_idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
        ^ match tier {
            GearTier::SafeLv6 => 0x6666,
            GearTier::PotentialLv8 => 0x8888,
        };

    let mut units = Vec::with_capacity(10);
    for (slot, cid) in comp_classes(comp_a).into_iter().enumerate() {
        units.push(build_geared_unit(
            data,
            BattleSide::TeamA,
            slot as u8,
            cid,
            tier,
            seed.wrapping_add(slot as u64 * 97 + 1),
        ));
    }
    for (slot, cid) in comp_classes(comp_b).into_iter().enumerate() {
        units.push(build_geared_unit(
            data,
            BattleSide::TeamB,
            slot as u8,
            cid,
            tier,
            seed.wrapping_add(slot as u64 * 131 + 500),
        ));
    }

    let mut init = BattleInitState::new(
        battle_idx as u64 + 1,
        BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M06".into(),
        },
        seed,
        units,
    );
    init.max_turns = 28;
    let mut engine = BattleEngine::new(init, data).expect("create sim battle");
    let strat = StrategyConfig::from_profile(CombatProfile::GuildWarAllIn);

    let mut artifacts_cast = Vec::new();
    let mut turns = 0u16;
    let mut winner = None;

    for _ in 0..28 {
        if engine.is_finished() {
            break;
        }
        for side in [BattleSide::TeamA, BattleSide::TeamB] {
            let plan = TeamDecisionPlanner::decide_team_turn_with_strategy(&engine, data, side, &strat);
            for (u, act) in plan.decisions {
                let _ = engine.submit_command(u, act.command);
            }
        }
        match engine.resolve_turn(data) {
            Ok(res) => {
                turns = res.turn;
                for ev in &res.events {
                    if let BattleEvent::ArtifactCast {
                        actor, artifact_id, ..
                    } = ev
                    {
                        artifacts_cast.push((actor.side, artifact_id.clone()));
                    }
                }
                if res.finished {
                    winner = res.winner;
                    break;
                }
            }
            Err(_) => break,
        }
    }

    // If battle reached turn cap without total wipe, award victory by higher surviving total HP%
    if winner.is_none() {
        let mut hp_a = 0.0f64;
        let mut hp_b = 0.0f64;
        for slot in 0..5u8 {
            if let Some(u) = engine.unit(UnitRef {
                side: BattleSide::TeamA,
                slot,
            }) {
                if u.alive {
                    hp_a += u.hp as f64 / u.stats.hp.max(1) as f64;
                }
            }
            if let Some(u) = engine.unit(UnitRef {
                side: BattleSide::TeamB,
                slot,
            }) {
                if u.alive {
                    hp_b += u.hp as f64 / u.stats.hp.max(1) as f64;
                }
            }
        }
        if (hp_a - hp_b).abs() > 0.01 {
            winner = Some(if hp_a > hp_b {
                BattleSide::TeamA
            } else {
                BattleSide::TeamB
            });
        }
    }

    SingleBattleTelemetry {
        winner,
        turns,
        comp_a,
        comp_b,
        artifacts_cast,
    }
}

/// Run `battles` parallel 5v5 battles in `tier` and compute full class, comp, and artifact balance metrics.
pub fn run_combat_balance_sim(
    data: &GameData,
    tier: GearTier,
    battles: usize,
    base_seed: u64,
) -> CombatTierReport {
    let results: Vec<SingleBattleTelemetry> = (0..battles)
        .into_par_iter()
        .map(|idx| simulate_one_battle(data, tier, idx, base_seed))
        .collect();

    let mut team_a_wins = 0usize;
    let mut team_b_wins = 0usize;
    let mut draws = 0usize;
    let mut total_turns = 0u64;

    let mut comp_wins = [0usize; 4];
    let mut comp_games = [0usize; 4];
    let mut art_casts: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    for aid in POOL_ARTIFACTS {
        art_casts.insert(aid.to_string(), (0, 0));
    }

    let mut total_art_casts = 0u64;

    for r in &results {
        total_turns += r.turns as u64;
        match r.winner {
            Some(BattleSide::TeamA) => {
                team_a_wins += 1;
                comp_wins[r.comp_a] += 1;
            }
            Some(BattleSide::TeamB) => {
                team_b_wins += 1;
                comp_wins[r.comp_b] += 1;
            }
            None => draws += 1,
        }
        comp_games[r.comp_a] += 1;
        comp_games[r.comp_b] += 1;

        for (side, aid) in &r.artifacts_cast {
            total_art_casts += 1;
            let entry = art_casts.entry(aid.clone()).or_insert((0, 0));
            entry.0 += 1;
            if r.winner == Some(*side) {
                entry.1 += 1;
            }
        }
    }

    let decided = (team_a_wins + team_b_wins).max(1);
    let team_a_winrate_pct = (team_a_wins as f64 / decided as f64) * 100.0;
    let avg_turns = total_turns as f64 / battles.max(1) as f64;

    let mut comp_winrates_pct = BTreeMap::new();
    let mut class_winrates_pct = BTreeMap::new();
    let mut all_comps_in_band = true;

    for i in 0..4 {
        let wr = if comp_games[i] > 0 {
            (comp_wins[i] as f64 / comp_games[i] as f64) * 100.0
        } else {
            50.0
        };
        comp_winrates_pct.insert(COMP_NAMES[i].to_string(), (wr * 100.0).round() / 100.0);
        let cname = format!("{:?}", COMP_FLEX_CLASS[i]);
        class_winrates_pct.insert(cname, (wr * 100.0).round() / 100.0);
        if !(45.0..=55.0).contains(&wr) {
            all_comps_in_band = false;
        }
    }

    let mut top_artifacts = BTreeMap::new();
    for (aid, (casts, wins)) in art_casts {
        let share = if total_art_casts > 0 {
            (casts as f64 / total_art_casts as f64) * 100.0
        } else {
            0.0
        };
        let wr = if casts > 0 {
            (wins as f64 / casts as f64) * 100.0
        } else {
            0.0
        };
        let delta = if casts > 0 { wr - 50.0 } else { 0.0 };
        top_artifacts.insert(
            aid,
            ArtifactUsageStat {
                casts,
                wins_when_cast: wins,
                usage_share_pct: (share * 100.0).round() / 100.0,
                winrate_when_cast_pct: (wr * 100.0).round() / 100.0,
                win_contribution_delta_pct: (delta * 100.0).round() / 100.0,
            },
        );
    }

    let balanced_45_55_pass =
        (45.0..=55.0).contains(&team_a_winrate_pct) && all_comps_in_band;

    CombatTierReport {
        tier,
        battles_simulated: battles,
        team_a_wins,
        team_b_wins,
        draws,
        team_a_winrate_pct: (team_a_winrate_pct * 100.0).round() / 100.0,
        avg_turns: (avg_turns * 100.0).round() / 100.0,
        comp_winrates_pct,
        class_winrates_pct,
        top_artifacts,
        balanced_45_55_pass,
    }
}
