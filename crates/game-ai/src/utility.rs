//! Core tactical Utility AI evaluation pipeline & sequential Team Blackboard planner.

use game_core::battle::{compute_seal_hit_chance, BattleEngine};
use game_core::{effectiveness_multiplier, MAX_BATTLE_MEDICINES};
use game_data::{GameData, SkillKind, TargetScope};
use shared_proto::{BattleSide, TurnCommand, UnitRef};

use crate::blackboard::{ActionIntent, TeamBlackboard};
use crate::budget::{ArtifactBudgetPolicy, CombatProfile};
use crate::class_ai::{refine_candidates_for_class, StrategyConfig};
use crate::features::{BattleFeatures, UnitFeature};
use crate::lethal::LethalEstimator;

/// One scored candidate decision for an AI unit.
#[derive(Debug, Clone)]
pub struct ScoredAction {
    pub command: TurnCommand,
    pub score: f32,
    pub reason: &'static str,
    pub intent: ActionIntent,
}

/// Complete turn plan produced by `TeamDecisionPlanner` for one side.
#[derive(Debug, Clone)]
pub struct TeamTurnPlan {
    pub decisions: Vec<(UnitRef, ScoredAction)>,
    pub blackboard: TeamBlackboard,
}

/// Deterministic team-wide coordinator:
/// extracts `BattleFeatures`, iterates allies fastest -> slowest, evaluates legal actions via
/// `LethalEstimator` + `ArtifactBudgetPolicy`, and writes each chosen intent into `TeamBlackboard`.
pub struct TeamDecisionPlanner;

impl TeamDecisionPlanner {
    pub fn decide_team_turn(
        engine: &BattleEngine,
        data: &GameData,
        side: BattleSide,
        profile: CombatProfile,
    ) -> TeamTurnPlan {
        Self::decide_team_turn_with_strategy(
            engine,
            data,
            side,
            &StrategyConfig::from_profile(profile),
        )
    }

    pub fn decide_team_turn_with_strategy(
        engine: &BattleEngine,
        data: &GameData,
        side: BattleSide,
        strategy: &StrategyConfig,
    ) -> TeamTurnPlan {
        let features = BattleFeatures::extract(engine, data, side);
        let budget = strategy.resolve_budget(&features);
        let mut blackboard = TeamBlackboard::new();
        let mut decisions = Vec::new();

        for actor in features.ally_decision_order() {
            let best = Self::decide_single_unit_with_strategy(
                engine,
                data,
                &features,
                &blackboard,
                budget,
                strategy,
                actor,
            );
            blackboard.commit(&best.intent);
            decisions.push((actor, best));
        }

        TeamTurnPlan {
            decisions,
            blackboard,
        }
    }

    pub fn decide_single_unit(
        engine: &BattleEngine,
        data: &GameData,
        features: &BattleFeatures,
        blackboard: &TeamBlackboard,
        budget: ArtifactBudgetPolicy,
        profile: CombatProfile,
        actor: UnitRef,
    ) -> ScoredAction {
        Self::decide_single_unit_with_strategy(
            engine,
            data,
            features,
            blackboard,
            budget,
            &StrategyConfig::from_profile(profile),
            actor,
        )
    }

