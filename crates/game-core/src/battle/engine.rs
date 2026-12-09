//! Deterministic turn-based battle core FSM & speed resolution pipeline.
//!
//! Phases per turn:
//! `CommandCollection` -> `ActionOrdering` -> `ActionExecution` -> `EndOfTurnTick` -> `VictoryCheck`
//! (transitions to `Finished { winner }` when one side is wiped, retreats, or hits `max_turns`).

use std::collections::BTreeMap;

use game_data::{ClassId, GameData};
use serde::{Deserialize, Serialize};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, GameErrorCode, TurnCommand, UnitRef,
};

use crate::battle::status::{
    end_of_turn_dot_damage, has_counter_stance, is_any_sealed, is_confused, is_phys_immune,
    is_resting, is_sealed_all, is_sealed_artifact, is_sealed_magic, is_sealed_medicine,
    phys_dmg_reduce_pct, tick_end_of_turn_statuses,
};
use crate::battle::unit::{BattleUnit, BattleUnitInit};
use crate::medicines::apply_medicine;
use crate::{CoreError, DeterministicRng};

pub const DEFAULT_MAX_TURNS: u16 = 50;

/// Canonical key for deterministic ordering in `BTreeMap` (zero HashMap randomization).
#[inline]
pub const fn unit_key(u: UnitRef) -> (u8, u8) {
    let side_ord = match u.side {
        BattleSide::TeamA => 0,
        BattleSide::TeamB => 1,
    };
    (side_ord, u.slot)
}

#[inline]
pub const fn opposite_side(side: BattleSide) -> BattleSide {
    match side {
        BattleSide::TeamA => BattleSide::TeamB,
        BattleSide::TeamB => BattleSide::TeamA,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BattlePhase {
    CommandCollection,
    ActionOrdering,
    ActionExecution,
    EndOfTurnTick,
    VictoryCheck,
    Finished { winner: Option<BattleSide> },
}

/// Complete immutable initial state required to start or deterministically replay a battle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleInitState {
    pub battle_id: u64,
    pub context: BattleContext,
    pub seed: u64,
    pub turn_deadline_secs: u16,
    pub max_turns: u16,
    pub units: Vec<BattleUnitInit>,
}

impl BattleInitState {
    pub fn new(battle_id: u64, context: BattleContext, seed: u64, units: Vec<BattleUnitInit>) -> Self {
        Self {
            battle_id,
            context,
            seed,
            turn_deadline_secs: 30,
            max_turns: DEFAULT_MAX_TURNS,
            units,
        }
    }
}

/// Speed-ordered action entry computed during `ActionOrdering`.
#[derive(Debug, Clone, PartialEq)]
pub struct OrderedAction {
    pub actor: UnitRef,
    pub command: TurnCommand,
    pub effective_speed_x1000: u64,
    pub jitter_factor: f32,
}

/// Structured output emitted after resolving a single turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnResolutionResult {
    pub turn: u16,
    pub action_order: Vec<UnitRef>,
    pub events: Vec<BattleEvent>,
    pub snapshot: BattleSnapshot,
    pub finished: bool,
    pub winner: Option<BattleSide>,
}

/// Deterministic zero-IO, zero-clock turn-based battle engine (`5v5` / `10v10`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BattleEngine {
    battle_id: u64,
    context: BattleContext,
    seed: u64,
    pub(super) turn: u16,
    turn_deadline_secs: u16,
    max_turns: u16,
    phase: BattlePhase,
    pub(super) rng: DeterministicRng,
    pub(super) units: BTreeMap<(u8, u8), BattleUnit>,
    pending_commands: BTreeMap<(u8, u8), TurnCommand>,
    retreated_side: Option<BattleSide>,
}

