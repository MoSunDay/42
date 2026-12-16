//! Healing, revival, defensive buffs, stances, and charge-up skills.

use game_data::{SkillSpec, TargetScope};
use shared_proto::{BattleEvent, UnitRef};

use crate::battle::engine::{unit_key, BattleEngine};
use crate::battle::pet_skills::is_undying_wraith;
use crate::battle::status::{anti_heal_multiplier, apply_or_refresh_status, apply_revive_anti_heal, venom_anti_heal_pct, REVIVE_ANTI_HEAL_TURNS};

impl BattleEngine {
    pub(super) fn exec_heal_skill(
        &mut self,
        actor: UnitRef,
        skill: &SkillSpec,
        requested_target: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let (matk, heal_pct, single_heal_rank, group_heal_rank, actor_is_pet, actor_max_hp) =
            match self.units.get(&unit_key(actor)) {
                Some(u) => (
                    u.effective_matk(),
                    u.stats.heal_pct,
                    u.talent_rank("js_single_heal"),
                    u.talent_rank("js_group_heal"),
                    u.is_pet,
                    u.stats.hp,
                ),
                None => return,
            };

        let targets = match skill.target {
            TargetScope::AllySingle => self
                .resolve_alive_ally_target(actor.side, requested_target)
                .into_iter()
                .collect::<Vec<_>>(),
            TargetScope::AllyMulti => {
                let mut max_t = skill.max_targets as usize;
                if skill.id == "jishi_spring_rain" && group_heal_rank >= 2 {
                    max_t += 1;
                }
                self.select_lowest_hp_allies(actor.side, requested_target, max_t)
            }
            _ => Vec::new(),
        };

        let grant_shield = skill.status_effect.as_deref() == Some("shield");
        let route_mult = match skill.target {
            TargetScope::AllySingle => 1.0 + 0.12 * single_heal_rank as f32,
            TargetScope::AllyMulti => 1.0 + 0.12 * group_heal_rank as f32,
            _ => 1.0,
        };
        let eff_stat = if actor_is_pet {
            matk.max(actor_max_hp as f32 * 0.18)
        } else {
            matk
        };
        let base_flat = if actor_is_pet {
            160.0
        } else {
            320.0 * route_mult
        };
        let shield_ratio = if actor_is_pet {
            1.15
        } else {
            0.55 + 0.10 * single_heal_rank as f32
        };

        for tgt in targets {
            self.apply_heal_to_ally(
                actor,
                tgt,
                eff_stat,
                heal_pct,
                (skill.power_pct / 100.0) * route_mult,
                base_flat,
                grant_shield,
                shield_ratio,
                events,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_heal_to_ally(
        &mut self,
        actor: UnitRef,
        target: UnitRef,
        actor_matk: f32,
        actor_heal_pct: u16,
        power_scale: f32,
        base_flat: f32,
        grant_shield: bool,
        shield_ratio: f32,
        events: &mut Vec<BattleEvent>,
    ) {
        let Some(u) = self.units.get_mut(&unit_key(target)) else {
            return;
        };
        if !u.alive || is_undying_wraith(u) {
            return;
        }
        let heal_mult = 1.0 + actor_heal_pct as f32 / 100.0;
        let anti_heal_mult = anti_heal_multiplier(&u.statuses);
        let venom_mult = (1.0 - venom_anti_heal_pct(&u.statuses) / 100.0).max(0.50);
        let raw_heal = ((actor_matk * power_scale + base_flat)
            * heal_mult
            * anti_heal_mult
            * venom_mult)
            .round()
            .max(1.0) as u32;

        let before = u.hp;
        u.hp = u.hp.saturating_add(raw_heal).min(u.stats.hp);
        let actual = u.hp.saturating_sub(before);
        events.push(BattleEvent::Healed {
            actor,
            target,
            amount: actual,
        });

        if grant_shield {
            let shield_amt = ((actor_matk * power_scale + base_flat) * heal_mult * shield_ratio)
                .round()
                .max(100.0) as u32;
            u.shield = u.shield.saturating_add(shield_amt);
            apply_or_refresh_status(&mut u.statuses, "shield", 2, shield_amt);
            events.push(BattleEvent::StatusApplied {
                actor,
                target,
                status_key: "shield".into(),
                turns: 2,
                resisted: false,
            });
        }
    }

    pub(super) fn exec_revive_skill(
        &mut self,
        actor: UnitRef,
        skill: &SkillSpec,
        requested_target: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let (matk, heal_pct, single_heal_rank) = match self.units.get(&unit_key(actor)) {
            Some(u) => (
                u.effective_matk(),
                u.stats.heal_pct,
                u.talent_rank("js_single_heal"),
            ),
            None => return,
        };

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

        let Some(target) = target else {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "no_dead_ally_to_revive".into(),
            });
            return;
        };

        if let Some(u) = self.units.get_mut(&unit_key(target)) {
            let heal_mult = (1.0 + heal_pct as f32 / 100.0) * (1.0 + 0.12 * single_heal_rank as f32);
            let anti_heal_mult = anti_heal_multiplier(&u.statuses);
            let revive_hp =
                ((matk * (skill.power_pct / 100.0) + 400.0) * heal_mult * anti_heal_mult)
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

    pub(super) fn exec_buff_skill(
        &mut self,
        actor: UnitRef,
        skill: &SkillSpec,
        requested_target: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let status_key = skill
            .status_effect
            .clone()
            .unwrap_or_else(|| "patk_pdef_up".into());
        let val = skill.power_pct.round().max(1.0) as u32;
        let actor_max_hp = self
            .units
            .get(&unit_key(actor))
            .map(|u| u.stats.hp)
            .unwrap_or(2000);
        let mut max_targets = skill.max_targets.max(1) as usize;
        if skill.id == "jishi_phys_ward" {
            let ward_rank = self
                .units
                .get(&unit_key(actor))
                .map(|u| u.talent_rank("js_phys_immune_ward"))
                .unwrap_or(1);
            max_targets = if ward_rank >= 2 { 2 } else { 1 };
        }
        let targets = if skill.target == TargetScope::SelfOnly {
            vec![actor]
        } else if status_key == "phys_immune" || status_key == "ally_pdef_and_shield" {
            self.select_lowest_hp_allies(actor.side, requested_target, max_targets)
        } else {
            self.select_alive_allies(actor.side, requested_target, max_targets)
        };
        for tgt in targets {
            if status_key == "ally_pdef_and_shield" {
                let shield_amt = (actor_max_hp as f32 * 0.14).round().max(180.0) as u32;
                let turns = skill.status_turns.max(1);
                if let Some(u) = self.units.get_mut(&unit_key(tgt)) {
                    apply_or_refresh_status(&mut u.statuses, "ally_pdef_up", turns, val);
                    u.shield = u.shield.saturating_add(shield_amt);
                    apply_or_refresh_status(&mut u.statuses, "shield", turns, shield_amt);
                }
                events.push(BattleEvent::StatusApplied {
                    actor,
                    target: tgt,
                    status_key: "ally_pdef_up".into(),
                    turns,
                    resisted: false,
                });
                events.push(BattleEvent::StatusApplied {
                    actor,
                    target: tgt,
                    status_key: "shield".into(),
                    turns,
                    resisted: false,
                });
                continue;
            }
            if let Some(u) = self.units.get_mut(&unit_key(tgt)) {
                apply_or_refresh_status(
                    &mut u.statuses,
                    status_key.clone(),
                    skill.status_turns,
                    val,
                );
            }
            events.push(BattleEvent::StatusApplied {
                actor,
                target: tgt,
                status_key: status_key.clone(),
                turns: skill.status_turns,
                resisted: false,
            });
        }
    }

    pub(super) fn exec_counter_stance_skill(
        &mut self,
        actor: UnitRef,
        skill: &SkillSpec,
        events: &mut Vec<BattleEvent>,
    ) {
        let turns = skill.status_turns.max(1);
        let guard_rank = self
            .units
            .get(&unit_key(actor))
            .map(|u| u.talent_rank("tj_guard_mastery"))
            .unwrap_or(0);
        if let Some(u) = self.units.get_mut(&unit_key(actor)) {
            apply_or_refresh_status(&mut u.statuses, "counter_stance", turns, 25);
            if guard_rank >= 2 {
                apply_or_refresh_status(&mut u.statuses, "phys_immune", turns, 100);
            }
        }
        events.push(BattleEvent::StatusApplied {
            actor,
            target: actor,
            status_key: "counter_stance".into(),
            turns,
            resisted: false,
        });
        if guard_rank >= 2 {
            events.push(BattleEvent::StatusApplied {
                actor,
                target: actor,
                status_key: "phys_immune".into(),
                turns,
                resisted: false,
            });
        }
    }

    pub(super) fn exec_charge_up_skill(
        &mut self,
        actor: UnitRef,
        skill: &SkillSpec,
        requested_target: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let status_key = skill
            .status_effect
            .clone()
            .unwrap_or_else(|| "matk_crit_up".into());
        let stored_turns = skill.status_turns.max(1).saturating_add(1);
        let magic_ward_rank = self
            .units
            .get(&unit_key(actor))
            .map(|u| u.talent_rank("xl_magic_ward"))
            .unwrap_or(0);

        if status_key == "delayed_strike" {
            let tgt = self
                .resolve_alive_enemy_target(actor.side, requested_target)
                .unwrap_or(requested_target);
            if let Some(u) = self.units.get_mut(&unit_key(actor)) {
                apply_or_refresh_status(&mut u.statuses, "delayed_strike", stored_turns, 35);
                u.pending_delayed_strike = Some(tgt);
            }
        } else if let Some(u) = self.units.get_mut(&unit_key(actor)) {
            apply_or_refresh_status(&mut u.statuses, status_key.clone(), stored_turns, 25);
            if skill.id == "xuanlei_spirit_focus" && magic_ward_rank > 0 {
                let (ward_key, ward_val) = if magic_ward_rank >= 2 {
                    ("magic_immune", 100u32)
                } else {
                    ("magic_dmg_reduce", 50u32)
                };
                apply_or_refresh_status(&mut u.statuses, ward_key, 1, ward_val);
                events.push(BattleEvent::StatusApplied {
                    actor,
                    target: actor,
                    status_key: ward_key.to_string(),
                    turns: 1,
                    resisted: false,
                });
            }
        }

        events.push(BattleEvent::StatusApplied {
            actor,
            target: actor,
            status_key,
            turns: skill.status_turns.max(1),
            resisted: false,
        });
    }

    // ---- Deterministic target selectors ----
}
