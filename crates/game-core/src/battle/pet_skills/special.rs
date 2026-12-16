//! 5 Archetype-Innate Special Pet Skills + dispatch router for all 10 Special Pet Skills:
//! 1. `sp_gale_purify` (御风净灵)       2. `sp_bastion_oath` (玄甲誓守)
//! 3. `sp_ninefold_flare` (九尾灵焰)    4. `sp_dragon_rend` (裂空龙噬)
//! 5. `sp_jade_aegis` (墨玉共振)

use game_data::{GameData, SkillSpec};
use shared_proto::{BattleEvent, BattleSide, UnitRef};

use crate::battle::engine::{opposite_side, unit_key, BattleEngine};
use crate::battle::status::apply_or_refresh_status;
use crate::battle::unit::BattleUnit;
use crate::medicines::{is_debuff_status, is_seal_status};

use super::{is_undying_wraith, PetActiveExtras};

/// Return true if `unit` owns a specific special pet skill ID.
pub fn has_special_pet_skill(unit: &BattleUnit, skill_id: &str) -> bool {
    unit.pet_skills.iter().any(|s| s == skill_id)
}

/// Look up an active special pet skill owned by `actor_unit`, returning `(SkillSpec, cooldown_turns)`.
pub fn resolve_special_active_pet_skill(
    data: &GameData,
    actor_unit: &BattleUnit,
    skill_id: &str,
) -> Option<(SkillSpec, u8)> {
    if !has_special_pet_skill(actor_unit, skill_id) {
        return None;
    }
    let sp = data
        .pet_skills
        .special_skills
        .iter()
        .find(|s| s.id == skill_id)?;
    let active = sp.active.as_ref()?;
    let spec = SkillSpec {
        id: sp.id.clone(),
        name: sp.name.clone(),
        kind: active.kind,
        target: active.target,
        max_targets: active.max_targets,
        mp_cost: active.mp_cost,
        power_pct: active.power_pct,
        hits: active.hits.max(1),
        speed_factor: active.speed_factor,
        rest_after_use: false,
        ignore_def_pct: active.ignore_def_pct,
        status_effect: active.status_effect.clone(),
        status_turns: active.status_turns.max(sp.turns),
        required_talent: None,
        vfx_asset_id: sp.vfx_asset_id.clone(),
        description: sp.description.clone(),
    };
    Some((spec, active.cooldown_turns))
}

/// Returns true if `skill_id` is handled by custom special pet skill dispatch.
pub fn is_custom_special_pet_skill(skill_id: &str) -> bool {
    matches!(
        skill_id,
        "sp_gale_purify"
            | "sp_bastion_oath"
            | "sp_ninefold_flare"
            | "sp_dragon_rend"
            | "sp_jade_aegis"
            | "sp_blade_tempest"
            | "sp_karma_duality"
            | "sp_soul_siphon_strike"
    )
}

#[inline]
pub const fn side_index(side: BattleSide) -> usize {
    match side {
        BattleSide::TeamA => 0,
        BattleSide::TeamB => 1,
    }
}

impl BattleEngine {
    /// Execute one of the 8 active special pet skills (`sp_gale_purify` .. `sp_soul_siphon_strike`).
    pub(in crate::battle) fn exec_special_pet_skill(
        &mut self,
        data: &GameData,
        actor: UnitRef,
        skill: &SkillSpec,
        requested_target: UnitRef,
        actor_from_stealth: bool,
        events: &mut Vec<BattleEvent>,
    ) {
        match skill.id.as_str() {
            "sp_gale_purify" => self.exec_sp_gale_purify(actor, requested_target, events),
            "sp_bastion_oath" => self.exec_sp_bastion_oath(actor, requested_target, events),
            "sp_ninefold_flare" => self.exec_sp_ninefold_flare(actor, skill, requested_target, events),
            "sp_dragon_rend" => {
                self.exec_sp_dragon_rend(data, actor, skill, requested_target, actor_from_stealth, events)
            }
            "sp_jade_aegis" => self.exec_sp_jade_aegis(actor, requested_target, events),
            "sp_blade_tempest" => {
                self.exec_sp_blade_tempest(data, actor, skill, requested_target, actor_from_stealth, events)
            }
            "sp_karma_duality" => {
                self.exec_sp_karma_duality(data, actor, requested_target, actor_from_stealth, events)
            }
            "sp_soul_siphon_strike" => {
                self.exec_sp_soul_siphon(data, actor, skill, requested_target, actor_from_stealth, events)
            }
            _ => {}
        }
    }

