//! Pure-functional Pet Fusion engine (`百兽炼妖·灵兽合宠`).
//!
//! Integrates Pet System v2 fusion rules with gentle anti-monopoly rank bonuses (`+4% .. +15%`):
//! - Aptitude bounds shift gently from `[0.92, 1.12]` to `[0.94, 1.14]` at Top 1 while honoring
//!   `aptitude_max` ceiling and double-Jia floor (`>= 102`).
//! - Special skill inheritance shifts from `30.0%` up to `33.3%` (hard-capped `<= 35%`, max `2`).
//! - Stepped general inheritance shifts by `+1.12%` at Top 1 (`<= +4.0%` cap, max `9`, min `2`)
//!   so Top 1 fusion EV & 7+ skill yield sit inside `[+12%, +16%]` with zero monopoly blowup.

use game_data::{GameData, Grade};
use serde::{Deserialize, Serialize};
use shared_proto::PetRatingBreakdown;

use crate::craft::beast_taming::effective_taming_bonus;
use crate::craft::pet_rating_util::{
    evaluate_taming_pet_rating, merge_fusion_skill_pools, validate_taming_pet_skills,
    TamingPetLineage, TamingPetSnapshot, FUSION_DOUBLE_JIA_MIN_APTITUDE,
    FUSION_MAIN_ARCHETYPE_CHANCE_BPS, FUSION_MIN_SKILLS, MAX_PET_SKILLS, MAX_PET_SPECIAL_SKILLS,
};
use crate::error::LifeError;
use crate::ports::{CraftContext, LifeActionKind, LifeProfile, LifeSkillKind};
use crate::profession::assert_can_execute;
use crate::ranking::{
    compute_craft_score_with_commission_bps, fusion_skill_count_quality_bonus_bps,
    record_craft_score,
};
use crate::rng::{roll_bps, roll_range_u32, shuffle_deterministic};
use crate::spec::{find_recipe, LifeSkillSpec};
use crate::vigor::consume_vigor;
use crate::BPS_SCALE;

pub const RECIPE_TAME_FUSE_PETS: &str = "tame_fuse_pets";

/// Transparent live probability preview for Pet Fusion UI & audits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetFusionPreview {
    pub main_chance_bps: u32,
    pub sub_chance_bps: u32,
    pub aptitude_min: u16,
    pub aptitude_max: u16,
    pub special_inherit_bps: u32,
    pub general_inherit_tier1_bps: u32,
    pub general_inherit_tier2_bps: u32,
    pub general_inherit_tier3_bps: u32,
    pub candidate_special_skills: Vec<String>,
    pub candidate_general_skills: Vec<String>,
    pub overlapping_families: Vec<String>,
    pub vigor_cost: u32,
    pub silver_cost: u64,
    pub bonus_bps_applied: u32,
}

/// Deterministic output of one pure `execute_tame_fuse_pets` call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetFusionOutcome {
    pub offspring: TamingPetSnapshot,
    pub rating_breakdown: PetRatingBreakdown,
    pub lineage: TamingPetLineage,
    pub is_tradable: bool,
    pub consumed_pet_ids: [u64; 2],
    pub vigor_spent: u32,
    pub silver_spent: u64,
    pub score_gained: u64,
    pub bonus_bps_applied: u32,
    pub next_profile: LifeProfile,
    pub next_seed: u64,
}

fn validate_fusion_parents(
    data: &GameData,
    main_pet: &TamingPetSnapshot,
    sub_pet: &TamingPetSnapshot,
    is_commission: bool,
) -> Result<(), LifeError> {
    if main_pet.pet_id == sub_pet.pet_id {
        return Err(LifeError::PetOperationRejected(
            "合宠主宠与副宠不能为同一只灵兽".to_string(),
        ));
    }
    if main_pet.burn_active || sub_pet.burn_active {
        return Err(LifeError::PetOperationRejected(
            "已开启燃魂燃烧的灵兽严禁作为炼妖材料".to_string(),
        ));
    }
    if (main_pet.locked_for_commission || sub_pet.locked_for_commission) && !is_commission {
        return Err(LifeError::PetOperationRejected(
            "代工托管锁定灵兽禁止直接炼妖".to_string(),
        ));
    }
    if data.pet(&main_pet.archetype_id).is_none() {
        return Err(LifeError::InvalidInput(format!(
            "未知主宠原型 '{}'",
            main_pet.archetype_id
        )));
    }
    if data.pet(&sub_pet.archetype_id).is_none() {
        return Err(LifeError::InvalidInput(format!(
            "未知副宠原型 '{}'",
            sub_pet.archetype_id
        )));
    }
    Ok(())
}

