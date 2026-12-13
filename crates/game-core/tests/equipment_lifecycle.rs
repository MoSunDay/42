use game_core::{
    burn_equipment, compute_character_stats, craft_unidentified_equipment, equip_item,
    generate_equipment_with_appearance, identify_equipment, identify_equipment_with_grade,
    renew_equipment_burn_with_elixir, settle_world_guild_war_burn, DeterministicRng, GradeWeights,
    MaterialInventory,
};
use game_data::{ClassId, EquipSlot, GameData, Grade};
use shared_proto::GameErrorCode;

#[test]
fn identical_slot_and_grade_always_yield_identical_stats_differing_only_by_appearance() {
    let data = GameData::load_embedded().unwrap();

    for slot in EquipSlot::all() {
        let styles = data.appearances_for_slot(slot);
        assert!(styles.len() >= 6);

        for grade in Grade::all() {
            let first = generate_equipment_with_appearance(
                &data,
                1,
                slot,
                grade,
                Some(&styles[0].id),
            )
            .unwrap();

            for (idx, style) in styles.iter().enumerate().skip(1) {
                let other = generate_equipment_with_appearance(
                    &data,
                    (idx + 2) as u64,
                    slot,
                    grade,
                    Some(&style.id),
                )
                .unwrap();

                // 100% identical base stats across every appearance of the same (slot, grade)!
                assert_eq!(other.primary_value, first.primary_value);
                assert_eq!(other.secondary_value, first.secondary_value);
                assert!(other.affixes.is_empty());
                assert_eq!(other.tradable, grade.is_tradable());

                // The ONLY difference is the appearance itself!
                assert_ne!(other.appearance_id, first.appearance_id);
                assert_ne!(other.name, first.name);
            }
        }
    }

    // Equipping two completely different Jia-tier robes gives the EXACT same character panel!
    let mut robe_a = generate_equipment_with_appearance(
        &data,
        10,
        EquipSlot::Armor,
        Grade::Jia,
        Some("app_armor_qingyun_robe"),
    )
    .unwrap();
    let mut robe_b = generate_equipment_with_appearance(
        &data,
        11,
        EquipSlot::Armor,
        Grade::Jia,
        Some("app_armor_xuantie_plate"),
    )
    .unwrap();
    robe_a.equipped = true;
    robe_b.equipped = true;
    let stats_a = compute_character_stats(&data, ClassId::Tianjian, &[robe_a.to_snapshot()]).unwrap();
    let stats_b = compute_character_stats(&data, ClassId::Tianjian, &[robe_b.to_snapshot()]).unwrap();
    assert_eq!(stats_a, stats_b);
}

#[test]
fn craft_from_regional_materials_then_identify_enforces_unidentified_locks_and_bing_plus_trading() {
    let data = GameData::load_embedded().unwrap();
    let mut mats = MaterialInventory::new();

    // Missing materials strictly rejected without partial consumption
    let err = craft_unidentified_equipment(&data, 100, "app_armor_chiyan_raiment", &mut mats)
        .unwrap_err();
    assert_eq!(err.error_code(), GameErrorCode::InsufficientCurrency);

    // Grant exact regional materials (M09 赤焰熔金 x3 + M03 百草云丝 x2)
    mats.add("mat_huoshan_crimson_gold", 3);
    mats.add("mat_baicao_cloud_silk", 2);
    let mut blank =
        craft_unidentified_equipment(&data, 100, "app_armor_chiyan_raiment", &mut mats).unwrap();
    assert_eq!(mats.count("mat_huoshan_crimson_gold"), 0);
    assert_eq!(mats.count("mat_baicao_cloud_silk"), 0);

    // Crafted blank starts UNIDENTIFIED: zero stats, cannot equip, cannot trade!
    assert!(!blank.identified);
    assert_eq!(blank.primary_value, 0);
    assert_eq!(blank.secondary_value, 0);
    assert_eq!(blank.appearance_id, "app_armor_chiyan_raiment");
    assert_eq!(
        blank.assert_tradable().unwrap_err().error_code(),
        GameErrorCode::BadRequest
    );
    let mut bag = vec![blank.clone()];
    assert_eq!(
        equip_item(&mut bag, 100).unwrap_err().error_code(),
        GameErrorCode::BadRequest
    );

    // Identify reveals Bing(丙) tier -> locks exact fixed stats & unlocks trading (丙/乙/甲 tradable!)
    identify_equipment_with_grade(&data, &mut blank, Grade::Bing).unwrap();
    assert!(blank.identified);
    assert_eq!(blank.grade, Grade::Bing);
    assert_eq!(
        blank.primary_value,
        data.equip_slot_spec(EquipSlot::Armor)
            .unwrap()
            .fixed_primary(Grade::Bing)
    );
    assert!(blank.assert_tradable().is_ok());

    // Duplicate identify strictly blocked
    assert_eq!(
        identify_equipment_with_grade(&data, &mut blank, Grade::Jia)
            .unwrap_err()
            .error_code(),
        GameErrorCode::BadRequest
    );

    // Equipping after identification succeeds cleanly
    let mut bag2 = vec![blank];
    assert_eq!(equip_item(&mut bag2, 100).unwrap(), EquipSlot::Armor);
    assert!(bag2[0].equipped);

    // Weighted identify across 50 blanks produces valid fixed-stat five-tier gear
    let weights = GradeWeights::from_craft_config(&data.economy.salvage_and_craft);
    let mut rng = DeterministicRng::new(20261211);
    for i in 0..50u64 {
        mats.add("mat_jianzhong_star_steel", 3);
        mats.add("mat_qingqiu_spirit_wood", 2);
        let mut eq = craft_unidentified_equipment(
            &data,
            200 + i,
            "app_weapon_qingfeng_sword",
            &mut mats,
        )
        .unwrap();
        let g = identify_equipment(&data, &mut eq, weights, &mut rng).unwrap();
        let wspec = data.equip_slot_spec(EquipSlot::Weapon).unwrap();
        assert_eq!(eq.primary_value, wspec.fixed_primary(g));
        assert_eq!(eq.secondary_value, wspec.fixed_secondary(g));
        assert_eq!(eq.tradable, g >= Grade::Bing);
    }
}

