//! Wire protocol types for XianLife standalone life-skill system:
//! single-profession specialization, all-battle vigor updates, tradable 凝精灵符,
//! four-track leaderboards, anti-monopoly rank bonuses, and 仙坊代工委造 commissions.

use game_data::Grade;
use serde::{Deserialize, Serialize};

/// The four mutually-exclusive life-skill professions (`one per character`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WireLifeSkillKind {
    EquipForge,
    Alchemy,
    ArtifactCraft,
    BeastTaming,
}

/// Concrete crafting/taming operation dispatched by player or 仙坊代工 commission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WireLifeActionKind {
    ForgeEquip,
    BrewMedicine,
    CraftArtifact,
    RefineArtifactEssence,
    TameLearnBook,
    TameFusePets,
}

/// Leaderboard honor badge corresponding to the anti-monopoly bonus curve (`+0% .. +15%`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WireLifeRankBadge {
    #[default]
    Apprentice,
    BronzeArtisan,
    SilverCraftsman,
    InkJadeMaster,
    CyanJadeGrandmaster,
    CinnabarVirtuoso,
    PurpleGoldSage,
    GoldSovereign,
}

/// Lifecycle state for a dual-lock 仙坊代工委造 escrow order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WireCommissionStatus {
    Open,
    Completed,
    Cancelled,
    Expired,
}

/// Commemorative crafter stamp inscribed on high-grade (`Yi` / `Jia`) forged equipment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifeCraftInscriptionView {
    pub crafter_char_id: u64,
    pub crafter_name: String,
    pub badge: WireLifeRankBadge,
    pub season_rank: Option<u32>,
}

/// Character life-skill status snapshot synced on login, battle settlement & craft actions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifeProfileView {
    pub profession: Option<WireLifeSkillKind>,
    pub current_vigor: u32,
    pub max_vigor: u32,
    pub daily_vigor_gained: u32,
    pub daily_talisman_used: u32,
    pub daily_talisman_limit: u32,
    pub season_score: u64,
    pub lifetime_score: u64,
    pub total_crafts: u64,
    pub current_rank: Option<u32>,
    pub best_rank: Option<u32>,
    pub bonus_bps: u32,
    pub badge: WireLifeRankBadge,
    pub respec_ready_at_ms: Option<i64>,
    /// Settled 7-day cycle epoch currently published & active (None before first 7-day settlement).
    #[serde(default)]
    pub active_rank_epoch: Option<u32>,
    /// Published previous-cycle ranking score governing active `bonus_bps` and `badge`.
    #[serde(default)]
    pub active_rank_score: u64,
    /// Ongoing 7-day cycle live rank (informational preview; takes effect next cycle after 7-day reset).
    #[serde(default)]
    pub live_cycle_rank: Option<u32>,
}

impl Default for LifeProfileView {
    fn default() -> Self {
        Self {
            profession: None,
            current_vigor: 120,
            max_vigor: 1000,
            daily_vigor_gained: 0,
            daily_talisman_used: 0,
            daily_talisman_limit: 5,
            season_score: 0,
            lifetime_score: 0,
            total_crafts: 0,
            current_rank: None,
            best_rank: None,
            bonus_bps: 0,
            badge: WireLifeRankBadge::Apprentice,
            respec_ready_at_ms: None,
            active_rank_epoch: None,
            active_rank_score: 0,
            live_cycle_rank: None,
        }
    }
}

/// One row on any of the four independent leaderboards (`神匠/丹圣/天工/御灵榜`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifeRankEntryView {
    pub rank: u32,
    pub char_id: u64,
    pub char_name: String,
    pub season_score: u64,
    pub lifetime_score: u64,
    pub total_crafts: u64,
    pub bonus_bps: u32,
    pub badge: WireLifeRankBadge,
}

/// Paginated leaderboard response for one life-skill track.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifeLeaderboardView {
    pub kind: WireLifeSkillKind,
    pub page: u16,
    pub page_size: u16,
    pub total_ranked: u32,
    pub entries: Vec<LifeRankEntryView>,
    pub self_entry: Option<LifeRankEntryView>,
    pub next_rollover_epoch: u32,
    /// Fixed statistical cycle length in days (`7`).
    #[serde(default)]
    pub cycle_days: u8,
    /// Most recently published 7-day cycle epoch currently in effect (`None` during cycle 1).
    #[serde(default)]
    pub published_epoch: Option<u32>,
    /// Published results from the previous 7-day cycle currently taking effect throughout this cycle.
    #[serde(default)]
    pub published_entries: Vec<LifeRankEntryView>,
    /// Viewer's own published entry from the previous 7-day cycle (if ranked).
    #[serde(default)]
    pub published_self_entry: Option<LifeRankEntryView>,
}

