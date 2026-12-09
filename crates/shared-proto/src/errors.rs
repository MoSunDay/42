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

    // A+ Trading redline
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

    // Infra
    RateLimited,
    BadRequest,
    InternalError,
}
