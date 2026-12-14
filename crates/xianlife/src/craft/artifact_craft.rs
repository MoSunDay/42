//! Pure-functional Artifact Crafting & Spirit Essence Refinement engine (`炼器(法器)·天工`).
//!
//! Supports two complementary operations under `LifeSkillKind::ArtifactCraft`:
//! 1. Casting tactical artifacts (`artifact_minor_tactic` / `artifact_major_tactic`):
//!    - Strict grade clamping to `[artifact.min_grade, artifact.max_grade]` from `artifacts.toml`.
//!    - Initial spirit charges = `6 + min(3, floor(bonus_bps * 20 / 10_000))` (`6..=9`, `<= 30`),
//!      preserving PVP `-1 charge/cast` consumption rhythm without altering artifact power.
//! 2. Spirit Essence Refinement (`artifact_refine_essence_{minor,major}`):
//!    - Produces tradable `item_artifact_essence_{minor,major}` with Top 1 `+15.0%` chance for
//!      an extra `+1` crystal (`double_yield_triggered = true`).

use std::collections::BTreeMap;

use game_data::{ArtifactCategory, GameData, Grade};
use serde::{Deserialize, Serialize};

use crate::craft::{apply_grade_weight_shift, roll_five_grade, spec_equip_grade_shift_caps};
use crate::error::LifeError;
use crate::ports::{
    total_grade_weight_bps, CraftContext, FiveGradeWeights, LifeActionKind, LifeProfile,
    LifeSkillKind,
};
use crate::profession::assert_can_execute;
use crate::ranking::{
    compute_craft_score_with_commission_bps, grade_quality_bonus_bps, record_craft_score,
};
use crate::rng::roll_bps;
use crate::spec::{equip_base_weights, find_recipe, LifeSkillSpec, RecipeMaterialReq};
use crate::vigor::consume_vigor;
use crate::{BPS_SCALE, MAX_RANK_BONUS_BPS_CAP};

const MAJOR_TACTIC_RECIPE_ID: &str = "artifact_major_tactic";
const MINOR_TACTIC_RECIPE_ID: &str = "artifact_minor_tactic";

/// Pure preview of artifact casting weights and initial charges for UI & validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactCastPreview {
    pub weights: FiveGradeWeights,
    pub initial_charges: u16,
    pub max_charges: u16,
}

/// Deterministic output of one pure `execute_artifact_craft` call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactCraftOutcome {
    pub recipe_id: String,
    pub artifact_id: String,
    pub artifact_name: String,
    pub category: ArtifactCategory,
    pub grade: Grade,
    pub is_tradable: bool,
    pub initial_charges: u16,
    pub max_charges: u16,
    pub weights_used: FiveGradeWeights,
    pub vigor_spent: u32,
    pub silver_spent: u64,
    pub consumed_materials: Vec<RecipeMaterialReq>,
    pub score_gained: u64,
    pub bonus_bps_applied: u32,
    pub next_profile: LifeProfile,
    pub next_seed: u64,
}

/// Deterministic output of one pure `execute_refine_essence` call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EssenceRefineOutcome {
    pub recipe_id: String,
    pub output_item_id: String,
    pub output_grade: Grade,
    pub is_tradable: bool,
    pub output_quantity: u32,
    pub extra_essence_triggered: bool,
    pub extra_essence_chance_bps: u32,
    pub vigor_spent: u32,
    pub silver_spent: u64,
    pub consumed_materials: Vec<RecipeMaterialReq>,
    pub score_gained: u64,
    pub bonus_bps_applied: u32,
    pub next_profile: LifeProfile,
    pub next_seed: u64,
}

const fn grade_rank_ordinal(g: Grade) -> u8 {
    match g {
        Grade::Wu => 0,
        Grade::Ding => 1,
        Grade::Bing => 2,
        Grade::Yi => 3,
        Grade::Jia => 4,
    }
}

/// Zero out grades outside `[min_grade, max_grade]` so rolled artifact grades NEVER escape spec bounds.
pub const fn mask_weights_to_grade_bounds(
    weights: FiveGradeWeights,
    min_grade: Grade,
    max_grade: Grade,
) -> FiveGradeWeights {
    let lo = grade_rank_ordinal(min_grade);
    let hi = grade_rank_ordinal(max_grade);
    FiveGradeWeights {
        wu_bps: if lo == 0 { weights.wu_bps } else { 0 },
        ding_bps: if 1 >= lo && 1 <= hi {
            weights.ding_bps
        } else {
            0
        },
        bing_bps: if 2 >= lo && 2 <= hi {
            weights.bing_bps
        } else {
            0
        },
        yi_bps: if 3 >= lo && 3 <= hi { weights.yi_bps } else { 0 },
        jia_bps: if 4 >= lo && 4 <= hi {
            weights.jia_bps
        } else {
            0
        },
    }
}

