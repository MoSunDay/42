//! High-challenge Smart NPC AI for 二十八宿 (`NpcAiTier::Elite`) and 六十四卦 (`NpcAiTier::HexagramSovereign`).
//!
//! Strictly fair ("真聪明、不作弊"): `PlayerTelemetryTracker` observes ONLY public past `BattleEvent`s
//! and public battlefield state, NEVER inspecting unrevealed opponent `pending_commands`.

use std::collections::BTreeMap;

use game_core::battle::{opposite_side, unit_key, BattleEngine};
use game_core::{
    compute_character_base_stats, generate_pet, ArtifactInstance, ArtifactLoadout, BattleUnitInit,
    DeterministicRng, SkillBuild,
};
use game_data::{ClassId, GameData, Grade};
use serde::{Deserialize, Serialize};
use shared_proto::{BattleEvent, BattleSide, TalentAllocation, TurnCommand, UnitRef};

use crate::blackboard::{ActionIntent, TeamBlackboard};
use crate::budget::{ArtifactBudgetPolicy, CombatProfile};
use crate::class_ai::StrategyConfig;
use crate::features::BattleFeatures;
use crate::lethal::LethalEstimator;
use crate::utility::{ScoredAction, TeamDecisionPlanner, TeamTurnPlan};

// ============================================================================
// 1. 二十八宿 (Star Mansions — NpcAiTier::Elite)
// ============================================================================

/// 4 themed Star Mansion (二十八宿) tactical squad archetypes across the Four Symbols.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StarMansionFormation {
    /// 青龙·角木双封阵 — Dual high-speed Lingxu sealers (artifact-lock + medicine-lock)
    AzureDragonControl,
    /// 白虎·奎木双锋阵 — Dual single-target Tianjian burst + 破军双锋剑
    WhiteTigerBurst,
    /// 朱雀·翼火三雷阵 — Triple Xuanlei magic AoE + mana/rage drain
    VermilionBirdMagic,
    /// 玄武·斗木铁壁阵 — Dual Jishi (phys-immune ward + group heal) + counter-guard Tianjian
    BlackTortoiseCounter,
}

impl StarMansionFormation {
    pub const fn title(self) -> &'static str {
        match self {
            Self::AzureDragonControl => "青龙·角木双封阵",
            Self::WhiteTigerBurst => "白虎·奎木双锋阵",
            Self::VermilionBirdMagic => "朱雀·翼火三雷阵",
            Self::BlackTortoiseCounter => "玄武·斗木铁壁阵",
        }
    }

    pub fn strategy_config(self) -> StrategyConfig {
        match self {
            Self::AzureDragonControl => StrategyConfig::from_profile(CombatProfile::Balanced)
                .with_focus_role(ClassId::Jishi)
                .with_aggressiveness(1.05),
            Self::WhiteTigerBurst => StrategyConfig::from_profile(CombatProfile::GuildWarAllIn)
                .with_focus_role(ClassId::Xuanlei)
                .with_aggressiveness(1.30),
            Self::VermilionBirdMagic => StrategyConfig::from_profile(CombatProfile::GuildWarAllIn)
                .with_aggressiveness(1.25),
            Self::BlackTortoiseCounter => StrategyConfig::from_profile(CombatProfile::Conservative)
                .with_aggressiveness(0.85),
        }
    }
}

