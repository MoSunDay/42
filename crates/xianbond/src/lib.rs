//! # XianBond — Pure-Functional NPC Humanization, Relationship & Random Event Domain Crate
//!
//! Zero IO, zero async runtime, zero database, zero rendering, zero `class`.
//! All rules are pure functions with deterministic inputs/outputs and explicit seeds.

pub mod affinity;
pub mod daily_talk;
pub mod events;
pub mod rating_align;

pub use affinity::*;
pub use daily_talk::*;
pub use events::*;
pub use rating_align::*;

/// Semantic contract version for host adapters (`game-server`, `game-client`, `xianmeng-cli`).
pub const XIANBOND_CONTRACT_VERSION: u32 = 1;
