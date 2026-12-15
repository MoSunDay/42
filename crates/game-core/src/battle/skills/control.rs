//! Seal, debuff, and cleanse skill execution.

use game_data::{GameData, SkillSpec, TargetScope};
use shared_proto::{BattleEvent, UnitRef};

use crate::battle::engine::{unit_key, BattleEngine};
use crate::battle::pet_skills::{has_clear_mind, is_undying_wraith};
use crate::battle::skills::{compute_seal_hit_chance, SEAL_DR_MAX_STACKS};
use crate::battle::status::apply_or_refresh_status;
use crate::medicines::{is_debuff_status, is_seal_status};

impl BattleEngine {

    pub(super) fn exec_seal_skill(
        &mut self,
        data: &GameData,
        actor: UnitRef,
        skill: &SkillSpec,
        requested_target: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let Some(target) = self.resolve_hostile_enemy_target(actor, requested_target, false) else {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "target_stealthed".into(),
            });
            return;
        };
        let status_key = skill
            .status_effect
            .clone()
            .unwrap_or_else(|| "seal_both".into());

        let (chance, art_seal_rank, med_seal_rank) = match (
            self.units.get(&unit_key(actor)),
            self.units.get(&unit_key(target)),
        ) {
            (Some(a), Some(t)) => {
                let c = if status_key == "chaos" && has_clear_mind(t) {
                    0.0
                } else {
                    compute_seal_hit_chance(data, self.turn, a, t)
                };
                (
                    c,
                    a.talent_rank("lx_seal_artifact"),
                    a.talent_rank("lx_seal_medicine"),
                )
            }
            _ => (0.0, 0, 0),
        };

        let hit = chance > 0.0 && self.rng.gen_pct() < chance;
        let mut extra_seal: Option<&'static str> = None;

        if hit {
            let applies_extra =
                |rank: u8| rank >= 2 || (rank == 1 && skill.id == "lingxu_fengshen_seal");
            if applies_extra(art_seal_rank) {
                extra_seal = Some("seal_artifact");
            } else if applies_extra(med_seal_rank) {
                extra_seal = Some("seal_medicine");
            }

            if let Some(t) = self.units.get_mut(&unit_key(target)) {
                apply_or_refresh_status(&mut t.statuses, status_key.clone(), skill.status_turns, 0);
                if let Some(ex) = extra_seal {
                    apply_or_refresh_status(&mut t.statuses, ex, skill.status_turns, 0);
                }
                t.seal_dr_stacks = t.seal_dr_stacks.saturating_add(1).min(SEAL_DR_MAX_STACKS);
            }
        }
        events.push(BattleEvent::StatusApplied {
            actor,
            target,
            status_key,
            turns: skill.status_turns,
            resisted: !hit,
        });
        if let Some(ex) = extra_seal {
            events.push(BattleEvent::StatusApplied {
                actor,
                target,
                status_key: ex.to_string(),
                turns: skill.status_turns,
                resisted: false,
            });
        }
    }

    pub(super) fn exec_debuff_skill(
        &mut self,
        actor: UnitRef,
        skill: &SkillSpec,
        requested_target: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let Some(target) = self.resolve_hostile_enemy_target(actor, requested_target, false) else {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "target_stealthed".into(),
            });
            return;
        };
        let status_key = skill
            .status_effect
            .clone()
            .unwrap_or_else(|| "def_down_major".into());
        let lx_focus = self
            .units
            .get(&unit_key(actor))
            .map(|u| u.talent_rank("lx_thunder_focus"))
            .unwrap_or(0);
        let val = if status_key == "def_down_major" {
            25 + 5 * lx_focus as u32
        } else {
            15
        };
        if self
            .units
            .get(&unit_key(target))
            .is_some_and(is_undying_wraith)
        {
            events.push(BattleEvent::StatusApplied {
                actor,
                target,
                status_key,
                turns: skill.status_turns,
                resisted: true,
            });
            return;
        }
        if let Some(t) = self.units.get_mut(&unit_key(target)) {
            apply_or_refresh_status(&mut t.statuses, status_key.clone(), skill.status_turns, val);
        }
        events.push(BattleEvent::StatusApplied {
            actor,
            target,
            status_key,
            turns: skill.status_turns,
            resisted: false,
        });
    }

    pub(super) fn exec_cleanse_skill(
        &mut self,
        actor: UnitRef,
        skill: &SkillSpec,
        requested_target: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let targets = match skill.target {
            TargetScope::AllySingle => self
                .resolve_alive_ally_target(actor.side, requested_target)
                .into_iter()
                .collect::<Vec<_>>(),
            TargetScope::AllyMulti => {
                self.select_cleanse_allies(actor.side, requested_target, skill.max_targets as usize)
            }
            _ => Vec::new(),
        };

        let cleanse_debuffs_too = skill.status_effect.as_deref() == Some("cleanse_all");
        let grant_seal_immune = skill.status_effect.as_deref() == Some("seal_immune");
        let (actor_matk, actor_heal_pct, group_heal_rank) = self
            .units
            .get(&unit_key(actor))
            .map(|u| {
                (
                    u.effective_matk(),
                    u.stats.heal_pct,
                    u.talent_rank("js_group_heal"),
                )
            })
            .unwrap_or((0.0, 0, 0));

        for tgt in targets {
            let mut removed = Vec::new();
            if let Some(u) = self.units.get_mut(&unit_key(tgt)) {
                u.statuses.retain(|st| {
                    let should_remove = is_seal_status(&st.key)
                        || (cleanse_debuffs_too && is_debuff_status(&st.key));
                    if should_remove {
                        removed.push(st.key.clone());
                        false
                    } else {
                        true
                    }
                });
                if grant_seal_immune && skill.status_turns > 0 {
                    apply_or_refresh_status(
                        &mut u.statuses,
                        "seal_immune",
                        skill.status_turns.saturating_add(1),
                        0,
                    );
                }
            }
            if !removed.is_empty() {
                events.push(BattleEvent::StatusCleansed {
                    actor,
                    target: tgt,
                    removed_keys: removed,
                });
            }
            if grant_seal_immune {
                events.push(BattleEvent::StatusApplied {
                    actor,
                    target: tgt,
                    status_key: "seal_immune".into(),
                    turns: skill.status_turns,
                    resisted: false,
                });
            }
            if skill.power_pct > 0.0 {
                let scale = (skill.power_pct / 100.0) * (1.0 + 0.12 * group_heal_rank as f32);
                self.apply_heal_to_ally(
                    actor,
                    tgt,
                    actor_matk,
                    actor_heal_pct,
                    scale,
                    160.0,
                    false,
                    0.55,
                    events,
                );
            }
        }
    }

    pub(super) fn resolve_counter_retaliation(
        &mut self,
        defender: UnitRef,
        attacker: UnitRef,
        guard_rank: u8,
        events: &mut Vec<BattleEvent>,
    ) {
        let (counter_atk, dealt_mult) = self
            .units
            .get(&unit_key(defender))
            .map(|u| (u.effective_patk(), u.party_damage_dealt_mult()))
            .unwrap_or((0.0, 1.0));
        let (actor_def, taken_mult) = self
            .units
            .get(&unit_key(attacker))
            .map(|u| (u.effective_pdef(), u.party_damage_taken_mult()))
            .unwrap_or((1.0, 1.0));
        let bonus = 1.0 + 0.25 * guard_rank as f32;
        let counter_raw = (((counter_atk * 0.85 - actor_def * 0.45).max(counter_atk * 0.15))
            * bonus
            * dealt_mult
            * taken_mult)
            .round()
            .max(1.0) as u32;
        if let Some(res) = self.apply_unit_damage(attacker, counter_raw, true) {
            events.push(BattleEvent::DamageDealt {
                actor: defender,
                target: attacker,
                amount: res.hp_lost,
                shield_absorbed: res.shield_absorbed,
                is_crit: false,
                is_magic_combo: false,
                protected_by: None,
            });
            if res.survived_fatal_one_hp {
                events.push(BattleEvent::SurvivedFatalOneHp { unit: attacker });
            }
            if res.blessed_revived_hp > 0 {
                events.push(BattleEvent::Revived {
                    actor: attacker,
                    target: attacker,
                    hp_restored: res.blessed_revived_hp,
                });
            }
            if res.defeated {
                events.push(BattleEvent::UnitDefeated { unit: attacker });
                self.on_unit_defeated(attacker, events);
            }
        }
    }
}