/// Spawn a complete themed 5-hero + 5-pet 二十八宿 (`NpcAiTier::Elite`) NPC squad.
pub fn build_star_mansion_squad(
    data: &GameData,
    formation: StarMansionFormation,
    side: BattleSide,
    seed: u64,
) -> Vec<BattleUnitInit> {
    let mut rng = DeterministicRng::new(seed ^ 0x2828_1901);
    #[allow(clippy::type_complexity)]
    let specs: [(ClassId, &str, &[(&str, u8)], &[&str], &str); 5] = match formation {
        StarMansionFormation::AzureDragonControl => [
            (
                ClassId::Lingxu,
                "角木蛟·禁器封",
                &[("lx_seal_artifact", 2), ("lx_speed_mastery", 3)],
                &["art_suohun_bell", "art_chengfeng_seal", "art_hanyu_pendant"],
                "pet_yunling",
            ),
            (
                ClassId::Lingxu,
                "亢金龙·断药封",
                &[("lx_seal_medicine", 2), ("lx_speed_mastery", 3)],
                &["art_suohun_bell", "art_xuanshuang_seal", "art_songfeng_fan"],
                "pet_yunling",
            ),
            (
                ClassId::Tianjian,
                "氐土貉·孤锋剑",
                &[("tj_single_focus", 3), ("tj_execute_fury", 2)],
                &["art_pojun_sword", "art_guanri_cone"],
                "pet_cangyuan_chi",
            ),
            (
                ClassId::Xuanlei,
                "房日兔·玄雷使",
                &[("xl_aoe_focus", 3), ("xl_mana_burn", 2)],
                &["art_lihuo_lamp", "art_liangyi_mirror"],
                "pet_jiuwei_fox",
            ),
            (
                ClassId::Jishi,
                "心月狐·灵医",
                &[("js_group_heal", 3), ("js_phys_immune_ward", 2)],
                &["art_taiqing_vase", "art_ganlin_chalice", "art_fanhun_talisman"],
                "pet_xuanjia_turtle",
            ),
        ],
        StarMansionFormation::WhiteTigerBurst => [
            (
                ClassId::Lingxu,
                "奎木狼·先手封",
                &[("lx_seal_medicine", 2), ("lx_speed_mastery", 3)],
                &["art_suohun_bell", "art_suiyue_hammer"],
                "pet_yunling",
            ),
            (
                ClassId::Tianjian,
                "娄金狗·绝锋剑",
                &[("tj_single_focus", 3), ("tj_execute_fury", 2)],
                &["art_pojun_sword", "art_guanri_cone", "art_cangqiong_drum"],
                "pet_cangyuan_chi",
            ),
            (
                ClassId::Tianjian,
                "胃土雉·破军剑",
                &[("tj_single_focus", 3), ("tj_aoe_shred", 2)],
                &["art_pojun_sword", "art_chixiao_banner"],
                "pet_cangyuan_chi",
            ),
            (
                ClassId::Xuanlei,
                "昴日鸡·业莲法",
                &[("xl_single_burst", 3), ("xl_combo_surge", 2)],
                &["art_lihuo_lamp"],
                "pet_jiuwei_fox",
            ),
            (
                ClassId::Jishi,
                "毕月乌·救世医",
                &[("js_single_heal", 3), ("js_phys_immune_ward", 2)],
                &["art_taiqing_vase", "art_fanhun_talisman", "art_xuanhuang_bell"],
                "pet_moyu_golem",
            ),
        ],
        StarMansionFormation::VermilionBirdMagic => [
            (
                ClassId::Lingxu,
                "井木犴·控场封",
                &[("lx_seal_artifact", 2), ("lx_speed_mastery", 3)],
                &["art_suohun_bell", "art_fuyao_flag"],
                "pet_yunling",
            ),
            (
                ClassId::Xuanlei,
                "鬼金羊·九天法",
                &[("xl_aoe_focus", 3), ("xl_combo_surge", 2)],
                &["art_lihuo_lamp", "art_liangyi_mirror"],
                "pet_jiuwei_fox",
            ),
            (
                ClassId::Xuanlei,
                "柳土獐·噬灵法",
                &[("xl_aoe_focus", 3), ("xl_mana_burn", 2)],
                &["art_lihuo_lamp"],
                "pet_jiuwei_fox",
            ),
            (
                ClassId::Xuanlei,
                "星日马·焚天法",
                &[("xl_single_burst", 3), ("xl_magic_ward", 2)],
                &["art_lihuo_lamp", "art_suxue_cup"],
                "pet_jiuwei_fox",
            ),
            (
                ClassId::Jishi,
                "张月鹿·甘霖医",
                &[("js_group_heal", 3), ("js_magic_aoe_wrath", 2)],
                &["art_taiqing_vase", "art_ganlin_chalice", "art_fanhun_talisman"],
                "pet_xuanjia_turtle",
            ),
        ],
        StarMansionFormation::BlackTortoiseCounter => [
            (
                ClassId::Lingxu,
                "斗木獬·守御封",
                &[("lx_seal_artifact", 2), ("lx_thunder_focus", 3)],
                &["art_suohun_bell", "art_jinglei_drum", "art_zhenyue_seal"],
                "pet_moyu_golem",
            ),
            (
                ClassId::Tianjian,
                "牛金牛·不动剑",
                &[("tj_guard_mastery", 2), ("tj_aoe_focus", 3)],
                &["art_xuanhuang_bell", "art_pojun_sword"],
                "pet_moyu_golem",
            ),
            (
                ClassId::Xuanlei,
                "女土蝠·玄盾法",
                &[("xl_magic_ward", 2), ("xl_aoe_focus", 3)],
                &["art_liangyi_mirror", "art_lihuo_lamp"],
                "pet_xuanjia_turtle",
            ),
            (
                ClassId::Jishi,
                "虚日鼠·御兵医",
                &[("js_phys_immune_ward", 2), ("js_single_heal", 3)],
                &["art_xuanhuang_bell", "art_taiqing_vase", "art_fanhun_talisman"],
                "pet_moyu_golem",
            ),
            (
                ClassId::Jishi,
                "危月燕·济世医",
                &[("js_group_heal", 3), ("js_single_heal", 3)],
                &["art_liangyi_mirror", "art_ganlin_chalice", "art_guixu_gourd"],
                "pet_xuanjia_turtle",
            ),
        ],
    };

    specs
        .iter()
        .enumerate()
        .map(|(slot, &(cid, name, talents, arts, pet_id))| {
            let mut stats = compute_character_base_stats(data, cid).unwrap();
            // Elite Star Mansion slight stat boost (without exceeding fair challenge curves)
            stats.hp = (stats.hp as f32 * 1.25).round() as u32;
            stats.patk = (stats.patk as f32 * 1.12).round() as u32;
            stats.matk = (stats.matk as f32 * 1.12).round() as u32;
            let cls = data.class(cid).unwrap();
            let allocs: Vec<TalentAllocation> = talents
                .iter()
                .map(|(id, r)| TalentAllocation {
                    talent_id: (*id).to_string(),
                    rank: *r,
                })
                .collect();
            let build = SkillBuild::validate_and_create(data, cid, &allocs).unwrap();
            let mut loadout = ArtifactLoadout::new();
            for (a_idx, &aid) in arts.iter().enumerate() {
                let spec = data.artifact(aid).unwrap();
                let inst = ArtifactInstance::new(
                    data,
                    10_000 + (slot as u64) * 100 + a_idx as u64,
                    aid,
                    spec.max_grade,
                    10,
                )
                .unwrap();
                loadout.equip(data, inst, a_idx).unwrap();
            }
            let pet = generate_pet(data, 20_000 + slot as u64, pet_id, Grade::Yi, &mut rng).unwrap();
            let mut u = BattleUnitInit::hero(
                UnitRef {
                    side,
                    slot: slot as u8,
                },
                name,
                cid,
                cls.hero_asset_id.clone(),
                stats,
            )
            .with_build(build)
            .with_artifacts(loadout)
            .with_pet_roster(vec![pet]);
            u.initial_rage = 65;
            u
        })
        .collect()
}

