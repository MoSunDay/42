//! Medicine application, end-of-turn DoT/status tick, victory detection & speed factors.

use game_data::{GameData, MedicineCategory};
use shared_proto::{BattleEvent, BattleSide, TurnCommand, UnitRef};

use crate::battle::pet_skills::{
    apply_end_of_turn_pet_survival, has_special_pet_skill, is_undying_wraith,
    pet_swift_feed_params, side_index,
};
use crate::battle::status::{
    end_of_turn_dot_damage, is_any_sealed, is_sealed_medicine, tick_end_of_turn_statuses,
    venom_anti_heal_pct,
};
use crate::medicines::apply_medicine;

use super::{opposite_side, unit_key, BattleEngine};

impl BattleEngine {
    pub(super) fn resolve_medicine(
        &mut self,
        data: &GameData,
        actor: UnitRef,
        target: UnitRef,
        medicine_id: &str,
        events: &mut Vec<BattleEvent>,
    ) {
        let Some(target_unit) = self.units.get(&unit_key(target)) else {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "medicine_target_not_found".into(),
            });
            return;
        };
        if target_unit.departed {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "medicine_target_departed".into(),
            });
            return;
        }
        if !target_unit.alive
            && (target_unit.is_pet
                || target_unit.death_policy == shared_proto::DeathExitPolicy::ExitOnDeath)
        {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "cannot_revive_exited_or_pet".into(),
            });
            return;
        }
        if is_sealed_medicine(&target_unit.statuses) {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "sealed_medicine".into(),
            });
            return;
        }
        let med_cat = data.medicine(medicine_id).map(|m| m.category);
        if is_undying_wraith(target_unit) && matches!(med_cat, Some(MedicineCategory::HealHp)) {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "undying_wraith_unhealable".into(),
            });
            return;
        }
        let swift_heal_bonus = self
            .units
            .get(&unit_key(actor))
            .map(|a| pet_swift_feed_params(a).1)
            .unwrap_or(1.0);
        let venom_pen_pct = venom_anti_heal_pct(&target_unit.statuses);
        let actor_side_idx = side_index(actor.side);
        let actor_has_elixir_echo = self
            .units
            .get(&unit_key(actor))
            .is_some_and(|a| has_special_pet_skill(a, "sp_elixir_echo"));
        let before_hp = target_unit.hp;
        let mut med_state = target_unit.to_medicine_target();
        let bypassed_res_step = actor_has_elixir_echo
            && !self.elixir_echo_used_sides[actor_side_idx]
            && med_state.tracker.turn_used >= 2;
        if bypassed_res_step {
            med_state.tracker.turn_used -= 1;
        }

        match apply_medicine(data, actor, &mut med_state, medicine_id, &mut self.rng) {
            Ok(mut outcome) => {
                if bypassed_res_step {
                    med_state.tracker.turn_used = med_state.tracker.turn_used.saturating_add(1);
                    self.elixir_echo_used_sides[actor_side_idx] = true;
                }
                if matches!(med_cat, Some(MedicineCategory::HealHp)) && med_state.hp > before_hp {
                    let base_gain = med_state.hp.saturating_sub(before_hp) as f32;
                    let adj_mult = swift_heal_bonus * (1.0 - venom_pen_pct / 100.0).max(0.50);
                    let adj_gain = (base_gain * adj_mult).round().max(1.0) as u32;
                    med_state.hp = before_hp.saturating_add(adj_gain).min(med_state.max_hp);
                    let actual = med_state.hp.saturating_sub(before_hp);
                    for ev in &mut outcome.events {
                        match ev {
                            BattleEvent::Healed { amount, .. } => *amount = actual,
                            BattleEvent::Revived { hp_restored, .. } => *hp_restored = actual,
                            _ => {}
                        }
                    }
                }
                if let Some(u) = self.units.get_mut(&unit_key(target)) {
                    u.sync_from_medicine_target(&med_state);
                }
                events.extend(outcome.events);
            }
            Err(err) => {
                events.push(BattleEvent::ActionSkipped {
                    actor,
                    reason: format!("medicine_rejected:{:?}", err.error_code()),
                });
            }
        }
    }

    pub(super) fn run_end_of_turn_tick(&mut self, data: &GameData, events: &mut Vec<BattleEvent>) {
        let keys: Vec<(u8, u8)> = self.units.keys().copied().collect();
        let mut defeated_units = Vec::new();
        for key in keys {
            let dot_info = self.units.get(&key).and_then(|u| {
                if u.alive {
                    let dot = end_of_turn_dot_damage(&u.statuses);
                    if dot > 0 {
                        Some((u.unit_ref, dot))
                    } else {
                        None
                    }
                } else {
                    None
                }
            });
            if let Some((u_ref, dot)) = dot_info {
                if let Some(res) = self.apply_unit_damage(u_ref, dot, false) {
                    events.push(BattleEvent::DamageDealt {
                        actor: u_ref,
                        target: u_ref,
                        amount: res.hp_lost,
                        shield_absorbed: res.shield_absorbed,
                        is_crit: false,
                        is_magic_combo: false,
                        protected_by: None,
                    });
                    if res.survived_fatal_one_hp {
                        events.push(BattleEvent::SurvivedFatalOneHp { unit: u_ref });
                    }
                    if res.blessed_revived_hp > 0 {
                        events.push(BattleEvent::Revived {
                            actor: u_ref,
                            target: u_ref,
                            hp_restored: res.blessed_revived_hp,
                        });
                    }
                    if res.defeated {
                        events.push(BattleEvent::UnitDefeated { unit: u_ref });
                        defeated_units.push(u_ref);
                    }
                }
            }
            if let Some(unit) = self.units.get_mut(&key) {
                if unit.alive {
                    let expired = tick_end_of_turn_statuses(&mut unit.statuses);
                    if expired.iter().any(|k| k == "shield") {
                        unit.shield = 0;
                    }
                    if !is_any_sealed(&unit.statuses) {
                        unit.seal_dr_stacks = unit.seal_dr_stacks.saturating_sub(1);
                    }
                }
                apply_end_of_turn_pet_survival(unit, events);
                unit.pursuit_used_this_turn = false;
                // Tick skill cooldowns deterministically
                unit.skill_cooldowns.retain(|_, cd| {
                    if *cd <= 1 {
                        false
                    } else {
                        *cd -= 1;
                        true
                    }
                });
                unit.defending = false;
                unit.protecting = None;
                unit.medicine_tracker.on_turn_end();
            }
        }
        for u_ref in defeated_units {
            self.on_unit_defeated(u_ref, events);
        }
        crate::battle::encounter_rules::run_end_of_turn_rules(self, data, events);
        self.elixir_echo_used_sides = [false, false];
    }

    pub(in crate::battle) fn first_alive_on_side(&self, side: BattleSide) -> Option<UnitRef> {
        self.units
            .values()
            .find(|u| u.unit_ref.side == side && u.alive && !u.departed)
            .map(|u| u.unit_ref)
    }

    pub(super) fn has_side_wiped_or_retreated(&self) -> bool {
        if self.retreated_side.is_some()
            || crate::battle::encounter_rules::is_special_battle_terminated(self)
        {
            return true;
        }
        self.first_alive_on_side(BattleSide::TeamA).is_none()
            || self.first_alive_on_side(BattleSide::TeamB).is_none()
    }

    /// Returns `Some(winner_opt)` if battle has concluded, or `None` if battle continues.
    pub(super) fn check_victory(&self) -> Option<Option<BattleSide>> {
        if let Some(retreated) = self.retreated_side {
            return Some(Some(opposite_side(retreated)));
        }
        if let Some(special) = crate::battle::encounter_rules::check_special_victory(self) {
            return Some(special);
        }

        let a_alive = self
            .units
            .values()
            .filter(|u| u.unit_ref.side == BattleSide::TeamA && u.alive)
            .count();
        let b_alive = self
            .units
            .values()
            .filter(|u| u.unit_ref.side == BattleSide::TeamB && u.alive)
            .count();

        match (a_alive > 0, b_alive > 0) {
            (true, false) => Some(Some(BattleSide::TeamA)),
            (false, true) => Some(Some(BattleSide::TeamB)),
            (false, false) => Some(None),
            (true, true) => {
                if self.turn >= self.max_turns {
                    // Deterministic max-turn tie-breaker: more alive units, then higher total HP
                    let a_hp: u64 = self
                        .units
                        .values()
                        .filter(|u| u.unit_ref.side == BattleSide::TeamA && u.alive)
                        .map(|u| u.hp as u64)
                        .sum();
                    let b_hp: u64 = self
                        .units
                        .values()
                        .filter(|u| u.unit_ref.side == BattleSide::TeamB && u.alive)
                        .map(|u| u.hp as u64)
                        .sum();
                    let winner = match a_alive.cmp(&b_alive).then_with(|| a_hp.cmp(&b_hp)) {
                        std::cmp::Ordering::Greater => Some(BattleSide::TeamA),
                        std::cmp::Ordering::Less => Some(BattleSide::TeamB),
                        std::cmp::Ordering::Equal => None,
                    };
                    Some(winner)
                } else {
                    None
                }
            }
        }
    }
}


