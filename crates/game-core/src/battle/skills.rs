//! Complete 4-class 24 active skills + 4 passives battle resolution (zero skill points:
//! selecting a class unlocks all 6 active skills + 1 passive immediately).

use game_data::{ClassId, GameData, SkillKind, SkillSpec, TargetScope};
use shared_proto::{BattleEvent, BattleSide, UnitRef};

use crate::battle::engine::{opposite_side, unit_key, BattleEngine};
use crate::battle::status::{
    apply_or_refresh_status, has_counter_stance, is_anti_heal, is_any_sealed, is_seal_immune,
    magic_dmg_reduce_pct, phys_dmg_reduce_pct,
};
use crate::battle::unit::BattleUnit;
use crate::medicines::{is_debuff_status, is_seal_status};
use crate::CoreError;

pub const SEAL_HIT_MIN_PCT: f32 = 15.0;
pub const SEAL_HIT_MAX_PCT: f32 = 85.0;
pub const SEAL_BASE_HIT_PCT: f32 = 65.0;
pub const SEAL_DR_STEP_PCT: f32 = 18.0;
pub const SEAL_DR_MAX_STACKS: u8 = 3;

/// Return all 6 active skill IDs immediately unlocked for `class_id` (zero skill points).
pub fn unlocked_class_skills(data: &GameData, class_id: ClassId) -> Result<Vec<String>, CoreError> {
    let cls = data
        .class(class_id)
        .ok_or(CoreError::UnknownClass(class_id))?;
    Ok(cls.skills.iter().map(|s| s.id.clone()).collect())
}