pub fn decide_star_mansion_turn(
    engine: &BattleEngine,
    data: &GameData,
    side: BattleSide,
    formation: StarMansionFormation,
) -> TeamTurnPlan {
    TeamDecisionPlanner::decide_team_turn_with_strategy(
        engine,
        data,
        side,
        &formation.strategy_config(),
    )
}

// ============================================================================
// 2. 六十四卦 (Hexagram Sovereign — NpcAiTier::HexagramSovereign) + Fair Counter-Observer
// ============================================================================

/// Fair public-event telemetry tracker for 六十四卦 sovereign AI.
/// Observes ONLY past `BattleEvent`s — NEVER accesses unrevealed opponent pending commands.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlayerTelemetryTracker {
    pub last_observed_turn: u16,
    /// Player units revived on the most recent turn (prime corpse-camp targets next turn!).
    pub recently_revived_opponents: Vec<UnitRef>,
    /// Publicly estimated rage per opponent unit observed from `RageChanged` events.
    pub observed_opponent_rage_delta: BTreeMap<(u8, u8), i32>,
    /// Cumulative damage dealt by opponent to each of my units on the last turn.
    pub last_turn_damage_taken_by_my_units: BTreeMap<(u8, u8), u32>,
    /// My NPC unit that absorbed the heaviest player focus-fire last turn (pre-emptive shield/protect!).
    pub predicted_player_focus_on_me: Option<UnitRef>,
    /// Opponent units observed acting fastest in prior turn (threat-tracking).
    pub observed_opponent_speed_order: Vec<UnitRef>,
}

