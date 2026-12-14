//! Pure-functional Beast Taming engine (`训兽·御灵`: Pet Book Learning + Pet Fusion).
//!
//! Submodules split strictly by functional responsibility (`<= 400` lines each):
//! - `book`: 御灵铭书 · 宠物打书（温和开格提升 + 非锁死护心权重保护）
//! - `fusion`: 百兽炼妖 · 宠物合宠（天资温和上移 + 特技/一般技反垄断遗传上浮）

pub mod book;
pub mod fusion;

pub use book::{
    execute_tame_learn_book, preview_book_taming, BookTamingOutcome, BookTamingPreview,
    RECIPE_TAME_LEARN_BOOK,
};
pub use fusion::{
    execute_tame_fuse_pets, preview_pet_fusion, PetFusionOutcome, PetFusionPreview,
    RECIPE_TAME_FUSE_PETS,
};

use crate::spec::LifeSkillSpec;
use crate::MAX_RANK_BONUS_BPS_CAP;

/// Shared anti-monopoly bonus clamp helper for beast taming submodules.
pub(crate) const fn effective_taming_bonus(spec: &LifeSkillSpec, bonus_bps: u32) -> u32 {
    let cap = if spec.ranking.hard_cap_bps < MAX_RANK_BONUS_BPS_CAP {
        spec.ranking.hard_cap_bps
    } else {
        MAX_RANK_BONUS_BPS_CAP
    };
    if bonus_bps <= cap {
        bonus_bps
    } else {
        cap
    }
}
