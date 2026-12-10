//! Top-level C2S (`ClientMsg`) and S2C (`ServerMsg`) wire protocol enums.

use game_data::{ClassId, EnlightenmentSchool, GemKind, Grade};
use serde::{Deserialize, Serialize};

use crate::battle::*;
use crate::errors::GameErrorCode;
use crate::types::*;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentEventKind {
    SGradeDrop,
    Ambush,
    WarCountdown,
    ChargeLow,
    GuildPing,
    QuotaDone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuildCommand {
    Create { name: String },
    Apply { guild_id: u64 },
    Approve { char_id: u64 },
    Kick { char_id: u64 },
    SetRank { char_id: u64, rank: GuildRank },
    SetNotice { notice: String },
    Leave,
    Chat { message: String },
    SignupWar { target_map_id: String },
    Query,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActivityCommand {
    StartStarMansion { map_id: String, spawn_id: u64 },
    StartHexagramTrial { map_id: String, spawn_id: u64 },
    EnterFivePeaks,
    EnterTaixuLabyrinth,
    TaixuLabyrinthStep { x: u8, y: u8 },
    EnterNineHeavensTower { floor: u8 },
    StartSpiritConvoy { map_id: String },
    CompleteSpiritConvoy { convoy_id: u64 },
    StartDaoSparring,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClientMsg {
    // Heartbeat & Auth
    Ping { client_time_ms: u64 },
    Register { username: String, password: String },
    Login { username: String, password: String },
    ResumeSession { token: String },
    CreateChar { name: String, class_id: ClassId },
    AllocateTalents { allocations: Vec<TalentAllocation> },

    // World & 50% PVP
    EnterMap { map_id: String },
    MoveTo { x: u16, y: u16 },
    InitiatePvp { target_char_id: u64 },
    Activity(ActivityCommand),

    // Equipment, Gems (>6 potential), Taixu Spirit Anchor Jade, Enlightenment
    EquipItem { item_id: u64 },
    SynthGem { gem_kind: GemKind, level: u8 },
    SocketGem { equip_id: u64, gem_kind: GemKind, target_level: u8 },
    ActivatePotential { equip_id: u64, confirmed: bool },
    ApplySpiritAnchorJade { equip_id: u64 },
    EnlightenEquip { equip_id: u64, school: EnlightenmentSchool, stone_grade: Grade },
    SalvageBoundItem { item_id: u64 },

    // 10-slot Artifacts & Same-artifact Recharge
    EquipArtifact { item_id: u64, slot_idx: u8 },
    UnequipArtifact { slot_idx: u8 },
    RechargeArtifact { target_slot_idx: u8, sacrifice_item_id: u64 },

    // 5-slot Summon Pets
    SetPetLoadout { pet_id: u64, loadout_slot: u8 },
    WashPetAptitude { pet_id: u64 },

    // A+ Market & Trading
    MarketQuery { grade_filter: Option<Grade>, keyword: Option<String> },
    MarketListItem { item_id: u64, price_silver: u64 },
    MarketBuy { listing_id: u64 },
    MarketCancel { listing_id: u64 },

    // Guild & Guild War
    Guild(GuildCommand),
    QueryGuildWar,

    // Turn-Based Battle
    SubmitTurnCommand {
        battle_id: u64,
        turn: u16,
        char_cmd: TurnCommand,
        pet_cmd: Option<TurnCommand>,
    },
    SetAutoCombat {
        preset: AutoCombatPreset,
    },

    // Agent CLI / Fleet event subscription
    SubscribeAgentEvents {
        kinds: Vec<AgentEventKind>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerMsg {
    Pong { server_time_ms: u64 },
    Error { code: GameErrorCode, message: String },
    LoginOk { session_token: String, has_char: bool },
    CharSnapshot(Box<CharSnapshot>),

    // World & AOI
    MapEntered {
        map_id: String,
        is_pvp: bool,
        owner_guild_id: Option<u64>,
        owner_guild_name: Option<String>,
        entities: Vec<EntitySummary>,
    },
    AoiSync {
        map_id: String,
        entered: Vec<EntitySummary>,
        moved: Vec<(u64, u16, u16)>,
        left: Vec<u64>,
    },
    ActivityFeedback {
        activity_id: String,
        summary: String,
        rewards_summary: Vec<String>,
    },

    // Market
    MarketListings {
        listings: Vec<MarketListingView>,
    },
    MarketTradeOk {
        listing_id: u64,
        silver_balance: u64,
    },

    // Guild & Guild War
    GuildSnapshot(GuildInfoView),
    GuildChatBroadcast {
        sender_char_id: u64,
        sender_name: String,
        message: String,
    },
    GuildWarStatus {
        war_epoch: u32,
        stage: GuildWarStage,
        maps: Vec<GuildWarMapStanding>,
    },
    WarSettlement(WarSettlementReport),

    // Battle
    BattleStart(BattleSnapshot),
    BattleReconnect(BattleSnapshot),
    TurnResolution {
        battle_id: u64,
        turn: u16,
        events: Vec<BattleEvent>,
        snapshot: BattleSnapshot,
    },
    BattleEnd {
        battle_id: u64,
        winner: Option<BattleSide>,
        rewards_summary: Vec<String>,
    },

    // High-value wakeup alert for OpenCoder Agent Loop
    AgentAlert {
        kind: AgentEventKind,
        summary: String,
        detail_json: String,
    },
}
