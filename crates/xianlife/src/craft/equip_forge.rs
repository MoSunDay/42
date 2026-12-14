//! Pure-functional Equipment Forging engine (`打造装备·神匠`).
//!
//! Upholds 《仙盟斩道》 economic & combat redlines:
//! - Level-free fixed-tier stats: identical `(EquipSlot, Grade)` ALWAYS outputs identical
//!   deterministic `(primary_value, secondary_value)` with zero stat RNG.
//! - Five-tier Tiangan weights (`20/35/30/13/2`) shifted gently via `apply_grade_weight_shift`
//!   (Top 1 `Bing+` `45.0% -> 50.5%`, `Jia` `2.00% -> 2.45%`).
//! - `Bing/Yi/Jia` are freely tradable; `Wu/Ding` are bound.
//! - `Yi/Jia` outputs automatically carry a permanent `CraftInscription` honoring the crafter.

use std::collections::BTreeMap;

use game_data::{EquipSlot, GameData, Grade, StatKind};
use serde::{Deserialize, Serialize};

use crate::craft::{
    apply_five_grade_floor, apply_five_grade_floor_to_weights, apply_grade_weight_shift,
    roll_five_grade, spec_equip_grade_shift_caps,
};
use crate::error::LifeError;
use crate::ports::{
    CraftContext, CraftInscription, FiveGradeWeights, LifeActionKind, LifeProfile, LifeSkillKind,
};
use crate::profession::assert_can_execute;
use crate::ranking::{
    compute_craft_score_with_commission_bps, grade_quality_bonus_bps, record_craft_score,
};
use crate::spec::{equip_base_weights, find_recipe, LifeSkillSpec, RecipeMaterialReq};
use crate::vigor::consume_vigor;
use crate::MAX_RANK_BONUS_BPS_CAP;

const MASTERWORK_RECIPE_ID: &str = "forge_equip_masterwork";

/// Deterministic output of one pure `execute_equip_forge` call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquipForgeOutcome {
    pub recipe_id: String,
    pub appearance_id: String,
    pub appearance_name: String,
    pub slot: EquipSlot,
    pub grade: Grade,
    pub is_tradable: bool,
    pub primary_stat: StatKind,
    pub primary_value: u32,
    pub secondary_stat: StatKind,
    pub secondary_value: u32,
    pub inscription: Option<CraftInscription>,
    pub weights_used: FiveGradeWeights,
    pub vigor_spent: u32,
    pub silver_spent: u64,
    pub consumed_materials: Vec<RecipeMaterialReq>,
    pub score_gained: u64,
    pub bonus_bps_applied: u32,
    pub next_profile: LifeProfile,
    pub next_seed: u64,
}

/// Pure probability preview shared by server execution and client transparent UI.
pub fn preview_equip_forge_weights(
    spec: &LifeSkillSpec,
    recipe_id: &str,
    bonus_bps: u32,
) -> Result<FiveGradeWeights, LifeError> {
    let recipe = find_recipe(spec, recipe_id)
        .ok_or_else(|| LifeError::UnknownRecipe(recipe_id.to_string()))?;
    if recipe.profession != LifeSkillKind::EquipForge
        || recipe.action != LifeActionKind::ForgeEquip
    {
        return Err(LifeError::UnknownRecipe(recipe_id.to_string()));
    }
    let mut base = equip_base_weights(&spec.equip_forge);
    // Masterwork polishing gently trims Wu tail into Bing/Yi without inflating Jia above baseline.
    if recipe_id == MASTERWORK_RECIPE_ID && base.wu_bps >= 200 {
        base.wu_bps -= 200;
        base.bing_bps += 160;
        base.yi_bps += 40;
    }
    let caps = spec_equip_grade_shift_caps(spec);
    Ok(apply_grade_weight_shift(base, bonus_bps, caps))
}

/// Pure probability preview applying both rank bonus shift and optional forge-sacrifice floor.
pub fn preview_equip_forge_weights_with_floor(
    spec: &LifeSkillSpec,
    recipe_id: &str,
    bonus_bps: u32,
    guaranteed_min_grade: Option<Grade>,
) -> Result<FiveGradeWeights, LifeError> {
    let shifted = preview_equip_forge_weights(spec, recipe_id, bonus_bps)?;
    Ok(apply_five_grade_floor_to_weights(shifted, guaranteed_min_grade))
}

