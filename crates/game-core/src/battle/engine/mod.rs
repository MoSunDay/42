//! Deterministic 5v5 / 10v10 Turn-Based Battle Engine core state & turn pipeline.

mod basic_attack;
mod execution;
mod turn_tick;
mod types;

pub use types::*;

use std::collections::BTreeMap;

use game_data::{ClassId, GameData};
use serde::{Deserialize, Serialize};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, GameErrorCode, TurnCommand, UnitRef,
};

use crate::battle::capture::{resolve_effective_captures, CaptureToolConsumption, CapturedBattlePet};
use crate::battle::encounter_rules::{
    init_encounter_runtime, run_start_of_turn_rules, EncounterRule, EncounterRuntimeState,
};
use crate::battle::unit::BattleUnit;
use crate::rng::DeterministicRng;
use crate::CoreError;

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
    #[serde(default)]
    pub(in crate::battle) elixir_echo_used_sides: [bool; 2],
    #[serde(default)]
    pub(in crate::battle) captured_pets: Vec<CapturedBattlePet>,
    #[serde(default)]
    pub(in crate::battle) capture_tools_consumed: Vec<CaptureToolConsumption>,
    #[serde(default)]
    encounter_rules: Vec<EncounterRule>,
    #[serde(default)]
    encounter_summary: Option<String>,
    #[serde(default)]
    pub(in crate::battle) encounter_state: EncounterRuntimeState,
}

/// Pure rule: alive non-departed units AND downed revivable characters (`StayCorpse`)
/// may pre-queue a turn command so that if an ally revives them before their speed slot,
/// they immediately execute the queued action.
pub(super) fn can_unit_queue_command(unit: &BattleUnit) -> bool {
    !unit.departed
        && (unit.alive
            || (!unit.is_pet
                && unit.death_policy == shared_proto::DeathExitPolicy::StayCorpse))
}

impl BattleEngine {
    pub fn new(init: BattleInitState, data: &GameData) -> Result<Self, CoreError> {
        let mut units = BTreeMap::new();
        let mut team_a_alive = 0usize;
        let mut team_b_alive = 0usize;

        let encounter_state = init_encounter_runtime(&init.encounter_rules, &init.units);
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
            elixir_echo_used_sides: [false, false],
            captured_pets: Vec::new(),
            capture_tools_consumed: Vec::new(),
            encounter_rules: init.encounter_rules,
            encounter_summary: init.encounter_summary,
            encounter_state,
        };
        engine.sync_preplaced_pet_formation_positions();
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

    pub fn captured_pets(&self) -> &[CapturedBattlePet] {
        &self.captured_pets
    }

    pub fn effective_captured_pets(&self) -> Vec<&CapturedBattlePet> {
        let winner = match self.phase {
            BattlePhase::Finished { winner } => winner,
            _ => None,
        };
        resolve_effective_captures(&self.captured_pets, winner, self.retreated_side)
    }

    pub fn capture_tools_consumed(&self) -> &[CaptureToolConsumption] {
        &self.capture_tools_consumed
    }

    pub const fn retreated_side(&self) -> Option<BattleSide> {
        self.retreated_side
    }

    pub fn encounter_rules(&self) -> &[EncounterRule] {
        &self.encounter_rules
    }

    pub fn encounter_summary(&self) -> Option<&str> {
        self.encounter_summary.as_deref()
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
            .filter(|u| u.unit_ref.side == side && u.alive && !u.departed)
            .map(|u| u.unit_ref)
            .collect()
    }

    pub fn pending_command(&self, unit_ref: UnitRef) -> Option<&TurnCommand> {
        self.pending_commands.get(&unit_key(unit_ref))
    }