impl BattleEngine {
    pub fn new(init: BattleInitState, data: &GameData) -> Result<Self, CoreError> {
        let mut units = BTreeMap::new();
        let mut team_a_alive = 0usize;
        let mut team_b_alive = 0usize;

        for u_init in init.units {
            if u_init.unit_ref.slot >= 10 {
                return Err(CoreError::rejected(
                    GameErrorCode::BadRequest,
                    format!("unit slot {} exceeds 10v10 maximum (0..10)", u_init.unit_ref.slot),
                ));
            }
            let key = unit_key(u_init.unit_ref);
            if units.contains_key(&key) {
                return Err(CoreError::rejected(
                    GameErrorCode::BadRequest,
                    format!("duplicate unit_ref {:?} in BattleInitState", u_init.unit_ref),
                ));
            }
            let unit = BattleUnit::from_init(u_init, data);
            if unit.alive {
                match unit.unit_ref.side {
                    BattleSide::TeamA => team_a_alive += 1,
                    BattleSide::TeamB => team_b_alive += 1,
                }
            }
            units.insert(key, unit);
        }

        if team_a_alive == 0 || team_b_alive == 0 {
            return Err(CoreError::rejected(
                GameErrorCode::BadRequest,
                "both sides must have at least 1 alive unit to start battle",
            ));
        }

        let mut engine = Self {
            battle_id: init.battle_id,
            context: init.context,
            seed: init.seed,
            turn: 1,
            turn_deadline_secs: init.turn_deadline_secs,
            max_turns: init.max_turns.max(1),
            phase: BattlePhase::CommandCollection,
            rng: DeterministicRng::new(init.seed),
            units,
            pending_commands: BTreeMap::new(),
            retreated_side: None,
        };
        engine.auto_deploy_starter_pets(data)?;
        Ok(engine)
    }

    pub const fn battle_id(&self) -> u64 {
        self.battle_id
    }

    pub fn context(&self) -> &BattleContext {
        &self.context
    }

    pub const fn seed(&self) -> u64 {
        self.seed
    }

    pub const fn turn(&self) -> u16 {
        self.turn
    }

    pub const fn phase(&self) -> BattlePhase {
        self.phase
    }

    pub const fn is_finished(&self) -> bool {
        matches!(self.phase, BattlePhase::Finished { .. })
    }

    pub fn unit(&self, unit_ref: UnitRef) -> Option<&BattleUnit> {
        self.units.get(&unit_key(unit_ref))
    }

    pub fn unit_mut(&mut self, unit_ref: UnitRef) -> Option<&mut BattleUnit> {
        self.units.get_mut(&unit_key(unit_ref))
    }

    pub fn alive_units_on_side(&self, side: BattleSide) -> Vec<UnitRef> {
        self.units
            .values()
            .filter(|u| u.unit_ref.side == side && u.alive)
            .map(|u| u.unit_ref)
            .collect()
    }

    pub fn pending_command(&self, unit_ref: UnitRef) -> Option<&TurnCommand> {
        self.pending_commands.get(&unit_key(unit_ref))
    }

    /// Submit a turn command during `CommandCollection`.
    pub fn submit_command(
        &mut self,
        unit_ref: UnitRef,
        command: TurnCommand,
    ) -> Result<(), CoreError> {
        if self.phase != BattlePhase::CommandCollection {
            return Err(CoreError::rejected(
                GameErrorCode::BadRequest,
                format!("cannot submit command during phase {:?}", self.phase),
            ));
        }
        let unit = self.units.get(&unit_key(unit_ref)).ok_or_else(|| {
            CoreError::rejected(
                GameErrorCode::InvalidTarget,
                format!("unit {:?} not found in battle", unit_ref),
            )
        })?;
        if !unit.alive {
            return Err(CoreError::rejected(
                GameErrorCode::InvalidTarget,
                format!("defeated unit {:?} cannot submit a command", unit_ref),
            ));
        }
        self.pending_commands.insert(unit_key(unit_ref), command);
        Ok(())
    }

    /// Deterministically populate default commands for any alive unit that timed out
    /// during `CommandCollection` (support classes defend; attackers basic-attack first alive enemy).
    pub fn fill_timeout_defaults(&mut self) -> Vec<(UnitRef, TurnCommand)> {
        let mut filled = Vec::new();
        let alive_refs: Vec<(UnitRef, Option<ClassId>)> = self
            .units
            .values()
            .filter(|u| u.alive)
            .map(|u| (u.unit_ref, u.class_id))
            .collect();

        for (u_ref, class_id) in alive_refs {
            let key = unit_key(u_ref);
            if self.pending_commands.contains_key(&key) {
                continue;
            }
            let cmd = match class_id {
                Some(ClassId::Jishi | ClassId::Lingxu) => TurnCommand::Defend,
                _ => {
                    let enemy_side = opposite_side(u_ref.side);
                    match self.first_alive_on_side(enemy_side) {
                        Some(target) => TurnCommand::BasicAttack { target },
                        None => TurnCommand::Defend,
                    }
                }
            };
            self.pending_commands.insert(key, cmd.clone());
            filled.push((u_ref, cmd));
        }
        filled
    }