    /// 1. `sp_gale_purify` (御风净灵): Cleanse ALL seals & debuffs + 2T +10% speed (preserves stealth).
    fn exec_sp_gale_purify(
        &mut self,
        actor: UnitRef,
        requested_target: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let Some(tgt) = self.resolve_alive_ally_target(actor.side, requested_target) else {
            return;
        };
        let mut removed = Vec::new();
        if let Some(u) = self.units.get_mut(&unit_key(tgt)) {
            u.statuses.retain(|st| {
                if is_seal_status(&st.key) || is_debuff_status(&st.key) {
                    removed.push(st.key.clone());
                    false
                } else {
                    true
                }
            });
            apply_or_refresh_status(&mut u.statuses, "ally_spd_up", 2, 10);
        }
        if !removed.is_empty() {
            events.push(BattleEvent::StatusCleansed {
                actor,
                target: tgt,
                removed_keys: removed,
            });
        }
        events.push(BattleEvent::StatusApplied {
            actor,
            target: tgt,
            status_key: "ally_spd_up".into(),
            turns: 2,
            resisted: false,
        });
    }

    /// 2. `sp_bastion_oath` (玄甲誓守): 22% actor-max-HP shield + auto-protect first single-target hit (-25% dmg).
    fn exec_sp_bastion_oath(
        &mut self,
        actor: UnitRef,
        requested_target: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let Some(tgt) = self.resolve_alive_ally_target(actor.side, requested_target) else {
            return;
        };
        let actor_max_hp = self.units.get(&unit_key(actor)).map(|u| u.stats.hp).unwrap_or(2000);
        let shield_amt = ((actor_max_hp as f32) * 0.22).round().max(150.0) as u32;
        if let Some(t) = self.units.get_mut(&unit_key(tgt)) {
            t.shield = t.shield.saturating_add(shield_amt);
            apply_or_refresh_status(&mut t.statuses, "shield", 2, shield_amt);
        }
        if tgt != actor {
            if let Some(a) = self.units.get_mut(&unit_key(actor)) {
                a.protecting = Some(tgt);
                apply_or_refresh_status(&mut a.statuses, "bastion_oath_guard", 1, 25);
            }
        }
        events.push(BattleEvent::StatusApplied {
            actor,
            target: tgt,
            status_key: "shield".into(),
            turns: 2,
            resisted: false,
        });
        events.push(BattleEvent::StatusApplied {
            actor,
            target: actor,
            status_key: "bastion_oath_guard".into(),
            turns: 1,
            resisted: false,
        });
    }

    /// 3. `sp_ninefold_flare` (九尾灵焰): 3-target magic AoE (84%, 10% ignore mdef), pierces stealth,
    ///    +18% vs low-HP (<45%) or stealthed targets, 35% burn 2T.
    fn exec_sp_ninefold_flare(
        &mut self,
        actor: UnitRef,
        skill: &SkillSpec,
        requested_target: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let enemy_side = opposite_side(actor.side);
        let mut targets = Vec::new();
        if requested_target.side == enemy_side
            && self.units.get(&unit_key(requested_target)).is_some_and(|u| u.alive)
        {
            targets.push(requested_target);
        }
        let mut others: Vec<&BattleUnit> = self
            .units
            .values()
            .filter(|u| u.unit_ref.side == enemy_side && u.alive && !targets.contains(&u.unit_ref))
            .collect();
        others.sort_by(|a, b| b.stats.spd.cmp(&a.stats.spd).then_with(|| a.unit_ref.slot.cmp(&b.unit_ref.slot)));
        for u in others {
            if targets.len() >= 3 {
                break;
            }
            targets.push(u.unit_ref);
        }
        let extras = PetActiveExtras {
            status_chance_pct: 35.0,
            status_value: 0,
            rage_drain_chance_pct: 0.0,
            rage_drain_amount: 0,
        };
        let base_scale = skill.power_pct / 100.0;
        for tgt in targets {
            let bonus = self
                .units
                .get(&unit_key(tgt))
                .is_some_and(|u| u.is_stealthed() || (u.hp as f32 / u.stats.hp.max(1) as f32) < 0.45);
            let scale = if bonus { base_scale * 1.18 } else { base_scale };
            self.apply_magic_hit(actor, tgt, skill, scale, false, true, extras, events);
        }
    }

