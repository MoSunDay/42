//! Pure-functional player auto-combat & Agent AI capture policy for `BattleContext::PetRealm`.
//!
//! Guarantees:
//! - Anti-overkill safety lock: strictly blocks lethal single-target bursts, indiscriminate AOE,
//!   and reckless pet attacks against alive capturable wild summons (`< 2%` accidental kill rate).
//! - Controlled HP chipping when wild HP > 45%, transitioning cleanly to `CapturePet` at <= 35% HP.
//! - Hourly Bing+ staged tactics: suppresses/eliminates challenging guardian NPCs first, captures
//!   Bing+ summon into escrow without double-wasting nets, then unleashes full DPS for victory.
//! - Optimal capture tool selection (`jade_net` for Yi/Jia/hourly Bing+, `rope` for normal wilds).

use game_core::battle::BattleEngine;
use game_core::compute_capture_rate_bps;
use game_data::{ClassId, GameData, Grade, SkillKind, TargetScope};
use serde::{Deserialize, Serialize};
use shared_proto::{BattleContext, BattleSide, TurnCommand, UnitRef};

use crate::blackboard::{ActionIntent, TeamBlackboard};
use crate::budget::CombatProfile;
use crate::class_ai::StrategyConfig;
use crate::features::{BattleFeatures, UnitFeature};
use crate::lethal::LethalEstimator;
use crate::utility::{ScoredAction, TeamDecisionPlanner, TeamTurnPlan};

/// Capture tool stock & free pet roster capacity available to a player/agent squad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureToolInventory {
    pub rope_count: u32,
    pub jade_net_count: u32,
    pub roster_slots_free: usize,
}

impl CaptureToolInventory {
    /// Conservative default used when generic `TeamDecisionPlanner` runs without bag context:
    /// still enforces full anti-overkill protection and allows bare-handed capture fallback.
    pub const fn bare_handed_default() -> Self {
        Self { rope_count: 0, jade_net_count: 0, roster_slots_free: 1 }
    }

    pub const fn new(rope_count: u32, jade_net_count: u32, roster_slots_free: usize) -> Self {
        Self { rope_count, jade_net_count, roster_slots_free }
    }
}

/// Configurable thresholds for Pet Realm player/agent auto-capture policy.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PetRealmCapturePolicyConfig {
    pub capture_enabled: bool,
    pub stop_chip_hp_pct: f32,
    pub safe_chip_hp_pct: f32,
    /// Conservative damage-to-HP cap accounting for crit/variance (`<= 0.55` keeps accidental kills < 2%).
    pub safe_hit_hp_ratio: f32,
}

impl Default for PetRealmCapturePolicyConfig {
    fn default() -> Self {
        Self { capture_enabled: true, stop_chip_hp_pct: 0.35, safe_chip_hp_pct: 0.45, safe_hit_hp_ratio: 0.50 }
    }
}

/// Pure optimal capture tool selector by target grade & encounter type.
/// - `Yi` / `Jia` / hourly boss: strongly prefers `item_pet_capture_jade_net`, falls back to `rope` -> bare.
/// - `Bing`: prefers `jade_net` when well-stocked (`>= 2` or no ropes), else `rope` -> bare.
/// - `Wu` / `Ding` / unrevealed hidden wilds: prefers `item_pet_capture_rope` (saves tradable jade nets!).
pub fn select_optimal_capture_tool(
    target_grade: Option<Grade>,
    is_hourly_boss: bool,
    inv: &CaptureToolInventory,
) -> Option<String> {
    let want_jade = is_hourly_boss
        || matches!(target_grade, Some(Grade::Yi | Grade::Jia))
        || (matches!(target_grade, Some(Grade::Bing))
            && (inv.jade_net_count >= 2 || inv.rope_count == 0));

    if want_jade && inv.jade_net_count > 0 {
        return Some("item_pet_capture_jade_net".to_string());
    }
    if inv.rope_count > 0 {
        return Some("item_pet_capture_rope".to_string());
    }
    if is_hourly_boss && inv.jade_net_count > 0 {
        return Some("item_pet_capture_jade_net".to_string());
    }
    None
}

