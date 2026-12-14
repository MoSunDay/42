//! Fair, no-cheat `NpcAiTier::Elite` tactical coordinator for 「秘境护灵使团」 hourly Bing+ boss fights.
//!
//! Strict fairness invariant:
//! - Inspects ONLY public `BattleFeatures` + past resolved `BattleEvent` history (`PetRealmCaptureTelemetry`).
//! - NEVER reads unrevealed opponent `pending_commands`.
//!
//! Tactical behaviors:
//! 1. Protect & cleanse the allied `Bing+` wild capturable summon when `< 55%` HP or under control status.
//! 2. Disrupt repeated capturers observed via public `BattleEvent::CaptureAttempted` (Lingxu priority seal).
//! 3. Punish greedy capture turns with coordinated burst focus (Tianjian / Xuanlei + `TeamBlackboard`).
//! 4. Wild `Bing+` summon fights autonomously using its rolled v2 active/special skills via `pet_tactics.rs`.

use std::collections::BTreeMap;

use game_core::battle::{opposite_side, unit_key, BattleEngine};
use game_data::{GameData, SkillKind};
use serde::{Deserialize, Serialize};
use shared_proto::{BattleEvent, BattleSide, TurnCommand, UnitRef};

use crate::blackboard::{ActionIntent, TeamBlackboard};
use crate::budget::CombatProfile;
use crate::class_ai::StrategyConfig;
use crate::features::{BattleFeatures, UnitFeature};
use crate::utility::{ScoredAction, TeamDecisionPlanner, TeamTurnPlan};

/// Public-event-only telemetry tracking opponent capture cadence in an hourly Pet Realm fight.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PetRealmCaptureTelemetry {
    pub last_observed_turn: u16,
    /// Cumulative public `BattleEvent::CaptureAttempted` counts per opponent unit.
    pub capture_attempts_by_enemy: BTreeMap<(u8, u8), u16>,
    /// Opponent units that publicly attempted capture on the most recent resolved turn.
    pub last_turn_capturers: Vec<UnitRef>,
    /// Public damage dealt to our allied wild capturable summon on the most recent resolved turn.
    pub wild_pet_damage_last_turn: u32,
}

impl PetRealmCaptureTelemetry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Observe ONLY already-resolved public `BattleEvent`s from `turn`.
    pub fn observe_turn(&mut self, my_side: BattleSide, turn: u16, events: &[BattleEvent]) {
        let opp_side = opposite_side(my_side);
        self.last_observed_turn = turn;
        self.last_turn_capturers.clear();
        self.wild_pet_damage_last_turn = 0;

        for ev in events {
            match ev {
                BattleEvent::CaptureAttempted { actor, .. } if actor.side == opp_side => {
                    let e = self
                        .capture_attempts_by_enemy
                        .entry(unit_key(*actor))
                        .or_insert(0);
                    *e = e.saturating_add(1);
                    if !self.last_turn_capturers.contains(actor) {
                        self.last_turn_capturers.push(*actor);
                    }
                }
                BattleEvent::DamageDealt {
                    actor,
                    target,
                    amount,
                    ..
                } if actor.side == opp_side && target.side == my_side && target.slot >= 5 => {
                    self.wild_pet_damage_last_turn =
                        self.wild_pet_damage_last_turn.saturating_add(*amount);
                }
                _ => {}
            }
        }
    }

    /// Return the highest-priority alive opponent capturer observed in public event history.
    pub fn top_capturer_threat(
        &self,
        engine: &BattleEngine,
        my_side: BattleSide,
    ) -> Option<(UnitRef, u16)> {
        let opp_side = opposite_side(my_side);
        let mut best: Option<(UnitRef, u16, bool)> = None;
        for (&(side_u8, slot), &count) in &self.capture_attempts_by_enemy {
            if count == 0 {
                continue;
            }
            let side = if side_u8 == 0 { BattleSide::TeamA } else { BattleSide::TeamB };
            if side != opp_side {
                continue;
            }
            let uref = UnitRef { side, slot };
            if !engine.unit(uref).is_some_and(|u| u.alive) {
                continue;
            }
            let recent = self.last_turn_capturers.contains(&uref);
            let better = best.is_none_or(|(bref, bcnt, brec)| {
                (count, recent, std::cmp::Reverse(slot)) > (bcnt, brec, std::cmp::Reverse(bref.slot))
            });
            if better {
                best = Some((uref, count, recent));
            }
        }
        best.map(|(u, c, _)| (u, c))
    }
}

