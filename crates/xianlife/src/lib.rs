//! # XianLife — Standalone Pure-Functional Life-Skill Domain Crate
//!
//! Architectural boundaries:
//! - High cohesion, low coupling: owns life-skill specifications, single-profession locking,
//!   all-battle vigor accounting, vigor-to-talisman conversion, four-track scoring/ranking,
//!   anti-monopoly rank bonus curves (`+4% .. +15%`), pure craft/taming engines, and escrow
//!   commission state transitions.
//! - Zero IO, zero async runtime, zero database, zero rendering: strictly forbidden from
//!   depending on `game-server`, `game-client`, `turso`, `tokio`, `wgpu`, `game-ai`, or `rayon`.
//! - Pure-functional design: immutable value types paired with explicit-input/explicit-output
//!   free functions and deterministic PRNG seed threading.

pub mod bonus_curve;
pub mod commission;
pub mod craft;
pub mod error;
pub mod ports;
pub mod profession;
pub mod ranking;
pub mod rng;
pub mod spec;
pub mod vigor;

pub use error::{error_code, LifeError};
pub use ports::*;

/// Semantic contract version for host adapters (`game-server`, `game-client`, `sim-bench`).
pub const XIANLIFE_CONTRACT_VERSION: u32 = 1;

/// Basis-point denominator (`10_000 bps = 100.00%`).
pub const BPS_SCALE: u32 = 10_000;

/// Architectural hard cap for top-rank quality bonus (`1_500 bps = +15.0%`) to prevent monopoly.
pub const MAX_RANK_BONUS_BPS_CAP: u32 = 1_500;

/// Architectural floor for ranked crafters (`400 bps = +4.0%`) so leaderboard progression stays rewarding.
pub const MIN_RANKED_BONUS_BPS_FLOOR: u32 = 400;