/// Compute starting spirit charges (`6 + floor(bonus_bps * 20 / 10_000)`, clamped `<= 9` & `<= max_charges`).
pub const fn compute_initial_artifact_charges(
    spec: &LifeSkillSpec,
    max_charges: u16,
    bonus_bps: u32,
) -> u16 {
    let cap = if spec.ranking.hard_cap_bps < MAX_RANK_BONUS_BPS_CAP {
        spec.ranking.hard_cap_bps
    } else {
        MAX_RANK_BONUS_BPS_CAP
    };
    let eff = if bonus_bps <= cap { bonus_bps } else { cap };
    let cfg = &spec.artifact_craft;
    let raw_bonus = ((eff as u64) * (cfg.bonus_charge_scale_per_10k_bps as u64)
        / (BPS_SCALE as u64)) as u16;
    let capped_bonus = if raw_bonus <= cfg.max_bonus_initial_charges {
        raw_bonus
    } else {
        cfg.max_bonus_initial_charges
    };
    let total = cfg.base_initial_charges.saturating_add(capped_bonus);
    if total <= max_charges {
        total
    } else {
        max_charges
    }
}

/// Pure preview of extra essence crystal proc probability (`0% -> +15.0%` at Top 1).
pub const fn preview_essence_extra_proc_bps(spec: &LifeSkillSpec, bonus_bps: u32) -> u32 {
    let cap = if spec.ranking.hard_cap_bps < MAX_RANK_BONUS_BPS_CAP {
        spec.ranking.hard_cap_bps
    } else {
        MAX_RANK_BONUS_BPS_CAP
    };
    let eff = if bonus_bps <= cap { bonus_bps } else { cap };
    ((eff as u128) * (spec.artifact_craft.essence_extra_proc_scale_bps as u128)
        / (BPS_SCALE as u128)) as u32
}

/// Pure preview of artifact casting weights & initial charges for a concrete `artifact_id`.
pub fn preview_artifact_cast(
    spec: &LifeSkillSpec,
    data: &GameData,
    artifact_id: &str,
    bonus_bps: u32,
) -> Result<ArtifactCastPreview, LifeError> {
    let artifact = data
        .artifact(artifact_id)
        .ok_or_else(|| LifeError::UnknownRecipe(artifact_id.to_string()))?;
    let base = equip_base_weights(&spec.equip_forge);
    let caps = spec_equip_grade_shift_caps(spec);
    let shifted = apply_grade_weight_shift(base, bonus_bps, caps);
    let bounded = mask_weights_to_grade_bounds(shifted, artifact.min_grade, artifact.max_grade);
    let initial_charges =
        compute_initial_artifact_charges(spec, data.artifacts.max_charges, bonus_bps);
    Ok(ArtifactCastPreview {
        weights: bounded,
        initial_charges,
        max_charges: data.artifacts.max_charges,
    })
}

