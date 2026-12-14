//! Pure-functional Pet Book Learning engine (`御灵铭书·宠物打书`).
//!
//! Integrates Pet System v2 book rules with anti-monopoly rank bonuses (`+4% .. +15%`):
//! - Gentle open-slot lift (`2->3: 40%->46%`, `3->4: 25%->29.5%`, `4->5: 0%->3.0%`).
//! - Non-locking heart-guard (`protected_skill_id`): lowers one designated skill's overwrite
//!   weight from `10_000` to `max(6_500, 10_000 - 2 * bonus_bps)` (`7_000` at Top 1 => 4-skill
//!   overwrite risk drops from `25.0%` to `18.9%`), strictly forbidding 100% hard-locking.

use game_data::{GameData, PetSkillTier};
use serde::{Deserialize, Serialize};
use shared_proto::PetRatingBreakdown;

use crate::craft::beast_taming::effective_taming_bonus;
use crate::craft::pet_rating_util::{
    evaluate_taming_pet_rating, validate_taming_pet_skills, TamingPetSnapshot, MAX_PET_SKILLS,
};
use crate::error::LifeError;
use crate::ports::{CraftContext, LifeActionKind, LifeProfile, LifeSkillKind};
use crate::profession::assert_can_execute;
use crate::ranking::{
    book_taming_quality_bonus_bps, compute_craft_score_with_commission_bps, record_craft_score,
};
use crate::rng::{roll_bps, weighted_pick_index};
use crate::spec::{find_recipe, LifeSkillSpec};
use crate::vigor::consume_vigor;
use crate::BPS_SCALE;

pub const RECIPE_TAME_LEARN_BOOK: &str = "tame_learn_pet_book";

/// Transparent live probability preview for Pet Book Learning UI & audits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookTamingPreview {
    pub open_slot_chance_bps: u32,
    pub normal_slot_weight: u32,
    pub protected_slot_weight: u32,
    pub protected_overwrite_risk_bps: u32,
    pub bonus_bps_applied: u32,
}

/// Deterministic output of one pure `execute_tame_learn_book` call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookTamingOutcome {
    pub pet_id: u64,
    pub next_pet: TamingPetSnapshot,
    pub rating_breakdown: PetRatingBreakdown,
    pub slot_idx: usize,
    pub learned_skill_id: String,
    pub replaced_skill_id: Option<String>,
    pub protected_skill_id: Option<String>,
    pub opened_new_slot: bool,
    pub preserved_protected_skill: bool,
    pub vigor_spent: u32,
    pub silver_spent: u64,
    pub score_gained: u64,
    pub bonus_bps_applied: u32,
    pub next_profile: LifeProfile,
    pub next_seed: u64,
}

/// Pure probability preview for Pet Book Learning (`open_slot_chance_bps` + heart-guard risk).
pub fn preview_book_taming(
    spec: &LifeSkillSpec,
    pet_skill_count: usize,
    has_protected_skill: bool,
    bonus_bps: u32,
) -> BookTamingPreview {
    let eff = effective_taming_bonus(spec, bonus_bps);
    let bt = &spec.beast_taming;
    let scale = BPS_SCALE as u128;

    let open_slot_chance_bps = match pet_skill_count {
        0 | 1 => BPS_SCALE,
        2 => bt
            .book_open_2_base_bps
            .saturating_add(
                ((eff as u128) * (bt.book_open_2_bonus_scale_bps as u128) / scale) as u32,
            )
            .min(BPS_SCALE),
        3 => bt
            .book_open_3_base_bps
            .saturating_add(
                ((eff as u128) * (bt.book_open_3_bonus_scale_bps as u128) / scale) as u32,
            )
            .min(BPS_SCALE),
        4 => (((eff as u128) * (bt.book_open_4_bonus_scale_bps as u128) / scale) as u32)
            .min(BPS_SCALE),
        _ => 0,
    };

    let reduction =
        ((eff as u128) * (bt.protect_weight_reduction_mult_bps as u128) / scale) as u32;
    let protected_slot_weight = BPS_SCALE
        .saturating_sub(reduction)
        .max(bt.min_protected_slot_weight_bps);

    let protected_overwrite_risk_bps = if !has_protected_skill || pet_skill_count == 0 {
        0
    } else {
        let total_w = ((pet_skill_count - 1) as u128) * (BPS_SCALE as u128)
            + (protected_slot_weight as u128);
        ((protected_slot_weight as u128) * (BPS_SCALE as u128) / total_w) as u32
    };

    BookTamingPreview {
        open_slot_chance_bps,
        normal_slot_weight: BPS_SCALE,
        protected_slot_weight,
        protected_overwrite_risk_bps,
        bonus_bps_applied: eff,
    }
}

