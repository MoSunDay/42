//! Pure-functional 3-factor Pet Composite Rating (`天资 + 技能个数 + 技能等级 = 甲/乙/丙/丁/戊`),
//! 9-skill / 2-special slot validation, same-family deduplication, legacy trait migration,
//! passive skill stat modifiers, and World-Guild-War burn (`+10%`) stat scaling.

use std::collections::HashSet;

use game_data::{GameData, Grade, PetSkillTier};
use shared_proto::{CombatStats, GameErrorCode, PetRatingBreakdown};

use crate::error::CoreError;

pub const MAX_PET_SKILLS: usize = 9;
pub const MAX_PET_SPECIAL_SKILLS: usize = 2;

/// Pure 3-factor pet rating evaluator:
/// `total_score = aptitude_score (0..100) + skill_count_score (0..90) + skill_tier_score (0..110)`.
pub fn evaluate_pet_rating(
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

    let mut skill_tier_score = 0u16;
    for sid in skills.iter().take(data.pet_skills.max_skills_per_pet) {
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

    let breakdown = PetRatingBreakdown {
        aptitude_score,
        skill_count_score,
        skill_tier_score,
        total_score,
    };
    (breakdown, grade)
}

/// Strictly validate a pet's skill list:
/// - `len <= 9` (`max_skills_per_pet`)
/// - all IDs exist in `data.pet_skills`
/// - zero duplicate `family_id` (Low and High of same family cannot coexist)
/// - at most `2` special skills (`max_special_skills_per_pet`)
pub fn validate_pet_skill_slots(data: &GameData, skills: &[String]) -> Result<(), CoreError> {
    if skills.len() > data.pet_skills.max_skills_per_pet {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            format!(
                "灵兽技能数 {} 超过上限 {}",
                skills.len(),
                data.pet_skills.max_skills_per_pet
            ),
        ));
    }
    let mut seen_families = HashSet::new();
    let mut special_count = 0usize;
    for sid in skills {
        let Some(entry) = data.pet_skills.find_skill(sid) else {
            return Err(CoreError::rejected(
                GameErrorCode::BadRequest,
                format!("未知宠物技能 ID '{sid}'"),
            ));
        };
        if !seen_families.insert(entry.family_id) {
            return Err(CoreError::rejected(
                GameErrorCode::BadRequest,
                format!("同族宠物技能不可重复/共存：'{}' (family={})", sid, entry.family_id),
            ));
        }
        if entry.tier == PetSkillTier::Special {
            special_count += 1;
            if special_count > data.pet_skills.max_special_skills_per_pet {
                return Err(CoreError::rejected(
                    GameErrorCode::BadRequest,
                    format!(
                        "灵兽特殊技能数超过上限 {}",
                        data.pet_skills.max_special_skills_per_pet
                    ),
                ));
            }
        }
    }
    Ok(())
}

/// Pure skill deduplication & normalization helper:
/// - Drops unknown IDs
/// - Deduplicates same-family Low/High skills by keeping `High` over `Low`
/// - Preserves at most `max_special_skills_per_pet` (2) specials and caps total at `max_skills_per_pet` (9).
pub fn normalize_and_dedup_skills(data: &GameData, raw: &[String]) -> Vec<String> {
    let mut specials: Vec<String> = Vec::new();
    let mut general_by_family: Vec<(&str, PetSkillTier, String)> = Vec::new();

    for sid in raw {
        let Some(entry) = data.pet_skills.find_skill(sid) else {
            continue;
        };
        if entry.tier == PetSkillTier::Special {
            if !specials.iter().any(|x| x == sid)
                && specials.len() < data.pet_skills.max_special_skills_per_pet
            {
                specials.push(sid.clone());
            }
        } else if let Some(slot) = general_by_family
            .iter_mut()
            .find(|(fam, _, _)| *fam == entry.family_id)
        {
            if entry.tier > slot.1 {
                slot.1 = entry.tier;
                slot.2 = sid.clone();
            }
        } else {
            general_by_family.push((entry.family_id, entry.tier, sid.clone()));
        }
    }

    let mut out = specials;
    for (_, _, sid) in general_by_family {
        if out.len() >= data.pet_skills.max_skills_per_pet {
            break;
        }
        out.push(sid);
    }
    out
}