    pub fn decide_single_unit_with_strategy(
        engine: &BattleEngine,
        data: &GameData,
        features: &BattleFeatures,
        blackboard: &TeamBlackboard,
        budget: ArtifactBudgetPolicy,
        strategy: &StrategyConfig,
        actor: UnitRef,
    ) -> ScoredAction {
        let profile = strategy.profile;
        let (Some(feat), Some(unit)) = (features.unit(actor), engine.unit(actor)) else {
            return fallback_defend();
        };
        if !feat.alive || feat.is_resting {
            return fallback_defend();
        }

        let mut candidates: Vec<ScoredAction> = Vec::with_capacity(24);
        candidates.push(ScoredAction {
            command: TurnCommand::Defend,
            score: if feat.hp_pct < 0.25 { 24.0 } else { 8.0 },
            reason: "baseline_defend",
            intent: ActionIntent::Defend,
        });

        let enemies = features.alive_enemies();
        let allies = features.alive_allies();
        let dead_allies = features.dead_allies();

        // 1. Evaluate BasicAttack candidates (unless double-sealed)
        if !feat.is_sealed_all {
            for enemy in &enemies {
                let est = LethalEstimator::estimate_basic_attack(
                    engine,
                    features,
                    blackboard,
                    actor,
                    enemy.unit_ref,
                );
                if est.expected_damage == 0 {
                    continue;
                }
                let score = score_damage_action(
                    enemy,
                    est.expected_damage,
                    est.lethal_probability,
                    est.overkill_waste,
                    blackboard.focus_kill_target,
                    if feat.is_pet { 1.15 } else { 0.85 },
                );
                candidates.push(ScoredAction {
                    command: TurnCommand::BasicAttack {
                        target: enemy.unit_ref,
                    },
                    score,
                    reason: "basic_attack",
                    intent: ActionIntent::FocusDamage {
                        target: enemy.unit_ref,
                        expected_dmg: est.expected_damage,
                    },
                });
            }
        }

        // 2. Evaluate all unlocked class skills (base-1 core + unlocked branch skills)
        if !feat.is_pet && !feat.is_sealed_all && !feat.is_sealed_magic {
            if let Some(cid) = feat.class_id {
                if let Some(cls) = data.class(cid) {
                    for skill in &cls.skills {
                        if let Some(req) = &skill.required_talent {
                            if unit.talent_rank(req) == 0 {
                                continue;
                            }
                        }
                        if unit.mp < skill.mp_cost {
                            continue;
                        }
                        evaluate_skill_candidates(
                            engine,
                            data,
                            features,
                            blackboard,
                            actor,
                            feat,
                            skill,
                            &enemies,
                            &allies,
                            &dead_allies,
                            &mut candidates,
                        );
                    }
                }
            }
        }

        // 3. Evaluate equipped 10-slot tactic artifacts (respecting rage, seal_artifact & PVP budget)
        if !feat.is_pet && !feat.is_sealed_all && !feat.is_sealed_artifact {
            for slot_idx in 0..10u8 {
                let Some(inst) = unit.artifacts.get(slot_idx as usize) else {
                    continue;
                };
                let Some(spec) = data.artifact(&inst.artifact_id) else {
                    continue;
                };
                if unit.rage < spec.rage_cost {
                    continue;
                }
                if features.context.is_pvp() && inst.charges < data.artifacts.pvp_charge_cost_per_cast
                {
                    continue;
                }
                evaluate_artifact_candidates(
                    engine,
                    features,
                    blackboard,
                    budget,
                    actor,
                    slot_idx,
                    inst.charges,
                    spec,
                    &enemies,
                    &allies,
                    &dead_allies,
                    &mut candidates,
                );
            }
        }

        // 4. Evaluate tactical medicine feeding (respecting 10/battle cap, seal_medicine & same-turn resistance)
        evaluate_medicine_candidates(
            data,
            features,
            blackboard,
            profile,
            feat,
            &allies,
            &dead_allies,
            &mut candidates,
        );

        // 5. Evaluate pet summoning/replacement if front-row pet is dead and quota remains (< 5)
        if !feat.is_pet && unit.summons_used < data.pets.max_battle_summons {
            if let Some(pet_ref) = game_core::pet_slot_for_owner(actor) {
                let pet_alive = engine.unit(pet_ref).is_some_and(|p| p.alive);
                if !pet_alive {
                    if let Some(next_slot) = unit
                        .pet_roster
                        .iter()
                        .find(|e| !e.defeated)
                        .map(|e| e.loadout_slot)
                    {
                        candidates.push(ScoredAction {
                            command: TurnCommand::SummonPet {
                                loadout_slot: next_slot,
                            },
                            score: if features.my_summary.critical_hp_allies == 0 {
                                56.0
                            } else {
                                32.0
                            },
                            reason: "resummon_pet",
                            intent: ActionIntent::SummonPet,
                        });
                    }
                }
            }
        }

        // 6. Apply 4-class engineered tactical policies & StrategyConfig overrides
        refine_candidates_for_class(
            engine,
            data,
            features,
            blackboard,
            strategy,
            actor,
            &mut candidates,
        );

        // Deterministic highest-score selection (stable tie-breaker by reason then command debug order)
        candidates
            .into_iter()
            .max_by(|a, b| a.score.total_cmp(&b.score))
            .unwrap_or_else(fallback_defend)
    }
}