/// Execute one deterministic Artifact Casting operation (`artifact_minor_tactic` / `artifact_major_tactic`).
pub fn execute_artifact_craft(
    spec: &LifeSkillSpec,
    data: &GameData,
    ctx: &CraftContext,
    recipe_id: &str,
    artifact_id: &str,
    available_silver: u64,
    available_materials: &BTreeMap<String, u32>,
) -> Result<ArtifactCraftOutcome, LifeError> {
    assert_can_execute(&ctx.crafter_profile, LifeSkillKind::ArtifactCraft)?;
    let recipe = find_recipe(spec, recipe_id)
        .ok_or_else(|| LifeError::UnknownRecipe(recipe_id.to_string()))?;
    if recipe.profession != LifeSkillKind::ArtifactCraft
        || recipe.action != LifeActionKind::CraftArtifact
    {
        return Err(LifeError::UnknownRecipe(recipe_id.to_string()));
    }

    let artifact = data
        .artifact(artifact_id)
        .ok_or_else(|| LifeError::UnknownRecipe(artifact_id.to_string()))?;
    if recipe_id == MAJOR_TACTIC_RECIPE_ID && artifact.category != ArtifactCategory::MajorTactic {
        return Err(LifeError::InvalidInput(format!(
            "recipe {recipe_id} only casts major_tactic artifacts, got {artifact_id}"
        )));
    }
    if recipe_id == MINOR_TACTIC_RECIPE_ID && artifact.category == ArtifactCategory::MajorTactic {
        return Err(LifeError::InvalidInput(format!(
            "major_tactic artifact {artifact_id} requires {MAJOR_TACTIC_RECIPE_ID}"
        )));
    }

    let (next_vigor, vigor_spent) = consume_vigor(&ctx.crafter_profile.vigor, recipe.vigor_cost)?;
    if available_silver < recipe.silver_cost {
        return Err(LifeError::InsufficientSilver {
            required: recipe.silver_cost,
            available: available_silver,
        });
    }
    for req in &recipe.materials {
        let have = available_materials.get(&req.item_id).copied().unwrap_or(0);
        if have < req.count {
            return Err(LifeError::InsufficientItem {
                item_id: req.item_id.clone(),
                required: req.count,
                available: have,
            });
        }
    }

    let eff_bonus_bps = ctx
        .bonus
        .bonus_bps
        .min(spec.ranking.hard_cap_bps)
        .min(MAX_RANK_BONUS_BPS_CAP);
    let preview = preview_artifact_cast(spec, data, artifact_id, eff_bonus_bps)?;
    let (grade, next_seed) = if total_grade_weight_bps(preview.weights) > 0 {
        roll_five_grade(ctx.seed, preview.weights)
    } else {
        (artifact.min_grade, ctx.seed)
    };

    let quality_bps = grade_quality_bonus_bps(grade);
    let score_gained = compute_craft_score_with_commission_bps(
        recipe.vigor_cost,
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

    Ok(ArtifactCraftOutcome {
        recipe_id: recipe.id.clone(),
        artifact_id: artifact.id.clone(),
        artifact_name: artifact.name.clone(),
        category: artifact.category,
        grade,
        is_tradable: grade.is_tradable(),
        initial_charges: preview.initial_charges,
        max_charges: preview.max_charges,
        weights_used: preview.weights,
        vigor_spent,
        silver_spent: recipe.silver_cost,
        consumed_materials: recipe.materials.clone(),
        score_gained,
        bonus_bps_applied: eff_bonus_bps,
        next_profile,
        next_seed,
    })
}

/// Execute one deterministic Spirit Essence Refinement operation (`item_artifact_essence_{minor,major}`).
pub fn execute_refine_essence(
    spec: &LifeSkillSpec,
    data: &GameData,
    ctx: &CraftContext,
    recipe_id: &str,
    available_silver: u64,
    available_materials: &BTreeMap<String, u32>,
) -> Result<EssenceRefineOutcome, LifeError> {
    assert_can_execute(&ctx.crafter_profile, LifeSkillKind::ArtifactCraft)?;
    let recipe = find_recipe(spec, recipe_id)
        .ok_or_else(|| LifeError::UnknownRecipe(recipe_id.to_string()))?;
    if recipe.profession != LifeSkillKind::ArtifactCraft
        || recipe.action != LifeActionKind::RefineArtifactEssence
    {
        return Err(LifeError::UnknownRecipe(recipe_id.to_string()));
    }
    let output_item_id = recipe.output_item_id.as_deref().ok_or_else(|| {
        LifeError::SpecInvariant(format!("essence recipe {recipe_id} missing output_item_id"))
    })?;
    let item_def = data
        .resolve_item_def(output_item_id)
        .ok_or_else(|| LifeError::UnknownRecipe(output_item_id.to_string()))?;

    let (next_vigor, vigor_spent) = consume_vigor(&ctx.crafter_profile.vigor, recipe.vigor_cost)?;
    if available_silver < recipe.silver_cost {
        return Err(LifeError::InsufficientSilver {
            required: recipe.silver_cost,
            available: available_silver,
        });
    }
    for req in &recipe.materials {
        let have = available_materials.get(&req.item_id).copied().unwrap_or(0);
        if have < req.count {
            return Err(LifeError::InsufficientItem {
                item_id: req.item_id.clone(),
                required: req.count,
                available: have,
            });
        }
    }

    let eff_bonus_bps = ctx
        .bonus
        .bonus_bps
        .min(spec.ranking.hard_cap_bps)
        .min(MAX_RANK_BONUS_BPS_CAP);
    let extra_chance_bps = preview_essence_extra_proc_bps(spec, eff_bonus_bps);
    let (roll, next_seed) = roll_bps(ctx.seed);
    let extra_triggered = roll < extra_chance_bps;
    let output_quantity = if extra_triggered { 2 } else { 1 };

    let quality_bps = if extra_triggered { 3_500 } else { 0 };
    let score_gained = compute_craft_score_with_commission_bps(
        recipe.vigor_cost,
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

    Ok(EssenceRefineOutcome {
        recipe_id: recipe.id.clone(),
        output_item_id: item_def.id.as_str().to_string(),
        output_grade: item_def.fixed_grade.unwrap_or(Grade::Bing),
        is_tradable: item_def.fixed_grade.unwrap_or(Grade::Bing).is_tradable(),
        output_quantity,
        extra_essence_triggered: extra_triggered,
        extra_essence_chance_bps: extra_chance_bps,
        vigor_spent,
        silver_spent: recipe.silver_cost,
        consumed_materials: recipe.materials.clone(),
        score_gained,
        bonus_bps_applied: eff_bonus_bps,
        next_profile,
        next_seed,
    })
}
