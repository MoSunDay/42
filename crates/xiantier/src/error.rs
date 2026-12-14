//! Typed domain errors for `crates/xiantier` and pure mapping to `shared_proto::GameErrorCode`.

use game_data::{ChallengeStar, DialogueChallengeKind};
use shared_proto::GameErrorCode;
use thiserror::Error;

/// Domain error returned by pure XianTier validation and synthesis functions.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TierError {
    #[error("未知挑战星级：{0}")]
    UnknownStarToken(String),

    #[error("未找到星级 {0:?} 的声明式规则配置")]
    MissingTierSpec(ChallengeStar),

    #[error("未找到对话挑战 {0:?} 的注册绑定")]
    MissingChallengeBinding(DialogueChallengeKind),

    #[error("挑战「{kind:?}」不支持星级 {requested:?}（允许区间：{min:?}..={max:?}）")]
    StarOutOfRange {
        kind: DialogueChallengeKind,
        requested: ChallengeStar,
        min: ChallengeStar,
        max: ChallengeStar,
    },

    #[error("多关副本已锁定星级 {locked:?}，禁止中途切换为 {attempted:?}")]
    MultiStageStarLocked {
        locked: ChallengeStar,
        attempted: ChallengeStar,
    },

    #[error("稀缺至宝倍率 {bps} bps 超出防通胀硬上限 {cap_bps} bps")]
    RareMultiplierCapExceeded { bps: u32, cap_bps: u32 },

    #[error("未知灵兽原型 ID：{0}")]
    UnknownPetArchetype(String),
}

/// Pure error-to-protocol-code projection for server gateways and CLI diagnostics.
pub const fn error_code(err: &TierError) -> GameErrorCode {
    match err {
        TierError::UnknownStarToken(_)
        | TierError::StarOutOfRange { .. }
        | TierError::MultiStageStarLocked { .. }
        | TierError::UnknownPetArchetype(_) => GameErrorCode::BadRequest,
        TierError::MissingTierSpec(_)
        | TierError::MissingChallengeBinding(_)
        | TierError::RareMultiplierCapExceeded { .. } => GameErrorCode::InternalError,
    }
}
