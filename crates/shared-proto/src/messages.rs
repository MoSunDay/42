//! Top-level C2S (`ClientMsg`) and S2C (`ServerMsg`) wire protocol enums.

use game_data::{ClassId, EnlightenmentSchool, EquipSlot, GemKind, Grade, ItemCategory, ItemSubCategory};
use serde::{Deserialize, Serialize};

use crate::pet_realm::PetRealmSpawnView;

use crate::appearance::HeroAppearance;
use crate::battle::*;
use crate::challenge_tier::{ChallengeTierCommand, ChallengeTierServerEvent};
use crate::chat::{ChatChannelKind, PartyRecruitCard};
use crate::errors::GameErrorCode;
use crate::inventory::{InventoryAction, InventoryView};
use crate::life_skill::{LifeCommand, LifeServerEvent};
use crate::guide::{GuideClientMsg, GuideServerMsg};
use crate::npc_bond::{NpcBondClientMsg, NpcBondServerMsg};
use crate::party::*;
use crate::types::*;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentEventKind {
    #[serde(alias = "JiaGradeDrop")]
    SGradeDrop,
    Ambush,
    WarCountdown,
    ChargeLow,
    GuildPing,
    QuotaDone,
    PetRealmHourlySpawn,
    WorldRecruitMatch,
    PartyUpdated,
}

