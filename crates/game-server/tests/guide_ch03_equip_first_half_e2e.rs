//! End-to-end Chapter 03 First Half (神兵初成 · XianEquip) verification:
//! level-free five-tier six-slot 36-appearance craft -> identify -> 3D plain-robe equip swap
//! -> bag/warehouse classification -> bound tutorial blank salvage -> unlocks `ch3_03_gem_synth_socket`.

use game_data::{ClassId, EquipSlot, GameData, Grade};
use game_server::auth::AuthCharService;
use game_server::char_sect::{create_wanderer, select_sect_and_sync};
use game_server::db::{now_unix_ms, Database};
use game_server::economy::EconomyService;
use game_server::equip_forge;
use game_server::guide_adapter::{
    ack_tutorial_tip, claim_step_reward_tx, grant_starter_kit_tx, query_guide_snapshot,
    record_domain_event, run_guide_drill,
};
use game_server::inventory::{move_container, ContainerKind, MoveTarget};
use game_server::market::MarketService;
use shared_proto::{HeroAppearance, TalentAllocation};
use xianguide::chapters::{
    build_ch3_first_half_principle_cards, build_equip_slot_guide, build_equip_tier_rules,
};
use xianguide::GuideDomainEvent;

fn fast_track_through_ch2(db: &Database, data: &GameData, cid: u64, now: i64) {
    let _ = record_domain_event(db, data, cid, &GuideDomainEvent::WorldHudExplored, now + 1)
        .unwrap();
    let _ = select_sect_and_sync(db, data, cid, ClassId::Tianjian).unwrap();
    let _ = record_domain_event(
        db,
        data,
        cid,
        &GuideDomainEvent::SectSelected {
            class_id: "tianjian".into(),
        },
        now + 2,
    )
    .unwrap();
    let _ = AuthCharService::allocate_talents(
        db,
        data,
        cid,
        &[TalentAllocation {
            talent_id: "tj_single_focus".into(),
            rank: 1,
        }],
    )
    .unwrap();
    let _ = record_domain_event(
        db,
        data,
        cid,
        &GuideDomainEvent::TalentsAllocated { points_spent: 1 },
        now + 3,
    )
    .unwrap();
    let drill = run_guide_drill(db, data, cid, "drill_first_spar", now + 4).unwrap();
    assert!(drill.won);

    let _ = record_domain_event(
        db,
        data,
        cid,
        &GuideDomainEvent::VigorEarned {
            delta: 20,
            total_vigor: 140,
        },
        now + 5,
    )
    .unwrap();
    let _ = ack_tutorial_tip(db, data, cid, "ch2_01_vigor_loop", 1500, true, now + 6).unwrap();
    let _ = record_domain_event(
        db,
        data,
        cid,
        &GuideDomainEvent::LifeSkillLearned {
            profession: "equip_forge".into(),
        },
        now + 7,
    )
    .unwrap();
    let _ = record_domain_event(
        db,
        data,
        cid,
        &GuideDomainEvent::LifeCraftCompleted {
            profession: "equip_forge".into(),
            recipe_id: "forge_equip_standard".into(),
        },
        now + 8,
    )
    .unwrap();
    let _ = record_domain_event(
        db,
        data,
        cid,
        &GuideDomainEvent::CommissionInteracted {
            action: "browse".into(),
        },
        now + 9,
    )
    .unwrap();

    for step_id in [
        "ch1_01_world_hud",
        "ch1_02_select_sect",
        "ch1_03_allocate_talents",
        "ch1_04_first_spar",
        "ch2_01_vigor_loop",
        "ch2_02_learn_life_skill",
        "ch2_03_first_craft",
        "ch2_04_commission_intro",
    ] {
        let _ = claim_step_reward_tx(db, data, cid, step_id, now + 10).unwrap();
    }
}

#[test]
fn ch03_first_half_cards_ground_36_appearances_six_slots_and_five_grades() {
    let data = GameData::load_embedded().expect("embedded GameData");

    let tiers = build_equip_tier_rules(&data);
    assert_eq!(tiers.len(), 5);
    assert!(!tiers[0].tradable && tiers[0].salvageable); // Wu
    assert!(!tiers[1].tradable && tiers[1].salvageable); // Ding
    assert!(tiers[2].tradable && !tiers[2].salvageable); // Bing
    assert!(tiers[3].tradable && !tiers[3].salvageable); // Yi
    assert!(tiers[4].tradable && !tiers[4].salvageable); // Jia
    assert!(tiers[4].weapon_fixed_patk > tiers[0].weapon_fixed_patk);

    let slots = build_equip_slot_guide(&data);
    assert_eq!(slots.len(), 6);
    let total_appearances: usize = slots.iter().map(|s| s.appearance_count).sum();
    assert_eq!(total_appearances, 36);
    assert!(slots.iter().all(|s| s.appearance_count == 6));

    let cards = build_ch3_first_half_principle_cards(&data);
    assert_eq!(cards.len(), 2);
    assert_eq!(cards[0].step_id, "ch3_01_craft_and_identify");
    assert_eq!(cards[1].step_id, "ch3_02_equip_and_bag");
}