/// Typed payload describing what a 仙坊代工委造 commission asks a master to perform.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LifeCommissionPayload {
    ForgeEquip {
        recipe_id: String,
        appearance_id: String,
    },
    BrewMedicine {
        recipe_id: String,
    },
    CraftArtifact {
        recipe_id: String,
        artifact_id: String,
    },
    RefineArtifactEssence {
        recipe_id: String,
    },
    TameLearnBook {
        pet_id: u64,
        low_skill_id: String,
        protected_skill_id: Option<String>,
    },
    TameFusePets {
        main_pet_id: u64,
        sub_pet_id: u64,
    },
}

/// Public or targeted 仙坊代工委造 order summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifeCommissionView {
    pub commission_id: u64,
    pub client_char_id: u64,
    pub client_name: String,
    pub target_crafter_char_id: Option<u64>,
    pub profession: WireLifeSkillKind,
    pub action: WireLifeActionKind,
    pub payload: LifeCommissionPayload,
    pub fee_silver: u64,
    pub vigor_cost: u32,
    pub status: WireCommissionStatus,
    pub expires_at_ms: i64,
    pub created_at_ms: i64,
}

/// Client -> Server commands for the entire XianLife subsystem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LifeCommand {
    QueryProfile,
    ChooseProfession {
        kind: WireLifeSkillKind,
    },
    RespecProfession {
        target: WireLifeSkillKind,
        confirmed: bool,
    },
    QueryLeaderboard {
        kind: WireLifeSkillKind,
        page: u16,
        page_size: u16,
    },
    ExecuteForgeEquip {
        recipe_id: String,
        appearance_id: String,
    },
    ExecuteBrewMedicine {
        recipe_id: String,
    },
    ExecuteCraftArtifact {
        recipe_id: String,
        artifact_id: String,
    },
    ExecuteRefineEssence {
        recipe_id: String,
    },
    ExecuteTameLearnBook {
        pet_id: u64,
        low_skill_id: String,
        protected_skill_id: Option<String>,
    },
    ExecuteTameFusePets {
        main_pet_id: u64,
        sub_pet_id: u64,
    },
    /// Convert surplus battle vigor into tradable 凝精灵符 (`item_vigor_talisman`).
    CraftVigorTalisman {
        count: u32,
    },
    /// Consume 凝精灵符 from inventory to restore vigor within daily anti-monopoly limit.
    UseVigorTalisman {
        count: u32,
    },
    CreateCommission {
        target_crafter_char_id: Option<u64>,
        fee_silver: u64,
        payload: LifeCommissionPayload,
    },
    AcceptCommission {
        commission_id: u64,
    },
    CancelCommission {
        commission_id: u64,
    },
    QueryCommissions {
        profession: Option<WireLifeSkillKind>,
        mine_only: bool,
    },
}

/// Server -> Client events emitted by the XianLife subsystem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LifeServerEvent {
    ProfileSnapshot(LifeProfileView),
    VigorChanged {
        delta: i32,
        current_vigor: u32,
        max_vigor: u32,
        reason: String,
        capped_at_max: bool,
    },
    TalismanCrafted {
        talismans_crafted: u32,
        vigor_spent: u32,
        silver_spent: u64,
        current_vigor: u32,
    },
    TalismanUsed {
        talismans_consumed: u32,
        vigor_restored: u32,
        current_vigor: u32,
        daily_remaining_uses: u32,
    },
    ActionResult {
        action: WireLifeActionKind,
        vigor_spent: u32,
        score_gained: u64,
        bonus_bps_applied: u32,
        result_grade: Option<Grade>,
        created_uid: Option<u64>,
        output_item_def_id: Option<String>,
        output_quantity: u32,
        double_yield_triggered: bool,
        summary: String,
        profile: LifeProfileView,
    },
    LeaderboardPage(LifeLeaderboardView),
    CommissionList {
        orders: Vec<LifeCommissionView>,
    },
    CommissionUpdated {
        order: LifeCommissionView,
        summary: String,
    },
}
