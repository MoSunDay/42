//! Immutable host-adapter Port/DTO contracts for `crates/xianlife`.
//!
//! Host crates (`game-server`, `game-client`, `sim-bench`) pass plain immutable values
//! into `xianlife` pure functions and receive deterministic outcome values back,
//! keeping domain rules 100% decoupled from persistence, transport, and rendering.

use game_data::Grade;
use serde::{Deserialize, Serialize};

/// The four mutually-exclusive life-skill professions (one per character).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifeSkillKind {
    /// 打造装备（神匠）
    EquipForge,
    /// 炼丹（丹师）
    Alchemy,
    /// 炼器·法器（天工）
    ArtifactCraft,
    /// 训兽·打书与炼妖（御灵）
    BeastTaming,
}

/// Canonical stable key for persistence & telemetry.
pub const fn life_skill_key(kind: LifeSkillKind) -> &'static str {
    match kind {
        LifeSkillKind::EquipForge => "equip_forge",
        LifeSkillKind::Alchemy => "alchemy",
        LifeSkillKind::ArtifactCraft => "artifact_craft",
        LifeSkillKind::BeastTaming => "beast_taming",
    }
}

/// Human-readable Guofeng display title for each life skill track.
pub const fn life_skill_title(kind: LifeSkillKind) -> &'static str {
    match kind {
        LifeSkillKind::EquipForge => "打造装备·神匠",
        LifeSkillKind::Alchemy => "炼丹·丹师",
        LifeSkillKind::ArtifactCraft => "炼器(法器)·天工",
        LifeSkillKind::BeastTaming => "训兽(打书/炼妖)·御灵",
    }
}

/// Complete list of all 4 life-skill professions in canonical order.
pub const ALL_LIFE_SKILLS: [LifeSkillKind; 4] = [
    LifeSkillKind::EquipForge,
    LifeSkillKind::Alchemy,
    LifeSkillKind::ArtifactCraft,
    LifeSkillKind::BeastTaming,
];

/// Every combat modality in 《仙盟斩道》 routed into unified vigor settlement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BattleKind {
    GuildWar,
    SpiritConvoyPvp,
    PvpWild,
    HexagramTrials,
    StarMansions,
    FivePeaksPurge,
    TaixuLabyrinth,
    NineHeavensTower,
    DaoSparring,
    InteractivePve,
    PetRealmAmbush,
    PetRealmHourlyBoss,
}

/// Returns `true` when `kind` is a player-vs-player engagement subject to anti-win-trading rules.
pub const fn is_pvp_battle_kind(kind: BattleKind) -> bool {
    matches!(
        kind,
        BattleKind::GuildWar | BattleKind::SpiritConvoyPvp | BattleKind::PvpWild
    )
}

/// Leaderboard honor tier badge derived from rank and seasonal score.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RankBadge {
    Apprentice,
    BronzeArtisan,
    SilverCraftsman,
    InkJadeMaster,
    CyanJadeGrandmaster,
    CinnabarVirtuoso,
    PurpleGoldSage,
    GoldSovereign,
}

/// Immutable per-character vigor & daily window state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct VigorState {
    pub current_vigor: u32,
    pub daily_vigor_gained: u32,
    pub daily_vigor_day_key: u32,
    pub daily_talisman_used: u32,
    pub daily_talisman_day_key: u32,
}

/// Input event describing one finished battle for a single participating character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleVigorEvent {
    pub battle_id: u64,
    pub char_id: u64,
    pub opponent_char_id: Option<u64>,
    pub battle_kind: BattleKind,
    pub won: bool,
    pub total_turns: u16,
    pub loser_retreated: bool,
    pub same_opponent_wins_24h: u32,
    pub current_day_key: u32,
}

/// Deterministic result of settling one battle's vigor impact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleVigorOutcome {
    pub next_state: VigorState,
    pub actual_delta: i32,
    pub capped_at_max: bool,
    pub suspicious_win_trade: bool,
}

/// Result of converting surplus vigor into tradable 凝精灵符 (`item_vigor_talisman`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct VigorTalismanCraftOutcome {
    pub next_state: VigorState,
    pub vigor_spent: u32,
    pub silver_spent: u64,
    pub talismans_crafted: u32,
}

/// Result of consuming 凝精灵符 (`item_vigor_talisman`) to restore vigor within daily cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct VigorTalismanUseOutcome {
    pub next_state: VigorState,
    pub talismans_consumed: u32,
    pub vigor_restored: u32,
    pub daily_remaining_uses: u32,
}