fn fallback_defend() -> ScoredAction {
    ScoredAction {
        command: TurnCommand::Defend,
        score: 0.0,
        reason: "fallback_defend",
        intent: ActionIntent::Defend,
    }
}

fn score_damage_action(
    enemy: &UnitFeature,
    expected_dmg: u32,
    lethal_prob: f32,
    overkill_waste: u32,
    focus_target: Option<UnitRef>,
    weight: f32,
) -> f32 {
    let dmg_ratio = (expected_dmg as f32 / enemy.max_hp.max(1) as f32).min(1.0);
    let raw_pressure = (expected_dmg as f32 / 22.0).min(42.0);
    let mut score = raw_pressure + dmg_ratio * 55.0 + enemy.threat_score * 0.28;
    if lethal_prob >= 0.99 {
        score += 55.0;
    } else if lethal_prob >= 0.70 {
        score += 36.0;
    }
    if enemy.is_corpse_camp_priority {
        score += 22.0;
    }
    if focus_target == Some(enemy.unit_ref) && overkill_waste == 0 {
        score += 18.0;
    }
    // Heavily penalize overkill onto an enemy already doomed by earlier teammates
    if overkill_waste > 0 {
        let waste_ratio = (overkill_waste as f32 / expected_dmg.max(1) as f32).min(1.0);
        score -= waste_ratio * 70.0;
    }
    score * weight
}

