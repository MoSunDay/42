//! Complete 24-Artifact tactical battle resolution (PVP -1 charge / PVE 0 charge, rage spend).

use game_data::{ArtifactSpec, GameData, SkillKind, SkillSpec};
use shared_proto::{BattleEvent, BattleSide, UnitRef};

use crate::battle::engine::{opposite_side, unit_key, BattleEngine};
use crate::battle::status::{anti_heal_multiplier, apply_or_refresh_status, apply_revive_anti_heal, REVIVE_ANTI_HEAL_TURNS};
use crate::medicines::{is_debuff_status, is_seal_status};

impl BattleEngine {
    /// Resolve `TurnCommand::UseArtifact { artifact_slot, target }` for all 24 canonical tactics.
    pub(super) fn resolve_artifact(
        &mut self,
        data: &GameData,
        actor: UnitRef,
        artifact_slot: u8,
        requested_target: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let (artifact_id, charges, actor_rage) = match self.units.get(&unit_key(actor)) {
            Some(u) if u.alive => match u.artifacts.get(artifact_slot as usize) {
                Some(inst) => (inst.artifact_id.clone(), inst.charges, u.rage),
                None => {
                    events.push(BattleEvent::ActionSkipped {
                        actor,
                        reason: format!("artifact_slot_empty:{artifact_slot}"),
                    });
                    return;
                }
            },
            _ => return,
        };

        let Some(spec) = data.artifact(&artifact_id) else {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: format!("unknown_artifact:{artifact_id}"),
            });
            return;
        };

        if actor_rage < spec.rage_cost {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "insufficient_rage".into(),
            });
            return;
        }

        let is_pvp = self.context().is_pvp();
        let charge_cost = if is_pvp {
            data.artifacts.pvp_charge_cost_per_cast
        } else {
            data.artifacts.pve_charge_cost_per_cast
        };

        if is_pvp && charges < charge_cost {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "artifact_out_of_charges".into(),
            });
            return;
        }

        // Deduct rage + PVP charge atomically
        let (rage_delta, remaining_charges) = if let Some(u) = self.units.get_mut(&unit_key(actor)) {
            let delta = u.change_rage(-(spec.rage_cost as i16));
            let rem = if let Some(inst) = u.artifacts.get_mut(artifact_slot as usize) {
                if charge_cost > 0 {
                    inst.charges = inst.charges.saturating_sub(charge_cost);
                }
                inst.charges
            } else {
                0
            };
            (delta, rem)
        } else {
            return;
        };

        events.push(BattleEvent::ArtifactCast {
            actor,
            artifact_id: spec.id.clone(),
            rage_spent: spec.rage_cost,
            pvp_charge_consumed: is_pvp && charge_cost > 0,
            remaining_charges,
        });
        if rage_delta != 0 {
            events.push(BattleEvent::RageChanged {
                target: actor,
                delta: rage_delta,
            });
        }

        self.execute_artifact_effect(data, actor, spec, requested_target, events);
    }

    fn execute_artifact_effect(
        &mut self,
        data: &GameData,
        actor: UnitRef,
        spec: &ArtifactSpec,
        requested_target: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let power = spec.power_pct;
        let dur = spec.duration_turns;
        match spec.effect_key.as_str() {
            // ==================== 顶级大特技 (8) ====================
            "cleanse_all_and_heal_pct" => {
                for ally in self.alive_units_on_side(actor.side) {
                    self.cleanse_unit_all(actor, ally, events);
                    self.heal_unit_pct(actor, ally, power, events);
                }
            }
            "cleanse_all" => {
                for ally in self.alive_units_on_side(actor.side) {
                    self.cleanse_unit_all(actor, ally, events);
                }
            }
            "magic_dmg_reduce" => {
                for ally in self.alive_units_on_side(actor.side) {
                    self.apply_artifact_status(actor, ally, "magic_dmg_reduce", dur, power.round() as u32, events);
                }
            }
            "phys_dmg_reduce_and_shield" => {
                for ally in self.alive_units_on_side(actor.side) {
                    self.apply_artifact_status(
                        actor,
                        ally,
                        "phys_dmg_reduce_and_shield",
                        dur,
                        power.round() as u32,
                        events,
                    );
                    if let Some(u) = self.units.get_mut(&unit_key(ally)) {
                        let sh = (u.stats.hp as f32 * 0.12).round().max(150.0) as u32;
                        u.shield = u.shield.saturating_add(sh);
                    }
                }
            }
            "mass_revive_sacrifice" => {
                let dead_allies: Vec<UnitRef> = self
                    .units
                    .values()
                    .filter(|u| u.unit_ref.side == actor.side && !u.alive && !u.departed && !u.is_pet && u.death_policy == shared_proto::DeathExitPolicy::StayCorpse)
                    .map(|u| u.unit_ref)
                    .collect();
                for dead in dead_allies {
                    self.revive_unit_pct(actor, dead, power, events);
                }
                // Caster pays desperate sacrifice: drops to 10% HP & 0 MP
                if let Some(u) = self.units.get_mut(&unit_key(actor)) {
                    let target_hp = ((u.stats.hp as f32) * 0.10).round().max(1.0) as u32;
                    u.hp = u.hp.min(target_hp).max(1);
                    let mp_loss = u.mp as i32;
                    u.mp = 0;
                    if mp_loss > 0 {
                        events.push(BattleEvent::MpChanged {
                            target: actor,
                            delta: -mp_loss,
                        });
                    }
                }
            }
            "group_heal_pct" => {
                for ally in self.alive_units_on_side(actor.side) {
                    self.heal_unit_pct(actor, ally, power, events);
                }
            }
            "single_heal_pct" => {
                if let Some(ally) = self.resolve_alive_ally_target(actor.side, requested_target) {
                    self.heal_unit_pct(actor, ally, power, events);
                }
            }
            "single_revive_pct" => {
                let can_revive = |u: &crate::battle::unit::BattleUnit| {
                    !u.alive
                        && !u.departed
                        && !u.is_pet
                        && u.death_policy == shared_proto::DeathExitPolicy::StayCorpse
                };
                let target = if requested_target.side == actor.side
                    && self
                        .units
                        .get(&unit_key(requested_target))
                        .is_some_and(can_revive)
                {
                    Some(requested_target)
                } else {
                    self.units
                        .values()
                        .find(|u| u.unit_ref.side == actor.side && can_revive(u))
                        .map(|u| u.unit_ref)
                };
                if let Some(dead) = target {
                    self.revive_unit_pct(actor, dead, power, events);
                }
            }

            // ==================== 进攻点杀 (4) ====================
            "double_phys_strike" => {
                if let Some(target) = self.resolve_hostile_enemy_target(actor, requested_target, true)
                {
                    let per_hit = (power / 100.0) * 0.50;
                    for _ in 0..2 {
                        let alive = self
                            .units
                            .get(&unit_key(target))
                            .is_some_and(|u| u.alive);
                        let actor_alive = self
                            .units
                            .get(&unit_key(actor))
                            .is_some_and(|u| u.alive);
                        if !alive || !actor_alive {
                            break;
                        }
                        self.apply_physical_hit(
                            data, actor, target, per_hit, 0.0, None, 0, 0, false, false, events,
                        );
                    }
                }
            }
            "armor_pierce_phys" => {
                if let Some(target) = self.resolve_hostile_enemy_target(actor, requested_target, true)
                {
                    self.apply_physical_hit(
                        data,
                        actor,
                        target,
                        power / 100.0,
                        45.0,
                        None,
                        0,
                        0,
                        false,
                        false,
                        events,
                    );
                }
            }
            "double_magic_strike" => {
                if let Some(target) =
                    self.resolve_hostile_enemy_target(actor, requested_target, false)
                {
                    let synth_skill = SkillSpec {
                        id: spec.id.clone(),
                        name: spec.name.clone(),
                        kind: SkillKind::MagicAttack,
                        target: spec.target,
                        max_targets: 1,
                        mp_cost: 0,
                        power_pct: power,
                        hits: 2,
                        speed_factor: spec.speed_factor,
                        rest_after_use: false,
                        ignore_def_pct: 10.0,
                        status_effect: None,
                        status_turns: 0,
                        required_talent: None,
                        vfx_asset_id: spec.asset_id.clone(),
                        description: String::new(),
                    };
                    let per_hit = (power / 100.0) * 0.50;
                    for _ in 0..2 {
                        if !self
                            .units
                            .get(&unit_key(target))
                            .is_some_and(|u| u.alive)
                        {
                            break;
                        }
                        self.apply_magic_hit(
                            actor,
                            target,
                            &synth_skill,
                            per_hit,
                            false,
                            false,
                            crate::battle::pet_skills::PetActiveExtras::default(),
                            events,
                        );
                    }
                }
            }
            "lifesteal_chase_buff" => {
                let stored = dur.max(1).saturating_add(1);
                self.apply_artifact_status(
                    actor,
                    actor,
                    "lifesteal_chase_buff",
                    stored,
                    power.round() as u32,
                    events,
                );
            }

            // ==================== 控怒解控 (4) ====================
            "drain_rage" => {
                if let Some(target) =
                    self.resolve_hostile_enemy_target(actor, requested_target, false)
                {
                    if let Some(t) = self.units.get_mut(&unit_key(target)) {
                        let loss = power.round() as i16;
                        let delta = t.change_rage(-loss);
                        if delta != 0 {
                            events.push(BattleEvent::RageChanged { target, delta });
                        }
                    }
                }
            }
            "single_cleanse_seal_immune" => {
                if let Some(ally) = self.resolve_alive_ally_target(actor.side, requested_target) {
                    self.cleanse_unit_all(actor, ally, events);
                    self.apply_artifact_status(
                        actor,
                        ally,
                        "seal_immune",
                        dur.max(1).saturating_add(1),
                        0,
                        events,
                    );
                }
            }
            "single_cleanse_and_heal_pct" => {
                if let Some(ally) = self.resolve_alive_ally_target(actor.side, requested_target) {
                    self.cleanse_unit_all(actor, ally, events);
                    self.heal_unit_pct(actor, ally, power, events);
                }
            }
            "enemy_all_patk_down" => {
                let enemy_side = opposite_side(actor.side);
                for en in self.alive_units_on_side(enemy_side) {
                    if !self.is_targetable_enemy(actor, en) {
                        continue;
                    }
                    self.apply_artifact_status(
                        actor,
                        en,
                        "enemy_all_patk_down",
                        dur,
                        power.round() as u32,
                        events,
                    );
                }
            }

            // ==================== 速度与属性小特技 (8) ====================
            "ally_spd_up" | "ally_patk_up" | "ally_pdef_up" => {
                if let Some(ally) = self.resolve_alive_ally_target(actor.side, requested_target) {
                    self.apply_artifact_status(
                        actor,
                        ally,
                        &spec.effect_key,
                        dur,
                        power.round() as u32,
                        events,
                    );
                }
            }
            "ally_all_spd_up" | "ally_all_pdef_up" => {
                for ally in self.alive_units_on_side(actor.side) {
                    self.apply_artifact_status(
                        actor,
                        ally,
                        &spec.effect_key,
                        dur,
                        power.round() as u32,
                        events,
                    );
                }
            }
            "enemy_spd_down" | "enemy_dmg_down" | "enemy_pdef_down" => {
                if let Some(en) =
                    self.resolve_hostile_enemy_target(actor, requested_target, false)
                {
                    self.apply_artifact_status(
                        actor,
                        en,
                        &spec.effect_key,
                        dur,
                        power.round() as u32,
                        events,
                    );
                }
            }
            other => {
                events.push(BattleEvent::ActionSkipped {
                    actor,
                    reason: format!("unhandled_artifact_effect:{other}"),
                });
            }
        }
    }

    fn cleanse_unit_all(
        &mut self,
        actor: UnitRef,
        target: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let mut removed = Vec::new();
        if let Some(u) = self.units.get_mut(&unit_key(target)) {
            u.statuses.retain(|st| {
                if is_seal_status(&st.key) || is_debuff_status(&st.key) {
                    removed.push(st.key.clone());
                    false
                } else {
                    true
                }
            });
        }
        if !removed.is_empty() {
            events.push(BattleEvent::StatusCleansed {
                actor,
                target,
                removed_keys: removed,
            });
        }
    }

    fn heal_unit_pct(
        &mut self,
        actor: UnitRef,
        target: UnitRef,
        pct: f32,
        events: &mut Vec<BattleEvent>,
    ) {
        if let Some(u) = self.units.get_mut(&unit_key(target)) {
            if !u.alive {
                return;
            }
            let anti_heal = anti_heal_multiplier(&u.statuses);
            let raw = (u.stats.hp as f32 * (pct / 100.0) * anti_heal)
                .round()
                .max(1.0) as u32;
            let before = u.hp;
            u.hp = u.hp.saturating_add(raw).min(u.stats.hp);
            let actual = u.hp.saturating_sub(before);
            events.push(BattleEvent::Healed {
                actor,
                target,
                amount: actual,
            });
        }
    }

    fn revive_unit_pct(
        &mut self,
        actor: UnitRef,
        target: UnitRef,
        pct: f32,
        events: &mut Vec<BattleEvent>,
    ) {
        if let Some(u) = self.units.get_mut(&unit_key(target)) {
            if u.alive {
                return;
            }
            let anti_heal = anti_heal_multiplier(&u.statuses);
            let revive_hp = (u.stats.hp as f32 * (pct / 100.0) * anti_heal)
                .round()
                .max(1.0) as u32;
            u.alive = true;
            u.hp = revive_hp.min(u.stats.hp).max(1);
            apply_revive_anti_heal(&mut u.statuses);
            events.push(BattleEvent::Revived {
                actor,
                target,
                hp_restored: u.hp,
            });
            events.push(BattleEvent::StatusApplied {
                actor,
                target,
                status_key: "anti_heal".into(),
                turns: REVIVE_ANTI_HEAL_TURNS,
                resisted: false,
            });
        }
    }

    fn apply_artifact_status(
        &mut self,
        actor: UnitRef,
        target: UnitRef,
        key: &str,
        turns: u8,
        value: u32,
        events: &mut Vec<BattleEvent>,
    ) {
        if let Some(u) = self.units.get_mut(&unit_key(target)) {
            apply_or_refresh_status(&mut u.statuses, key, turns, value);
        }
        events.push(BattleEvent::StatusApplied {
            actor,
            target,
            status_key: key.to_string(),
            turns,
            resisted: false,
        });
    }

    /// Look up the speed factor of an equipped artifact slot for `ActionOrdering`.
    pub(super) fn artifact_speed_factor(
        &self,
        data: &GameData,
        actor: UnitRef,
        artifact_slot: u8,
    ) -> f32 {
        self.units
            .get(&unit_key(actor))
            .and_then(|u| u.artifacts.get(artifact_slot as usize))
            .and_then(|inst| data.artifact(&inst.artifact_id))
            .map(|spec| spec.speed_factor)
            .unwrap_or(1.05)
    }

    /// Helper used by `battle/artifacts.rs` to locate alive units on a side.
    #[allow(dead_code)]
    pub(super) fn has_lifesteal_chase(&self, actor: UnitRef) -> u32 {
        self.units
            .get(&unit_key(actor))
            .and_then(|u| {
                u.statuses
                    .iter()
                    .find(|s| s.key == "lifesteal_chase_buff")
                    .map(|s| s.value)
            })
            .unwrap_or(0)
    }
}

#[allow(dead_code)]
fn _side_marker(_: BattleSide) {}
