//! CLI subcommands for XianGuide (`xianmeng guide ...`):
//! - Single-JSON perception: `state`, `handbook`, `quiz-card`
//! - Atomic actions: `ack`, `answer`, `claim`, `starter-kit`, `drill`, `skip`, `replay`

use clap::Subcommand;

/// Structured XianGuide perception & progression commands.
#[derive(Debug, Subcommand)]
pub enum GuideAction {
    /// Query current authoritative guide mode, active step, and completion counters
    State,
    /// Return full 8-chapter x 28-step handbook matrix merged with live progress
    Handbook,
    /// Inspect counterfactual quiz card for `--step` (or the current active step)
    #[command(name = "quiz-card", alias = "quiz_card")]
    QuizCard {
        /// Optional step_id override; defaults to current active guide step
        #[arg(long)]
        step: Option<String>,
    },
    /// Acknowledge reading a tutorial tip or principle card (records dwell/hint telemetry)
    Ack {
        #[arg(long)]
        step: String,
        #[arg(long, default_value_t = 1200)]
        dwell_ms: u64,
        #[arg(long, default_value_t = false)]
        hint_opened: bool,
    },
    /// Submit an answer option index to a step's counterfactual comprehension quiz
    Answer {
        #[arg(long)]
        step: String,
        #[arg(long)]
        quiz_id: String,
        #[arg(long)]
        option: u8,
        #[arg(long, default_value_t = 1500)]
        latency_ms: u64,
    },
    /// Idempotently claim bound rewards for a completed guide step
    Claim {
        #[arg(long)]
        step: String,
    },
    /// Request bound anti-soft-lock starter kit (or zero-silver recovery if `--recovery`)
    #[command(name = "starter-kit", alias = "starter_kit")]
    StarterKit {
        #[arg(long)]
        step: String,
        #[arg(long, default_value_t = false)]
        recovery: bool,
    },
    /// Run a deterministic PVE tutorial drill or 5v5 graduation trial & return AI Coach report
    Drill {
        #[arg(long)]
        drill_id: String,
    },
    /// Opt out of active newbie guidance (requires explicit `--confirmed` veteran confirmation)
    Skip {
        #[arg(long, default_value_t = false)]
        confirmed: bool,
    },
    /// Enter or switch chapter replay/review mode
    Replay {
        #[arg(long)]
        chapter: String,
    },
}
