//! Shared domain snapshots transmitted between server, Native/WASM clients, and Agent CLI.

use game_data::{ClassId, EnlightenmentSchool, EquipSlot, GemKind, Grade, MedicineCategory, PetRole};
use serde::{Deserialize, Serialize};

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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquipSnapshot {
    pub item_id: u64,
    pub slot: EquipSlot,
    pub name: String,
    pub grade: Grade,
    pub primary_value: u32,
    pub secondary_value: u32,
    pub affixes: Vec<AffixRoll>,
    pub gem_kind: Option<GemKind>,
    pub gem_level: u8,
    pub potential_active: bool,
    pub activated_war_epoch: Option<u32>,
    pub extension_charges: u32, // Renewals granted by S-grade 太虚定灵玉
    pub enlightenment: Option<EnlightenmentView>,
    pub tradable: bool,
    pub equipped: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactSlotSnapshot {
    pub item_id: u64,
    pub artifact_id: String,
    pub grade: Grade,
    pub charges: u16,
    pub max_charges: u16,
    pub equipped_slot: Option<u8>, // 0..10 when equipped
    pub tradable: bool,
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
    pub stats: CombatStats,
    pub loadout_slot: Option<u8>, // 0..5 when in battle loadout (0 = starter)
    pub tradable: bool,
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
pub struct CharSnapshot {
    pub char_id: u64,
    pub name: String,
    pub class_id: ClassId,
    pub hero_asset_id: String,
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
    pub daily_quotas: Vec<DailyQuotaEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntitySummary {
    pub char_id: u64,
    pub name: String,
    pub class_id: ClassId,
    pub hero_asset_id: String,
    pub pos_x: u16,
    pub pos_y: u16,
    pub guild_id: Option<u64>,
    pub guild_name: Option<String>,
    pub is_map_owner_guild: bool,
    pub in_battle: bool,
    pub has_potential_aura: bool,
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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketListingView {
    pub listing_id: u64,
    pub seller_char_id: u64,
    pub seller_name: String,
    pub grade: Grade,
    pub price_silver: u64,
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
pub struct WarSettlementReport {
    pub war_epoch: u32,
    pub map_winners: Vec<(String, u64, String)>, // (map_id, guild_id, guild_name)
    pub destroyed_count: u32,
    pub extended_count: u32,
    pub personal_items: Vec<PotentialSettlementItem>,
}
