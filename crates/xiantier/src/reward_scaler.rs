//! Pure-functional four-channel reward multiplier engine (`1★ 戊-` .. `7★ 甲+`).
//!
//! Scales silver, stackable materials (via unbiased deterministic fractional rounding),
//! bonus drop rolls + high-grade weight shift, ultra-rare S/Jia treasure rates (hard-capped <= 2.20x),
//! and mild XianLife battle vigor linkage.

use game_data::{ChallengeStar, DialogueChallengeKind, GameData, Grade};

use crate::dialogue_catalog::resolve_and_validate_star;
use crate::error::TierError;
use crate::ports::RewardScaleSpec;
use crate::rng::{derive_seed, roll_bps};
use crate::tier_profile::resolve_tier_spec;
use crate::{BPS_SCALE, MAX_RARE_TREASURE_MULT_BPS_CAP};

/// Resolve the validated four-channel `RewardScaleSpec` for `(kind, star)`.
pub fn compute_reward_scale(
    data: &GameData,
    kind: DialogueChallengeKind,
    star: ChallengeStar,
) -> Result<RewardScaleSpec, TierError> {
    let validated_star = resolve_and_validate_star(data, kind, Some(star))?;
    let spec = resolve_tier_spec(data, validated_star)?;
    let hard_cap = data
        .challenge_tiers
        .rare_treasure_mult_cap_bps
        .min(MAX_RARE_TREASURE_MULT_BPS_CAP);
    if spec.rare_treasure_mult_bps > hard_cap {
        return Err(TierError::RareMultiplierCapExceeded {
            bps: spec.rare_treasure_mult_bps,
            cap_bps: hard_cap,
        });
    }

    Ok(RewardScaleSpec {
        kind,
        star: validated_star,
        silver_mult_bps: spec.silver_mult_bps,
        material_qty_mult_bps: spec.material_qty_mult_bps,
        extra_roll_guaranteed: spec.extra_roll_guaranteed,
        extra_roll_chance_bps: spec.extra_roll_chance_bps,
        high_grade_weight_shift_bps: spec.high_grade_weight_shift_bps,
        rare_treasure_mult_bps: spec.rare_treasure_mult_bps,
        vigor_mult_bps: spec.vigor_mult_bps,
    })
}

/// Deterministically scale a silver reward using fixed-point rounding (`>= 1` when `base_silver > 0`).
pub const fn scale_silver(base_silver: u32, scale: &RewardScaleSpec) -> u32 {
    if base_silver == 0 {
        return 0;
    }
    let scaled = (((base_silver as u64) * (scale.silver_mult_bps as u64) + (BPS_SCALE as u64 / 2))
        / (BPS_SCALE as u64)) as u32;
    if scaled == 0 { 1 } else { scaled }
}

/// Unbiased deterministic fractional-rounding quantity scaler (`E[out] == base_qty * mult_bps / 10_000`).
///
/// Prevents low-quantity truncation loss (e.g. `base=1, mult=1.25x` yields `1` 75% and `2` 25% of the time).
pub const fn scale_quantity_deterministic(base_qty: u32, mult_bps: u32, seed: u64) -> u32 {
    if base_qty == 0 || mult_bps == 0 {
        return 0;
    }
    let numerator = (base_qty as u64) * (mult_bps as u64);
    let whole = (numerator / (BPS_SCALE as u64)) as u32;
    let rem_bps = (numerator % (BPS_SCALE as u64)) as u32;
    if rem_bps == 0 {
        return whole;
    }
    let mixed = derive_seed(seed, 0xA409_3822_299F_31D0);
    let (_, bump) = roll_bps(mixed, rem_bps);
    whole.saturating_add(bump as u32)
}

/// Guaranteed-floor variant returning at least `1` whenever `base_qty > 0` (for anchor guaranteed items).
pub const fn scale_quantity_at_least_one(base_qty: u32, mult_bps: u32, seed: u64) -> u32 {
    if base_qty == 0 {
        return 0;
    }
    let out = scale_quantity_deterministic(base_qty, mult_bps, seed);
    if out == 0 { 1 } else { out }
}

/// Resolve total bonus loot-table rolls (`guaranteed + deterministic probabilistic roll`).
pub const fn resolve_extra_rolls(scale: &RewardScaleSpec, seed: u64) -> u8 {
    let extra = if scale.extra_roll_chance_bps == 0 {
        0
    } else {
        let mixed = derive_seed(seed, 0x243F_6A88_85A3_08D3);
        let (_, hit) = roll_bps(mixed, scale.extra_roll_chance_bps);
        hit as u8
    };
    scale.extra_roll_guaranteed.saturating_add(extra)
}

/// Scale a basis-point drop probability (`0..=10_000`) clamped strictly by `cap_bps.min(10_000)`.
pub const fn scale_chance_bps(base_chance_bps: u32, mult_bps: u32, cap_bps: u32) -> u32 {
    if base_chance_bps == 0 || mult_bps == 0 {
        return 0;
    }
    let hard_cap = if cap_bps < BPS_SCALE { cap_bps } else { BPS_SCALE };
    let scaled = (((base_chance_bps as u64) * (mult_bps as u64) + (BPS_SCALE as u64 / 2))
        / (BPS_SCALE as u64)) as u32;
    if scaled > hard_cap {
        hard_cap
    } else if scaled == 0 {
        1
    } else {
        scaled
    }
}

/// Gently shift weighted drop-pool weights upward for `Yi` (+0.5x shift) and `Jia` (+1.0x shift) entries.
pub const fn shift_grade_weight(base_weight: u32, grade: Option<Grade>, shift_bps: u32) -> u32 {
    if base_weight == 0 || shift_bps == 0 {
        return base_weight;
    }
    let bonus_bps = match grade {
        Some(Grade::Jia) => shift_bps,
        Some(Grade::Yi) => shift_bps / 2,
        _ => 0,
    };
    if bonus_bps == 0 {
        return base_weight;
    }
    let total_bps = BPS_SCALE.saturating_add(bonus_bps);
    (((base_weight as u64) * (total_bps as u64) + (BPS_SCALE as u64 / 2)) / (BPS_SCALE as u64)) as u32
}

/// Scale a positive battle victory vigor gain while strictly honoring XianLife's `win => delta >= 1` law.
pub const fn scale_vigor_gain(base_vigor: u32, scale: &RewardScaleSpec) -> u32 {
    if base_vigor == 0 {
        return 0;
    }
    let scaled = (((base_vigor as u64) * (scale.vigor_mult_bps as u64) + (BPS_SCALE as u64 / 2))
        / (BPS_SCALE as u64)) as u32;
    if scaled == 0 { 1 } else { scaled }
}

/// Format a concise Guofeng combat-settlement reward multiplier banner for battle logs & UI feedback.
pub fn format_reward_scale_banner(scale: &RewardScaleSpec) -> String {
    let silver_x = (scale.silver_mult_bps as f32) / (BPS_SCALE as f32);
    let mat_x = (scale.material_qty_mult_bps as f32) / (BPS_SCALE as f32);
    let rare_x = (scale.rare_treasure_mult_bps as f32) / (BPS_SCALE as f32);
    format!(
        "【{}★ {}｜银两×{silver_x:.2} · 材料×{mat_x:.2} · 至宝×{rare_x:.2}】",
        scale.star.as_u8(),
        scale.star.zh_badge()
    )
}
