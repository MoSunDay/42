//! Deterministic zero-IO core domain engine for 《仙盟问道》 (`wasm32` compatible).

pub mod artifacts;
pub mod battle;
pub mod enlightenment;
pub mod equipment;
pub mod error;
pub mod gems;
pub mod medicines;
pub mod pets;
pub mod potential_settlement;
pub mod rng;
pub mod stats;

pub use artifacts::{ArtifactInstance, ArtifactLoadout, MAX_ARTIFACT_SLOTS};
pub use battle::{
    build_pet_battle_unit, compute_seal_hit_chance, owner_for_pet, pet_slot_for_owner,
    replay_and_verify, sha256, unlocked_class_skills, unlocked_skills_for_build, BattleEngine,
    BattleInitState, BattlePetEntry, BattlePhase, BattleRecorder, BattleReplay, BattleSummary,
    BattleTurnCommands, BattleUnit, BattleUnitInit, InMemoryReplayStore, ReplayHighlightMeta,
    ReplayStore, SkillBuild, StatusEffect, TurnResolutionResult, MAX_REPLAY_BYTES,
    SEAL_HIT_MAX_PCT, SEAL_HIT_MIN_PCT,
};

pub use enlightenment::{
    assert_enlightenment_stone_tradable, compute_active_resonances, resolve_enlightenment_preview,
    roll_enlightenment_preview, ActiveResonance, EnlightenmentStoneInventory,
    PendingEnlightenmentRoll,
};

pub use equipment::{
    equip_item, generate_equipment, generate_equipment_weighted, EquipmentInstance, GradeWeights,
    PotentialState,
};
pub use error::CoreError;
pub use gems::{
    activate_potential, assert_gem_tradable, is_gem_tradable, socket_gem, strip_gem, GemInventory,
};
pub use medicines::{
    apply_medicine, apply_medicine_from_inventory, assert_medicine_tradable,
    effective_scaled_value, effectiveness_multiplier, is_debuff_status, is_medicine_tradable,
    is_seal_status, reduction_pct_for_turn_use, BattleMedicineTracker, MedicineInventory,
    MedicineOutcome, MedicineTargetState,
};
pub use pets::{
    generate_pet, generate_pet_weighted, release_pet_for_pills, wash_pet_aptitude, PetInstance,
    PetLoadout, MAX_PET_LOADOUT_SLOTS,
};
pub use potential_settlement::{
    apply_spirit_anchor_jade, ItemLocation, OwnedEquipmentRecord, SettlementAction,
    SettlementAuditEntry, WarSettlementEngine, WarSettlementOutcome,
};
pub use rng::DeterministicRng;
pub use stats::{
    add_stat, compute_character_base_stats, compute_character_stats, compute_pet_stats,
    potential_bonus_pct, CharAptitude,
};

pub const CHARACTER_BASE_APTITUDE: u16 = 100;
pub const MAX_SAFE_GEM_LEVEL: u8 = 6;
pub const MAX_EQUIPPED_ARTIFACTS: usize = 10;
pub const MAX_BATTLE_SUMMONS: u8 = 5;
pub const MAX_BATTLE_MEDICINES: u8 = 10;

/// Step-decay medicine effectiveness multiplier for the N-th medicine taken in the same turn (1-indexed).
pub fn same_turn_medicine_multiplier(turn_count_1_based: u8) -> f32 {
    match turn_count_1_based {
        0 | 1 | 2 => 1.00,
        3 => 0.75,
        4 => 0.50,
        5 => 0.25,
        _ => 0.00,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn medicine_step_decay_matches_spec() {
        assert_eq!(same_turn_medicine_multiplier(1), 1.00);
        assert_eq!(same_turn_medicine_multiplier(2), 1.00);
        assert_eq!(same_turn_medicine_multiplier(3), 0.75);
        assert_eq!(same_turn_medicine_multiplier(4), 0.50);
        assert_eq!(same_turn_medicine_multiplier(5), 0.25);
        assert_eq!(same_turn_medicine_multiplier(6), 0.00);
    }
}
