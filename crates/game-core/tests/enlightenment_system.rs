use game_core::{
    activate_potential, assert_enlightenment_stone_tradable, compute_active_resonances,
    compute_character_stats, generate_equipment, resolve_enlightenment_preview,
    roll_enlightenment_preview, socket_gem, DeterministicRng, EnlightenmentStoneInventory,
    GemInventory, ItemLocation, OwnedEquipmentRecord, WarSettlementEngine,
};
use game_data::{ClassId, EnlightenmentSchool, EquipSlot, GameData, GemKind, Grade};
use shared_proto::GameErrorCode;

#[test]
fn enlightenment_preview_keep_or_replace_and_stone_a_plus_tradable_redline() {
    let data = GameData::load_embedded().unwrap();
    let mut rng = DeterministicRng::new(2026);
    let mut eq = generate_equipment(&data, 1, EquipSlot::Weapon, Grade::Yi, &mut rng).unwrap();
    let mut stones = EnlightenmentStoneInventory::new();

    // Stone Bing+ (丙/乙/甲) tradability redline: Wu & Ding bound, Bing/Yi/Jia tradable
    assert_eq!(
        assert_enlightenment_stone_tradable(Grade::Wu).unwrap_err().error_code(),
        GameErrorCode::GradeBelowATradeForbidden
    );
    assert_eq!(
        assert_enlightenment_stone_tradable(Grade::Ding).unwrap_err().error_code(),
        GameErrorCode::GradeBelowATradeForbidden
    );
    assert!(assert_enlightenment_stone_tradable(Grade::Bing).is_ok());
    assert!(assert_enlightenment_stone_tradable(Grade::Yi).is_ok());
    assert!(assert_enlightenment_stone_tradable(Grade::Jia).is_ok());

    stones.add(EnlightenmentSchool::Yanyang, Grade::Jia, 1);
    stones.add(EnlightenmentSchool::Jifeng, Grade::Ding, 1);

    // 1. Roll S-grade Yanyang and ACCEPT
    let p1 = roll_enlightenment_preview(
        &data,
        &eq,
        &mut stones,
        EnlightenmentSchool::Yanyang,
        Grade::Jia,
        &mut rng,
    )
    .unwrap();
    assert!(p1.candidate.value >= 64 && p1.candidate.value <= 82);
    assert!(resolve_enlightenment_preview(&mut eq, p1.clone(), true).unwrap());
    assert_eq!(eq.enlightenment, Some(p1.candidate.clone()));

    // 2. Roll C-grade Jifeng and DISCARD -> original S-grade Yanyang stays untouched!
    let p2 = roll_enlightenment_preview(
        &data,
        &eq,
        &mut stones,
        EnlightenmentSchool::Jifeng,
        Grade::Ding,
        &mut rng,
    )
    .unwrap();
    assert!(!resolve_enlightenment_preview(&mut eq, p2, false).unwrap());
    assert_eq!(eq.enlightenment, Some(p1.candidate));
    assert_eq!(stones.count(EnlightenmentSchool::Jifeng, Grade::Ding), 0);
}

#[test]
fn resonance_2_4_6_withdraws_immediately_on_unequip_or_war_potential_destruction() {
    let data = GameData::load_embedded().unwrap();
    let mut rng = DeterministicRng::new(333);
    let mut stones = EnlightenmentStoneInventory::new();
    stones.add(EnlightenmentSchool::Jifeng, Grade::Yi, 6);

    let mut gear = Vec::new();
    for (idx, slot) in EquipSlot::all().into_iter().enumerate() {
        let mut eq = generate_equipment(&data, idx as u64 + 1, slot, Grade::Yi, &mut rng).unwrap();
        eq.equipped = true;
        let p = roll_enlightenment_preview(
            &data,
            &eq,
            &mut stones,
            EnlightenmentSchool::Jifeng,
            Grade::Yi,
            &mut rng,
        )
        .unwrap();
        resolve_enlightenment_preview(&mut eq, p, true).unwrap();
        gear.push(eq);
    }

    // All 6 equipped -> 2pc, 4pc, 6pc Jifeng resonances all active!
    let res6 = compute_active_resonances(&data, &gear);
    assert_eq!(res6.len(), 3);
    let snaps6: Vec<_> = gear.iter().map(|e| e.to_snapshot()).collect();
    let stats6 = compute_character_stats(&data, ClassId::Lingxu, &snaps6).unwrap();

    // Unequip 1 piece -> drops to 5 pieces (loses 6pc resonance immediately!)
    gear[5].equipped = false;
    let res5 = compute_active_resonances(&data, &gear);
    assert_eq!(res5.len(), 2);
    let snaps5: Vec<_> = gear.iter().map(|e| e.to_snapshot()).collect();
    let stats5 = compute_character_stats(&data, ClassId::Lingxu, &snaps5).unwrap();
    assert!(stats5.spd < stats6.spd - 48);

    // Activate potential on 2 pieces (slots 0 & 4), then settle guild war -> both destroyed along with their enlightenment!
    gear[5].equipped = true;
    let mut gems = GemInventory::new();
    for lvl in 1..=6 {
        gems.add(GemKind::Chiyang, lvl, 1);
        gems.add(GemKind::Liufeng, lvl, 1);
    }
    for lvl in 1..=6 {
        socket_gem(&data, &mut gear[0], &mut gems, GemKind::Chiyang, lvl).unwrap();
        socket_gem(&data, &mut gear[4], &mut gems, GemKind::Liufeng, lvl).unwrap();
    }
    activate_potential(&data, &mut gear[0], 1, true).unwrap();
    activate_potential(&data, &mut gear[4], 1, true).unwrap();

    let mut records: Vec<_> = gear
        .into_iter()
        .map(|equip| OwnedEquipmentRecord {
            owner_char_id: 1,
            location: ItemLocation::Equipped,
            equip,
        })
        .collect();
    let mut engine = WarSettlementEngine::new();
    let out = engine.settle_war_epoch(1, &mut records, &[]);
    assert_eq!(out.destroyed_count, 2);

    // Remaining live equipped gear = 4 pieces -> 6pc resonance withdrawn, 2pc & 4pc remain
    let post_gear: Vec<_> = records.into_iter().map(|r| r.equip).collect();
    let post_res = compute_active_resonances(&data, &post_gear);
    assert_eq!(post_res.len(), 2);
    assert_eq!(post_res[0].unlocked_tier, 2);
    assert_eq!(post_res[1].unlocked_tier, 4);
}
