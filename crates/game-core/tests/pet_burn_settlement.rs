use game_core::{
    activate_potential, build_rated_pet, fuse_pets, generate_equipment, ignite_pet_burn,
    release_pet_for_pills, socket_gem, wash_pet_aptitude, DeterministicRng, GemInventory,
    GradeWeights, ItemLocation, OwnedEquipmentRecord, OwnedPetBurnRecord, PetInstance, PetLoadout,
    PetStorageLocation, WarSettlementEngine,
};
use game_data::{EquipSlot, GameData, GemKind, Grade};

fn sample_pet(data: &GameData, id: u64, arch: &str, apt: u16, skills: &[&str]) -> PetInstance {
    build_rated_pet(
        data,
        id,
        arch,
        apt,
        skills.iter().map(|s| (*s).to_string()).collect(),
        1,
    )
    .expect("valid rated pet")
}

fn assert_plus_10_pct(before: u32, after: u32, label: &str) {
    let expected = ((before as f64) * 1.10).round() as u32;
    assert_eq!(
        after, expected,
        "{label} should scale +10%: before={before}, expected={expected}, got={after}"
    );
}

#[test]
fn pet_burn_requires_confirmation_boosts_all_7_stats_and_enforces_locks() {
    let data = GameData::load_embedded().expect("load embedded data");
    let mut pet = sample_pet(
        &data,
        101,
        "pet_cangyuan_chi",
        125,
        &[
            "p_phys_crit_high",
            "p_ambush_high",
            "p_lifesteal_high",
            "p_might_high",
            "p_vitality_high",
            "p_iron_guard_high",
            "sp_blade_tempest",
        ],
    );
    let partner = sample_pet(
        &data,
        102,
        "pet_jiuwei_fox",
        118,
        &["p_phys_crit_low", "p_might_low", "p_vitality_low"],
    );

    let orig_grade = pet.grade;
    let orig_score = pet.rating_score;
    let orig_stats = pet.compute_stats(&data).expect("stats before burn");
    assert!(pet.tradable, "high-rated unburned pet starts tradable");

    // 1. Unconfirmed ignition MUST be rejected with zero state mutation
    let err = ignite_pet_burn(&data, &mut pet, 7, false).unwrap_err();
    assert!(err.to_string().contains("二次确认"));
    assert!(!pet.burn_active);
    assert_eq!(pet.burn_war_epoch, None);
    assert!(pet.tradable);

    // 2. Confirmed ignition grants exact +10% across all 7 base stats, locks tradable, keeps intrinsic grade
    let outcome = ignite_pet_burn(&data, &mut pet, 7, true).expect("confirmed ignite");
    assert_eq!(outcome.war_epoch, 7);
    assert_eq!(outcome.before_stats, orig_stats);
    assert!(pet.burn_active);
    assert_eq!(pet.burn_war_epoch, Some(7));
    assert!(!pet.tradable);

    assert_plus_10_pct(orig_stats.hp, outcome.after_stats.hp, "hp");
    assert_plus_10_pct(orig_stats.mp, outcome.after_stats.mp, "mp");
    assert_plus_10_pct(orig_stats.patk, outcome.after_stats.patk, "patk");
    assert_plus_10_pct(orig_stats.pdef, outcome.after_stats.pdef, "pdef");
    assert_plus_10_pct(orig_stats.matk, outcome.after_stats.matk, "matk");
    assert_plus_10_pct(orig_stats.mdef, outcome.after_stats.mdef, "mdef");
    assert_plus_10_pct(orig_stats.spd, outcome.after_stats.spd, "spd");

    // Recalculating 3-factor rating MUST NOT inflate intrinsic grade or unlock tradable
    let (bd, grade_after) = pet.recalculate_rating(&data);
    assert_eq!(grade_after, orig_grade);
    assert_eq!(bd.total_score, orig_score);
    assert!(!pet.tradable, "recalculate_rating must keep burn lock");

    // 3. Double ignite rejected
    assert!(ignite_pet_burn(&data, &mut pet, 7, true).is_err());

    // 4. Anti-evasion locks: trade / fusion (main & sub) / release / wash all rejected
    assert!(pet.assert_tradable().is_err(), "burned pet cannot be traded");

    let mut silver = 200_000u64;
    let mut rng = DeterministicRng::new(42);
    assert!(fuse_pets(&data, 999, &pet, &partner, &mut silver, &mut rng).is_err());
    assert!(fuse_pets(&data, 999, &partner, &pet, &mut silver, &mut rng).is_err());
    assert_eq!(silver, 200_000, "rejected fusion must not deduct silver");

    let mut pills = 10u32;
    let weights = GradeWeights { wu: 20, ding: 30, bing: 30, yi: 15, jia: 5 };
    assert!(wash_pet_aptitude(&data, &mut pet, &mut pills, weights, &mut rng).is_err());
    assert_eq!(pills, 10, "rejected wash must not deduct wash pills");

    let mut owned = vec![pet.clone()];
    let mut loadout = PetLoadout::new();
    loadout.assign_slot(&owned, pet.pet_id, 0).expect("assign");
    assert!(release_pet_for_pills(&mut owned, &mut loadout, pet.pet_id, &mut pills).is_err());
    assert_eq!(owned.len(), 1);
    assert_eq!(pills, 10);
}

