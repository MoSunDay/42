//! Declarative `life_skills.toml` strong-typed schema & pure lookup helpers.

pub mod validate;

use game_data::GameData;
use serde::{Deserialize, Serialize};

use crate::error::LifeError;
use crate::ports::{
    BattleKind, FiveGradeWeights, LifeActionKind, LifeSkillKind, RankBadge,
};

/// Embedded canonical `life_skills.toml` rules bundled at compile time.
pub const EMBEDDED_LIFE_SKILLS_RULES_TOML: &str =
    include_str!("../../../game-data/data/life_skills.toml");

/// Embedded canonical `life_skill_recipes.toml` recipe catalog bundled at compile time.
pub const EMBEDDED_LIFE_SKILL_RECIPES_TOML: &str =
    include_str!("../../../game-data/data/life_skill_recipes.toml");

/// Pure helper merging rules TOML and recipes TOML into one canonical document.
pub fn embedded_life_skills_toml() -> String {
    format!("{EMBEDDED_LIFE_SKILLS_RULES_TOML}
{EMBEDDED_LIFE_SKILL_RECIPES_TOML}")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifeSkillSpec {
    pub vigor: VigorConfig,
    pub profession: ProfessionConfig,
    pub ranking: RankingConfig,
    pub equip_forge: EquipForgeConfig,
    pub alchemy: AlchemyConfig,
    pub artifact_craft: ArtifactCraftConfig,
    pub beast_taming: BeastTamingConfig,
    pub commission: CommissionConfig,
    pub recipes: Vec<LifeRecipeSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VigorConfig {
    pub min: u32,
    pub max: u32,
    pub starter: u32,
    pub offline_regen_per_hour: u32,
    pub pvp_quick_retreat_min_turns: u16,
    pub pvp_quick_retreat_floor_gain: u32,
    pub talisman: VigorTalismanConfig,
    pub battle_rules: Vec<BattleVigorRule>,
    pub pvp_same_opponent_decay: Vec<PvpOpponentDecayStep>,
    pub daily_gain_soft_caps: Vec<DailyGainSoftCapStep>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VigorTalismanConfig {
    pub item_def_id: String,
    pub craft_vigor_cost: u32,
    pub craft_silver_cost: u64,
    pub restore_vigor: u32,
    pub daily_use_limit: u32,
    pub grants_life_score: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleVigorRule {
    pub battle_kind: BattleKind,
    pub win_gain: u32,
    pub loss_penalty: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PvpOpponentDecayStep {
    pub max_wins_inclusive: u32,
    pub scale_bps: u32,
    pub floor_gain: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyGainSoftCapStep {
    pub max_daily_gained_exclusive: u32,
    pub scale_bps: u32,
    pub floor_gain: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfessionConfig {
    pub max_active_professions: u8,
    pub respec_cooldown_days: u32,
    pub respec_silver_cost: u64,
    pub clear_season_score_on_respec: bool,
}

const fn default_cycle_days() -> u32 {
    7
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankingConfig {
    #[serde(default = "default_cycle_days")]
    pub cycle_days: u32,
    pub epoch_rollover_retain_bps: u32,
    pub hard_cap_bps: u32,
    pub min_top1_bps: u32,
    pub max_top1_to_top10_gap_bps: u32,
    pub unranked_score_threshold: u64,
    pub unranked_scored_bonus_bps: u32,
    pub rookie_ramp_max_bps: u32,
    pub commission_score_bonus_bps: u32,
    pub tiers: Vec<RankBonusTier>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankBonusTier {
    pub min_rank: u32,
    pub max_rank: u32,
    pub bonus_bps: u32,
    pub badge: RankBadge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquipForgeConfig {
    pub base_wu_bps: u32,
    pub base_ding_bps: u32,
    pub base_bing_bps: u32,
    pub base_yi_bps: u32,
    pub base_jia_bps: u32,
    pub jia_shift_mult_bps: u32,
    pub yi_shift_mult_bps: u32,
    pub bing_shift_mult_bps: u32,
    pub max_jia_weight_bps: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlchemyConfig {
    pub combat_double_yield_base_bps: u32,
    pub combat_double_yield_bonus_scale_bps: u32,
    pub combat_double_yield_hard_cap_bps: u32,
    pub elixir_material_refund_base_bps: u32,
    pub elixir_material_refund_bonus_scale_bps: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactCraftConfig {
    pub base_initial_charges: u16,
    pub bonus_charge_scale_per_10k_bps: u16,
    pub max_bonus_initial_charges: u16,
    pub essence_extra_proc_scale_bps: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BeastTamingConfig {
    pub book_open_2_base_bps: u32,
    pub book_open_2_bonus_scale_bps: u32,
    pub book_open_3_base_bps: u32,
    pub book_open_3_bonus_scale_bps: u32,
    pub book_open_4_bonus_scale_bps: u32,
    pub protect_weight_reduction_mult_bps: u32,
    pub min_protected_slot_weight_bps: u32,
    pub fusion_aptitude_shift_scale_bps: u32,
    pub fusion_special_base_bps: u32,
    pub fusion_special_bonus_scale_bps: u32,
    pub fusion_special_hard_cap_bps: u32,
    pub fusion_general_bonus_scale_bps: u32,
    pub fusion_general_bonus_hard_cap_bps: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommissionConfig {
    pub market_tax_bps: u32,
    pub default_expire_hours: u32,
    pub min_fee_silver: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipeMaterialReq {
    pub item_id: String,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifeRecipeSpec {
    pub id: String,
    pub name: String,
    pub profession: LifeSkillKind,
    pub action: LifeActionKind,
    pub vigor_cost: u32,
    pub silver_cost: u64,
    pub score_tier_bps: u32,
    #[serde(default)]
    pub allow_double_yield: bool,
    #[serde(default)]
    pub output_medicine_id: Option<String>,
    #[serde(default)]
    pub output_artifact_id: Option<String>,
    #[serde(default)]
    pub output_item_id: Option<String>,
    #[serde(default)]
    pub materials: Vec<RecipeMaterialReq>,
}

/// Pure helper extracting base five-grade weights from `EquipForgeConfig`.
pub const fn equip_base_weights(cfg: &EquipForgeConfig) -> FiveGradeWeights {
    FiveGradeWeights {
        wu_bps: cfg.base_wu_bps,
        ding_bps: cfg.base_ding_bps,
        bing_bps: cfg.base_bing_bps,
        yi_bps: cfg.base_yi_bps,
        jia_bps: cfg.base_jia_bps,
    }
}

/// Parse TOML text without running invariant checks (used by negative validation tests).
pub fn parse_spec_unchecked(raw_toml: &str) -> Result<LifeSkillSpec, LifeError> {
    toml::from_str(raw_toml).map_err(|e| LifeError::SpecParse(e.to_string()))
}

/// Parse and strictly validate a `LifeSkillSpec` against redlines and `GameData` catalogs.
pub fn load_and_validate_spec(
    raw_toml: &str,
    data: &GameData,
) -> Result<LifeSkillSpec, LifeError> {
    let spec = parse_spec_unchecked(raw_toml)?;
    validate::validate_spec(&spec, data)?;
    Ok(spec)
}

/// Load and validate the compile-time embedded `life_skills.toml` against `GameData`.
pub fn load_embedded_spec(data: &GameData) -> Result<LifeSkillSpec, LifeError> {
    load_and_validate_spec(&embedded_life_skills_toml(), data)
}

/// Pure lookup for a battle vigor rule by `BattleKind`.
pub fn find_battle_vigor_rule(
    spec: &LifeSkillSpec,
    kind: BattleKind,
) -> Option<&BattleVigorRule> {
    spec.vigor.battle_rules.iter().find(|r| r.battle_kind == kind)
}

/// Pure lookup for a life-skill recipe by its canonical `id`.
pub fn find_recipe<'a>(spec: &'a LifeSkillSpec, recipe_id: &str) -> Option<&'a LifeRecipeSpec> {
    spec.recipes.iter().find(|r| r.id == recipe_id)
}
