//! 20x-Detail Three-Realms Xianxia Cartography UI Engine (`三界山河仙录`).
//!
//! Pure-functional modular architecture (every file <= 400 lines):
//! - `noise_field`: deterministic FBM, domain-warp, ridged mountains & spline distance fields
//! - `backdrop_tex`: procedural Qinglv Shanshui / Nine Heavens / Eighteen Hells GPU texture baker
//! - `landmarks`: 22 bespoke miniature Guofeng architectural & natural landmark vector painters
//! - `ornaments`: curved spirit-vein ley lines, flowing Qi, clouds/cranes/wisps, Bagua compass & seals
//! - `canvas_realms`: interactive zoom/pan viewport, stratum rulers, cross-realm portals & label layout
//! - `detail_scroll`: right-side jade-slip realm lore, drops, neighbor jumps & quick pathfinding
//! - `secret_realms_view`: 25-map dedicated Sect/Dungeon/Taixu/Tower/GuildWar/PetRealm directory
//! - `minimap_painter`: 20x-detail terrain-shaded, elevation-contoured Guofeng HUD minimap

pub mod backdrop_tex;
pub mod canvas_realms;
pub mod detail_scroll;
pub mod landmarks;
pub mod minimap_painter;
pub mod noise_field;
pub mod ornaments;
pub mod secret_realms_view;

use game_data::RealmPlane;

/// Active tab inside the Three-Realms Scroll Map Modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MapModalTab {
    #[default]
    Kyushu,
    NineHeavens,
    EighteenHells,
    SecretRealms,
}

impl MapModalTab {
    pub const ALL: [Self; 4] = [
        Self::Kyushu,
        Self::NineHeavens,
        Self::EighteenHells,
        Self::SecretRealms,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Kyushu => "九州凡尘 · 十域",
            Self::NineHeavens => "仙界 · 九重天",
            Self::EighteenHells => "冥界 · 十八层地狱",
            Self::SecretRealms => "秘境仙门 · 二十五境",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Kyushu => "九州凡尘",
            Self::NineHeavens => "九重天",
            Self::EighteenHells => "十八层地狱",
            Self::SecretRealms => "秘境仙门",
        }
    }

    pub const fn to_plane(self) -> Option<RealmPlane> {
        match self {
            Self::Kyushu => Some(RealmPlane::MortalKyushu),
            Self::NineHeavens => Some(RealmPlane::NineHeavens),
            Self::EighteenHells => Some(RealmPlane::EighteenHells),
            Self::SecretRealms => None,
        }
    }

    pub const fn from_plane(plane: RealmPlane) -> Self {
        match plane {
            RealmPlane::MortalKyushu => Self::Kyushu,
            RealmPlane::NineHeavens => Self::NineHeavens,
            RealmPlane::EighteenHells => Self::EighteenHells,
        }
    }
}

/// Interactive viewport & layer-filter state persisted in egui temp memory per session.
#[derive(Debug, Clone)]
pub struct WorldMapViewState {
    pub active_tab: MapModalTab,
    pub selected_map_id: String,
    pub zoom: f32,
    pub pan_norm: [f32; 2],
    pub show_veins: bool,
    pub show_atmosphere: bool,
    pub show_tiers: bool,
    pub last_synced_active_map: String,
}

impl Default for WorldMapViewState {
    fn default() -> Self {
        Self {
            active_tab: MapModalTab::Kyushu,
            selected_map_id: "M01".to_string(),
            zoom: 1.0,
            pan_norm: [0.0, 0.0],
            show_veins: true,
            show_atmosphere: true,
            show_tiers: true,
            last_synced_active_map: String::new(),
        }
    }
}

/// Parse `#RRGGBB` hex string into `egui::Color32` with warm gold fallback.
pub fn parse_hex_color32(hex: &str, fallback: egui::Color32) -> egui::Color32 {
    let s = hex.strip_prefix('#').unwrap_or(hex);
    if s.len() != 6 {
        return fallback;
    }
    let Ok(r) = u8::from_str_radix(&s[0..2], 16) else { return fallback };
    let Ok(g) = u8::from_str_radix(&s[2..4], 16) else { return fallback };
    let Ok(b) = u8::from_str_radix(&s[4..6], 16) else { return fallback };
    egui::Color32::from_rgb(r, g, b)
}