impl AgentEventKind {
    /// Canonical Tiangan alias for top-tier 「甲品」 rare drop alert.
    pub const JIA_GRADE_DROP: Self = Self::SGradeDrop;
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
    /// Launch a real-time interactive turn-based PVE battle (`dao_sparring` | `star_mansion` | `tower_trial` | `hexagram_boss`).
    StartInteractiveBattle { encounter: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClientMsg {
    // Heartbeat & Auth
    Ping { client_time_ms: u64 },
    Register { username: String, password: String },
    Login { username: String, password: String },
    ResumeSession { token: String },
    CreateChar { name: String, class_id: ClassId },
    /// Create a plain-robed wanderer (`素白中衣 · 散修`) with custom gender, hairstyle & face sculpting;
    /// sect (`ClassId`) is chosen later inside the game world via `SelectSect`.
    CreateWanderer { name: String, appearance: HeroAppearance },
    /// Pledge allegiance to one of the Four Sects in-game, unlocking its passive, 6 core skills & 6 talent points.
    SelectSect { class_id: ClassId },
    /// Live-update customizable hairstyle/face appearance.
    UpdateAppearance { appearance: HeroAppearance },
    AllocateTalents { allocations: Vec<TalentAllocation> },

    // World & 50% PVP
    EnterMap { map_id: String },
    MoveTo { x: u16, y: u16 },
    InitiatePvp { target_char_id: u64 },
    Activity(ActivityCommand),

    // Equipment, Craft -> Identify, Burn (+10% / Elixir Renewal), Gems (>6 potential), Taixu Jade, Enlightenment
    EquipItem { item_id: u64 },
    UnequipItem { slot: EquipSlot },
    CraftEquipment { appearance_id: String },
    IdentifyEquipment { item_id: u64 },
    /// Sacrifice an identified Bing/Yi/Jia bag equipment into the persistent forge sacrifice pool (`打造祭炼`).
    SacrificeEquipmentForForge { item_id: u64 },
    BurnEquipment { item_id: u64, confirmed: bool },
    RenewEquipmentBurn { item_id: u64 },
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

    // 5-slot Summon Pets & Pet System v2 (Fusion / Upgrade Pill / Skill Book / Burn / Release)
    SetPetLoadout { pet_id: u64, loadout_slot: u8 },
    WashPetAptitude { pet_id: u64 },
    FusePets { main_pet_id: u64, sub_pet_id: u64 },
    UsePetUpgradePill { pet_id: u64 },
    LearnPetBook { pet_id: u64, skill_id: String },
    IgnitePetBurn { pet_id: u64, confirmed: bool },
    ReleasePet { pet_id: u64 },

    // Tiangan (丙/乙/甲) Free Market & Trading
    MarketQuery { grade_filter: Option<Grade>, keyword: Option<String> },
    MarketQueryFiltered {
        category: Option<ItemCategory>,
        sub_category: Option<ItemSubCategory>,
        item_def_id: Option<String>,
        grade_filter: Option<Grade>,
        min_price: Option<u64>,
        max_price: Option<u64>,
        keyword: Option<String>,
    },
    MarketListItem { item_id: u64, price_silver: u64 },
    MarketListStack { item_def_id: String, count: u32, unit_price_silver: u64 },
    MarketBuy { listing_id: u64 },
    MarketBuyQty { listing_id: u64, qty: Option<u32> },
    MarketCancel { listing_id: u64 },

    // Guild & Guild War
    Guild(GuildCommand),
    QueryGuildWar,

    // 5-member Party, Leader Trail Follow & Free Formation
    Party(PartyCommand),

    // Turn-Based Battle
    SubmitTurnCommand {
        battle_id: u64,
        turn: u16,
        char_cmd: TurnCommand,
        pet_cmd: Option<TurnCommand>,
    },
    /// Submit commands for multiple player-controlled units (hero, active pet, and PVE allies) in one turn.
    SubmitTeamTurnCommands {
        battle_id: u64,
        turn: u16,
        commands: Vec<(UnitRef, TurnCommand)>,
    },
    SetAutoCombat {
        preset: AutoCombatPreset,
    },
    /// Set, update, or clear a team-only battle tactical command mark (broadcast strictly within caller's side).
    SetBattleCommandMark {
        battle_id: u64,
        /// `None` clears all marks on the caller's side; `Some(unit)` targets one battlefield unit.
        target: Option<UnitRef>,
        /// `None` clears the target's mark; `Some(id)` applies a preset (`focus`/`seal`/`camp`/`pet`/`rage`/`hold`/`protect`/`med`/`cleanse`/`custom`).
        mark_id: Option<String>,
        /// Optional custom short tag (truncated server-side to <= 4 Unicode chars).
        custom_label: Option<String>,
    },
    /// Side leader authorizes or revokes a teammate as deputy battle commander.
    SetBattleDeputyCommander {
        battle_id: u64,
        deputy_char_id: u64,
        authorized: bool,
    },

    // Unified XianItem Inventory Container Protocol (`bag` / `warehouse` / `use` / `salvage` / `sort` / `open`)
    Inventory(InventoryAction),

    // XianLife Standalone Life-Skill, Vigor Talisman, Ranking & Commission Protocol
    Life(LifeCommand),

    // XianTier Unified Dialogue-Challenge Star Difficulty Protocol
    ChallengeTier(ChallengeTierCommand),

    // XianGuide Full-Lifecycle Newbie Guide, Quizzes & AI Coach Protocol
    Guide(GuideClientMsg),

    // Pet Progression Realm (L01 万灵栖境)
    QueryPetRealmStatus {
        map_id: String,
    },
    EngagePetRealmSpawn {
        spawn_id: u64,
    },
    UsePetLureIncense,

    // Agent CLI / Fleet event subscription
    SubscribeAgentEvents {
        kinds: Vec<AgentEventKind>,
    },

    // Persistent Remember-Account Token Protocol (zero plaintext password storage)
    IssueRememberToken {
        device_label: String,
    },
    LoginWithRememberToken {
        username: String,
        remember_token: String,
        rotate: bool,
    },
    RevokeRememberToken {
        remember_token: String,
    },

    // Unified Multi-Channel MMO Chat (`World` / `Party` / `Guild` / `Map`)
    SendChat {
        channel: ChatChannelKind,
        message: String,
    },

    // XianBond Humanized NPC Bonds, Daily 10-NPC Dialogue, Random PK Events & Party Invite
    NpcBond(NpcBondClientMsg),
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
    InventoryFeedback {
        summary: String,
        inventory: InventoryView,
    },

    // Pet System v2 feedback events
    PetFusionResult {
        new_pet: PetSnapshot,
        consumed_ids: [u64; 2],
        silver_balance: u64,
    },
    PetSkillUpgraded {
        pet_id: u64,
        from_skill_id: String,
        to_skill_id: String,
        old_grade: Grade,
        new_grade: Grade,
        new_rating_score: u16,
        remaining_pills: u32,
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

    // 5-member Party & Free Formation
    PartySnapshot(Option<PartySnapshot>),
    PartyInviteReceived(PartyInviteView),
    PartyList {
        parties: Vec<PartySummaryView>,
    },
    PartyEventNotice {
        message: String,
    },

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
    /// Team-private tactical command mark update (STRICTLY sent only to teammates on `side`, NEVER to opponents).
    BattleCommandMarkUpdated {
        battle_id: u64,
        side: BattleSide,
        marks: Vec<BattleCommandMarkEntry>,
        deputy_char_ids: Vec<u64>,
    },

    // Pet Progression Realm (L01 万灵栖境) status, hourly Bing+ spawn updates & capture notices
    PetRealmStatus {
        map_id: String,
        active_spawns: Vec<PetRealmSpawnView>,
        next_hourly_spawn_ms: u64,
        lure_expires_at_ms: Option<u64>,
        hidden_step_aura_pct: u8,
    },
    PetRealmSpawnUpdate {
        map_id: String,
        spawn: Option<PetRealmSpawnView>,
        notice: String,
    },
    PetCapturedNotice {
        pet: PetSnapshot,
        source: String,
        escrowed: bool,
    },

    // XianLife Standalone Life-Skill, Vigor Talisman, Ranking & Commission Events
    Life(LifeServerEvent),

    // XianTier Unified Dialogue-Challenge Star Difficulty Events
    ChallengeTier(ChallengeTierServerEvent),

    // XianGuide Newbie Guide Notifications, Quiz Feedback & Coach Reports
    Guide(GuideServerMsg),

    // High-value wakeup alert for OpenCoder Agent Loop
    AgentAlert {
        kind: AgentEventKind,
        summary: String,
        detail_json: String,
    },

    // Persistent Remember-Account Token Issued / Rotated / Revoked
    RememberTokenIssued {
        username: String,
        remember_token: String,
        expires_at_ms: i64,
    },
    RememberTokenRevoked {
        revoked: bool,
    },

    // Multi-Channel Chat Broadcast & Global Recruitment Directory
    ChatBroadcast {
        channel: ChatChannelKind,
        sender_char_id: u64,
        sender_name: String,
        sender_class: ClassId,
        message: String,
        sent_at_ms: i64,
        recruit_card: Option<PartyRecruitCard>,
    },
    GlobalRecruitList {
        recruits: Vec<PartyRecruitCard>,
    },

    // XianBond Humanized NPC Bonds, Random Events & Party Recruitment Events
    NpcBond(NpcBondServerMsg),
}
