//! 六十四卦 (Hexagram Sovereign Squads & Star-Aware AI Planner) powered by `crates/xiantier`.

use game_core::battle::{unit_key, BattleEngine, EncounterRule};
use game_core::{assemble_tiered_npc_unit, BattleUnitInit};
use game_data::{ChallengeStar, ClassId, GameData};
use serde::{Deserialize, Serialize};
use shared_proto::{BattleSide, DeathExitPolicy, TalentAllocation, UnitRef};
use xiantier::{aggressiveness_factor, resolve_tier_ai_preset};

use crate::blackboard::{ActionIntent, TeamBlackboard};
use crate::budget::{ArtifactBudgetPolicy, CombatProfile};
use crate::class_ai::StrategyConfig;
use crate::features::BattleFeatures;
use crate::npc_smart::hexagram_counter::{
    pick_corpse_camp_finisher, pick_precision_rage_snipe, pick_preemptive_defense,
};
use crate::npc_smart::telemetry::PlayerTelemetryTracker;
use crate::utility::{TeamDecisionPlanner, TeamTurnPlan};

/// Canonical 六十四卦 Sovereign encounter archetypes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HexagramEncounterKind {
    /// 乾为天 · 极攻点杀卦
    QianHeaven,
    /// 坤为地 · 铁壁反制卦
    KunEarth,
    /// 水火既济 · 均衡全控卦
    JiJiHarmony,
    /// 火天大有 · 烈焰法爆卦
    DaYouBlaze,
}

impl HexagramEncounterKind {
    pub const fn title(self) -> &'static str {
        match self {
            Self::QianHeaven => "乾为天·极攻卦主",
            Self::KunEarth => "坤为地·铁壁卦主",
            Self::JiJiHarmony => "水火既济·玄衡卦主",
            Self::DaYouBlaze => "火天大有·烈焰卦主",
        }
    }
}

/// Full 10-artifact sovereign arsenal prioritized in tactical order (sliced to `star`'s artifact cap).
const SOVEREIGN_10_ARTIFACTS: [&str; 10] = [
    "art_suohun_bell",
    "art_taiqing_vase",
    "art_suxue_cup",
    "art_liangyi_mirror",
    "art_xuanhuang_bell",
    "art_guixu_gourd",
    "art_ganlin_chalice",
    "art_pojun_sword",
    "art_lihuo_lamp",
    "art_hanyu_pendant",
];

