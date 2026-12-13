//! Pure-functional deterministic Pet Fusion (合宠 / 炼灵) engine.
//!
//! Enforces:
//! - Hard cap `MAX_PET_SKILLS = 9`, `MAX_PET_SPECIAL_SKILLS = 2`, minimum 2-skill guarantee
//! - Same-family Low/High deduplication preferring High over Low (enabling classic pre-fusion padding)
//! - Archetype inheritance 65% main / 35% sub
//! - Aptitude triangular roll `[-8%, +12%]` around parent mean (double-Jia floor `>= 102`)
//! - 3-factor composite re-grading (`天资 + 技能个数 + 技能等级 = 甲/乙/丙/丁/戊`)
//! - Strict anti-evasion rejection of burned (`burn_active == true`) pets as fusion materials

use std::collections::HashSet;

use game_data::{GameData, Grade, PetSkillTier};
use serde::{Deserialize, Serialize};
use shared_proto::GameErrorCode;

use crate::error::CoreError;
use crate::pet_rating::{
    evaluate_pet_rating, validate_pet_skill_slots, MAX_PET_SKILLS, MAX_PET_SPECIAL_SKILLS,
};
use crate::pets::{build_rated_pet, PetInstance};
use crate::rng::DeterministicRng;

pub const FUSION_SILVER_COST: u64 = 25_000;
pub const FUSION_MIN_SKILLS: usize = 2;
pub const FUSION_MAIN_ARCHETYPE_CHANCE_PCT: u32 = 65;
pub const FUSION_SPECIAL_INHERIT_PCT: u32 = 30;
pub const FUSION_DOUBLE_JIA_MIN_APTITUDE: u16 = 102;

/// Immutable audit lineage record attached to every fused pet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetLineage {
    pub main_pet_id: u64,
    pub main_archetype_id: String,
    pub main_grade: Grade,
    pub main_skill_count: u8,
    pub sub_pet_id: u64,
    pub sub_archetype_id: String,
    pub sub_grade: Grade,
    pub sub_skill_count: u8,
}

/// Pure preview summary for client Fusion Furnace UI before committing silver & parents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetFusionPreview {
    pub main_chance_pct: u8,
    pub sub_chance_pct: u8,
    pub aptitude_min: u16,
    pub aptitude_max: u16,
    pub merged_skill_pool: Vec<String>,
    pub overlapping_families: Vec<String>,
    pub candidate_special_skills: Vec<String>,
    pub min_possible_grade: Grade,
    pub max_possible_grade: Grade,
    pub silver_cost: u64,
}

/// Deterministic output of a committed Pet Fusion operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetFusionOutcome {
    pub offspring: PetInstance,
    pub lineage: PetLineage,
    pub silver_spent: u64,
    pub consumed_pet_ids: [u64; 2],
}

fn validate_fusion_parents(
    data: &GameData,
    main_pet: &PetInstance,
    sub_pet: &PetInstance,
) -> Result<(), CoreError> {
    if main_pet.pet_id == sub_pet.pet_id {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            "合宠主宠与副宠不能为同一只灵兽",
        ));
    }
    if main_pet.burn_active || sub_pet.burn_active {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            "已开启燃魂燃烧的灵兽已锁定，严禁作为合宠材料",
        ));
    }
    if data.pet(&main_pet.archetype_id).is_none() {
        return Err(CoreError::UnknownPetArchetype(main_pet.archetype_id.clone()));
    }
    if data.pet(&sub_pet.archetype_id).is_none() {
        return Err(CoreError::UnknownPetArchetype(sub_pet.archetype_id.clone()));
    }
    Ok(())
}

fn compute_aptitude_bounds(
    data: &GameData,
    main_pet: &PetInstance,
    sub_pet: &PetInstance,
) -> (u16, u16) {
    let rf = &data.pets.rating_formula;
    let avg = (main_pet.aptitude as f32 + sub_pet.aptitude as f32) * 0.5;
    let mut lo = (avg * 0.92).round() as u16;
    let hi = (avg * 1.12).round() as u16;
    if main_pet.grade == Grade::Jia && sub_pet.grade == Grade::Jia {
        lo = lo.max(FUSION_DOUBLE_JIA_MIN_APTITUDE);
    }
    let lo_c = lo.clamp(rf.aptitude_min, rf.aptitude_max);
    let hi_c = hi.clamp(lo_c, rf.aptitude_max);
    (lo_c, hi_c)
}

