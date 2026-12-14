//! Pure craft & taming sub-modules (`equip_forge`, `alchemy`, `artifact_craft`, `beast_taming`)
//! plus shared fixed-point five-tier grade-weight shifting (`apply_grade_weight_shift`).

pub mod alchemy;
pub mod artifact_craft;
pub mod beast_taming;
pub mod equip_forge;
pub mod pet_rating_util;

use game_data::Grade;
use serde::{Deserialize, Serialize};

use crate::ports::{grade_weight_pairs, total_grade_weight_bps, FiveGradeWeights};
use crate::rng::weighted_pick_index;
use crate::spec::{EquipForgeConfig, LifeSkillSpec};
use crate::{BPS_SCALE, MAX_RANK_BONUS_BPS_CAP};

/// Bounds and shift multipliers governing five-tier (`戊/丁/丙/乙/甲`) weight migration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GradeShiftCaps {
    pub max_bonus_bps: u32,
    pub jia_shift_mult_bps: u32,
    pub yi_shift_mult_bps: u32,
    pub bing_shift_mult_bps: u32,
    pub max_jia_weight_bps: u32,
}

/// Pure constructor deriving `GradeShiftCaps` from `EquipForgeConfig` and `hard_cap_bps`.
pub const fn grade_shift_caps_from_equip_forge(
    cfg: &EquipForgeConfig,
    hard_cap_bps: u32,
) -> GradeShiftCaps {
    let max_bonus_bps = if hard_cap_bps < MAX_RANK_BONUS_BPS_CAP {
        hard_cap_bps
    } else {
        MAX_RANK_BONUS_BPS_CAP
    };
    GradeShiftCaps {
        max_bonus_bps,
        jia_shift_mult_bps: cfg.jia_shift_mult_bps,
        yi_shift_mult_bps: cfg.yi_shift_mult_bps,
        bing_shift_mult_bps: cfg.bing_shift_mult_bps,
        max_jia_weight_bps: cfg.max_jia_weight_bps,
    }
}

/// Convenience helper extracting `GradeShiftCaps` directly from `LifeSkillSpec`.
pub const fn spec_equip_grade_shift_caps(spec: &LifeSkillSpec) -> GradeShiftCaps {
    grade_shift_caps_from_equip_forge(&spec.equip_forge, spec.ranking.hard_cap_bps)
}

/// Smoothly migrate basis-point probability weight from low tiers (`Wu`/`Ding`) into higher tiers
/// (`Bing`/`Yi`/`Jia`) according to `bonus_bps`, while strictly conserving total weight (`10_000`)
/// and enforcing `jia_bps <= max(caps.max_jia_weight_bps, base.jia_bps)`.
///
/// Calibration example (`equip_forge` defaults, `bonus_bps = 1500` Rank 1):
/// - `Wu 2000 -> 1800`, `Ding 3500 -> 3151`, `Bing 3000 -> 3270`, `Yi 1300 -> 1534`, `Jia 200 -> 245`
/// - Total remains strictly `10_000 bps`; Top 1 Jia rate is `2.45%` vs baseline `2.00%`.
pub const fn apply_grade_weight_shift(
    base: FiveGradeWeights,
    bonus_bps: u32,
    caps: GradeShiftCaps,
) -> FiveGradeWeights {
    let eff_bonus = if bonus_bps <= caps.max_bonus_bps {
        bonus_bps
    } else {
        caps.max_bonus_bps
    };
    if eff_bonus == 0 {
        return base;
    }

    let low_pool = base.wu_bps.saturating_add(base.ding_bps);
    if low_pool == 0 {
        return base;
    }

    let denom = (BPS_SCALE as u128) * (BPS_SCALE as u128);
    let raw_jia = ((base.jia_bps as u128)
        * (eff_bonus as u128)
        * (caps.jia_shift_mult_bps as u128)
        / denom) as u32;
    let jia_headroom = caps.max_jia_weight_bps.saturating_sub(base.jia_bps);
    let mut add_jia = if raw_jia <= jia_headroom {
        raw_jia
    } else {
        jia_headroom
    };

    let mut add_yi = ((base.yi_bps as u128)
        * (eff_bonus as u128)
        * (caps.yi_shift_mult_bps as u128)
        / denom) as u32;
    let mut add_bing = ((base.bing_bps as u128)
        * (eff_bonus as u128)
        * (caps.bing_shift_mult_bps as u128)
        / denom) as u32;

    // Guarantee we never drain more weight than exists in `(wu_bps + ding_bps)`.
    let desired = add_jia.saturating_add(add_yi).saturating_add(add_bing);
    if desired > low_pool {
        let mut excess = desired - low_pool;
        let trim_bing = if add_bing < excess { add_bing } else { excess };
        add_bing -= trim_bing;
        excess -= trim_bing;

        let trim_yi = if add_yi < excess { add_yi } else { excess };
        add_yi -= trim_yi;
        excess -= trim_yi;

        let trim_jia = if add_jia < excess { add_jia } else { excess };
        add_jia -= trim_jia;
    }

    let total_shift = add_jia + add_yi + add_bing;
    let raw_drain_wu = ((total_shift as u128) * (base.wu_bps as u128) / (low_pool as u128)) as u32;
    let mut drain_wu = if raw_drain_wu <= base.wu_bps {
        raw_drain_wu
    } else {
        base.wu_bps
    };
    let mut drain_ding = total_shift.saturating_sub(drain_wu);
    if drain_ding > base.ding_bps {
        let spill = drain_ding - base.ding_bps;
        drain_ding = base.ding_bps;
        drain_wu = drain_wu.saturating_add(spill);
        if drain_wu > base.wu_bps {
            drain_wu = base.wu_bps;
        }
    }

    FiveGradeWeights {
        wu_bps: base.wu_bps - drain_wu,
        ding_bps: base.ding_bps - drain_ding,
        bing_bps: base.bing_bps + add_bing,
        yi_bps: base.yi_bps + add_yi,
        jia_bps: base.jia_bps + add_jia,
    }
}

