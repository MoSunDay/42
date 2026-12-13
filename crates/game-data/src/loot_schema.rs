//! Strongly-typed declarative loot table schema (`crates/game-data/data/loot_tables.toml`).
//!
//! Replaces all legacy free-text `reward_pool` strings in `activities.toml` with validated
//! `ItemDefId` / nested sub-table DAG references, weighted rolls, exact basis-point drop rates,
//! and per-map regional bonus entries.

use serde::{Deserialize, Serialize};

use crate::Grade;

const fn default_one_u8() -> u8 {
    1
}

const fn default_one_u32() -> u32 {
    1
}

const fn default_true() -> bool {
    true
}

const fn default_chance_bps() -> u16 {
    10_000
}

/// Root document for `crates/game-data/data/loot_tables.toml`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LootTablesConfig {
    pub tables: Vec<LootTableSpec>,
}

impl LootTablesConfig {
    pub fn get(&self, id: &str) -> Option<&LootTableSpec> {
        self.tables.iter().find(|t| t.id == id)
    }
}

/// A single declarative loot table (may reference canonical `ItemDefId`s or nested sub-tables).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LootTableSpec {
    pub id: String,
    #[serde(default)]
    pub description: String,
    /// Number of picks drawn from `weighted` (0 when table only uses `guaranteed` / `map_bonuses`).
    #[serde(default = "default_one_u8")]
    pub rolls: u8,
    /// Whether `weighted` draws may repeat the same entry across multiple rolls.
    #[serde(default = "default_true")]
    pub allow_duplicate_picks: bool,
    /// Always evaluated (subject to `chance_bps` and optional `map_filter`).
    #[serde(default)]
    pub guaranteed: Vec<LootEntrySpec>,
    /// Weighted pool rolled `rolls` times (filtered by `map_filter` when map context is supplied).
    #[serde(default)]
    pub weighted: Vec<LootEntrySpec>,
    /// Optional map-specific bonus entries appended when `ctx.map_id` matches `map_id`.
    #[serde(default)]
    pub map_bonuses: Vec<MapLootBonusSpec>,
}

/// Map-exclusive bonus entries attached to a loot table.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapLootBonusSpec {
    pub map_id: String,
    #[serde(default)]
    pub extra_entries: Vec<LootEntrySpec>,
}

/// A single drop entry targeting either a canonical `ItemDefId` OR a nested `sub_table_id` (XOR).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LootEntrySpec {
    #[serde(default)]
    pub item_def_id: Option<String>,
    #[serde(default)]
    pub sub_table_id: Option<String>,
    #[serde(default = "default_one_u32")]
    pub min_qty: u32,
    #[serde(default = "default_one_u32")]
    pub max_qty: u32,
    #[serde(default = "default_one_u32")]
    pub weight: u32,
    /// Probability in basis points (`1..=10_000`, where `10_000 = 100.00%`, `35 = 0.35%`, `8 = 0.08%`).
    #[serde(default = "default_chance_bps")]
    pub chance_bps: u16,
    /// Optional Tiangan grade override for multi-grade unique artifacts.
    #[serde(default)]
    pub grade: Option<Grade>,
    /// Optional initial charges override for unique tactical artifacts.
    #[serde(default)]
    pub initial_charges: Option<u16>,
    /// Optional explicit bound override (defaults to `game_core::default_bound_on_grant`).
    #[serde(default)]
    pub bound_override: Option<bool>,
    /// When non-empty, entry only activates if runtime `map_id` is listed here.
    #[serde(default)]
    pub map_filter: Vec<String>,
    /// When true (or when rolled grade is `Grade::Jia`), emits a world-wide rare drop alert.
    #[serde(default)]
    pub s_grade_alert: bool,
}
