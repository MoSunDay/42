//! Action speed ordering, turn action dispatch & stealth-aware target resolution.

use game_data::GameData;
use shared_proto::{BattleEvent, TurnCommand, UnitRef};

use crate::battle::pet_skills::{
    has_clear_mind, is_undying_wraith, pet_last_stand_chance, pet_revive_lotus_params,
    pet_swift_feed_params, SurvivalContext,
};
use crate::battle::status::{
    is_confused, is_dazed, is_resting, is_sealed_all, is_sealed_artifact, is_sealed_magic,
};
use crate::battle::unit::BattleUnit;

use super::turn_tick::command_speed_factor;
use super::{can_unit_queue_command, opposite_side, unit_key, BattleEngine, OrderedAction};

impl BattleEngine {
    pub(super) fn compute_action_order(&mut self, data: &GameData) -> Vec<OrderedAction> {
        let mut list = Vec::with_capacity(self.pending_commands.len());
        let commands: Vec<((u8, u8), TurnCommand)> = self
            .pending_commands
            .iter()
            .map(|(k, v)| (*k, v.clone()))
            .collect();

        for (key, cmd) in commands {
            let Some(unit) = self.units.get(&key) else {
                continue;
            };
            if !can_unit_queue_command(unit) {
                continue;
            }
            let base_spd = unit.effective_speed();
            let factor = if unit.pending_delayed_strike.is_some() {
                data.skill("tianjian_cangfeng_strike")
                    .map(|s| s.speed_factor)
                    .unwrap_or(1.60)
            } else if let TurnCommand::UseArtifact { artifact_slot, .. } = &cmd {
                self.artifact_speed_factor(data, unit.unit_ref, *artifact_slot)
            } else if matches!(cmd, TurnCommand::UseMedicine { .. }) {
                pet_swift_feed_params(unit).0
            } else {
                command_speed_factor(data, &cmd)
            };
            // Mild speed jitter ("乱敏") in [0.95, 1.05]
            let jitter = 0.95 + self.rng.gen_f32() * 0.10;
            let final_spd = base_spd * factor * jitter;
            let quantized = (final_spd * 1000.0).round().max(1.0) as u64;
            list.push(OrderedAction {
                actor: unit.unit_ref,
                command: cmd,
                effective_speed_x1000: quantized,
                jitter_factor: jitter,
            });
        }

        // Deterministic sort: highest effective speed first, ties broken by canonical (side, slot)
        list.sort_by(|a, b| {
            b.effective_speed_x1000
                .cmp(&a.effective_speed_x1000)
                .then_with(|| unit_key(a.actor).cmp(&unit_key(b.actor)))
        });
        list
    }

