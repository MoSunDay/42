//! Engineered 4-class auto-combat tactical modifiers (`Lingxu`, `Tianjian`, `Xuanlei`, `Jishi`)
//! and user/CLI-configurable `StrategyConfig`.

use game_core::battle::{has_status, BattleEngine};
use game_data::{ArtifactSpec, ClassId, SkillSpec};
use serde::{Deserialize, Serialize};
use shared_proto::{TurnCommand, UnitRef};

use crate::blackboard::{ActionIntent, TeamBlackboard};
use crate::budget::{ArtifactBudgetPolicy, CombatProfile};
use crate::features::{BattleFeatures, UnitFeature};
use crate::party_tactics::shape_candidate_for_party_effects;
use crate::utility::ScoredAction;
use crate::weights::UtilityWeights;

/// Tactical preset configurable by clients, `xianmeng-cli`, and OpenCoder agents before/during combat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrategyConfig {
    pub profile: CombatProfile,
    /// Optional enemy class to prioritize for focus-fire / sealing (e.g., `Some(ClassId::Jishi)`).
    pub focus_role: Option<ClassId>,
    /// Offense vs defense weight scalar (`0.5..=1.5`; Conservative=0.75, Balanced=1.0, GuildWarAllIn=1.35).
    pub aggressiveness: f32,
    /// Optional explicit override for PVP/PVE artifact charge consumption policy.
    pub artifact_budget_override: Option<ArtifactBudgetPolicy>,
    /// Tunable tactical scoring weights (defaults to `UtilityWeights::legacy_baseline()`).
    #[serde(default)]
    pub weights: UtilityWeights,
}

impl StrategyConfig {
    pub fn from_profile(profile: CombatProfile) -> Self {
        let aggressiveness = match profile {
            CombatProfile::Conservative => 0.75,
            CombatProfile::Balanced => 1.00,
            CombatProfile::GuildWarAllIn => 1.35,
        };
        Self {
            profile,
            focus_role: None,
            aggressiveness,
            artifact_budget_override: None,
            weights: UtilityWeights::legacy_baseline(),
        }
    }

    pub fn with_weights(mut self, weights: UtilityWeights) -> Self {
        self.weights = weights;
        self
    }

    pub fn calibrated(profile: CombatProfile) -> Self {
        Self::from_profile(profile).with_weights(UtilityWeights::calibrated_v1())
    }

    pub fn with_focus_role(mut self, role: ClassId) -> Self {
        self.focus_role = Some(role);
        self
    }

    pub fn with_aggressiveness(mut self, agg: f32) -> Self {
        self.aggressiveness = agg.clamp(0.50, 1.50);
        self
    }

    pub fn resolve_budget(&self, features: &BattleFeatures) -> ArtifactBudgetPolicy {
        self.artifact_budget_override
            .unwrap_or_else(|| ArtifactBudgetPolicy::for_context(&features.context, self.profile))
    }
}

impl Default for StrategyConfig {
    fn default() -> Self {
        Self::from_profile(CombatProfile::Balanced)
    }
}

