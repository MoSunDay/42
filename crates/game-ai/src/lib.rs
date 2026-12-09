//! Deterministic Utility AI, Team Blackboard, 1-Ply Lethal Estimator, and Artifact Budget Policy
//! for auto-combat and high-challenge NPCs (`wasm32-unknown-unknown` compatible).

pub mod blackboard;
pub mod boss_script;
pub mod budget;
pub mod class_ai;
pub mod features;
pub mod lethal;
pub mod npc_smart;
pub mod utility;

pub use blackboard::{ActionIntent, TeamBlackboard};
pub use boss_script::{
    build_five_peaks_encounter, build_tower_guardian_encounter, BossActionDirective, BossRule,
    BossScript, BossScriptRuntime, BossTargetPolicy, BossTrigger, TOWER_GUARDIAN_FLOORS,
};
pub use budget::{ArtifactBudgetPolicy, CombatProfile, NpcAiTier};
pub use class_ai::StrategyConfig;
pub use features::{BattleFeatures, SideSummary, UnitFeature};
pub use lethal::{LethalEstimate, LethalEstimator};
pub use npc_smart::{
    build_hexagram_sovereign_squad, build_star_mansion_squad, decide_hexagram_sovereign_turn,
    decide_star_mansion_turn, HexagramEncounterKind, PlayerTelemetryTracker, StarMansionFormation,
};
pub use utility::{ScoredAction, TeamDecisionPlanner, TeamTurnPlan};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ai_profiles_constructible() {
        assert_ne!(CombatProfile::Conservative, CombatProfile::GuildWarAllIn);
        assert_ne!(NpcAiTier::Standard, NpcAiTier::HexagramSovereign);
    }
}
