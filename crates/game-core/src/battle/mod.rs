//! Deterministic zero-IO turn-based battle core (`5v5` / `10v10`).

pub mod artifacts;
pub mod capture;
pub mod encounter_rules;
pub mod engine;
pub mod pet_skills;
pub mod replay;
pub mod skills;
pub mod status;
pub mod summons;
pub mod talents;
pub mod unit;

pub use encounter_rules::{EncounterRule, EncounterRuntimeState};
pub use capture::{
    build_wild_pet_unit_init, compute_capture_rate_bps, resolve_effective_captures,
    CaptureToolConsumption, CapturedBattlePet,
};
pub use engine::{
    opposite_side, unit_key, BattleEngine, BattleInitState, BattlePhase, FastTurnResult,
    FastTurnSummary, OrderedAction, TurnResolutionResult, DEFAULT_MAX_TURNS,
};
pub use replay::{
    replay_and_verify, sha256, BattleRecorder, BattleReplay, BattleSummary, BattleTurnCommands,
    InMemoryReplayStore, ReplayHighlightMeta, ReplayStore, MAX_REPLAY_BYTES,
};
pub use skills::{
    compute_seal_hit_chance, unlocked_class_skills, unlocked_skills_for_build, SEAL_BASE_HIT_PCT,
    SEAL_DR_MAX_STACKS, SEAL_DR_STEP_PCT, SEAL_HIT_MAX_PCT, SEAL_HIT_MIN_PCT,
};
pub use status::{
    anti_heal_multiplier, apply_or_refresh_status, apply_revive_anti_heal, end_of_turn_dot_damage,
    ANTI_HEAL_HEAL_MULT, ANTI_HEAL_REDUCTION_PCT, REVIVE_ANTI_HEAL_TURNS, has_counter_stance, has_perception_status,
    has_status, is_anti_heal, is_any_sealed, is_confused, is_magic_immune, is_phys_immune,
    is_resting, is_seal_immune, is_sealed_all, is_sealed_artifact, is_sealed_magic,
    is_sealed_magic_and_artifact, is_sealed_medicine, is_stealthed, is_taunting,
    magic_dmg_reduce_pct, magic_dmg_taken_mult, matk_modifier_pct, mdef_modifier_pct,
    patk_modifier_pct, pdef_modifier_pct, phys_crit_bonus_pct, phys_dmg_reduce_pct,
    phys_dmg_taken_mult, speed_modifier_pct, tick_end_of_turn_statuses,
    StatusEffect,
};
pub use summons::{build_pet_battle_unit, owner_for_pet, pet_slot_for_owner, BattlePetEntry};
pub use talents::SkillBuild;
pub use unit::{BattleUnit, BattleUnitInit, DamageResolution, DEFAULT_MAX_RAGE};