/// Merge parent skills into deduplicated `(specials, generals, overlapping_families)`.
/// When both parents share a general `family_id`, `High` always overrides `Low`.
fn merge_parent_skill_pools(
    data: &GameData,
    main_pet: &PetInstance,
    sub_pet: &PetInstance,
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

    let general_ids: Vec<String> = generals.into_iter().map(|(_, _, id)| id).collect();
    (specials, general_ids, overlapping)
}

fn deterministic_shuffle<T>(items: &mut [T], rng: &mut DeterministicRng) {
    if items.len() <= 1 {
        return;
    }
    for i in (1..items.len()).rev() {
        let j = rng.gen_range_u32(0, i as u32) as usize;
        items.swap(i, j);
    }
}

/// Pure preview calculation for the client Fusion Furnace UI.
pub fn preview_fusion(
    data: &GameData,
    main_pet: &PetInstance,
    sub_pet: &PetInstance,
) -> Result<PetFusionPreview, CoreError> {
    validate_fusion_parents(data, main_pet, sub_pet)?;
    let (apt_min, apt_max) = compute_aptitude_bounds(data, main_pet, sub_pet);
    let (specials, generals, overlapping_families) = merge_parent_skill_pools(data, main_pet, sub_pet);

    let mut merged_skill_pool = specials.clone();
    merged_skill_pool.extend(generals.iter().cloned());

    // Estimate worst-case (2 lowest-tier skills @ apt_min) and best-case (top <=9 skills @ apt_max)
    let mut worst_skills: Vec<String> = generals.iter().take(FUSION_MIN_SKILLS).cloned().collect();
    if worst_skills.len() < FUSION_MIN_SKILLS {
        for sp in &specials {
            if worst_skills.len() >= FUSION_MIN_SKILLS {
                break;
            }
            worst_skills.push(sp.clone());
        }
    }
    let (_, min_possible_grade) = evaluate_pet_rating(data, apt_min, &worst_skills);

    let mut best_skills: Vec<String> = specials
        .iter()
        .take(MAX_PET_SPECIAL_SKILLS)
        .cloned()
        .collect();
    // Sort generals high-tier first for true ceiling preview
    let mut sorted_gen = generals;
    sorted_gen.sort_by_key(|sid| match data.pet_skills.tier_of(sid) {
        Some(PetSkillTier::High) => 0u8,
        _ => 1u8,
    });
    for sid in sorted_gen {
        if best_skills.len() >= MAX_PET_SKILLS {
            break;
        }
        best_skills.push(sid);
    }
    let (_, max_possible_grade) = evaluate_pet_rating(data, apt_max, &best_skills);

    Ok(PetFusionPreview {
        main_chance_pct: FUSION_MAIN_ARCHETYPE_CHANCE_PCT as u8,
        sub_chance_pct: (100 - FUSION_MAIN_ARCHETYPE_CHANCE_PCT) as u8,
        aptitude_min: apt_min,
        aptitude_max: apt_max,
        merged_skill_pool,
        overlapping_families,
        candidate_special_skills: specials,
        min_possible_grade,
        max_possible_grade,
        silver_cost: FUSION_SILVER_COST,
    })
}

