//! Strongly-typed schema definitions for all 9 game configuration tables.

use serde::{Deserialize, Serialize};

/// Deterministic 4-tier quality rating (`C < B < A < S`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Grade {
    C,
    B,
    A,
    S,
}

impl Grade {
    /// Core economic redline: only Grade A and Grade S items are tradable.
    pub const fn is_tradable(self) -> bool {
        matches!(self, Self::A | Self::S)
    }

    pub const fn all() -> [Grade; 4] {
        [Grade::C, Grade::B, Grade::A, Grade::S]
    }
}

/// Unified 7-stat combat panel shared by characters and summon pets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatKind {
    Hp,
    Mp,
    Patk,
    Pdef,
    Matk,
    Mdef,
    Spd,
    CritPct,
    SealHitPct,
    SealResistPct,
    HealPct,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntRange {
    pub min: u32,
    pub max: u32,
}

impl IntRange {
    pub const fn contains(self, v: u32) -> bool {
        v >= self.min && v <= self.max
    }
}

// ============================================================================
// 1. Classes & Skills (`classes.toml`) — Zero skill points, all learned on creation
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClassId {
    Lingxu,   // 封系 · 灵虚宫
    Tianjian, // 物理 · 天剑阁
    Xuanlei,  // 法系 · 玄雷殿
    Jishi,    // 医生 · 济世谷
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillKind {
    Seal,
    PhysicalAttack,
    MagicAttack,
    Heal,
    Revive,
    Cleanse,
    Buff,
    Debuff,
    CounterStance,
    ChargeUp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetScope {
    EnemySingle,
    EnemyMulti,
    AllySingle,
    AllyMulti,
    AllyDeadSingle,
    AllyDeadAll,
    AllyAll,
    EnemyAll,
    SelfOnly,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassesConfig {
    pub character_base_aptitude: u16,
    /// All core class skills start unlocked at this rank (always 1; no level-grinding).
    pub default_skill_rank: u8,
    /// Fixed tactical build points granted equally to every character for route specialization.
    pub bonus_skill_points: u8,
    pub base_stat_constants: BaseStatConstants,
    pub classes: Vec<ClassSpec>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct BaseStatConstants {
    pub hp_per_aptitude: f32,
    pub mp_per_aptitude: f32,
    pub patk_per_aptitude: f32,
    pub pdef_per_aptitude: f32,
    pub matk_per_aptitude: f32,
    pub mdef_per_aptitude: f32,
    pub spd_per_aptitude: f32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ClassStatWeights {
    pub hp: f32,
    pub mp: f32,
    pub patk: f32,
    pub pdef: f32,
    pub matk: f32,
    pub mdef: f32,
    pub spd: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PassiveSpec {
    pub id: String,
    pub name: String,
    pub description: String,
    pub speed_bonus_pct: f32,
    pub seal_hit_first_turn_pct: f32,
    pub crit_bonus_pct: f32,
    pub magic_combo_pct: f32,
    pub heal_bonus_pct: f32,
    pub survive_fatal_once: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillSpec {
    pub id: String,
    pub name: String,
    pub kind: SkillKind,
    pub target: TargetScope,
    pub max_targets: u8,
    pub mp_cost: u32,
    pub power_pct: f32,
    pub hits: u8,
    pub speed_factor: f32,
    pub rest_after_use: bool,
    pub ignore_def_pct: f32,
    pub status_effect: Option<String>,
    pub status_turns: u8,
    /// `None` = core skill learned immediately at Rank 1; `Some(talent_id)` = branch-unlocked skill.
    #[serde(default)]
    pub required_talent: Option<String>,
    pub vfx_asset_id: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassTalentSpec {
    pub id: String,
    pub name: String,
    pub branch: String,
    pub max_rank: u8,
    #[serde(default)]
    pub exclusive_with: Vec<String>,
    #[serde(default)]
    pub unlocks_skill: Option<String>,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassSpec {
    pub id: ClassId,
    pub name: String,
    pub role_label: String,
    pub hero_asset_id: String,
    pub stat_weights: ClassStatWeights,
    pub passive: PassiveSpec,
    pub skills: Vec<SkillSpec>,
    pub talents: Vec<ClassTalentSpec>,
}

// ============================================================================
// 2. Equipment (`equipment.toml`) — 6 slots, C->S deterministic ranges
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EquipSlot {
    Weapon,
    Helmet,
    Armor,
    Necklace,
    Belt,
    Boots,
}

impl EquipSlot {
    pub const fn all() -> [EquipSlot; 6] {
        [
            EquipSlot::Weapon,
            EquipSlot::Helmet,
            EquipSlot::Armor,
            EquipSlot::Necklace,
            EquipSlot::Belt,
            EquipSlot::Boots,
        ]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EquipmentConfig {
    pub grade_affix_counts: GradeAffixCounts,
    pub slots: Vec<EquipSlotSpec>,
    pub affix_pool: Vec<AffixSpec>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct GradeAffixCounts {
    pub c: u8,
    pub b: u8,
    pub a: u8,
    pub s: u8,
}

impl GradeAffixCounts {
    pub const fn for_grade(self, grade: Grade) -> u8 {
        match grade {
            Grade::C => self.c,
            Grade::B => self.b,
            Grade::A => self.a,
            Grade::S => self.s,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GradeStatRanges {
    pub c: IntRange,
    pub b: IntRange,
    pub a: IntRange,
    pub s: IntRange,
}

impl GradeStatRanges {
    pub const fn for_grade(&self, grade: Grade) -> IntRange {
        match grade {
            Grade::C => self.c,
            Grade::B => self.b,
            Grade::A => self.a,
            Grade::S => self.s,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EquipSlotSpec {
    pub slot: EquipSlot,
    pub name: String,
    pub asset_id: String,
    pub primary_stat: StatKind,
    pub secondary_stat: StatKind,
    pub primary_ranges: GradeStatRanges,
    pub secondary_ranges: GradeStatRanges,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AffixSpec {
    pub id: String,
    pub name: String,
    pub stat: StatKind,
    pub ranges: GradeStatRanges,
}

// ============================================================================
// 3. Gems, Potential Activation & S-Grade Taixu Spirit Anchor Jade (`gems.toml`)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GemKind {
    Chiyang,    // 赤阳石 · 物攻
    Xuanling,   // 玄灵珠 · 法攻
    Xuantie,    // 玄铁晶 · 物防
    Biyu,       // 碧玉髓 · 法防
    Liufeng,    // 流风石 · 速度
    Changsheng, // 长生琥珀 · 气血
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GemsConfig {
    pub max_safe_level: u8,
    pub max_potential_level: u8,
    pub synth_ratio: u8,
    pub tradable_min_level: u8,
    pub potential_bonus_pct_by_level: Vec<PotentialLevelBonus>,
    pub spirit_anchor_jade: SpiritAnchorJadeSpec,
    pub gems: Vec<GemSpec>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PotentialLevelBonus {
    pub gem_level: u8,
    pub extra_main_stat_pct: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpiritAnchorJadeSpec {
    pub id: String,
    pub name: String,
    pub grade: Grade,
    pub asset_id: String,
    pub max_extensions: Option<u32>, // None = unlimited renewals
    pub source_maps: Vec<String>,
    pub source_activities: Vec<String>,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GemSpec {
    pub kind: GemKind,
    pub id: String,
    pub name: String,
    pub stat: StatKind,
    pub value_per_level: u32,
    pub allowed_slots: Vec<EquipSlot>,
    pub source_maps: Vec<String>,
    pub source_activities: Vec<String>,
    pub asset_id: String,
}

// ============================================================================
// 4. Enlightenment System (`enlightenment.toml`)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnlightenmentSchool {
    Yanyang,  // 炎阳
    Jifeng,   // 疾风
    Qinglian, // 青莲
    Youming,  // 幽冥
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnlightenmentConfig {
    pub stone_asset_id: String,
    pub schools: Vec<EnlightenmentSchoolSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResonanceBonus {
    pub pieces: u8,
    pub stat: StatKind,
    pub bonus_value: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnlightenmentSchoolSpec {
    pub school: EnlightenmentSchool,
    pub id: String,
    pub name: String,
    pub primary_stat: StatKind,
    pub ranges: GradeStatRanges,
    pub resonances: Vec<ResonanceBonus>,
    pub source_maps: Vec<String>,
    pub source_activities: Vec<String>,
}

// ============================================================================
// 5. Tactic Artifacts (`artifacts.toml`) — 24 original tactics, 10 slots
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactCategory {
    MajorTactic,
    Offensive,
    ControlCleanse,
    SpeedMod,
    StatMod,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtifactsConfig {
    pub max_equipped: usize,
    pub max_charges: u16,
    pub pvp_charge_cost_per_cast: u16,
    pub pve_charge_cost_per_cast: u16,
    pub recharge_by_grade: GradeRechargeValues,
    pub artifacts: Vec<ArtifactSpec>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct GradeRechargeValues {
    pub c: u16,
    pub b: u16,
    pub a: u16,
    pub s: u16,
}

impl GradeRechargeValues {
    pub const fn for_grade(self, g: Grade) -> u16 {
        match g {
            Grade::C => self.c,
            Grade::B => self.b,
            Grade::A => self.a,
            Grade::S => self.s,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtifactSpec {
    pub id: String,
    pub name: String,
    pub tactic_role: String,
    pub category: ArtifactCategory,
    pub min_grade: Grade,
    pub max_grade: Grade,
    pub rage_cost: u16,
    pub target: TargetScope,
    pub speed_factor: f32,
    pub effect_key: String,
    pub power_pct: f32,
    pub duration_turns: u8,
    pub source_maps: Vec<String>,
    pub source_activities: Vec<String>,
    pub asset_id: String,
}

// ============================================================================
// 6. World Maps (`maps.toml`) — 10 maps, strictly 50% PVP
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapsConfig {
    pub maps: Vec<MapSpec>,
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

// ============================================================================
// 7. 7 Daily-Capped Activities (`activities.toml`)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityNpcTier {
    None,
    Standard,
    Elite,
    HexagramSovereign,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivitiesConfig {
    pub activities: Vec<ActivitySpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivitySpec {
    pub id: String,
    pub name: String,
    pub daily_limit: u16,
    pub max_banked_charges: u16,
    pub failure_consumes_quota: bool,
    pub min_party_size: u8,
    pub max_party_size: u8,
    pub pvp_maps_only: bool,
    pub npc_ai_tier: ActivityNpcTier,
    pub allowed_maps: Vec<String>,
    pub reward_pool: Vec<String>,
    pub description: String,
}

// ============================================================================
// 8. Summon Pets (`pets.toml`) — Pure aptitude, no growth rate, strictly < human
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PetRole {
    SpeedSupport,  // 配速卡速灵兽（云灵团）
    TurtleTank,    // 龟速血耐灵兽（玄甲灵龟）
    MagicFinisher, // 高速法攻守尸灵兽（九尾仙狐）
    PhysicalBurst, // 单点爆发攻宠（苍渊幼螭）
    ShieldGuard,   // 护盾保护肉盾灵兽（墨玉玄傀）
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PetsConfig {
    pub max_loadout_slots: usize,
    pub max_battle_summons: u8,
    pub max_ratio_vs_geared_human: f32,
    pub stat_constants: BaseStatConstants,
    pub archetypes: Vec<PetArchetypeSpec>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PetRoleMultipliers {
    pub hp: f32,
    pub mp: f32,
    pub patk: f32,
    pub pdef: f32,
    pub matk: f32,
    pub mdef: f32,
    pub spd: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PetArchetypeSpec {
    pub id: String,
    pub name: String,
    pub role: PetRole,
    pub asset_id: String,
    pub traits: Vec<String>,
    pub aptitude_ranges: GradeStatRanges,
    pub role_multipliers: PetRoleMultipliers,
}

// ============================================================================
// 9. Medicine System (`medicines.toml`) — 4 categories, 10/battle, 25/50/75/100% decay
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MedicineCategory {
    HealHp,
    RestoreMp,
    CleanseSeal,
    CleanseDebuff,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MedicinesConfig {
    pub max_per_battle: u8,
    pub same_turn_free_uses: u8,
    pub same_turn_reduction_pct: Vec<u8>,
    pub medicines: Vec<MedicineSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MedicineSpec {
    pub id: String,
    pub name: String,
    pub category: MedicineCategory,
    pub grade: Grade,
    pub base_value: u32,
    pub can_revive: bool,
    pub source_maps: Vec<String>,
    pub source_activities: Vec<String>,
    pub asset_id: String,
}

// ============================================================================
// 10. Economy & Guild-War Consumption Model (`economy_model.toml`)
// ============================================================================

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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SalvageCraftConfig {
    pub salvage_c_dust: u32,
    pub salvage_b_dust: u32,
    pub craft_cost_dust: u32,
    pub craft_cost_silver: u64,
    pub craft_grade_weight_c: u16,
    pub craft_grade_weight_b: u16,
    pub craft_grade_weight_a: u16,
    pub craft_grade_weight_s: u16,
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