impl PlayerTelemetryTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed ONLY the public `BattleEvent` stream from the just-finished turn.
    pub fn observe_turn(&mut self, my_side: BattleSide, turn: u16, events: &[BattleEvent]) {
        let opp_side = opposite_side(my_side);
        self.last_observed_turn = turn;
        self.recently_revived_opponents.clear();
        self.last_turn_damage_taken_by_my_units.clear();
        self.observed_opponent_speed_order.clear();

        for ev in events {
            match ev {
                BattleEvent::Revived { target, .. } if target.side == opp_side => {
                    if !self.recently_revived_opponents.contains(target) {
                        self.recently_revived_opponents.push(*target);
                    }
                }
                BattleEvent::DamageDealt {
                    actor,
                    target,
                    amount,
                    shield_absorbed,
                    ..
                } => {
                    if actor.side == opp_side
                        && !self.observed_opponent_speed_order.contains(actor)
                    {
                        self.observed_opponent_speed_order.push(*actor);
                    }
                    if target.side == my_side && actor.side == opp_side {
                        let entry = self
                            .last_turn_damage_taken_by_my_units
                            .entry(unit_key(*target))
                            .or_insert(0);
                        *entry = entry
                            .saturating_add(*amount)
                            .saturating_add(*shield_absorbed);
                    }
                }
                BattleEvent::SkillCast { actor, .. } | BattleEvent::ArtifactCast { actor, .. }
                    if actor.side == opp_side =>
                {
                    if !self.observed_opponent_speed_order.contains(actor) {
                        self.observed_opponent_speed_order.push(*actor);
                    }
                }
                BattleEvent::RageChanged { target, delta } if target.side == opp_side => {
                    let entry = self
                        .observed_opponent_rage_delta
                        .entry(unit_key(*target))
                        .or_insert(0);
                    *entry = entry.saturating_add(*delta as i32);
                }
                _ => {}
            }
        }

        // Identify which of our units suffered the heaviest player focus last turn
        self.predicted_player_focus_on_me = self
            .last_turn_damage_taken_by_my_units
            .iter()
            .max_by_key(|(_, &dmg)| dmg)
            .and_then(|(&(side_ord, slot), &dmg)| {
                if dmg > 0 {
                    let side = if side_ord == 0 {
                        BattleSide::TeamA
                    } else {
                        BattleSide::TeamB
                    };
                    Some(UnitRef { side, slot })
                } else {
                    None
                }
            });
    }
}

/// Canonical 六十四卦 Sovereign encounter archetypes (full 10-slot artifact arsenals on all 5 NPCs).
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

/// Full 10-artifact sovereign arsenal equipped on every 六十四卦 NPC hero.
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