#[test]
fn world_guild_war_settlement_destroys_burned_pets_everywhere_and_is_idempotent() {
    let data = GameData::load_embedded().expect("load embedded data");
    let mut rng = DeterministicRng::new(2026);

    // 4 burned pets hidden across EVERY storage location (Loadout, Bag, Warehouse, MarketListing)
    let mut p_loadout = sample_pet(&data, 201, "pet_cangyuan_chi", 120, &["p_phys_crit_high", "p_might_high"]);
    let mut p_bag = sample_pet(&data, 202, "pet_jiuwei_fox", 115, &["p_ambush_high", "p_vitality_low"]);
    let mut p_warehouse = sample_pet(&data, 203, "pet_xuanjia_turtle", 112, &["p_iron_guard_high", "p_vitality_low"]);
    let mut p_market = sample_pet(&data, 204, "pet_yunling", 118, &["p_revive_lotus_high", "p_lifesteal_high"]);
    for p in [&mut p_loadout, &mut p_bag, &mut p_warehouse, &mut p_market] {
        ignite_pet_burn(&data, p, 3, true).expect("ignite epoch 3");
    }

    // 1 safe unburned pet + 1 future-epoch (epoch 4) burned pet: MUST NOT be destroyed in epoch 3
    let p_safe = sample_pet(&data, 205, "pet_jianzhong_spirit", 110, &["p_vitality_high", "p_iron_guard_low"]);
    let mut p_future = sample_pet(&data, 206, "pet_mozhu_bear", 122, &["p_might_high", "p_ambush_low"]);
    ignite_pet_burn(&data, &mut p_future, 4, true).expect("ignite epoch 4");

    let mut pet_records = vec![
        OwnedPetBurnRecord {
            owner_char_id: 10,
            location: PetStorageLocation::Loadout { slot: 0 },
            pet: p_loadout,
            destroyed_epoch: None,
        },
        OwnedPetBurnRecord {
            owner_char_id: 10,
            location: PetStorageLocation::Bag,
            pet: p_bag,
            destroyed_epoch: None,
        },
        OwnedPetBurnRecord {
            owner_char_id: 20,
            location: PetStorageLocation::Warehouse,
            pet: p_warehouse,
            destroyed_epoch: None,
        },
        OwnedPetBurnRecord {
            owner_char_id: 20,
            location: PetStorageLocation::MarketListing { listing_id: 8801 },
            pet: p_market,
            destroyed_epoch: None,
        },
        OwnedPetBurnRecord {
            owner_char_id: 10,
            location: PetStorageLocation::Loadout { slot: 1 },
            pet: p_safe,
            destroyed_epoch: None,
        },
        OwnedPetBurnRecord {
            owner_char_id: 30,
            location: PetStorageLocation::Bag,
            pet: p_future,
            destroyed_epoch: None,
        },
    ];

    // Also include 1 active-potential equipment piece in the SAME World Guild War settlement transaction
    let mut pot_eq = generate_equipment(&data, 501, EquipSlot::Weapon, Grade::Yi, &mut rng).expect("equip");
    let mut gem_inv = GemInventory::new();
    for lv in 1..=6 {
        gem_inv.add(GemKind::Chiyang, lv, 1);
        socket_gem(&data, &mut pot_eq, &mut gem_inv, GemKind::Chiyang, lv).expect("socket safe");
    }
    activate_potential(&data, &mut pot_eq, 3, true).expect("activate potential");
    let mut equip_records = vec![OwnedEquipmentRecord {
        owner_char_id: 10,
        location: ItemLocation::Equipped,
        equip: pot_eq,
    }];

    let winners = vec![("M06".to_string(), 77, "凌霄仙盟".to_string())];
    let mut engine = WarSettlementEngine::new();
    let out = engine.settle_war_epoch_with_pets(3, &mut equip_records, &mut pet_records, &winners);

    assert!(!out.already_settled);
    assert_eq!(out.destroyed_count, 1, "potential equip destroyed atomically");
    assert_eq!(out.destroyed_pets_count, 4, "all 4 epoch-3 burned pets destroyed across all locations");
    assert_eq!(out.delisted_market_ids, vec![8801]);
    assert_eq!(out.pet_audit_entries.len(), 4);

    // Destroyed pets across Loadout/Bag/Warehouse/MarketListing
    for (idx, rec) in pet_records.iter().enumerate().take(4) {
        assert_eq!(rec.destroyed_epoch, Some(3), "burned pet {idx} destroyed");
    }
    // Safe unburned pet and future-epoch pet stay alive
    assert_eq!(pet_records[4].destroyed_epoch, None, "unburned pet must survive");
    assert_eq!(pet_records[5].destroyed_epoch, None, "future-epoch pet must survive epoch 3");

    // Per-owner WarSettlementReport includes both equipment and pet summaries
    let r10 = out.per_char_reports.get(&10).expect("char 10 report");
    assert_eq!(r10.destroyed_count, 1);
    assert_eq!(r10.destroyed_pets_count, 4);
    assert_eq!(r10.personal_items.len(), 1);
    assert_eq!(r10.personal_pets.len(), 2);

    let r20 = out.per_char_reports.get(&20).expect("char 20 report");
    assert_eq!(r20.personal_items.len(), 0);
    assert_eq!(r20.personal_pets.len(), 2);
    assert!(!out.per_char_reports.contains_key(&30), "unaffected future-epoch owner has no destruction report");

    // Strict idempotency: re-running epoch 3 destroys nothing
    let repeat = engine.settle_war_epoch_with_pets(3, &mut equip_records, &mut pet_records, &winners);
    assert!(repeat.already_settled);
    assert_eq!(repeat.destroyed_pets_count, 0);
    assert_eq!(repeat.destroyed_count, 0);

    // Settling epoch 4 then destroys the epoch-4 burned pet while leaving the safe pet untouched
    let out4 = engine.settle_war_epoch_with_pets(4, &mut equip_records, &mut pet_records, &winners);
    assert!(!out4.already_settled);
    assert_eq!(out4.destroyed_pets_count, 1);
    assert_eq!(pet_records[5].destroyed_epoch, Some(4));
    assert_eq!(pet_records[4].destroyed_epoch, None);
}