pub(super) fn command_speed_factor(data: &GameData, cmd: &TurnCommand) -> f32 {
    match cmd {
        TurnCommand::Protect { .. } => 1.85,
        TurnCommand::Defend => 1.80,
        // Highest priority so players can cleanly flee PVE encounters even against faster 6★/7★ bosses (PVP still rejects Retreat).
        TurnCommand::Retreat => 9.99,
        TurnCommand::CapturePet { .. } => data.pet_realm.capture_rules.speed_factor,
        TurnCommand::UseMedicine { .. } => 1.10,
        TurnCommand::BasicAttack { .. } | TurnCommand::SummonPet { .. } => 1.00,
        TurnCommand::UseSkill { skill_id, .. } => data
            .skill(skill_id)
            .map(|s| s.speed_factor)
            .or_else(|| {
                data.pet_skills
                    .special_skills
                    .iter()
                    .find(|s| s.id == *skill_id)
                    .and_then(|s| s.active.as_ref().map(|a| a.speed_factor))
            })
            .or_else(|| data.pet_skill(skill_id).map(|s| s.speed_factor))
            .or_else(|| {
                data.pet_skills
                    .general_families
                    .iter()
                    .find_map(|f| {
                        if f.low.id == *skill_id {
                            f.low.active.as_ref().map(|a| a.speed_factor)
                        } else if f.high.id == *skill_id {
                            f.high.active.as_ref().map(|a| a.speed_factor)
                        } else {
                            None
                        }
                    })
            })
            .unwrap_or(1.00),
        TurnCommand::UseArtifact { .. } => 1.05,
    }
}