#[allow(clippy::type_complexity)]
fn hexagram_roster(
    kind: HexagramEncounterKind,
) -> [(ClassId, &'static str, &'static [(&'static str, u8)], &'static str); 5] {
    match kind {
        HexagramEncounterKind::QianHeaven => [
            (ClassId::Lingxu, "乾卦·天枢封", &[("lx_seal_artifact", 2), ("lx_speed_mastery", 3)], "pet_yunling"),
            (ClassId::Tianjian, "乾卦·龙战剑", &[("tj_single_focus", 3), ("tj_execute_fury", 2)], "pet_cangyuan_chi"),
            (ClassId::Tianjian, "乾卦·飞龙剑", &[("tj_single_focus", 3), ("tj_execute_fury", 2)], "pet_cangyuan_chi"),
            (ClassId::Xuanlei, "乾卦·九霄雷", &[("xl_single_burst", 3), ("xl_combo_surge", 2)], "pet_jiuwei_fox"),
            (ClassId::Jishi, "乾卦·玄元医", &[("js_single_heal", 3), ("js_phys_immune_ward", 2)], "pet_xuanjia_turtle"),
        ],
        HexagramEncounterKind::KunEarth => [
            (ClassId::Lingxu, "坤卦·厚德封", &[("lx_seal_medicine", 2), ("lx_speed_mastery", 3)], "pet_moyu_golem"),
            (ClassId::Tianjian, "坤卦·镇岳剑", &[("tj_guard_mastery", 2), ("tj_aoe_focus", 3)], "pet_moyu_golem"),
            (ClassId::Xuanlei, "坤卦·地火法", &[("xl_magic_ward", 2), ("xl_aoe_focus", 3)], "pet_jiuwei_fox"),
            (ClassId::Jishi, "坤卦·载物医", &[("js_phys_immune_ward", 2), ("js_single_heal", 3)], "pet_xuanjia_turtle"),
            (ClassId::Jishi, "坤卦·润泽医", &[("js_group_heal", 3), ("js_single_heal", 3)], "pet_xuanjia_turtle"),
        ],
        HexagramEncounterKind::JiJiHarmony => [
            (ClassId::Lingxu, "既济·水衡封", &[("lx_seal_artifact", 2), ("lx_speed_mastery", 3)], "pet_yunling"),
            (ClassId::Tianjian, "既济·离锋剑", &[("tj_single_focus", 3), ("tj_execute_fury", 2)], "pet_cangyuan_chi"),
            (ClassId::Xuanlei, "既济·坎雷法", &[("xl_aoe_focus", 3), ("xl_mana_burn", 2)], "pet_jiuwei_fox"),
            (ClassId::Xuanlei, "既济·业莲法", &[("xl_single_burst", 3), ("xl_combo_surge", 2)], "pet_jiuwei_fox"),
            (ClassId::Jishi, "既济·清心医", &[("js_group_heal", 3), ("js_phys_immune_ward", 2)], "pet_xuanjia_turtle"),
        ],
        HexagramEncounterKind::DaYouBlaze => [
            (ClassId::Lingxu, "大有·明曜封", &[("lx_seal_medicine", 2), ("lx_speed_mastery", 3)], "pet_yunling"),
            (ClassId::Xuanlei, "大有·赤阳法", &[("xl_aoe_focus", 3), ("xl_combo_surge", 2)], "pet_jiuwei_fox"),
            (ClassId::Xuanlei, "大有·焚天法", &[("xl_single_burst", 3), ("xl_mana_burn", 2)], "pet_jiuwei_fox"),
            (ClassId::Tianjian, "大有·破晓剑", &[("tj_aoe_focus", 3), ("tj_aoe_shred", 2)], "pet_cangyuan_chi"),
            (ClassId::Jishi, "大有·明德医", &[("js_group_heal", 3), ("js_magic_aoe_wrath", 2)], "pet_moyu_golem"),
        ],
    }
}

/// Legacy compatibility entry building peak 10-artifact 六十四卦 Sovereign squad (`7★ 甲+`).
pub fn build_hexagram_sovereign_squad(
    data: &GameData,
    kind: HexagramEncounterKind,
    side: BattleSide,
    seed: u64,
) -> Vec<BattleUnitInit> {
    build_hexagram_sovereign_squad_with_star(data, kind, ChallengeStar::Star7JiaPlus, side, seed)
}

/// Build a full 5-unit 六十四卦 Sovereign squad (`卦主 + 阳阵眼 + 阴阵眼 + 2 卦卫`, all ExitOnDeath)
/// strictly dressed, artifact-capped & pet-matched to `star`.
pub fn build_hexagram_sovereign_squad_with_star(
    data: &GameData,
    kind: HexagramEncounterKind,
    star: ChallengeStar,
    side: BattleSide,
    seed: u64,
) -> Vec<BattleUnitInit> {
    let specs = hexagram_roster(kind);
    specs
        .iter()
        .enumerate()
        .map(|(slot, &(cid, name, talents, pet_id))| {
            let allocs: Vec<TalentAllocation> = talents
                .iter()
                .map(|(id, r)| TalentAllocation {
                    talent_id: (*id).to_string(),
                    rank: *r,
                })
                .collect();
            let low_star_bps: u32 = match star.as_u8() {
                1 => 500,
                2 => 300,
                3 => 450,
                4 => 350,
                        _ => 0,
            };
            let (role_tag, role_bps, display_name) = match slot {
                0 => ("卦主", 11_000u32 + low_star_bps, format!("{name}·卦主")),
                1 => ("阳阵眼", 9_700u32 + low_star_bps, format!("{name}·阳阵眼")),
                2 => ("阴阵眼", 9_700u32 + low_star_bps, format!("{name}·阴阵眼")),
                _ => ("卦卫", 9_850u32 + low_star_bps, name.to_string()),
            };
            let unit_seed = seed ^ 0x6464_1902 ^ ((slot as u64 + 1).wrapping_mul(0xB35C_BF09));
            let mut unit = assemble_tiered_npc_unit(
                data,
                UnitRef { side, slot: slot as u8 },
                &display_name,
                cid,
                &allocs,
                &SOVEREIGN_10_ARTIFACTS,
                &[(60_000 + slot as u64, pet_id)],
                star,
                role_bps,
                unit_seed,
            )
            .expect("canonical Hexagram Sovereign unit must assemble cleanly")
            .with_death_policy(DeathExitPolicy::ExitOnDeath)
            .with_role_tag(role_tag);
            super::strip_wraith_from_npc_pets(&mut unit);
            unit
        })
        .collect()
}

/// Build the complete 六十四卦 encounter with Yin-Yang Polarity Cycle & Node Shatter Exposure rules.
pub fn build_hexagram_encounter_with_star(
    data: &GameData,
    kind: HexagramEncounterKind,
    star: ChallengeStar,
    side: BattleSide,
    seed: u64,
) -> (Vec<BattleUnitInit>, Vec<EncounterRule>, String) {
    let units = build_hexagram_sovereign_squad_with_star(data, kind, star, side, seed);
    let rules = vec![EncounterRule::HexagramPolarityCycle {
        side,
        sovereign_slot: 0,
        yang_node_slot: 1,
        yin_node_slot: 2,
        vulnerability_pct: 35,
        recast_interval: 3,
    }];
    let summary = format!(
        "【{}】阴阳极性：奇阳物免/偶阴法免，击破对应阵眼立即破盾并令卦主破卦虚弱(+35%承伤)；每3回合重铸阵眼",
        kind.title()
    );
    (units, rules, summary)
}

/// Sovereign decision engine using full peak `7★ 甲+` counter-play intensity.
pub fn decide_hexagram_sovereign_turn(
    engine: &BattleEngine,
    data: &GameData,
    side: BattleSide,
    tracker: &PlayerTelemetryTracker,
) -> TeamTurnPlan {
    decide_hexagram_sovereign_turn_with_star(
        engine,
        data,
        side,
        tracker,
        ChallengeStar::Star7JiaPlus,
    )
}

/// Star-aware 六十四卦 decision engine: enables fair public-event counter-plays strictly on `5★+`.
pub fn decide_hexagram_sovereign_turn_with_star(
    engine: &BattleEngine,
    data: &GameData,
    side: BattleSide,
    tracker: &PlayerTelemetryTracker,
    star: ChallengeStar,
) -> TeamTurnPlan {
    let preset = resolve_tier_ai_preset(data, star).ok();
    let agg = preset.as_ref().map(aggressiveness_factor).unwrap_or(1.25);
    let enable_counter = preset.as_ref().is_none_or(|p| p.enable_counter_telemetry);

    let strategy = StrategyConfig {
        profile: if enable_counter {
            CombatProfile::GuildWarAllIn
        } else {
            CombatProfile::Balanced
        },
        focus_role: None,
        aggressiveness: agg,
        artifact_budget_override: Some(ArtifactBudgetPolicy::PveFree),
        weights: crate::UtilityWeights::legacy_baseline(),
    };

    if !enable_counter {
        return TeamDecisionPlanner::decide_team_turn_with_strategy(engine, data, side, &strategy);
    }

    let features = BattleFeatures::extract(engine, data, side);
    let budget = strategy.resolve_budget(&features);
    let mut blackboard = TeamBlackboard::new();
    let mut decisions = Vec::new();

    let corpse_camp_targets: Vec<UnitRef> = features
        .alive_enemies()
        .into_iter()
        .filter(|e| {
            !e.is_pet
                && (tracker.recently_revived_opponents.contains(&e.unit_ref) || e.hp_pct <= 0.40)
        })
        .map(|e| e.unit_ref)
        .collect();

    let mut high_rage_opponents: Vec<(u16, UnitRef)> = features
        .alive_enemies()
        .into_iter()
        .filter(|e| !e.is_pet && e.rage >= 90)
        .map(|e| {
            let role_bonus: u16 = match e.class_id {
                Some(ClassId::Jishi) => 30,
                Some(ClassId::Lingxu) => 25,
                _ => 0,
            };
            (e.rage.saturating_add(role_bonus), e.unit_ref)
        })
        .collect();
    high_rage_opponents.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| unit_key(a.1).cmp(&unit_key(b.1))));

    let active_node_ref = UnitRef {
        side,
        slot: if engine.turn() % 2 == 1 { 1 } else { 2 },
    };
    let threatened_ally = features
        .unit(active_node_ref)
        .filter(|u| u.alive && !u.is_pet && u.hp_pct < 0.55)
        .map(|u| u.unit_ref)
        .or_else(|| {
            tracker
                .predicted_player_focus_on_me
                .and_then(|u| features.unit(u))
                .filter(|u| u.alive && !u.is_pet && u.hp_pct < 0.88)
                .map(|u| u.unit_ref)
        });

    for actor in features.ally_decision_order() {
        let mut best = TeamDecisionPlanner::decide_single_unit_with_strategy(
            engine,
            data,
            &features,
            &blackboard,
            budget,
            &strategy,
            actor,
        );
        let (Some(feat), Some(unit)) = (features.unit(actor), engine.unit(actor)) else {
            blackboard.commit(&best.intent);
            decisions.push((actor, best));
            continue;
        };

        if let Some(snipe) = pick_precision_rage_snipe(
            data,
            unit,
            feat,
            &high_rage_opponents,
            &blackboard,
        ) {
            if snipe.score > best.score {
                best = snipe;
            }
        }

        if !corpse_camp_targets.is_empty()
            && !feat.is_resting
            && !feat.is_sealed_all
            && matches!(feat.class_id, Some(ClassId::Tianjian | ClassId::Xuanlei) | None)
        {
            if let Some(camp) = pick_corpse_camp_finisher(
                engine,
                data,
                &features,
                &blackboard,
                actor,
                feat,
                &corpse_camp_targets,
            ) {
                if camp.score > best.score {
                    best = camp;
                }
            }
        }

        if let Some(threat_ref) = threatened_ally {
            let preserve_higher_crisis = matches!(
                best.intent,
                ActionIntent::Revive(_) | ActionIntent::CleanseAll | ActionIntent::RageDrain(_)
            );
            if !feat.is_resting && !preserve_higher_crisis {
                if let Some(ward) =
                    pick_preemptive_defense(data, unit, actor, feat, threat_ref, &blackboard)
                {
                    best = ward;
                }
            }
        }

        blackboard.commit(&best.intent);
        decisions.push((actor, best));
    }

    TeamTurnPlan {
        decisions,
        blackboard,
    }
}