/// Build a full 5-hero + 5-pet 六十四卦 (`NpcAiTier::HexagramSovereign`) encounter where every hero
/// carries a complete **10-slot tactic artifact loadout** and optimized 6-point specialization build.
pub fn build_hexagram_sovereign_squad(
    data: &GameData,
    kind: HexagramEncounterKind,
    side: BattleSide,
    seed: u64,
) -> Vec<BattleUnitInit> {
    let mut rng = DeterministicRng::new(seed ^ 0x6464_1902);
    #[allow(clippy::type_complexity)]
    let specs: [(ClassId, &str, &[(&str, u8)], &str); 5] = match kind {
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
    };

    specs
        .iter()
        .enumerate()
        .map(|(slot, &(cid, name, talents, pet_id))| {
            let mut stats = compute_character_base_stats(data, cid).unwrap();
            stats.hp = (stats.hp as f32 * 1.45).round() as u32;
            stats.mp = (stats.mp as f32 * 1.35).round() as u32;
            stats.patk = (stats.patk as f32 * 1.20).round() as u32;
            stats.matk = (stats.matk as f32 * 1.20).round() as u32;
            stats.spd = (stats.spd as f32 * 1.08).round() as u32;

            let cls = data.class(cid).unwrap();
            let allocs: Vec<TalentAllocation> = talents
                .iter()
                .map(|(id, r)| TalentAllocation {
                    talent_id: (*id).to_string(),
                    rank: *r,
                })
                .collect();
            let build = SkillBuild::validate_and_create(data, cid, &allocs).unwrap();

            // Full 10-slot artifact arsenal!
            let mut loadout = ArtifactLoadout::new();
            for (a_idx, &aid) in SOVEREIGN_10_ARTIFACTS.iter().enumerate() {
                let spec = data.artifact(aid).unwrap();
                let inst = ArtifactInstance::new(
                    data,
                    50_000 + (slot as u64) * 100 + a_idx as u64,
                    aid,
                    spec.max_grade,
                    15,
                )
                .unwrap();
                loadout.equip(data, inst, a_idx).unwrap();
            }

            let pet = generate_pet(data, 60_000 + slot as u64, pet_id, Grade::Jia, &mut rng).unwrap();
            let mut u = BattleUnitInit::hero(
                UnitRef {
                    side,
                    slot: slot as u8,
                },
                name,
                cid,
                cls.hero_asset_id.clone(),
                stats,
            )
            .with_build(build)
            .with_artifacts(loadout)
            .with_pet_roster(vec![pet]);
            u.initial_rage = 90;
            u
        })
        .collect()
}

