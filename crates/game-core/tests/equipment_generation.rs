use std::collections::{HashMap, HashSet};

use game_core::{
    compute_character_stats, equip_item, generate_equipment, generate_equipment_weighted,
    DeterministicRng, GradeWeights,
};
use game_data::{ClassId, EquipSlot, GameData, Grade};
use shared_proto::GameErrorCode;

#[test]
fn ten_thousand_generated_items_never_invert_grades_and_enforce_a_plus_tradable() {
    let data = GameData::load_embedded().unwrap();
    let mut rng = DeterministicRng::new(20261210);
    let weights = GradeWeights::from_craft_config(&data.economy.salvage_and_craft);

    let mut min_primary: HashMap<(EquipSlot, Grade), u32> = HashMap::new();
    let mut max_primary: HashMap<(EquipSlot, Grade), u32> = HashMap::new();
    let mut grade_counts: HashMap<Grade, usize> = HashMap::new();

    for i in 0..10_000u64 {
        let slot = EquipSlot::all()[(i as usize) % 6];
        let item = generate_equipment_weighted(&data, i + 1, slot, weights, &mut rng).unwrap();

        // Exact affix count per grade & zero duplicate affixes
        let expected_affixes = data.equipment.grade_affix_counts.for_grade(item.grade) as usize;
        assert_eq!(item.affixes.len(), expected_affixes);
        let unique: HashSet<&str> = item.affixes.iter().map(|a| a.affix_id.as_str()).collect();
        assert_eq!(unique.len(), expected_affixes, "duplicate affix rolled");

        // Exact Bing+ (丙/乙/甲) tradability redline: Wu & Ding bound, Bing/Yi/Jia tradable
        assert_eq!(item.tradable, item.grade.is_tradable());
        if item.grade >= Grade::Bing {
            assert!(item.assert_tradable().is_ok());
        } else {
            let err = item.assert_tradable().unwrap_err();
            assert_eq!(err.error_code(), GameErrorCode::GradeBelowATradeForbidden);
        }

        // Track min/max per (slot, grade)
        min_primary
            .entry((slot, item.grade))
            .and_modify(|v| *v = (*v).min(item.primary_value))
            .or_insert(item.primary_value);
        max_primary
            .entry((slot, item.grade))
            .and_modify(|v| *v = (*v).max(item.primary_value))
            .or_insert(item.primary_value);
        *grade_counts.entry(item.grade).or_insert(0) += 1;
    }

    // Verify all 5 grades appeared in realistic proportions (戊 ~20%, 丁 ~35%, 丙 ~30%, 乙 ~13%, 甲 ~2%)
    assert!(*grade_counts.get(&Grade::Wu).unwrap_or(&0) > 1500);
    assert!(*grade_counts.get(&Grade::Ding).unwrap_or(&0) > 3000);
    assert!(*grade_counts.get(&Grade::Bing).unwrap_or(&0) > 2500);
    assert!(*grade_counts.get(&Grade::Yi).unwrap_or(&0) > 1000);
    assert!(*grade_counts.get(&Grade::Jia).unwrap_or(&0) > 100);

    // Strictly zero grade inversion across all 6 slots: 戊 < 丁 < 丙 < 乙 < 甲
    for slot in EquipSlot::all() {
        assert!(max_primary[&(slot, Grade::Wu)] < min_primary[&(slot, Grade::Ding)]);
        assert!(max_primary[&(slot, Grade::Ding)] < min_primary[&(slot, Grade::Bing)]);
        assert!(max_primary[&(slot, Grade::Bing)] < min_primary[&(slot, Grade::Yi)]);
        assert!(max_primary[&(slot, Grade::Yi)] < min_primary[&(slot, Grade::Jia)]);
    }
}

#[test]
fn equip_swapping_and_stats_aggregation_work_deterministically() {
    let data = GameData::load_embedded().unwrap();
    let mut rng1 = DeterministicRng::new(777);
    let mut rng2 = DeterministicRng::new(777);

    let w_c = generate_equipment(&data, 1, EquipSlot::Weapon, Grade::Ding, &mut rng1).unwrap();
    let w_c_dup = generate_equipment(&data, 1, EquipSlot::Weapon, Grade::Ding, &mut rng2).unwrap();
    assert_eq!(w_c, w_c_dup, "same seed must produce bit-identical equipment");

    let w_s = generate_equipment(&data, 2, EquipSlot::Weapon, Grade::Jia, &mut rng1).unwrap();
    let mut inv = vec![w_c, w_s];

    equip_item(&mut inv, 1).unwrap();
    assert!(inv[0].equipped && !inv[1].equipped);
    let snaps_c: Vec<_> = inv.iter().map(|e| e.to_snapshot()).collect();
    let stats_c = compute_character_stats(&data, ClassId::Tianjian, &snaps_c).unwrap();

    equip_item(&mut inv, 2).unwrap();
    assert!(!inv[0].equipped && inv[1].equipped);
    let snaps_s: Vec<_> = inv.iter().map(|e| e.to_snapshot()).collect();
    let stats_s = compute_character_stats(&data, ClassId::Tianjian, &snaps_s).unwrap();

    assert!(stats_s.patk > stats_c.patk + 120);
}
