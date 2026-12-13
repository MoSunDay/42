//! Pure-functional Pet Skill Upgrade Pill (化灵丹: random Low -> High)
//! and Low Pet Skill Book (低级灵诀: pre-fusion padding & general skill tuning) engine.
//!
//! Guarantees:
//! - 化灵丹 ONLY targets `PetSkillTier::Low` general skills; NEVER overwrites or harms Special skills
//! - Rejects cleanly with zero pill consumption when no Low general skill remains
//! - Automatically recomputes 3-factor composite rating (`天资 + 技能个数 + 技能等级`) and refreshes `grade`/`tradable`
//! - Low skill books reject High/Special/same-family collisions without consuming books

use game_data::{GameData, Grade, PetSkillTier};
use serde::{Deserialize, Serialize};
use shared_proto::{CombatStats, GameErrorCode};

use crate::error::CoreError;
use crate::pet_rating::{validate_pet_skill_slots, MAX_PET_SKILLS};
use crate::pets::PetInstance;
use crate::rng::DeterministicRng;

/// Deterministic outcome of feeding 1 化灵丹 (`pet_skill_upgrade_pill`) to a pet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetSkillUpgradeOutcome {
    pub slot_idx: usize,
    pub from_skill_id: String,
    pub to_skill_id: String,
    pub old_grade: Grade,
    pub new_grade: Grade,
    pub old_rating_score: u16,
    pub new_rating_score: u16,
    pub new_stats: CombatStats,
}

/// Deterministic outcome of teaching 1 low-tier general skill book (低级灵诀) to a pet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetBookLearnOutcome {
    pub slot_idx: usize,
    pub learned_skill_id: String,
    pub replaced_skill_id: Option<String>,
    pub old_grade: Grade,
    pub new_grade: Grade,
    pub new_rating_score: u16,
}

/// Pure helper returning all `(slot_idx, low_skill_id, target_high_skill_id)` candidates eligible for 化灵丹.
pub fn list_upgradable_low_skills<'a>(
    data: &'a GameData,
    pet: &'a PetInstance,
) -> Vec<(usize, &'a str, &'a str)> {
    pet.skills
        .iter()
        .enumerate()
        .filter_map(|(idx, sid)| {
            let high_id = data.pet_skills.upgrade_low_to_high(sid)?;
            Some((idx, sid.as_str(), high_id))
        })
        .collect()
}

/// Consume 1 化灵丹 to uniformly upgrade 1 random `Low` general skill in-place into its `High` counterpart.
/// Special skills and total skill count are 100% preserved; 3-factor rating & stats refresh immediately.
pub fn apply_skill_upgrade_pill(
    data: &GameData,
    pet: &mut PetInstance,
    upgrade_pills: &mut u32,
    rng: &mut DeterministicRng,
) -> Result<PetSkillUpgradeOutcome, CoreError> {
    if *upgrade_pills == 0 {
        return Err(CoreError::rejected(
            GameErrorCode::InsufficientCurrency,
            "背包中化灵丹不足",
        ));
    }

    let candidates: Vec<(usize, String, String)> = list_upgradable_low_skills(data, pet)
        .into_iter()
        .map(|(i, lo, hi)| (i, lo.to_string(), hi.to_string()))
        .collect();

    if candidates.is_empty() {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            "灵兽当前已无低级一般技能可升阶，未消耗化灵丹",
        ));
    }

    let pick = if candidates.len() == 1 {
        0usize
    } else {
        rng.gen_range_u32(0, (candidates.len() - 1) as u32) as usize
    };
    let (slot_idx, from_skill_id, to_skill_id) = candidates[pick].clone();

    let old_grade = pet.grade;
    let old_rating_score = pet.rating_score;

    pet.skills[slot_idx] = to_skill_id.clone();
    validate_pet_skill_slots(data, &pet.skills)?;
    let (bd, new_grade) = pet.recalculate_rating(data);
    let new_stats = pet.compute_stats(data)?;
    *upgrade_pills -= 1;

    Ok(PetSkillUpgradeOutcome {
        slot_idx,
        from_skill_id,
        to_skill_id,
        old_grade,
        new_grade,
        old_rating_score,
        new_rating_score: bd.total_score,
        new_stats,
    })
}

/// Teach 1 Low-tier general skill book (低级灵诀) to a pet (used for pre-fusion padding or low-skill tuning).
/// Rejects High/Special skills and same-family duplicates without consuming a book.
pub fn learn_low_pet_book(
    data: &GameData,
    pet: &mut PetInstance,
    low_skill_id: &str,
    book_count: &mut u32,
    rng: &mut DeterministicRng,
) -> Result<PetBookLearnOutcome, CoreError> {
    if *book_count == 0 {
        return Err(CoreError::rejected(
            GameErrorCode::InsufficientCurrency,
            "背包中对应低级灵诀不足",
        ));
    }
    let Some(entry) = data.pet_skills.find_skill(low_skill_id) else {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            format!("未知灵诀技能 ID '{low_skill_id}'"),
        ));
    };
    if entry.tier != PetSkillTier::Low {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            "打书仅支持低级一般灵诀；高阶技能须通过化灵丹晋升，特殊技能须天生/合宠遗传",
        ));
    }
    if pet
        .skills
        .iter()
        .any(|existing| data.pet_skills.is_same_family(existing, low_skill_id))
    {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            format!("灵兽已拥有同族技能（{}），不可重复打书", entry.name),
        ));
    }

    let old_grade = pet.grade;
    let open_slot_pct: u32 = match pet.skills.len() {
        0 | 1 => 100,
        2 => 40,
        3 => 25,
        _ => 0,
    };

    let (slot_idx, replaced_skill_id) = if pet.skills.len() < MAX_PET_SKILLS
        && (pet.skills.is_empty()
            || (open_slot_pct > 0 && rng.gen_range_u32(0, 99) < open_slot_pct))
    {
        let idx = pet.skills.len();
        pet.skills.push(low_skill_id.to_string());
        (idx, None)
    } else {
        let idx = rng.gen_range_u32(0, (pet.skills.len() - 1) as u32) as usize;
        let prev = std::mem::replace(&mut pet.skills[idx], low_skill_id.to_string());
        (idx, Some(prev))
    };

    validate_pet_skill_slots(data, &pet.skills)?;
    let (bd, new_grade) = pet.recalculate_rating(data);
    *book_count -= 1;

    Ok(PetBookLearnOutcome {
        slot_idx,
        learned_skill_id: low_skill_id.to_string(),
        replaced_skill_id,
        old_grade,
        new_grade,
        new_rating_score: bd.total_score,
    })
}