    /// Run the full deterministic turn pipeline:
    /// `CommandCollection` (timeout fill) -> `ActionOrdering` -> `ActionExecution`
    /// -> `EndOfTurnTick` -> `VictoryCheck`.
    pub fn resolve_turn(&mut self, data: &GameData) -> Result<TurnResolutionResult, CoreError> {
        if self.phase != BattlePhase::CommandCollection {
            return Err(CoreError::rejected(
                GameErrorCode::BadRequest,
                format!("cannot resolve turn during phase {:?}", self.phase),
            ));
        }

        let current_turn = self.turn;
        let mut events = vec![BattleEvent::TurnStarted { turn: current_turn }];

        // 1. Timeout auto-pilot fills any missing alive unit commands
        self.fill_timeout_defaults();

        // 2. ActionOrdering: mild speed jitter [0.95..=1.05] * skill_speed_factor * buff_mod
        self.phase = BattlePhase::ActionOrdering;
        let ordered = self.compute_action_order(data);
        let action_order: Vec<UnitRef> = ordered.iter().map(|a| a.actor).collect();

        // 3. ActionExecution
        self.phase = BattlePhase::ActionExecution;
        for action in ordered {
            if self.has_side_wiped_or_retreated() {
                break;
            }
            self.execute_action(data, action.actor, action.command, &mut events);
        }

        // 4. EndOfTurnTick: DoTs -> status duration decay -> reset turn flags & turn medicine count
        self.phase = BattlePhase::EndOfTurnTick;
        self.run_end_of_turn_tick(&mut events);
        events.push(BattleEvent::TurnEnded { turn: current_turn });

        // 5. VictoryCheck
        self.phase = BattlePhase::VictoryCheck;
        let outcome = self.check_victory();
        let (finished, winner) = match outcome {
            Some(win) => {
                self.phase = BattlePhase::Finished { winner: win };
                events.push(BattleEvent::BattleFinished {
                    winner: win,
                    total_turns: current_turn,
                });
                (true, win)
            }
            None => {
                self.turn = self.turn.saturating_add(1);
                // Passive natural rage growth (+5) for alive heroes on ongoing turn transitions
                for u in self.units.values_mut() {
                    if u.alive && !u.is_pet {
                        let _ = u.change_rage(5);
                    }
                }
                self.pending_commands.clear();
                self.phase = BattlePhase::CommandCollection;
                (false, None)
            }
        };

        Ok(TurnResolutionResult {
            turn: current_turn,
            action_order,
            events,
            snapshot: self.snapshot(),
            finished,
            winner,
        })
    }

    /// Export a wire-compatible `BattleSnapshot` for clients, server sync, and AI observation.
    pub fn snapshot(&self) -> BattleSnapshot {
        BattleSnapshot {
            battle_id: self.battle_id,
            context: self.context.clone(),
            turn: self.turn,
            turn_deadline_secs: self.turn_deadline_secs,
            seed: self.seed,
            units: self.units.values().map(BattleUnit::to_snapshot).collect(),
        }
    }

