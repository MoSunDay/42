//! Canonical domain & redline error codes shared across server, clients, and CLI.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GameErrorCode {
    // Auth & character
    AuthFailed,
    InvalidToken,
    DuplicateLogin,
    CharacterAlreadyExists,
    CharacterNotFound,
    InvalidTalentAllocation,

    // Map & 50% PVP + territory owner one-way challenge privilege
    MapNotFound,
    SafeZoneNoPvp,
    SameGuildProtected,
    TargetIsMapOwnerProtected,
    TargetNotInSameMap,
    TargetBusyInBattle,

    // Equipment, Gems (>6 potential gate), Taixu Spirit Anchor Jade, Enlightenment
    ItemNotFound,
    InvalidSlotForGem,
    PotentialActivationRequired,
    PotentialAlreadyActive,
    PotentialConfirmationRequired,
    MaxGemLevelReached,
    InsufficientGems,
    NotPotentialEquipment,
    InsufficientSpiritAnchorJade,
    InsufficientEnlightenmentStone,

    // Tiangan Trading redline (丙/乙/甲可交易，戊/丁绑定不可交易)
    #[serde(alias = "GradeBelowYiTradeForbidden", alias = "GradeBelowBingTradeForbidden")]
    GradeBelowATradeForbidden,
    ListingNotFound,
    ListingAlreadySold,
    InsufficientCurrency,
    ItemLockedInTrade,

    // 10-slot Tactic Artifacts & PVP charges
    ArtifactSlotLimitReached,
    DuplicateArtifactEquipped,
    ArtifactOutOfCharges,
    ArtifactChargeFull,
    ArtifactMismatchForRecharge,
    InsufficientRage,

    // Pets (5 loadout / 5 battle summons)
    PetNotFound,
    PetLoadoutLimitReached,
    BattleSummonLimitReached,
    PetAlreadyDefeated,
    TargetNotCapturable,
    PetRosterFull,
    PetRealmSpawnUnavailable,

    // Medicines (10/battle limit) & battle validation
    BattleNotFound,
    BattleMedicineLimitReached,
    InsufficientMedicines,
    InsufficientMp,
    UnitSealed,
    UnitResting,
    InvalidTarget,

    // Daily activities & guilds
    DailyQuotaExhausted,
    ActivityRequiresPvpMap,
    GuildNotFound,
    GuildNameTaken,
    AlreadyInGuild,
    GuildPermissionDenied,
    GuildActionBlockedDuringWar,
    GuildWarNotInStage,

    // 5-member Party, Trail Follow & Free Formation
    AlreadyInParty,
    NotInParty,
    PartyNotFound,
    PartyFull,
    NotPartyLeader,
    PartyLockedInBattle,
    PartyFollowerCannotMove,
    PartyInviteNotFound,
    FormationPositionOverlap,
    FormationPositionOutOfBounds,
    PartyCrossMapBlocked,

    // XianLife independent life-skill, vigor & commission domain errors
    LifeProfessionAlreadyLearned,
    LifeProfessionNotLearned,
    LifeProfessionMismatch,
    LifeRespecOnCooldown,
    InsufficientVigor,
    VigorAlreadyFull,
    DailyTalismanLimitReached,
    CommissionNotFound,
    CommissionLockedOrExpired,

    // XianGuide newbie guide, quiz, starter-kit & replay domain errors
    GuideStepLocked,
    GuideStepNotCompleted,
    GuideRewardAlreadyClaimed,
    GuideStarterKitUnavailable,
    GuideQuizInvalid,
    GuideSkipConfirmationRequired,

    // Infra
    RateLimited,
    BadRequest,
    InternalError,

    // Protocol consistency, client upgrade, session invalidation & idempotency
    ProtocolMismatch,
    ClientUpgradeRequired,
    SessionInvalidated,
    IdempotencyConflict,
}

impl GameErrorCode {
    /// Canonical Tiangan alias for below-tradable-tier (`戊/丁` bound) market rejection.
    pub const GRADE_BELOW_TRADABLE: Self = Self::GradeBelowATradeForbidden;
}