/// Merge appearance regional materials and recipe extra materials deterministically.
pub fn collect_equip_forge_materials(
    spec: &LifeSkillSpec,
    data: &GameData,
    recipe_id: &str,
    appearance_id: &str,
) -> Result<Vec<RecipeMaterialReq>, LifeError> {
    let recipe = find_recipe(spec, recipe_id)
        .ok_or_else(|| LifeError::UnknownRecipe(recipe_id.to_string()))?;
    let appearance = data
        .equipment_appearance(appearance_id)
        .ok_or_else(|| LifeError::UnknownRecipe(appearance_id.to_string()))?;

    let mut totals: BTreeMap<String, u32> = BTreeMap::new();
    for req in &appearance.required_materials {
        let entry = totals.entry(req.material_id.clone()).or_insert(0);
        *entry = entry.saturating_add(req.count);
    }
    for req in &recipe.materials {
        let entry = totals.entry(req.item_id.clone()).or_insert(0);
        *entry = entry.saturating_add(req.count);
    }
    Ok(totals
        .into_iter()
        .map(|(item_id, count)| RecipeMaterialReq { item_id, count })
        .collect())
}

/// Execute one deterministic Equipment Forging operation without a sacrifice floor.
pub fn execute_equip_forge(
    spec: &LifeSkillSpec,
    data: &GameData,
    ctx: &CraftContext,
    recipe_id: &str,
    appearance_id: &str,
    available_silver: u64,
    available_materials: &BTreeMap<String, u32>,
) -> Result<EquipForgeOutcome, LifeError> {
    execute_equip_forge_with_floor(
        spec,
        data,
        ctx,
        recipe_id,
        appearance_id,
        available_silver,
        available_materials,
        None,
    )
}

/// Execute one deterministic Equipment Forging operation with an optional forge-sacrifice
/// minimum grade floor (`apply_five_grade_floor` clamp semantics).
#[allow(clippy::too_many_arguments)]
pub fn execute_equip_forge_with_floor(
    spec: &LifeSkillSpec,
    data: &GameData,
    ctx: &CraftContext,
    recipe_id: &str,
    appearance_id: &str,
    available_silver: u64,
    available_materials: &BTreeMap<String, u32>,
    guaranteed_min_grade: Option<Grade>,
) -> Result<EquipForgeOutcome, LifeError> {
    assert_can_execute(&ctx.crafter_profile, LifeSkillKind::EquipForge)?;
    let recipe = find_recipe(spec, recipe_id)
        .ok_or_else(|| LifeError::UnknownRecipe(recipe_id.to_string()))?;
    if recipe.profession != LifeSkillKind::EquipForge
        || recipe.action != LifeActionKind::ForgeEquip
    {
        return Err(LifeError::UnknownRecipe(recipe_id.to_string()));
    }

    let appearance = data
        .equipment_appearance(appearance_id)
        .ok_or_else(|| LifeError::UnknownRecipe(appearance_id.to_string()))?;
    let slot_spec = data
        .equip_slot_spec(appearance.slot)
        .ok_or_else(|| LifeError::SpecInvariant(format!("missing slot {:?}", appearance.slot)))?;

    let (next_vigor, vigor_spent) = consume_vigor(&ctx.crafter_profile.vigor, recipe.vigor_cost)?;
    if available_silver < recipe.silver_cost {
        return Err(LifeError::InsufficientSilver {
            required: recipe.silver_cost,
            available: available_silver,
        });
    }

    let required_materials = collect_equip_forge_materials(spec, data, recipe_id, appearance_id)?;
    for req in &required_materials {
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
    let base_weights = preview_equip_forge_weights(spec, recipe_id, eff_bonus_bps)?;
    let (rolled_grade, next_seed) = roll_five_grade(ctx.seed, base_weights);
    let grade = apply_five_grade_floor(rolled_grade, guaranteed_min_grade);
    let weights = apply_five_grade_floor_to_weights(base_weights, guaranteed_min_grade);

    // Level-free redline: base stats are 100% locked by `(slot, grade)`.
    let primary_value = slot_spec.fixed_primary(grade);
    let secondary_value = slot_spec.fixed_secondary(grade);
    let is_tradable = grade.is_tradable();

    let inscription = if matches!(grade, Grade::Yi | Grade::Jia) {
        Some(CraftInscription {
            crafter_char_id: ctx.crafter_profile.char_id,
            crafter_name: ctx.crafter_name.clone(),
            badge: ctx.bonus.badge,
            season_rank: ctx.bonus.rank,
        })
    } else {
        None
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

    Ok(EquipForgeOutcome {
        recipe_id: recipe.id.clone(),
        appearance_id: appearance.id.clone(),
        appearance_name: appearance.name.clone(),
        slot: appearance.slot,
        grade,
        is_tradable,
        primary_stat: slot_spec.primary_stat,
        primary_value,
        secondary_stat: slot_spec.secondary_stat,
        secondary_value,
        inscription,
        weights_used: weights,
        vigor_spent,
        silver_spent: recipe.silver_cost,
        consumed_materials: required_materials,
        score_gained,
        bonus_bps_applied: eff_bonus_bps,
        next_profile,
        next_seed,
    })
}