#[test]
fn equipment_burn_grants_exact_10pct_stat_boost_withers_after_world_war_and_renews_via_elixir() {
    let data = GameData::load_embedded().unwrap();
    let mut sword = generate_equipment_with_appearance(
        &data,
        501,
        EquipSlot::Weapon,
        Grade::Jia,
        Some("app_weapon_qingfeng_sword"),
    )
    .unwrap();
    let mut armor = generate_equipment_with_appearance(
        &data,
        502,
        EquipSlot::Armor,
        Grade::Jia,
        Some("app_armor_qingyun_robe"),
    )
    .unwrap();
    sword.equipped = true;
    armor.equipped = true;

    let base_stats =
        compute_character_stats(&data, ClassId::Tianjian, &[sword.to_snapshot()]).unwrap();

    // Unconfirmed burn rejected
    assert_eq!(
        burn_equipment(&data, &mut sword, 1, false)
            .unwrap_err()
            .error_code(),
        GameErrorCode::BadRequest
    );

    // Ignite Burn on both sword & armor for World Guild War epoch 1
    let burn_out = burn_equipment(&data, &mut sword, 1, true).unwrap();
    assert_eq!(burn_out.bonus_pct, 10.0);
    burn_equipment(&data, &mut armor, 1, true).unwrap();

    // Burning gear is locked from trading while burning
    assert_eq!(
        sword.assert_tradable().unwrap_err().error_code(),
        GameErrorCode::BadRequest
    );

    // Verify exact +10% stat increase on sword primary (patk: 462 -> +46) & secondary (matk: 415 -> +42)
    let burned_stats =
        compute_character_stats(&data, ClassId::Tianjian, &[sword.to_snapshot()]).unwrap();
    let expected_patk_gain = ((sword.primary_value as f32 * 1.10).round() as u32) - sword.primary_value;
    let expected_matk_gain =
        ((sword.secondary_value as f32 * 1.10).round() as u32) - sword.secondary_value;
    assert_eq!(burned_stats.patk - base_stats.patk, expected_patk_gain);
    assert_eq!(burned_stats.matk - base_stats.matk, expected_matk_gain);

    // Renew ONLY sword with 1 九转续燃灵药; leave armor unrenewed!
    let mut elixirs = 1u32;
    assert_eq!(renew_equipment_burn_with_elixir(&mut sword, &mut elixirs).unwrap(), 1);
    assert_eq!(elixirs, 0);
    assert_eq!(
        renew_equipment_burn_with_elixir(&mut armor, &mut elixirs)
            .unwrap_err()
            .error_code(),
        GameErrorCode::InsufficientCurrency
    );

    // Settle World Guild War epoch 1:
    // - sword extends cleanly into epoch 2 (still +10% burning!)
    // - armor WITHERS (burn_active = false, equipment preserved, +10% removed, Jia tradability restored!)
    let mut gear = vec![sword, armor];
    let s1 = settle_world_guild_war_burn(&mut gear, 1);
    assert_eq!(s1.extended_item_ids, vec![501]);
    assert_eq!(s1.withered_item_ids, vec![502]);
    assert!(gear[0].burn_active);
    assert_eq!(gear[0].burn_war_epoch, Some(2));
    assert_eq!(gear[0].burn_renewal_charges, 0);
    assert!(!gear[1].burn_active);
    assert_eq!(gear[1].burn_withered_epoch, Some(1));
    assert!(gear[1].assert_tradable().is_ok());

    // Idempotent duplicate settlement of epoch 1 changes nothing!
    let s1_dup = settle_world_guild_war_burn(&mut gear, 1);
    assert!(s1_dup.extended_item_ids.is_empty());
    assert!(s1_dup.withered_item_ids.is_empty());

    // World Guild War epoch 2 settles without further elixir -> sword now withers too & stats revert!
    let s2 = settle_world_guild_war_burn(&mut gear, 2);
    assert_eq!(s2.withered_item_ids, vec![501]);
    assert!(!gear[0].burn_active);
    let after_wither_stats =
        compute_character_stats(&data, ClassId::Tianjian, &[gear[0].to_snapshot()]).unwrap();
    assert_eq!(after_wither_stats, base_stats);
}
