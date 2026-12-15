//! Three-Realms Xianxia Cartography Schema (`人界·九州山河` / `仙界·九重天` / `冥界·十八层地狱`).
//!
//! Pure data definitions & pure helper functions serving as the single source of truth
//! for both the 20x hand-painted map UI and the Tier-2 expansion map registration of
//! Nine Heavens (`H01`–`H09`) and Eighteen Hells (`N01`–`N18`).

use serde::{Deserialize, Serialize};

use crate::map_schema::{ExpansionMapSpec, MapCategory, MapLoadTier};

/// Canonical Three Realms (`三界`) of 《仙盟斩道》.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RealmPlane {
    MortalKyushu,
    NineHeavens,
    EighteenHells,
}

impl RealmPlane {
    pub const ALL: [Self; 3] = [Self::MortalKyushu, Self::NineHeavens, Self::EighteenHells];

    pub const fn tab_label(self) -> &'static str {
        match self {
            Self::MortalKyushu => "九州凡尘",
            Self::NineHeavens => "九重天",
            Self::EighteenHells => "十八层地狱",
        }
    }

    pub const fn scroll_title(self) -> &'static str {
        match self {
            Self::MortalKyushu => "九州山河舆图",
            Self::NineHeavens => "仙界·九重天舆图",
            Self::EighteenHells => "冥界·十八层地狱舆图",
        }
    }

    pub const fn seal_text(self) -> &'static str {
        match self {
            Self::MortalKyushu => "九州山河",
            Self::NineHeavens => "九霄仙录",
            Self::EighteenHells => "幽冥地志",
        }
    }

    pub const fn colophon(self) -> &'static str {
        match self {
            Self::MortalKyushu => "青绿山海 · 十方灵脉 · 青域安澜赤域争锋",
            Self::NineHeavens => "三阶九重 · 云海飞升 · 斩道问鼎大罗玉京",
            Self::EighteenHells => "三渊十八狱 · 忘川业火 · 破执轮回见道心",
        }
    }

    pub const fn teleport_verb(self) -> &'static str {
        match self {
            Self::MortalKyushu => "御剑直达此域",
            Self::NineHeavens => "凌云飞升此天",
            Self::EighteenHells => "踏入此层幽冥",
        }
    }
}

/// Vertical or regional stratum band shown on the cartographic ruler.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StratumBand {
    KyushuCore,
    LowerHeavens,
    MiddleHeavens,
    UpperHeavens,
    UpperHells,
    MiddleHells,
    AbyssalHells,
}

impl StratumBand {
    pub const fn zh_label(self) -> &'static str {
        match self {
            Self::KyushuCore => "九州十方",
            Self::LowerHeavens => "下三天 · 问道云阶",
            Self::MiddleHeavens => "中三天 · 星枢雷劫",
            Self::UpperHeavens => "上三天 · 大罗极境",
            Self::UpperHells => "上六幽狱 · 鬼门忘川",
            Self::MiddleHells => "中六炼狱 · 刀山血河",
            Self::AbyssalHells => "下六绝狱 · 业火轮回",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::KyushuCore => "九州",
            Self::LowerHeavens => "下三天",
            Self::MiddleHeavens => "中三天",
            Self::UpperHeavens => "上三天",
            Self::UpperHells => "上六狱",
            Self::MiddleHells => "中六狱",
            Self::AbyssalHells => "下六狱",
        }
    }
}

/// 22 distinct hand-drawn Guofeng miniature landmark silhouettes painted on the map scroll.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LandmarkKind {
    ImperialCity,
    PeachForest,
    HerbValley,
    BambooManor,
    SeaPalace,
    SwordPeak,
    ThunderSpire,
    SnowPeak,
    VolcanoCaldera,
    NetherRift,
    CloudGate,
    SkyIsland,
    JadeLotusPool,
    StarObservatory,
    CelestialPalace,
    TaijiApex,
    GhostGate,
    NaiheBridge,
    IronMirrorTree,
    BladeFrostPeak,
    BoilingCauldron,
    SamsaraAbyss,
}

/// Preferred label placement around a node icon (refined further by collision solver).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LabelAnchor {
    #[default]
    Below,
    Above,
    Left,
    Right,
}

/// Complete cartographic & cultivation lore specification for one node in the Three Realms.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RealmNodeSpec {
    pub id: String,
    pub name: String,
    pub short_name: String,
    pub plane: RealmPlane,
    /// `0` for Kyushu core maps, `1..=9` for Nine Heavens, `1..=18` for Eighteen Hells.
    pub layer: u8,
    pub stratum: StratumBand,
    pub is_pvp: bool,
    pub recommended_star: u8,
    pub realm_title: String,
    pub guardian: String,
    pub lore: String,
    pub landmark: LandmarkKind,
    /// Normalized `[nx, ny]` coordinates in `[0.06, 0.94]`.
    pub pos: [f32; 2],
    #[serde(default)]
    pub label_anchor: LabelAnchor,
    pub accent_hex: String,
    #[serde(default)]
    pub featured_drops: Vec<String>,
    /// Optional sub-maps / sects / dungeons anchored to this regional node (for Kyushu hubs).
    #[serde(default)]
    pub sub_map_ids: Vec<String>,
    // Tier-2 expansion registration fields (required for NineHeavens & EighteenHells).
    #[serde(default)]
    pub map_grid_id: Option<String>,
    #[serde(default)]
    pub bgm_asset_id: Option<String>,
    #[serde(default)]
    pub parent_hub_id: Option<String>,
    #[serde(default)]
    pub min_width: Option<u16>,
    #[serde(default)]
    pub min_height: Option<u16>,
    #[serde(default)]
    pub status: Option<String>,
}