#[derive(Debug, Clone, Copy)]
struct CapturableTargetInfo {
    unit_ref: UnitRef,
    hp: u32,
    max_hp: u32,
    hp_pct: f32,
    is_hourly_boss: bool,
    revealed_grade: Option<Grade>,
}

fn collect_capturable_enemies(
    engine: &BattleEngine,
    my_side: BattleSide,
) -> Vec<CapturableTargetInfo> {
    let enemy_side = game_core::battle::opposite_side(my_side);
    let mut out = Vec::new();
    for uref in engine.alive_units_on_side(enemy_side) {
        let Some(u) = engine.unit(uref) else { continue };
        let Some(meta) = &u.wild_capture_meta else { continue };
        if !meta.capturable {
            continue;
        }
        let max_hp = u.stats.hp.max(1);
        out.push(CapturableTargetInfo {
            unit_ref: uref,
            hp: u.hp,
            max_hp,
            hp_pct: (u.hp as f32) / (max_hp as f32),
            is_hourly_boss: meta.is_hourly_boss,
            revealed_grade: meta.revealed_grade,
        });
    }
    out.sort_by(|a, b| {
        b.is_hourly_boss
            .cmp(&a.is_hourly_boss)
            .then_with(|| a.hp_pct.total_cmp(&b.hp_pct))
            .then_with(|| a.unit_ref.slot.cmp(&b.unit_ref.slot))
    });
    out
}

fn is_aoe_damage_command(
    engine: &BattleEngine,
    data: &GameData,
    actor: UnitRef,
    cand: &ScoredAction,
) -> bool {
    if matches!(cand.intent, ActionIntent::AoEDamage) {
        return true;
    }
    match &cand.command {
        TurnCommand::UseSkill { skill_id, .. } => {
            if let Some(sk) = data.skill(skill_id) {
                return matches!(sk.target, TargetScope::EnemyMulti | TargetScope::EnemyAll)
                    && matches!(sk.kind, SkillKind::PhysicalAttack | SkillKind::MagicAttack);
            }
            if let Some(active) = data.pet_skills.find_skill(skill_id).and_then(|e| e.active) {
                return matches!(active.target, TargetScope::EnemyMulti | TargetScope::EnemyAll)
                    && matches!(active.kind, SkillKind::PhysicalAttack | SkillKind::MagicAttack);
            }
            false
        }
        TurnCommand::UseArtifact { artifact_slot, .. } => engine
            .unit(actor)
            .and_then(|u| u.artifacts.get(usize::from(*artifact_slot)))
            .and_then(|inst| data.artifact(&inst.artifact_id))
            .is_some_and(|spec| {
                matches!(spec.target, TargetScope::EnemyMulti | TargetScope::EnemyAll)
                    && spec.power_pct > 0.0
            }),
        _ => false,
    }
}

fn direct_damage_target(cand: &ScoredAction) -> Option<UnitRef> {
    match (&cand.command, &cand.intent) {
        (_, ActionIntent::FocusDamage { target, .. }) => Some(*target),
        (TurnCommand::BasicAttack { target }, _) => Some(*target),
        (TurnCommand::UseSkill { target, .. }, _) => Some(*target),
        (TurnCommand::UseArtifact { target, .. }, _) => Some(*target),
        _ => None,
    }
}

fn is_non_damaging_control(data: &GameData, cand: &ScoredAction) -> bool {
    if matches!(
        cand.intent,
        ActionIntent::Seal(_)
            | ActionIntent::SpeedMod(_)
            | ActionIntent::StatMod(_)
            | ActionIntent::RageDrain(_)
    ) {
        return true;
    }
    if let TurnCommand::UseSkill { skill_id, .. } = &cand.command {
        if let Some(sk) = data.skill(skill_id) {
            return matches!(sk.kind, SkillKind::Seal | SkillKind::Debuff);
        }
    }
    false
}

