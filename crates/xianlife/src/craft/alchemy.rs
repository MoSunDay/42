//! Pure-functional Alchemy brewing engine (`炼丹·丹师`).
//!
//! Covers two distinct furnaces with strict anti-inflation boundaries:
//! - Combat Medicine Furnace (`allow_double_yield = true`): four tactical categories
//!   (Heal/Revive, Restore MP, Cleanse Seal, Cleanse Debuff) with gentle Bing->Yi grade
//!   upgrade (`0%..4.5%`) and 「丹成双珠」 double-yield (`5.0% -> 17.0%` at Top 1).
//! - Growth Elixir Furnace (`allow_double_yield = false`): pet wash / pet upgrade / burn
//!   renewal elixirs NEVER double-yield; instead, rank bonus grants material refund
//!   (`10%..25%`, hard-capped `<= 30%`) and a gentle chance (`0%..7.5%`) for 1 bound
//!   `elixir_pet_wash` side-bonus.

use std::collections::BTreeMap;

use game_data::{GameData, Grade};
use serde::{Deserialize, Serialize};

use crate::error::LifeError;
use crate::ports::{CraftContext, LifeActionKind, LifeProfile, LifeSkillKind};
use crate::profession::assert_can_execute;
use crate::ranking::{
    compute_craft_score_with_commission_bps, grade_quality_bonus_bps, record_craft_score,
};
use crate::rng::roll_bps;
use crate::spec::{find_recipe, LifeSkillSpec, RecipeMaterialReq};
use crate::vigor::consume_vigor;
use crate::{BPS_SCALE, MAX_RANK_BONUS_BPS_CAP};

const BING_UPGRADE_SCALE_BPS: u32 = 3_000;
const ELIXIR_REFUND_HARD_CAP_BPS: u32 = 3_000;
const ELIXIR_BOUND_WASH_SCALE_BPS: u32 = 5_000;
const BOUND_WASH_ITEM_ID: &str = "elixir_pet_wash";

/// Transparent live probability preview for one alchemy recipe at a given `bonus_bps`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlchemyRatePreview {
    pub is_combat_medicine: bool,
    pub double_yield_chance_bps: u32,
    pub grade_upgrade_chance_bps: u32,
    pub material_refund_chance_bps: u32,
    pub bound_wash_bonus_chance_bps: u32,
}

/// Deterministic output of one pure `execute_alchemy` call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlchemyOutcome {
    pub recipe_id: String,
    pub output_item_id: String,
    pub output_medicine_id: Option<String>,
    pub output_grade: Grade,
    pub is_tradable: bool,
    pub output_quantity: u32,
    pub double_yield_triggered: bool,
    pub upgraded_grade: bool,
    pub refunded_materials: Vec<RecipeMaterialReq>,
    pub bonus_bound_item_id: Option<String>,
    pub vigor_spent: u32,
    pub silver_spent: u64,
    pub consumed_materials: Vec<RecipeMaterialReq>,
    pub score_gained: u64,
    pub bonus_bps_applied: u32,
    pub next_profile: LifeProfile,
    pub next_seed: u64,
}

/// Canonical Bing -> Yi tactical combat medicine upgrade mapping.
pub fn bing_medicine_upgrade_target(medicine_id: &str) -> Option<&'static str> {
    match medicine_id {
        "med_heal_lingzhi_bing" => Some("med_heal_a"),
        "med_mp_qingquan_bing" => Some("med_mp_a"),
        "med_cleanse_seal_mingxin_bing" => Some("med_cleanse_seal_a"),
        "med_cleanse_debuff_yulou_bing" => Some("med_cleanse_debuff_a"),
        _ => None,
    }
}

/// Pure probability preview shared by server execution and client transparent UI.
pub fn preview_alchemy_rates(
    spec: &LifeSkillSpec,
    recipe_id: &str,
    bonus_bps: u32,
) -> Result<AlchemyRatePreview, LifeError> {
    let recipe = find_recipe(spec, recipe_id)
        .ok_or_else(|| LifeError::UnknownRecipe(recipe_id.to_string()))?;
    if recipe.profession != LifeSkillKind::Alchemy || recipe.action != LifeActionKind::BrewMedicine
    {
        return Err(LifeError::UnknownRecipe(recipe_id.to_string()));
    }
    let eff = bonus_bps
        .min(spec.ranking.hard_cap_bps)
        .min(MAX_RANK_BONUS_BPS_CAP);
    let cfg = &spec.alchemy;
    let scale = BPS_SCALE as u128;

    if recipe.allow_double_yield {
        let extra = ((eff as u128) * (cfg.combat_double_yield_bonus_scale_bps as u128) / scale)
            as u32;
        let double_yield_chance_bps = cfg
            .combat_double_yield_base_bps
            .saturating_add(extra)
            .min(cfg.combat_double_yield_hard_cap_bps);
        let upgrade_eligible = recipe
            .output_medicine_id
            .as_deref()
            .and_then(bing_medicine_upgrade_target)
            .is_some();
        let grade_upgrade_chance_bps = if upgrade_eligible {
            ((eff as u128) * (BING_UPGRADE_SCALE_BPS as u128) / scale) as u32
        } else {
            0
        };
        Ok(AlchemyRatePreview {
            is_combat_medicine: true,
            double_yield_chance_bps,
            grade_upgrade_chance_bps,
            material_refund_chance_bps: 0,
            bound_wash_bonus_chance_bps: 0,
        })
    } else {
        let refund_extra =
            ((eff as u128) * (cfg.elixir_material_refund_bonus_scale_bps as u128) / scale) as u32;
        let material_refund_chance_bps = cfg
            .elixir_material_refund_base_bps
            .saturating_add(refund_extra)
            .min(ELIXIR_REFUND_HARD_CAP_BPS);
        let bound_wash_bonus_chance_bps =
            ((eff as u128) * (ELIXIR_BOUND_WASH_SCALE_BPS as u128) / scale) as u32;
        Ok(AlchemyRatePreview {
            is_combat_medicine: false,
            double_yield_chance_bps: 0,
            grade_upgrade_chance_bps: 0,
            material_refund_chance_bps,
            bound_wash_bonus_chance_bps,
        })
    }
}

