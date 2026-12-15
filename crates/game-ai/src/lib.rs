//! Deterministic Utility AI, Team Blackboard, 1-Ply Lethal Estimator, and Artifact Budget Policy
//! for auto-combat and high-challenge NPCs (`wasm32-unknown-unknown` compatible).

pub mod blackboard;
pub mod boss_script;
pub mod budget;
pub mod canary;
pub mod class_ai;
pub mod features;
pub mod item_selector;
pub mod lethal;
#[cfg(feature = "dynareason-policy")]
pub mod dynareason;
#[cfg(feature = "neural-runtime")]
pub mod neural;
pub mod npc_smart;
pub mod party_tactics;
pub mod pet_realm_capture_policy;
pub mod pet_realm_guardian_ai;
pub mod pet_realm_guardians;
pub mod pet_tactics;
pub mod policy;
pub mod utility;
pub mod weights;

pub use blackboard::{ActionIntent, TeamBlackboard};
pub use boss_script::{
    build_convoy_escort_core_unit, build_convoy_raider_encounter_with_star,
    build_dao_sparring_encounter_with_star, build_dao_sparring_squad_with_star,
    build_five_peaks_encounter, build_five_peaks_encounter_with_star,
    build_pet_realm_guardian_squad_with_star, build_taixu_encounter_with_star,
    build_taixu_labyrinth_encounter_with_star, build_tower_floor_encounter_with_star,
    build_tower_guardian_encounter, build_tower_guardian_encounter_with_star,
    decide_convoy_raider_turn, five_peaks_stage_summary, pick_sparring_trial_kind,
    tower_floor_affix, BossActionDirective, BossRule, BossScript, BossScriptRuntime,
    BossTargetPolicy, BossTrigger, TOWER_GUARDIAN_FLOORS,
};
pub use budget::{ArtifactBudgetPolicy, CombatProfile, NpcAiTier};
pub use canary::{
    CanaryDifficultyParams, CanaryTelemetrySnapshot, CanaryTurnDecision, GameModeCanaryKind,
    SmartNpcCanaryConfig, SmartNpcCanaryRouter,
};
pub use class_ai::StrategyConfig;
pub use features::{BattleFeatures, SideSummary, UnitFeature};
pub use item_selector::{
    canonical_medicine_item, is_cleanse_medicine, is_revive_medicine, select_battle_medicine_id,
    select_medicine_item,
};
pub use lethal::{LethalEstimate, LethalEstimator};
pub use npc_smart::{
    build_hexagram_encounter_with_star, build_hexagram_sovereign_squad,
    build_hexagram_sovereign_squad_with_star, build_star_mansion_encounter_with_star,
    build_star_mansion_squad, build_star_mansion_squad_with_star, strip_wraith_from_npc_pets, decide_hexagram_sovereign_turn,
    decide_hexagram_sovereign_turn_with_star, decide_star_mansion_turn,
    decide_star_mansion_turn_with_star, HexagramEncounterKind, PlayerTelemetryTracker,
    StarMansionFormation,
};
pub use party_tactics::{
    apply_party_formation_to_squad, party_effect_focus_multiplier, party_effect_seal_bonus,
    recommended_npc_squad_formation, shape_candidate_for_party_effects,
};
pub use pet_realm_capture_policy::{
    apply_pet_realm_capture_policy, decide_player_pet_realm_turn, select_optimal_capture_tool,
    CaptureToolInventory, PetRealmCapturePolicyConfig,
};
pub use pet_realm_guardian_ai::{decide_pet_realm_guardian_turn, PetRealmCaptureTelemetry};
pub use pet_realm_guardians::{
    build_pet_realm_hourly_team_b, guardian_scaling_for_party, PetRealmGuardianFormation,
    PetRealmHourlyEncounterSpec,
};
pub use pet_tactics::{evaluate_pet_v2_active_skills, pet_counter_targeting_bonus};
pub use policy::{
    estimate_board_value, evaluate_board_score, ActionProb, BattlePolicy, BossScriptPolicy,
    DecisionBudget, DifficultyNpcPolicy, DifficultyProfile, DifficultyTier, FallbackGuardedPolicy,
    HexagramSovereignPolicy, PartialBattleView, PolicyFailure, StarMansionPolicy,
    TeamPolicyOutput, UnitPolicyDecision, UtilityBattlePolicy,
};
pub use utility::{ScoredAction, TeamDecisionPlanner, TeamTurnPlan};
pub use weights::UtilityWeights;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ai_profiles_constructible() {
        assert_ne!(CombatProfile::Conservative, CombatProfile::GuildWarAllIn);
        assert_ne!(NpcAiTier::Standard, NpcAiTier::HexagramSovereign);
    }
}