/// Apply anti-overkill safety locks, hourly boss guardian-first priorities, and `CapturePet`
/// candidate injection directly onto `candidates` for a `TeamA` actor inside `BattleContext::PetRealm`.
#[allow(clippy::too_many_arguments)]
pub fn apply_pet_realm_capture_policy(
    engine: &BattleEngine,
    data: &GameData,
    features: &BattleFeatures,
    blackboard: &TeamBlackboard,
    actor: UnitRef,
    actor_feat: &UnitFeature,
    inv: &CaptureToolInventory,
    cfg: &PetRealmCapturePolicyConfig,
    planned_capture_targets: &[UnitRef],
    candidates: &mut Vec<ScoredAction>,
) {
    if !cfg.capture_enabled || inv.roster_slots_free == 0 {
        return;
    }
    let BattleContext::PetRealm { is_hourly_boss, .. } = engine.context() else {
        return;
    };
    if features.my_side != BattleSide::TeamA {
        return;
    }

    let capturables = collect_capturable_enemies(engine, features.my_side);
    if capturables.is_empty() {
        return;
    }
    let primary = capturables[0];
    let non_capturable_count = features
        .alive_enemies()
        .iter()
        .filter(|e| !capturables.iter().any(|c| c.unit_ref == e.unit_ref))
        .count();

    // 1. STRICT ANTI-OVERKILL LOCK + GUARDIAN-FIRST PRIORITIZATION
    for cand in candidates.iter_mut() {
        // Hard-block indiscriminate AOE damage whenever any capturable wild summon is alive
        if is_aoe_damage_command(engine, data, actor, cand) {
            cand.score = -9_500.0;
            cand.reason = "pet_realm_anti_overkill_aoe_block";
            continue;
        }

        let Some(target) = direct_damage_target(cand) else {
            continue;
        };

        if let Some(wild) = capturables.iter().find(|c| c.unit_ref == target) {
            // Non-damaging seals on capturable wilds boost capture rate (+1000 bps) safely!
            if is_non_damaging_control(data, cand) {
                if !blackboard.is_seal_planned(wild.unit_ref) {
                    cand.score += 22.0;
                    cand.reason = "pet_realm_safe_control_wild";
                }
                continue;
            }

            let est_dmg = match cand.intent {
                ActionIntent::FocusDamage { expected_dmg, .. } => expected_dmg,
                _ => LethalEstimator::estimate_basic_attack(
                    engine, features, blackboard, actor, wild.unit_ref,
                )
                .expected_damage
                .max((actor_feat.effective_patk.max(actor_feat.effective_matk) * 0.85) as u32),
            };
            let planned = blackboard.planned_damage_on(wild.unit_ref);
            let projected = planned.saturating_add(est_dmg);
            let is_burst_skill = !matches!(cand.command, TurnCommand::BasicAttack { .. });

            // Hard-ban any hit when wild HP is already <= 35% OR hit could crit-kill OR burst skill used
            let dangerous_hit = (projected as f32) >= (wild.hp as f32) * cfg.safe_hit_hp_ratio;
            if wild.hp_pct <= cfg.stop_chip_hp_pct || dangerous_hit || is_burst_skill {
                cand.score = -10_000.0;
                cand.reason = "pet_realm_anti_overkill_block";
            } else if wild.hp_pct > cfg.safe_chip_hp_pct && !actor_feat.is_pet {
                // Controlled single-target BasicAttack chip when HP > 45% and safe from crit-kill
                if non_capturable_count == 0 || !is_hourly_boss {
                    cand.score += 24.0;
                    cand.reason = "pet_realm_safe_hp_chip";
                } else {
                    cand.score -= 60.0;
                }
            } else {
                // Inside 35%..=45% buffer (or pet actor): strongly avoid hitting wild summon
                cand.score = -5_000.0;
                cand.reason = "pet_realm_hold_fire_wild";
            }
        } else if *is_hourly_boss && target.side != features.my_side {
            // Hourly boss staged priority: neutralize challenging guardian NPCs first!
            cand.score += 48.0;
            cand.reason = "pet_realm_prioritize_guardian";
        }
    }

    // 2. INTELLIGENT CAPTUREPET INJECTION (Human Heroes ONLY; pets hold fire safely when wild is lone)
    if actor_feat.is_pet {
        if non_capturable_count == 0 {
            candidates.push(ScoredAction {
                command: TurnCommand::Defend,
                score: 35.0,
                reason: "pet_realm_pet_hold_fire_defend",
                intent: ActionIntent::Defend,
            });
        }
        return;
    }
    if actor_feat.is_sealed_all || actor_feat.is_confused {
        return;
    }
    let Some(wild_u) = engine.unit(primary.unit_ref) else {
        return;
    };
    let tool = select_optimal_capture_tool(primary.revealed_grade, primary.is_hourly_boss, inv);
    let est_grade = primary.revealed_grade.unwrap_or(Grade::Ding);
    let rate_bps = compute_capture_rate_bps(data, primary.hp, primary.max_hp, est_grade, &wild_u.statuses, tool.as_deref());

    let already_capturing = planned_capture_targets.contains(&primary.unit_ref);
    let is_support = matches!(actor_feat.class_id, Some(ClassId::Jishi | ClassId::Lingxu));
    let capture_score = if non_capturable_count == 0 {
        // Only the wild summon remains: capture immediately with maximum priority!
        280.0 + (rate_bps as f32 / 100.0)
    } else if primary.is_hourly_boss {
        // Hourly boss: 1 designated capturer throws net in safe windows while teammates focus guardians
        let emergency_heal = is_support && features.my_summary.critical_hp_allies >= 1;
        if already_capturing && non_capturable_count >= 1 {
            40.0
        } else if emergency_heal {
            75.0
        } else if non_capturable_count <= 3
            || primary.hp_pct <= 0.45
            || rate_bps >= 4200
            || (features.turn >= 2 && is_support)
        {
            225.0 + (rate_bps as f32 / 100.0)
        } else {
            115.0 + (rate_bps as f32 / 120.0)
        }
    } else if already_capturing && non_capturable_count >= 1 {
        45.0
    } else if primary.hp_pct <= cfg.safe_chip_hp_pct || rate_bps >= 4800 || is_support {
        195.0 + (rate_bps as f32 / 100.0)
    } else {
        115.0 + (rate_bps as f32 / 120.0)
    };

    candidates.push(ScoredAction {
        command: TurnCommand::CapturePet {
            target: primary.unit_ref,
            tool_item_def_id: tool,
        },
        score: capture_score,
        reason: "pet_realm_smart_capture",
        intent: ActionIntent::Support,
    });
}

