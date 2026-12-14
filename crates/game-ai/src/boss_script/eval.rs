//! Trigger evaluation and forced-command directive execution for `BossScriptRuntime`.

use game_core::battle::{unit_key, BattleEngine};
use game_core::battle::status::apply_or_refresh_status;
use game_data::GameData;
use shared_proto::{BattleSide, TurnCommand, UnitRef};

use crate::blackboard::ActionIntent;
use crate::features::BattleFeatures;
use crate::utility::ScoredAction;

use super::types::{BossActionDirective, BossTargetPolicy, BossTrigger};

pub(super) fn trigger_matches(
    engine: &BattleEngine,
    boss_side: BattleSide,
    turn: u16,
    trigger: &BossTrigger,
) -> bool {
    match trigger {
        BossTrigger::OnTurnStart { turn: t } => turn == *t,
        BossTrigger::OnOddTurn => turn % 2 == 1,
        BossTrigger::OnEvenTurn => turn.is_multiple_of(2),
        BossTrigger::OnTurnInterval { every, offset } => {
            *every > 0 && turn >= *offset && (turn - *offset).is_multiple_of(*every)
        }
        BossTrigger::OnHpBelow { boss_slot, pct } => {
            let u_ref = UnitRef {
                side: boss_side,
                slot: *boss_slot,
            };
            engine.unit(u_ref).is_some_and(|u| {
                u.alive && ((u.hp as u64 * 100) / u.stats.hp.max(1) as u64) <= (*pct as u64)
            })
        }
        BossTrigger::OnAllyDied { watched_slot } => {
            let u_ref = UnitRef {
                side: boss_side,
                slot: *watched_slot,
            };
            engine.unit(u_ref).is_some_and(|u| !u.alive)
        }
        BossTrigger::OnRageThreshold {
            boss_slot,
            min_rage,
        } => {
            let u_ref = UnitRef {
                side: boss_side,
                slot: *boss_slot,
            };
            engine
                .unit(u_ref)
                .is_some_and(|u| u.alive && u.rage >= *min_rage)
        }
    }
}

fn resolve_target_policy(
    engine: &BattleEngine,
    boss_side: BattleSide,
    actor: UnitRef,
    policy: BossTargetPolicy,
) -> UnitRef {
    let features = BattleFeatures::extract(engine, &GameData::load_embedded().unwrap(), boss_side);
    match policy {
        BossTargetPolicy::SelfUnit => actor,
        BossTargetPolicy::LowestHpEnemy => features
            .alive_enemies()
            .into_iter()
            .min_by(|a, b| a.hp_pct.total_cmp(&b.hp_pct))
            .map(|u| u.unit_ref)
            .unwrap_or(actor),
        BossTargetPolicy::HighestThreatEnemy => features
            .alive_enemies()
            .into_iter()
            .max_by(|a, b| a.threat_score.total_cmp(&b.threat_score))
            .map(|u| u.unit_ref)
            .unwrap_or(actor),
        BossTargetPolicy::LowestHpAlly => features
            .alive_allies()
            .into_iter()
            .min_by(|a, b| a.hp_pct.total_cmp(&b.hp_pct))
            .map(|u| u.unit_ref)
            .unwrap_or(actor),
        BossTargetPolicy::SpecificAllySlot(s) => UnitRef {
            side: boss_side,
            slot: s,
        },
    }
}

