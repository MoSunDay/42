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
use crate::weights::UtilityWeights;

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
        if strategy.weights.coordinated_focus_bonus > 0.0 {
            blackboard.focus_kill_target = plan_coordinated_focus_target(&features);
        }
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
        let candidates = Self::score_single_unit_candidates(
            engine,
            data,
            features,
            blackboard,
            budget,
            strategy,
            actor,
        );
        // Deterministic highest-score selection
        candidates
            .into_iter()
            .max_by(|a, b| a.score.total_cmp(&b.score))
            .unwrap_or_else(fallback_defend)
    }

    /// Score all legal tactical candidates for `actor` (without collapsing to argmax),
    /// enabling Softmax policy sampling (`π` distributions) and difficulty temperature control.
    #[allow(clippy::too_many_arguments)]
    pub fn score_single_unit_candidates(
        engine: &BattleEngine,
        data: &GameData,
        features: &BattleFeatures,
        blackboard: &TeamBlackboard,
        budget: ArtifactBudgetPolicy,
        strategy: &StrategyConfig,
        actor: UnitRef,
    ) -> Vec<ScoredAction> {
        let profile = strategy.profile;
        let weights = &strategy.weights;
        let (Some(feat), Some(unit)) = (features.unit(actor), engine.unit(actor)) else {
            return vec![fallback_defend()];
        };
        if !feat.alive || feat.is_resting {
            return vec![fallback_defend()];
        }

        let mut candidates: Vec<ScoredAction> = Vec::with_capacity(24);
        candidates.push(ScoredAction {
            command: TurnCommand::Defend,
            score: if feat.hp_pct < 0.25 { 24.0 } else { 8.0 },
            reason: "baseline_defend",
            intent: ActionIntent::Defend,
        });

        let enemies = features.targetable_enemies_for(actor);
        let allies = features.alive_allies();
        let dead_allies = features.dead_allies();
        let actor_is_dps = is_dps_unit(engine, feat);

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
                    blackboard,
                    if feat.is_pet { 1.15 } else { 0.85 },
                    actor_is_dps,
                    weights,
                ) + crate::pet_tactics::pet_counter_targeting_bonus(feat, enemy);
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

        // 2. Evaluate all unlocked class skills (base-1 core + unlocked branch skills) OR pet active skills
        if !feat.is_sealed_all && !feat.is_sealed_magic {
            if feat.is_pet {
                let v2_added = crate::pet_tactics::evaluate_pet_v2_active_skills(
                    engine,
                    data,
                    features,
                    blackboard,
                    weights,
                    actor,
                    feat,
                    &enemies,
                    &allies,
                    &mut candidates,
                );
                if v2_added == 0 {
                    if let Some(arch_id) = unit.pet_archetype_id.as_deref() {
                        for ps in data.pet_skills_for(arch_id) {
                            if unit.skill_cooldown(&ps.id) > 0 || unit.mp < ps.mp_cost {
                                continue;
                            }
                            let synth = ps.to_skill_spec();
                            let prev_len = candidates.len();
                            evaluate_skill_candidates(
                                engine,
                                data,
                                features,
                                blackboard,
                                weights,
                                actor,
                                feat,
                                &synth,
                                &enemies,
                                &allies,
                                &dead_allies,
                                &mut candidates,
                            );
                            for cand in &mut candidates[prev_len..] {
                                cand.score *= weights.pet_skill_scale;
                            }
                        }
                    }
                }
            } else if let Some(cid) = feat.class_id {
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
                            weights,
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
                    weights,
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

        // 4. Evaluate resistance-aware medicine feeding (4 categories: HealHp / RestoreMp / CleanseSeal / CleanseDebuff)
        evaluate_medicine_candidates(
            engine,
            data,
            features,
            blackboard,
            profile,
            weights,
            feat,
            &allies,
            &dead_allies,
            &mut candidates,
        );

        // 5. Smart situational 5-pet summon/replacement when front-row pet is dead (< 5 summons)
        if !feat.is_pet
            && unit.summons_used < data.pets.max_battle_summons
            && blackboard.planned_pet_summons < weights.max_same_turn_pet_summons
        {
            if let Some(pet_ref) = game_core::pet_slot_for_owner(actor) {
                let pet_alive = engine.unit(pet_ref).is_some_and(|p| p.alive);
                if !pet_alive {
                    if let Some((best_slot, summon_score, reason)) =
                        choose_situational_pet_summon(&unit.pet_roster, features, weights)
                    {
                        candidates.push(ScoredAction {
                            command: TurnCommand::SummonPet {
                                loadout_slot: best_slot,
                            },
                            score: summon_score,
                            reason,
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

        // 7. Turn 1-4 proactive support buff elevation when allies are healthy (prevents idle Jishi basic-attacking;
        //    never causes an unsealed Lingxu to skip Turn-1 sealing an unsealed enemy hero!)
        let lingxu_should_seal = feat.class_id == Some(game_data::ClassId::Lingxu)
            && !feat.is_sealed_all
            && !feat.is_sealed_magic
            && enemies.iter().any(|e| {
                !e.is_pet
                    && !e.is_any_sealed()
                    && !e.is_seal_immune
                    && !blackboard.is_seal_planned(e.unit_ref)
            });
        if weights.proactive_support_buff_bonus > 0.0
            && !feat.is_pet
            && !lingxu_should_seal
            && features.turn <= 4
            && features.my_summary.dead_heroes == 0
            && features.my_summary.critical_hp_allies == 0
            && features.my_summary.avg_hp_pct >= 0.72
        {
            for cand in &mut candidates {
                if matches!(
                    cand.reason,
                    "artifact_team_spd_up"
                        | "artifact_ally_spd_up"
                        | "artifact_enemy_spd_down"
                        | "artifact_team_stat_mod"
                        | "artifact_ally_patk_up"
                        | "jishi_tier4_panshi_buff"
                        | "jishi_tier4_qiming_buff"
                        | "jishi_proactive_panshi_buff"
                        | "jishi_proactive_qiming_buff"
                ) {
                    cand.score += weights.proactive_support_buff_bonus;
                }
            }
        }

        // 8. PetRealm anti-overkill safety lock & smart capture heuristic for TeamA auto-combat / pets
        if features.my_side == BattleSide::TeamA
            && matches!(engine.context(), shared_proto::BattleContext::PetRealm { .. })
        {
            crate::pet_realm_capture_policy::apply_pet_realm_capture_policy(
                engine, data, features, blackboard, actor, feat,
                &crate::pet_realm_capture_policy::CaptureToolInventory::bare_handed_default(),
                &crate::pet_realm_capture_policy::PetRealmCapturePolicyConfig::default(),
                &[], &mut candidates,
            );
        }

        candidates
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

fn plan_coordinated_focus_target(features: &BattleFeatures) -> Option<UnitRef> {
    let alive = features.alive_enemies();

    // Focus the single highest-value executable enemy HERO (glass-cannon Xuanlei/Tianjian or
    // already-damaged/corpse-camp hero) so our DPS heroes + offensive pets execute 1 hero in
    // 1-2 turns and snowball 5v4 instead of letting all 5 enemy heroes sit at 100% HP!
    alive
        .iter()
        .copied()
        .filter(|e| !e.is_pet && !e.is_stealthed && !e.is_phys_immune)
        .max_by(|a, b| {
            let score_of = |e: &UnitFeature| -> f32 {
                let role_w = match e.class_id {
                    Some(game_data::ClassId::Xuanlei) => 46.0,  // Lowest HP glass-cannon AoE carry
                    Some(game_data::ClassId::Tianjian) => 44.0, // Low HP physical burst carry
                    Some(game_data::ClassId::Lingxu) => 30.0,   // Sealer
                    Some(game_data::ClassId::Jishi) => 22.0,    // High-HP healer (has 1-HP survive passive)
                    None => 0.0,
                };
                let fragility = (1.0 - e.hp_pct) * 115.0
                    + (7500.0 - e.effective_ehp().min(7500) as f32) / 110.0;
                let camp = if e.is_corpse_camp_priority { 48.0 } else { 0.0 };
                let ward_pen = if e.has_phys_ward || e.has_magic_ward { -12.0 } else { 0.0 };
                role_w + fragility + camp + ward_pen
            };
            score_of(a).total_cmp(&score_of(b))
        })
        .or_else(|| {
            // Fallback to highest-threat non-stealthed enemy pet if no enemy hero is targetable
            alive
                .into_iter()
                .filter(|e| !e.is_stealthed && !e.is_phys_immune)
                .min_by_key(|e| e.effective_ehp())
        })
        .map(|e| e.unit_ref)
}

fn is_dps_unit(engine: &BattleEngine, feat: &UnitFeature) -> bool {
    if !feat.is_pet {
        matches!(
            feat.class_id,
            Some(game_data::ClassId::Tianjian | game_data::ClassId::Xuanlei)
        )
    } else {
        !matches!(
            infer_pet_role(engine, feat.unit_ref),
            Some(
                game_data::PetRole::SpeedSupport
                    | game_data::PetRole::ShieldGuard
                    | game_data::PetRole::TurtleTank
            )
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn score_damage_action(
    enemy: &UnitFeature,
    expected_dmg: u32,
    lethal_prob: f32,
    overkill_waste: u32,
    blackboard: &TeamBlackboard,
    weight: f32,
    actor_is_dps: bool,
    weights: &UtilityWeights,
) -> f32 {
    let effective_dmg = expected_dmg.saturating_sub(overkill_waste);
    let dmg_ratio = (effective_dmg as f32 / enemy.max_hp.max(1) as f32).min(1.0);
    let raw_pressure = (effective_dmg as f32 / 22.0).min(42.0);
    let mut score = raw_pressure + dmg_ratio * 55.0 + enemy.threat_score * 0.28;
    let dmg_gate = (effective_dmg as f32 / 750.0).clamp(0.0, 1.35);
    if lethal_prob >= 0.99 {
        score += 55.0 * weights.lethal_kill_scale;
    } else if lethal_prob >= 0.70 {
        score += 36.0 * weights.lethal_kill_scale;
    }
    if enemy.is_corpse_camp_priority && effective_dmg > 0 {
        score += 22.0 * weights.lethal_kill_scale;
    }
    if enemy.is_anti_heal && effective_dmg > 0 {
        let bonus = if enemy.hp_pct < 0.65 { 18.0 } else { 10.0 };
        score += bonus * weights.focus_fire_scale;
    }
    if blackboard.focus_kill_target == Some(enemy.unit_ref) {
        let already_planned = blackboard.planned_damage_on(enemy.unit_ref);
        let needed = ((enemy.effective_ehp() as f32) * 1.12) as u32;
        if overkill_waste == 0 {
            score += 18.0 * weights.focus_fire_scale;
        }
        // Still reward the killing blow even if this final hit slightly overflows EHP, as long
        // as earlier allies have NOT already doomed the target!
        if actor_is_dps && weights.coordinated_focus_bonus > 0.0 && already_planned < needed {
            score += weights.coordinated_focus_bonus * dmg_gate;
        }
    }
    if actor_is_dps && !enemy.is_pet {
        score += weights.hero_target_bonus * dmg_gate;
        if enemy.class_id == Some(game_data::ClassId::Jishi) {
            score += weights.healer_focus_bonus * dmg_gate;
        }
    }
    // Heavily penalize overkill onto an enemy already doomed by earlier teammates
    if overkill_waste > 0 {
        let waste_ratio = (overkill_waste as f32 / expected_dmg.max(1) as f32).min(1.0);
        score -= waste_ratio * 70.0 * weights.overkill_penalty_scale;
    }
    score * weight
}

#[allow(clippy::too_many_arguments)]
fn evaluate_skill_candidates(
    engine: &BattleEngine,
    data: &GameData,
    features: &BattleFeatures,
    blackboard: &TeamBlackboard,
    weights: &UtilityWeights,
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
                score *= weights.seal_priority_scale;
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
                    let mut score = ((total_dmg as f32 / 65.0) + (kills as f32 * 30.0))
                        * weights.aoe_damage_scale;
                    if skill.rest_after_use {
                        score -= weights.rest_skill_penalty * 0.8;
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
                        blackboard,
                        1.05,
                        is_dps_unit(engine, feat),
                        weights,
                    );
                    if skill.rest_after_use && est.lethal_probability < 0.70 {
                        score -= weights.rest_skill_penalty;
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
                    .map(|a| {
                        let eff = if a.is_anti_heal {
                            game_core::ANTI_HEAL_HEAL_MULT
                        } else {
                            1.0
                        };
                        (1.0 - a.hp_pct).max(0.0) * eff
                    })
                    .sum();
                let clean_critical = allies
                    .iter()
                    .filter(|a| !a.is_pet && a.hp_pct < 0.35 && !a.is_anti_heal)
                    .count();
                if missing_ratio > 0.30 {
                    let target = allies
                        .iter()
                        .min_by(|a, b| a.hp_pct.total_cmp(&b.hp_pct))
                        .map(|a| a.unit_ref)
                        .unwrap_or(actor);
                    let score = (missing_ratio * 78.0 + (clean_critical as f32 * 18.0))
                        * weights.heal_urgency_scale;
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
                let grants_shield = skill.status_effect.as_deref() == Some("shield");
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
                    let ah_mult = if ally.is_anti_heal {
                        game_core::ANTI_HEAL_HEAL_MULT
                    } else {
                        1.0
                    };
                    let est_heal = ((feat.effective_matk * (skill.power_pct / 100.0) + 320.0)
                        * ah_mult) as u32;
                    // Shield-heal retains partial value on anti_heal allies because shields bypass -70% heal cut
                    let score_mult = if ally.is_anti_heal {
                        if grants_shield { 0.64 } else { 0.32 }
                    } else {
                        1.0
                    };
                    let urgency =
                        (1.0 - effective_hp_pct) * 115.0 * score_mult * weights.heal_urgency_scale;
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
                // Prefer reviving a clean corpse first (wounded corpse gets -70% revive HP)
                let wound_pen = if dead.is_anti_heal { 22.0 } else { 0.0 };
                out.push(ScoredAction {
                    command: TurnCommand::UseSkill {
                        skill_id: skill.id.clone(),
                        target: dead.unit_ref,
                    },
                    score: (108.0 - wound_pen) * weights.revive_priority_scale,
                    reason: "skill_revive",
                    intent: ActionIntent::Revive(dead.unit_ref),
                });
            }
        }
        SkillKind::Cleanse => {
            let cleanses_debuffs = skill.status_effect.as_deref() == Some("cleanse_all");
            for ally in allies {
                let needs_wound_cleanse = cleanses_debuffs && ally.is_anti_heal && ally.hp_pct < 0.72;
                if ally.is_pet || (!ally.is_any_sealed() && !needs_wound_cleanse) {
                    continue;
                }
                if blackboard.is_cleanse_planned(ally.unit_ref) {
                    continue;
                }
                // Speed-support pet active cleanse saves a medicine charge and preserves stealth!
                let pet_free_bonus = if feat.is_pet { 26.0 } else { 0.0 };
                let base_urg = if ally.is_any_sealed() {
                    76.0
                } else {
                    68.0 + (1.0 - ally.hp_pct) * 34.0
                };
                out.push(ScoredAction {
                    command: TurnCommand::UseSkill {
                        skill_id: skill.id.clone(),
                        target: ally.unit_ref,
                    },
                    score: (base_urg
                        + pet_free_bonus
                        + if feat.is_pet && feat.effective_speed >= ally.effective_speed {
                            weights.speed_pet_combo_bonus
                        } else {
                            0.0
                        }
                        + if ally.class_id == Some(game_data::ClassId::Jishi) {
                            18.0
                        } else {
                            0.0
                        })
                        * weights.cleanse_priority_scale,
                    reason: if feat.is_pet {
                        "pet_skill_cleanse"
                    } else {
                        "skill_cleanse"
                    },
                    intent: ActionIntent::Cleanse(ally.unit_ref),
                });
            }
        }
        SkillKind::Buff => match skill.status_effect.as_deref() {
            Some("phys_immune") => {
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
            Some("pet_taunt_guard") => {
                let proactive_taunt = weights.pet_skill_scale > 1.0 && features.turn <= 3;
                let any_low_hero = allies.iter().any(|a| !a.is_pet && a.hp_pct < 0.60);
                if (any_low_hero || proactive_taunt)
                    && feat.hp_pct > 0.35
                    && features.enemy_summary.phys_dps_count > 0
                {
                    out.push(ScoredAction {
                        command: TurnCommand::UseSkill {
                            skill_id: skill.id.clone(),
                            target: actor,
                        },
                        score: if proactive_taunt { 92.0 } else { 68.0 },
                        reason: "pet_skill_taunt_guard",
                        intent: ActionIntent::Support,
                    });
                }
            }
            Some("ally_pdef_and_shield") => {
                if let Some(low_ally) = allies
                    .iter()
                    .filter(|a| !a.is_pet)
                    .min_by(|a, b| a.hp_pct.total_cmp(&b.hp_pct))
                {
                    if low_ally.hp_pct < 0.80 || low_ally.shield == 0 {
                        let base_shield = if weights.pet_skill_scale > 1.0 { 82.0 } else { 62.0 };
                        out.push(ScoredAction {
                            command: TurnCommand::UseSkill {
                                skill_id: skill.id.clone(),
                                target: low_ally.unit_ref,
                            },
                            score: base_shield + (1.0 - low_ally.hp_pct) * 28.0,
                            reason: "pet_skill_aegis_shield",
                            intent: ActionIntent::Support,
                        });
                    }
                }
            }
            Some("ally_spd_up") => {
                let calibrated_speed = weights.speed_artifact_score > 0.0;
                if let Some(target_ally) = allies
                    .iter()
                    .find(|a| {
                        !a.is_pet
                            && matches!(
                                a.class_id,
                                Some(game_data::ClassId::Lingxu | game_data::ClassId::Tianjian)
                            )
                            && (!calibrated_speed
                                || (!blackboard.is_speed_mod_planned(a.unit_ref)
                                    && engine.unit(a.unit_ref).is_some_and(|u| {
                                        !game_core::battle::has_status(&u.statuses, "ally_spd_up")
                                    })))
                    })
                    .or_else(|| {
                        allies.iter().find(|a| {
                            !a.is_pet
                                && (!calibrated_speed
                                    || (!blackboard.is_speed_mod_planned(a.unit_ref)
                                        && engine.unit(a.unit_ref).is_some_and(|u| {
                                            !game_core::battle::has_status(
                                                &u.statuses,
                                                "ally_spd_up",
                                            )
                                        })))
                        })
                    })
                {
                    out.push(ScoredAction {
                        command: TurnCommand::UseSkill {
                            skill_id: skill.id.clone(),
                            target: target_ally.unit_ref,
                        },
                        score: if calibrated_speed { 92.0 } else { 52.0 },
                        reason: "pet_skill_speed_boost",
                        intent: if calibrated_speed {
                            ActionIntent::SpeedMod(target_ally.unit_ref)
                        } else {
                            ActionIntent::Support
                        },
                    });
                }
            }
            Some("patk_pdef_up") if weights.proactive_support_buff_bonus > 0.0 => {
                let unbuffed_heroes = allies
                    .iter()
                    .filter(|a| {
                        !a.is_pet
                            && engine.unit(a.unit_ref).is_some_and(|u| {
                                !game_core::battle::has_status(&u.statuses, "patk_pdef_up")
                            })
                    })
                    .count();
                if unbuffed_heroes >= 3 && !blackboard.planned_team_stat_buff {
                    let phys_weight = (features.my_summary.phys_dps_count
                        + features.enemy_summary.phys_dps_count)
                        as f32
                        * 8.0;
                    out.push(ScoredAction {
                        command: TurnCommand::UseSkill {
                            skill_id: skill.id.clone(),
                            target: actor,
                        },
                        score: 108.0 + phys_weight,
                        reason: "jishi_proactive_panshi_buff",
                        intent: ActionIntent::TeamStatBuff,
                    });
                }
            }
            Some("matk_mdef_up") if weights.proactive_support_buff_bonus > 0.0 => {
                let unbuffed_heroes = allies
                    .iter()
                    .filter(|a| {
                        !a.is_pet
                            && engine.unit(a.unit_ref).is_some_and(|u| {
                                !game_core::battle::has_status(&u.statuses, "matk_mdef_up")
                            })
                    })
                    .count();
                if unbuffed_heroes >= 3 {
                    let magic_weight = (features.my_summary.magic_dps_count
                        + features.enemy_summary.magic_dps_count)
                        as f32
                        * 8.0;
                    out.push(ScoredAction {
                        command: TurnCommand::UseSkill {
                            skill_id: skill.id.clone(),
                            target: actor,
                        },
                        score: 104.0 + magic_weight,
                        reason: "jishi_proactive_qiming_buff",
                        intent: ActionIntent::Support,
                    });
                }
            }
            _ => {}
        },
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
    weights: &UtilityWeights,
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
            let wounded_low = allies
                .iter()
                .filter(|a| !a.is_pet && a.is_anti_heal && a.hp_pct < 0.70)
                .count();
            let afflicted = features.my_summary.sealed_heroes + features.my_summary.debuffed_heroes;
            if afflicted >= 2 || (spec.effect_key == "cleanse_all_and_heal_pct" && wounded_low >= 1 && features.my_summary.low_hp_allies >= 2) {
                let wound_bonus = if spec.effect_key == "cleanse_all_and_heal_pct" {
                    wounded_low as f32 * 22.0
                } else {
                    wounded_low as f32 * 12.0
                };
                let raw = 75.0 + (afflicted as f32 * 18.0) + wound_bonus;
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
                let raw = (96.0 + (enemy.rage as f32 - 100.0) * 0.4) * weights.rage_snipe_scale;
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
                let actor_dps = features.unit(actor).is_some_and(|f| is_dps_unit(engine, f));
                let raw = score_damage_action(
                    enemy,
                    est.expected_damage,
                    est.lethal_probability,
                    est.overkill_waste,
                    blackboard,
                    1.15,
                    actor_dps,
                    weights,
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
            let effective_low: f32 = allies
                .iter()
                .filter(|a| !a.is_pet && a.hp_pct < 0.65)
                .map(|a| if a.is_anti_heal { game_core::ANTI_HEAL_HEAL_MULT } else { 1.0 })
                .sum();
            if features.my_summary.low_hp_allies >= 3 && effective_low >= 1.6 {
                let raw = 65.0 + (effective_low * 14.0) + (features.my_summary.critical_hp_allies as f32 * 12.0);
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
                let urgent_wound = ally.is_anti_heal && ally.hp_pct < 0.62;
                if ally.is_pet
                    || (!ally.is_any_sealed() && !urgent_wound)
                    || blackboard.is_cleanse_planned(ally.unit_ref)
                {
                    continue;
                }
                let base_raw = if ally.is_any_sealed() { 78.0 } else { 74.0 + (1.0 - ally.hp_pct) * 26.0 };
                let raw = base_raw * weights.cleanse_priority_scale;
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
        "single_heal_pct" if weights.emergency_artifact_score > 0.0 => {
            if let Some(low_ally) = allies
                .iter()
                .filter(|a| !a.is_pet && a.hp_pct < 0.48)
                .min_by(|a, b| a.hp_pct.total_cmp(&b.hp_pct))
            {
                let planned = blackboard.planned_heal_on(low_ally.unit_ref);
                let eff_pct = (low_ally.hp.saturating_add(planned) as f32)
                    / low_ally.max_hp.max(1) as f32;
                if eff_pct < 0.60 {
                    let ah_mult = if low_ally.is_anti_heal { game_core::ANTI_HEAL_HEAL_MULT } else { 1.0 };
                    let score = weights.emergency_artifact_score * (1.2 - eff_pct) * ah_mult
                        - budget.charge_penalty(charges, eff_pct < 0.30 && !low_ally.is_anti_heal);
                    if score >= budget.min_utility_threshold() {
                        out.push(ScoredAction {
                            command: TurnCommand::UseArtifact {
                                artifact_slot: slot_idx,
                                target: low_ally.unit_ref,
                            },
                            score,
                            reason: "artifact_single_heal",
                            intent: ActionIntent::SingleHeal {
                                target: low_ally.unit_ref,
                                expected_heal: (low_ally.max_hp as f32 * 0.50) as u32,
                            },
                        });
                    }
                }
            }
        }
        "single_revive_pct" if weights.emergency_artifact_score > 0.0 => {
            for dead in dead_allies {
                if blackboard.is_revive_planned(dead.unit_ref) {
                    continue;
                }
                let wound_pen = if dead.is_anti_heal { 20.0 } else { 0.0 };
                let score = (weights.emergency_artifact_score - wound_pen) * weights.revive_priority_scale
                    - budget.charge_penalty(charges, true);
                if score >= budget.min_utility_threshold() {
                    out.push(ScoredAction {
                        command: TurnCommand::UseArtifact {
                            artifact_slot: slot_idx,
                            target: dead.unit_ref,
                        },
                        score,
                        reason: "artifact_single_revive",
                        intent: ActionIntent::Revive(dead.unit_ref),
                    });
                }
            }
        }
        "ally_spd_up" if weights.speed_artifact_score > 0.0 && features.turn <= 4 => {
            let lingxu_busy_sealing = features.unit(actor).is_some_and(|f| {
                f.class_id == Some(game_data::ClassId::Lingxu)
                    && !f.is_sealed_magic
                    && enemies.iter().any(|e| {
                        !e.is_pet
                            && !e.is_any_sealed()
                            && !e.is_seal_immune
                            && !blackboard.is_seal_planned(e.unit_ref)
                    })
            });
            if lingxu_busy_sealing {
                return;
            }
            if let Some(target_ally) = allies
                .iter()
                .filter(|a| {
                    !a.is_pet
                        && !blackboard.is_speed_mod_planned(a.unit_ref)
                        && engine
                            .unit(a.unit_ref)
                            .is_some_and(|u| !game_core::battle::has_status(&u.statuses, "ally_spd_up"))
                })
                .max_by(|a, b| a.effective_speed.total_cmp(&b.effective_speed))
            {
                let score = weights.speed_artifact_score - budget.charge_penalty(charges, false);
                if score >= budget.min_utility_threshold() {
                    out.push(ScoredAction {
                        command: TurnCommand::UseArtifact {
                            artifact_slot: slot_idx,
                            target: target_ally.unit_ref,
                        },
                        score,
                        reason: "artifact_ally_spd_up",
                        intent: ActionIntent::SpeedMod(target_ally.unit_ref),
                    });
                }
            }
        }
        "ally_all_spd_up" if weights.speed_artifact_score > 0.0 && features.turn <= 3 => {
            let lingxu_busy_sealing = features.unit(actor).is_some_and(|f| {
                f.class_id == Some(game_data::ClassId::Lingxu)
                    && !f.is_sealed_magic
                    && enemies.iter().any(|e| {
                        !e.is_pet
                            && !e.is_any_sealed()
                            && !e.is_seal_immune
                            && !blackboard.is_seal_planned(e.unit_ref)
                    })
            });
            if lingxu_busy_sealing {
                return;
            }
            if !blackboard.planned_team_speed_buff
                && engine
                    .unit(actor)
                    .is_some_and(|u| !game_core::battle::has_status(&u.statuses, "ally_all_spd_up"))
            {
                let score = weights.speed_artifact_score * 1.25
                    - budget.charge_penalty(charges, false);
                if score >= budget.min_utility_threshold() {
                    out.push(ScoredAction {
                        command: TurnCommand::UseArtifact {
                            artifact_slot: slot_idx,
                            target: actor,
                        },
                        score,
                        reason: "artifact_team_spd_up",
                        intent: ActionIntent::TeamSpeedBuff,
                    });
                }
            }
        }
        "enemy_spd_down" if weights.speed_artifact_score > 0.0 && features.turn <= 4 => {
            let lingxu_busy_sealing = features.unit(actor).is_some_and(|f| {
                f.class_id == Some(game_data::ClassId::Lingxu)
                    && !f.is_sealed_magic
                    && enemies.iter().any(|e| {
                        !e.is_pet
                            && !e.is_any_sealed()
                            && !e.is_seal_immune
                            && !blackboard.is_seal_planned(e.unit_ref)
                    })
            });
            if lingxu_busy_sealing {
                return;
            }
            if let Some(fast_enemy) = enemies
                .iter()
                .filter(|e| {
                    !e.is_pet
                        && !blackboard.is_speed_mod_planned(e.unit_ref)
                        && engine
                            .unit(e.unit_ref)
                            .is_some_and(|u| !game_core::battle::has_status(&u.statuses, "enemy_spd_down"))
                })
                .max_by(|a, b| a.effective_speed.total_cmp(&b.effective_speed))
            {
                let score =
                    weights.speed_artifact_score * 0.96 - budget.charge_penalty(charges, false);
                if score >= budget.min_utility_threshold() {
                    out.push(ScoredAction {
                        command: TurnCommand::UseArtifact {
                            artifact_slot: slot_idx,
                            target: fast_enemy.unit_ref,
                        },
                        score,
                        reason: "artifact_enemy_spd_down",
                        intent: ActionIntent::SpeedMod(fast_enemy.unit_ref),
                    });
                }
            }
        }
        "ally_patk_up" if weights.stat_artifact_score > 0.0 && features.turn <= 4 => {
            if let Some(phys) = allies.iter().find(|a| {
                a.class_id == Some(game_data::ClassId::Tianjian)
                    && !blackboard.is_stat_mod_planned(a.unit_ref)
                    && engine
                        .unit(a.unit_ref)
                        .is_some_and(|u| !game_core::battle::has_status(&u.statuses, "ally_patk_up"))
            }) {
                let score = weights.stat_artifact_score - budget.charge_penalty(charges, false);
                if score >= budget.min_utility_threshold() {
                    out.push(ScoredAction {
                        command: TurnCommand::UseArtifact {
                            artifact_slot: slot_idx,
                            target: phys.unit_ref,
                        },
                        score,
                        reason: "artifact_ally_patk_up",
                        intent: ActionIntent::StatMod(phys.unit_ref),
                    });
                }
            }
        }
        "enemy_pdef_down" | "enemy_dmg_down"
            if weights.stat_artifact_score > 0.0 && features.turn <= 5 =>
        {
            if let Some(target_enemy) = blackboard
                .focus_kill_target
                .and_then(|t| features.unit(t))
                .filter(|e| {
                    e.alive
                        && !blackboard.is_stat_mod_planned(e.unit_ref)
                        && engine
                            .unit(e.unit_ref)
                            .is_some_and(|u| !game_core::battle::has_status(&u.statuses, &spec.effect_key))
                })
                .or_else(|| {
                    enemies.iter().copied().find(|e| {
                        !e.is_pet
                            && !blackboard.is_stat_mod_planned(e.unit_ref)
                            && engine
                                .unit(e.unit_ref)
                                .is_some_and(|u| !game_core::battle::has_status(&u.statuses, &spec.effect_key))
                    })
                })
            {
                let score =
                    weights.stat_artifact_score * 0.92 - budget.charge_penalty(charges, false);
                if score >= budget.min_utility_threshold() {
                    out.push(ScoredAction {
                        command: TurnCommand::UseArtifact {
                            artifact_slot: slot_idx,
                            target: target_enemy.unit_ref,
                        },
                        score,
                        reason: "artifact_enemy_stat_debuff",
                        intent: ActionIntent::StatMod(target_enemy.unit_ref),
                    });
                }
            }
        }
        "enemy_all_patk_down" | "ally_all_pdef_up"
            if weights.stat_artifact_score > 0.0 && features.turn <= 3 =>
        {
            let already_up = if spec.effect_key == "enemy_all_patk_down" {
                enemies.first().is_some_and(|e| {
                    engine
                        .unit(e.unit_ref)
                        .is_some_and(|u| game_core::battle::has_status(&u.statuses, "enemy_all_patk_down"))
                })
            } else {
                engine
                    .unit(actor)
                    .is_some_and(|u| game_core::battle::has_status(&u.statuses, "ally_all_pdef_up"))
            };
            if !blackboard.planned_team_stat_buff && !already_up && features.enemy_summary.phys_dps_count > 0 {
                // Conserve Jishi's rage for 135-150 rage crisis artifacts (太清瓶/甘霖樽/归墟葫)
                // when Jishi already has 0-rage team buff skills (磐石护道印/玄灵启明阵)!
                let jishi_rage_conserve = if weights.proactive_support_buff_bonus > 0.0
                    && features
                        .unit(actor)
                        .is_some_and(|f| f.class_id == Some(game_data::ClassId::Jishi))
                {
                    45.0
                } else {
                    0.0
                };
                let score = weights.stat_artifact_score * 0.95
                    - jishi_rage_conserve
                    - budget.charge_penalty(charges, false);
                let tgt = if spec.effect_key == "enemy_all_patk_down" {
                    enemies.first().map(|e| e.unit_ref).unwrap_or(actor)
                } else {
                    actor
                };
                if score >= budget.min_utility_threshold() {
                    out.push(ScoredAction {
                        command: TurnCommand::UseArtifact {
                            artifact_slot: slot_idx,
                            target: tgt,
                        },
                        score,
                        reason: "artifact_team_stat_mod",
                        intent: ActionIntent::TeamStatBuff,
                    });
                }
            }
        }
        "ally_pdef_up" if weights.stat_artifact_score > 0.0 && features.turn <= 4 => {
            if let Some(fragile) = allies
                .iter()
                .filter(|a| {
                    !a.is_pet
                        && a.hp_pct < 0.70
                        && !blackboard.is_stat_mod_planned(a.unit_ref)
                        && engine
                            .unit(a.unit_ref)
                            .is_some_and(|u| !game_core::battle::has_status(&u.statuses, "ally_pdef_up"))
                })
                .min_by(|a, b| a.hp_pct.total_cmp(&b.hp_pct))
            {
                let score =
                    weights.stat_artifact_score * 0.85 - budget.charge_penalty(charges, false);
                if score >= budget.min_utility_threshold() {
                    out.push(ScoredAction {
                        command: TurnCommand::UseArtifact {
                            artifact_slot: slot_idx,
                            target: fragile.unit_ref,
                        },
                        score,
                        reason: "artifact_ally_pdef_up",
                        intent: ActionIntent::StatMod(fragile.unit_ref),
                    });
                }
            }
        }
        "lifesteal_chase_buff" if weights.stat_artifact_score > 0.0 && features.turn <= 3
            && engine
                .unit(actor)
                .is_some_and(|u| !game_core::battle::has_status(&u.statuses, "lifesteal_chase_buff"))
            => {
                let score =
                    weights.stat_artifact_score * 0.90 - budget.charge_penalty(charges, false);
                if score >= budget.min_utility_threshold() {
                    out.push(ScoredAction {
                        command: TurnCommand::UseArtifact {
                            artifact_slot: slot_idx,
                            target: actor,
                        },
                        score,
                        reason: "artifact_lifesteal_chase",
                        intent: ActionIntent::Support,
                    });
                }
            }
        _ => {}
    }
}

/// Select the optimal surviving reserve pet according to live battle tempo:
/// - Dead allies -> SlowTurtle (末速拉人) > SpeedSupport
/// - Sustain crisis (critical HP / heavy seals) -> SpeedSupport (配速喂药解封) > DefensiveTank
/// - Winning/stable tempo -> PhysBurst / MagicAoE (攻法宠收割)
fn choose_situational_pet_summon(
    roster: &[game_core::BattlePetEntry],
    features: &BattleFeatures,
    weights: &UtilityWeights,
) -> Option<(u8, f32, &'static str)> {
    use game_data::PetRole;
    let alive_reserves: Vec<&game_core::BattlePetEntry> =
        roster.iter().filter(|e| !e.defeated).collect();
    if alive_reserves.is_empty() {
        return None;
    }

    let need_revive = features.my_summary.dead_heroes > 0;
    let need_sustain = features.my_summary.critical_hp_allies > 0
        || features.my_summary.low_hp_allies >= 2
        || features.my_summary.sealed_heroes >= 1;

    let mut best: Option<(u8, f32, &'static str)> = None;
    for entry in alive_reserves {
        let (role_bonus, reason) = if need_revive {
            match entry.pet.role {
                PetRole::TurtleTank => (28.0, "resummon_slow_turtle_revive"),
                PetRole::SpeedSupport => (20.0, "resummon_speed_support"),
                PetRole::ShieldGuard => (12.0, "resummon_tank"),
                PetRole::PhysicalBurst | PetRole::MagicFinisher => (4.0, "resummon_dps_pet"),
            }
        } else if need_sustain {
            match entry.pet.role {
                PetRole::SpeedSupport => (26.0, "resummon_speed_support_sustain"),
                PetRole::ShieldGuard => (18.0, "resummon_tank_sustain"),
                PetRole::TurtleTank => (14.0, "resummon_slow_turtle"),
                PetRole::PhysicalBurst | PetRole::MagicFinisher => (6.0, "resummon_dps_pet"),
            }
        } else {
            match entry.pet.role {
                PetRole::PhysicalBurst => (24.0, "resummon_phys_burst_finish"),
                PetRole::MagicFinisher => (22.0, "resummon_magic_aoe_finish"),
                PetRole::SpeedSupport => (12.0, "resummon_speed_support"),
                PetRole::ShieldGuard => (8.0, "resummon_tank"),
                PetRole::TurtleTank => (5.0, "resummon_slow_turtle"),
            }
        };
        let base = if features.my_summary.critical_hp_allies == 0 {
            48.0
        } else {
            32.0
        };
        let total = base + role_bonus + weights.pet_resummon_bonus + (entry.pet.aptitude as f32 * 0.03);
        if best.is_none_or(|(_, bs, _)| total > bs) {
            best = Some((entry.loadout_slot, total, reason));
        }
    }
    best
}

fn infer_pet_role(engine: &BattleEngine, actor: UnitRef) -> Option<game_data::PetRole> {
    if actor.slot < 5 {
        return None;
    }
    let owner_ref = UnitRef {
        side: actor.side,
        slot: actor.slot - 5,
    };
    let owner = engine.unit(owner_ref)?;
    if let Some(slot_idx) = owner.active_pet_loadout_slot {
        if let Some(entry) = owner.pet_roster.iter().find(|e| e.loadout_slot == slot_idx) {
            return Some(entry.pet.role);
        }
    }
    // Fallback heuristic from unit asset_id / speed when spawned directly via `BattleUnitInit::pet`
    let u = engine.unit(actor)?;
    if u.asset_id.contains("yunling") || u.asset_id.contains("paopao") {
        Some(game_data::PetRole::SpeedSupport)
    } else if u.asset_id.contains("turtle") || u.asset_id.contains("dahaigui") || u.stats.spd <= 300 {
        Some(game_data::PetRole::TurtleTank)
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn evaluate_medicine_candidates(
    engine: &BattleEngine,
    data: &GameData,
    _features: &BattleFeatures,
    blackboard: &TeamBlackboard,
    _profile: CombatProfile,
    weights: &UtilityWeights,
    actor_feat: &UnitFeature,
    allies: &[&UnitFeature],
    dead_allies: &[&UnitFeature],
    out: &mut Vec<ScoredAction>,
) {
    use game_data::PetRole;

    let pet_role = infer_pet_role(engine, actor_feat.unit_ref);
    let is_speed_pet = pet_role == Some(PetRole::SpeedSupport);
    let is_slow_turtle = pet_role == Some(PetRole::TurtleTank);
    let master_ref = if actor_feat.is_pet && actor_feat.unit_ref.slot >= 5 {
        Some(UnitRef {
            side: actor_feat.unit_ref.side,
            slot: actor_feat.unit_ref.slot - 5,
        })
    } else {
        None
    };

    let feed_bonus = if is_speed_pet {
        26.0
    } else if actor_feat.is_pet {
        18.0
    } else {
        0.0
    };

    // 1. SlowTurtle / Pet emergency revive medicine onto fallen ally (coordinated via blackboard!)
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
        if mult < 0.75 {
            continue; // Avoid wasting precious revive pills into heavy resistance!
        }
        let Some(revive_med_id) = crate::item_selector::select_battle_medicine_id(
            data,
            game_data::ItemSubCategory::HealHp,
            true,
        ) else {
            continue;
        };
        let turtle_bonus = if is_slow_turtle { 28.0 } else { 0.0 };
        let master_bonus = if master_ref == Some(dead.unit_ref) { 10.0 } else { 0.0 };
        let wound_pen = if dead.is_anti_heal { 20.0 } else { 0.0 };
        out.push(ScoredAction {
            command: TurnCommand::UseMedicine {
                medicine_id: revive_med_id,
                target: dead.unit_ref,
            },
            score: (94.0 - wound_pen + feed_bonus + turtle_bonus + master_bonus)
                * mult
                * weights.revive_priority_scale
                * weights.medicine_feed_scale,
            reason: if is_slow_turtle {
                "turtle_medicine_revive"
            } else {
                "medicine_revive"
            },
            intent: ActionIntent::MedicineRevive {
                target: dead.unit_ref,
            },
        });
    }

    // 2. Coordinated 4-category feeding (CleanseSeal / CleanseDebuff / RestoreMp / HealHp)
    //    Strictly prevents same-turn >= 3rd medicine waste via `blackboard.planned_medicines_on`!
    for ally in allies {
        if ally.is_pet
            || ally.is_sealed_medicine
            || ally.medicines_used >= MAX_BATTLE_MEDICINES
        {
            continue;
        }
        let planned_already = ally
            .turn_medicines_taken
            .saturating_add(blackboard.planned_medicines_on(ally.unit_ref));
        if planned_already >= 2 {
            // HARD ANTI-RESISTANCE GUARD: never feed a 3rd+ non-revive medicine into -25%/-50%/-75%/-100% decay!
            continue;
        }
        let next_turn_use = planned_already.saturating_add(1);
        let mult = effectiveness_multiplier(&data.medicines, next_turn_use);
        let master_bonus = if master_ref == Some(ally.unit_ref) { 12.0 } else { 0.0 };

        // 2a. Speed-tuned pet pre-cleansing sealed master / healer / DPS (via ItemSubCategory::CleanseSeal)
        if ally.is_any_sealed()
            && !blackboard.is_cleanse_planned(ally.unit_ref)
            && actor_feat.is_pet
        {
            if let Some(cleanse_seal_id) = crate::item_selector::select_battle_medicine_id(
                data,
                game_data::ItemSubCategory::CleanseSeal,
                false,
            ) {
                let speed_tune_bonus = if actor_feat.effective_speed >= ally.effective_speed {
                    18.0
                } else {
                    0.0
                };
                out.push(ScoredAction {
                    command: TurnCommand::UseMedicine {
                        medicine_id: cleanse_seal_id,
                        target: ally.unit_ref,
                    },
                    score: (86.0
                        + feed_bonus
                        + master_bonus
                        + speed_tune_bonus
                        + if actor_feat.effective_speed >= ally.effective_speed {
                            weights.speed_pet_combo_bonus
                        } else {
                            0.0
                        })
                        * mult
                        * weights.cleanse_priority_scale
                        * weights.medicine_feed_scale,
                    reason: "medicine_cleanse_seal",
                    intent: ActionIntent::MedicineCleanse {
                        target: ally.unit_ref,
                    },
                });
            }
        }

        // 2b. Cleanse anti-heal (-70% heal!) / heavy debuff (via ItemSubCategory::CleanseDebuff)
        if (ally.is_anti_heal || (ally.has_debuff && ally.hp_pct < 0.65))
            && !blackboard.is_cleanse_planned(ally.unit_ref)
            && actor_feat.is_pet
        {
            if let Some(cleanse_debuff_id) = crate::item_selector::select_battle_medicine_id(
                data,
                game_data::ItemSubCategory::CleanseDebuff,
                false,
            ) {
                let wound_urg = if ally.is_anti_heal {
                    18.0 + (1.0 - ally.hp_pct) * 28.0
                } else {
                    0.0
                };
                out.push(ScoredAction {
                    command: TurnCommand::UseMedicine {
                        medicine_id: cleanse_debuff_id,
                        target: ally.unit_ref,
                    },
                    score: (78.0 + wound_urg + feed_bonus + master_bonus) * mult,
                    reason: "medicine_cleanse_debuff",
                    intent: ActionIntent::MedicineCleanse {
                        target: ally.unit_ref,
                    },
                });
            }
        }

        // 2c. Feed MP (via ItemSubCategory::RestoreMp) when master/healer/mage is nearly OOM (< 25% MP)
        if ally.mp_pct < 0.25 && actor_feat.is_pet {
            if let Some(mp_med_id) = crate::item_selector::select_battle_medicine_id(
                data,
                game_data::ItemSubCategory::RestoreMp,
                false,
            ) {
                let healer_bonus = if ally.class_id == Some(game_data::ClassId::Jishi) {
                    14.0
                } else {
                    0.0
                };
                out.push(ScoredAction {
                    command: TurnCommand::UseMedicine {
                        medicine_id: mp_med_id,
                        target: ally.unit_ref,
                    },
                    score: ((1.0 - ally.mp_pct) * 86.0 + feed_bonus + master_bonus + healer_bonus)
                        * mult,
                    reason: "medicine_restore_mp",
                    intent: ActionIntent::MedicineFeed {
                        target: ally.unit_ref,
                    },
                });
            }
        }

        // 2d. Emergency HP heal (via ItemSubCategory::HealHp; discounted by -70% under anti_heal!)
        if ally.hp_pct < 0.42 && !blackboard.planned_group_heal {
            if let Some(heal_med_id) = crate::item_selector::select_battle_medicine_id(
                data,
                game_data::ItemSubCategory::HealHp,
                false,
            ) {
                let ah_mult = if ally.is_anti_heal {
                    game_core::ANTI_HEAL_HEAL_MULT
                } else {
                    1.0
                };
                out.push(ScoredAction {
                    command: TurnCommand::UseMedicine {
                        medicine_id: heal_med_id,
                        target: ally.unit_ref,
                    },
                    score: ((1.0 - ally.hp_pct) * 96.0 + feed_bonus + master_bonus)
                        * mult
                        * ah_mult
                        * weights.heal_urgency_scale
                        * weights.medicine_feed_scale,
                    reason: "medicine_emergency_heal",
                    intent: ActionIntent::MedicineFeed {
                        target: ally.unit_ref,
                    },
                });
            }
        }
    }
}