    /// Clone this engine for fair lookahead / MCTS simulation:
    /// clears all unrevealed `pending_commands` and reseeds `rng` to `sim_seed`,
    /// guaranteeing zero leakage of hidden opponent commands or future battle randomness.
    pub fn clone_for_fair_simulation(&self, sim_seed: u64) -> Self {
        let mut cloned = self.clone();
        cloned.pending_commands.clear();
        cloned.rng = DeterministicRng::new(sim_seed);
        cloned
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
        if !can_unit_queue_command(unit) {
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
        let mut events = Vec::with_capacity(64);
        let mut action_order = Vec::with_capacity(20);
        let summary = self.resolve_turn_into(data, &mut events, Some(&mut action_order))?;
        Ok(TurnResolutionResult {
            turn: summary.turn,
            action_order,
            events,
            snapshot: self.snapshot(),
            finished: summary.finished,
            winner: summary.winner,
        })
    }

    /// Fast deterministic turn resolution skipping per-turn `BattleSnapshot` & `action_order`
    /// allocations while returning the complete `BattleEvent` stream (100% bit-identical state).
    pub fn resolve_turn_fast(&mut self, data: &GameData) -> Result<FastTurnResult, CoreError> {
        let mut events = Vec::with_capacity(64);
        let summary = self.resolve_turn_into(data, &mut events, None)?;
        Ok(FastTurnResult {
            turn: summary.turn,
            finished: summary.finished,
            winner: summary.winner,
            events,
        })
    }

    /// Headless zero-snapshot turn resolution reusing a caller-owned `scratch_events` buffer
    /// (ideal for MCTS rollouts, RL vectorized environments, and high-throughput Monte Carlo).
    pub fn resolve_turn_headless(
        &mut self,
        data: &GameData,
        scratch_events: &mut Vec<BattleEvent>,
    ) -> Result<FastTurnSummary, CoreError> {
        scratch_events.clear();
        self.resolve_turn_into(data, scratch_events, None)
    }

    /// Single canonical deterministic turn pipeline shared by `resolve_turn`, `resolve_turn_fast`,
    /// and `resolve_turn_headless` (guarantees 100% bit-identical RNG and end-state parity).
    fn resolve_turn_into(
        &mut self,
        data: &GameData,
        events: &mut Vec<BattleEvent>,
        action_order_out: Option<&mut Vec<UnitRef>>,
    ) -> Result<FastTurnSummary, CoreError> {
        if self.phase != BattlePhase::CommandCollection {
            return Err(CoreError::rejected(
                GameErrorCode::BadRequest,
                format!("cannot resolve turn during phase {:?}", self.phase),
            ));
        }

        let current_turn = self.turn;
        events.push(BattleEvent::TurnStarted { turn: current_turn });
        run_start_of_turn_rules(self, data, events);

        // 1. Timeout auto-pilot fills any missing alive unit commands (skip alloc if all submitted)
        let missing_any = self
            .units
            .iter()
            .any(|(k, u)| u.alive && !self.pending_commands.contains_key(k));
        if missing_any {
            self.fill_timeout_defaults();
        }

        // 2. ActionOrdering: mild speed jitter [0.95..=1.05] * skill_speed_factor * buff_mod
        self.phase = BattlePhase::ActionOrdering;
        let ordered = self.compute_action_order(data);
        if let Some(out) = action_order_out {
            out.extend(ordered.iter().map(|a| a.actor));
        }

        // 3. ActionExecution
        self.phase = BattlePhase::ActionExecution;
        for action in ordered {
            if self.has_side_wiped_or_retreated() {
                break;
            }
            self.execute_action(data, action.actor, action.command, events);
        }

        // 4. EndOfTurnTick: DoTs -> status duration decay -> reset turn flags & turn medicine count
        self.phase = BattlePhase::EndOfTurnTick;
        self.run_end_of_turn_tick(data, events);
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

        Ok(FastTurnSummary {
            turn: current_turn,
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
            units: self
                .units
                .values()
                .filter(|u| !u.departed)
                .map(BattleUnit::to_snapshot)
                .collect(),
            encounter_summary: self.encounter_summary.clone(),
        }
    }

}
