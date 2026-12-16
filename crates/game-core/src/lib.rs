//! Deterministic zero-IO core domain engine for 《仙盟斩道》 (`wasm32` compatible).

pub mod artifacts;
pub mod battle;
pub mod enlightenment;
pub mod equipment;
pub mod equipment_lifecycle;
pub mod error;
pub mod forge_sacrifice;
pub mod formation;
pub mod gems;
pub mod items;
pub mod medicines;
pub mod npc_equipment;
pub mod npc_bond_assembly;
pub mod npc_tier_assembly;
pub mod pet_burn;
pub mod pet_fusion;
pub mod pet_growth;
pub mod pet_rating;
pub mod pet_wild_gen;
pub mod pets;
pub mod potential_settlement;
pub mod rng;
pub mod solo_helpers;
pub mod stats;

pub use artifacts::{ArtifactInstance, ArtifactLoadout, MAX_ARTIFACT_SLOTS};
pub use battle::{
    anti_heal_multiplier, apply_revive_anti_heal, build_pet_battle_unit,
    ANTI_HEAL_HEAL_MULT, ANTI_HEAL_REDUCTION_PCT, REVIVE_ANTI_HEAL_TURNS, build_wild_pet_unit_init, compute_capture_rate_bps,
    resolve_effective_captures, CaptureToolConsumption, CapturedBattlePet, compute_seal_hit_chance, owner_for_pet, pet_slot_for_owner,
    replay_and_verify, sha256, unlocked_class_skills, unlocked_skills_for_build, BattleEngine,
    BattleInitState, EncounterRule, EncounterRuntimeState, BattlePetEntry, BattlePhase, BattleRecorder, BattleReplay, BattleSummary,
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
    equip_item, generate_equipment, generate_equipment_weighted,
    generate_equipment_with_appearance, EquipmentInstance, GradeWeights, PotentialState,
};
pub use equipment_lifecycle::{
    burn_equipment, craft_unidentified_equipment, craft_unidentified_equipment_with_floor,
    identify_equipment, identify_equipment_with_grade, renew_equipment_burn_with_elixir,
    settle_world_guild_war_burn, EquipmentBurnOutcome, EquipmentBurnSettlementOutcome,
    MaterialInventory,
};
pub use forge_sacrifice::{
    apply_grade_floor, apply_grade_floor_to_weights, apply_sacrifice_to_pool,
    compute_guaranteed_min_grade, compute_raw_sacrifice_value, compute_sacrifice_value,
    empty_forge_sacrifice_pool, forge_sacrifice_to_snapshot, has_active_sacrifice,
    is_equipment_snapshot_sacrifice_eligible, is_sacrifice_pool_full,
    next_sacrifice_threshold_hint, sacrifice_value_for_grade, validate_equipment_for_sacrifice,
    ForgeSacrificePool, FORGE_SACRIFICE_BING_THRESHOLD, FORGE_SACRIFICE_BING_VALUE,
    FORGE_SACRIFICE_JIA_THRESHOLD, FORGE_SACRIFICE_JIA_VALUE, FORGE_SACRIFICE_YI_THRESHOLD,
    FORGE_SACRIFICE_YI_VALUE,
};
pub use error::CoreError;
pub use formation::{
    apply_party_effect_to_stats, apply_preset_positions, default_formation_slots,
    is_valid_formation_pos, move_or_swap_formation_pos, next_available_formation_pos,
    resolve_formation_world_coords, resolve_party_effect_modifiers, resolve_pet_follow_pos,
    validate_formation_positions, FormationSlotConfig, PartyEffectModifiers,
    BASE_FRONT_ROW_OFFSET, FORMATION_GRID_COLS, FORMATION_GRID_ROWS, MAX_PARTY_SIZE,
};
pub use gems::{
    activate_potential, assert_gem_tradable, is_gem_tradable, socket_gem, strip_gem, GemInventory,
};
pub use items::{
    check_usable_in_context, compute_bag_sort_key, compute_salvage_dust_yield,
    default_bound_on_grant, evaluate_tradable, plan_bound_first_consume, plan_stack_merge,
    resolve_canonical_item_id, resolve_legacy_stack_key, split_stack, BagSortKey, ConsumeSplitPlan,
    ItemRuleError, StackMergePlan, TradeCheckInput,
};
pub use npc_equipment::{
    apply_npc_equipment_bonus, generate_npc_random_equipment, NpcRandomLoadout, NPC_EQUIP_SLOTS,
};
pub use npc_bond_assembly::{
    assemble_humanized_npc_fixed_pet, assemble_humanized_npc_unit, fixed_equipped_appearances,
    fixed_hero_appearance, preferred_artifacts_for_sect,
};
pub use npc_tier_assembly::{
    assemble_tiered_npc_artifacts, assemble_tiered_npc_pet, assemble_tiered_npc_stats,
    assemble_tiered_npc_stats_with_stage_offset, assemble_tiered_npc_unit, TieredNpcGearAssembly,
};
pub use medicines::{
    apply_medicine, apply_medicine_from_inventory, assert_medicine_tradable,
    effective_scaled_value, effectiveness_multiplier, is_debuff_status, is_medicine_tradable,
    is_seal_status, reduction_pct_for_turn_use, BattleMedicineTracker, MedicineInventory,
    MedicineOutcome, MedicineTargetState,
};
pub use pet_burn::{
    ignite_pet_burn, settle_world_guild_war_burned_pets, OwnedPetBurnRecord, PetBurnAuditEntry,
    PetBurnIgniteOutcome, PetBurnSettlementOutcome, PetStorageLocation,
};
pub use pet_fusion::{
    fuse_pets, preview_fusion, PetFusionOutcome, PetFusionPreview, PetLineage,
    FUSION_DOUBLE_JIA_MIN_APTITUDE, FUSION_MAIN_ARCHETYPE_CHANCE_PCT, FUSION_MIN_SKILLS,
    FUSION_SILVER_COST, FUSION_SPECIAL_INHERIT_PCT,
};
pub use pet_growth::{
    apply_skill_upgrade_pill, learn_low_pet_book, list_upgradable_low_skills, PetBookLearnOutcome,
    PetSkillUpgradeOutcome,
};
pub use pet_wild_gen::{
    roll_guaranteed_bing_plus_pet, roll_hidden_encounter_wild_pet_count,
    roll_pet_realm_hidden_step_trigger, roll_weighted_index, roll_wild_random_pet,
};
pub use pet_rating::{
    apply_pet_passive_skills_and_burn, evaluate_pet_rating, migrate_legacy_traits_to_skills,
    normalize_and_dedup_skills, validate_pet_skill_slots, MAX_PET_SKILLS, MAX_PET_SPECIAL_SKILLS,
};
pub use pets::{
    build_rated_pet, generate_pet, generate_pet_weighted, release_pet_for_pills, wash_pet_aptitude,
    PetInstance, PetLoadout, MAX_PET_LOADOUT_SLOTS,
};
pub use potential_settlement::{
    apply_spirit_anchor_jade, ItemLocation, OwnedEquipmentRecord, SettlementAction,
    SettlementAuditEntry, WarSettlementEngine, WarSettlementOutcome,
};
pub use rng::DeterministicRng;
pub use solo_helpers::{
    build_solo_matched_helpers, infer_player_matched_grade, plan_solo_helper_classes,
    scale_helper_stats_to_player,
};
pub use stats::{
    add_stat, compute_character_base_stats, compute_character_stats, compute_pet_stats,
    compute_pet_stats_full, compute_wanderer_base_stats, compute_wanderer_stats,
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
        0..=2 => 1.00,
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
