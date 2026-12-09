//! Deterministic zero-IO turn-based battle core (`5v5` / `10v10`).

pub mod engine;
pub mod status;
pub mod unit;

pub use engine::{
    opposite_side, unit_key, BattleEngine, BattleInitState, BattlePhase, OrderedAction,
    TurnResolutionResult, DEFAULT_MAX_TURNS,
};
pub use status::{
    apply_or_refresh_status, end_of_turn_dot_damage, has_counter_stance, has_status, is_anti_heal,
    is_confused, is_resting, is_seal_immune, is_sealed_all, is_sealed_magic_and_artifact,
    magic_dmg_reduce_pct, matk_modifier_pct, mdef_modifier_pct, patk_modifier_pct,
    pdef_modifier_pct, phys_dmg_reduce_pct, speed_modifier_pct, tick_end_of_turn_statuses,
    StatusEffect,
};
pub use unit::{BattleUnit, BattleUnitInit, DamageResolution, DEFAULT_MAX_RAGE};