/// Apply class-specific engineering heuristics & `StrategyConfig` adjustments to all scored candidates.
pub fn refine_candidates_for_class(
    engine: &BattleEngine,
    data: &game_data::GameData,
    features: &BattleFeatures,
    blackboard: &TeamBlackboard,
    strategy: &StrategyConfig,
    actor: UnitRef,
    candidates: &mut Vec<ScoredAction>,
) {
    let (Some(feat), Some(unit)) = (features.unit(actor), engine.unit(actor)) else {
        return;
    };

    // Inject class-specific tactical actions that depend on multi-condition situational triggers
    if let Some(cid) = feat.class_id {
        match cid {
            ClassId::Lingxu => {
                inject_lingxu_tactics(engine, data, features, blackboard, strategy, actor, feat, candidates);
            }
            ClassId::Tianjian => {
                inject_tianjian_tactics(engine, data, features, blackboard, strategy, actor, feat, candidates);
            }
            ClassId::Xuanlei => {
                inject_xuanlei_tactics(engine, data, features, blackboard, strategy, actor, feat, candidates);
            }
            ClassId::Jishi => {
                inject_jishi_five_tier_crisis(engine, data, features, blackboard, strategy, actor, feat, candidates);
            }
        }
    }

    // Apply StrategyConfig global weights (focus_role + aggressiveness + class-specific score shaping)
    for cand in candidates.iter_mut() {
        // 1. Focus-role targeting boost
        if let Some(focus_cls) = strategy.focus_role {
            let target_opt = match &cand.command {
                TurnCommand::BasicAttack { target }
                | TurnCommand::UseSkill { target, .. }
                | TurnCommand::UseArtifact { target, .. } => Some(*target),
                _ => None,
            };
            if let Some(t_ref) = target_opt {
                if t_ref.side == features.enemy_side
                    && features
                        .unit(t_ref)
                        .and_then(|u| u.class_id)
                        == Some(focus_cls)
                {
                    cand.score += 36.0;
                }
            }
        }

        // 2. Aggressiveness scalar: boosts offense/burst/seals, scales defense inversely
        match &cand.intent {
            ActionIntent::FocusDamage { .. } | ActionIntent::AoEDamage => {
                cand.score *= strategy.aggressiveness;
            }
            ActionIntent::Defend | ActionIntent::PhysWard(_) | ActionIntent::MagicWard => {
                cand.score *= (2.0 - strategy.aggressiveness).clamp(0.65, 1.35);
            }
            _ => {}
        }

        // 3. Party-effect awareness: exploit fragile Offense/Speed heroes, avoid low-value DamageReduction hits
        shape_candidate_for_party_effects(engine, features, cand);

        // 3. Class-specific skill/artifact fine-tuning
        if let Some(cid) = feat.class_id {
            match cid {
                ClassId::Lingxu => tune_lingxu_candidate(features, unit, cand),
                ClassId::Tianjian => tune_tianjian_candidate(features, unit, cand),
                ClassId::Xuanlei => tune_xuanlei_candidate(features, unit, cand),
                ClassId::Jishi => tune_jishi_candidate(features, unit, cand),
            }
        }
    }
}

