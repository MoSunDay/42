//! Complete 4-class 24 base-1 core active skills + 4 passives + branching specialization talents
//! and branch-unlocked skills (`SkillBuild`), split cleanly by combat responsibility.

mod control;
mod magic;
mod physical;
mod support;

use game_data::{ClassId, GameData, SkillKind, SkillSpec};
use shared_proto::{BattleEvent, BattleSide, UnitRef};

use crate::battle::engine::{opposite_side, unit_key, BattleEngine};
use crate::battle::pet_skills::{
    is_custom_special_pet_skill, is_undying_wraith, resolve_general_active_pet_skill,
    resolve_special_active_pet_skill, PetActiveExtras,
};
use crate::battle::status::{apply_or_refresh_status, is_any_sealed, is_seal_immune};
use crate::battle::talents::SkillBuild;
use crate::battle::unit::BattleUnit;
use crate::medicines::{is_debuff_status, is_seal_status};
use crate::CoreError;

pub const SEAL_HIT_MIN_PCT: f32 = 15.0;
pub const SEAL_HIT_MAX_PCT: f32 = 85.0;
pub const SEAL_BASE_HIT_PCT: f32 = 65.0;
pub const SEAL_DR_STEP_PCT: f32 = 18.0;
pub const SEAL_DR_MAX_STACKS: u8 = 3;

/// Return all 6 base-1 core active skill IDs immediately learned upon choosing `class_id`.
pub fn unlocked_class_skills(data: &GameData, class_id: ClassId) -> Result<Vec<String>, CoreError> {
    SkillBuild::base_only(class_id).unlocked_skills(data)
}

/// Return all active skill IDs available for a validated `SkillBuild`
/// (6 base-1 core skills + any branch-unlocked skills).
pub fn unlocked_skills_for_build(
    data: &GameData,
    build: &SkillBuild,
) -> Result<Vec<String>, CoreError> {
    build.unlocked_skills(data)
}

/// Deterministic seal hit probability (%) incorporating:
/// - `actor.stats.seal_hit_pct` (includes talent bonuses from 御风先机 / 禁器玄篆2点 / 断药玄篆2点)
/// - Turn-1 Lingxu passive (`灵虚先觉`: `+5%`)
/// - `target.stats.seal_resist_pct`
/// - Anti-seal diminishing returns (`-18%` per `seal_dr_stacks`, up to 3 stacks)
/// - Hard clamp `[15.0%, 85.0%]`, or `0.0%` if target has `seal_immune` or is already sealed.
pub fn compute_seal_hit_chance(
    data: &GameData,
    turn: u16,
    actor: &BattleUnit,
    target: &BattleUnit,
) -> f32 {
    if !target.alive
        || is_seal_immune(&target.statuses)
        || is_undying_wraith(target)
        || is_any_sealed(&target.statuses)
    {
        return 0.0;
    }
    let first_turn_bonus = if turn == 1 {
        actor
            .class_id
            .and_then(|cid| data.class(cid))
            .map(|c| c.passive.seal_hit_first_turn_pct)
            .unwrap_or(0.0)
    } else {
        0.0
    };
    let dr_penalty = target.seal_dr_stacks.min(SEAL_DR_MAX_STACKS) as f32 * SEAL_DR_STEP_PCT;
    let raw = SEAL_BASE_HIT_PCT
        + actor.stats.seal_hit_pct as f32
        + first_turn_bonus
        - target.stats.seal_resist_pct as f32
        - dr_penalty;
    raw.clamp(SEAL_HIT_MIN_PCT, SEAL_HIT_MAX_PCT)
}

impl BattleEngine {
    /// Execute a queued `藏锋蓄势` delayed high-speed strike on the follow-up turn.
    pub(super) fn resolve_pending_delayed_strike(
        &mut self,
        data: &GameData,
        actor: UnitRef,
        queued_target: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let single_rank = self
            .units
            .get(&unit_key(actor))
            .map(|u| u.talent_rank("tj_single_focus"))
            .unwrap_or(0);
        if let Some(u) = self.units.get_mut(&unit_key(actor)) {
            u.pending_delayed_strike = None;
        }
        let Some(skill) = data.skill("tianjian_cangfeng_strike") else {
            return;
        };
        let target = self.resolve_alive_enemy_target(actor.side, queued_target);
        let Some(target) = target else {
            return;
        };
        events.push(BattleEvent::SkillCast {
            actor,
            skill_id: skill.id.clone(),
            mp_spent: 0,
        });
        let scale = (skill.power_pct / 100.0) * (1.0 + 0.08 * single_rank as f32);
        let ignore_def = skill.ignore_def_pct + 4.0 * single_rank as f32;
        self.apply_physical_hit(
            data, actor, target, scale, ignore_def, None, 0, 0, false, false, events,
        );
    }

