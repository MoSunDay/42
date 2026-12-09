//! Domain error type for `game-core`, mapped 1-to-1 to `shared_proto::GameErrorCode`.

use shared_proto::GameErrorCode;
use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CoreError {
    #[error("unknown class: {0:?}")]
    UnknownClass(game_data::ClassId),
    #[error("unknown equipment slot: {0:?}")]
    UnknownEquipSlot(game_data::EquipSlot),
    #[error("unknown affix id: {0}")]
    UnknownAffix(String),
    #[error("unknown gem kind: {0:?}")]
    UnknownGem(game_data::GemKind),
    #[error("unknown pet archetype: {0}")]
    UnknownPetArchetype(String),
    #[error("unknown medicine id: {0}")]
    UnknownMedicine(String),
    #[error("unknown artifact id: {0}")]
    UnknownArtifact(String),
    #[error("unknown enlightenment school: {0:?}")]
    UnknownEnlightenmentSchool(game_data::EnlightenmentSchool),
    #[error("domain rule rejected ({code:?}): {message}")]
    RuleRejected {
        code: GameErrorCode,
        message: String,
    },
}

impl CoreError {
    pub fn rejected(code: GameErrorCode, message: impl Into<String>) -> Self {
        Self::RuleRejected {
            code,
            message: message.into(),
        }
    }

    pub fn error_code(&self) -> GameErrorCode {
        match self {
            Self::RuleRejected { code, .. } => *code,
            Self::UnknownPetArchetype(_) => GameErrorCode::PetNotFound,
            Self::UnknownMedicine(_) | Self::UnknownArtifact(_) | Self::UnknownAffix(_) => {
                GameErrorCode::ItemNotFound
            }
            _ => GameErrorCode::BadRequest,
        }
    }
}
