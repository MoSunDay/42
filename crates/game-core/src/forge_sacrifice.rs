//! Pure-functional Equipment Forge Sacrifice (`打造祭炼`) domain model.
//!
//! Unified 5-base conversion rules (strictly Tiangan five-tier `戊 < 丁 < 丙 < 乙 < 甲`):
//! - `1 丙 = 1` sacrifice point (`>= 1` guarantees crafted output `>= 丙`)
//! - `1 乙 = 5` sacrifice points (`5 丙 = 1 乙`; `2 乙 = 10` guarantees crafted output `>= 乙`)
//! - `1 甲 = 25` sacrifice points (`5 乙 = 1 甲`; `4 甲 = 100` = full gauge guarantees `甲`)
//! - Guaranteed floor clamps rolled grades below the floor up to the floor while keeping
//!   probabilities for grades strictly above the floor unchanged.

use game_data::Grade;
use serde::{Deserialize, Serialize};
use shared_proto::{
    EquipSnapshot, ForgeSacrificeSnapshot, GameErrorCode, ItemContainer, FORGE_SACRIFICE_MAX_VALUE,
};

use crate::equipment::{EquipmentInstance, GradeWeights};
use crate::error::CoreError;

/// Sacrifice value of a single identified `丙` equipment.
pub const FORGE_SACRIFICE_BING_VALUE: u32 = 1;
/// Sacrifice value of a single identified `乙` equipment (`5 丙 = 1 乙`).
pub const FORGE_SACRIFICE_YI_VALUE: u32 = 5;
/// Sacrifice value of a single identified `甲` equipment (`5 乙 = 1 甲`).
pub const FORGE_SACRIFICE_JIA_VALUE: u32 = 25;

/// Minimum sacrifice value required to guarantee `>= 丙` (`1 丙`).
pub const FORGE_SACRIFICE_BING_THRESHOLD: u32 = 1;
/// Minimum sacrifice value required to guarantee `>= 乙` (`2 乙 = 10`).
pub const FORGE_SACRIFICE_YI_THRESHOLD: u32 = 10;
/// Minimum sacrifice value required to guarantee `>= 甲` (`4 甲 = 100`, full gauge).
pub const FORGE_SACRIFICE_JIA_THRESHOLD: u32 = FORGE_SACRIFICE_MAX_VALUE;

/// Immutable counts of sacrificed equipment accumulated in a character's forge furnace.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeSacrificePool {
    pub bing_count: u32,
    pub yi_count: u32,
    pub jia_count: u32,
}

/// Pure constructor for an empty forge sacrifice pool.
pub const fn empty_forge_sacrifice_pool() -> ForgeSacrificePool {
    ForgeSacrificePool {
        bing_count: 0,
        yi_count: 0,
        jia_count: 0,
    }
}

/// Pure sacrifice value of one identified equipment piece by five-tier Tiangan `Grade`.
/// Returns `None` for bound low tiers (`戊 / 丁`), which must be salvaged instead.
pub const fn sacrifice_value_for_grade(grade: Grade) -> Option<u32> {
    match grade {
        Grade::Wu | Grade::Ding => None,
        Grade::Bing => Some(FORGE_SACRIFICE_BING_VALUE),
        Grade::Yi => Some(FORGE_SACRIFICE_YI_VALUE),
        Grade::Jia => Some(FORGE_SACRIFICE_JIA_VALUE),
    }
}

/// Pure uncapped 5-base sacrifice value (`bing * 1 + yi * 5 + jia * 25`).
pub const fn compute_raw_sacrifice_value(pool: ForgeSacrificePool) -> u32 {
    pool.bing_count
        .saturating_mul(FORGE_SACRIFICE_BING_VALUE)
        .saturating_add(pool.yi_count.saturating_mul(FORGE_SACRIFICE_YI_VALUE))
        .saturating_add(pool.jia_count.saturating_mul(FORGE_SACRIFICE_JIA_VALUE))
}

/// Pure effective sacrifice value capped at `FORGE_SACRIFICE_MAX_VALUE` (`100` = 4 甲).
pub const fn compute_sacrifice_value(pool: ForgeSacrificePool) -> u32 {
    let raw = compute_raw_sacrifice_value(pool);
    if raw > FORGE_SACRIFICE_MAX_VALUE {
        FORGE_SACRIFICE_MAX_VALUE
    } else {
        raw
    }
}