/// Pure clamp floor rule for XianLife crafting: raises any rolled grade below `min_grade` up to
/// `min_grade`, leaving grades at or above `min_grade` untouched.
pub const fn apply_five_grade_floor(rolled: Grade, min_grade: Option<Grade>) -> Grade {
    match min_grade {
        Some(floor) if rolled.rank_index() < floor.rank_index() => floor,
        _ => rolled,
    }
}

/// Pure clamp projection of `FiveGradeWeights` under an optional `min_grade` floor.
/// Conserves `10_000 bps` total weight while keeping weights strictly above `min_grade` unchanged.
pub const fn apply_five_grade_floor_to_weights(
    weights: FiveGradeWeights,
    min_grade: Option<Grade>,
) -> FiveGradeWeights {
    match min_grade {
        None | Some(Grade::Wu) => weights,
        Some(Grade::Ding) => FiveGradeWeights {
            wu_bps: 0,
            ding_bps: weights.wu_bps.saturating_add(weights.ding_bps),
            bing_bps: weights.bing_bps,
            yi_bps: weights.yi_bps,
            jia_bps: weights.jia_bps,
        },
        Some(Grade::Bing) => FiveGradeWeights {
            wu_bps: 0,
            ding_bps: 0,
            bing_bps: weights
                .wu_bps
                .saturating_add(weights.ding_bps)
                .saturating_add(weights.bing_bps),
            yi_bps: weights.yi_bps,
            jia_bps: weights.jia_bps,
        },
        Some(Grade::Yi) => FiveGradeWeights {
            wu_bps: 0,
            ding_bps: 0,
            bing_bps: 0,
            yi_bps: weights
                .wu_bps
                .saturating_add(weights.ding_bps)
                .saturating_add(weights.bing_bps)
                .saturating_add(weights.yi_bps),
            jia_bps: weights.jia_bps,
        },
        Some(Grade::Jia) => FiveGradeWeights {
            wu_bps: 0,
            ding_bps: 0,
            bing_bps: 0,
            yi_bps: 0,
            jia_bps: weights
                .wu_bps
                .saturating_add(weights.ding_bps)
                .saturating_add(weights.bing_bps)
                .saturating_add(weights.yi_bps)
                .saturating_add(weights.jia_bps),
        },
    }
}

/// Deterministic five-tier grade roll using pure SplitMix64 `weighted_pick_index`.
pub fn roll_five_grade(seed: u64, weights: FiveGradeWeights) -> (Grade, u64) {
    let pairs = grade_weight_pairs(weights);
    let raw_weights = [pairs[0].1, pairs[1].1, pairs[2].1, pairs[3].1, pairs[4].1];
    match weighted_pick_index(seed, &raw_weights) {
        Some((idx, next_seed)) => (pairs[idx].0, next_seed),
        None => (Grade::Wu, seed),
    }
}

/// Pure fixed-point expected economic value helper (`sum(weight_i * value_i) / total_weight`).
/// Returns `value * 10_000` scaled units (`total_weight` is normally `10_000`).
pub const fn expected_grade_value_scaled(weights: FiveGradeWeights, values: [u64; 5]) -> u128 {
    let total = total_grade_weight_bps(weights) as u128;
    if total == 0 {
        return 0;
    }
    let weighted_sum = (weights.wu_bps as u128) * (values[0] as u128)
        + (weights.ding_bps as u128) * (values[1] as u128)
        + (weights.bing_bps as u128) * (values[2] as u128)
        + (weights.yi_bps as u128) * (values[3] as u128)
        + (weights.jia_bps as u128) * (values[4] as u128);
    weighted_sum * (BPS_SCALE as u128) / total
}
