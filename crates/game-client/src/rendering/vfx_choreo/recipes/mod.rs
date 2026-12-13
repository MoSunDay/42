//! Declarative 4-stage VFX choreography recipes for all 4 schools and 24 tactical artifacts.

mod artifacts;
mod lingxu_tianjian;
mod pet_skills;
mod xuanlei_jishi;

pub use artifacts::recipe_for_artifact;
pub use pet_skills::ALL_14_PET_CORE_SKILLS;

use game_data::SkillKind;

use super::types::SkillVfxRecipe;

/// Build the 4-stage choreography recipe for a class or pet skill.
pub fn recipe_for_skill(skill_id: &str, vfx_asset_id: &str, kind: SkillKind) -> SkillVfxRecipe {
    if let Some(recipe) = pet_skills::recipe_for_pet_skill(skill_id) {
        return recipe;
    }
    if let Some(recipe) = lingxu_tianjian::recipe_lingxu_or_tianjian(skill_id) {
        return recipe;
    }
    xuanlei_jishi::recipe_xuanlei_jishi_or_fallback(skill_id, vfx_asset_id, kind)
}
