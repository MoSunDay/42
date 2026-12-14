//! Strongly-typed domain errors for `crates/xianguide` with deterministic `GameErrorCode` mapping.

use shared_proto::GameErrorCode;
use thiserror::Error;

/// Pure domain error returned by all `xianguide` parsing, validation, and transition functions.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum GuideError {
    #[error("新手指引配置解析失败: {0}")]
    SpecParse(String),

    #[error("新手指引配置红线校验失败: {0}")]
    SpecInvariant(String),

    #[error("未知指引步骤标识: {0}")]
    UnknownStep(String),

    #[error("未知指引章节标识: {0}")]
    UnknownChapter(String),

    #[error("指引步骤尚未解锁: {0}")]
    StepLocked(String),

    #[error("指引步骤尚未达成完成条件: {0}")]
    StepNotCompleted(String),

    #[error("该指引步骤奖励已领取，不可重复领取: {0}")]
    RewardAlreadyClaimed(String),

    #[error("该指引步骤未配置教学防呆补给包: {0}")]
    StarterKitUnavailable(String),

    #[error("该步骤教学防呆补给包已领取，且当前不符合零银两补领条件: {0}")]
    StarterKitAlreadyClaimed(String),

    #[error("该步骤未配置反事实理解小测验: {0}")]
    QuizNotConfigured(String),

    #[error("问答标识不匹配：期望 {expected}，实际 {actual}")]
    QuizMismatch { expected: String, actual: String },

    #[error("问答选项索引越界：{option_idx}（合法范围 0..{option_count}）")]
    QuizInvalidOption {
        option_idx: usize,
        option_count: usize,
    },

    #[error("该问答已通过验证，无需重复提交: {0}")]
    QuizAlreadyPassed(String),

    #[error("跳过新手指引需要显式二次确认")]
    SkipConfirmationRequired,

    #[error("新手指引已处于跳过状态")]
    GuideAlreadySkipped,

    #[error("新手指引已毕业，无需再跳过")]
    GuideAlreadyGraduated,

    #[error("章节尚未解锁且指引未跳过，暂不可重温: {0}")]
    ChapterNotReplayable(String),

    #[error("AI 遥测样本红线校验失败: {0}")]
    TelemetryInvariant(String),
}

/// Pure deterministic mapper from `GuideError` to canonical wire `GameErrorCode`.
pub const fn error_code(err: &GuideError) -> GameErrorCode {
    match err {
        GuideError::SpecParse(_) | GuideError::SpecInvariant(_) => GameErrorCode::InternalError,
        GuideError::StepLocked(_) | GuideError::ChapterNotReplayable(_) => {
            GameErrorCode::GuideStepLocked
        }
        GuideError::StepNotCompleted(_) => GameErrorCode::GuideStepNotCompleted,
        GuideError::RewardAlreadyClaimed(_) => GameErrorCode::GuideRewardAlreadyClaimed,
        GuideError::StarterKitUnavailable(_) | GuideError::StarterKitAlreadyClaimed(_) => {
            GameErrorCode::GuideStarterKitUnavailable
        }
        GuideError::QuizNotConfigured(_)
        | GuideError::QuizMismatch { .. }
        | GuideError::QuizInvalidOption { .. } => GameErrorCode::GuideQuizInvalid,
        GuideError::SkipConfirmationRequired => GameErrorCode::GuideSkipConfirmationRequired,
        GuideError::QuizAlreadyPassed(_)
        | GuideError::GuideAlreadySkipped
        | GuideError::GuideAlreadyGraduated => GameErrorCode::IdempotencyConflict,
        GuideError::UnknownStep(_)
        | GuideError::UnknownChapter(_)
        | GuideError::TelemetryInvariant(_) => GameErrorCode::BadRequest,
    }
}