/// Pure predicate checking whether the forge sacrifice pool has reached full gauge (`4 甲 = 100`).
pub const fn is_sacrifice_pool_full(pool: ForgeSacrificePool) -> bool {
    compute_sacrifice_value(pool) >= FORGE_SACRIFICE_MAX_VALUE
}

/// Pure predicate checking whether any sacrifice value has been accumulated.
pub const fn has_active_sacrifice(pool: ForgeSacrificePool) -> bool {
    compute_sacrifice_value(pool) > 0
}

/// Pure floor resolution from converted sacrifice value:
/// - `0` -> `None`
/// - `1..10` -> `Some(Grade::Bing)` (`1 丙` guarantees `>= 丙`)
/// - `10..100` -> `Some(Grade::Yi)` (`2 乙` / `10 丙` guarantees `>= 乙`)
/// - `100` (full `4 甲`) -> `Some(Grade::Jia)` (guarantees `甲`)
pub const fn compute_guaranteed_min_grade(pool: ForgeSacrificePool) -> Option<Grade> {
    let val = compute_sacrifice_value(pool);
    if val >= FORGE_SACRIFICE_JIA_THRESHOLD {
        Some(Grade::Jia)
    } else if val >= FORGE_SACRIFICE_YI_THRESHOLD {
        Some(Grade::Yi)
    } else if val >= FORGE_SACRIFICE_BING_THRESHOLD {
        Some(Grade::Bing)
    } else {
        None
    }
}

/// Pure clamp floor rule: raises any rolled grade strictly below `min_grade` up to `min_grade`,
/// leaving grades at or above `min_grade` completely unchanged.
pub const fn apply_grade_floor(rolled: Grade, min_grade: Option<Grade>) -> Grade {
    match min_grade {
        Some(floor) if rolled.rank_index() < floor.rank_index() => floor,
        _ => rolled,
    }
}

/// Pure clamp projection of five-tier `GradeWeights` under an optional `min_grade` floor.
/// Conserves total weight while leaving weights strictly above `min_grade` untouched.
pub const fn apply_grade_floor_to_weights(
    weights: GradeWeights,
    min_grade: Option<Grade>,
) -> GradeWeights {
    match min_grade {
        None | Some(Grade::Wu) => weights,
        Some(Grade::Ding) => GradeWeights {
            wu: 0,
            ding: weights.wu.saturating_add(weights.ding),
            bing: weights.bing,
            yi: weights.yi,
            jia: weights.jia,
        },
        Some(Grade::Bing) => GradeWeights {
            wu: 0,
            ding: 0,
            bing: weights
                .wu
                .saturating_add(weights.ding)
                .saturating_add(weights.bing),
            yi: weights.yi,
            jia: weights.jia,
        },
        Some(Grade::Yi) => GradeWeights {
            wu: 0,
            ding: 0,
            bing: 0,
            yi: weights
                .wu
                .saturating_add(weights.ding)
                .saturating_add(weights.bing)
                .saturating_add(weights.yi),
            jia: weights.jia,
        },
        Some(Grade::Jia) => GradeWeights {
            wu: 0,
            ding: 0,
            bing: 0,
            yi: 0,
            jia: weights
                .wu
                .saturating_add(weights.ding)
                .saturating_add(weights.bing)
                .saturating_add(weights.yi)
                .saturating_add(weights.jia),
        },
    }
}

/// Pure validation checking whether an owned `EquipmentInstance` may be sacrificed into `pool`.
/// Returns the added sacrifice value (`1` / `5` / `25`) on success.
pub fn validate_equipment_for_sacrifice(
    item: &EquipmentInstance,
    pool: ForgeSacrificePool,
) -> Result<u32, CoreError> {
    if item.destroyed_epoch.is_some() {
        return Err(CoreError::rejected(
            GameErrorCode::ItemNotFound,
            "装备已销毁，无法投入祭炼",
        ));
    }
    if item.equipped {
        return Err(CoreError::rejected(
            GameErrorCode::ItemLockedInTrade,
            "已穿戴的装备不可祭炼，请先卸下至背包",
        ));
    }
    if !item.identified {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            "未鉴定装备坯件不可投入祭炼，请先完成鉴定",
        ));
    }
    if item.burn_active {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            "燃烧状态装备不可投入祭炼",
        ));
    }
    if item.potential_state.is_active() {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            "已激活潜能的高危装备受保护不可投入祭炼",
        ));
    }
    if is_sacrifice_pool_full(pool) {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            "祭炼炉已达满值（4甲 / 100），请先打造装备消耗本次祭炼",
        ));
    }
    sacrifice_value_for_grade(item.grade).ok_or_else(|| {
        CoreError::rejected(
            GameErrorCode::BadRequest,
            format!(
                "{}装备不可投入祭炼（仅丙/乙/甲品已鉴定装备可祭炼，戊/丁品请分解回收灵尘）",
                item.grade.zh_title()
            ),
        )
    })
}