/// Immutable character life-skill profile persisted via host adapter.
///
/// Dual-score & 7-day cycle publication semantics:
/// - `lifetime_score` (**总积分**): permanent cumulative score, never cleared on 7-day reset.
/// - `season_score` (**排行积分**): current 7-day statistical cycle score, reset to `0` every 7 days.
/// - `active_rank_epoch` / `active_rank` / `active_rank_score`: settled & published results from the
///   previous 7-day cycle that govern this character's active quality bonus throughout the new cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LifeProfile {
    pub char_id: u64,
    pub profession: Option<LifeSkillKind>,
    pub vigor: VigorState,
    pub season_score: u64,
    pub lifetime_score: u64,
    pub total_crafts: u64,
    pub best_rank: Option<u32>,
    pub last_respec_at_ms: Option<i64>,
    #[serde(default)]
    pub active_rank_epoch: Option<u32>,
    #[serde(default)]
    pub active_rank: Option<u32>,
    #[serde(default)]
    pub active_rank_score: u64,
}

/// Normalized anti-monopoly rank bonus output (`bonus_bps` strictly clamped `<= 1500`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankBonusProfile {
    pub rank: Option<u32>,
    pub season_score: u64,
    pub bonus_bps: u32,
    pub badge: RankBadge,
}

/// Raw leaderboard ledger row fed into deterministic sorting & epoch rollover.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankLedgerRow {
    pub char_id: u64,
    pub char_name: String,
    pub profession: LifeSkillKind,
    pub season_score: u64,
    pub lifetime_score: u64,
    pub total_crafts: u64,
    pub best_rank: Option<u32>,
}

/// Ranked leaderboard entry annotated with its live bonus profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankedEntry {
    pub rank: u32,
    pub row: RankLedgerRow,
    pub bonus: RankBonusProfile,
}

/// Fixed-point five-tier Tiangan weights summing to `10_000 bps` (`戊/丁/丙/乙/甲`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FiveGradeWeights {
    pub wu_bps: u32,
    pub ding_bps: u32,
    pub bing_bps: u32,
    pub yi_bps: u32,
    pub jia_bps: u32,
}

/// Pure helper returning the total basis points across all 5 grades.
pub const fn total_grade_weight_bps(w: FiveGradeWeights) -> u32 {
    w.wu_bps + w.ding_bps + w.bing_bps + w.yi_bps + w.jia_bps
}

/// Ordered array pairing each `Grade` with its weight for deterministic sampling.
pub const fn grade_weight_pairs(w: FiveGradeWeights) -> [(Grade, u32); 5] {
    [
        (Grade::Wu, w.wu_bps),
        (Grade::Ding, w.ding_bps),
        (Grade::Bing, w.bing_bps),
        (Grade::Yi, w.yi_bps),
        (Grade::Jia, w.jia_bps),
    ]
}

/// Commemorative crafter inscription stamped onto high-grade (`Yi`/`Jia`) equipment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CraftInscription {
    pub crafter_char_id: u64,
    pub crafter_name: String,
    pub badge: RankBadge,
    pub season_rank: Option<u32>,
}

/// Context passed into any of the four craft/taming pure functions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CraftContext {
    pub crafter_profile: LifeProfile,
    pub crafter_name: String,
    pub bonus: RankBonusProfile,
    pub is_commission: bool,
    pub seed: u64,
}

/// Action kinds supported by direct crafting and 仙坊代工委造 commissions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifeActionKind {
    ForgeEquip,
    BrewMedicine,
    CraftArtifact,
    RefineArtifactEssence,
    TameLearnBook,
    TameFusePets,
}

/// Maps every `LifeActionKind` to its owning single-profession `LifeSkillKind`.
pub const fn required_profession_for_action(action: LifeActionKind) -> LifeSkillKind {
    match action {
        LifeActionKind::ForgeEquip => LifeSkillKind::EquipForge,
        LifeActionKind::BrewMedicine => LifeSkillKind::Alchemy,
        LifeActionKind::CraftArtifact | LifeActionKind::RefineArtifactEssence => {
            LifeSkillKind::ArtifactCraft
        }
        LifeActionKind::TameLearnBook | LifeActionKind::TameFusePets => LifeSkillKind::BeastTaming,
    }
}

/// Lifecycle state for a 仙坊代工委造 escrow commission order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommissionStatus {
    Open,
    Completed,
    Cancelled,
    Expired,
}

/// Immutable 仙坊代工委造 order header validated by `commission.rs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommissionOrder {
    pub commission_id: u64,
    pub client_char_id: u64,
    pub target_crafter_char_id: Option<u64>,
    pub profession: LifeSkillKind,
    pub action: LifeActionKind,
    pub fee_silver: u64,
    pub status: CommissionStatus,
    pub expires_at_ms: i64,
}
