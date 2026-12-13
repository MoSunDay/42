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
pub mod pet_tactics;
pub mod policy;
pub mod utility;
pub mod weights;

pub use blackboard::{ActionIntent, TeamBlackboard};
pub use boss_script::{
    build_five_peaks_encounter, build_tower_guardian_encounter, BossActionDirective, BossRule,
    BossScript, BossScriptRuntime, BossTargetPolicy, BossTrigger, TOWER_GUARDIAN_FLOORS,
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
    build_hexagram_sovereign_squad, build_star_mansion_squad, decide_hexagram_sovereign_turn,
    decide_star_mansion_turn, HexagramEncounterKind, PlayerTelemetryTracker, StarMansionFormation,
};
pub use party_tactics::{
    apply_party_formation_to_squad, party_effect_focus_multiplier, party_effect_seal_bonus,
    recommended_npc_squad_formation, shape_candidate_for_party_effects,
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