    fn compute_action_order(&mut self, data: &GameData) -> Vec<OrderedAction> {
        let mut list = Vec::with_capacity(self.pending_commands.len());
        let commands: Vec<((u8, u8), TurnCommand)> = self
            .pending_commands
            .iter()
            .map(|(k, v)| (*k, v.clone()))
            .collect();

        for (key, cmd) in commands {
            let Some(unit) = self.units.get(&key) else {
                continue;
            };
            if !unit.alive {
                continue;
            }
            let base_spd = unit.effective_speed();
            let factor = if unit.pending_delayed_strike.is_some() {
                data.skill("tianjian_cangfeng_strike")
                    .map(|s| s.speed_factor)
                    .unwrap_or(1.60)
            } else if let TurnCommand::UseArtifact { artifact_slot, .. } = &cmd {
                self.artifact_speed_factor(data, unit.unit_ref, *artifact_slot)
            } else if matches!(cmd, TurnCommand::UseMedicine { .. })
                && unit.has_pet_trait("swift_feed")
            {
                1.20
            } else {
                command_speed_factor(data, &cmd)
            };
            // Mild speed jitter ("乱敏") in [0.95, 1.05]
            let jitter = 0.95 + self.rng.gen_f32() * 0.10;
            let final_spd = base_spd * factor * jitter;
            let quantized = (final_spd * 1000.0).round().max(1.0) as u64;
            list.push(OrderedAction {
                actor: unit.unit_ref,
                command: cmd,
                effective_speed_x1000: quantized,
                jitter_factor: jitter,
            });
        }

        // Deterministic sort: highest effective speed first, ties broken by canonical (side, slot)
        list.sort_by(|a, b| {
            b.effective_speed_x1000
                .cmp(&a.effective_speed_x1000)
                .then_with(|| unit_key(a.actor).cmp(&unit_key(b.actor)))
        });
        list
    }

