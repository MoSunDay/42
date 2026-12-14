//! # XianTier — Standalone Pure-Functional Challenge Star Difficulty & Reward Scaling Crate
//!
//! Architectural boundaries:
//! - High cohesion, low coupling: single source of truth for mapping `1★ (戊-)` through `7★ (甲+)`
//!   onto real 6-slot equipment, gem, potential, burn, enlightenment, 3-factor summon pet rating,
//!   tactical artifact/AI intensity, and four-channel reward scaling.
//! - Zero IO, zero async runtime, zero database, zero rendering: strictly forbidden from depending
//!   on `game-server`, `game-client`, `turso`, `tokio`, `wgpu`, `game-ai`, or `rayon`.
//! - Pure-functional design: immutable value DTOs paired with explicit-input/explicit-output free
//!   functions and deterministic PRNG seed threading.

pub mod ai_preset;
pub mod dialogue_catalog;
pub mod equip_builder;
pub mod error;
pub mod pet_builder;
pub mod ports;
pub mod reward_scaler;
pub mod rng;
pub mod tier_profile;

pub use ai_preset::*;
pub use dialogue_catalog::*;
pub use equip_builder::*;
pub use error::{error_code, TierError};
pub use pet_builder::*;
pub use ports::*;
pub use reward_scaler::*;
pub use tier_profile::*;

/// Semantic contract version for host adapters (`game-core`, `game-ai`, `game-server`, `game-client`, `sim-bench`).
pub const XIANTIER_CONTRACT_VERSION: u32 = 1;

/// Basis-point denominator (`10_000 bps = 1.00x`).
pub const BPS_SCALE: u32 = 10_000;

/// Architectural hard cap for ultra-rare S/Jia treasure multiplier (`22_000 bps = 2.20x`).
pub const MAX_RARE_TREASURE_MULT_BPS_CAP: u32 = game_data::MAX_CHALLENGE_RARE_TREASURE_MULT_BPS;