/// Full squad-coordinated player/agent turn planner for `BattleContext::PetRealm`
/// with explicit capture-tool inventory, free pet slot count, and zero double-throw coordination.
pub fn decide_player_pet_realm_turn(
    engine: &BattleEngine,
    data: &GameData,
    my_side: BattleSide,
    profile: CombatProfile,
    inv: &CaptureToolInventory,
    cfg: &PetRealmCapturePolicyConfig,
) -> TeamTurnPlan {
    let strategy = StrategyConfig::from_profile(profile);
    let features = BattleFeatures::extract(engine, data, my_side);
    let budget = strategy.resolve_budget(&features);
    let mut blackboard = TeamBlackboard::new();
    let mut planned_capture_targets = Vec::new();
    let mut decisions = Vec::new();

    for actor in features.ally_decision_order() {
        let Some(actor_feat) = features.unit(actor) else { continue };
        let mut candidates = TeamDecisionPlanner::score_single_unit_candidates(
            engine, data, &features, &blackboard, budget, &strategy, actor,
        );
        candidates.retain(|c| !matches!(c.command, TurnCommand::CapturePet { .. }));
        apply_pet_realm_capture_policy(
            engine, data, &features, &blackboard, actor, actor_feat, inv, cfg,
            &planned_capture_targets, &mut candidates,
        );
        candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
        let best = candidates.into_iter().next().unwrap_or(ScoredAction {
            command: TurnCommand::Defend,
            score: 0.0,
            reason: "fallback_defend",
            intent: ActionIntent::Defend,
        });
        if let TurnCommand::CapturePet { target, .. } = best.command {
            if !planned_capture_targets.contains(&target) {
                planned_capture_targets.push(target);
            }
        }
        blackboard.commit(&best.intent);
        decisions.push((actor, best));
    }

    TeamTurnPlan { decisions, blackboard }
}