pub(super) fn apply_directive(
    engine: &mut BattleEngine,
    data: &GameData,
    boss_side: BattleSide,
    directive: &BossActionDirective,
    forced: &mut std::collections::BTreeMap<(u8, u8), ScoredAction>,
) -> bool {
    match directive {
        BossActionDirective::ApplyPhaseAura {
            actor_slot,
            status_key,
            turns,
            value,
            bonus_rage,
        } => {
            let u_ref = UnitRef {
                side: boss_side,
                slot: *actor_slot,
            };
            let Some(u) = engine.unit_mut(u_ref) else {
                return false;
            };
            if !u.alive {
                return false;
            }
            if !status_key.is_empty() && *turns > 0 {
                apply_or_refresh_status(&mut u.statuses, status_key.clone(), *turns, *value);
            }
            if *bonus_rage != 0 {
                let _ = u.change_rage(*bonus_rage);
            }
            true
        }
        BossActionDirective::ForceSkill {
            actor_slot,
            skill_id,
            target_policy,
        } => {
            let actor = UnitRef {
                side: boss_side,
                slot: *actor_slot,
            };
            if forced.contains_key(&unit_key(actor)) {
                return false;
            }
            let can_cast = engine.unit(actor).is_some_and(|u| {
                u.alive
                    && !game_core::battle::is_resting(&u.statuses)
                    && !game_core::battle::is_sealed_all(&u.statuses)
                    && !game_core::battle::is_sealed_magic(&u.statuses)
                    && data.skill(skill_id).is_some_and(|sk| u.mp >= sk.mp_cost)
            });
            if !can_cast {
                return false;
            }
            let target = resolve_target_policy(engine, boss_side, actor, *target_policy);
            forced.insert(
                unit_key(actor),
                ScoredAction {
                    command: TurnCommand::UseSkill {
                        skill_id: skill_id.clone(),
                        target,
                    },
                    score: 500.0,
                    reason: "boss_script_force_skill",
                    intent: ActionIntent::AoEDamage,
                },
            );
            true
        }
        BossActionDirective::ForceArtifact {
            actor_slot,
            artifact_slot,
            target_policy,
        } => {
            let actor = UnitRef {
                side: boss_side,
                slot: *actor_slot,
            };
            if forced.contains_key(&unit_key(actor)) {
                return false;
            }
            let can_cast = engine.unit(actor).is_some_and(|u| {
                u.alive
                    && !game_core::battle::is_resting(&u.statuses)
                    && !game_core::battle::is_sealed_all(&u.statuses)
                    && !game_core::battle::is_sealed_artifact(&u.statuses)
                    && u.artifacts
                        .get(*artifact_slot as usize)
                        .and_then(|a| data.artifact(&a.artifact_id))
                        .is_some_and(|spec| u.rage >= spec.rage_cost)
            });
            if !can_cast {
                return false;
            }
            let target = resolve_target_policy(engine, boss_side, actor, *target_policy);
            forced.insert(
                unit_key(actor),
                ScoredAction {
                    command: TurnCommand::UseArtifact {
                        artifact_slot: *artifact_slot,
                        target,
                    },
                    score: 520.0,
                    reason: "boss_script_force_artifact",
                    intent: ActionIntent::GroupHeal,
                },
            );
            true
        }
        BossActionDirective::SummonGuardian {
            owner_slot,
            loadout_slot,
        } => {
            let owner = UnitRef {
                side: boss_side,
                slot: *owner_slot,
            };
            if forced.contains_key(&unit_key(owner)) {
                return false;
            }
            if engine.validate_summon_pet(data, owner, *loadout_slot).is_err() {
                return false;
            }
            forced.insert(
                unit_key(owner),
                ScoredAction {
                    command: TurnCommand::SummonPet {
                        loadout_slot: *loadout_slot,
                    },
                    score: 510.0,
                    reason: "boss_script_summon_guardian",
                    intent: ActionIntent::SummonPet,
                },
            );
            true
        }
        BossActionDirective::ReviveTwinIfPartnerAlive {
            twin_a_slot,
            twin_b_slot,
        } => {
            let a_ref = UnitRef {
                side: boss_side,
                slot: *twin_a_slot,
            };
            let b_ref = UnitRef {
                side: boss_side,
                slot: *twin_b_slot,
            };
            let a_alive = engine.unit(a_ref).is_some_and(|u| u.alive);
            let b_alive = engine.unit(b_ref).is_some_and(|u| u.alive);
            let (reviver, fallen) = match (a_alive, b_alive) {
                (true, false) => (a_ref, b_ref),
                (false, true) => (b_ref, a_ref),
                _ => return false, // Both alive or BOTH defeated (puzzle solved!)
            };
            if forced.contains_key(&unit_key(reviver)) {
                return false;
            }
            // If reviver is sealed, twin revive is cleanly interrupted by player control!
            let sealed = engine.unit(reviver).is_some_and(|u| {
                game_core::battle::is_sealed_all(&u.statuses)
                    || game_core::battle::is_sealed_artifact(&u.statuses)
            });
            if sealed {
                return false;
            }
            // Twin uses equipped 返魂招灵篆 (slot 0) or revival medicine to resurrect partner
            let has_revive_art = engine.unit(reviver).is_some_and(|u| {
                u.artifacts
                    .get(0)
                    .is_some_and(|a| a.artifact_id == "art_fanhun_talisman")
                    && u.rage >= 120
            });
            let cmd = if has_revive_art {
                TurnCommand::UseArtifact {
                    artifact_slot: 0,
                    target: fallen,
                }
            } else if let Some(revive_med_id) = crate::item_selector::select_battle_medicine_id(
                data,
                game_data::ItemSubCategory::HealHp,
                true,
            ) {
                TurnCommand::UseMedicine {
                    medicine_id: revive_med_id,
                    target: fallen,
                }
            } else {
                return false;
            };
            forced.insert(
                unit_key(reviver),
                ScoredAction {
                    command: cmd,
                    score: 540.0,
                    reason: "boss_script_twin_revive",
                    intent: ActionIntent::Revive(fallen),
                },
            );
            true
        }
    }
}
