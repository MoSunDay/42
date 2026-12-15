//! Pure value types, turn-result records & side/slot key helpers for `BattleEngine`.

use serde::{Deserialize, Serialize};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, TurnCommand, UnitRef,
};

use crate::battle::encounter_rules::EncounterRule;
use crate::battle::unit::BattleUnitInit;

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
    #[serde(default)]
    pub encounter_rules: Vec<EncounterRule>,
    #[serde(default)]
    pub encounter_summary: Option<String>,
}

impl BattleInitState {
    pub fn new(battle_id: u64, context: BattleContext, seed: u64, units: Vec<BattleUnitInit>) -> Self {
        Self {
            battle_id,
            context,
            seed,
            turn_deadline_secs: 99,
            max_turns: DEFAULT_MAX_TURNS,
            units,
            encounter_rules: Vec::new(),
            encounter_summary: None,
        }
    }

    pub fn with_encounter_rules(mut self, rules: Vec<EncounterRule>) -> Self {
        self.encounter_rules = rules;
        self
    }

    pub fn with_encounter_summary(mut self, summary: impl Into<String>) -> Self {
        self.encounter_summary = Some(summary.into());
        self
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

/// Lightweight turn summary emitted by zero-snapshot headless/MCTS resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FastTurnSummary {
    pub turn: u16,
    pub finished: bool,
    pub winner: Option<BattleSide>,
}

/// Event-preserving fast turn result without per-turn `BattleSnapshot` allocation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FastTurnResult {
    pub turn: u16,
    pub finished: bool,
    pub winner: Option<BattleSide>,
    pub events: Vec<BattleEvent>,
}