    fn execute_action(
        &mut self,
        data: &GameData,
        actor: UnitRef,
        command: TurnCommand,
        events: &mut Vec<BattleEvent>,
    ) {
        let Some(actor_unit) = self.units.get(&unit_key(actor)) else {
            return;
        };
        if !actor_unit.alive {
            return;
        }
        // A pet summoned/swapped onto the field earlier this same turn waits until next turn to act
        if actor_unit.is_pet && actor_unit.summoned_on_turn == self.turn {
            return;
        }

        // Rest turn interrupts any action deterministically
        if is_resting(&actor_unit.statuses) {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "resting".into(),
            });
            return;
        }

        // Pending 藏锋蓄势 follow-up releases automatically unless resting or double-sealed
        let queued_delayed = self
            .units
            .get(&unit_key(actor))
            .and_then(|u| u.pending_delayed_strike);
        if let Some(delayed_target) = queued_delayed {
            if let Some(u) = self.units.get(&unit_key(actor)) {
                if is_sealed_all(&u.statuses) {
                    if let Some(um) = self.units.get_mut(&unit_key(actor)) {
                        um.pending_delayed_strike = None;
                    }
                    events.push(BattleEvent::ActionSkipped {
                        actor,
                        reason: "sealed_both".into(),
                    });
                    return;
                }
            }
            self.resolve_pending_delayed_strike(data, actor, delayed_target, events);
            return;
        }

        // Chaos overrides action into a random basic attack against any alive unit
        let command = if is_confused(&actor_unit.statuses) {
            let candidates: Vec<UnitRef> = self
                .units
                .values()
                .filter(|u| u.alive && u.unit_ref != actor)
                .map(|u| u.unit_ref)
                .collect();
            if candidates.is_empty() {
                events.push(BattleEvent::ActionSkipped {
                    actor,
                    reason: "chaos_no_target".into(),
                });
                return;
            }
            let idx = self.rng.gen_index(candidates.len());
            TurnCommand::BasicAttack {
                target: candidates[idx],
            }
        } else {
            command
        };

        // Seal restrictions (granular: double seal / magic seal / artifact seal)
        if let Some(u) = self.units.get(&unit_key(actor)) {
            if is_sealed_all(&u.statuses)
                && matches!(
                    command,
                    TurnCommand::BasicAttack { .. }
                        | TurnCommand::UseSkill { .. }
                        | TurnCommand::UseArtifact { .. }
                )
            {
                events.push(BattleEvent::ActionSkipped {
                    actor,
                    reason: "sealed_both".into(),
                });
                return;
            }
            if is_sealed_magic(&u.statuses) && matches!(command, TurnCommand::UseSkill { .. }) {
                events.push(BattleEvent::ActionSkipped {
                    actor,
                    reason: "sealed_magic".into(),
                });
                return;
            }
            if is_sealed_artifact(&u.statuses) && matches!(command, TurnCommand::UseArtifact { .. })
            {
                events.push(BattleEvent::ActionSkipped {
                    actor,
                    reason: "sealed_artifact".into(),
                });
                return;
            }
        }

        match command {
            TurnCommand::Defend => {
                if let Some(u) = self.units.get_mut(&unit_key(actor)) {
                    u.defending = true;
                }
            }
            TurnCommand::Protect { ally } => {
                let valid = ally != actor
                    && ally.side == actor.side
                    && self.units.get(&unit_key(ally)).is_some_and(|u| u.alive);
                if valid {
                    if let Some(u) = self.units.get_mut(&unit_key(actor)) {
                        u.protecting = Some(ally);
                    }
                } else {
                    events.push(BattleEvent::ActionSkipped {
                        actor,
                        reason: "invalid_protect_target".into(),
                    });
                }
            }
            TurnCommand::BasicAttack { target } => {
                self.resolve_basic_attack(actor, target, events);
            }
            TurnCommand::UseMedicine { medicine_id, target } => {
                self.resolve_medicine(data, actor, target, &medicine_id, events);
            }
            TurnCommand::Retreat => {
                if self.context.is_pvp() {
                    events.push(BattleEvent::ActionSkipped {
                        actor,
                        reason: "cannot_retreat_in_pvp".into(),
                    });
                } else {
                    self.retreated_side = Some(actor.side);
                }
            }
            TurnCommand::UseSkill { skill_id, target } => {
                self.resolve_skill(data, actor, &skill_id, target, events);
            }
            TurnCommand::UseArtifact { artifact_slot, target } => {
                self.resolve_artifact(data, actor, artifact_slot, target, events);
            }
            TurnCommand::SummonPet { loadout_slot } => {
                self.resolve_summon_pet(data, actor, loadout_slot, events);
            }
        }
    }

    fn resolve_basic_attack(
        &mut self,
        actor: UnitRef,
        requested_target: UnitRef,
        events: &mut Vec<BattleEvent>,
    ) {
        let target = if self
            .units
            .get(&unit_key(requested_target))
            .is_some_and(|u| u.alive)
        {
            requested_target
        } else {
            let enemy_side = opposite_side(actor.side);
            match self.first_alive_on_side(enemy_side) {
                Some(fallback) => fallback,
                None => return,
            }
        };

        let (patk, matk, crit_pct, actor_is_pet, actor_magic_pet, actor_vampiric) =
            match self.units.get(&unit_key(actor)) {
                Some(u) => (
                    u.effective_patk(),
                    u.effective_matk(),
                    u.stats.crit_pct,
                    u.is_pet,
                    u.has_pet_trait("magic_burst"),
                    u.has_pet_trait("vampiric"),
                ),
                None => return,
            };
        let (
            pdef,
            mdef,
            defending,
            phys_red,
            target_counter,
            target_phys_immune,
            target_guard_rank,
            target_anti_crit,
            target_thorns,
        ) = match self.units.get(&unit_key(target)) {
            Some(u) => (
                u.effective_pdef(),
                u.effective_mdef(),
                u.defending,
                phys_dmg_reduce_pct(&u.statuses),
                has_counter_stance(&u.statuses),
                is_phys_immune(&u.statuses),
                u.talent_rank("tj_guard_mastery"),
                u.has_pet_trait("anti_crit"),
                u.has_pet_trait("thorns_counter"),
            ),
            None => return,
        };

        let is_crit = !target_phys_immune
            && !target_anti_crit
            && self.rng.gen_pct() < crit_pct as f32;
        let variance = 0.95 + self.rng.gen_f32() * 0.10;
        let base_raw = if actor_magic_pet {
            (matk * 1.15 - mdef * 0.55).max(matk * 0.22).max(1.0)
        } else {
            (patk * 1.15 - pdef * 0.55).max(patk * 0.18).max(1.0)
        };
        let crit_mult = if is_crit { 1.50 } else { 1.00 };
        let defend_mult = if defending && !actor_magic_pet { 0.50 } else { 1.00 };
        let red_mult = if actor_magic_pet {
            1.00
        } else {
            (1.0 - phys_red / 100.0).max(0.25)
        };
        let total_dmg = if target_phys_immune && !actor_magic_pet {
            0
        } else {
            (base_raw * crit_mult * defend_mult * red_mult * variance)
                .round()
                .max(1.0) as u32
        };

        // Check if an alive ally is protecting `target`
        let protector = self
            .units
            .values()
            .find(|u| u.alive && u.protecting == Some(target))
            .map(|u| u.unit_ref);

        let (target_dmg, protector_dmg) = if protector.is_some() {
            let p_share = (total_dmg + 1) / 2;
            (total_dmg.saturating_sub(p_share), p_share)
        } else {
            (total_dmg, 0)
        };

        // Apply protector share first if active
        if let Some(prot_ref) = protector {
            let mut prot_defeated = false;
            if let Some(prot) = self.units.get_mut(&unit_key(prot_ref)) {
                let res = prot.apply_damage(protector_dmg, true);
                prot_defeated = res.defeated;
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
                if res.defeated {
                    events.push(BattleEvent::UnitDefeated { unit: prot_ref });
                }
            }
            if prot_defeated {
                self.on_unit_defeated(prot_ref);
            }
        }

        // Apply primary target share
        let mut dealt_hp = 0u32;
        let mut target_defeated = false;
        let target_survived_and_alive = if let Some(tgt) = self.units.get_mut(&unit_key(target)) {
            let res = tgt.apply_damage(target_dmg, true);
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
            if res.defeated {
                events.push(BattleEvent::UnitDefeated { unit: target });
            }
            tgt.alive
        } else {
            false
        };
        if target_defeated {
            self.on_unit_defeated(target);
        }

        // Lifesteal from 赤霄饮灵幡 (`lifesteal_chase_buff`) or 苍渊幼螭 (`vampiric`)
        let lifesteal_pct = self
            .has_lifesteal_chase(actor)
            .saturating_add(if actor_vampiric { 20 } else { 0 });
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

        // Thorns reflection from 墨玉玄傀 (`thorns_counter`) on melee basic attack
        if target_thorns && target_survived_and_alive && !actor_magic_pet && dealt_hp > 0 && actor != target {
            let reflect = ((dealt_hp as f32) * 0.20).round().max(1.0) as u32;
            let mut atk_defeated = false;
            if let Some(a) = self.units.get_mut(&unit_key(actor)) {
                let res = a.apply_damage(reflect, false);
                atk_defeated = res.defeated;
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
            if atk_defeated {
                self.on_unit_defeated(actor);
            }
        }

        // Attacker rage gain (+8 for characters)
        if !actor_is_pet {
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

        // Counter-stance retaliation (剑心护体) if target is still alive
        if target_counter && target_survived_and_alive && actor != target {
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
            let counter_bonus = 1.0 + 0.25 * target_guard_rank as f32;
            let counter_raw =
                (((counter_atk * 0.85 - actor_def * 0.45).max(counter_atk * 0.15)) * counter_bonus)
                    .round()
                    .max(1.0) as u32;
            let mut atk_defeated = false;
            if let Some(atk_u) = self.units.get_mut(&unit_key(actor)) {
                let res = atk_u.apply_damage(counter_raw, true);
                atk_defeated = res.defeated;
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
            if atk_defeated {
                self.on_unit_defeated(actor);
            }
        }
    }

    fn resolve_medicine(
        &mut self,
        data: &GameData,
        actor: UnitRef,
        target: UnitRef,
        medicine_id: &str,
        events: &mut Vec<BattleEvent>,
    ) {
        let Some(target_unit) = self.units.get(&unit_key(target)) else {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "medicine_target_not_found".into(),
            });
            return;
        };
        if is_sealed_medicine(&target_unit.statuses) {
            events.push(BattleEvent::ActionSkipped {
                actor,
                reason: "sealed_medicine".into(),
            });
            return;
        }
        let mut med_state = target_unit.to_medicine_target();

        match apply_medicine(data, actor, &mut med_state, medicine_id, &mut self.rng) {
            Ok(outcome) => {
                if let Some(u) = self.units.get_mut(&unit_key(target)) {
                    u.sync_from_medicine_target(&med_state);
                }
                events.extend(outcome.events);
            }
            Err(err) => {
                events.push(BattleEvent::ActionSkipped {
                    actor,
                    reason: format!("medicine_rejected:{:?}", err.error_code()),
                });
            }
        }
    }

    fn run_end_of_turn_tick(&mut self, events: &mut Vec<BattleEvent>) {
        let keys: Vec<(u8, u8)> = self.units.keys().copied().collect();
        let mut defeated_units = Vec::new();
        for key in keys {
            if let Some(unit) = self.units.get_mut(&key) {
                if unit.alive {
                    let dot = end_of_turn_dot_damage(&unit.statuses);
                    if dot > 0 {
                        let res = unit.apply_damage(dot, false);
                        events.push(BattleEvent::DamageDealt {
                            actor: unit.unit_ref,
                            target: unit.unit_ref,
                            amount: res.hp_lost,
                            shield_absorbed: res.shield_absorbed,
                            is_crit: false,
                            is_magic_combo: false,
                            protected_by: None,
                        });
                        if res.survived_fatal_one_hp {
                            events.push(BattleEvent::SurvivedFatalOneHp {
                                unit: unit.unit_ref,
                            });
                        }
                        if res.defeated {
                            events.push(BattleEvent::UnitDefeated {
                                unit: unit.unit_ref,
                            });
                            defeated_units.push(unit.unit_ref);
                        }
                    }
                    let expired = tick_end_of_turn_statuses(&mut unit.statuses);
                    if expired.iter().any(|k| k == "shield") {
                        unit.shield = 0;
                    }
                    if !is_any_sealed(&unit.statuses) {
                        unit.seal_dr_stacks = unit.seal_dr_stacks.saturating_sub(1);
                    }
                }
                unit.defending = false;
                unit.protecting = None;
                unit.medicine_tracker.on_turn_end();
            }
        }
        for u_ref in defeated_units {
            self.on_unit_defeated(u_ref);
        }
    }

    pub(super) fn first_alive_on_side(&self, side: BattleSide) -> Option<UnitRef> {
        self.units
            .values()
            .find(|u| u.unit_ref.side == side && u.alive)
            .map(|u| u.unit_ref)
    }

    fn has_side_wiped_or_retreated(&self) -> bool {
        if self.retreated_side.is_some() {
            return true;
        }
        self.first_alive_on_side(BattleSide::TeamA).is_none()
            || self.first_alive_on_side(BattleSide::TeamB).is_none()
    }

    /// Returns `Some(winner_opt)` if battle has concluded, or `None` if battle continues.
    fn check_victory(&self) -> Option<Option<BattleSide>> {
        if let Some(retreated) = self.retreated_side {
            return Some(Some(opposite_side(retreated)));
        }

        let a_alive = self
            .units
            .values()
            .filter(|u| u.unit_ref.side == BattleSide::TeamA && u.alive)
            .count();
        let b_alive = self
            .units
            .values()
            .filter(|u| u.unit_ref.side == BattleSide::TeamB && u.alive)
            .count();

        match (a_alive > 0, b_alive > 0) {
            (true, false) => Some(Some(BattleSide::TeamA)),
            (false, true) => Some(Some(BattleSide::TeamB)),
            (false, false) => Some(None),
            (true, true) => {
                if self.turn >= self.max_turns {
                    // Deterministic max-turn tie-breaker: more alive units, then higher total HP
                    let a_hp: u64 = self
                        .units
                        .values()
                        .filter(|u| u.unit_ref.side == BattleSide::TeamA && u.alive)
                        .map(|u| u.hp as u64)
                        .sum();
                    let b_hp: u64 = self
                        .units
                        .values()
                        .filter(|u| u.unit_ref.side == BattleSide::TeamB && u.alive)
                        .map(|u| u.hp as u64)
                        .sum();
                    let winner = match a_alive.cmp(&b_alive).then_with(|| a_hp.cmp(&b_hp)) {
                        std::cmp::Ordering::Greater => Some(BattleSide::TeamA),
                        std::cmp::Ordering::Less => Some(BattleSide::TeamB),
                        std::cmp::Ordering::Equal => None,
                    };
                    Some(winner)
                } else {
                    None
                }
            }
        }
    }
}

fn command_speed_factor(data: &GameData, cmd: &TurnCommand) -> f32 {
    match cmd {
        TurnCommand::Protect { .. } => 1.85,
        TurnCommand::Defend => 1.80,
        TurnCommand::Retreat => 1.20,
        TurnCommand::UseMedicine { .. } => 1.10,
        TurnCommand::BasicAttack { .. } | TurnCommand::SummonPet { .. } => 1.00,
        TurnCommand::UseSkill { skill_id, .. } => data
            .skill(skill_id)
            .map(|s| s.speed_factor)
            .unwrap_or(1.00),
        TurnCommand::UseArtifact { .. } => 1.05,
    }
}