fn compute_shifted_aptitude_bounds(
    spec: &LifeSkillSpec,
    data: &GameData,
    main_pet: &TamingPetSnapshot,
    sub_pet: &TamingPetSnapshot,
    eff_bonus_bps: u32,
) -> (u16, u16) {
    let rf = &data.pets.rating_formula;
    let shift_bps = ((eff_bonus_bps as u128)
        * (spec.beast_taming.fusion_aptitude_shift_scale_bps as u128)
        / (BPS_SCALE as u128)) as u64;
    let avg_x2 = (main_pet.aptitude as u64) + (sub_pet.aptitude as u64);
    let mut lo = ((avg_x2 * (9_200 + shift_bps) + 10_000) / 20_000) as u16;
    let hi = ((avg_x2 * (11_200 + shift_bps) + 10_000) / 20_000) as u16;
    if main_pet.grade == Grade::Jia && sub_pet.grade == Grade::Jia {
        lo = lo.max(FUSION_DOUBLE_JIA_MIN_APTITUDE);
    }
    let lo_c = lo.clamp(rf.aptitude_min, rf.aptitude_max);
    let hi_c = hi.clamp(lo_c, rf.aptitude_max);
    (lo_c, hi_c)
}

/// Pure probability & aptitude preview for Pet Fusion (`百兽炼妖`) UI & execution.
pub fn preview_pet_fusion(
    spec: &LifeSkillSpec,
    data: &GameData,
    main_pet: &TamingPetSnapshot,
    sub_pet: &TamingPetSnapshot,
    bonus_bps: u32,
) -> Result<PetFusionPreview, LifeError> {
    validate_fusion_parents(data, main_pet, sub_pet, true)?;
    let recipe = find_recipe(spec, RECIPE_TAME_FUSE_PETS)
        .ok_or_else(|| LifeError::UnknownRecipe(RECIPE_TAME_FUSE_PETS.to_string()))?;
    let eff = effective_taming_bonus(spec, bonus_bps);
    let bt = &spec.beast_taming;
    let scale = BPS_SCALE as u128;

    let (aptitude_min, aptitude_max) =
        compute_shifted_aptitude_bounds(spec, data, main_pet, sub_pet, eff);
    let special_inherit_bps = bt
        .fusion_special_base_bps
        .saturating_add(
            ((eff as u128) * (bt.fusion_special_bonus_scale_bps as u128) / scale) as u32,
        )
        .min(bt.fusion_special_hard_cap_bps);
    let gen_add = (((eff as u128) * (bt.fusion_general_bonus_scale_bps as u128) / scale) as u32)
        .min(bt.fusion_general_bonus_hard_cap_bps);
    let (candidate_special_skills, candidate_general_skills, overlapping_families) =
        merge_fusion_skill_pools(data, main_pet, sub_pet);

    Ok(PetFusionPreview {
        main_chance_bps: FUSION_MAIN_ARCHETYPE_CHANCE_BPS,
        sub_chance_bps: BPS_SCALE - FUSION_MAIN_ARCHETYPE_CHANCE_BPS,
        aptitude_min,
        aptitude_max,
        special_inherit_bps,
        general_inherit_tier1_bps: 4_200 + gen_add,
        general_inherit_tier2_bps: 3_200 + gen_add,
        general_inherit_tier3_bps: 2_400 + gen_add,
        candidate_special_skills,
        candidate_general_skills,
        overlapping_families,
        vigor_cost: recipe.vigor_cost,
        silver_cost: recipe.silver_cost,
        bonus_bps_applied: eff,
    })
}

