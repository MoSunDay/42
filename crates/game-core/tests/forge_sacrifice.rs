//! Core deterministic tests for Equipment Forge Sacrifice (`打造祭炼`) rules & floor clamp.

use game_core::{
    apply_sacrifice_to_pool, burn_equipment, compute_guaranteed_min_grade, compute_sacrifice_value,
    craft_unidentified_equipment_with_floor, empty_forge_sacrifice_pool,
    forge_sacrifice_to_snapshot, generate_equipment_with_appearance, identify_equipment,
    validate_equipment_for_sacrifice, DeterministicRng, GradeWeights, MaterialInventory,
};
use game_data::{EquipSlot, GameData, Grade};

fn starter_mats(data: &GameData, app_id: &str) -> MaterialInventory {
    let app = data.equipment_appearance(app_id).unwrap();
    let mut inv = MaterialInventory::new();
    for req in &app.required_materials {
        inv.add(req.material_id.clone(), req.count * 500);
    }
    inv
}

#[test]
fn identify_respects_all_three_sacrifice_floors_across_200_seeds() {
    let data = GameData::load_embedded().unwrap();
    let app_id = "app_armor_qingyun_robe";
    let weights = GradeWeights::from_craft_config(&data.economy.salvage_and_craft);

    for (floor, expected_min_rank) in [
        (Grade::Bing, Grade::Bing.rank_index()),
        (Grade::Yi, Grade::Yi.rank_index()),
        (Grade::Jia, Grade::Jia.rank_index()),
    ] {
        let mut inv = starter_mats(&data, app_id);
        let mut hit_above_floor = false;
        for seed in 1u64..=200 {
            let mut blank = craft_unidentified_equipment_with_floor(
                &data,
                1000 + seed,
                app_id,
                &mut inv,
                Some(floor),
            )
            .unwrap();
            assert_eq!(blank.guaranteed_min_grade, Some(floor));
            let mut rng = DeterministicRng::new(seed * 0x9E37_79B9);
            let grade = identify_equipment(&data, &mut blank, weights, &mut rng).unwrap();
            assert!(
                grade.rank_index() >= expected_min_rank,
                "floor {:?} violated: rolled {:?} on seed {seed}",
                floor,
                grade
            );
            assert!(blank.identified);
            assert_eq!(blank.guaranteed_min_grade, None);
            if grade.rank_index() > expected_min_rank {
                hit_above_floor = true;
            }
        }
        if floor != Grade::Jia {
            assert!(
                hit_above_floor,
                "clamp floor {:?} must still allow rolling higher grades naturally",
                floor
            );
        }
    }
}

#[test]
fn sacrifice_validation_enforces_tier_state_and_full_cap() {
    let data = GameData::load_embedded().unwrap();
    let empty = empty_forge_sacrifice_pool();

    // Wu & Ding rejected
    let wu = generate_equipment_with_appearance(&data, 1, EquipSlot::Armor, Grade::Wu, None).unwrap();
    let ding = generate_equipment_with_appearance(&data, 2, EquipSlot::Armor, Grade::Ding, None).unwrap();
    assert!(validate_equipment_for_sacrifice(&wu, empty).is_err());
    assert!(validate_equipment_for_sacrifice(&ding, empty).is_err());

    // Equipped rejected
    let mut eq_bing = generate_equipment_with_appearance(&data, 3, EquipSlot::Armor, Grade::Bing, None).unwrap();
    eq_bing.equipped = true;
    assert!(validate_equipment_for_sacrifice(&eq_bing, empty).is_err());

    // Burning rejected
    let mut burn_yi = generate_equipment_with_appearance(&data, 4, EquipSlot::Armor, Grade::Yi, None).unwrap();
    burn_equipment(&data, &mut burn_yi, 1, true).unwrap();
    assert!(validate_equipment_for_sacrifice(&burn_yi, empty).is_err());

    // Unidentified rejected
    let mut inv = starter_mats(&data, "app_armor_qingyun_robe");
    let blank = craft_unidentified_equipment_with_floor(&data, 5, "app_armor_qingyun_robe", &mut inv, None).unwrap();
    assert!(validate_equipment_for_sacrifice(&blank, empty).is_err());

    // Valid progression: 1 Bing -> 5 Bing (= 1 Yi) -> +1 Yi (= 10 -> Yi floor) -> +4 Jia -> full 100
    let bing = generate_equipment_with_appearance(&data, 6, EquipSlot::Armor, Grade::Bing, None).unwrap();
    let yi = generate_equipment_with_appearance(&data, 7, EquipSlot::Armor, Grade::Yi, None).unwrap();
    let jia = generate_equipment_with_appearance(&data, 8, EquipSlot::Armor, Grade::Jia, None).unwrap();

    let mut pool = empty;
    for _ in 0..5 {
        assert_eq!(validate_equipment_for_sacrifice(&bing, pool).unwrap(), 1);
        pool = apply_sacrifice_to_pool(pool, Grade::Bing).unwrap();
    }
    assert_eq!(compute_sacrifice_value(pool), 5);
    assert_eq!(compute_guaranteed_min_grade(pool), Some(Grade::Bing));

    assert_eq!(validate_equipment_for_sacrifice(&yi, pool).unwrap(), 5);
    pool = apply_sacrifice_to_pool(pool, Grade::Yi).unwrap();
    assert_eq!(compute_sacrifice_value(pool), 10);
    assert_eq!(compute_guaranteed_min_grade(pool), Some(Grade::Yi));

    for _ in 0..4 {
        if compute_sacrifice_value(pool) < 100 {
            assert_eq!(validate_equipment_for_sacrifice(&jia, pool).unwrap(), 25);
            pool = apply_sacrifice_to_pool(pool, Grade::Jia).unwrap();
        }
    }
    let snap = forge_sacrifice_to_snapshot(pool);
    assert_eq!(snap.bing_count, 5);
    assert_eq!(snap.yi_count, 1);
    assert_eq!(snap.jia_count, 4);
    assert_eq!(snap.sacrifice_value, 100);
    assert_eq!(snap.max_value, 100);
    assert_eq!(snap.guaranteed_min_grade, Some(Grade::Jia));
    assert!(validate_equipment_for_sacrifice(&bing, pool).is_err());
}
