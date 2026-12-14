//! # XianGuide — Standalone Pure-Functional Newbie Guide & AI Telemetry Crate
//!
//! Architectural boundaries:
//! - High cohesion, low coupling: owns the declarative newbie-guide DAG schema,
//!   deterministic step progression with out-of-order completion backfill, anti-arbitrage
//!   starter-kit grants, counterfactual comprehension quizzes, and three-modality AI
//!   training telemetry contracts (`MacroGuideTrajectory`, `CombatTutorialShard`,
//!   `TypedRuleKB` / `GuideReasoningQA`).
//! - Zero IO, zero async runtime, zero database, zero rendering: strictly forbidden from
//!   depending on `game-server`, `game-client`, `turso`, `tokio`, `wgpu`, `egui`, or `game-ai`.
//! - Pure-functional design: immutable value structs/enums paired with explicit-input,
//!   explicit-output free functions.

pub mod chapters;
pub mod error;
pub mod matcher;
pub mod onboarding;
pub mod ports;
pub mod quiz;
pub mod spec;
pub mod starter_kit;
pub mod state;
pub mod telemetry;

pub use error::{error_code, GuideError};
pub use matcher::{event_matches_predicate, step_predicates_satisfied};
pub use onboarding::{
    activate_optional_guide, bootstrap_guide_state_for_character, extract_character_facts,
    resolve_initial_guide_mode, skip_guide_with_signal, to_wire_snapshot,
    CharacterOnboardingFacts, VeteranSkipOutcome, VeteranSkipSignal,
};
pub use ports::*;
pub use quiz::submit_quiz_answer;
pub use spec::{
    find_chapter, find_step, ordered_step_ids, parse_guide_spec_toml, validate_guide_spec,
    CompletionPredicate, GuideChapterSpec, GuideSpec, GuideStepSpec, KnowledgeTripleSpec,
    QuizCardSpec, StarterKitSpec,
};
pub use starter_kit::request_starter_kit;
pub use state::{
    chapter_progress, claim_step_reward, evaluate_domain_event, init_guide_state,
    next_actionable_step, replay_chapter, skip_guide, step_status, GuideProgressState,
};

/// Semantic contract version for host adapters (`game-server`, `game-client`, `xianmeng-cli`).
pub const XIANGUIDE_CONTRACT_VERSION: u32 = 1;

/// Current schema version for `newbie_guide.toml` and persisted `GuideProgressState`.
pub const GUIDE_SCHEMA_VERSION: u32 = 1;

/// Aligned XianArena semantic tokenizer version for combat tutorial exports.
pub const TOKENIZER_SCHEMA_VERSION: u32 = 1;