#[derive(Debug, Clone, Copy)]
struct WildBossPublicState {
    unit_ref: UnitRef,
    hp_pct: f32,
    is_controlled: bool,
}

fn find_allied_wild_boss(
    engine: &BattleEngine,
    features: &BattleFeatures,
    my_side: BattleSide,
) -> Option<WildBossPublicState> {
    for uref in engine.alive_units_on_side(my_side) {
        let Some(u) = engine.unit(uref) else { continue };
        if u.wild_capture_meta.as_ref().is_some_and(|m| m.capturable) {
            let feat = features.unit(uref)?;
            let is_controlled = feat.is_sealed_all
                || feat.is_sealed_magic
                || feat.is_confused
                || game_core::battle::status::is_dazed(&u.statuses);
            return Some(WildBossPublicState { unit_ref: uref, hp_pct: feat.hp_pct, is_controlled });
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn shape_guardian_candidates(
    data: &GameData,
    features: &BattleFeatures,
    blackboard: &TeamBlackboard,
    actor_feat: &UnitFeature,
    wild_boss: Option<WildBossPublicState>,
    top_capturer: Option<(UnitRef, u16)>,
    telemetry: &PetRealmCaptureTelemetry,
    candidates: &mut [ScoredAction],
) {
    if actor_feat.is_pet {
        // Wild Bing+ summon fights autonomously via pet_tactics.rs; slightly favors punishing its hunter
        if let Some((cap_ref, _)) = top_capturer {
            for cand in candidates.iter_mut() {
                if candidate_targets(&cand.command) == Some(cap_ref)
                    && matches!(
                        cand.intent,
                        ActionIntent::FocusDamage { .. } | ActionIntent::Seal(_)
                    )
                {
                    cand.score += 14.0;
                }
            }
        }
        return;
    }

    for cand in candidates.iter_mut() {
        // 1. Protect & cleanse low-HP or controlled Bing+ wild summon
        if let Some(wb) = wild_boss {
            if wb.is_controlled && !blackboard.is_cleanse_planned(wb.unit_ref) {
                match &cand.intent {
                ActionIntent::Cleanse(t) | ActionIntent::MedicineCleanse { target: t } if *t == wb.unit_ref => {
                    cand.score += 110.0; cand.reason = "guardian_cleanse_wild_boss";
                }
                ActionIntent::CleanseAll => { cand.score += 88.0; cand.reason = "guardian_team_cleanse_wild_boss"; }
                _ => {}
            }
            }

            if wb.hp_pct < 0.55 {
                let urgency = if wb.hp_pct < 0.35 { 125.0 } else { 80.0 };
                let already_healed = blackboard.planned_heal_on(wb.unit_ref) > 0;
                match &cand.intent {
                    ActionIntent::SingleHeal { target, .. } if *target == wb.unit_ref => {
                        cand.score += if already_healed { urgency * 0.30 } else { urgency };
                        cand.reason = "guardian_heal_wild_boss";
                    }
                    ActionIntent::PhysWard(Some(t)) if *t == wb.unit_ref => {
                        if !blackboard.planned_phys_immune_targets.contains(&wb.unit_ref) {
                            cand.score += urgency * 0.85;
                            cand.reason = "guardian_ward_wild_boss";
                        }
                    }
                    ActionIntent::GroupHeal if !blackboard.planned_group_heal => {
                        cand.score += urgency * 0.72;
                        cand.reason = "guardian_group_heal_wild_boss";
                    }
                    ActionIntent::PhysWard(None) if !blackboard.planned_phys_ward => {
                        cand.score += urgency * 0.55;
                        cand.reason = "guardian_team_ward_wild_boss";
                    }
                    _ => {}
                }
            } else if telemetry.wild_pet_damage_last_turn > 0 && wb.hp_pct < 0.75 {
                if let ActionIntent::PhysWard(Some(t)) = &cand.intent {
                    if *t == wb.unit_ref
                        && !blackboard.planned_phys_immune_targets.contains(&wb.unit_ref)
                    {
                        cand.score += 36.0;
                        cand.reason = "guardian_preempt_ward_wild_boss";
                    }
                }
            }
        }

        // 2. Anti-capture disruption against publicly observed repeating capturers
        if let Some((cap_ref, attempts)) = top_capturer {
            let cap_sealed = features
                .unit(cap_ref)
                .is_some_and(|u| u.is_sealed_all || u.is_sealed_magic || u.is_confused);
            let recent = telemetry.last_turn_capturers.contains(&cap_ref);
            let attempt_mult = f32::from(attempts.min(4));

            if !cap_sealed && !blackboard.is_seal_planned(cap_ref) {
                if let ActionIntent::Seal(t) = cand.intent {
                    if t == cap_ref {
                        cand.score += 55.0 + attempt_mult * 15.0 + if recent { 18.0 } else { 0.0 };
                        cand.reason = "guardian_seal_capturer";
                    }
                } else if let TurnCommand::UseArtifact { target: t, .. } = cand.command {
                    if t == cap_ref
                        && matches!(cand.intent, ActionIntent::RageDrain(_) | ActionIntent::SpeedMod(_))
                    {
                        cand.score += 28.0 + attempt_mult * 6.0;
                        cand.reason = "guardian_disrupt_capturer_artifact";
                    }
                }
            }

            // 3. Punish greedy capture turns with concentrated DPS pressure
            let is_offensive_skill = match &cand.command {
                TurnCommand::UseSkill { skill_id, .. } => data.skill(skill_id).is_some_and(|s| {
                    matches!(s.kind, SkillKind::PhysicalAttack | SkillKind::MagicAttack)
                }),
                TurnCommand::BasicAttack { .. } => true,
                _ => false,
            };
            if is_offensive_skill && candidate_targets(&cand.command) == Some(cap_ref) {
                let hp_pressure = features
                    .unit(cap_ref)
                    .map(|u| if u.hp_pct < 0.70 { 16.0 } else { 0.0 })
                    .unwrap_or(0.0);
                cand.score += 22.0 + attempt_mult * 6.0 + hp_pressure + if recent { 12.0 } else { 0.0 };
                cand.reason = "guardian_punish_capturer_dps";
            }
        }
    }
}

fn candidate_targets(cmd: &TurnCommand) -> Option<UnitRef> {
    match cmd {
        TurnCommand::BasicAttack { target }
        | TurnCommand::UseSkill { target, .. }
        | TurnCommand::UseArtifact { target, .. } => Some(*target),
        _ => None,
    }
}

/// Inject legal class heal / ward / cleanse candidates targeting the allied Bing+ wild summon
/// (generic `utility.rs` skips `ally.is_pet`, whereas guardians specifically protect the Bing+ beast).
fn inject_wild_boss_rescue_candidates(
    engine: &BattleEngine,
    data: &GameData,
    blackboard: &TeamBlackboard,
    actor: UnitRef,
    actor_feat: &UnitFeature,
    wild_boss: Option<WildBossPublicState>,
    candidates: &mut Vec<ScoredAction>,
) {
    let Some(wb) = wild_boss else { return };
    if actor_feat.is_pet || actor_feat.is_sealed_all || actor_feat.is_sealed_magic {
        return;
    }
    let Some(unit) = engine.unit(actor) else { return };
    let Some(cid) = unit.class_id else { return };
    let Some(cls) = data.class(cid) else { return };

    for skill in &cls.skills {
        if unit.mp < skill.mp_cost {
            continue;
        }
        let already = candidates.iter().any(|c| {
            matches!(&c.command, TurnCommand::UseSkill { skill_id, target } if skill_id == &skill.id && *target == wb.unit_ref)
        });
        if already {
            continue;
        }
        match skill.kind {
            SkillKind::Cleanse if wb.is_controlled && !blackboard.is_cleanse_planned(wb.unit_ref) => {
                candidates.push(ScoredAction {
                    command: TurnCommand::UseSkill { skill_id: skill.id.clone(), target: wb.unit_ref },
                    score: 120.0,
                    reason: "guardian_cleanse_wild_boss",
                    intent: ActionIntent::Cleanse(wb.unit_ref),
                });
            }
            SkillKind::Heal if wb.hp_pct < 0.55 => {
                let urgency = if wb.hp_pct < 0.35 { 135.0 } else { 90.0 };
                let planned = blackboard.planned_heal_on(wb.unit_ref);
                let score = if planned > 0 { urgency * 0.35 } else { urgency };
                let est = (actor_feat.effective_matk * (skill.power_pct / 100.0) + 320.0) as u32;
                let intent = if skill.target == game_data::TargetScope::AllyMulti {
                    ActionIntent::GroupHeal
                } else {
                    ActionIntent::SingleHeal { target: wb.unit_ref, expected_heal: est }
                };
                candidates.push(ScoredAction {
                    command: TurnCommand::UseSkill { skill_id: skill.id.clone(), target: wb.unit_ref },
                    score,
                    reason: "guardian_heal_wild_boss",
                    intent,
                });
            }
            SkillKind::Buff
                if skill.id == "jishi_phys_ward"
                    && wb.hp_pct < 0.65
                    && !blackboard.planned_phys_immune_targets.contains(&wb.unit_ref) =>
            {
                candidates.push(ScoredAction {
                    command: TurnCommand::UseSkill { skill_id: skill.id.clone(), target: wb.unit_ref },
                    score: if wb.hp_pct < 0.35 { 112.0 } else { 78.0 },
                    reason: "guardian_ward_wild_boss",
                    intent: ActionIntent::PhysWard(Some(wb.unit_ref)),
                });
            }
            _ => {}
        }
    }
}

/// Pure, deterministic, zero-cheat turn planner for 「秘境护灵使团」 + allied Bing+ wild summon.
pub fn decide_pet_realm_guardian_turn(
    engine: &BattleEngine,
    data: &GameData,
    my_side: BattleSide,
    telemetry: &PetRealmCaptureTelemetry,
) -> TeamTurnPlan {
    let features = BattleFeatures::extract(engine, data, my_side);
    let wild_boss = find_allied_wild_boss(engine, &features, my_side);
    let top_capturer = telemetry.top_capturer_threat(engine, my_side);

    let aggr = if !telemetry.last_turn_capturers.is_empty() { 1.16 } else { 1.06 };
    let strategy = StrategyConfig::from_profile(CombatProfile::Balanced).with_aggressiveness(aggr);
    let budget = strategy.resolve_budget(&features);
    let mut blackboard = TeamBlackboard::new();
    if let Some((cap_ref, attempts)) = top_capturer {
        if attempts >= 1 {
            blackboard.focus_kill_target = Some(cap_ref);
        }
    }

    let mut decisions = Vec::new();
    for actor in features.ally_decision_order() {
        let Some(actor_feat) = features.unit(actor) else { continue };
        let mut candidates = TeamDecisionPlanner::score_single_unit_candidates(
            engine, data, &features, &blackboard, budget, &strategy, actor,
        );
        inject_wild_boss_rescue_candidates(engine, data, &blackboard, actor, actor_feat, wild_boss, &mut candidates);
        shape_guardian_candidates(data, &features, &blackboard, actor_feat, wild_boss, top_capturer, telemetry, &mut candidates);
        candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
        let best = candidates.into_iter().next().unwrap_or(ScoredAction {
            command: TurnCommand::Defend,
            score: 0.0,
            reason: "fallback_defend",
            intent: ActionIntent::Defend,
        });
        blackboard.commit(&best.intent);
        decisions.push((actor, best));
    }

    TeamTurnPlan { decisions, blackboard }
}