/// Sovereign decision engine for 六十四卦 (`NpcAiTier::HexagramSovereign`).
/// Combines `BattleFeatures`, `TeamBlackboard`, and fair `PlayerTelemetryTracker` counter-plays
/// (precision `锁魂镇岳铃` rage sniping, coordinated corpse-camping, and pre-emptive defense).
pub fn decide_hexagram_sovereign_turn(
    engine: &BattleEngine,
    data: &GameData,
    side: BattleSide,
    tracker: &PlayerTelemetryTracker,
) -> TeamTurnPlan {
    let features = BattleFeatures::extract(engine, data, side);
    let strategy = StrategyConfig {
        profile: CombatProfile::GuildWarAllIn,
        focus_role: None,
        aggressiveness: 1.25,
        artifact_budget_override: Some(ArtifactBudgetPolicy::PveFree),
        weights: crate::UtilityWeights::legacy_baseline(),
    };
    let budget = strategy.resolve_budget(&features);
    let mut blackboard = TeamBlackboard::new();
    let mut decisions = Vec::new();

    // Identify corpse-camp targets (recently revived OR fragile player heroes <= 40% HP)
    let corpse_camp_targets: Vec<UnitRef> = features
        .alive_enemies()
        .into_iter()
        .filter(|e| {
            !e.is_pet
                && (tracker.recently_revived_opponents.contains(&e.unit_ref) || e.hp_pct <= 0.40)
        })
        .map(|e| e.unit_ref)
        .collect();

    // Identify high-rage player targets poised to drop major artifacts (>= 90 rage)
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

    // Identify our threatened NPC unit needing pre-emptive protection / shield
    let threatened_ally = tracker
        .predicted_player_focus_on_me
        .and_then(|u| features.unit(u))
        .filter(|f| f.alive && !f.is_pet && f.hp_pct < 0.72)
        .map(|f| f.unit_ref);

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

        let Some(feat) = features.unit(actor) else {
            blackboard.commit(&best.intent);
            decisions.push((actor, best));
            continue;
        };
        let Some(unit) = engine.unit(actor) else {
            blackboard.commit(&best.intent);
            decisions.push((actor, best));
            continue;
        };

        // 1. Sovereign Counter-Play A: Precision 锁魂镇岳铃 rage-snipe on high-rage player support/healer!
        if !feat.is_pet
            && !feat.is_resting
            && !feat.is_sealed_all
            && !feat.is_sealed_artifact
            && matches!(feat.class_id, Some(ClassId::Lingxu | ClassId::Jishi))
            && best.score < 160.0
        {
            if let Some(bell_slot) = (0..10u8).find(|&s| {
                unit.artifacts
                    .get(s as usize)
                    .is_some_and(|a| a.artifact_id == "art_suohun_bell")
            }) {
                let bell_cost = data
                    .artifact("art_suohun_bell")
                    .map(|s| s.rage_cost)
                    .unwrap_or(40);
                if unit.rage >= bell_cost {
                    if let Some(&(_, rage_tgt)) = high_rage_opponents
                        .iter()
                        .find(|(_, u)| !blackboard.is_rage_drain_planned(*u))
                    {
                        best = ScoredAction {
                            command: TurnCommand::UseArtifact {
                                artifact_slot: bell_slot,
                                target: rage_tgt,
                            },
                            score: 168.0,
                            reason: "hexagram_precision_rage_snipe",
                            intent: ActionIntent::RageDrain(rage_tgt),
                        };
                    }
                }
            }
        }

        // 2. Sovereign Counter-Play B: Coordinated Corpse-Camp (合火守尸) on revived / fragile player!
        if !corpse_camp_targets.is_empty()
            && !feat.is_resting
            && !feat.is_sealed_all
            && matches!(feat.class_id, Some(ClassId::Tianjian | ClassId::Xuanlei) | None)
        {
            if let Some(camp_cand) = pick_corpse_camp_finisher(
                engine,
                data,
                &features,
                &blackboard,
                actor,
                feat,
                &corpse_camp_targets,
            ) {
                if camp_cand.score > best.score {
                    best = camp_cand;
                }
            }
        }

        // 3. Sovereign Counter-Play C: Pre-emptive shield / phys-immune / pet Protect on focused NPC!
        if let Some(threat_ref) = threatened_ally {
            if !feat.is_resting && best.score < 135.0 {
                if feat.is_pet
                    && threat_ref != actor
                    && (unit.has_pet_trait("guardian_shield") || unit.has_pet_trait("iron_shell"))
                    && !blackboard.planned_phys_immune_targets.contains(&threat_ref)
                {
                    best = ScoredAction {
                        command: TurnCommand::Protect { ally: threat_ref },
                        score: 138.0,
                        reason: "hexagram_pet_preemptive_protect",
                        intent: ActionIntent::PhysWard(Some(threat_ref)),
                    };
                } else if feat.class_id == Some(ClassId::Jishi)
                    && !feat.is_sealed_all
                    && !feat.is_sealed_magic
                    && !blackboard.planned_phys_immune_targets.contains(&threat_ref)
                {
                    if unit.talent_rank("js_phys_immune_ward") > 0
                        && unit.mp >= data.skill("jishi_phys_ward").map(|s| s.mp_cost).unwrap_or(125)
                    {
                        best = ScoredAction {
                            command: TurnCommand::UseSkill {
                                skill_id: "jishi_phys_ward".into(),
                                target: threat_ref,
                            },
                            score: 142.0,
                            reason: "hexagram_jishi_preemptive_phys_immune",
                            intent: ActionIntent::PhysWard(Some(threat_ref)),
                        };
                    } else if unit.mp
                        >= data
                            .skill("jishi_shield_heal")
                            .map(|s| s.mp_cost)
                            .unwrap_or(95)
                    {
                        best = ScoredAction {
                            command: TurnCommand::UseSkill {
                                skill_id: "jishi_shield_heal".into(),
                                target: threat_ref,
                            },
                            score: 136.0,
                            reason: "hexagram_jishi_preemptive_shield",
                            intent: ActionIntent::SingleHeal {
                                target: threat_ref,
                                expected_heal: 900,
                            },
                        };
                    }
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

fn pick_corpse_camp_finisher(
    engine: &BattleEngine,
    data: &GameData,
    features: &BattleFeatures,
    blackboard: &TeamBlackboard,
    actor: UnitRef,
    feat: &crate::features::UnitFeature,
    corpse_targets: &[UnitRef],
) -> Option<ScoredAction> {
    let unit = engine.unit(actor)?;
    let target = corpse_targets
        .iter()
        .copied()
        .find(|&t| {
            let ehp = features.unit(t).map(|u| u.effective_ehp()).unwrap_or(0);
            blackboard.planned_damage_on(t) < ehp.saturating_add(400)
        })
        .unwrap_or(corpse_targets[0]);

    // Prefer zero-rest burst artifact (破军双锋剑 / 离火双曜灯) or reliable skill (破空孤星 / 九天玄雷 / 赤阳业莲)
    if !feat.is_pet && !feat.is_sealed_artifact {
        let preferred_art = if feat.class_id == Some(ClassId::Tianjian) {
            "art_pojun_sword"
        } else {
            "art_lihuo_lamp"
        };
        if let Some(slot) = (0..10u8).find(|&s| {
            unit.artifacts
                .get(s as usize)
                .is_some_and(|a| a.artifact_id == preferred_art)
        }) {
            if let Some(spec) = data.artifact(preferred_art) {
                if unit.rage >= spec.rage_cost {
                    let est = LethalEstimator::estimate_artifact(
                        engine,
                        features,
                        blackboard,
                        actor,
                        target,
                        spec,
                    );
                    if est.expected_damage > 0 {
                        return Some(ScoredAction {
                            command: TurnCommand::UseArtifact {
                                artifact_slot: slot,
                                target,
                            },
                            score: 156.0,
                            reason: "hexagram_corpse_camp_artifact",
                            intent: ActionIntent::FocusDamage {
                                target,
                                expected_dmg: est.expected_damage,
                            },
                        });
                    }
                }
            }
        }
    }

    if !feat.is_pet && !feat.is_sealed_magic {
        let skill_id = match feat.class_id {
            Some(ClassId::Tianjian) => "tianjian_pierce_star",
            Some(ClassId::Xuanlei) => "xuanlei_sky_thunder",
            _ => return None,
        };
        if let Some(sk) = data.skill(skill_id) {
            if unit.mp >= sk.mp_cost {
                let est = LethalEstimator::estimate_skill(
                    engine,
                    data,
                    features,
                    blackboard,
                    actor,
                    target,
                    sk,
                );
                if est.expected_damage > 0 {
                    return Some(ScoredAction {
                        command: TurnCommand::UseSkill {
                            skill_id: sk.id.clone(),
                            target,
                        },
                        score: 148.0,
                        reason: "hexagram_corpse_camp_skill",
                        intent: ActionIntent::FocusDamage {
                            target,
                            expected_dmg: est.expected_damage,
                        },
                    });
                }
            }
        }
    }

    if feat.is_pet {
        let est = LethalEstimator::estimate_basic_attack(engine, features, blackboard, actor, target);
        if est.expected_damage > 0 {
            return Some(ScoredAction {
                command: TurnCommand::BasicAttack { target },
                score: 140.0,
                reason: "hexagram_pet_corpse_camp",
                intent: ActionIntent::FocusDamage {
                    target,
                    expected_dmg: est.expected_damage,
                },
            });
        }
    }
    None
}
