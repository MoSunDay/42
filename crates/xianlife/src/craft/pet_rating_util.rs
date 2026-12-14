//! Pure-functional pet rating, skill-slot validation, and parent skill-pool merging helpers
//! shared by `beast_taming.rs`, mirroring Pet System v2 rules without coupling to `game-core`.

use std::collections::HashSet;

use game_data::{GameData, Grade, PetSkillTier};
use serde::{Deserialize, Serialize};
use shared_proto::PetRatingBreakdown;

use crate::error::LifeError;

/// Hard maximum total skills allowed on any pet (`9`).
pub const MAX_PET_SKILLS: usize = 9;
/// Hard maximum special skills allowed on any pet (`2`).
pub const MAX_PET_SPECIAL_SKILLS: usize = 2;
/// Minimum guaranteed skills on a fused offspring (`2`).
pub const FUSION_MIN_SKILLS: usize = 2;
/// Main parent archetype inheritance chance (`65.0% = 6500 bps`).
pub const FUSION_MAIN_ARCHETYPE_CHANCE_BPS: u32 = 6_500;
/// Guaranteed aptitude floor when fusing two Jia-grade parents (`>= 102`).
pub const FUSION_DOUBLE_JIA_MIN_APTITUDE: u16 = 102;

/// Immutable pet DTO passed from host adapter (`game-server` / `sim-bench`) into `beast_taming`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TamingPetSnapshot {
    pub pet_id: u64,
    pub archetype_id: String,
    pub aptitude: u16,
    pub skills: Vec<String>,
    pub grade: Grade,
    pub rating_score: u16,
    pub generation: u16,
    pub burn_active: bool,
    pub locked_for_commission: bool,
}

/// Immutable audit lineage record attached to every fused pet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TamingPetLineage {
    pub main_pet_id: u64,
    pub main_archetype_id: String,
    pub main_grade: Grade,
    pub main_skill_count: u8,
    pub sub_pet_id: u64,
    pub sub_archetype_id: String,
    pub sub_grade: Grade,
    pub sub_skill_count: u8,
}

/// Pure 3-factor pet rating evaluator matching `game-core::pet_rating::evaluate_pet_rating`
/// (`aptitude_score + skill_count_score + skill_tier_score => Grade`).
pub fn evaluate_taming_pet_rating(
    data: &GameData,
    aptitude: u16,
    skills: &[String],
) -> (PetRatingBreakdown, Grade) {
    let rf = &data.pets.rating_formula;
    let span = rf.aptitude_max.saturating_sub(rf.aptitude_min).max(1) as f32;
    let clamped_apt = aptitude.clamp(rf.aptitude_min, rf.aptitude_max);
    let apt_ratio = (clamped_apt.saturating_sub(rf.aptitude_min) as f32) / span;
    let aptitude_score = (apt_ratio * rf.aptitude_max_score as f32).round() as u16;

    let count_idx = skills.len().min(rf.skill_count_scores.len().saturating_sub(1));
    let skill_count_score = rf.skill_count_scores.get(count_idx).copied().unwrap_or(0);

    let max_slots = data.pet_skills.max_skills_per_pet.min(MAX_PET_SKILLS);
    let mut skill_tier_score = 0u16;
    for sid in skills.iter().take(max_slots) {
        if let Some(tier) = data.pet_skills.tier_of(sid) {
            let pts = match tier {
                PetSkillTier::Low => rf.low_skill_score,
                PetSkillTier::High => rf.high_skill_score,
                PetSkillTier::Special => rf.special_skill_score,
            };
            skill_tier_score = skill_tier_score.saturating_add(pts);
        }
    }

    let total_score = aptitude_score
        .saturating_add(skill_count_score)
        .saturating_add(skill_tier_score);

    let grade = if total_score >= rf.threshold_jia {
        Grade::Jia
    } else if total_score >= rf.threshold_yi {
        Grade::Yi
    } else if total_score >= rf.threshold_bing {
        Grade::Bing
    } else if total_score >= rf.threshold_ding {
        Grade::Ding
    } else {
        Grade::Wu
    };

    (
        PetRatingBreakdown {
            aptitude_score,
            skill_count_score,
            skill_tier_score,
            total_score,
        },
        grade,
    )
}

/// Strictly enforce Pet System v2 slot redlines (`<= 9` skills, `<= 2` specials, zero duplicate families).
pub fn validate_taming_pet_skills(data: &GameData, skills: &[String]) -> Result<(), LifeError> {
    let max_skills = data.pet_skills.max_skills_per_pet.min(MAX_PET_SKILLS);
    let max_specials = data
        .pet_skills
        .max_special_skills_per_pet
        .min(MAX_PET_SPECIAL_SKILLS);

    if skills.len() > max_skills {
        return Err(LifeError::PetOperationRejected(format!(
            "灵兽技能数超过上限 {max_skills}"
        )));
    }
    let mut seen_families: HashSet<&str> = HashSet::new();
    let mut special_count = 0usize;
    for sid in skills {
        let entry = data
            .pet_skills
            .find_skill(sid)
            .ok_or_else(|| LifeError::InvalidInput(format!("未知灵兽技能 ID '{sid}'")))?;
        if !seen_families.insert(entry.family_id) {
            return Err(LifeError::PetOperationRejected(format!(
                "灵兽技能族 '{}' 重复",
                entry.family_id
            )));
        }
        if entry.tier == PetSkillTier::Special {
            special_count += 1;
            if special_count > max_specials {
                return Err(LifeError::PetOperationRejected(format!(
                    "灵兽特殊技能数超过上限 {max_specials}"
                )));
            }
        }
    }
    Ok(())
}

/// Merge parent skills into deduplicated `(specials, generals, overlapping_families)`.
/// When both parents share a general `family_id`, `High` always overrides `Low`.
pub fn merge_fusion_skill_pools(
    data: &GameData,
    main_pet: &TamingPetSnapshot,
    sub_pet: &TamingPetSnapshot,
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut main_families: HashSet<&str> = HashSet::new();
    for sid in &main_pet.skills {
        if let Some(fam) = data.pet_skills.family_of(sid) {
            main_families.insert(fam);
        }
    }
    let mut overlapping: Vec<String> = Vec::new();
    for sid in &sub_pet.skills {
        if let Some(fam) = data.pet_skills.family_of(sid) {
            if main_families.contains(fam) && !overlapping.iter().any(|x| x == fam) {
                overlapping.push(fam.to_string());
            }
        }
    }

    let mut specials: Vec<String> = Vec::new();
    let mut generals: Vec<(&str, PetSkillTier, String)> = Vec::new();
    for sid in main_pet.skills.iter().chain(sub_pet.skills.iter()) {
        let Some(entry) = data.pet_skills.find_skill(sid) else {
            continue;
        };
        if entry.tier == PetSkillTier::Special {
            if !specials.iter().any(|x| x == sid) {
                specials.push(sid.clone());
            }
        } else if let Some(slot) = generals.iter_mut().find(|(f, _, _)| *f == entry.family_id) {
            if entry.tier > slot.1 {
                slot.1 = entry.tier;
                slot.2 = sid.clone();
            }
        } else {
            generals.push((entry.family_id, entry.tier, sid.clone()));
        }
    }
    let general_ids = generals.into_iter().map(|(_, _, id)| id).collect();
    (specials, general_ids, overlapping)
}
