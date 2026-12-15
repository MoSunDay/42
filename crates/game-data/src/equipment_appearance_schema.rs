//! Schema for level-free fixed-tier crafting materials, burn (+10%) renewal rules,
//! canonical 4-archetype WeaponType (剑/枪/珠/折扇), and the 6-slot 3D paper-doll
//! equipment appearance catalog (`equipment_appearances.toml`).

use serde::{Deserialize, Serialize};

use crate::schema::EquipSlot;

/// Canonical four-archetype player equipment weapon classification:
/// strictly locked to 剑 (`Sword`) / 枪 (`Spear`) / 珠 (`Orb`) / 折扇 (`Fan`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WeaponType {
    /// 剑（青锋/重剑/灵剑/古剑）
    Sword,
    /// 枪（龙胆枪/画戟枪/雷枪/玉枪）
    Spear,
    /// 珠（灵珠/法珠/星轨珠/莲宝珠）
    Orb,
    /// 折扇（竹扇/羽扇/铁扇/星云折扇）
    Fan,
}

impl WeaponType {
    pub const fn all() -> [Self; 4] {
        [Self::Sword, Self::Spear, Self::Orb, Self::Fan]
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sword => "sword",
            Self::Spear => "spear",
            Self::Orb => "orb",
            Self::Fan => "fan",
        }
    }

    pub const fn zh_name(self) -> &'static str {
        match self {
            Self::Sword => "剑",
            Self::Spear => "枪",
            Self::Orb => "珠",
            Self::Fan => "折扇",
        }
    }

    pub fn parse_flex(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "sword" | "剑" => Some(Self::Sword),
            "spear" | "枪" => Some(Self::Spear),
            "orb" | "珠" | "灵珠" | "宝珠" => Some(Self::Orb),
            "fan" | "折扇" | "扇" => Some(Self::Fan),
            _ => None,
        }
    }

    /// Check whether a weapon `visual_preset` belongs strictly to this weapon archetype.
    pub fn matches_preset(self, preset: &str) -> bool {
        let p = preset.trim().to_ascii_lowercase();
        let base = self.as_str();
        p == base || p.starts_with(&format!("{base}_"))
    }
}

/// Burn / Potential Ignition rules:
/// - Burning an equipment piece grants a flat `+10%` stat boost (`burn_stat_bonus_pct`).
/// - Every piece withers automatically after each World Guild War settlement.
/// - Only the dedicated renewal elixir extends an active burn into the next World Guild War.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BurnRulesConfig {
    pub burn_stat_bonus_pct: f32,
    pub withers_after_world_guild_war: bool,
    pub renewal_elixir_id: String,
    pub renewal_elixir_name: String,
    pub renewal_elixir_source_maps: Vec<String>,
    pub renewal_elixir_source_activities: Vec<String>,
}

/// Craft-and-identify-only acquisition rules (zero direct finished-gear drops).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CraftRulesConfig {
    pub craft_and_identify_only: bool,
    pub craft_cost_silver: u64,
    pub identify_cost_silver: u64,
}

/// Crafting material sourced from specific world maps and/or challenge activities.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CraftingMaterialSpec {
    pub id: String,
    pub name: String,
    pub source_maps: Vec<String>,
    pub source_activities: Vec<String>,
    pub description: String,
}

/// Material cost item inside an appearance crafting recipe.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaterialRequirement {
    pub material_id: String,
    pub count: u32,
}

/// Distinct 3D equipment appearance style — the ONLY difference between two pieces
/// sharing the same `(EquipSlot, Grade)`!
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EquipmentAppearanceSpec {
    pub id: String,
    pub slot: EquipSlot,
    pub name: String,
    pub style_tag: String,
    #[serde(default)]
    pub set_name: String,
    #[serde(default)]
    pub weapon_type: Option<WeaponType>,
    pub visual_preset: String,
    pub primary_color: String,
    pub secondary_color: String,
    pub accent_color: String,
    pub required_materials: Vec<MaterialRequirement>,
    pub description: String,
}

/// Aggregated pure-data summary of one complete 6-piece equipment set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EquipmentSetSummary {
    pub style_tag: String,
    pub set_name: String,
    pub weapon_type: Option<WeaponType>,
    pub piece_count: usize,
}

/// Complete catalog embedded from `equipment_appearances.toml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EquipmentAppearancesConfig {
    pub appearances: Vec<EquipmentAppearanceSpec>,
}