/// Execute one deterministic Pet Fusion (`百兽炼妖`) operation.
pub fn execute_tame_fuse_pets(
    spec: &LifeSkillSpec,
    data: &GameData,
    ctx: &CraftContext,
    new_pet_id: u64,
    main_pet: &TamingPetSnapshot,
    sub_pet: &TamingPetSnapshot,
    available_silver: u64,
) -> Result<PetFusionOutcome, LifeError> {
    assert_can_execute(&ctx.crafter_profile, LifeSkillKind::BeastTaming)?;
    let recipe = find_recipe(spec, RECIPE_TAME_FUSE_PETS)
        .ok_or_else(|| LifeError::UnknownRecipe(RECIPE_TAME_FUSE_PETS.to_string()))?;
    if recipe.profession != LifeSkillKind::BeastTaming
        || recipe.action != LifeActionKind::TameFusePets
    {
        return Err(LifeError::UnknownRecipe(RECIPE_TAME_FUSE_PETS.to_string()));
    }
    validate_fusion_parents(data, main_pet, sub_pet, ctx.is_commission)?;

    let (next_vigor, vigor_spent) = consume_vigor(&ctx.crafter_profile.vigor, recipe.vigor_cost)?;
    if available_silver < recipe.silver_cost {
        return Err(LifeError::InsufficientSilver {
            required: recipe.silver_cost,
            available: available_silver,
        });
    }

    let preview = preview_pet_fusion(spec, data, main_pet, sub_pet, ctx.bonus.bonus_bps)?;
    let mut seed = ctx.seed;

    // 1. Archetype inheritance (65% main / 35% sub).
    let (arch_roll, next) = roll_bps(seed);
    seed = next;
    let chosen_arch_id = if arch_roll < preview.main_chance_bps {
        main_pet.archetype_id.clone()
    } else {
        sub_pet.archetype_id.clone()
    };

    // 2. Triangular aptitude roll over shifted [aptitude_min, aptitude_max].
    let (a, s1) = roll_range_u32(seed, preview.aptitude_min as u32, preview.aptitude_max as u32);
    let (b, s2) = roll_range_u32(s1, preview.aptitude_min as u32, preview.aptitude_max as u32);
    seed = s2;
    let new_aptitude = ((a + b) / 2) as u16;

    // 3. Skill inheritance with strict 2-special & 9-total caps.
    let (cand_specials, s3) = shuffle_deterministic(seed, &preview.candidate_special_skills);
    let (cand_generals, s4) = shuffle_deterministic(s3, &preview.candidate_general_skills);
    seed = s4;

    let max_specials = data
        .pet_skills
        .max_special_skills_per_pet
        .min(MAX_PET_SPECIAL_SKILLS);
    let max_total = data.pet_skills.max_skills_per_pet.min(MAX_PET_SKILLS);
    let mut chosen: Vec<String> = Vec::with_capacity(max_total);

    for sp in &cand_specials {
        if chosen.len() >= max_specials {
            break;
        }
        let (r, next) = roll_bps(seed);
        seed = next;
        if r < preview.special_inherit_bps {
            chosen.push(sp.clone());
        }
    }

    let mut skipped_generals: Vec<String> = Vec::new();
    for gid in &cand_generals {
        if chosen.len() >= max_total {
            break;
        }
        let chance_bps = match chosen.len() {
            0..=5 => preview.general_inherit_tier1_bps,
            6..=7 => preview.general_inherit_tier2_bps,
            _ => preview.general_inherit_tier3_bps,
        };
        let (r, next) = roll_bps(seed);
        seed = next;
        if r < chance_bps {
            chosen.push(gid.clone());
        } else {
            skipped_generals.push(gid.clone());
        }
    }

    // 4. Minimum 2-skill guarantee.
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
                    if !chosen
                        .iter()
                        .any(|s| data.pet_skills.is_same_family(s, &fam.low.id))
                    {
                        chosen.push(fam.low.id.clone());
                    }
                }
            }
        }
    }

    validate_taming_pet_skills(data, &chosen)?;
    let (rating_breakdown, new_grade) = evaluate_taming_pet_rating(data, new_aptitude, &chosen);
    let generation = main_pet.generation.max(sub_pet.generation).saturating_add(1);
    let offspring = TamingPetSnapshot {
        pet_id: new_pet_id,
        archetype_id: chosen_arch_id,
        aptitude: new_aptitude,
        skills: chosen,
        grade: new_grade,
        rating_score: rating_breakdown.total_score,
        generation,
        burn_active: false,
        locked_for_commission: false,
    };

    let lineage = TamingPetLineage {
        main_pet_id: main_pet.pet_id,
        main_archetype_id: main_pet.archetype_id.clone(),
        main_grade: main_pet.grade,
        main_skill_count: main_pet.skills.len() as u8,
        sub_pet_id: sub_pet.pet_id,
        sub_archetype_id: sub_pet.archetype_id.clone(),
        sub_grade: sub_pet.grade,
        sub_skill_count: sub_pet.skills.len() as u8,
    };

    let quality_bps = fusion_skill_count_quality_bonus_bps(offspring.skills.len());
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

    Ok(PetFusionOutcome {
        is_tradable: offspring.grade.is_tradable(),
        offspring,
        rating_breakdown,
        lineage,
        consumed_pet_ids: [main_pet.pet_id, sub_pet.pet_id],
        vigor_spent,
        silver_spent: recipe.silver_cost,
        score_gained,
        bonus_bps_applied: preview.bonus_bps_applied,
        next_profile,
        next_seed: seed,
    })
}