// ============================================================================
// 1. 封系 · 灵虚宫 (Lingxu): Rage-drain > Ally Cleanse > Threat-Ranked Seal > Shred/Finish
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn inject_lingxu_tactics(
    engine: &BattleEngine,
    data: &game_data::GameData,
    features: &BattleFeatures,
    blackboard: &TeamBlackboard,
    strategy: &StrategyConfig,
    actor: UnitRef,
    feat: &UnitFeature,
    out: &mut Vec<ScoredAction>,
) {
    let Some(unit) = engine.unit(actor) else {
        return;
    };
    let budget = strategy.resolve_budget(features);

    // Priority 1: Snipe enemy rage >= 70 using 锁魂镇岳铃 before they drop a major artifact!
    if !feat.is_sealed_all && !feat.is_sealed_artifact {
        for slot_idx in 0..10u8 {
            if let Some(inst) = unit.artifacts.get(slot_idx as usize) {
                if inst.artifact_id == "art_suohun_bell" {
                    if let Some(spec) = data.artifact(&inst.artifact_id) {
                        let charge_ok = !features.context.is_pvp() || inst.charges >= 1;
                        if unit.rage >= spec.rage_cost && charge_ok {
                            let min_rage = strategy.weights.rage_snipe_min_rage;
                            for enemy in features.alive_enemies() {
                                if enemy.is_pet
                                    || enemy.rage < min_rage
                                    || blackboard.is_rage_drain_planned(enemy.unit_ref)
                                {
                                    continue;
                                }
                                let is_urgent = enemy.rage >= 110
                                    || matches!(enemy.class_id, Some(ClassId::Jishi | ClassId::Lingxu));
                                let raw = (104.0 + (enemy.rage as f32 - 70.0) * 0.45
                                    + if is_urgent { 16.0 } else { 0.0 })
                                    * strategy.weights.rage_snipe_scale;
                                let score = raw - budget.charge_penalty(inst.charges, is_urgent);
                                if score >= budget.min_utility_threshold() {
                                    out.push(ScoredAction {
                                        command: TurnCommand::UseArtifact {
                                            artifact_slot: slot_idx,
                                            target: enemy.unit_ref,
                                        },
                                        score,
                                        reason: "lingxu_snipe_rage_bell",
                                        intent: ActionIntent::RageDrain(enemy.unit_ref),
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Priority 2: Emergency ally cleanse if our healer or main DPS is sealed
    if !feat.is_sealed_all && !feat.is_sealed_magic {
        if let Some(skill) = data.skill("lingxu_chengxin_cleanse") {
            if unit.mp >= skill.mp_cost {
                for ally in features.alive_allies() {
                    if ally.is_pet
                        || !ally.is_any_sealed()
                        || blackboard.is_cleanse_planned(ally.unit_ref)
                    {
                        continue;
                    }
                    let prio = match ally.class_id {
                        Some(ClassId::Jishi) => 128.0,
                        Some(ClassId::Tianjian | ClassId::Xuanlei) => 118.0,
                        _ => 98.0,
                    };
                    out.push(ScoredAction {
                        command: TurnCommand::UseSkill {
                            skill_id: skill.id.clone(),
                            target: ally.unit_ref,
                        },
                        score: prio,
                        reason: "lingxu_emergency_cleanse",
                        intent: ActionIntent::Cleanse(ally.unit_ref),
                    });
                }
            }
        }
    }
}

fn tune_lingxu_candidate(
    features: &BattleFeatures,
    unit: &game_core::BattleUnit,
    cand: &mut ScoredAction,
) {
    if let TurnCommand::UseSkill { skill_id, target } = &cand.command {
        let Some(enemy) = features.unit(*target) else {
            return;
        };
        if enemy.side != features.enemy_side {
            return;
        }
        match skill_id.as_str() {
            "lingxu_fengshen_seal" => {
                // Threat ranking: unacted fast sealer > high-rage support/healer > un-resting DPS
                cand.score += lingxu_seal_threat_bonus(features, enemy);
                if unit.talent_rank("lx_seal_artifact") > 0 && enemy.rage >= 70 {
                    cand.score += 18.0; // Artifact-lock route counters rage holders!
                }
                if unit.talent_rank("lx_seal_medicine") > 0 && enemy.hp_pct < 0.60 {
                    cand.score += 18.0; // Medicine-lock route shuts down recovery on focus targets!
                }
                if matches!(enemy.class_id, Some(ClassId::Xuanlei | ClassId::Jishi | ClassId::Lingxu))
                {
                    cand.score += 10.0;
                }
            }
            "lingxu_suomai_seal" => {
                cand.score += lingxu_seal_threat_bonus(features, enemy);
                // Double-seal preferred against pure physical Tianjian who could still basic-attack
                if enemy.class_id == Some(ClassId::Tianjian) && !enemy.is_resting {
                    cand.score += 16.0;
                }
            }
            "lingxu_mishen_chaos" => {
                cand.score += lingxu_seal_threat_bonus(features, enemy) - 4.0;
                if enemy.class_id == Some(ClassId::Tianjian) && enemy.effective_patk > 700.0 {
                    cand.score += 12.0; // Confused high-PATK sword may swing into own teammates
                }
            }
            "lingxu_taiyi_thunder" => {
                if enemy.is_any_sealed() {
                    cand.score += 20.0 + 6.0 * unit.talent_rank("lx_thunder_focus") as f32;
                }
            }
            "lingxu_shigu_mark"
                if enemy.is_any_sealed() && !enemy.has_debuff => {
                    cand.score += 14.0 + 5.0 * unit.talent_rank("lx_thunder_focus") as f32;
                }
            _ => {}
        }
    }
}

fn lingxu_seal_threat_bonus(features: &BattleFeatures, enemy: &UnitFeature) -> f32 {
    let mut bonus = 0.0f32;
    if enemy.class_id == Some(ClassId::Lingxu) {
        bonus += 24.0; // Enemy fast sealer is #1 seal priority
    } else if enemy.rage >= 70 && matches!(enemy.class_id, Some(ClassId::Jishi)) {
        bonus += 20.0; // High-rage healer poised to cast major artifact is #2
    } else if enemy.class_id == Some(ClassId::Tianjian) && !enemy.is_resting {
        bonus += 14.0; // Un-resting physical burst is #3
    } else if enemy.class_id == Some(ClassId::Xuanlei) {
        bonus += 10.0;
    }
    if enemy.is_resting {
        bonus -= 28.0; // Never waste a seal on an enemy already resting this turn!
    }
    let _ = features;
    bonus
}

// ============================================================================
// 2. 物理 · 天剑阁 (Tianjian): Lethal/Corpse-Camp > Anti-Heal vs Healer > AoE > Guard/Charge
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn inject_tianjian_tactics(
    engine: &BattleEngine,
    data: &game_data::GameData,
    features: &BattleFeatures,
    _blackboard: &TeamBlackboard,
    _strategy: &StrategyConfig,
    actor: UnitRef,
    feat: &UnitFeature,
    out: &mut Vec<ScoredAction>,
) {
    let Some(unit) = engine.unit(actor) else {
        return;
    };
    if feat.is_sealed_all || feat.is_sealed_magic {
        return;
    }

    // High-pressure survival: low HP facing physical threats -> 剑心护体 (huge boost if 2-pt phys_immune!)
    if feat.hp_pct < 0.42 && features.enemy_summary.phys_dps_count > 0 {
        if let Some(guard) = data.skill("tianjian_counter_guard") {
            if unit.mp >= guard.mp_cost {
                let immune_bonus = if unit.talent_rank("tj_guard_mastery") >= 2 {
                    38.0
                } else {
                    18.0
                };
                out.push(ScoredAction {
                    command: TurnCommand::UseSkill {
                        skill_id: guard.id.clone(),
                        target: actor,
                    },
                    score: 76.0 + immune_bonus,
                    reason: "tianjian_survival_counter_guard",
                    intent: ActionIntent::Support,
                });
            }
        }
    }
}

fn tune_tianjian_candidate(
    features: &BattleFeatures,
    unit: &game_core::BattleUnit,
    cand: &mut ScoredAction,
) {
    let enemy_has_healer = features
        .alive_enemies()
        .iter()
        .any(|e| e.class_id == Some(ClassId::Jishi));
    let single_rank = unit.talent_rank("tj_single_focus");
    let aoe_rank = unit.talent_rank("tj_aoe_focus");

    match &cand.command {
        TurnCommand::UseSkill { skill_id, target } => match skill_id.as_str() {
            "tianjian_triple_slash" => {
                cand.score += 8.0 * single_rank as f32;
                if let Some(en) = features.unit(*target) {
                    if en.is_corpse_camp_priority || en.hp_pct < 0.45 {
                        cand.score += 18.0;
                    }
                }
            }
            "tianjian_pierce_star" => {
                cand.score += 6.0 * single_rank as f32;
                if let Some(en) = features.unit(*target) {
                    if en.effective_pdef > 550.0 {
                        cand.score += 14.0; // Armor-penetration excels vs tanky targets
                    }
                }
            }
            "tianjian_antiheal_blade" => {
                if let Some(en) = features.unit(*target) {
                    if !en.is_anti_heal && !en.is_pet && en.hp_pct > 0.30 && en.hp_pct < 0.88 {
                        // -70% cut across skills, artifacts, AND medicines makes anti-heal blade lethal even without enemy healer
                        cand.score += if enemy_has_healer { 34.0 } else { 18.0 };
                    }
                }
            }
            "tianjian_frost_blades" => {
                let alive_enemies = features.alive_enemies().len();
                if alive_enemies >= 3 {
                    cand.score += 14.0 + 10.0 * aoe_rank as f32 + 6.0 * unit.talent_rank("tj_aoe_shred") as f32;
                } else {
                    cand.score -= 22.0;
                }
            }
            _ => {}
        },
        TurnCommand::UseArtifact { .. }
            if cand.reason == "artifact_offensive" => {
                cand.score += 10.0; // 破军双锋剑 / 贯日裂甲锥 have ZERO rest penalty!
            }
        _ => {}
    }
}

// ============================================================================
// 3. 法系 · 玄雷殿 (Xuanlei): Counter 两仪玄光镜 & Shields > Mana/Rage Burn > AoE > Single Burst
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn inject_xuanlei_tactics(
    engine: &BattleEngine,
    data: &game_data::GameData,
    features: &BattleFeatures,
    _blackboard: &TeamBlackboard,
    _strategy: &StrategyConfig,
    actor: UnitRef,
    feat: &UnitFeature,
    out: &mut Vec<ScoredAction>,
) {
    let Some(unit) = engine.unit(actor) else {
        return;
    };
    if feat.is_sealed_all || feat.is_sealed_magic {
        return;
    }

    // When enemy has active 两仪玄光镜 (magic_dmg_reduce), charge up with 聚灵归元 instead of wasting MP into -40% ward!
    if features.enemy_summary.has_magic_ward && !has_status(&unit.statuses, "matk_crit_up") {
        if let Some(focus) = data.skill("xuanlei_spirit_focus") {
            if unit.mp >= focus.mp_cost {
                let ward_bonus = 12.0 * unit.talent_rank("xl_magic_ward") as f32;
                out.push(ScoredAction {
                    command: TurnCommand::UseSkill {
                        skill_id: focus.id.clone(),
                        target: actor,
                    },
                    score: 84.0 + ward_bonus,
                    reason: "xuanlei_charge_vs_magic_ward",
                    intent: ActionIntent::Support,
                });
            }
        }
    }
}

fn tune_xuanlei_candidate(
    features: &BattleFeatures,
    unit: &game_core::BattleUnit,
    cand: &mut ScoredAction,
) {
    let enemy_has_magic_ward = features.enemy_summary.has_magic_ward;
    let aoe_rank = unit.talent_rank("xl_aoe_focus");
    let single_rank = unit.talent_rank("xl_single_burst");
    let mana_rank = unit.talent_rank("xl_mana_burn");

    if let TurnCommand::UseSkill { skill_id, target } = &cand.command {
        match skill_id.as_str() {
            "xuanlei_sky_thunder" => {
                let enemies = features.alive_enemies();
                if enemy_has_magic_ward {
                    cand.score *= 0.52; // Pivot away from AoE spam into 两仪玄光镜!
                } else if enemies.len() >= 3 {
                    cand.score += 18.0 + 8.0 * aoe_rank as f32;
                    if enemies.iter().any(|e| e.is_corpse_camp_priority) {
                        cand.score += 16.0; // Classic slow mage AoE corpse-camp!
                    }
                }
            }
            "xuanlei_shield_breaker" => {
                if let Some(en) = features.unit(*target) {
                    if en.shield > 0 {
                        cand.score += 36.0 + if enemy_has_magic_ward { 22.0 } else { 0.0 };
                    }
                }
            }
            "xuanlei_mana_drain_bolt" => {
                let high_rage_enemies = features
                    .alive_enemies()
                    .iter()
                    .filter(|e| !e.is_pet && e.rage >= 80)
                    .count();
                if high_rage_enemies > 0 {
                    cand.score += (high_rage_enemies as f32 * 14.0) + (10.0 * mana_rank as f32);
                }
                if enemy_has_magic_ward {
                    cand.score *= 0.65;
                }
            }
            "xuanlei_karma_flame" => {
                if features.turn <= 2 && !enemy_has_magic_ward {
                    cand.score += 14.0 + 8.0 * aoe_rank as f32; // Early MDEF shred amplifies follow-up magic
                }
                if enemy_has_magic_ward {
                    cand.score *= 0.58;
                }
            }
            "xuanlei_chiyang_lotus" => {
                cand.score += 8.0 * single_rank as f32;
                if enemy_has_magic_ward {
                    cand.score *= 0.72;
                }
            }
            _ => {}
        }
    }
}

// ============================================================================
// 4. 医生 · 济世谷 (Jishi): 5-Tier Crisis State Machine
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn inject_jishi_five_tier_crisis(
    engine: &BattleEngine,
    data: &game_data::GameData,
    features: &BattleFeatures,
    blackboard: &TeamBlackboard,
    strategy: &StrategyConfig,
    actor: UnitRef,
    feat: &UnitFeature,
    out: &mut Vec<ScoredAction>,
) {
    let Some(unit) = engine.unit(actor) else {
        return;
    };
    let budget = strategy.resolve_budget(features);
    let dead_allies = features.dead_allies();
    let alive_allies = features.alive_allies();

    // Helper: find an equipped artifact slot by effect_key if affordable
    let find_artifact = |effect_key: &str| -> Option<(u8, u16, &ArtifactSpec)> {
        if feat.is_sealed_all || feat.is_sealed_artifact {
            return None;
        }
        for slot_idx in 0..10u8 {
            if let Some(inst) = unit.artifacts.get(slot_idx as usize) {
                if let Some(spec) = data.artifact(&inst.artifact_id) {
                    let charge_ok = !features.context.is_pvp() || inst.charges >= 1;
                    if spec.effect_key == effect_key && unit.rage >= spec.rage_cost && charge_ok {
                        return Some((slot_idx, inst.charges, spec));
                    }
                }
            }
        }
        None
    };

    // Tier 1: >= 3 dead allies + 归墟造化葫 -> Desperate full-team resurrection comeback!
    if dead_allies.len() >= 3 {
        if let Some((slot, charges, _)) = find_artifact("mass_revive_sacrifice") {
            let score = 200.0 - budget.charge_penalty(charges, true);
            out.push(ScoredAction {
                command: TurnCommand::UseArtifact {
                    artifact_slot: slot,
                    target: actor,
                },
                score,
                reason: "jishi_tier1_mass_revive",
                intent: ActionIntent::GroupHeal,
            });
        }
    }

    // Tier 2: Fallen ally revive (prefers non-anti_heal corpse first!)
    for dead in &dead_allies {
        if blackboard.is_revive_planned(dead.unit_ref) {
            continue;
        }
        let wound_penalty = if dead.is_anti_heal { 24.0 } else { 0.0 };
        if !feat.is_sealed_all && !feat.is_sealed_magic {
            if let Some(rev) = data.skill("jishi_revive_dew") {
                if unit.mp >= rev.mp_cost {
                    out.push(ScoredAction {
                        command: TurnCommand::UseSkill {
                            skill_id: rev.id.clone(),
                            target: dead.unit_ref,
                        },
                        score: 132.0 - wound_penalty + 6.0 * unit.talent_rank("js_single_heal") as f32,
                        reason: "jishi_tier2_revive_skill",
                        intent: ActionIntent::Revive(dead.unit_ref),
                    });
                }
            }
        }
        if let Some((slot, charges, _)) = find_artifact("single_revive_pct") {
            let score = 128.0 - wound_penalty - budget.charge_penalty(charges, true);
            if score >= budget.min_utility_threshold() {
                out.push(ScoredAction {
                    command: TurnCommand::UseArtifact {
                        artifact_slot: slot,
                        target: dead.unit_ref,
                    },
                    score,
                    reason: "jishi_tier2_revive_artifact",
                    intent: ActionIntent::Revive(dead.unit_ref),
                });
            }
        }
    }

    // Tier 3: >= 2 allies sealed OR freshly revived / low-HP hero burdened by -70% anti_heal -> 净化
    let low_anti_heal_hero = alive_allies
        .iter()
        .find(|a| !a.is_pet && a.is_anti_heal && a.hp_pct < 0.65);
    if (features.my_summary.sealed_heroes >= 2 || low_anti_heal_hero.is_some())
        && !blackboard.planned_cleanse_all
    {
        for key in ["cleanse_all_and_heal_pct", "cleanse_all"] {
            if let Some((slot, charges, _)) = find_artifact(key) {
                let score = 124.0 - budget.charge_penalty(charges, true);
                if score >= budget.min_utility_threshold() {
                    out.push(ScoredAction {
                        command: TurnCommand::UseArtifact {
                            artifact_slot: slot,
                            target: actor,
                        },
                        score,
                        reason: "jishi_tier3_cleanse_all_artifact",
                        intent: ActionIntent::CleanseAll,
                    });
                }
            }
        }
        if !feat.is_sealed_all && !feat.is_sealed_magic {
            if let Some(cleanse) = data.skill("jishi_lotus_cleanse") {
                if unit.mp >= cleanse.mp_cost {
                    if let Some(target) = alive_allies.iter().find(|a| !a.is_pet && a.is_any_sealed()).or(low_anti_heal_hero) {
                        out.push(ScoredAction {
                            command: TurnCommand::UseSkill {
                                skill_id: cleanse.id.clone(),
                                target: target.unit_ref,
                            },
                            score: 112.0,
                            reason: "jishi_tier3_lotus_cleanse",
                            intent: ActionIntent::Cleanse(target.unit_ref),
                        });
                    }
                }
            }
        }
    }

    // Tier 4: Proactive team mitigation (两仪玄光镜/玄灵启明阵 vs magic; 混沌玄黄钟/磐石护道印/磐岳御兵盾 vs phys)
    if features.enemy_summary.magic_dps_count >= 2 && !features.my_summary.has_magic_ward && !blackboard.planned_magic_ward {
        if let Some((slot, charges, _)) = find_artifact("magic_dmg_reduce") {
            let score = 114.0 - budget.charge_penalty(charges, true);
            if score >= budget.min_utility_threshold() {
                out.push(ScoredAction {
                    command: TurnCommand::UseArtifact {
                        artifact_slot: slot,
                        target: actor,
                    },
                    score,
                    reason: "jishi_tier4_magic_ward_artifact",
                    intent: ActionIntent::MagicWard,
                });
            }
        } else if !feat.is_sealed_all && !feat.is_sealed_magic {
            if let Some(qm) = data.skill("jishi_qiming_buff") {
                if unit.mp >= qm.mp_cost && !has_status(&unit.statuses, "matk_mdef_up") {
                    out.push(ScoredAction {
                        command: TurnCommand::UseSkill {
                            skill_id: qm.id.clone(),
                            target: actor,
                        },
                        score: 74.0,
                        reason: "jishi_tier4_qiming_buff",
                        intent: ActionIntent::Support,
                    });
                }
            }
        }
    }

    if features.enemy_summary.phys_dps_count >= 2 && !features.my_summary.has_phys_ward && !blackboard.planned_phys_ward {
        if let Some((slot, charges, _)) = find_artifact("phys_dmg_reduce_and_shield") {
            let score = 112.0 - budget.charge_penalty(charges, true);
            if score >= budget.min_utility_threshold() {
                out.push(ScoredAction {
                    command: TurnCommand::UseArtifact {
                        artifact_slot: slot,
                        target: actor,
                    },
                    score,
                    reason: "jishi_tier4_phys_ward_artifact",
                    intent: ActionIntent::PhysWard(None),
                });
            }
        } else if !feat.is_sealed_all && !feat.is_sealed_magic {
            if let Some(ps) = data.skill("jishi_panshi_buff") {
                if unit.mp >= ps.mp_cost && !has_status(&unit.statuses, "patk_pdef_up") {
                    out.push(ScoredAction {
                        command: TurnCommand::UseSkill {
                            skill_id: ps.id.clone(),
                            target: actor,
                        },
                        score: 72.0,
                        reason: "jishi_tier4_panshi_buff",
                        intent: ActionIntent::Support,
                    });
                }
            }
        }
    }
}

fn tune_jishi_candidate(
    features: &BattleFeatures,
    unit: &game_core::BattleUnit,
    cand: &mut ScoredAction,
) {
    let single_rank = unit.talent_rank("js_single_heal");
    let group_rank = unit.talent_rank("js_group_heal");
    let wrath_rank = unit.talent_rank("js_magic_aoe_wrath");

    if let TurnCommand::UseSkill { skill_id, .. } = &cand.command {
        match skill_id.as_str() {
            "jishi_spring_rain" => {
                cand.score += 8.0 * group_rank as f32;
            }
            "jishi_shield_heal" => {
                cand.score += 8.0 * single_rank as f32;
            }
            "jishi_lotus_wrath" => {
                // Only push AoE magic offense when allies are healthy & nobody needs emergency revive
                if features.my_summary.dead_heroes == 0
                    && features.my_summary.critical_hp_allies == 0
                    && features.my_summary.avg_hp_pct > 0.72
                {
                    cand.score += 24.0 + 10.0 * wrath_rank as f32;
                } else {
                    cand.score *= 0.45;
                }
            }
            _ => {}
        }
    }
}

#[allow(dead_code)]
fn _keep_skill_import(_: &SkillSpec) {}
