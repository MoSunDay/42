//! Strongly-typed World Maps (`M01`–`M10`) & Dedicated Expansion Maps (`S01`..`L01`) schema.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MapCategory {
    WorldSafe,
    WorldPvp,
    Sect,
    Social,
    DungeonFivePeaks,
    RoguelikeTaixu,
    Tower,
    GuildWar,
    BossDomain,
    PetRealm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MapLoadTier {
    CoreEmbedded,
    OnDemandStream,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapsConfig {
    /// Canonical 10 World Maps (`M01`–`M10`, strictly 5 Safe + 5 Conquerable PVP = 50% PVP).
    pub maps: Vec<MapSpec>,
    /// Extended dedicated Sect / Social / Dungeon / Roguelike / Tower / GuildWar / BossDomain / PetRealm maps
    /// streamed on demand so initial WASM boot stays well under 100 KiB gzip.
    #[serde(default)]
    pub expansion_maps: Vec<ExpansionMapSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapSpec {
    pub id: String,
    pub name: String,
    pub is_pvp: bool,
    pub conquerable: bool,
    pub is_main_city: bool,
    pub bgm_asset_id: String,
    pub map_grid_id: String,
    pub landmark_asset_ids: Vec<String>,
    pub featured_drops: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExpansionMapSpec {
    pub id: String,
    pub name: String,
    pub category: MapCategory,
    pub load_tier: MapLoadTier,
    pub is_pvp: bool,
    pub bgm_asset_id: String,
    pub map_grid_id: String,
    pub parent_hub_id: String,
    pub binding_key: String,
    pub min_width: u16,
    pub min_height: u16,
    /// `"planned"` while queued for authoring, `"ready"` once its JSON is built in `assets/maps_ext/`.
    #[serde(default = "default_map_status")]
    pub status: String,
}

fn default_map_status() -> String {
    "ready".to_string()
}