/// Losslessly migrate legacy v2.2 trait keys + optional archetype innate special into canonical skill IDs.
pub fn migrate_legacy_traits_to_skills(
    data: &GameData,
    legacy_traits: &[String],
    innate_special: Option<&str>,
) -> Vec<String> {
    let mut raw = Vec::with_capacity(legacy_traits.len() + 1);
    if let Some(sp) = innate_special {
        raw.push(sp.to_string());
    }
    for tr in legacy_traits {
        if let Some(mapped) = data.pet_skills.migrate_legacy_trait(tr) {
            raw.push(mapped.to_string());
        }
    }
    normalize_and_dedup_skills(data, &raw)
}

/// Apply all stat-modifying passive general skills (`磐体 / 霸力 / 厚土 / 疾风步 / 破煞 / 灵曜 / 澄明`)
/// and optional World-Guild-War Burn (`+10%` across all 7 base stats) purely to a base `CombatStats`.
pub fn apply_pet_passive_skills_and_burn(
    data: &GameData,
    mut stats: CombatStats,
    skills: &[String],
    burn_active: bool,
) -> CombatStats {
    let mut hp_pct = 0.0f32;
    let mut patk_pct = 0.0f32;
    let mut pdef_pct = 0.0f32;
    let mut spd_pct = 0.0f32;
    let mut crit_bonus = 0u16;
    let mut seal_res_bonus = 0u16;

    for sid in skills {
        let Some(entry) = data.pet_skills.find_skill(sid) else {
            continue;
        };
        match entry.family_id {
            "p_vitality" => hp_pct += entry.primary_pct,
            "p_might" => patk_pct += entry.primary_pct,
            "p_iron_guard" => pdef_pct += entry.primary_pct,
            "p_swift" => spd_pct += entry.primary_pct,
            "p_phys_crit" | "p_magic_crit" => {
                crit_bonus = crit_bonus.saturating_add(entry.primary_pct.round() as u16);
            }
            "p_clear_mind" => {
                seal_res_bonus = seal_res_bonus.saturating_add(entry.primary_pct.round() as u16);
            }
            _ => {}
        }
    }

    if hp_pct > 0.0 {
        stats.hp = (stats.hp as f32 * (1.0 + hp_pct / 100.0)).round() as u32;
    }
    if patk_pct > 0.0 {
        stats.patk = (stats.patk as f32 * (1.0 + patk_pct / 100.0)).round() as u32;
    }
    if pdef_pct > 0.0 {
        stats.pdef = (stats.pdef as f32 * (1.0 + pdef_pct / 100.0)).round() as u32;
    }
    if spd_pct > 0.0 {
        stats.spd = (stats.spd as f32 * (1.0 + spd_pct / 100.0)).round() as u32;
    }
    stats.crit_pct = stats.crit_pct.saturating_add(crit_bonus);
    stats.seal_resist_pct = stats.seal_resist_pct.saturating_add(seal_res_bonus);

    if burn_active {
        let mult = 1.0 + data.pets.burn_stat_bonus_pct / 100.0;
        stats.hp = (stats.hp as f32 * mult).round() as u32;
        stats.mp = (stats.mp as f32 * mult).round() as u32;
        stats.patk = (stats.patk as f32 * mult).round() as u32;
        stats.pdef = (stats.pdef as f32 * mult).round() as u32;
        stats.matk = (stats.matk as f32 * mult).round() as u32;
        stats.mdef = (stats.mdef as f32 * mult).round() as u32;
        stats.spd = (stats.spd as f32 * mult).round() as u32;
    }

    stats
}
