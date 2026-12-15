//! Strongly-typed World Maps (`M01`–`M10`) & Dedicated Expansion Maps (`S01`..`L01`, `H01`..`H09`, `N01`..`N18`) schema.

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
    NineHeavens,
    EighteenHells,
}

impl MapCategory {
    pub const fn zh_label(self) -> &'static str {
        match self {
            Self::WorldSafe => "九州青域",
            Self::WorldPvp => "九州赤域",
            Self::Sect => "四大门派",
            Self::Social => "坊市仙城",
            Self::DungeonFivePeaks => "五岳副本",
            Self::RoguelikeTaixu => "太虚秘境",
            Self::Tower => "问道古塔",
            Self::GuildWar => "仙盟帮战",
            Self::BossDomain => "星宿卦域",
            Self::PetRealm => "万灵栖境",
            Self::NineHeavens => "仙界·九重天",
            Self::EighteenHells => "冥界·十八层地狱",
        }
    }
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
    /// Extended dedicated Sect / Social / Dungeon / Roguelike / Tower / GuildWar / BossDomain / PetRealm /
    /// NineHeavens (`H01`–`H09`) / EighteenHells (`N01`–`N18`) maps streamed on demand.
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
