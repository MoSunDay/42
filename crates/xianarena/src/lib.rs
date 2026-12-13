//! XianArena (`crates/xianarena`): modular 10v10 complex battle simulation,
//! equipment/stat balance evaluation, decision dataset & optimal-play search crate.
//!
//! Strictly reuses `crates/game-core::BattleEngine` and `crates/game-data::GameData`
//! as the single authoritative combat truth (zero rule divergence).

pub mod arena;
pub mod balance;
pub mod bench;
pub mod canary;
pub mod dataset;
pub mod loadout;
pub mod mechanics;
pub mod ml;
pub mod opponents;
pub mod oracle;
pub mod scenario;
pub mod search;
pub mod telemetry;
