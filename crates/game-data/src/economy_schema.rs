//! Strongly-typed Economy & Guild-War Consumption Model (`economy_model.toml`) schema.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EconomyConfig {
    pub war_epoch_days: u16,
    pub market_tax_pct: u8,
    pub war_auction_tax_pct: u8,
    pub guild_owner_daily_bonus_pct: u8,
    pub gem_economy: GemEconomyBudget,
    pub spirit_anchor_jade_budget: SpiritAnchorJadeBudget,
    pub artifact_charge_budget: ArtifactChargeBudget,
    pub salvage_and_craft: SalvageCraftConfig,
    pub silver_faucets_per_clear: SilverFaucetsConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GemEconomyBudget {
    pub expected_active_weekly_lv1_gems_min: u32,
    pub expected_active_weekly_lv1_gems_max: u32,
    pub target_safe_set_lv1_cost: u32,
    pub target_lv7_upgrade_extra_lv1_cost: u32,
    pub target_lv8_upgrade_extra_lv1_cost: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpiritAnchorJadeBudget {
    pub target_max_per_active_guild_per_epoch: f32,
    pub hexagram_drop_rate_pct: f32,
    pub war_auction_spawn_chance_pct: f32,
    pub convoy_m10_drop_rate_pct: f32,
    pub target_min_potential_destruction_rate_pct: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtifactChargeBudget {
    pub expected_pvp_casts_per_match_min: u16,
    pub expected_pvp_casts_per_match_max: u16,
    pub expected_war_matches_per_epoch: u16,
    pub weekly_minor_artifact_recharge_supply: u16,
}

const fn default_salvage_wu_dust() -> u32 {
    5
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SalvageCraftConfig {
    #[serde(default = "default_salvage_wu_dust")]
    pub salvage_wu_dust: u32,
    #[serde(alias = "salvage_c_dust")]
    pub salvage_ding_dust: u32,
    #[serde(alias = "salvage_b_dust")]
    pub salvage_bing_dust: u32,
    pub craft_cost_dust: u32,
    pub craft_cost_silver: u64,
    #[serde(default)]
    pub craft_grade_weight_wu: u16,
    #[serde(alias = "craft_grade_weight_c")]
    pub craft_grade_weight_ding: u16,
    #[serde(alias = "craft_grade_weight_b")]
    pub craft_grade_weight_bing: u16,
    #[serde(alias = "craft_grade_weight_a")]
    pub craft_grade_weight_yi: u16,
    #[serde(alias = "craft_grade_weight_s")]
    pub craft_grade_weight_jia: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SilverFaucetsConfig {
    pub star_mansions: u64,
    pub hexagram_trials: u64,
    pub five_peaks_purge: u64,
    pub taixu_labyrinth: u64,
    pub nine_heavens_tower_per_floor: u64,
    pub spirit_convoy_pvp: u64,
    pub dao_sparring: u64,
}