/// Execute one deterministic Pet Book Learning (`御灵铭书`) operation.
#[allow(clippy::too_many_arguments)]
pub fn execute_tame_learn_book(
    spec: &LifeSkillSpec,
    data: &GameData,
    ctx: &CraftContext,
    pet: &TamingPetSnapshot,
    low_skill_id: &str,
    protected_skill_id: Option<&str>,
    available_silver: u64,
    available_book_count: u32,
) -> Result<BookTamingOutcome, LifeError> {
    assert_can_execute(&ctx.crafter_profile, LifeSkillKind::BeastTaming)?;
    let recipe = find_recipe(spec, RECIPE_TAME_LEARN_BOOK)
        .ok_or_else(|| LifeError::UnknownRecipe(RECIPE_TAME_LEARN_BOOK.to_string()))?;
    if recipe.profession != LifeSkillKind::BeastTaming
        || recipe.action != LifeActionKind::TameLearnBook
    {
        return Err(LifeError::UnknownRecipe(RECIPE_TAME_LEARN_BOOK.to_string()));
    }

    if pet.burn_active {
        return Err(LifeError::PetOperationRejected(
            "燃魂锁定灵兽禁止打书".to_string(),
        ));
    }
    if pet.locked_for_commission && !ctx.is_commission {
        return Err(LifeError::PetOperationRejected(
            "代工托管锁定灵兽禁止直接打书".to_string(),
        ));
    }
    if available_book_count == 0 {
        return Err(LifeError::InsufficientItem {
            item_id: low_skill_id.to_string(),
            required: 1,
            available: 0,
        });
    }
    let entry = data
        .pet_skills
        .find_skill(low_skill_id)
        .ok_or_else(|| LifeError::InvalidInput(format!("未知灵诀技能 ID '{low_skill_id}'")))?;
    if entry.tier != PetSkillTier::Low {
        return Err(LifeError::PetOperationRejected(
            "打书仅支持低级一般灵诀；高阶须用化灵丹，特技须天生/合宠遗传".to_string(),
        ));
    }
    if pet
        .skills
        .iter()
        .any(|existing| data.pet_skills.is_same_family(existing, low_skill_id))
    {
        return Err(LifeError::PetOperationRejected(format!(
            "灵兽已拥有同族技能（{}），不可重复打书",
            entry.name
        )));
    }
    if let Some(pid) = protected_skill_id {
        if !pet.skills.iter().any(|s| s == pid) {
            return Err(LifeError::InvalidInput(format!(
                "指定护心技 '{pid}' 不存在于目标灵兽当前技能槽中"
            )));
        }
    }

    let (next_vigor, vigor_spent) = consume_vigor(&ctx.crafter_profile.vigor, recipe.vigor_cost)?;
    if available_silver < recipe.silver_cost {
        return Err(LifeError::InsufficientSilver {
            required: recipe.silver_cost,
            available: available_silver,
        });
    }

    let preview = preview_book_taming(
        spec,
        pet.skills.len(),
        protected_skill_id.is_some(),
        ctx.bonus.bonus_bps,
    );
    let mut seed = ctx.seed;
    let mut next_skills = pet.skills.clone();
    let max_slots = data.pet_skills.max_skills_per_pet.min(MAX_PET_SKILLS);

    let (slot_idx, replaced_skill_id) = if next_skills.len() < max_slots
        && (next_skills.is_empty()
            || (preview.open_slot_chance_bps > 0 && {
                let (roll, next) = roll_bps(seed);
                seed = next;
                roll < preview.open_slot_chance_bps
            })) {
        let idx = next_skills.len();
        next_skills.push(low_skill_id.to_string());
        (idx, None)
    } else {
        let weights: Vec<u32> = next_skills
            .iter()
            .map(|sid| {
                if protected_skill_id == Some(sid.as_str()) {
                    preview.protected_slot_weight
                } else {
                    preview.normal_slot_weight
                }
            })
            .collect();
        let (idx, next) = weighted_pick_index(seed, &weights).unwrap_or((0, seed));
        seed = next;
        let prev = std::mem::replace(&mut next_skills[idx], low_skill_id.to_string());
        (idx, Some(prev))
    };

    validate_taming_pet_skills(data, &next_skills)?;
    let (rating_breakdown, new_grade) = evaluate_taming_pet_rating(data, pet.aptitude, &next_skills);
    let next_pet = TamingPetSnapshot {
        skills: next_skills,
        grade: new_grade,
        rating_score: rating_breakdown.total_score,
        ..pet.clone()
    };

    let opened_new_slot = replaced_skill_id.is_none();
    let preserved_protected_skill =
        protected_skill_id.is_some() && replaced_skill_id.as_deref() != protected_skill_id;
    let quality_bps = book_taming_quality_bonus_bps(opened_new_slot, preserved_protected_skill);
    let score_gained = compute_craft_score_with_commission_bps(
        vigor_spent,
        recipe.score_tier_bps,
        quality_bps,
        ctx.is_commission,
        spec.ranking.commission_score_bonus_bps,
    );
    let with_vigor = LifeProfile {
        vigor: next_vigor,
        ..ctx.crafter_profile
    };
    let next_profile = record_craft_score(&with_vigor, score_gained);

    Ok(BookTamingOutcome {
        pet_id: pet.pet_id,
        next_pet,
        rating_breakdown,
        slot_idx,
        learned_skill_id: low_skill_id.to_string(),
        replaced_skill_id,
        protected_skill_id: protected_skill_id.map(str::to_string),
        opened_new_slot,
        preserved_protected_skill,
        vigor_spent,
        silver_spent: recipe.silver_cost,
        score_gained,
        bonus_bps_applied: preview.bonus_bps_applied,
        next_profile,
        next_seed: seed,
    })
}