#[test]
fn new_wanderer_completes_craft_identify_3d_equip_warehouse_and_salvage_flow() {
    let db = Database::open_in_memory().expect("in-memory Turso db");
    let data = GameData::load_embedded().expect("embedded GameData");
    let now = now_unix_ms();

    let acc = AuthCharService::register(&db, "ch3_equip_u1", "secret_pass_123").unwrap();
    let (cid, initial_snap) =
        create_wanderer(&db, &data, acc, "神兵弟子", &HeroAppearance::default())
            .expect("create wanderer");
    assert!(
        initial_snap.equipment.iter().all(|e| !e.equipped),
        "new wanderer must start in plain white under-robe with 0 equipped outer gear"
    );

    fast_track_through_ch2(&db, &data, cid, now);
    let pre_snap = query_guide_snapshot(&db, &data, cid, now + 15).unwrap();
    assert_eq!(
        pre_snap.current_step_id.as_deref(),
        Some("ch3_01_craft_and_identify")
    );

    // 1. Grant bound Chapter 3 forge starter kit (includes 1 bound Wu spare blank for salvage practice)
    let kit = grant_starter_kit_tx(&db, &data, cid, "ch3_01_craft_and_identify", false, now + 16)
        .expect("grant kit_ch3_equip_forge");
    assert_eq!(kit.kit_id, "kit_ch3_equip_forge");
    assert!(kit.granted_items.iter().all(|g| g.bound));
    assert_eq!(kit.granted_equip_ids.len(), 1);
    let spare_blank_id = kit.granted_equip_ids[0];

    // Economic redline: bound tutorial blank CANNOT be listed on Market
    let market_err = MarketService::list_equipment(&db, &data, cid, spare_blank_id, 5000);
    assert!(
        market_err.is_err(),
        "bound tutorial spare blank must be rejected by MarketService"
    );

    // 2. Real CraftEquipment -> IdentifyEquipment (ch3_01_craft_and_identify)
    let (blank, snap_before_equip) =
        equip_forge::craft_equipment_and_sync(&db, &data, cid, "app_armor_qingyun_robe")
            .expect("craft armor blank");
    assert!(!blank.identified);
    let _ = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::EquipCrafted {
            appearance_id: blank.appearance_id.clone(),
        },
        now + 17,
    )
    .unwrap();

    let (identified, _) =
        equip_forge::identify_equipment_and_sync(&db, &data, cid, blank.item_id, 77777)
            .expect("identify crafted armor");
    assert!(identified.identified);
    assert_eq!(identified.slot, EquipSlot::Armor);
    assert_eq!(
        identified.tradable,
        matches!(identified.grade, Grade::Bing | Grade::Yi | Grade::Jia)
    );
    let out1 = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::EquipIdentified {
            slot: "armor".into(),
            grade: format!("{:?}", identified.grade),
        },
        now + 18,
    )
    .unwrap()
    .unwrap();
    assert_eq!(out1.newly_completed_steps, vec!["ch3_01_craft_and_identify"]);
    let _ = claim_step_reward_tx(&db, &data, cid, "ch3_01_craft_and_identify", now + 19).unwrap();

    // 3. Real EquipItem -> verify 3D plain-robe swap + stat increase
    let snap_after_equip =
        AuthCharService::equip_item_and_sync(&db, &data, cid, identified.item_id)
            .expect("equip identified armor");
    let equipped_pieces: Vec<_> = snap_after_equip
        .equipment
        .iter()
        .filter(|e| e.equipped)
        .collect();
    assert_eq!(equipped_pieces.len(), 1);
    assert_eq!(equipped_pieces[0].appearance_id, "app_armor_qingyun_robe");
    assert!(
        snap_after_equip.stats.pdef > snap_before_equip.stats.pdef
            && snap_after_equip.stats.hp > snap_before_equip.stats.hp,
        "wearing identified armor must increase pdef and hp over plain-robe baseline"
    );
    let _ = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::EquipEquipped {
            slot: "armor".into(),
        },
        now + 20,
    )
    .unwrap();

    // 4. Exercise real Bag <-> Warehouse movement (bound crafting material stack)
    let move_target = MoveTarget::Stack {
        item_def_id: "mat_qingqiu_spirit_wood".into(),
        bound: Some(true),
        qty: 1,
    };
    let moved_in = move_container(
        &db,
        &data,
        cid,
        &move_target,
        ContainerKind::Bag,
        ContainerKind::Warehouse,
    )
    .expect("move bound material into warehouse");
    assert_eq!(moved_in.moved_qty, 1);
    let moved_back = move_container(
        &db,
        &data,
        cid,
        &move_target,
        ContainerKind::Warehouse,
        ContainerKind::Bag,
    )
    .expect("move bound material back to bag");
    assert_eq!(moved_back.moved_qty, 1);

    // 5. Real SalvageBoundItem on the bound tutorial spare blank -> completes ch3_02 & unlocks ch3_03
    let salvage = EconomyService::salvage_bound_equipment(&db, &data, cid, spare_blank_id)
        .expect("salvage bound spare tutorial blank");
    assert!(salvage.dust_gained > 0);
    let out2 = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::BoundItemSalvaged,
        now + 21,
    )
    .unwrap()
    .unwrap();
    assert_eq!(out2.newly_completed_steps, vec!["ch3_02_equip_and_bag"]);
    let _ = claim_step_reward_tx(&db, &data, cid, "ch3_02_equip_and_bag", now + 22).unwrap();

    let final_snap = query_guide_snapshot(&db, &data, cid, now + 23).unwrap();
    assert_eq!(final_snap.completed_count, 10);
    assert_eq!(
        final_snap.current_step_id.as_deref(),
        Some("ch3_03_gem_synth_socket")
    );
}
