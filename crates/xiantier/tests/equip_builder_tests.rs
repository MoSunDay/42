//! Exhaustive 4-class × 7-star equipment, gem, potential, burn, enlightenment & appearance tests.

use game_data::{ChallengeStar, ClassId, GameData, Grade};
use xiantier::{
    build_tiered_equipment, build_tiered_equipment_with_stage_offset, class_enlightenment_school,
    class_slot_gem, CANONICAL_EQUIP_SLOTS,
};

#[test]
fn all_four_classes_and_seven_stars_satisfy_gem_slot_and_anchor_redlines() {
    let data = GameData::load_embedded().unwrap();
    let classes = [
        ClassId::Tianjian,
        ClassId::Xuanlei,
        ClassId::Lingxu,
        ClassId::Jishi,
    ];

    for class_id in classes {
        for slot in CANONICAL_EQUIP_SLOTS {
            let gem_kind = class_slot_gem(class_id, slot);
            let gem_spec = data
                .gems
                .gems
                .iter()
                .find(|g| g.kind == gem_kind)
                .expect("gem kind must exist in gems.toml");
            assert!(
                gem_spec.allowed_slots.contains(&slot),
                "class {class_id:?} slot {slot:?} assigned illegal gem {gem_kind:?}"
            );
        }

        let mut prev_primary_sum = 0u32;
        for star in ChallengeStar::all() {
            let bp = build_tiered_equipment(&data, class_id, star, 2026_1213).unwrap();
            assert_eq!(bp.equipped_items.len(), 6);
            assert_eq!(bp.appearances.len(), 6);

            let primary_sum: u32 = bp.equipped_items.iter().map(|i| i.primary_value).sum();
            let gem_levels: Vec<u8> = bp.equipped_items.iter().map(|i| i.gem_level).collect();
            let enl_count = bp
                .equipped_items
                .iter()
                .filter(|i| i.enlightenment.is_some())
                .count();

            match star {
                ChallengeStar::Star1WuMinus => {
                    assert_eq!(bp.equip_grade, Grade::Wu);
                    assert!(bp.base_stat_scale_bps < 10_000);
                    assert!(gem_levels.iter().all(|&lv| lv == 0));
                    assert!(bp.equipped_items.iter().all(|i| i.gem_kind.is_none()));
                    assert!(!bp.burn_active && !bp.potential_active);
                    assert_eq!(enl_count, 0);
                }
                ChallengeStar::Star6Jia => {
                    assert_eq!(bp.equip_grade, Grade::Jia);
                    assert!(gem_levels.iter().all(|&lv| lv == data.gems.max_safe_level));
                    assert!(!bp.burn_active && !bp.potential_active);
                    assert_eq!(enl_count, 6);
                }
                ChallengeStar::Star7JiaPlus => {
                    assert_eq!(bp.equip_grade, Grade::Jia);
                    assert!(gem_levels.iter().all(|&lv| lv == data.gems.max_potential_level));
                    assert!(bp.burn_active && bp.potential_active);
                    assert!(bp.equipped_items.iter().all(|i| i.burn_active && i.potential_active));
                    assert!(bp.appearances.iter().all(|a| a.burn_active && a.grade == Grade::Jia));
                    assert_eq!(enl_count, 6);
                    let school = class_enlightenment_school(class_id);
                    let max_val = data
                        .enlightenment
                        .schools
                        .iter()
                        .find(|s| s.school == school)
                        .unwrap()
                        .ranges
                        .jia
                        .max;
                    assert!(bp
                        .equipped_items
                        .iter()
                        .all(|i| i.enlightenment.as_ref().unwrap().value == max_val));
                }
                _ => {
                    assert_eq!(bp.equip_grade, star.base_grade());
                    assert!(!bp.burn_active && !bp.potential_active);
                }
            }

            if star == ChallengeStar::Star7JiaPlus {
                assert_eq!(primary_sum, prev_primary_sum);
            } else {
                assert!(
                    primary_sum > prev_primary_sum,
                    "primary_sum must strictly rise from previous tier to {star:?}"
                );
            }
            prev_primary_sum = primary_sum;
        }
    }
}

#[test]
fn equipment_builder_is_deterministic_and_supports_stage_offsets() {
    let data = GameData::load_embedded().unwrap();
    let a = build_tiered_equipment(&data, ClassId::Lingxu, ChallengeStar::Star6Jia, 999).unwrap();
    let b = build_tiered_equipment(&data, ClassId::Lingxu, ChallengeStar::Star6Jia, 999).unwrap();
    assert_eq!(a, b);

    let stage1 = build_tiered_equipment_with_stage_offset(
        &data,
        ClassId::Tianjian,
        ChallengeStar::Star4Bing,
        9_300,
        42,
    )
    .unwrap();
    let stage5 = build_tiered_equipment_with_stage_offset(
        &data,
        ClassId::Tianjian,
        ChallengeStar::Star4Bing,
        10_700,
        42,
    )
    .unwrap();
    let sum1: u32 = stage1.equipped_items.iter().map(|i| i.primary_value).sum();
    let sum5: u32 = stage5.equipped_items.iter().map(|i| i.primary_value).sum();
    assert!(sum5 > sum1);
    assert_eq!(stage1.equip_grade, Grade::Bing);
    assert_eq!(stage5.equip_grade, Grade::Bing);
}
