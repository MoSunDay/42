//! Strongly-typed domain errors for `crates/xianlife` with deterministic mapping to `GameErrorCode`.

use shared_proto::GameErrorCode;
use thiserror::Error;

/// Pure domain error returned by all `xianlife` validation and transition functions.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LifeError {
    #[error("生活技能配置解析失败: {0}")]
    SpecParse(String),

    #[error("生活技能配置红线校验失败: {0}")]
    SpecInvariant(String),

    #[error("角色已学习生活技能（{current}），每人仅可专精一种生活技能")]
    ProfessionAlreadyLearned { current: String },

    #[error("角色尚未学习任何生活技能")]
    ProfessionNotLearned,

    #[error("生活技能专精不匹配：需要 {required}，当前为 {actual}")]
    ProfessionMismatch { required: String, actual: String },

    #[error("目标转修专精与当前专精相同")]
    RespecSameProfession,

    #[error("生活技能转修冷却中，剩余 {remaining_secs} 秒")]
    RespecOnCooldown { remaining_secs: u64 },

    #[error("精力不足：需要 {required} 点，当前仅 {available} 点")]
    InsufficientVigor { required: u32, available: u32 },

    #[error("精力已达上限（{max_vigor}），无需再使用凝精灵符")]
    VigorAlreadyFull { max_vigor: u32 },

    #[error("今日使用凝精灵符次数已达上限（{used}/{daily_limit} 张）")]
    DailyTalismanLimitReached { used: u32, daily_limit: u32 },

    #[error("银两不足：需要 {required}，当前仅 {available}")]
    InsufficientSilver { required: u64, available: u64 },

    #[error("材料或物品不足：{item_id} 需要 {required}，当前仅 {available}")]
    InsufficientItem {
        item_id: String,
        required: u32,
        available: u32,
    },

    #[error("未知配方或外观标识: {0}")]
    UnknownRecipe(String),

    #[error("非法数量或参数: {0}")]
    InvalidInput(String),

    #[error("仙坊代工订单不存在或状态无效: {0}")]
    InvalidCommissionState(String),

    #[error("代工订单不可由委托人本人承接")]
    SelfCommissionForbidden,

    #[error("非定向指定工匠，无权承接此代工订单")]
    CommissionTargetMismatch,

    #[error("目标灵兽处于禁止操作状态: {0}")]
    PetOperationRejected(String),
}

/// Pure mapper from `LifeError` to canonical wire `GameErrorCode`.
/// Dedicated `GameErrorCode::Life*` variants will be wired in Todo 1.4 without breaking callers.
pub const fn error_code(err: &LifeError) -> GameErrorCode {
    match err {
        LifeError::SpecParse(_) | LifeError::SpecInvariant(_) => GameErrorCode::InternalError,
        LifeError::ProfessionAlreadyLearned { .. } => GameErrorCode::LifeProfessionAlreadyLearned,
        LifeError::ProfessionNotLearned => GameErrorCode::LifeProfessionNotLearned,
        LifeError::ProfessionMismatch { .. } => GameErrorCode::LifeProfessionMismatch,
        LifeError::RespecOnCooldown { .. } => GameErrorCode::LifeRespecOnCooldown,
        LifeError::InsufficientVigor { .. } => GameErrorCode::InsufficientVigor,
        LifeError::VigorAlreadyFull { .. } => GameErrorCode::VigorAlreadyFull,
        LifeError::DailyTalismanLimitReached { .. } => GameErrorCode::DailyTalismanLimitReached,
        LifeError::InsufficientSilver { .. } | LifeError::InsufficientItem { .. } => {
            GameErrorCode::InsufficientCurrency
        }
        LifeError::InvalidCommissionState(_) => GameErrorCode::CommissionLockedOrExpired,
        LifeError::RespecSameProfession
        | LifeError::UnknownRecipe(_)
        | LifeError::InvalidInput(_)
        | LifeError::SelfCommissionForbidden
        | LifeError::CommissionTargetMismatch
        | LifeError::PetOperationRejected(_) => GameErrorCode::BadRequest,
    }
}
