//! Magic skill dispatch and per-hit damage resolution (with character party-effect multipliers).

use game_data::{GameData, SkillSpec, TargetScope};
use shared_proto::{BattleEvent, UnitRef};

use crate::battle::engine::{unit_key, BattleEngine};
use crate::battle::pet_skills::{
    is_undying_wraith, magic_damage_mult, magic_variance_range, pet_aoe_evade_reduce_pct,
    pet_fortitude_magic_halve, pet_is_anti_crit, pet_magic_combo_params, pet_magic_ward_reduce_pct,
    PetActiveExtras,
};
use crate::battle::status::{
    apply_or_refresh_status, is_any_sealed, is_magic_immune, magic_dmg_reduce_pct,
};

impl BattleEngine {

    pub(super) fn exec_magic_skill(
        &mut self,
        data: &GameData,
        actor: UnitRef,
        skill: &SkillSpec,
        requested_target: UnitRef,
        extras: PetActiveExtras,
        events: &mut Vec<BattleEvent>,
    ) {
        let (xl_aoe_rank, xl_single_rank, xl_combo_rank, lx_thunder_rank, js_wrath_rank) = self
            .units
            .get(&unit_key(actor))
            .map(|u| {
                (
                    u.talent_rank("xl_aoe_focus"),
                    u.talent_rank("xl_single_burst"),
                    u.talent_rank("xl_combo_surge"),
                    u.talent_rank("lx_thunder_focus"),
                    u.talent_rank("js_magic_aoe_wrath"),
                )
            })
            .unwrap_or((0, 0, 0, 0, 0));

        let targets = if skill.target == TargetScope::EnemyMulti {
            let mut max_targets = skill.max_targets as usize;
            if skill.id == "xuanlei_karma_flame" && xl_aoe_rank >= 2 {
                max_targets += 1;
            }
            if skill.id == "jishi_lotus_wrath" && js_wrath_rank >= 2 {
                max_targets += 1;
            }
            self.select_hostile_enemy_targets(actor, requested_target, max_targets)
        } else {
            self.resolve_hostile_enemy_target(actor, requested_target, false)
                .into_iter()
                .collect()
        };
        if targets.is_empty() {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "target_stealthed".into(),
            });
            return;
        }

        let primary = targets[0];
        let mut scale = skill.power_pct / 100.0;
        match skill.id.as_str() {
            "xuanlei_sky_thunder" | "xuanlei_karma_flame" | "xuanlei_mana_drain_bolt" => {
                scale *= 1.0 + 0.09 * xl_aoe_rank as f32;
            }
            "xuanlei_chiyang_lotus" | "xuanlei_shield_breaker" => {
                scale *= 1.0 + 0.10 * xl_single_rank as f32;
            }
            "lingxu_taiyi_thunder" => {
                scale *= 1.0 + 0.12 * lx_thunder_rank as f32;
            }
            "jishi_lotus_wrath" => {
                scale *= 1.0 + 0.15 * js_wrath_rank as f32;
            }
            _ => {}
        }

        let is_aoe = skill.target == TargetScope::EnemyMulti;
        for &tgt in &targets {
            self.apply_magic_hit(actor, tgt, skill, scale, false, is_aoe, extras, events);
        }

        // 玄雷殿 passive 「雷火交感」 on EnemyMulti OR pet `迭法` (`p_magic_combo`) on ANY active magic skill
        let class_combo = if is_aoe {
            let base = self
                .units
                .get(&unit_key(actor))
                .and_then(|u| u.class_id)
                .and_then(|cid| data.class(cid))
                .map(|c| c.passive.magic_combo_pct)
                .unwrap_or(0.0);
            if base > 0.0 {
                Some((base + 6.0 * xl_combo_rank as f32, 0.50 + 0.10 * xl_combo_rank as f32))
            } else {
                None
            }
        } else {
            None
        };
        let pet_combo = self
            .units
            .get(&unit_key(actor))
            .filter(|u| u.alive)
            .and_then(pet_magic_combo_params);

        if let Some((total_combo_pct, combo_ratio)) = class_combo.or(pet_combo) {
            if self.rng.gen_pct() < total_combo_pct {
                let combo_target = if self
                    .units
                    .get(&unit_key(primary))
                    .is_some_and(|u| u.alive)
                {
                    Some(primary)
                } else {
                    targets
                        .iter()
                        .copied()
                        .find(|t| self.units.get(&unit_key(*t)).is_some_and(|u| u.alive))
                };
                if let Some(ct) = combo_target {
                    self.apply_magic_hit(
                        actor,
                        ct,
                        skill,
                        scale * combo_ratio,
                        true,
                        is_aoe,
                        extras,
                        events,
                    );
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::battle) fn apply_magic_hit(
        &mut self,
        actor: UnitRef,
        target: UnitRef,
        skill: &SkillSpec,
        power_scale: f32,
        is_magic_combo: bool,
        is_aoe: bool,
        extras: PetActiveExtras,
        events: &mut Vec<BattleEvent>,
    ) {
        let (Some(au), Some(tu)) = (
            self.units.get(&unit_key(actor)),
            self.units.get(&unit_key(target)),
        ) else {
            return;
        };
        if !au.alive || !tu.alive {
            return;
        }

        let matk = au.effective_matk();
        let magic_crit_pct = au.effective_magic_crit_pct();
        let xl_single_rank = au.talent_rank("xl_single_burst");
        let xl_mana_rank = au.talent_rank("xl_mana_burn");
        let actor_party_dealt_mult = au.party_damage_dealt_mult();
        let pet_mult = magic_damage_mult(au, tu);
        let (var_lo, var_hi) = magic_variance_range(au);

        let mdef = tu.effective_mdef();
        let magic_red = (magic_dmg_reduce_pct(&tu.statuses)
            + pet_magic_ward_reduce_pct(tu)
            + pet_aoe_evade_reduce_pct(tu, is_aoe))
            .min(75.0);
        let target_sealed = is_any_sealed(&tu.statuses);
        let target_has_shield = tu.shield > 0;
        let target_magic_immune = is_magic_immune(&tu.statuses);
        let target_anti_crit = pet_is_anti_crit(tu);
        let target_fortitude_magic = pet_fortitude_magic_halve(tu);
        let target_is_wraith = is_undying_wraith(tu);
        let target_party_taken_mult = tu.party_damage_taken_mult() * crate::battle::status::magic_dmg_taken_mult(&tu.statuses);

        if target_magic_immune {
            events.push(BattleEvent::DamageDealt {
                actor,
                target,
                amount: 0,
                shield_absorbed: 0,
                is_crit: false,
                is_magic_combo,
                protected_by: None,
            });
            return;
        }

        let eff_mdef = mdef * (1.0 - skill.ignore_def_pct / 100.0).max(0.0);
        let is_crit = !target_anti_crit && self.rng.gen_pct() < magic_crit_pct;
        let variance = var_lo + self.rng.gen_f32() * (var_hi - var_lo);

        let fixed_floor = if skill.id == "lingxu_taiyi_thunder" {
            240.0
        } else {
            0.0
        };
        let base_raw = (matk * 1.12 - eff_mdef * 0.52 + fixed_floor)
            .max(matk * 0.25 + fixed_floor)
            .max(1.0);

        let sealed_mult =
            if skill.status_effect.as_deref() == Some("bonus_vs_sealed") && target_sealed {
                1.35
            } else {
                1.00
            };
        let shield_mult =
            if skill.status_effect.as_deref() == Some("double_vs_shield") && target_has_shield {
                2.00
            } else {
                1.00
            };
        let crit_mult = if is_crit { 1.45 } else { 1.00 };
        let red_mult = (1.0 - magic_red / 100.0).max(0.25);
        let fortitude_mult = if let Some((chance, mult)) = target_fortitude_magic {
            if self.rng.gen_pct() < chance {
                mult
            } else {
                1.0
            }
        } else {
            1.0
        };

        let total_dmg = (base_raw
            * power_scale
            * sealed_mult
            * shield_mult
            * crit_mult
            * red_mult
            * fortitude_mult
            * pet_mult
            * actor_party_dealt_mult
            * target_party_taken_mult
            * variance)
            .round()
            .max(1.0) as u32;

        let mut target_defeated = false;
        let mut dealt_hp = 0u32;
        if let Some(res) = self.apply_unit_damage_from(Some(actor), target, total_dmg, true) {
            target_defeated = res.defeated;
            dealt_hp = res.hp_lost;
            events.push(BattleEvent::DamageDealt {
                actor,
                target,
                amount: res.hp_lost,
                shield_absorbed: res.shield_absorbed,
                is_crit,
                is_magic_combo,
                protected_by: None,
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

            let target_alive = self.units.get(&unit_key(target)).is_some_and(|u| u.alive);
            if target_alive && !is_magic_combo {
                // High-tier 落电术 optional rage drain
                if extras.rage_drain_chance_pct > 0.0
                    && extras.rage_drain_amount > 0
                    && self.rng.gen_pct() < extras.rage_drain_chance_pct
                {
                    if let Some(tgt) = self.units.get_mut(&unit_key(target)) {
                        if !tgt.is_pet {
                            let rage_delta = tgt.change_rage(-extras.rage_drain_amount);
                            if rage_delta != 0 {
                                events.push(BattleEvent::RageChanged {
                                    target,
                                    delta: rage_delta,
                                });
                            }
                        }
                    }
                }

                let proc_ok = extras.status_chance_pct >= 100.0
                    || (extras.status_chance_pct > 0.0
                        && self.rng.gen_pct() < extras.status_chance_pct);

                if proc_ok && !target_is_wraith {
                    if let Some(tgt) = self.units.get_mut(&unit_key(target)) {
                        match skill.status_effect.as_deref() {
                            Some("burn") => {
                                let burn_mult = 1.0 + 0.20 * xl_single_rank as f32;
                                let dot = (matk * 0.22 * burn_mult).round().max(80.0) as u32;
                                apply_or_refresh_status(
                                    &mut tgt.statuses,
                                    "burn",
                                    skill.status_turns,
                                    dot,
                                );
                                events.push(BattleEvent::StatusApplied {
                                    actor,
                                    target,
                                    status_key: "burn".into(),
                                    turns: skill.status_turns,
                                    resisted: false,
                                });
                            }
                            Some("mdef_down") => {
                                let val = if extras.status_value > 0 {
                                    extras.status_value
                                } else {
                                    18
                                };
                                apply_or_refresh_status(
                                    &mut tgt.statuses,
                                    "mdef_down",
                                    skill.status_turns,
                                    val,
                                );
                                events.push(BattleEvent::StatusApplied {
                                    actor,
                                    target,
                                    status_key: "mdef_down".into(),
                                    turns: skill.status_turns,
                                    resisted: false,
                                });
                            }
                            Some("enemy_spd_down") => {
                                let val = if extras.status_value > 0 {
                                    extras.status_value
                                } else {
                                    10
                                };
                                apply_or_refresh_status(
                                    &mut tgt.statuses,
                                    "enemy_spd_down",
                                    skill.status_turns,
                                    val,
                                );
                                events.push(BattleEvent::StatusApplied {
                                    actor,
                                    target,
                                    status_key: "enemy_spd_down".into(),
                                    turns: skill.status_turns,
                                    resisted: false,
                                });
                            }
                            Some("drain_mp_and_rage") => {
                                let drain_mult = 1.0 + 0.25 * xl_mana_rank as f32;
                                let mp_drain =
                                    ((total_dmg as f32 * 0.25 * drain_mult).round() as u32)
                                        .clamp(60, 420);
                                let actual_mp = tgt.mp.min(mp_drain);
                                tgt.mp = tgt.mp.saturating_sub(actual_mp);
                                if actual_mp > 0 {
                                    events.push(BattleEvent::MpChanged {
                                        target,
                                        delta: -(actual_mp as i32),
                                    });
                                }
                                if !tgt.is_pet {
                                    let rage_loss = (15.0 * drain_mult).round() as i16;
                                    let rage_delta = tgt.change_rage(-rage_loss);
                                    if rage_delta != 0 {
                                        events.push(BattleEvent::RageChanged {
                                            target,
                                            delta: rage_delta,
                                        });
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        if dealt_hp > 0 && self.units.get(&unit_key(target)).is_some_and(|u| u.alive) {
            self.apply_pet_on_hit_control_passives(actor, target, dealt_hp, events);
        }
        if target_defeated {
            self.trigger_nirvana_ember_on_death(Some(actor), target, events);
            self.on_unit_defeated(target, events);
        }
    }
}