    /// 4. `sp_dragon_rend` (裂空龙噬): 145% single phys (25% ignore pdef), armor-shred bonus true dmg
    ///    if `target.pdef > actor.patk * 0.70`, heals self 20% max HP on kill.
    fn exec_sp_dragon_rend(
        &mut self,
        data: &GameData,
        actor: UnitRef,
        skill: &SkillSpec,
        requested_target: UnitRef,
        actor_from_stealth: bool,
        events: &mut Vec<BattleEvent>,
    ) {
        let Some(target) = self.resolve_hostile_enemy_target(actor, requested_target, true) else {
            events.push(BattleEvent::ActionSkipped { actor, reason: "target_stealthed".into() });
            return;
        };
        let high_armor_bonus = match (self.units.get(&unit_key(actor)), self.units.get(&unit_key(target))) {
            (Some(a), Some(t)) if t.effective_pdef() > a.effective_patk() * 0.70 => {
                ((t.effective_pdef() - a.effective_patk() * 0.70) * 0.50 + a.effective_patk() * 0.20)
                    .round()
                    .max(80.0) as u32
            }
            _ => 0,
        };
        self.apply_physical_hit(
            data, actor, target, skill.power_pct / 100.0, skill.ignore_def_pct,
            None, 0, 0, actor_from_stealth, false, events,
        );
        if high_armor_bonus > 0 && self.units.get(&unit_key(target)).is_some_and(|u| u.alive) {
            if let Some(res) = self.apply_unit_damage_from(Some(actor), target, high_armor_bonus, true) {
                events.push(BattleEvent::DamageDealt {
                    actor, target, amount: res.hp_lost, shield_absorbed: res.shield_absorbed,
                    is_crit: false, is_magic_combo: false, protected_by: None,
                });
                if res.defeated {
                    events.push(BattleEvent::UnitDefeated { unit: target });
                    self.on_unit_defeated(target, events);
                    self.trigger_nirvana_ember_on_death(Some(actor), target, events);
                }
            }
        }
        if !self.units.get(&unit_key(target)).is_some_and(|u| u.alive) {
            if let Some(a) = self.units.get_mut(&unit_key(actor)) {
                if a.alive && !is_undying_wraith(a) {
                    let heal = ((a.stats.hp as f32) * 0.20 * crate::battle::status::anti_heal_multiplier(&a.statuses)).round().max(1.0) as u32;
                    let before = a.hp;
                    a.hp = a.hp.saturating_add(heal).min(a.stats.hp);
                    let actual = a.hp.saturating_sub(before);
                    if actual > 0 {
                        events.push(BattleEvent::Healed { actor, target: actor, amount: actual });
                    }
                }
            }
        }
    }

    /// 5. `sp_jade_aegis` (墨玉共振): 2 lowest-HP allies gain 2T 14%-HP shield + `jade_aegis_reflect`.
    fn exec_sp_jade_aegis(
        &mut self,
        actor: UnitRef,
        requested_target: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let actor_max_hp = self.units.get(&unit_key(actor)).map(|u| u.stats.hp).unwrap_or(2000);
        let shield_amt = ((actor_max_hp as f32) * 0.14).round().max(150.0) as u32;
        let mut allies: Vec<UnitRef> = Vec::new();
        if let Some(primary) = self.resolve_alive_ally_target(actor.side, requested_target) {
            allies.push(primary);
        }
        let mut rest: Vec<&BattleUnit> = self
            .units
            .values()
            .filter(|u| u.unit_ref.side == actor.side && u.alive && !allies.contains(&u.unit_ref))
            .collect();
        rest.sort_by(|a, b| {
            let ra = (a.hp as u64 * 10_000) / a.stats.hp.max(1) as u64;
            let rb = (b.hp as u64 * 10_000) / b.stats.hp.max(1) as u64;
            ra.cmp(&rb).then_with(|| a.unit_ref.slot.cmp(&b.unit_ref.slot))
        });
        for u in rest {
            if allies.len() >= 2 {
                break;
            }
            allies.push(u.unit_ref);
        }
        for tgt in allies {
            if let Some(u) = self.units.get_mut(&unit_key(tgt)) {
                u.shield = u.shield.saturating_add(shield_amt);
                apply_or_refresh_status(&mut u.statuses, "shield", 2, shield_amt);
                apply_or_refresh_status(&mut u.statuses, "jade_aegis_reflect", 2, 30);
            }
            events.push(BattleEvent::StatusApplied { actor, target: tgt, status_key: "shield".into(), turns: 2, resisted: false });
            events.push(BattleEvent::StatusApplied { actor, target: tgt, status_key: "jade_aegis_reflect".into(), turns: 2, resisted: false });
        }
    }
}
