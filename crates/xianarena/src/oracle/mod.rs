//! "Current Optimal Solution" Tactical Oracle, Chinese Replay Coach & Lightweight HTTP API (`oracle`).
//!
//! Modular deliverables for TODO #26:
//! - `analyzer`: Single-turn optimal-play solver (`TacticalOracle::analyze_engine_turn` /
//!   `analyze_snapshot`) emitting `V(s)`, Top-3 10-unit human+pet joint solutions, `Q(s,a)` & `ΔV`,
//!   Principal Variation, neural Entity↔Skill attention highlights, and Chinese explanations.
//! - `coach`: Full-battle deterministic `BattleReplay` coach detecting Blunders (`ΔV <= -8%`),
//!   Turning Points, mechanistic Chinese fault attribution, and exporting JSON/Markdown/HTML.
//! - `http_server`: Zero-dependency pure-Rust HTTP/1.1 API for Web consoles and replay viewers.

pub mod analyzer;
pub mod coach;
pub mod http_server;

pub use analyzer::{
    reconstruct_engine_from_snapshot, AttentionHighlight, OraclePerspective, OraclePlanOption,
    OracleTurnAnalysis, OracleTurnRequest, PvLineZh, TacticalOracle, UnitCommandExplanation,
};
pub use coach::{
    BlunderEvent, CoachBundlePaths, ReplayCoachConfig, ReplayCoachReport, TurnCoachSummary,
    TurnDecisionGrade, TurningPointEvent,
};
pub use http_server::{OracleHttpConfig, OracleHttpHandle, OracleHttpServer, OracleReplayRequest};