    pub(super) fn execute_action(
        &mut self,
        data: &GameData,
        actor: UnitRef,
        command: TurnCommand,
        events: &mut Vec<BattleEvent>,
    ) {
        let Some(actor_unit) = self.units.get(&unit_key(actor)) else {
            return;
        };
        if !actor_unit.alive {
            return;
        }
        // A pet summoned/swapped onto the field earlier this same turn waits until next turn to act
        if actor_unit.is_pet && actor_unit.summoned_on_turn == self.turn {
            return;
        }

        // Rest turn interrupts any action deterministically
        if is_resting(&actor_unit.statuses) {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "resting".into(),
            });
            return;
        }

        // 震荡 (`p_daze`) interrupts unacted action this turn and clears immediately
        if is_dazed(&actor_unit.statuses) {
            if let Some(u) = self.units.get_mut(&unit_key(actor)) {
                u.statuses.retain(|s| s.key != "dazed");
            }
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "dazed_interrupted".into(),
            });
            return;
        }

        // Pending 藏锋蓄势 follow-up releases automatically unless resting or double-sealed
        let queued_delayed = self
            .units
            .get(&unit_key(actor))
            .and_then(|u| u.pending_delayed_strike);
        if let Some(delayed_target) = queued_delayed {
            if let Some(u) = self.units.get(&unit_key(actor)) {
                if is_sealed_all(&u.statuses) {
                    if let Some(um) = self.units.get_mut(&unit_key(actor)) {
                        um.pending_delayed_strike = None;
                    }
                    events.push(BattleEvent::ActionSkipped {
                        actor,
                        reason: "sealed_both".into(),
                    });
                    return;
                }
            }
            self.resolve_pending_delayed_strike(data, actor, delayed_target, events);
            return;
        }

        // Chaos overrides action into a random basic attack unless protected by 澄明 or 幽冥魂
        let command = if is_confused(&actor_unit.statuses)
            && !has_clear_mind(actor_unit)
            && !is_undying_wraith(actor_unit)
        {
            let candidates: Vec<UnitRef> = self
                .units
                .values()
                .filter(|u| u.alive && u.unit_ref != actor)
                .map(|u| u.unit_ref)
                .collect();
            if candidates.is_empty() {
                events.push(BattleEvent::ActionSkipped {
                    actor,
                    reason: "chaos_no_target".into(),
                });
                return;
            }
            let idx = self.rng.gen_index(candidates.len());
            TurnCommand::BasicAttack {
                target: candidates[idx],
            }
        } else {
            command
        };

        // Seal restrictions (granular: double seal / magic seal / artifact seal)
        if let Some(u) = self.units.get(&unit_key(actor)) {
            if is_sealed_all(&u.statuses)
                && matches!(
                    command,
                    TurnCommand::BasicAttack { .. }
                        | TurnCommand::UseSkill { .. }
                        | TurnCommand::UseArtifact { .. }
                )
            {
                events.push(BattleEvent::ActionSkipped {
                    actor,
                    reason: "sealed_both".into(),
                });
                return;
            }
            if is_sealed_magic(&u.statuses) && matches!(command, TurnCommand::UseSkill { .. }) {
                events.push(BattleEvent::ActionSkipped {
                    actor,
                    reason: "sealed_magic".into(),
                });
                return;
            }
            if is_sealed_artifact(&u.statuses) && matches!(command, TurnCommand::UseArtifact { .. })
            {
                events.push(BattleEvent::ActionSkipped {
                    actor,
                    reason: "sealed_artifact".into(),
                });
                return;
            }
        }

        match command {
            TurnCommand::Defend => {
                if let Some(u) = self.units.get_mut(&unit_key(actor)) {
                    u.defending = true;
                }
                events.push(BattleEvent::UnitDefended { unit: actor });
            }
            TurnCommand::Protect { ally } => {
                let valid = ally != actor
                    && ally.side == actor.side
                    && self.units.get(&unit_key(ally)).is_some_and(|u| u.alive);
                if valid {
                    if let Some(u) = self.units.get_mut(&unit_key(actor)) {
                        u.protecting = Some(ally);
                    }
                } else {
                    events.push(BattleEvent::ActionSkipped {
                        actor,
                        reason: "invalid_protect_target".into(),
                    });
                }
            }
            TurnCommand::BasicAttack { target } => {
                self.resolve_basic_attack(actor, target, events);
            }
            TurnCommand::UseMedicine { medicine_id, target } => {
                self.resolve_medicine(data, actor, target, &medicine_id, events);
            }
            TurnCommand::Retreat => {
                if self.context.is_pvp() {
                    events.push(BattleEvent::ActionSkipped {
                        actor,
                        reason: "cannot_retreat_in_pvp".into(),
                    });
                } else {
                    self.retreated_side = Some(actor.side);
                    events.push(BattleEvent::UnitRetreated {
                        actor,
                        side: actor.side,
                    });
                }
            }
            TurnCommand::UseSkill { skill_id, target } => {
                self.resolve_skill(data, actor, &skill_id, target, events);
            }
            TurnCommand::UseArtifact { artifact_slot, target } => {
                self.resolve_artifact(data, actor, artifact_slot, target, events);
            }
            TurnCommand::SummonPet { loadout_slot } => {
                self.resolve_summon_pet(data, actor, loadout_slot, events);
            }
            TurnCommand::CapturePet {
                target,
                tool_item_def_id,
            } => {
                self.resolve_capture_pet(data, actor, target, tool_item_def_id.as_deref(), events);
            }
        }
    }

    pub(in crate::battle) fn apply_unit_damage(
        &mut self,
        target: UnitRef,
        raw_damage: u32,
        grant_rage: bool,
    ) -> Option<crate::battle::unit::DamageResolution> {
        self.apply_unit_damage_from(None, target, raw_damage, grant_rage)
    }

    pub(in crate::battle) fn apply_unit_damage_from(
        &mut self,
        attacker: Option<UnitRef>,
        target: UnitRef,
        raw_damage: u32,
        grant_rage: bool,
    ) -> Option<crate::battle::unit::DamageResolution> {
        let ctx = SurvivalContext::from_attacker(
            attacker.and_then(|a| self.units.get(&unit_key(a))),
        );
        let (needs_blessed_roll, needs_last_stand_roll) = self
            .units
            .get(&unit_key(target))
            .map(|u| {
                let lethal = u.alive
                    && raw_damage > 0
                    && raw_damage.saturating_sub(raw_damage.min(u.shield)) >= u.hp
                    && !u.survive_fatal_available;
                if !lethal {
                    (false, false)
                } else {
                    (
                        pet_revive_lotus_params(u, ctx.attacker_judgment_tier).is_some(),
                        pet_last_stand_chance(u, ctx.attacker_judgment_tier).is_some(),
                    )
                }
            })
            .unwrap_or((false, false));
        let blessed_roll = if needs_blessed_roll {
            Some(self.rng.gen_pct())
        } else {
            None
        };
        let last_stand_roll = if needs_last_stand_roll {
            Some(self.rng.gen_pct())
        } else {
            None
        };
        self.units.get_mut(&unit_key(target)).map(|u| {
            u.apply_damage_with_survival(raw_damage, grant_rage, blessed_roll, last_stand_roll, ctx)
        })
    }

    pub(in crate::battle) fn actor_has_perception(&self, actor: UnitRef) -> bool {
        self.units
            .get(&unit_key(actor))
            .is_some_and(BattleUnit::has_perception)
    }

    pub(in crate::battle) fn is_targetable_enemy(&self, actor: UnitRef, target: UnitRef) -> bool {
        let enemy_side = opposite_side(actor.side);
        if target.side != enemy_side {
            return false;
        }
        let perception = self.actor_has_perception(actor);
        self.units
            .get(&unit_key(target))
            .is_some_and(|u| u.alive && (perception || !u.is_stealthed()))
    }

    pub(in crate::battle) fn resolve_hostile_enemy_target(
        &self,
        actor: UnitRef,
        requested: UnitRef,
        allow_taunt_redirect: bool,
    ) -> Option<UnitRef> {
        let enemy_side = opposite_side(actor.side);
        let perception = self.actor_has_perception(actor);

        if allow_taunt_redirect {
            if let Some(taunter) = self
                .units
                .values()
                .find(|u| {
                    u.unit_ref.side == enemy_side
                        && u.alive
                        && u.is_taunting()
                        && (perception || !u.is_stealthed())
                })
                .map(|u| u.unit_ref)
            {
                return Some(taunter);
            }
        }

        if self.is_targetable_enemy(actor, requested) {
            return Some(requested);
        }

        self.units
            .values()
            .find(|u| {
                u.unit_ref.side == enemy_side && u.alive && (perception || !u.is_stealthed())
            })
            .map(|u| u.unit_ref)
    }

    pub(in crate::battle) fn select_hostile_enemy_targets(
        &self,
        actor: UnitRef,
        requested: UnitRef,
        max_targets: usize,
    ) -> Vec<UnitRef> {
        let enemy_side = opposite_side(actor.side);
        let perception = self.actor_has_perception(actor);
        let mut out = Vec::new();
        if let Some(primary) = self.resolve_hostile_enemy_target(actor, requested, false) {
            out.push(primary);
        }
        let mut others: Vec<&BattleUnit> = self
            .units
            .values()
            .filter(|u| {
                u.unit_ref.side == enemy_side
                    && u.alive
                    && (perception || !u.is_stealthed())
                    && !out.contains(&u.unit_ref)
            })
            .collect();
        others.sort_by(|a, b| {
            b.stats
                .spd
                .cmp(&a.stats.spd)
                .then_with(|| a.unit_ref.slot.cmp(&b.unit_ref.slot))
        });
        for u in others {
            if out.len() >= max_targets {
                break;
            }
            out.push(u.unit_ref);
        }
        out
    }

    pub(in crate::battle) fn break_actor_stealth(&mut self, actor: UnitRef) {
        if let Some(u) = self.units.get_mut(&unit_key(actor)) {
            u.statuses.retain(|s| s.key != "stealth");
        }
    }

}
