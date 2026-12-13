//! Simultaneous-move multi-turn game search solver (`search`) for XianArena.
//!
//! Modular architecture across Initiative 04:
//! - `legal`: Fast authoritative legal action enumeration, per-unit Top-K pruning,
//!   cross-unit human+pet combo macro proposals, and deduplicated `M`-candidate joint team proposer.
//! - Future modules (TODOs #14–#16): `sm_mcts`, `is_mcts`, `puzzles`, `teacher`.

pub mod is_mcts;
pub mod legal;
pub mod neural_mcts;
pub mod puzzles;
pub mod sm_mcts;
pub mod teacher;

pub use is_mcts::{
    IsMctsConfig, IsMctsPolicy, IsMctsSearchResult, IsMctsSolver, OpponentBeliefTracker,
    OpponentUnitBelief,
};
pub use legal::{
    ActionCategory, ComboMacroProposal, JointActionProposer, JointTeamCandidate,
    LegalActionEnumerator, MacroComboKind, ProposalConfig, ScoredLegalAction, TeamActionProposal,
    UnitActionSpace,
};
pub use neural_mcts::{
    evaluate_neural_mcts_scaling_curve, reanalyze_trajectories_with_neural_mcts,
    reconstruct_engine_from_omniscient, NeuralGuidanceContext, NeuralIsMctsConfig,
    NeuralIsMctsSolver, NeuralMctsPolicy, NeuralMctsScalingReport, NeuralReanalyzeConfig,
    NeuralReanalyzeReport, NeuralSmMctsConfig, NeuralSmMctsSolver, ScalingMatchupSummary,
    ScalingTierEntry,
};
pub use puzzles::{
    build_sixty_tactical_puzzles, evaluate_puzzle_suite, evaluate_puzzle_suite_with_factory,
    export_puzzle_suite_manifest, CategoryBenchmarkSummary, InstantiatedPuzzle,
    PuzzleBenchmarkReport, PuzzleCategory, PuzzleDescriptor, PuzzleEvalPolicy, PuzzleItemResult,
    TacticalCriterion,
};
pub use sm_mcts::{
    evaluate_leaf_value, terminal_win_value, BanditAlgorithm, PrincipalVariationStep,
    SmMctsActionStat, SmMctsConfig, SmMctsPolicy, SmMctsSearchResult, SmMctsSolver,
};
pub use teacher::{
    generate_teacher_dataset, reanalyze_dataset_shards, split_for_battle_id, DatasetSplit,
    ReanalyzeConfig, SplitPartition, TeacherCheckpoint, TeacherCoverageAudit, TeacherGenConfig,
    TeacherManifest, TeacherShardMeta, TeacherSolverMode,
};
