//! Complete 4-class 24 base-1 core active skills + 4 passives + branching specialization talents
//! and branch-unlocked skills (`SkillBuild`).

use game_data::{ClassId, GameData, SkillKind, SkillSpec, TargetScope};
use shared_proto::{BattleEvent, BattleSide, UnitRef};

use crate::battle::engine::{opposite_side, unit_key, BattleEngine};
use crate::battle::status::{
    apply_or_refresh_status, has_counter_stance, is_anti_heal, is_any_sealed, is_magic_immune,
    is_phys_immune, is_seal_immune, magic_dmg_reduce_pct, phys_dmg_reduce_pct,
};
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
    if !target.alive || is_seal_immune(&target.statuses) || is_any_sealed(&target.statuses) {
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
            data, actor, target, scale, ignore_def, None, 0, 0, events,
        );
    }

    /// Resolve any class active skill (base-1 core or talent-unlocked branch skill)
    /// with full talent modifiers, MP deduction, and passive triggers.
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
        let Some(skill) = cls.skills.iter().find(|s| s.id == skill_id) else {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: format!("skill_not_owned:{skill_id}"),
            });
            return;
        };

        // Branch-unlocked skills require at least 1 point in their gating talent
        if let Some(req_talent) = &skill.required_talent {
            if actor_unit.talent_rank(req_talent) == 0 {
                events.push(BattleEvent::ActionSkipped {
                    actor,
                    reason: format!("talent_not_unlocked:{req_talent}"),
                });
                return;
            }
        }

        if actor_unit.mp < skill.mp_cost {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "insufficient_mp".into(),
            });
            return;
        }

        // Deduct MP atomically
        if let Some(u) = self.units.get_mut(&unit_key(actor)) {
            u.mp = u.mp.saturating_sub(skill.mp_cost);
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

        match skill.kind {
            SkillKind::Seal => self.exec_seal_skill(data, actor, skill, requested_target, events),
            SkillKind::Debuff => self.exec_debuff_skill(actor, skill, requested_target, events),
            SkillKind::Cleanse => self.exec_cleanse_skill(actor, skill, requested_target, events),
            SkillKind::PhysicalAttack => {
                self.exec_physical_skill(data, actor, skill, requested_target, events)
            }
            SkillKind::MagicAttack => {
                self.exec_magic_skill(data, actor, skill, requested_target, events)
            }
            SkillKind::Heal => self.exec_heal_skill(actor, skill, requested_target, events),
            SkillKind::Revive => self.exec_revive_skill(actor, skill, requested_target, events),
            SkillKind::Buff => self.exec_buff_skill(actor, skill, requested_target, events),
            SkillKind::CounterStance => self.exec_counter_stance_skill(actor, skill, events),
            SkillKind::ChargeUp => self.exec_charge_up_skill(actor, skill, requested_target, events),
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

    fn exec_seal_skill(
        &mut self,
        data: &GameData,
        actor: UnitRef,
        skill: &SkillSpec,
        requested_target: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let Some(target) = self.resolve_alive_enemy_target(actor.side, requested_target) else {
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
            (Some(a), Some(t)) => (
                compute_seal_hit_chance(data, self.turn, a, t),
                a.talent_rank("lx_seal_artifact"),
                a.talent_rank("lx_seal_medicine"),
            ),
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

    fn exec_debuff_skill(
        &mut self,
        actor: UnitRef,
        skill: &SkillSpec,
        requested_target: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let Some(target) = self.resolve_alive_enemy_target(actor.side, requested_target) else {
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

    fn exec_cleanse_skill(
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

    fn exec_physical_skill(
        &mut self,
        data: &GameData,
        actor: UnitRef,
        skill: &SkillSpec,
        requested_target: UnitRef,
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
            let targets = self.select_enemy_targets(actor.side, requested_target, max_targets);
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
                    events,
                );
            }
            return;
        }

        let Some(target) = self.resolve_alive_enemy_target(actor.side, requested_target) else {
            return;
        };

        let bonus_status = match skill.status_effect.as_deref() {
            Some("anti_heal") => Some(("anti_heal", skill.status_turns, 0u32)),
            _ => None,
        };
        let single_mult = 1.0 + 0.08 * single_rank as f32;
        let eff_ignore_def = skill.ignore_def_pct + 4.0 * single_rank as f32;

        let hits = skill.hits.max(1);
        if hits == 3 && skill.id == "tianjian_triple_slash" {
            let total = (skill.power_pct / 100.0) * single_mult;
            let weights = [0.29f32, 0.33, 0.38];
            for w in weights {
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
                    data,
                    actor,
                    target,
                    total * w,
                    eff_ignore_def,
                    None,
                    0,
                    0,
                    events,
                );
            }
        } else {
            let per_hit = ((skill.power_pct / 100.0) * single_mult) / hits as f32;
            for _ in 0..hits {
                let alive = self
                    .units
                    .get(&unit_key(target))
                    .is_some_and(|u| u.alive);
                if !alive {
                    break;
                }
                self.apply_physical_hit(
                    data,
                    actor,
                    target,
                    per_hit,
                    eff_ignore_def,
                    bonus_status.map(|(k, _, _)| k),
                    bonus_status.map(|(_, t, _)| t).unwrap_or(0),
                    bonus_status.map(|(_, _, v)| v).unwrap_or(0),
                    events,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_physical_hit(
        &mut self,
        _data: &GameData,
        actor: UnitRef,
        target: UnitRef,
        power_scale: f32,
        ignore_def_pct: f32,
        apply_status: Option<&str>,
        status_turns: u8,
        status_value: u32,
        events: &mut Vec<BattleEvent>,
    ) {
        let (patk, crit_pct, actor_class, execute_rank) = match self.units.get(&unit_key(actor)) {
            Some(u) if u.alive => (
                u.effective_patk(),
                u.stats.crit_pct,
                u.class_id,
                u.talent_rank("tj_execute_fury"),
            ),
            _ => return,
        };
        let (
            pdef,
            defending,
            phys_red,
            target_counter,
            target_phys_immune,
            target_guard_rank,
            target_low_hp,
        ) = match self.units.get(&unit_key(target)) {
            Some(u) if u.alive => (
                u.effective_pdef(),
                u.defending,
                phys_dmg_reduce_pct(&u.statuses),
                has_counter_stance(&u.statuses),
                is_phys_immune(&u.statuses),
                u.talent_rank("tj_guard_mastery"),
                (u.hp as f32 / u.stats.hp.max(1) as f32) < 0.45,
            ),
            _ => return,
        };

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
            return;
        }

        let eff_pdef = pdef * (1.0 - ignore_def_pct / 100.0).max(0.0);
        let is_crit = self.rng.gen_pct() < crit_pct as f32;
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
            * variance)
            .round()
            .max(1.0) as u32;

        let mut target_defeated = false;
        let mut target_alive_after = false;
        let mut dealt_hp = 0u32;

        if let Some(tgt) = self.units.get_mut(&unit_key(target)) {
            let res = tgt.apply_damage(total_dmg, true);
            dealt_hp = res.hp_lost;
            target_defeated = res.defeated;
            target_alive_after = tgt.alive;
            events.push(BattleEvent::DamageDealt {
                actor,
                target,
                amount: res.hp_lost,
                shield_absorbed: res.shield_absorbed,
                is_crit,
                is_magic_combo: false,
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
            if res.defeated {
                events.push(BattleEvent::UnitDefeated { unit: target });
            }
            if let Some(st_key) = apply_status {
                if status_turns > 0 {
                    apply_or_refresh_status(&mut tgt.statuses, st_key, status_turns, status_value);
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
            self.on_unit_defeated(target);
        }

        // Lifesteal from 赤霄饮灵幡 (`lifesteal_chase_buff`)
        let lifesteal_pct = self.has_lifesteal_chase(actor);
        if lifesteal_pct > 0 && dealt_hp > 0 {
            if let Some(a) = self.units.get_mut(&unit_key(actor)) {
                if a.alive {
                    let heal = ((dealt_hp as f32) * (lifesteal_pct as f32 / 100.0))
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

        if target_counter && target_alive_after && actor != target {
            self.resolve_counter_retaliation(target, actor, target_guard_rank, events);
        }
    }

    fn resolve_counter_retaliation(
        &mut self,
        defender: UnitRef,
        attacker: UnitRef,
        guard_rank: u8,
        events: &mut Vec<BattleEvent>,
    ) {
        let counter_atk = self
            .units
            .get(&unit_key(defender))
            .map(|u| u.effective_patk())
            .unwrap_or(0.0);
        let actor_def = self
            .units
            .get(&unit_key(attacker))
            .map(|u| u.effective_pdef())
            .unwrap_or(1.0);
        let bonus = 1.0 + 0.25 * guard_rank as f32;
        let counter_raw = (((counter_atk * 0.85 - actor_def * 0.45).max(counter_atk * 0.15))
            * bonus)
            .round()
            .max(1.0) as u32;
        let mut atk_defeated = false;
        if let Some(a) = self.units.get_mut(&unit_key(attacker)) {
            let res = a.apply_damage(counter_raw, true);
            atk_defeated = res.defeated;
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
            if res.defeated {
                events.push(BattleEvent::UnitDefeated { unit: attacker });
            }
        }
        if atk_defeated {
            self.on_unit_defeated(attacker);
        }
    }

    fn exec_magic_skill(
        &mut self,
        data: &GameData,
        actor: UnitRef,
        skill: &SkillSpec,
        requested_target: UnitRef,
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
            self.select_enemy_targets(actor.side, requested_target, max_targets)
        } else {
            self.resolve_alive_enemy_target(actor.side, requested_target)
                .into_iter()
                .collect()
        };
        if targets.is_empty() {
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

        for &tgt in &targets {
            self.apply_magic_hit(actor, tgt, skill, scale, false, events);
        }

        // 玄雷殿 passive 「雷火交感」 (+6%/rank chance & 50% -> 60%/70% dmg via 双雷交感)
        if skill.target == TargetScope::EnemyMulti {
            let base_combo_pct = self
                .units
                .get(&unit_key(actor))
                .and_then(|u| u.class_id)
                .and_then(|cid| data.class(cid))
                .map(|c| c.passive.magic_combo_pct)
                .unwrap_or(0.0);

            if base_combo_pct > 0.0 {
                let total_combo_pct = base_combo_pct + 6.0 * xl_combo_rank as f32;
                let combo_ratio = 0.50 + 0.10 * xl_combo_rank as f32;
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
                        self.apply_magic_hit(actor, ct, skill, scale * combo_ratio, true, events);
                    }
                }
            }
        }
    }

    pub(super) fn apply_magic_hit(
        &mut self,
        actor: UnitRef,
        target: UnitRef,
        skill: &SkillSpec,
        power_scale: f32,
        is_magic_combo: bool,
        events: &mut Vec<BattleEvent>,
    ) {
        let (matk, magic_crit_pct, xl_single_rank, xl_mana_rank) =
            match self.units.get(&unit_key(actor)) {
                Some(u) if u.alive => (
                    u.effective_matk(),
                    u.effective_magic_crit_pct(),
                    u.talent_rank("xl_single_burst"),
                    u.talent_rank("xl_mana_burn"),
                ),
                _ => return,
            };
        let (mdef, magic_red, target_sealed, target_has_shield, target_magic_immune) =
            match self.units.get(&unit_key(target)) {
                Some(u) if u.alive => (
                    u.effective_mdef(),
                    magic_dmg_reduce_pct(&u.statuses),
                    is_any_sealed(&u.statuses),
                    u.shield > 0,
                    is_magic_immune(&u.statuses),
                ),
                _ => return,
            };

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
        let is_crit = self.rng.gen_pct() < magic_crit_pct;
        let variance = 0.96 + self.rng.gen_f32() * 0.08;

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

        let total_dmg =
            (base_raw * power_scale * sealed_mult * shield_mult * crit_mult * red_mult * variance)
                .round()
                .max(1.0) as u32;

        let mut target_defeated = false;
        if let Some(tgt) = self.units.get_mut(&unit_key(target)) {
            let res = tgt.apply_damage(total_dmg, true);
            target_defeated = res.defeated;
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
            if res.defeated {
                events.push(BattleEvent::UnitDefeated { unit: target });
            }

            if tgt.alive && !is_magic_combo {
                match skill.status_effect.as_deref() {
                    Some("burn") => {
                        let burn_mult = 1.0 + 0.20 * xl_single_rank as f32;
                        let dot = (matk * 0.22 * burn_mult).round().max(80.0) as u32;
                        apply_or_refresh_status(&mut tgt.statuses, "burn", skill.status_turns, dot);
                        events.push(BattleEvent::StatusApplied {
                            actor,
                            target,
                            status_key: "burn".into(),
                            turns: skill.status_turns,
                            resisted: false,
                        });
                    }
                    Some("mdef_down") => {
                        apply_or_refresh_status(
                            &mut tgt.statuses,
                            "mdef_down",
                            skill.status_turns,
                            18,
                        );
                        events.push(BattleEvent::StatusApplied {
                            actor,
                            target,
                            status_key: "mdef_down".into(),
                            turns: skill.status_turns,
                            resisted: false,
                        });
                    }
                    Some("drain_mp_and_rage") => {
                        let drain_mult = 1.0 + 0.25 * xl_mana_rank as f32;
                        let mp_drain = ((total_dmg as f32 * 0.25 * drain_mult).round() as u32)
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
        if target_defeated {
            self.on_unit_defeated(target);
        }
    }

    fn exec_heal_skill(
        &mut self,
        actor: UnitRef,
        skill: &SkillSpec,
        requested_target: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let (matk, heal_pct, single_heal_rank, group_heal_rank) =
            match self.units.get(&unit_key(actor)) {
                Some(u) => (
                    u.effective_matk(),
                    u.stats.heal_pct,
                    u.talent_rank("js_single_heal"),
                    u.talent_rank("js_group_heal"),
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
        let shield_ratio = 0.55 + 0.10 * single_heal_rank as f32;

        for tgt in targets {
            self.apply_heal_to_ally(
                actor,
                tgt,
                matk,
                heal_pct,
                (skill.power_pct / 100.0) * route_mult,
                320.0 * route_mult,
                grant_shield,
                shield_ratio,
                events,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_heal_to_ally(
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
        if !u.alive {
            return;
        }
        let heal_mult = 1.0 + actor_heal_pct as f32 / 100.0;
        let anti_heal_mult = if is_anti_heal(&u.statuses) { 0.25 } else { 1.00 };
        let raw_heal = ((actor_matk * power_scale + base_flat) * heal_mult * anti_heal_mult)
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

    fn exec_revive_skill(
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

        let target = if requested_target.side == actor.side
            && self
                .units
                .get(&unit_key(requested_target))
                .is_some_and(|u| !u.alive)
        {
            Some(requested_target)
        } else {
            self.units
                .values()
                .find(|u| u.unit_ref.side == actor.side && !u.alive)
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
            let anti_heal_mult = if is_anti_heal(&u.statuses) { 0.50 } else { 1.00 };
            let revive_hp =
                ((matk * (skill.power_pct / 100.0) + 400.0) * heal_mult * anti_heal_mult)
                    .round()
                    .max(1.0) as u32;
            u.alive = true;
            u.hp = revive_hp.min(u.stats.hp).max(1);
            u.statuses.retain(|s| s.key != "anti_heal");
            events.push(BattleEvent::Revived {
                actor,
                target,
                hp_restored: u.hp,
            });
        }
    }

    fn exec_buff_skill(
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
        let mut max_targets = skill.max_targets.max(1) as usize;
        if skill.id == "jishi_phys_ward" {
            let ward_rank = self
                .units
                .get(&unit_key(actor))
                .map(|u| u.talent_rank("js_phys_immune_ward"))
                .unwrap_or(1);
            max_targets = if ward_rank >= 2 { 2 } else { 1 };
        }
        let targets = if status_key == "phys_immune" {
            self.select_lowest_hp_allies(actor.side, requested_target, max_targets)
        } else {
            self.select_alive_allies(actor.side, requested_target, max_targets)
        };
        for tgt in targets {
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

    fn exec_counter_stance_skill(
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

    fn exec_charge_up_skill(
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

    fn select_enemy_targets(
        &self,
        my_side: BattleSide,
        requested: UnitRef,
        max_targets: usize,
    ) -> Vec<UnitRef> {
        let enemy_side = opposite_side(my_side);
        let mut out = Vec::new();
        if let Some(primary) = self.resolve_alive_enemy_target(my_side, requested) {
            out.push(primary);
        }
        let mut others: Vec<&BattleUnit> = self
            .units
            .values()
            .filter(|u| u.unit_ref.side == enemy_side && u.alive && !out.contains(&u.unit_ref))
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
