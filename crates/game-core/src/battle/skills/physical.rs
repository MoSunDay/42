//! Physical skill dispatch and per-hit damage resolution (with character party-effect multipliers).

use game_data::{ClassId, GameData, SkillSpec, TargetScope};
use shared_proto::{BattleEvent, UnitRef};

use crate::battle::engine::{unit_key, BattleEngine};
use crate::battle::pet_skills::{
    is_undying_wraith, pet_aoe_evade_reduce_pct, pet_ignores_counter_and_thorns, pet_is_anti_crit,
    pet_lifesteal_pct, pet_phys_dodge_chance, pet_riposte_params, pet_thorns_params,
    phys_damage_mult,
};
use crate::battle::status::{
    apply_or_refresh_status, has_counter_stance, is_phys_immune, phys_dmg_reduce_pct,
};

impl BattleEngine {

    pub(super) fn exec_physical_skill(
        &mut self,
        data: &GameData,
        actor: UnitRef,
        skill: &SkillSpec,
        requested_target: UnitRef,
        actor_from_stealth: bool,
        events: &mut Vec<BattleEvent>,
    ) {
        let (single_rank, aoe_rank, shred_rank) = self
            .units
            .get(&unit_key(actor))
            .map(|u| {
                (
                    u.talent_rank("tj_single_focus"),
                    u.talent_rank("tj_aoe_focus"),
                    u.talent_rank("tj_aoe_shred"),
                )
            })
            .unwrap_or((0, 0, 0));

        if skill.target == TargetScope::EnemyMulti {
            let max_targets = skill.max_targets as usize
                + if skill.id == "tianjian_frost_blades" && aoe_rank >= 2 {
                    1
                } else {
                    0
                };
            let targets = self.select_hostile_enemy_targets(actor, requested_target, max_targets);
            if targets.is_empty() {
                events.push(BattleEvent::ActionSkipped {
                    actor,
                    reason: "target_stealthed".into(),
                });
                return;
            }
            let scale = (skill.power_pct / 100.0) * (1.0 + 0.10 * aoe_rank as f32);
            let (shred_key, shred_turns, shred_val) = if shred_rank > 0 {
                (Some("pdef_down"), 2u8, 8 * shred_rank as u32)
            } else {
                (None, 0u8, 0u32)
            };
            for tgt in targets {
                self.apply_physical_hit(
                    data,
                    actor,
                    tgt,
                    scale,
                    skill.ignore_def_pct,
                    shred_key,
                    shred_turns,
                    shred_val,
                    actor_from_stealth,
                    true,
                    events,
                );
            }
            return;
        }

        let Some(target) = self.resolve_hostile_enemy_target(actor, requested_target, true) else {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "target_stealthed".into(),
            });
            return;
        };

        let bonus_status = match skill.status_effect.as_deref() {
            Some("anti_heal") => Some(("anti_heal", skill.status_turns, crate::battle::status::ANTI_HEAL_REDUCTION_PCT)),
            Some("pdef_down") => Some(("pdef_down", skill.status_turns, 15u32)),
            Some("enemy_dmg_down") => Some(("enemy_dmg_down", skill.status_turns, 12u32)),
            _ => None,
        };
        let single_mult = 1.0 + 0.08 * single_rank as f32;
        let eff_ignore_def = skill.ignore_def_pct + 4.0 * single_rank as f32;

        let hits = skill.hits.max(1);
        if hits == 3 && skill.id == "tianjian_triple_slash" {
            let total = (skill.power_pct / 100.0) * single_mult;
            let weights = [0.29f32, 0.33, 0.38];
            for (idx, w) in weights.into_iter().enumerate() {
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
                let broken = self.apply_physical_hit(
                    data,
                    actor,
                    target,
                    total * w,
                    eff_ignore_def,
                    None,
                    0,
                    0,
                    idx == 0 && actor_from_stealth,
                    false,
                    events,
                );
                if broken {
                    break;
                }
            }
        } else {
            let per_hit = ((skill.power_pct / 100.0) * single_mult) / hits as f32;
            for idx in 0..hits {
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
                let broken = self.apply_physical_hit(
                    data,
                    actor,
                    target,
                    per_hit,
                    eff_ignore_def,
                    bonus_status.map(|(k, _, _)| k),
                    bonus_status.map(|(_, t, _)| t).unwrap_or(0),
                    bonus_status.map(|(_, _, v)| v).unwrap_or(0),
                    idx == 0 && actor_from_stealth,
                    false,
                    events,
                );
                if broken {
                    break;
                }
            }
        }
    }

    /// Returns `true` if target triggered `棘返` combo-break interrupting multi-hit follow-ups.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::battle) fn apply_physical_hit(
        &mut self,
        _data: &GameData,
        actor: UnitRef,
        target: UnitRef,
        power_scale: f32,
        ignore_def_pct: f32,
        apply_status: Option<&str>,
        status_turns: u8,
        status_value: u32,
        actor_from_stealth: bool,
        is_aoe: bool,
        events: &mut Vec<BattleEvent>,
    ) -> bool {
        let (Some(au), Some(tu)) = (
            self.units.get(&unit_key(actor)),
            self.units.get(&unit_key(target)),
        ) else {
            return false;
        };
        if !au.alive || !tu.alive {
            return false;
        }

        let patk = au.effective_patk();
        let crit_pct = au.stats.crit_pct;
        let actor_class = au.class_id;
        let execute_rank = au.talent_rank("tj_execute_fury");
        let actor_party_dealt_mult = au.party_damage_dealt_mult();
        let actor_ignores_counter = pet_ignores_counter_and_thorns(au);
        let actor_lifesteal_pet = pet_lifesteal_pct(au, tu);
        let pet_mult = phys_damage_mult(au, tu, self.turn, actor_from_stealth);
        let dodge_chance = pet_phys_dodge_chance(au, tu);

        let pdef = tu.effective_pdef();
        let defending = tu.defending;
        let phys_red = (phys_dmg_reduce_pct(&tu.statuses)
            + tu.iron_shell_reduce_pct()
            + pet_aoe_evade_reduce_pct(tu, is_aoe))
            .min(75.0);
        let target_counter = has_counter_stance(&tu.statuses);
        let target_phys_immune = is_phys_immune(&tu.statuses);
        let target_guard_rank = tu.talent_rank("tj_guard_mastery");
        let target_low_hp = (tu.hp as f32 / tu.stats.hp.max(1) as f32) < 0.45;
        let target_anti_crit = pet_is_anti_crit(tu);
        let target_thorns = pet_thorns_params(tu);
        let target_riposte = pet_riposte_params(tu);
        let target_is_wraith = is_undying_wraith(tu);
        let target_party_taken_mult = tu.party_damage_taken_mult() * crate::battle::status::phys_dmg_taken_mult(&tu.statuses);

        if dodge_chance > 0.0 && self.rng.gen_pct() < dodge_chance {
            events.push(BattleEvent::UnitDodged { actor, target });
            return false;
        }

        if target_phys_immune {
            events.push(BattleEvent::DamageDealt {
                actor,
                target,
                amount: 0,
                shield_absorbed: 0,
                is_crit: false,
                is_magic_combo: false,
                protected_by: None,
            });
            if target_counter && actor != target {
                self.resolve_counter_retaliation(target, actor, target_guard_rank, events);
            }
            return false;
        }

        let eff_pdef = pdef * (1.0 - ignore_def_pct / 100.0).max(0.0);
        let bonus_crit = self
            .units
            .get(&unit_key(actor))
            .map(|a| crate::battle::status::phys_crit_bonus_pct(&a.statuses))
            .unwrap_or(0.0);
        let is_crit = !target_anti_crit && self.rng.gen_pct() < (crit_pct as f32 + bonus_crit);
        let variance = 0.96 + self.rng.gen_f32() * 0.08;
        let base_raw = (patk * 1.15 - eff_pdef * 0.55).max(patk * 0.22).max(1.0);
        let crit_mult = if is_crit { 1.50 } else { 1.00 };
        let defend_mult = if defending { 0.50 } else { 1.00 };
        let red_mult = (1.0 - phys_red / 100.0).max(0.25);
        let execute_mult = if target_low_hp && execute_rank > 0 {
            1.0 + 0.10 * execute_rank as f32
        } else {
            1.00
        };
        let total_dmg = (base_raw
            * power_scale
            * execute_mult
            * crit_mult
            * defend_mult
            * red_mult
            * pet_mult
            * actor_party_dealt_mult
            * target_party_taken_mult
            * variance)
            .round()
            .max(1.0) as u32;

        let mut target_defeated = false;
        let mut target_alive_after = false;
        let mut dealt_hp = 0u32;

        // 玄甲誓守 (`bastion_oath_guard`) auto-intercepts first single-target physical strike (-25% dmg)
        let oath_protector = if !is_aoe {
            self.units
                .values()
                .find(|u| {
                    u.alive
                        && u.protecting == Some(target)
                        && crate::battle::status::has_status(&u.statuses, "bastion_oath_guard")
                })
                .map(|u| u.unit_ref)
        } else {
            None
        };
        let (target_dmg, prot_dmg) = if let Some(prot_ref) = oath_protector {
            let reduced = self.consume_bastion_oath_reduction(prot_ref, total_dmg);
            let p_share = reduced.div_ceil(2);
            (reduced.saturating_sub(p_share), p_share)
        } else {
            (total_dmg, 0)
        };
        if let Some(prot_ref) = oath_protector {
            if let Some(res) = self.apply_unit_damage_from(Some(actor), prot_ref, prot_dmg, true) {
                events.push(BattleEvent::DamageDealt {
                    actor,
                    target: prot_ref,
                    amount: res.hp_lost,
                    shield_absorbed: res.shield_absorbed,
                    is_crit,
                    is_magic_combo: false,
                    protected_by: Some(prot_ref),
                });
                if res.defeated {
                    events.push(BattleEvent::UnitDefeated { unit: prot_ref });
                    self.on_unit_defeated(prot_ref, events);
                    self.trigger_nirvana_ember_on_death(Some(actor), prot_ref, events);
                }
                self.on_jade_aegis_shield_hit(actor, prot_ref, res.shield_absorbed, events);
            }
        }

        if let Some(res) = self.apply_unit_damage_from(Some(actor), target, target_dmg, true) {
            dealt_hp = res.hp_lost;
            target_defeated = res.defeated;
            target_alive_after = self.units.get(&unit_key(target)).is_some_and(|u| u.alive);
            events.push(BattleEvent::DamageDealt {
                actor,
                target,
                amount: res.hp_lost,
                shield_absorbed: res.shield_absorbed,
                is_crit,
                is_magic_combo: false,
                protected_by: oath_protector,
            });
            if res.rage_gained != 0 {
                events.push(BattleEvent::RageChanged {
                    target,
                    delta: res.rage_gained,
                });
            }
            if res.survived_fatal_one_hp {
                events.push(BattleEvent::SurvivedFatalOneHp { unit: target });
            }
            if res.blessed_revived_hp > 0 {
                events.push(BattleEvent::Revived {
                    actor: target,
                    target,
                    hp_restored: res.blessed_revived_hp,
                });
            }
            if res.defeated {
                events.push(BattleEvent::UnitDefeated { unit: target });
            }
            self.on_jade_aegis_shield_hit(actor, target, res.shield_absorbed, events);
            if let Some(st_key) = apply_status {
                if status_turns > 0 && !target_is_wraith {
                    if let Some(tgt) = self.units.get_mut(&unit_key(target)) {
                        apply_or_refresh_status(
                            &mut tgt.statuses,
                            st_key,
                            status_turns,
                            status_value,
                        );
                    }
                    events.push(BattleEvent::StatusApplied {
                        actor,
                        target,
                        status_key: st_key.to_string(),
                        turns: status_turns,
                        resisted: false,
                    });
                }
            }
        }

        if target_defeated {
            self.trigger_nirvana_ember_on_death(Some(actor), target, events);
            self.on_unit_defeated(target, events);
        }

        if dealt_hp > 0 && target_alive_after {
            self.apply_pet_on_hit_control_passives(actor, target, dealt_hp, events);
        }

        // Lifesteal from 赤霄饮灵幡 (`lifesteal_chase_buff`) or 汲血 (`p_lifesteal`, disabled vs 幽冥魂)
        let lifesteal_pct = self
            .has_lifesteal_chase(actor)
            .saturating_add(actor_lifesteal_pet);
        if lifesteal_pct > 0 && dealt_hp > 0 {
            if let Some(a) = self.units.get_mut(&unit_key(actor)) {
                if a.alive && !is_undying_wraith(a) {
                    let heal = ((dealt_hp as f32)
                        * (lifesteal_pct as f32 / 100.0)
                        * crate::battle::status::anti_heal_multiplier(&a.statuses))
                        .round()
                        .max(1.0) as u32;
                    let before = a.hp;
                    a.hp = a.hp.saturating_add(heal).min(a.stats.hp);
                    let actual = a.hp.saturating_sub(before);
                    if actual > 0 {
                        events.push(BattleEvent::Healed {
                            actor,
                            target: actor,
                            amount: actual,
                        });
                    }
                }
            }
        }

        // 棘返 / 高阶·棘返 (or legacy thorns_counter); melee only, ignored by 潜袭, breaks multi-hit
        let mut combo_broken = false;
        if !actor_ignores_counter && !is_aoe && target_alive_after && dealt_hp > 0 && actor != target
        {
            if let Some((chance_pct, reflect_ratio, breaks_combo)) = target_thorns {
                if chance_pct >= 100.0 || self.rng.gen_pct() < chance_pct {
                    combo_broken = breaks_combo;
                    let reflect = ((dealt_hp as f32) * reflect_ratio).round().max(1.0) as u32;
                    if let Some(res) =
                        self.apply_unit_damage_from(Some(target), actor, reflect, false)
                    {
                        events.push(BattleEvent::DamageDealt {
                            actor: target,
                            target: actor,
                            amount: res.hp_lost,
                            shield_absorbed: res.shield_absorbed,
                            is_crit: false,
                            is_magic_combo: false,
                            protected_by: None,
                        });
                        if res.survived_fatal_one_hp {
                            events.push(BattleEvent::SurvivedFatalOneHp { unit: actor });
                        }
                        if res.blessed_revived_hp > 0 {
                            events.push(BattleEvent::Revived {
                                actor,
                                target: actor,
                                hp_restored: res.blessed_revived_hp,
                            });
                        }
                        if res.defeated {
                            events.push(BattleEvent::UnitDefeated { unit: actor });
                            self.on_unit_defeated(actor, events);
                        }
                    }
                }
            }
        }

        // 回锋 / 高阶·回锋 melee riposte on single-target physical attacks (ignored by 潜袭)
        let actor_still_alive = self.units.get(&unit_key(actor)).is_some_and(|u| u.alive);
        if !actor_ignores_counter
            && !is_aoe
            && target_alive_after
            && actor_still_alive
            && actor != target
        {
            if let Some((chance_pct, patk_ratio)) = target_riposte {
                if self.rng.gen_pct() < chance_pct {
                    let (r_atk, r_dealt) = self
                        .units
                        .get(&unit_key(target))
                        .map(|u| (u.effective_patk(), u.party_damage_dealt_mult()))
                        .unwrap_or((0.0, 1.0));
                    let (a_def, a_taken) = self
                        .units
                        .get(&unit_key(actor))
                        .map(|u| (u.effective_pdef(), u.party_damage_taken_mult()))
                        .unwrap_or((1.0, 1.0));
                    let riposte_raw = (((r_atk * patk_ratio * 1.15 - a_def * 0.55)
                        .max(r_atk * patk_ratio * 0.18))
                        * r_dealt
                        * a_taken)
                        .round()
                        .max(1.0) as u32;
                    if let Some(res) =
                        self.apply_unit_damage_from(Some(target), actor, riposte_raw, true)
                    {
                        events.push(BattleEvent::DamageDealt {
                            actor: target,
                            target: actor,
                            amount: res.hp_lost,
                            shield_absorbed: res.shield_absorbed,
                            is_crit: false,
                            is_magic_combo: false,
                            protected_by: None,
                        });
                        if res.survived_fatal_one_hp {
                            events.push(BattleEvent::SurvivedFatalOneHp { unit: actor });
                        }
                        if res.blessed_revived_hp > 0 {
                            events.push(BattleEvent::Revived {
                                actor,
                                target: actor,
                                hp_restored: res.blessed_revived_hp,
                            });
                        }
                        if res.defeated {
                            events.push(BattleEvent::UnitDefeated { unit: actor });
                            self.on_unit_defeated(actor, events);
                        }
                    }
                }
            }
        }

        // 天剑阁 passive 「剑意凌霄」 (+20 rage on knockdown) + 「孤剑摄魂」 (+10/rank extra)
        if target_defeated && actor_class == Some(ClassId::Tianjian) {
            if let Some(a) = self.units.get_mut(&unit_key(actor)) {
                if a.alive {
                    let gain = 20 + 10 * execute_rank as i16;
                    let delta = a.change_rage(gain);
                    if delta != 0 {
                        events.push(BattleEvent::RageChanged {
                            target: actor,
                            delta,
                        });
                    }
                }
            }
        }

        if target_counter && !is_aoe && target_alive_after && actor != target {
            self.resolve_counter_retaliation(target, actor, target_guard_rank, events);
        }
        combo_broken
    }
}