/// Deterministic seal hit probability (%) incorporating:
/// - `actor.stats.seal_hit_pct`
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
        self.apply_physical_hit(
            data,
            actor,
            target,
            skill.power_pct / 100.0,
            skill.ignore_def_pct,
            None,
            0,
            events,
        );
    }

    /// Resolve any of the 24 active class skills with full MP deduction & passive triggers.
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

        // Apply post-cast rest penalty (lasts through NEXT turn: stored as status_turns + 1
        // because current turn's EndOfTurnTick will decrement it by 1).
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

        let chance = match (
            self.units.get(&unit_key(actor)),
            self.units.get(&unit_key(target)),
        ) {
            (Some(a), Some(t)) => compute_seal_hit_chance(data, self.turn, a, t),
            _ => 0.0,
        };
        let hit = chance > 0.0 && self.rng.gen_pct() < chance;
        if hit {
            if let Some(t) = self.units.get_mut(&unit_key(target)) {
                apply_or_refresh_status(&mut t.statuses, status_key.clone(), skill.status_turns, 0);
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
        let val = if status_key == "def_down_major" { 25 } else { 15 };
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
        let (actor_matk, actor_heal_pct) = self
            .units
            .get(&unit_key(actor))
            .map(|u| (u.effective_matk(), u.stats.heal_pct))
            .unwrap_or((0.0, 0));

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
                    // +1 so target keeps 1 full opponent cycle of seal immunity after EndOfTurnTick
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
            // 青莲净世 micro-heal
            if skill.power_pct > 0.0 {
                self.apply_heal_to_ally(
                    actor,
                    tgt,
                    actor_matk,
                    actor_heal_pct,
                    skill.power_pct / 100.0,
                    160.0,
                    false,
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
        let bonus_status = match skill.status_effect.as_deref() {
            Some("anti_heal") => Some(("anti_heal", skill.status_turns)),
            _ => None,
        };

        if skill.target == TargetScope::EnemyMulti {
            let targets =
                self.select_enemy_targets(actor.side, requested_target, skill.max_targets as usize);
            let scale = skill.power_pct / 100.0;
            for tgt in targets {
                self.apply_physical_hit(
                    data,
                    actor,
                    tgt,
                    scale,
                    skill.ignore_def_pct,
                    bonus_status.map(|(k, _)| k),
                    bonus_status.map(|(_, t)| t).unwrap_or(0),
                    events,
                );
            }
            return;
        }

        let Some(target) = self.resolve_alive_enemy_target(actor.side, requested_target) else {
            return;
        };

        let hits = skill.hits.max(1);
        if hits == 3 && skill.id == "tianjian_triple_slash" {
            // 剑气三叠: 3 escalating strikes (70% / 80% / 90% of total power_pct / 2.40 => escalating!)
            let total = skill.power_pct / 100.0;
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
                    skill.ignore_def_pct,
                    None,
                    0,
                    events,
                );
            }
        } else {
            let per_hit = (skill.power_pct / 100.0) / hits as f32;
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
                    skill.ignore_def_pct,
                    bonus_status.map(|(k, _)| k),
                    bonus_status.map(|(_, t)| t).unwrap_or(0),
                    events,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_physical_hit(
        &mut self,
        data: &GameData,
        actor: UnitRef,
        target: UnitRef,
        power_scale: f32,
        ignore_def_pct: f32,
        apply_status: Option<&str>,
        status_turns: u8,
        events: &mut Vec<BattleEvent>,
    ) {
        let (patk, crit_pct, actor_class) = match self.units.get(&unit_key(actor)) {
            Some(u) if u.alive => (u.effective_patk(), u.stats.crit_pct, u.class_id),
            _ => return,
        };
        let (pdef, defending, phys_red, target_counter) = match self.units.get(&unit_key(target)) {
            Some(u) if u.alive => (
                u.effective_pdef(),
                u.defending,
                phys_dmg_reduce_pct(&u.statuses),
                has_counter_stance(&u.statuses),
            ),
            _ => return,
        };

        let eff_pdef = pdef * (1.0 - ignore_def_pct / 100.0).max(0.0);
        let is_crit = self.rng.gen_pct() < crit_pct as f32;
        let variance = 0.96 + self.rng.gen_f32() * 0.08;
        let base_raw = (patk * 1.15 - eff_pdef * 0.55).max(patk * 0.22).max(1.0);
        let crit_mult = if is_crit { 1.50 } else { 1.00 };
        let defend_mult = if defending { 0.50 } else { 1.00 };
        let red_mult = (1.0 - phys_red / 100.0).max(0.25);
        let total_dmg = (base_raw * power_scale * crit_mult * defend_mult * red_mult * variance)
            .round()
            .max(1.0) as u32;

        let mut target_defeated = false;
        let mut target_alive_after = false;

        if let Some(tgt) = self.units.get_mut(&unit_key(target)) {
            let res = tgt.apply_damage(total_dmg, true);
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
            // Apply secondary status (e.g. anti_heal even on corpse so revive interaction works!)
            if let Some(st_key) = apply_status {
                if status_turns > 0 {
                    apply_or_refresh_status(&mut tgt.statuses, st_key, status_turns, 0);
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

        // 天剑阁 passive 「剑意凌霄」: knocking down a target restores +20 rage!
        if target_defeated && actor_class == Some(ClassId::Tianjian) {
            let _ = data;
            if let Some(a) = self.units.get_mut(&unit_key(actor)) {
                if a.alive {
                    let delta = a.change_rage(20);
                    if delta != 0 {
                        events.push(BattleEvent::RageChanged {
                            target: actor,
                            delta,
                        });
                    }
                }
            }
        }

        // Counter-stance retaliation (剑心护体)
        if target_counter && target_alive_after && actor != target {
            let counter_atk = self
                .units
                .get(&unit_key(target))
                .map(|u| u.effective_patk())
                .unwrap_or(0.0);
            let actor_def = self
                .units
                .get(&unit_key(actor))
                .map(|u| u.effective_pdef())
                .unwrap_or(1.0);
            let counter_raw = ((counter_atk * 0.85 - actor_def * 0.45).max(counter_atk * 0.15))
                .round()
                .max(1.0) as u32;
            if let Some(a) = self.units.get_mut(&unit_key(actor)) {
                let res = a.apply_damage(counter_raw, true);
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
                if res.defeated {
                    events.push(BattleEvent::UnitDefeated { unit: actor });
                }
            }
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
        let targets = if skill.target == TargetScope::EnemyMulti {
            self.select_enemy_targets(actor.side, requested_target, skill.max_targets as usize)
        } else {
            self.resolve_alive_enemy_target(actor.side, requested_target)
                .into_iter()
                .collect()
        };
        if targets.is_empty() {
            return;
        }

        let primary = targets[0];
        let scale = skill.power_pct / 100.0;

        for &tgt in &targets {
            self.apply_magic_hit(actor, tgt, skill, scale, false, events);
        }

        // 玄雷殿 passive 「雷火交感」: multi-target magic has 15% chance to trigger a 50% combo hit on primary!
        if skill.target == TargetScope::EnemyMulti {
            let combo_pct = self
                .units
                .get(&unit_key(actor))
                .and_then(|u| u.class_id)
                .and_then(|cid| data.class(cid))
                .map(|c| c.passive.magic_combo_pct)
                .unwrap_or(0.0);

            if combo_pct > 0.0 && self.rng.gen_pct() < combo_pct {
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
                    self.apply_magic_hit(actor, ct, skill, scale * 0.50, true, events);
                }
            }
        }
    }

    fn apply_magic_hit(
        &mut self,
        actor: UnitRef,
        target: UnitRef,
        skill: &SkillSpec,
        power_scale: f32,
        is_magic_combo: bool,
        events: &mut Vec<BattleEvent>,
    ) {
        let (matk, magic_crit_pct) = match self.units.get(&unit_key(actor)) {
            Some(u) if u.alive => (u.effective_matk(), u.effective_magic_crit_pct()),
            _ => return,
        };
        let (mdef, magic_red, target_sealed, target_has_shield) =
            match self.units.get(&unit_key(target)) {
                Some(u) if u.alive => (
                    u.effective_mdef(),
                    magic_dmg_reduce_pct(&u.statuses),
                    is_any_sealed(&u.statuses),
                    u.shield > 0,
                ),
                _ => return,
            };

        let eff_mdef = mdef * (1.0 - skill.ignore_def_pct / 100.0).max(0.0);
        let is_crit = self.rng.gen_pct() < magic_crit_pct;
        let variance = 0.96 + self.rng.gen_f32() * 0.08;

        // 太乙惊雷 includes fixed hybrid floor + bonus vs sealed targets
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

        if let Some(tgt) = self.units.get_mut(&unit_key(target)) {
            let res = tgt.apply_damage(total_dmg, true);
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
                        let dot = (matk * 0.22).round().max(80.0) as u32;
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
                        let mp_drain = ((total_dmg as f32 * 0.25).round() as u32).clamp(60, 260);
                        let actual_mp = tgt.mp.min(mp_drain);
                        tgt.mp = tgt.mp.saturating_sub(actual_mp);
                        if actual_mp > 0 {
                            events.push(BattleEvent::MpChanged {
                                target,
                                delta: -(actual_mp as i32),
                            });
                        }
                        if !tgt.is_pet {
                            let rage_delta = tgt.change_rage(-15);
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

    fn exec_heal_skill(
        &mut self,
        actor: UnitRef,
        skill: &SkillSpec,
        requested_target: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let (matk, heal_pct) = match self.units.get(&unit_key(actor)) {
            Some(u) => (u.effective_matk(), u.stats.heal_pct),
            None => return,
        };
        let targets = match skill.target {
            TargetScope::AllySingle => self
                .resolve_alive_ally_target(actor.side, requested_target)
                .into_iter()
                .collect::<Vec<_>>(),
            TargetScope::AllyMulti => self.select_lowest_hp_allies(
                actor.side,
                requested_target,
                skill.max_targets as usize,
            ),
            _ => Vec::new(),
        };

        let grant_shield = skill.status_effect.as_deref() == Some("shield");
        for tgt in targets {
            self.apply_heal_to_ally(
                actor,
                tgt,
                matk,
                heal_pct,
                skill.power_pct / 100.0,
                320.0,
                grant_shield,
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
            // 圣手护心: grant shield equal to 55% of un-wounded base heal
            let shield_amt = ((actor_matk * power_scale + base_flat) * heal_mult * 0.55)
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
        let (matk, heal_pct) = match self.units.get(&unit_key(actor)) {
            Some(u) => (u.effective_matk(), u.stats.heal_pct),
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
            let heal_mult = 1.0 + heal_pct as f32 / 100.0;
            // Heavy-wound corpse penalty: anti_heal cuts revive HP in half and clears upon revival
            let anti_heal_mult = if is_anti_heal(&u.statuses) { 0.50 } else { 1.00 };
            let revive_hp = ((matk * (skill.power_pct / 100.0) + 400.0) * heal_mult * anti_heal_mult)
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
        let targets = self.select_alive_allies(
            actor.side,
            requested_target,
            skill.max_targets.max(1) as usize,
        );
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
        if let Some(u) = self.units.get_mut(&unit_key(actor)) {
            apply_or_refresh_status(&mut u.statuses, "counter_stance", turns, 25);
        }
        events.push(BattleEvent::StatusApplied {
            actor,
            target: actor,
            status_key: "counter_stance".into(),
            turns,
            resisted: false,
        });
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
        // Self charge-ups persist for `status_turns` FUTURE turns -> store `status_turns + 1`
        let stored_turns = skill.status_turns.max(1).saturating_add(1);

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

    fn resolve_alive_enemy_target(&self, my_side: BattleSide, requested: UnitRef) -> Option<UnitRef> {
        let enemy_side = opposite_side(my_side);
        if requested.side == enemy_side
            && self.units.get(&unit_key(requested)).is_some_and(|u| u.alive)
        {
            Some(requested)
        } else {
            self.first_alive_on_side(enemy_side)
        }
    }

    fn resolve_alive_ally_target(&self, my_side: BattleSide, requested: UnitRef) -> Option<UnitRef> {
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
        // Deterministic secondary selection: fastest enemies first, slot tie-breaker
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