/// Pure transition adding one `丙 / 乙 / 甲` equipment grade into `pool`.
pub fn apply_sacrifice_to_pool(
    pool: ForgeSacrificePool,
    grade: Grade,
) -> Result<ForgeSacrificePool, CoreError> {
    if is_sacrifice_pool_full(pool) {
        return Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            "祭炼炉已达满值（4甲 / 100），请先打造装备消耗本次祭炼",
        ));
    }
    match grade {
        Grade::Bing => Ok(ForgeSacrificePool {
            bing_count: pool.bing_count.saturating_add(1),
            ..pool
        }),
        Grade::Yi => Ok(ForgeSacrificePool {
            yi_count: pool.yi_count.saturating_add(1),
            ..pool
        }),
        Grade::Jia => Ok(ForgeSacrificePool {
            jia_count: pool.jia_count.saturating_add(1),
            ..pool
        }),
        Grade::Wu | Grade::Ding => Err(CoreError::rejected(
            GameErrorCode::BadRequest,
            format!(
                "{}装备不可投入祭炼（仅丙/乙/甲品已鉴定装备可祭炼）",
                grade.zh_title()
            ),
        )),
    }
}

/// Pure projection of `ForgeSacrificePool` to wire `ForgeSacrificeSnapshot`.
pub const fn forge_sacrifice_to_snapshot(pool: ForgeSacrificePool) -> ForgeSacrificeSnapshot {
    ForgeSacrificeSnapshot {
        bing_count: pool.bing_count,
        yi_count: pool.yi_count,
        jia_count: pool.jia_count,
        sacrifice_value: compute_sacrifice_value(pool),
        max_value: FORGE_SACRIFICE_MAX_VALUE,
        guaranteed_min_grade: compute_guaranteed_min_grade(pool),
    }
}

/// Pure UI/CLI eligibility filter for `EquipSnapshot` items in bag.
pub fn is_equipment_snapshot_sacrifice_eligible(eq: &EquipSnapshot) -> bool {
    eq.identified
        && !eq.equipped
        && eq.container == ItemContainer::Bag
        && !eq.burn_active
        && !eq.potential_active
        && sacrifice_value_for_grade(eq.grade).is_some()
}

