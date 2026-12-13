//! Schema for level-free fixed-tier crafting materials, burn (+10%) renewal rules,
//! and the 6-slot 3D paper-doll equipment appearance catalog (`equipment_appearances.toml`).

use serde::{Deserialize, Serialize};

use crate::schema::EquipSlot;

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
    pub visual_preset: String,
    pub primary_color: String,
    pub secondary_color: String,
    pub accent_color: String,
    pub required_materials: Vec<MaterialRequirement>,
    pub description: String,
}

/// Complete catalog embedded from `equipment_appearances.toml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EquipmentAppearancesConfig {
    pub appearances: Vec<EquipmentAppearanceSpec>,
}