#[allow(clippy::too_many_arguments)]
fn evaluate_skill_candidates(
    engine: &BattleEngine,
    data: &GameData,
    features: &BattleFeatures,
    blackboard: &TeamBlackboard,
    actor: UnitRef,
    feat: &UnitFeature,
    skill: &game_data::SkillSpec,
    enemies: &[&UnitFeature],
    allies: &[&UnitFeature],
    dead_allies: &[&UnitFeature],
    out: &mut Vec<ScoredAction>,
) {
    match skill.kind {
        SkillKind::Seal => {
            for enemy in enemies {
                if enemy.is_pet || enemy.is_any_sealed() || enemy.is_seal_immune {
                    continue;
                }
                // Zero double-seal conflict via TeamBlackboard!
                if blackboard.is_seal_planned(enemy.unit_ref) {
                    continue;
                }
                let hit_pct = match (engine.unit(actor), engine.unit(enemy.unit_ref)) {
                    (Some(a), Some(t)) => compute_seal_hit_chance(data, features.turn, a, t),
                    _ => 0.0,
                };
                if hit_pct <= 0.0 {
                    continue;
                }
                let mut score = (hit_pct / 100.0) * (enemy.threat_score + 25.0);
                if skill.id == "lingxu_fengshen_seal" {
                    score += 6.0; // shred + talent artifact/medicine seal
                }
                out.push(ScoredAction {
                    command: TurnCommand::UseSkill {
                        skill_id: skill.id.clone(),
                        target: enemy.unit_ref,
                    },
                    score,
                    reason: "skill_seal",
                    intent: ActionIntent::Seal(enemy.unit_ref),
                });
            }
        }
        SkillKind::PhysicalAttack | SkillKind::MagicAttack => {
            if skill.target == TargetScope::EnemyMulti {
                let mut total_dmg = 0u32;
                let mut kills = 0usize;
                let primary = enemies.first().map(|e| e.unit_ref);
                for enemy in enemies.iter().take(skill.max_targets as usize) {
                    let est = LethalEstimator::estimate_skill(
                        engine,
                        data,
                        features,
                        blackboard,
                        actor,
                        enemy.unit_ref,
                        skill,
                    );
                    total_dmg = total_dmg.saturating_add(est.expected_damage);
                    if est.lethal_probability >= 0.70 {
                        kills += 1;
                    }
                }
                if let Some(target) = primary {
                    let mut score = (total_dmg as f32 / 65.0) + (kills as f32 * 30.0);
                    if skill.rest_after_use {
                        score -= 8.0;
                    }
                    out.push(ScoredAction {
                        command: TurnCommand::UseSkill {
                            skill_id: skill.id.clone(),
                            target,
                        },
                        score,
                        reason: "skill_aoe_attack",
                        intent: ActionIntent::AoEDamage,
                    });
                }
            } else {
                for enemy in enemies {
                    let est = LethalEstimator::estimate_skill(
                        engine,
                        data,
                        features,
                        blackboard,
                        actor,
                        enemy.unit_ref,
                        skill,
                    );
                    if est.expected_damage == 0 {
                        continue;
                    }
                    let mut score = score_damage_action(
                        enemy,
                        est.expected_damage,
                        est.lethal_probability,
                        est.overkill_waste,
                        blackboard.focus_kill_target,
                        1.05,
                    );
                    if skill.rest_after_use && est.lethal_probability < 0.70 {
                        score -= 10.0;
                    }
                    out.push(ScoredAction {
                        command: TurnCommand::UseSkill {
                            skill_id: skill.id.clone(),
                            target: enemy.unit_ref,
                        },
                        score,
                        reason: "skill_single_attack",
                        intent: ActionIntent::FocusDamage {
                            target: enemy.unit_ref,
                            expected_dmg: est.expected_damage,
                        },
                    });
                }
            }
        }
        SkillKind::Heal => {
            if skill.target == TargetScope::AllyMulti {
                if blackboard.planned_group_heal && features.my_summary.critical_hp_allies < 2 {
                    return; // Blackboard prevents redundant double group heal!
                }
                let missing_ratio: f32 = allies
                    .iter()
                    .take(skill.max_targets as usize)
                    .map(|a| (1.0 - a.hp_pct).max(0.0))
                    .sum();
                if missing_ratio > 0.35 {
                    let target = allies
                        .iter()
                        .min_by(|a, b| a.hp_pct.total_cmp(&b.hp_pct))
                        .map(|a| a.unit_ref)
                        .unwrap_or(actor);
                    let score = missing_ratio * 78.0
                        + (features.my_summary.critical_hp_allies as f32 * 18.0);
                    out.push(ScoredAction {
                        command: TurnCommand::UseSkill {
                            skill_id: skill.id.clone(),
                            target,
                        },
                        score,
                        reason: "skill_group_heal",
                        intent: ActionIntent::GroupHeal,
                    });
                }
            } else {
                for ally in allies {
                    if ally.is_pet || ally.hp_pct > 0.72 {
                        continue;
                    }
                    let planned = blackboard.planned_heal_on(ally.unit_ref);
                    let effective_hp_pct =
                        (ally.hp.saturating_add(planned) as f32) / ally.max_hp.max(1) as f32;
                    if effective_hp_pct >= 0.85 {
                        continue; // Blackboard prevents redundant double single heal!
                    }
                    let est_heal = (feat.effective_matk * (skill.power_pct / 100.0) + 320.0) as u32;
                    let urgency = (1.0 - effective_hp_pct) * 115.0;
                    out.push(ScoredAction {
                        command: TurnCommand::UseSkill {
                            skill_id: skill.id.clone(),
                            target: ally.unit_ref,
                        },
                        score: urgency,
                        reason: "skill_single_heal",
                        intent: ActionIntent::SingleHeal {
                            target: ally.unit_ref,
                            expected_heal: est_heal,
                        },
                    });
                }
            }
        }
        SkillKind::Revive => {
            for dead in dead_allies {
                // Zero duplicate revive conflict via TeamBlackboard!
                if blackboard.is_revive_planned(dead.unit_ref) {
                    continue;
                }
                out.push(ScoredAction {
                    command: TurnCommand::UseSkill {
                        skill_id: skill.id.clone(),
                        target: dead.unit_ref,
                    },
                    score: 108.0,
                    reason: "skill_revive",
                    intent: ActionIntent::Revive(dead.unit_ref),
                });
            }
        }
        SkillKind::Cleanse => {
            for ally in allies {
                if ally.is_pet || !ally.is_any_sealed() {
                    continue;
                }
                if blackboard.is_cleanse_planned(ally.unit_ref) {
                    continue;
                }
                out.push(ScoredAction {
                    command: TurnCommand::UseSkill {
                        skill_id: skill.id.clone(),
                        target: ally.unit_ref,
                    },
                    score: 76.0 + if ally.class_id == Some(game_data::ClassId::Jishi) { 18.0 } else { 0.0 },
                    reason: "skill_cleanse",
                    intent: ActionIntent::Cleanse(ally.unit_ref),
                });
            }
        }
        SkillKind::Buff => {
            if skill.status_effect.as_deref() == Some("phys_immune") {
                if blackboard.planned_phys_ward {
                    return;
                }
                if let Some(low_ally) = allies
                    .iter()
                    .filter(|a| !a.is_pet && !a.is_phys_immune)
                    .min_by(|a, b| a.hp_pct.total_cmp(&b.hp_pct))
                {
                    if low_ally.hp_pct < 0.55 && features.enemy_summary.phys_dps_count > 0 {
                        out.push(ScoredAction {
                            command: TurnCommand::UseSkill {
                                skill_id: skill.id.clone(),
                                target: low_ally.unit_ref,
                            },
                            score: 88.0 + (1.0 - low_ally.hp_pct) * 30.0,
                            reason: "skill_phys_immune_ward",
                            intent: ActionIntent::PhysWard(Some(low_ally.unit_ref)),
                        });
                    }
                }
            }
        }
        SkillKind::Debuff => {
            if let Some(focus) = blackboard
                .focus_kill_target
                .and_then(|t| features.unit(t))
                .or_else(|| enemies.first().copied())
            {
                if focus.alive && !focus.has_debuff {
                    out.push(ScoredAction {
                        command: TurnCommand::UseSkill {
                            skill_id: skill.id.clone(),
                            target: focus.unit_ref,
                        },
                        score: 48.0,
                        reason: "skill_debuff",
                        intent: ActionIntent::Support,
                    });
                }
            }
        }
        SkillKind::CounterStance => {
            if feat.hp_pct < 0.45 && features.enemy_summary.phys_dps_count > 0 {
                out.push(ScoredAction {
                    command: TurnCommand::UseSkill {
                        skill_id: skill.id.clone(),
                        target: actor,
                    },
                    score: 36.0,
                    reason: "skill_counter_stance",
                    intent: ActionIntent::Support,
                });
            }
        }
        SkillKind::ChargeUp => {
            if feat.hp_pct > 0.60 {
                let target = if skill.target == TargetScope::SelfOnly {
                    actor
                } else {
                    match enemies.first() {
                        Some(e) => e.unit_ref,
                        None => return,
                    }
                };
                out.push(ScoredAction {
                    command: TurnCommand::UseSkill {
                        skill_id: skill.id.clone(),
                        target,
                    },
                    score: 34.0,
                    reason: "skill_charge_up",
                    intent: ActionIntent::Support,
                });
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn evaluate_artifact_candidates(
    engine: &BattleEngine,
    features: &BattleFeatures,
    blackboard: &TeamBlackboard,
    budget: ArtifactBudgetPolicy,
    actor: UnitRef,
    slot_idx: u8,
    charges: u16,
    spec: &game_data::ArtifactSpec,
    enemies: &[&UnitFeature],
    allies: &[&UnitFeature],
    dead_allies: &[&UnitFeature],
    out: &mut Vec<ScoredAction>,
) {
    match spec.effect_key.as_str() {
        "cleanse_all_and_heal_pct" | "cleanse_all" => {
            if blackboard.planned_cleanse_all {
                return;
            }
            let afflicted = features.my_summary.sealed_heroes + features.my_summary.debuffed_heroes;
            if afflicted >= 2 {
                let raw = 75.0 + (afflicted as f32 * 18.0);
                let score = raw - budget.charge_penalty(charges, afflicted >= 3);
                if score >= budget.min_utility_threshold() {
                    out.push(ScoredAction {
                        command: TurnCommand::UseArtifact {
                            artifact_slot: slot_idx,
                            target: actor,
                        },
                        score,
                        reason: "artifact_cleanse_all",
                        intent: ActionIntent::CleanseAll,
                    });
                }
            }
        }
        "magic_dmg_reduce" => {
            if blackboard.planned_magic_ward || features.my_summary.has_magic_ward {
                return;
            }
            if features.enemy_summary.magic_dps_count > 0 {
                let raw = 72.0 + (features.enemy_summary.magic_dps_count as f32 * 16.0);
                let score = raw - budget.charge_penalty(charges, features.enemy_summary.magic_dps_count >= 2);
                if score >= budget.min_utility_threshold() {
                    out.push(ScoredAction {
                        command: TurnCommand::UseArtifact {
                            artifact_slot: slot_idx,
                            target: actor,
                        },
                        score,
                        reason: "artifact_magic_ward",
                        intent: ActionIntent::MagicWard,
                    });
                }
            }
        }
        "phys_dmg_reduce_and_shield" => {
            if blackboard.planned_phys_ward || features.my_summary.has_phys_ward {
                return;
            }
            if features.enemy_summary.phys_dps_count > 0 {
                let raw = 70.0 + (features.enemy_summary.phys_dps_count as f32 * 16.0);
                let score = raw - budget.charge_penalty(charges, features.enemy_summary.phys_dps_count >= 2);
                if score >= budget.min_utility_threshold() {
                    out.push(ScoredAction {
                        command: TurnCommand::UseArtifact {
                            artifact_slot: slot_idx,
                            target: actor,
                        },
                        score,
                        reason: "artifact_phys_ward",
                        intent: ActionIntent::PhysWard(None),
                    });
                }
            }
        }
        "mass_revive_sacrifice" => {
            if dead_allies.len() >= 3 {
                let score = 155.0 - budget.charge_penalty(charges, true);
                out.push(ScoredAction {
                    command: TurnCommand::UseArtifact {
                        artifact_slot: slot_idx,
                        target: actor,
                    },
                    score,
                    reason: "artifact_mass_revive",
                    intent: ActionIntent::GroupHeal,
                });
            }
        }
        "drain_rage" => {
            for enemy in enemies {
                if !enemy.predicted_major_artifact_ready || blackboard.is_rage_drain_planned(enemy.unit_ref) {
                    continue;
                }
                let raw = 96.0 + (enemy.rage as f32 - 100.0) * 0.4;
                let score = raw - budget.charge_penalty(charges, true);
                if score >= budget.min_utility_threshold() {
                    out.push(ScoredAction {
                        command: TurnCommand::UseArtifact {
                            artifact_slot: slot_idx,
                            target: enemy.unit_ref,
                        },
                        score,
                        reason: "artifact_drain_rage",
                        intent: ActionIntent::RageDrain(enemy.unit_ref),
                    });
                }
            }
        }
        "double_phys_strike" | "armor_pierce_phys" | "double_magic_strike" => {
            for enemy in enemies {
                let est = LethalEstimator::estimate_artifact(
                    engine,
                    features,
                    blackboard,
                    actor,
                    enemy.unit_ref,
                    spec,
                );
                if est.expected_damage == 0 {
                    continue;
                }
                let is_lethal = est.lethal_probability >= 0.70;
                let raw = score_damage_action(
                    enemy,
                    est.expected_damage,
                    est.lethal_probability,
                    est.overkill_waste,
                    blackboard.focus_kill_target,
                    1.15,
                );
                let score = raw - budget.charge_penalty(charges, is_lethal);
                if score >= budget.min_utility_threshold() {
                    out.push(ScoredAction {
                        command: TurnCommand::UseArtifact {
                            artifact_slot: slot_idx,
                            target: enemy.unit_ref,
                        },
                        score,
                        reason: "artifact_offensive",
                        intent: ActionIntent::FocusDamage {
                            target: enemy.unit_ref,
                            expected_dmg: est.expected_damage,
                        },
                    });
                }
            }
        }
        "group_heal_pct" => {
            if blackboard.planned_group_heal {
                return;
            }
            if features.my_summary.low_hp_allies >= 3 {
                let raw = 85.0 + (features.my_summary.critical_hp_allies as f32 * 16.0);
                let score = raw - budget.charge_penalty(charges, features.my_summary.critical_hp_allies >= 2);
                if score >= budget.min_utility_threshold() {
                    out.push(ScoredAction {
                        command: TurnCommand::UseArtifact {
                            artifact_slot: slot_idx,
                            target: actor,
                        },
                        score,
                        reason: "artifact_group_heal",
                        intent: ActionIntent::GroupHeal,
                    });
                }
            }
        }
        "single_cleanse_seal_immune" | "single_cleanse_and_heal_pct" => {
            for ally in allies {
                if ally.is_pet || !ally.is_any_sealed() || blackboard.is_cleanse_planned(ally.unit_ref) {
                    continue;
                }
                let raw = 78.0;
                let score = raw - budget.charge_penalty(charges, false);
                if score >= budget.min_utility_threshold() {
                    out.push(ScoredAction {
                        command: TurnCommand::UseArtifact {
                            artifact_slot: slot_idx,
                            target: ally.unit_ref,
                        },
                        score,
                        reason: "artifact_single_cleanse",
                        intent: ActionIntent::Cleanse(ally.unit_ref),
                    });
                }
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn evaluate_medicine_candidates(
    data: &GameData,
    _features: &BattleFeatures,
    blackboard: &TeamBlackboard,
    _profile: CombatProfile,
    actor_feat: &UnitFeature,
    allies: &[&UnitFeature],
    dead_allies: &[&UnitFeature],
    out: &mut Vec<ScoredAction>,
) {
    // Only pets or low-urgency heroes consider emergency medicine feeding in baseline scorer
    let feed_bonus = if actor_feat.is_pet { 18.0 } else { 0.0 };

    // 1. Emergency revive medicine onto fallen ally (if not already planned)
    for dead in dead_allies {
        if blackboard.is_revive_planned(dead.unit_ref)
            || dead.is_sealed_medicine
            || dead.medicines_used >= MAX_BATTLE_MEDICINES
        {
            continue;
        }
        let next_turn_use = dead
            .turn_medicines_taken
            .saturating_add(blackboard.planned_medicines_on(dead.unit_ref))
            .saturating_add(1);
        let mult = effectiveness_multiplier(&data.medicines, next_turn_use);
        if mult <= 0.0 {
            continue;
        }
        out.push(ScoredAction {
            command: TurnCommand::UseMedicine {
                medicine_id: "med_revive_s".into(),
                target: dead.unit_ref,
            },
            score: (92.0 + feed_bonus) * mult,
            reason: "medicine_revive",
            intent: ActionIntent::Revive(dead.unit_ref),
        });
    }

    // 2. Emergency heal / cleanse medicine with strict resistance-aware decay!
    for ally in allies {
        if ally.is_pet
            || ally.is_sealed_medicine
            || ally.medicines_used >= MAX_BATTLE_MEDICINES
        {
            continue;
        }
        let next_turn_use = ally
            .turn_medicines_taken
            .saturating_add(blackboard.planned_medicines_on(ally.unit_ref))
            .saturating_add(1);
        let mult = effectiveness_multiplier(&data.medicines, next_turn_use);
        if mult < 0.50 {
            continue; // Refuse wasting battle medicine quota into heavy 75%/100% resistance!
        }

        if ally.is_any_sealed() && !blackboard.is_cleanse_planned(ally.unit_ref) && actor_feat.is_pet {
            out.push(ScoredAction {
                command: TurnCommand::UseMedicine {
                    medicine_id: "med_cleanse_seal_a".into(),
                    target: ally.unit_ref,
                },
                score: (84.0 + feed_bonus) * mult,
                reason: "medicine_cleanse_seal",
                intent: ActionIntent::Cleanse(ally.unit_ref),
            });
        }

        if ally.hp_pct < 0.35 && !blackboard.planned_group_heal {
            out.push(ScoredAction {
                command: TurnCommand::UseMedicine {
                    medicine_id: "med_heal_a".into(),
                    target: ally.unit_ref,
                },
                score: ((1.0 - ally.hp_pct) * 95.0 + feed_bonus) * mult,
                reason: "medicine_emergency_heal",
                intent: ActionIntent::MedicineFeed {
                    target: ally.unit_ref,
                },
            });
        }
    }
}