/// Execute one deterministic Alchemy brewing operation.
pub fn execute_alchemy(
    spec: &LifeSkillSpec,
    data: &GameData,
    ctx: &CraftContext,
    recipe_id: &str,
    available_silver: u64,
    available_materials: &BTreeMap<String, u32>,
) -> Result<AlchemyOutcome, LifeError> {
    assert_can_execute(&ctx.crafter_profile, LifeSkillKind::Alchemy)?;
    let recipe = find_recipe(spec, recipe_id)
        .ok_or_else(|| LifeError::UnknownRecipe(recipe_id.to_string()))?;
    if recipe.profession != LifeSkillKind::Alchemy || recipe.action != LifeActionKind::BrewMedicine
    {
        return Err(LifeError::UnknownRecipe(recipe_id.to_string()));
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
    let rates = preview_alchemy_rates(spec, recipe_id, eff_bonus_bps)?;
    let mut seed = ctx.seed;

    let (
        output_item_id,
        output_medicine_id,
        output_grade,
        output_quantity,
        double_yield_triggered,
        upgraded_grade,
        refunded_materials,
        bonus_bound_item_id,
    ) = if rates.is_combat_medicine {
        let base_med_id = recipe.output_medicine_id.as_deref().ok_or_else(|| {
            LifeError::SpecInvariant(format!("combat alchemy recipe {recipe_id} missing medicine"))
        })?;
        let base_med = data
            .medicine(base_med_id)
            .ok_or_else(|| LifeError::UnknownRecipe(base_med_id.to_string()))?;

        let (final_med_id, final_grade, upgraded) = if rates.grade_upgrade_chance_bps > 0 {
            let (roll, next) = roll_bps(seed);
            seed = next;
            if roll < rates.grade_upgrade_chance_bps {
                if let Some(up_id) = bing_medicine_upgrade_target(base_med_id) {
                    let up_med = data
                        .medicine(up_id)
                        .ok_or_else(|| LifeError::UnknownRecipe(up_id.to_string()))?;
                    (up_med.id.clone(), up_med.grade, true)
                } else {
                    (base_med.id.clone(), base_med.grade, false)
                }
            } else {
                (base_med.id.clone(), base_med.grade, false)
            }
        } else {
            (base_med.id.clone(), base_med.grade, false)
        };

        let (dbl_roll, next) = roll_bps(seed);
        seed = next;
        let doubled = dbl_roll < rates.double_yield_chance_bps;
        let qty = if doubled { 2 } else { 1 };
        (
            final_med_id.clone(),
            Some(final_med_id),
            final_grade,
            qty,
            doubled,
            upgraded,
            Vec::new(),
            None,
        )
    } else {
        // Growth Elixir redline: NEVER double yield!
        let item_id = recipe.output_item_id.as_deref().ok_or_else(|| {
            LifeError::SpecInvariant(format!("elixir recipe {recipe_id} missing output_item_id"))
        })?;
        let item_def = data
            .resolve_item_def(item_id)
            .ok_or_else(|| LifeError::UnknownRecipe(item_id.to_string()))?;

        let (refund_roll, next) = roll_bps(seed);
        seed = next;
        let mut refunded = Vec::new();
        if refund_roll < rates.material_refund_chance_bps {
            if let Some(first_mat) = recipe.materials.first() {
                refunded.push(RecipeMaterialReq {
                    item_id: first_mat.item_id.clone(),
                    count: 1,
                });
            }
        }

        let (wash_roll, next) = roll_bps(seed);
        seed = next;
        let bonus_bound = if wash_roll < rates.bound_wash_bonus_chance_bps {
            Some(BOUND_WASH_ITEM_ID.to_string())
        } else {
            None
        };

        (
            item_def.id.as_str().to_string(),
            None,
            item_def.fixed_grade.unwrap_or(Grade::Bing),
            1,
            false,
            false,
            refunded,
            bonus_bound,
        )
    };

    let base_quality = grade_quality_bonus_bps(output_grade);
    let highlight_quality = if double_yield_triggered || upgraded_grade || bonus_bound_item_id.is_some()
    {
        base_quality.max(3_500)
    } else {
        base_quality
    };
    let score_gained = compute_craft_score_with_commission_bps(
        recipe.vigor_cost,
        recipe.score_tier_bps,
        highlight_quality,
        ctx.is_commission,
        spec.ranking.commission_score_bonus_bps,
    );
    let with_vigor = LifeProfile {
        vigor: next_vigor,
        ..ctx.crafter_profile
    };
    let next_profile = record_craft_score(&with_vigor, score_gained);

    Ok(AlchemyOutcome {
        recipe_id: recipe.id.clone(),
        output_item_id,
        output_medicine_id,
        output_grade,
        is_tradable: output_grade.is_tradable(),
        output_quantity,
        double_yield_triggered,
        upgraded_grade,
        refunded_materials,
        bonus_bound_item_id,
        vigor_spent,
        silver_spent: recipe.silver_cost,
        consumed_materials: recipe.materials.clone(),
        score_gained,
        bonus_bps_applied: eff_bonus_bps,
        next_profile,
        next_seed: seed,
    })
}