impl RealmNodeSpec {
    /// Convert a NineHeavens or EighteenHells node into its canonical Tier-2 `ExpansionMapSpec`.
    pub fn to_expansion_map(&self) -> Option<ExpansionMapSpec> {
        let category = match self.plane {
            RealmPlane::NineHeavens => MapCategory::NineHeavens,
            RealmPlane::EighteenHells => MapCategory::EighteenHells,
            RealmPlane::MortalKyushu => return None,
        };
        let prefix = match self.plane {
            RealmPlane::NineHeavens => "heaven",
            RealmPlane::EighteenHells => "hell",
            RealmPlane::MortalKyushu => return None,
        };
        Some(ExpansionMapSpec {
            id: self.id.clone(),
            name: self.name.clone(),
            category,
            load_tier: MapLoadTier::OnDemandStream,
            is_pvp: self.is_pvp,
            bgm_asset_id: self.bgm_asset_id.clone().unwrap_or_default(),
            map_grid_id: self.map_grid_id.clone().unwrap_or_default(),
            parent_hub_id: self.parent_hub_id.clone().unwrap_or_else(|| {
                if self.plane == RealmPlane::NineHeavens {
                    "M01".to_string()
                } else {
                    "M10".to_string()
                }
            }),
            binding_key: format!("{prefix}:layer_{:02}", self.layer),
            min_width: self.min_width.unwrap_or(40),
            min_height: self.min_height.unwrap_or(30),
            status: self.status.clone().unwrap_or_else(|| "ready".to_string()),
        })
    }
}

/// Curved spirit-vein route connecting two nodes within the same realm plane.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpiritVeinEdge {
    pub plane: RealmPlane,
    pub from: String,
    pub to: String,
    /// Perpendicular curve bend factor (`-0.25..=0.25`) for natural organic arcs.
    #[serde(default)]
    pub curve_bias: f32,
    /// Secret / shortcut vein rendered with dashed cyan/violet spirit glow.
    #[serde(default)]
    pub is_secret: bool,
}

/// Visual cross-realm ascension or nether-descent portal marker plotted on the map canvas.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrossRealmPortal {
    pub source_plane: RealmPlane,
    pub source_map_id: String,
    pub target_plane: RealmPlane,
    pub target_map_id: String,
    pub pos: [f32; 2],
    pub label: String,
    pub hint: String,
}

/// Partial TOML file fragment loaded and merged into `RealmAtlasConfig`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RealmAtlasFile {
    #[serde(default)]
    pub nodes: Vec<RealmNodeSpec>,
    #[serde(default)]
    pub routes: Vec<SpiritVeinEdge>,
    #[serde(default)]
    pub portals: Vec<CrossRealmPortal>,
}

/// Unified Three-Realms cartography configuration embedded in `GameData`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RealmAtlasConfig {
    pub nodes: Vec<RealmNodeSpec>,
    pub routes: Vec<SpiritVeinEdge>,
    pub portals: Vec<CrossRealmPortal>,
}

impl RealmAtlasConfig {
    pub fn merge_files(files: &[RealmAtlasFile]) -> Self {
        let mut out = Self::default();
        for f in files {
            out.nodes.extend(f.nodes.iter().cloned());
            out.routes.extend(f.routes.iter().cloned());
            out.portals.extend(f.portals.iter().cloned());
        }
        out
    }

    pub fn nodes_in(&self, plane: RealmPlane) -> Vec<&RealmNodeSpec> {
        self.nodes.iter().filter(|n| n.plane == plane).collect()
    }

    pub fn routes_in(&self, plane: RealmPlane) -> Vec<&SpiritVeinEdge> {
        self.routes.iter().filter(|r| r.plane == plane).collect()
    }

    pub fn portals_in(&self, plane: RealmPlane) -> Vec<&CrossRealmPortal> {
        self.portals.iter().filter(|p| p.source_plane == plane).collect()
    }

    pub fn node(&self, map_id: &str) -> Option<&RealmNodeSpec> {
        self.nodes.iter().find(|n| n.id == map_id)
    }

    pub fn plane_of(&self, map_id: &str) -> Option<RealmPlane> {
        self.node(map_id).map(|n| n.plane)
    }

    pub fn neighbors_of(&self, map_id: &str) -> Vec<&RealmNodeSpec> {
        let mut ids: Vec<&str> = Vec::new();
        for r in &self.routes {
            if r.from == map_id && !ids.contains(&r.to.as_str()) {
                ids.push(r.to.as_str());
            } else if r.to == map_id && !ids.contains(&r.from.as_str()) {
                ids.push(r.from.as_str());
            }
        }
        ids.into_iter().filter_map(|id| self.node(id)).collect()
    }
}
