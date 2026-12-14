//! Shared domain snapshots transmitted between server, Native/WASM clients, and Agent CLI.

use game_data::{ClassId, EnlightenmentSchool, EquipSlot, GemKind, Grade, MedicineCategory, PetRole};
use serde::{Deserialize, Serialize};

use crate::appearance::HeroAppearance;
use crate::inventory::{InventoryView, ItemContainer};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CombatStats {
    pub hp: u32,
    pub mp: u32,
    pub patk: u32,
    pub pdef: u32,
    pub matk: u32,
    pub mdef: u32,
    pub spd: u32,
    pub crit_pct: u16,
    pub seal_hit_pct: u16,
    pub seal_resist_pct: u16,
    pub heal_pct: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AffixRoll {
    pub affix_id: String,
    pub value: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnlightenmentView {
    pub school: EnlightenmentSchool,
    pub grade: Grade,
    pub value: u32,
}

const fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquipSnapshot {
    pub item_id: u64,
    #[serde(default)]
    pub item_def_id: String,
    pub slot: EquipSlot,
    pub name: String,
    pub grade: Grade,
    #[serde(default)]
    pub appearance_id: String,
    #[serde(default = "default_true")]
    pub identified: bool,
    pub primary_value: u32,
    pub secondary_value: u32,
    pub affixes: Vec<AffixRoll>,
    pub gem_kind: Option<GemKind>,
    pub gem_level: u8,
    pub potential_active: bool,
    pub activated_war_epoch: Option<u32>,
    pub extension_charges: u32, // Renewals granted by S-grade 太虚定灵玉
    #[serde(default)]
    pub burn_active: bool,
    #[serde(default)]
    pub burn_war_epoch: Option<u32>,
    #[serde(default)]
    pub burn_renewal_charges: u32, // Renewals granted by 九转续燃灵药
    #[serde(default)]
    pub burn_withered_epoch: Option<u32>,
    pub enlightenment: Option<EnlightenmentView>,
    pub tradable: bool,
    pub equipped: bool,
    #[serde(default)]
    pub container: ItemContainer,
    #[serde(default)]
    pub crafter_name: Option<String>,
    #[serde(default)]
    pub crafter_badge: Option<String>,
    /// Guaranteed minimum five-tier grade carried by an unidentified crafted blank via 打造祭炼.
    #[serde(default)]
    pub guaranteed_min_grade: Option<Grade>,
}

/// Maximum equipment forge sacrifice value (`4 甲 = 100`, where `1 丙 = 1`, `1 乙 = 5`, `1 甲 = 25`).
pub const FORGE_SACRIFICE_MAX_VALUE: u32 = 100;

/// Persistent per-character equipment forge sacrifice pool (`打造祭炼池`) synced inside `CharSnapshot`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeSacrificeSnapshot {
    pub bing_count: u32,
    pub yi_count: u32,
    pub jia_count: u32,
    /// Converted 5-base sacrifice value capped at `max_value` (`100` = 4 甲).
    pub sacrifice_value: u32,
    /// Maximum sacrifice value (`100` = 4 甲).
    pub max_value: u32,
    /// Guaranteed minimum grade (`None` / `Some(丙)` / `Some(乙)` / `Some(甲)`).
    pub guaranteed_min_grade: Option<Grade>,
}

impl Default for ForgeSacrificeSnapshot {
    fn default() -> Self {
        Self {
            bing_count: 0,
            yi_count: 0,
            jia_count: 0,
            sacrifice_value: 0,
            max_value: FORGE_SACRIFICE_MAX_VALUE,
            guaranteed_min_grade: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactSlotSnapshot {
    pub item_id: u64,
    #[serde(default)]
    pub item_def_id: String,
    pub artifact_id: String,
    pub grade: Grade,
    pub charges: u16,
    pub max_charges: u16,
    pub equipped_slot: Option<u8>, // 0..10 when equipped
    pub tradable: bool,
    #[serde(default)]
    pub container: ItemContainer,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetRatingBreakdown {
    pub aptitude_score: u16,
    pub skill_count_score: u16,
    pub skill_tier_score: u16,
    pub total_score: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetSnapshot {
    pub pet_id: u64,
    pub archetype_id: String,
    pub name: String,
    pub role: PetRole,
    pub grade: Grade,
    pub aptitude: u16,
    pub traits: Vec<String>,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub rating_score: u16,
    #[serde(default)]
    pub rating_breakdown: PetRatingBreakdown,
    #[serde(default = "default_pet_generation")]
    pub generation: u16,
    #[serde(default)]
    pub burn_active: bool,
    #[serde(default)]
    pub burn_war_epoch: Option<u32>,
    pub stats: CombatStats,
    pub loadout_slot: Option<u8>, // 0..20 when carried in battle loadout (0 = starter; max 5 summoned per battle)
    pub tradable: bool,
}

const fn default_pet_generation() -> u16 {
    1
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MedicineStack {
    pub medicine_id: String,
    pub category: MedicineCategory,
    pub grade: Grade,
    pub count: u32,
    pub tradable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GemStack {
    pub gem_kind: GemKind,
    pub level: u8,
    pub count: u32,
    pub tradable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyQuotaEntry {
    pub activity_id: String,
    pub used_today: u16,
    pub daily_limit: u16,
    pub banked_charges: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TalentAllocation {
    pub talent_id: String,
    pub rank: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetBookStack {
    pub skill_id: String,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterialStack {
    pub material_id: String,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharSnapshot {
    pub char_id: u64,
    pub name: String,
    pub class_id: ClassId,
    /// `false` for newly created plain-robed wanderers (`散修`) until they select a sect in-game.
    #[serde(default = "default_true")]
    pub sect_chosen: bool,
    pub hero_asset_id: String,
    /// Custom gender, hairstyle, hair/skin/eye pigments & 3D face-sculpting parameters.
    #[serde(default)]
    pub appearance: HeroAppearance,
    pub unlocked_skills: Vec<String>,
    pub skill_points_total: u8,
    pub talents: Vec<TalentAllocation>,
    pub stats: CombatStats,
    pub map_id: String,
    pub pos_x: u16,
    pub pos_y: u16,
    pub silver: u64,
    pub guild_id: Option<u64>,
    pub guild_name: Option<String>,
    pub equipment: Vec<EquipSnapshot>,
    pub artifacts: Vec<ArtifactSlotSnapshot>,
    pub pets: Vec<PetSnapshot>,
    pub gems: Vec<GemStack>,
    pub medicines: Vec<MedicineStack>,
    pub spirit_anchor_jades: u32,
    #[serde(default)]
    pub burn_renewal_elixirs: u32,
    #[serde(default)]
    pub crafting_materials: Vec<MaterialStack>,
    #[serde(default)]
    pub pet_upgrade_pills: u32,
    #[serde(default)]
    pub pet_skill_books: Vec<PetBookStack>,
    #[serde(default)]
    pub inventory: InventoryView,
    #[serde(default)]
    pub forge_sacrifice: ForgeSacrificeSnapshot,
    pub daily_quotas: Vec<DailyQuotaEntry>,
}

/// Compact 3D paper-doll appearance descriptor for one equipped slot,
/// synced live across AOI (`EntitySummary`) and Battle (`BattleUnitSnapshot`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EquippedAppearanceEntry {
    pub slot: EquipSlot,
    pub appearance_id: String,
    pub grade: Grade,
    #[serde(default)]
    pub burn_active: bool,
}

/// Pure helper extracting deterministically ordered equipped 3D appearances from a character's gear.
/// Returns an empty vector when unequipped (plain white under-robe `素白中衣`).
pub fn extract_equipped_appearances(equipment: &[EquipSnapshot]) -> Vec<EquippedAppearanceEntry> {
    let slot_order = |s: EquipSlot| -> u8 {
        match s {
            EquipSlot::Armor => 0,
            EquipSlot::Helmet => 1,
            EquipSlot::Weapon => 2,
            EquipSlot::Belt => 3,
            EquipSlot::Boots => 4,
            EquipSlot::Necklace => 5,
        }
    };
    let mut out: Vec<EquippedAppearanceEntry> = equipment
        .iter()
        .filter(|e| e.equipped && e.identified && !e.appearance_id.trim().is_empty())
        .map(|e| EquippedAppearanceEntry {
            slot: e.slot,
            appearance_id: e.appearance_id.clone(),
            grade: e.grade,
            burn_active: e.burn_active,
        })
        .collect();
    out.sort_by_key(|e| slot_order(e.slot));
    out
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntitySummary {
    pub char_id: u64,
    pub name: String,
    pub class_id: ClassId,
    #[serde(default = "default_true")]
    pub sect_chosen: bool,
    pub hero_asset_id: String,
    #[serde(default)]
    pub appearance: HeroAppearance,
    pub pos_x: u16,
    pub pos_y: u16,
    pub guild_id: Option<u64>,
    pub guild_name: Option<String>,
    pub is_map_owner_guild: bool,
    pub in_battle: bool,
    pub has_potential_aura: bool,
    #[serde(default)]
    pub party_id: Option<u64>,
    #[serde(default)]
    pub is_party_leader: bool,
    #[serde(default)]
    pub party_follow_index: Option<u8>,
    #[serde(default)]
    pub equipped_appearances: Vec<EquippedAppearanceEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MarketItemPayload {
    Equipment(EquipSnapshot),
    Artifact(ArtifactSlotSnapshot),
    Pet(PetSnapshot),
    Gem { gem_kind: GemKind, level: u8, count: u32 },
    SpiritAnchorJade { count: u32 },
    EnlightenmentStone { school: EnlightenmentSchool, grade: Grade, count: u32 },
    Medicine { medicine_id: String, grade: Grade, count: u32 },
    /// Unified canonical stackable item payload (crafting materials, elixirs, pet books, containers, etc.).
    Stack { item_def_id: String, count: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketListingView {
    pub listing_id: u64,
    pub seller_char_id: u64,
    pub seller_name: String,
    pub grade: Grade,
    pub price_silver: u64,
    #[serde(default)]
    pub item_def_id: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub sub_category: String,
    pub item: MarketItemPayload,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuildRank {
    Leader,
    ViceLeader,
    WarCaptain,
    Member,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuildMemberView {
    pub char_id: u64,
    pub name: String,
    pub class_id: ClassId,
    pub rank: GuildRank,
    pub online: bool,
    pub war_merit: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuildInfoView {
    pub guild_id: u64,
    pub name: String,
    pub notice: String,
    pub owned_maps: Vec<String>,
    pub members: Vec<GuildMemberView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuildWarStage {
    Idle,
    Registration,
    Preparation,
    ActiveBattle,
    Settling,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuildWarMapStanding {
    pub map_id: String,
    pub current_owner_guild_id: Option<u64>,
    pub standings: Vec<(u64, String, u32)>, // (guild_id, guild_name, points)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PotentialSettlementItem {
    pub item_id: u64,
    pub owner_char_id: u64,
    pub equip_name: String,
    pub destroyed: bool,
    pub remaining_extensions: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetBurnSettlementItem {
    pub pet_id: u64,
    pub owner_char_id: u64,
    pub pet_name: String,
    pub grade: Grade,
    pub destroyed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquipBurnSettlementItem {
    pub item_id: u64,
    pub owner_char_id: u64,
    pub equip_name: String,
    pub withered: bool,
    pub remaining_renewals: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarSettlementReport {
    pub war_epoch: u32,
    pub map_winners: Vec<(String, u64, String)>, // (map_id, guild_id, guild_name)
    pub destroyed_count: u32,
    pub extended_count: u32,
    pub personal_items: Vec<PotentialSettlementItem>,
    #[serde(default)]
    pub destroyed_pets_count: u32,
    #[serde(default)]
    pub personal_pets: Vec<PetBurnSettlementItem>,
    #[serde(default)]
    pub withered_burn_count: u32,
    #[serde(default)]
    pub renewed_burn_count: u32,
    #[serde(default)]
    pub personal_burn_items: Vec<EquipBurnSettlementItem>,
}