/// Pure formatting helper describing how much sacrifice value remains for the next guarantee tier.
pub fn next_sacrifice_threshold_hint(snap: &ForgeSacrificeSnapshot) -> String {
    let val = snap.sacrifice_value;
    if val >= FORGE_SACRIFICE_JIA_THRESHOLD {
        "祭炼已满值（4甲 = 100）：下次打造必出甲品装备！".to_string()
    } else if val >= FORGE_SACRIFICE_YI_THRESHOLD {
        let need = FORGE_SACRIFICE_JIA_THRESHOLD - val;
        format!("当前保底：不低于乙品（再积 {need} 祭炼值达满值 100 保底甲品）")
    } else if val >= FORGE_SACRIFICE_BING_THRESHOLD {
        let need = FORGE_SACRIFICE_YI_THRESHOLD - val;
        format!("当前保底：不低于丙品（再积 {need} 祭炼值升至保底乙品）")
    } else {
        "未投入祭炼：投入 1丙 保底丙 / 2乙(10点) 保底乙 / 4甲(100满值) 保底甲".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_base_conversion_and_thresholds_match_spec() {
        let empty = empty_forge_sacrifice_pool();
        assert_eq!(compute_sacrifice_value(empty), 0);
        assert_eq!(compute_guaranteed_min_grade(empty), None);

        // 1 丙 -> >= 丙
        let one_bing = apply_sacrifice_to_pool(empty, Grade::Bing).unwrap();
        assert_eq!(compute_sacrifice_value(one_bing), 1);
        assert_eq!(compute_guaranteed_min_grade(one_bing), Some(Grade::Bing));

        // 5 丙 = 1 乙 (= 5 points, still >= 丙)
        let five_bing = ForgeSacrificePool { bing_count: 5, yi_count: 0, jia_count: 0 };
        let one_yi = ForgeSacrificePool { bing_count: 0, yi_count: 1, jia_count: 0 };
        assert_eq!(compute_sacrifice_value(five_bing), compute_sacrifice_value(one_yi));
        assert_eq!(compute_sacrifice_value(one_yi), 5);
        assert_eq!(compute_guaranteed_min_grade(one_yi), Some(Grade::Bing));

        // 2 乙 (= 10) or 10 丙 (= 10) or 1 乙 + 5 丙 (= 10) -> >= 乙
        let two_yi = ForgeSacrificePool { bing_count: 0, yi_count: 2, jia_count: 0 };
        let ten_bing = ForgeSacrificePool { bing_count: 10, yi_count: 0, jia_count: 0 };
        let mixed_yi = ForgeSacrificePool { bing_count: 5, yi_count: 1, jia_count: 0 };
        assert_eq!(compute_sacrifice_value(two_yi), 10);
        assert_eq!(compute_sacrifice_value(ten_bing), 10);
        assert_eq!(compute_sacrifice_value(mixed_yi), 10);
        assert_eq!(compute_guaranteed_min_grade(two_yi), Some(Grade::Yi));
        assert_eq!(compute_guaranteed_min_grade(ten_bing), Some(Grade::Yi));
        assert_eq!(compute_guaranteed_min_grade(mixed_yi), Some(Grade::Yi));

        // 3 甲 + 4 乙 + 4 丙 = 75 + 20 + 4 = 99 -> still >= 乙, not yet full
        let almost_full = ForgeSacrificePool { bing_count: 4, yi_count: 4, jia_count: 3 };
        assert_eq!(compute_sacrifice_value(almost_full), 99);
        assert_eq!(compute_guaranteed_min_grade(almost_full), Some(Grade::Yi));
        assert!(!is_sacrifice_pool_full(almost_full));

        // 4 甲 = 100 (full) -> >= 甲, and further sacrifices rejected
        let four_jia = ForgeSacrificePool { bing_count: 0, yi_count: 0, jia_count: 4 };
        assert_eq!(compute_sacrifice_value(four_jia), 100);
        assert_eq!(compute_guaranteed_min_grade(four_jia), Some(Grade::Jia));
        assert!(is_sacrifice_pool_full(four_jia));
        assert!(apply_sacrifice_to_pool(four_jia, Grade::Bing).is_err());

        // 20 乙 = 100 (full via 5-base conversion) -> >= 甲
        let twenty_yi = ForgeSacrificePool { bing_count: 0, yi_count: 20, jia_count: 0 };
        assert_eq!(compute_sacrifice_value(twenty_yi), 100);
        assert_eq!(compute_guaranteed_min_grade(twenty_yi), Some(Grade::Jia));
    }

    #[test]
    fn clamp_floor_preserves_higher_grade_weights() {
        let base = GradeWeights { wu: 20, ding: 35, bing: 30, yi: 13, jia: 2 };
        let bing_w = apply_grade_floor_to_weights(base, Some(Grade::Bing));
        assert_eq!(bing_w, GradeWeights { wu: 0, ding: 0, bing: 85, yi: 13, jia: 2 });

        let yi_w = apply_grade_floor_to_weights(base, Some(Grade::Yi));
        assert_eq!(yi_w, GradeWeights { wu: 0, ding: 0, bing: 0, yi: 98, jia: 2 });

        let jia_w = apply_grade_floor_to_weights(base, Some(Grade::Jia));
        assert_eq!(jia_w, GradeWeights { wu: 0, ding: 0, bing: 0, yi: 0, jia: 100 });

        assert_eq!(apply_grade_floor(Grade::Wu, Some(Grade::Bing)), Grade::Bing);
        assert_eq!(apply_grade_floor(Grade::Yi, Some(Grade::Bing)), Grade::Yi);
        assert_eq!(apply_grade_floor(Grade::Bing, Some(Grade::Yi)), Grade::Yi);
        assert_eq!(apply_grade_floor(Grade::Jia, Some(Grade::Yi)), Grade::Jia);
        assert_eq!(apply_grade_floor(Grade::Wu, Some(Grade::Jia)), Grade::Jia);
    }
}