/// Execute deterministic Pet Fusion, deducting silver and returning the newly rated offspring (`<= 9` skills).
pub fn fuse_pets(
    data: &GameData,
    new_pet_id: u64,
    main_pet: &PetInstance,
    sub_pet: &PetInstance,
    silver: &mut u64,
    rng: &mut DeterministicRng,
) -> Result<PetFusionOutcome, CoreError> {
    validate_fusion_parents(data, main_pet, sub_pet)?;
    if *silver < FUSION_SILVER_COST {
        return Err(CoreError::rejected(
            GameErrorCode::InsufficientCurrency,
            format!("合宠需要 {} 银两，当前银两不足", FUSION_SILVER_COST),
        ));
    }

    // 1. Archetype inheritance (65% main / 35% sub)
    let arch_roll = rng.gen_range_u32(0, 99);
    let chosen_arch_id = if arch_roll < FUSION_MAIN_ARCHETYPE_CHANCE_PCT {
        main_pet.archetype_id.clone()
    } else {
        sub_pet.archetype_id.clone()
    };

    // 2. Aptitude triangular distribution across [apt_min, apt_max]
    let (apt_min, apt_max) = compute_aptitude_bounds(data, main_pet, sub_pet);
    let a = rng.gen_range_u32(apt_min as u32, apt_max as u32);
    let b = rng.gen_range_u32(apt_min as u32, apt_max as u32);
    let new_aptitude = ((a + b) / 2) as u16;

    // 3. Skill inheritance: specials (30% each, cap 2) + generals (stepped, total cap 9)
    let (mut cand_specials, mut cand_generals, _) = merge_parent_skill_pools(data, main_pet, sub_pet);
    deterministic_shuffle(&mut cand_specials, rng);
    deterministic_shuffle(&mut cand_generals, rng);

    let mut chosen: Vec<String> = Vec::with_capacity(MAX_PET_SKILLS);
    let max_specials = data.pet_skills.max_special_skills_per_pet.min(MAX_PET_SPECIAL_SKILLS);
    let max_total = data.pet_skills.max_skills_per_pet.min(MAX_PET_SKILLS);

    for sp in &cand_specials {
        if chosen.len() >= max_specials {
            break;
        }
        if rng.gen_range_u32(0, 99) < FUSION_SPECIAL_INHERIT_PCT {
            chosen.push(sp.clone());
        }
    }

    let mut skipped_generals: Vec<String> = Vec::new();
    for gid in &cand_generals {
        if chosen.len() >= max_total {
            break;
        }
        let inherit_pct = match chosen.len() {
            0..=5 => 42,
            6..=7 => 32,
            _ => 24,
        };
        if rng.gen_range_u32(0, 99) < inherit_pct {
            chosen.push(gid.clone());
        } else {
            skipped_generals.push(gid.clone());
        }
    }

    // 4. Minimum 2-skill guarantee
    for gid in skipped_generals {
        if chosen.len() >= FUSION_MIN_SKILLS {
            break;
        }
        chosen.push(gid);
    }
    if chosen.len() < FUSION_MIN_SKILLS {
        if let Some(arch) = data.pet(&chosen_arch_id) {
            for fam_id in &arch.innate_general_pool {
                if chosen.len() >= FUSION_MIN_SKILLS {
                    break;
                }
                if let Some(fam) = data
                    .pet_skills
                    .general_families
                    .iter()
                    .find(|f| &f.family_id == fam_id)
                {
                    let already = chosen
                        .iter()
                        .any(|s| data.pet_skills.is_same_family(s, &fam.low.id));
                    if !already {
                        chosen.push(fam.low.id.clone());
                    }
                }
            }
        }
    }

    validate_pet_skill_slots(data, &chosen)?;
    let generation = main_pet.generation.max(sub_pet.generation).saturating_add(1);
    let offspring = build_rated_pet(data, new_pet_id, &chosen_arch_id, new_aptitude, chosen, generation)?;

    *silver -= FUSION_SILVER_COST;
    let lineage = PetLineage {
        main_pet_id: main_pet.pet_id,
        main_archetype_id: main_pet.archetype_id.clone(),
        main_grade: main_pet.grade,
        main_skill_count: main_pet.skills.len() as u8,
        sub_pet_id: sub_pet.pet_id,
        sub_archetype_id: sub_pet.archetype_id.clone(),
        sub_grade: sub_pet.grade,
        sub_skill_count: sub_pet.skills.len() as u8,
    };

    Ok(PetFusionOutcome {
        offspring,
        lineage,
        silver_spent: FUSION_SILVER_COST,
        consumed_pet_ids: [main_pet.pet_id, sub_pet.pet_id],
    })
}