    /// Resolve any class active skill (base-1 core or talent-unlocked branch skill) OR
    /// summon pet active skill with full talent/trait modifiers, cooldowns, MP deduction, and passives.
    pub(super) fn resolve_skill(
        &mut self,
        data: &GameData,
        actor: UnitRef,
        skill_id: &str,
        requested_target: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let Some(actor_unit) = self.units.get(&unit_key(actor)) else {
            return;
        };
        let actor_is_pet = actor_unit.is_pet;

        let (skill, cooldown_turns, pet_extras): (SkillSpec, u8, PetActiveExtras) = if actor_is_pet {
            if let Some((spec, cd)) = resolve_special_active_pet_skill(data, actor_unit, skill_id) {
                (spec, cd, PetActiveExtras::default())
            } else if let Some(found) = resolve_general_active_pet_skill(data, actor_unit, skill_id)
            {
                found
            } else {
                let pet_skill = if let Some(arch_id) = actor_unit.pet_archetype_id.as_deref() {
                    data.pet_skills_for(arch_id)
                        .iter()
                        .find(|s| s.id == skill_id)
                } else {
                    data.pet_skill(skill_id)
                };
                let Some(ps) = pet_skill else {
                    events.push(BattleEvent::ActionSkipped {
                        actor,
                        reason: format!("pet_skill_not_owned:{skill_id}"),
                    });
                    return;
                };
                (ps.to_skill_spec(), ps.cooldown_turns, PetActiveExtras::default())
            }
        } else {
            let Some(class_id) = actor_unit.class_id else {
                events.push(BattleEvent::ActionSkipped {
                    actor,
                    reason: "unit_has_no_class".into(),
                });
                return;
            };
            let Some(cls) = data.class(class_id) else {
                events.push(BattleEvent::ActionSkipped {
                    actor,
                    reason: "unknown_class".into(),
                });
                return;
            };
            let Some(cls_skill) = cls.skills.iter().find(|s| s.id == skill_id) else {
                events.push(BattleEvent::ActionSkipped {
                    actor,
                    reason: format!("skill_not_owned:{skill_id}"),
                });
                return;
            };
            // Branch-unlocked skills require at least 1 point in their gating talent
            if let Some(req_talent) = &cls_skill.required_talent {
                if actor_unit.talent_rank(req_talent) == 0 {
                    events.push(BattleEvent::ActionSkipped {
                        actor,
                        reason: format!("talent_not_unlocked:{req_talent}"),
                    });
                    return;
                }
            }
            (cls_skill.clone(), 0, PetActiveExtras::default())
        };

        if actor_unit.skill_cooldown(skill_id) > 0 {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: format!("skill_on_cooldown:{skill_id}"),
            });
            return;
        }

        if actor_unit.mp < skill.mp_cost {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "insufficient_mp".into(),
            });
            return;
        }

        // Hostile offensive skills break actor's own stealth; ally support/buff/cleanse preserves stealth!
        let actor_was_stealthed = actor_unit.is_stealthed();
        if matches!(
            skill.kind,
            SkillKind::Seal
                | SkillKind::Debuff
                | SkillKind::PhysicalAttack
                | SkillKind::MagicAttack
        ) {
            self.break_actor_stealth(actor);
        }

        // Deduct MP & arm cooldown atomically
        if let Some(u) = self.units.get_mut(&unit_key(actor)) {
            u.mp = u.mp.saturating_sub(skill.mp_cost);
            if cooldown_turns > 0 {
                u.skill_cooldowns
                    .insert(skill.id.clone(), cooldown_turns.saturating_add(1));
            }
        }
        events.push(BattleEvent::SkillCast {
            actor,
            skill_id: skill.id.clone(),
            mp_spent: skill.mp_cost,
        });
        if skill.mp_cost > 0 {
            events.push(BattleEvent::MpChanged {
                target: actor,
                delta: -(skill.mp_cost as i32),
            });
        }

        if actor_is_pet && is_custom_special_pet_skill(&skill.id) {
            self.exec_special_pet_skill(
                data,
                actor,
                &skill,
                requested_target,
                actor_was_stealthed,
                events,
            );
        } else {
            match skill.kind {
                SkillKind::Seal => self.exec_seal_skill(data, actor, &skill, requested_target, events),
                SkillKind::Debuff => self.exec_debuff_skill(actor, &skill, requested_target, events),
                SkillKind::Cleanse => self.exec_cleanse_skill(actor, &skill, requested_target, events),
                SkillKind::PhysicalAttack => self.exec_physical_skill(
                    data,
                    actor,
                    &skill,
                    requested_target,
                    actor_was_stealthed,
                    events,
                ),
                SkillKind::MagicAttack => {
                    self.exec_magic_skill(data, actor, &skill, requested_target, pet_extras, events)
                }
                SkillKind::Heal => self.exec_heal_skill(actor, &skill, requested_target, events),
                SkillKind::Revive => self.exec_revive_skill(actor, &skill, requested_target, events),
                SkillKind::Buff => self.exec_buff_skill(actor, &skill, requested_target, events),
                SkillKind::CounterStance => self.exec_counter_stance_skill(actor, &skill, events),
                SkillKind::ChargeUp => self.exec_charge_up_skill(actor, &skill, requested_target, events),
            }
        }

        if skill.rest_after_use {
            let rest_turns = skill.status_turns.max(1).saturating_add(1);
            if let Some(u) = self.units.get_mut(&unit_key(actor)) {
                if u.alive {
                    apply_or_refresh_status(&mut u.statuses, "rest", rest_turns, 0);
                }
            }
            events.push(BattleEvent::StatusApplied {
                actor,
                target: actor,
                status_key: "rest".into(),
                turns: skill.status_turns.max(1),
                resisted: false,
            });
        }
    }


    pub(super) fn resolve_alive_enemy_target(&self, my_side: BattleSide, requested: UnitRef) -> Option<UnitRef> {
        let enemy_side = opposite_side(my_side);
        if requested.side == enemy_side
            && self.units.get(&unit_key(requested)).is_some_and(|u| u.alive)
        {
            Some(requested)
        } else {
            self.first_alive_on_side(enemy_side)
        }
    }

    pub(super) fn resolve_alive_ally_target(&self, my_side: BattleSide, requested: UnitRef) -> Option<UnitRef> {
        if requested.side == my_side
            && self.units.get(&unit_key(requested)).is_some_and(|u| u.alive)
        {
            Some(requested)
        } else {
            self.first_alive_on_side(my_side)
        }
    }

    fn select_lowest_hp_allies(
        &self,
        my_side: BattleSide,
        requested: UnitRef,
        max_targets: usize,
    ) -> Vec<UnitRef> {
        let mut out = Vec::new();
        if let Some(primary) = self.resolve_alive_ally_target(my_side, requested) {
            out.push(primary);
        }
        let mut others: Vec<&BattleUnit> = self
            .units
            .values()
            .filter(|u| u.unit_ref.side == my_side && u.alive && !out.contains(&u.unit_ref))
            .collect();
        others.sort_by(|a, b| {
            let ra = (a.hp as u64 * 10_000) / a.stats.hp.max(1) as u64;
            let rb = (b.hp as u64 * 10_000) / b.stats.hp.max(1) as u64;
            ra.cmp(&rb).then_with(|| a.unit_ref.slot.cmp(&b.unit_ref.slot))
        });
        for u in others {
            if out.len() >= max_targets {
                break;
            }
            out.push(u.unit_ref);
        }
        out
    }

    fn select_cleanse_allies(
        &self,
        my_side: BattleSide,
        requested: UnitRef,
        max_targets: usize,
    ) -> Vec<UnitRef> {
        let mut out = Vec::new();
        if let Some(primary) = self.resolve_alive_ally_target(my_side, requested) {
            out.push(primary);
        }
        let mut others: Vec<&BattleUnit> = self
            .units
            .values()
            .filter(|u| u.unit_ref.side == my_side && u.alive && !out.contains(&u.unit_ref))
            .collect();
        others.sort_by(|a, b| {
            let ca = a
                .statuses
                .iter()
                .filter(|s| is_seal_status(&s.key) || is_debuff_status(&s.key))
                .count();
            let cb = b
                .statuses
                .iter()
                .filter(|s| is_seal_status(&s.key) || is_debuff_status(&s.key))
                .count();
            cb.cmp(&ca).then_with(|| a.unit_ref.slot.cmp(&b.unit_ref.slot))
        });
        for u in others {
            if out.len() >= max_targets {
                break;
            }
            out.push(u.unit_ref);
        }
        out
    }

    fn select_alive_allies(
        &self,
        my_side: BattleSide,
        requested: UnitRef,
        max_targets: usize,
    ) -> Vec<UnitRef> {
        let mut out = Vec::new();
        if let Some(primary) = self.resolve_alive_ally_target(my_side, requested) {
            out.push(primary);
        }
        for u in self.units.values() {
            if out.len() >= max_targets {
                break;
            }
            if u.unit_ref.side == my_side && u.alive && !out.contains(&u.unit_ref) {
                out.push(u.unit_ref);
            }
        }
        out
    }
}
