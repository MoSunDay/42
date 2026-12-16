//! Basic attack strike resolution, combo/vampiric/thorns/protection & counter stances.

use shared_proto::{BattleEvent, UnitRef};

use crate::battle::pet_skills::{
    magic_damage_mult, magic_variance_range, pet_fortitude_magic_halve,
    pet_ignores_counter_and_thorns, pet_is_anti_crit, pet_lifesteal_pct,
    pet_magic_ward_reduce_pct, pet_phys_dodge_chance, pet_pursuit_params, pet_riposte_params,
    pet_thorns_params, phys_basic_combo_params, phys_damage_mult, uses_magic_basic_attack,
};
use crate::battle::status::{has_counter_stance, is_phys_immune, phys_dmg_reduce_pct};

use super::{opposite_side, unit_key, BattleEngine};

struct BasicStrikeOutcome {
    target_defeated: bool,
    combo_broken: bool,
}

impl BattleEngine {
    pub(super) fn resolve_basic_attack(
        &mut self,
        actor: UnitRef,
        requested_target: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let (actor_magic_pet, combo_params, actor_was_stealthed) =
            match self.units.get(&unit_key(actor)) {
                Some(u) if u.alive => (
                    uses_magic_basic_attack(u),
                    phys_basic_combo_params(u),
                    u.is_stealthed(),
                ),
                _ => return,
            };

        let Some(target) =
            self.resolve_hostile_enemy_target(actor, requested_target, !actor_magic_pet)
        else {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "target_stealthed".into(),
            });
            return;
        };

        // Any hostile attack immediately breaks the actor's own stealth
        self.break_actor_stealth(actor);

        let hit1_scale = if !actor_magic_pet {
            combo_params.map(|(_, h1, _)| h1).unwrap_or(1.0)
        } else {
            1.0
        };
        let first = self.execute_basic_attack_strike(
            actor,
            target,
            hit1_scale,
            true,
            actor_was_stealthed,
            events,
        );

        let mut target_defeated = first.target_defeated;

        // 叠刃 / 高阶·叠刃 (or legacy double_strike); cancelled if target triggered 棘返 combo break!
        if !actor_magic_pet && !first.combo_broken {
            if let Some((chance_pct, _, hit2_scale)) = combo_params {
                let both_alive = self.units.get(&unit_key(actor)).is_some_and(|u| u.alive)
                    && self.units.get(&unit_key(target)).is_some_and(|u| u.alive);
                if both_alive && self.rng.gen_pct() < chance_pct {
                    let second = self.execute_basic_attack_strike(
                        actor,
                        target,
                        hit2_scale,
                        false,
                        false,
                        events,
                    );
                    target_defeated |= second.target_defeated;
                }
            }
        }

        // 衔尾 / 高阶·衔尾: physical basic-attack kill chases 1 random alive targetable enemy (max 1/turn)
        if !actor_magic_pet && target_defeated {
            let pursuit = self
                .units
                .get(&unit_key(actor))
                .filter(|u| u.alive)
                .and_then(pet_pursuit_params);
            if let Some((chance_pct, chase_scale)) = pursuit {
                if self.rng.gen_pct() < chance_pct {
                    let enemy_side = opposite_side(actor.side);
                    let perception = self.actor_has_perception(actor);
                    let candidates: Vec<UnitRef> = self
                        .units
                        .values()
                        .filter(|u| {
                            u.unit_ref.side == enemy_side
                                && u.alive
                                && (perception || !u.is_stealthed())
                        })
                        .map(|u| u.unit_ref)
                        .collect();
                    if !candidates.is_empty() {
                        let pick = candidates[self.rng.gen_index(candidates.len())];
                        if let Some(a) = self.units.get_mut(&unit_key(actor)) {
                            a.pursuit_used_this_turn = true;
                        }
                        self.execute_basic_attack_strike(actor, pick, chase_scale, false, false, events);
                    }
                }
            }
        }
    }

    fn execute_basic_attack_strike(
        &mut self,
        actor: UnitRef,
        target: UnitRef,
        power_scale: f32,
        grant_actor_rage: bool,
        actor_from_stealth: bool,
        events: &mut Vec<BattleEvent>,
    ) -> BasicStrikeOutcome {
        let (Some(au), Some(tu)) = (
            self.units.get(&unit_key(actor)),
            self.units.get(&unit_key(target)),
        ) else {
            return BasicStrikeOutcome {
                target_defeated: false,
                combo_broken: false,
            };
        };
        if !au.alive || !tu.alive {
            return BasicStrikeOutcome {
                target_defeated: false,
                combo_broken: false,
            };
        }

        let patk = au.effective_patk();
        let matk = au.effective_matk();
        let crit_pct = au.stats.crit_pct;
        let actor_is_pet = au.is_pet;
        let actor_magic_pet = uses_magic_basic_attack(au);
        let actor_party_dealt_mult = au.party_damage_dealt_mult();
        let actor_ignores_counter = pet_ignores_counter_and_thorns(au);
        let actor_lifesteal_pet = if actor_magic_pet { 0 } else { pet_lifesteal_pct(au, tu) };
        let pet_mult = if actor_magic_pet {
            magic_damage_mult(au, tu)
        } else {
            phys_damage_mult(au, tu, self.turn, actor_from_stealth)
        };
        let magic_var_range = magic_variance_range(au);
        let dodge_chance = if actor_magic_pet {
            0.0
        } else {
            pet_phys_dodge_chance(au, tu)
        };

        let pdef = tu.effective_pdef();
        let mdef = tu.effective_mdef();
        let defending = tu.defending;
        let phys_red = (phys_dmg_reduce_pct(&tu.statuses) + tu.iron_shell_reduce_pct()).min(75.0);
        let magic_red = (crate::battle::status::magic_dmg_reduce_pct(&tu.statuses)
            + pet_magic_ward_reduce_pct(tu))
            .min(75.0);
        let target_counter = has_counter_stance(&tu.statuses);
        let target_phys_immune = is_phys_immune(&tu.statuses);
        let target_magic_immune = crate::battle::status::is_magic_immune(&tu.statuses);
        let target_guard_rank = tu.talent_rank("tj_guard_mastery");
        let target_anti_crit = pet_is_anti_crit(tu);
        let target_fortitude_magic = pet_fortitude_magic_halve(tu);
        let target_thorns = pet_thorns_params(tu);
        let target_riposte = pet_riposte_params(tu);
        let encounter_taken_mult = if actor_magic_pet {
            crate::battle::status::magic_dmg_taken_mult(&tu.statuses)
        } else {
            crate::battle::status::phys_dmg_taken_mult(&tu.statuses)
        };
        let target_party_taken_mult = tu.party_damage_taken_mult() * encounter_taken_mult;

        // 轻身 physical dodge check (only consumes RNG when net dodge > 0)
        if dodge_chance > 0.0 && self.rng.gen_pct() < dodge_chance {
            events.push(BattleEvent::UnitDodged { actor, target });
            return BasicStrikeOutcome {
                target_defeated: false,
                combo_broken: false,
            };
        }

        let immune = if actor_magic_pet {
            target_magic_immune
        } else {
            target_phys_immune
        };
        let bonus_crit = self
            .units
            .get(&unit_key(actor))
            .map(|a| {
                if actor_magic_pet {
                    crate::battle::status::magic_crit_bonus_pct(&a.statuses)
                } else {
                    crate::battle::status::phys_crit_bonus_pct(&a.statuses)
                }
            })
            .unwrap_or(0.0);
        let is_crit = !immune && !target_anti_crit && self.rng.gen_pct() < (crit_pct as f32 + bonus_crit);
        let variance = if actor_magic_pet {
            let (lo, hi) = magic_var_range;
            lo + self.rng.gen_f32() * (hi - lo)
        } else {
            0.95 + self.rng.gen_f32() * 0.10
        };
        let base_raw = if actor_magic_pet {
            (matk * 1.15 - mdef * 0.55).max(matk * 0.22).max(1.0)
        } else {
            (patk * 1.15 - pdef * 0.55).max(patk * 0.18).max(1.0)
        };
        let crit_mult = if is_crit { 1.50 } else { 1.00 };
        let defend_mult = if defending && !actor_magic_pet { 0.50 } else { 1.00 };
        let red_mult = if actor_magic_pet {
            (1.0 - magic_red / 100.0).max(0.25)
        } else {
            (1.0 - phys_red / 100.0).max(0.25)
        };
        let fortitude_mult = if actor_magic_pet {
            if let Some((chance, mult)) = target_fortitude_magic {
                if self.rng.gen_pct() < chance {
                    mult
                } else {
                    1.0
                }
            } else {
                1.0
            }
        } else {
            1.0
        };
        let total_dmg = if immune {
            0
        } else {
            (base_raw
                * power_scale
                * crit_mult
                * defend_mult
                * red_mult
                * fortitude_mult
                * pet_mult
                * actor_party_dealt_mult
                * target_party_taken_mult
                * variance)
                .round()
                .max(1.0) as u32
        };

        // Check if an alive ally is protecting `target` (including `sp_bastion_oath` -25% dmg!)
        let protector = self
            .units
            .values()
            .find(|u| u.alive && u.protecting == Some(target))
            .map(|u| u.unit_ref);

        let total_dmg = if let Some(p) = protector {
            self.consume_bastion_oath_reduction(p, total_dmg)
        } else {
            total_dmg
        };
        let (target_dmg, protector_dmg) = if protector.is_some() {
            let p_share = total_dmg.div_ceil(2);
            (total_dmg.saturating_sub(p_share), p_share)
        } else {
            (total_dmg, 0)
        };

        // Apply protector share first if active
        if let Some(prot_ref) = protector {
            if let Some(res) = self.apply_unit_damage_from(Some(actor), prot_ref, protector_dmg, true) {
                events.push(BattleEvent::DamageDealt {
                    actor,
                    target: prot_ref,
                    amount: res.hp_lost,
                    shield_absorbed: res.shield_absorbed,
                    is_crit,
                    is_magic_combo: false,
                    protected_by: Some(prot_ref),
                });
                if res.rage_gained != 0 {
                    events.push(BattleEvent::RageChanged {
                        target: prot_ref,
                        delta: res.rage_gained,
                    });
                }
                if res.survived_fatal_one_hp {
                    events.push(BattleEvent::SurvivedFatalOneHp { unit: prot_ref });
                }
                if res.blessed_revived_hp > 0 {
                    events.push(BattleEvent::Revived {
                        actor: prot_ref,
                        target: prot_ref,
                        hp_restored: res.blessed_revived_hp,
                    });
                }
                if res.defeated {
                    events.push(BattleEvent::UnitDefeated { unit: prot_ref });
                    self.on_unit_defeated(prot_ref, events);
                    self.trigger_nirvana_ember_on_death(Some(actor), prot_ref, events);
                }
                self.on_jade_aegis_shield_hit(actor, prot_ref, res.shield_absorbed, events);
            }
        }

        // Apply primary target share
        let mut dealt_hp = 0u32;
        let mut target_defeated = false;
        let mut target_survived_and_alive = false;
        if let Some(res) = self.apply_unit_damage_from(Some(actor), target, target_dmg, true) {
            dealt_hp = res.hp_lost;
            target_defeated = res.defeated;
            events.push(BattleEvent::DamageDealt {
                actor,
                target,
                amount: res.hp_lost,
                shield_absorbed: res.shield_absorbed,
                is_crit,
                is_magic_combo: false,
                protected_by: protector,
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
                self.trigger_nirvana_ember_on_death(Some(actor), target, events);
                self.on_unit_defeated(target, events);
            }
            self.on_jade_aegis_shield_hit(actor, target, res.shield_absorbed, events);
            target_survived_and_alive = self.units.get(&unit_key(target)).is_some_and(|u| u.alive);
        }

        // On-hit pet control passives (`蚀灵`, `瘴毒`, `震荡`)
        if dealt_hp > 0 && target_survived_and_alive {
            self.apply_pet_on_hit_control_passives(actor, target, dealt_hp, events);
        }

        // Lifesteal from 赤霄饮灵幡 (`lifesteal_chase_buff`) or 汲血 (`p_lifesteal`, disabled vs 幽冥魂)
        let lifesteal_pct = self
            .has_lifesteal_chase(actor)
            .saturating_add(actor_lifesteal_pet);
        if lifesteal_pct > 0 && dealt_hp > 0 {
            if let Some(a) = self.units.get_mut(&unit_key(actor)) {
                if a.alive && !crate::battle::pet_skills::is_undying_wraith(a) {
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

        // 棘返 / 高阶·棘返 (or legacy thorns_counter); ignored by 潜袭, breaks combo when triggered!
        let mut combo_broken = false;
        if !actor_ignores_counter
            && target_survived_and_alive
            && !actor_magic_pet
            && dealt_hp > 0
            && actor != target
        {
            if let Some((chance_pct, reflect_ratio, breaks_combo)) = target_thorns {
                if chance_pct >= 100.0 || self.rng.gen_pct() < chance_pct {
                    combo_broken = breaks_combo;
                    let reflect = ((dealt_hp as f32) * reflect_ratio).round().max(1.0) as u32;
                    if let Some(res) = self.apply_unit_damage_from(Some(target), actor, reflect, false)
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

        // Attacker rage gain (+8 for characters)
        if grant_actor_rage && !actor_is_pet {
            if let Some(atk_u) = self.units.get_mut(&unit_key(actor)) {
                if atk_u.alive {
                    let delta = atk_u.change_rage(8);
                    if delta != 0 {
                        events.push(BattleEvent::RageChanged {
                            target: actor,
                            delta,
                        });
                    }
                }
            }
        }

        // 回锋 / 高阶·回锋 melee riposte (ignored by 潜袭)
        let actor_still_alive = self.units.get(&unit_key(actor)).is_some_and(|u| u.alive);
        if !actor_ignores_counter
            && !actor_magic_pet
            && target_survived_and_alive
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

        // Counter-stance retaliation (剑心护体) if target is still alive
        if target_counter && target_survived_and_alive && actor != target {
            let (counter_atk, counter_dealt_mult) = self
                .units
                .get(&unit_key(target))
                .map(|u| (u.effective_patk(), u.party_damage_dealt_mult()))
                .unwrap_or((0.0, 1.0));
            let (actor_def, actor_taken_mult) = self
                .units
                .get(&unit_key(actor))
                .map(|u| (u.effective_pdef(), u.party_damage_taken_mult()))
                .unwrap_or((1.0, 1.0));
            let counter_bonus = 1.0 + 0.25 * target_guard_rank as f32;
            let counter_raw = (((counter_atk * 0.85 - actor_def * 0.45).max(counter_atk * 0.15))
                * counter_bonus
                * counter_dealt_mult
                * actor_taken_mult)
                .round()
                .max(1.0) as u32;
            if let Some(res) = self.apply_unit_damage_from(Some(target), actor, counter_raw, true) {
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

        BasicStrikeOutcome {
            target_defeated,
            combo_broken,
        }
    }

}
