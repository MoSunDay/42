//! Wire protocol messages and views for XianGuide (Newbie Guide, Quizzes, Drills & AI Coach).
//!
//! Pure data definitions (`wasm32-unknown-unknown` & Native compatible) hashed directly into
//! `PROTOCOL_SCHEMA_HASH` by `build.rs` so server, clients, CLI, and `xian-shield` remain in lockstep.

use serde::{Deserialize, Serialize};

/// Wire representation of a character's newbie-guide lifecycle mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WireGuideMode {
    Active,
    OptionalBanner,
    Skipped,
    Graduated,
}

/// Wire representation of a single guide step status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WireGuideStepStatus {
    Locked,
    Unlocked,
    CompletedUnclaimed,
    Claimed,
}

/// Wire representation of XianArena Coach regret decision grading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WireGuideDecisionGrade {
    Optimal,
    Good,
    Mistake,
    Blunder,
}

/// Client -> Server newbie guide, quiz, starter-kit, drill, and telemetry commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuideClientMsg {
    /// Query current authoritative guide progress snapshot.
    QueryGuideState,
    /// Acknowledge reading a tutorial tip / principle card (records dwell & hint telemetry).
    AckTutorialTip {
        step_id: String,
        dwell_ms: u64,
        hint_opened: bool,
    },
    /// Submit an answer to a step's counterfactual comprehension quiz.
    SubmitGuideQuiz {
        step_id: String,
        quiz_id: String,
        option_idx: u8,
        latency_ms: u64,
    },
    /// Idempotently claim rewards for a completed guide step.
    ClaimGuideStepReward { step_id: String },
    /// Request bound anti-soft-lock starter kit (or zero-silver recovery replacement if allowed).
    RequestStarterKit {
        step_id: String,
        recovery_if_claimed: bool,
    },
    /// Opt out of active guidance (requires explicit `confirmed = true`).
    SkipNewbieGuide { confirmed: bool },
    /// Enter or switch chapter replay/review mode.
    ReplayGuideChapter { chapter_id: String },
    /// Launch a deterministic PVE tutorial drill or the 5v5 graduation trial.
    StartGuideDrill { drill_id: String },
}

/// Compact per-step view included in full handbook snapshots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideStepProgressView {
    pub step_id: String,
    pub chapter_id: String,
    pub status: WireGuideStepStatus,
    pub ui_anchor_id: String,
    pub quick_jump_target: Option<String>,
}

/// Authoritative server snapshot of a character's XianGuide progress.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideProgressSnapshot {
    pub guide_schema_version: u32,
    pub mode: WireGuideMode,
    pub current_step_id: Option<String>,
    pub replay_chapter_id: Option<String>,
    pub completed_steps: Vec<String>,
    pub claimed_steps: Vec<String>,
    pub passed_quizzes: Vec<String>,
    pub completed_count: u16,
    pub total_count: u16,
    pub graduated_at_ms: Option<i64>,
}

/// One turn entry inside the graduation battle AI Coach Chinese replay report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideCoachTurnSummary {
    pub turn: u16,
    /// Win probability before action in basis points (`0..=10000`).
    pub win_prob_before_bps: u16,
    /// Win probability after action in basis points (`0..=10000`).
    pub win_prob_after_bps: u16,
    /// Signed regret `ΔV = actual - optimal` in basis points (`-10000..=10000`).
    pub regret_delta_bps: i32,
    pub grade: WireGuideDecisionGrade,
    pub player_action_zh: String,
    pub oracle_action_zh: String,
    pub attribution_zh: String,
}

/// Complete graduation trial post-battle Chinese replay summary produced by XianArena Coach.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideBattleCoachSummary {
    pub battle_id: u64,
    pub drill_id: String,
    pub won: bool,
    pub overall_accuracy_bps: u16,
    pub blunder_count: u16,
    pub turns: Vec<GuideCoachTurnSummary>,
    pub summary_zh: String,
}

/// Server -> Client newbie guide notifications, quiz feedback, and graduation AI coach reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuideServerMsg {
    GuideStateSync(GuideProgressSnapshot),
    GuideStepCompleted {
        step_id: String,
        next_step_id: Option<String>,
        reward_summary: String,
        graduated_now: bool,
    },
    GuideRewardClaimed {
        step_id: String,
        granted_silver: u64,
        reward_summary: String,
    },
    GuideStarterKitGranted {
        step_id: String,
        kit_id: String,
        silver: u64,
        is_recovery: bool,
        summary: String,
    },
    GuideQuizResult {
        step_id: String,
        quiz_id: String,
        correct: bool,
        explanation_zh: String,
    },
    GuideCoachReport(GuideBattleCoachSummary),
}
