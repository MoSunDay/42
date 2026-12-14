//! End-to-end Chapter 04 (万灵归心 · Pet System v2 & XianPetRealm `L01`) verification:
//! enter `L01` Pet Realm -> use lure incense -> capture wild pet via `settle_pet_realm_battle`
//! -> wash aptitude -> learn pet skill book -> twin bound embryo 9-skill fusion -> 5-slot loadout
//! -> unlocks Chapter 5 (`ch5_01_artifact_dock`).

use game_core::pets::generate_pet;
use game_core::rng::DeterministicRng;
use game_core::CapturedBattlePet;
use game_data::{ClassId, GameData, Grade};
use game_server::auth::AuthCharService;
use game_server::char_sect::{create_wanderer, select_sect_and_sync};
use game_server::db::{now_unix_ms, Database};
use game_server::guide_adapter::{
    ack_tutorial_tip, claim_step_reward_tx, grant_starter_kit_tx, query_guide_snapshot,
    record_domain_event, submit_quiz_answer_tx,
};
use game_server::pet_realm::battle_bridge::{settle_pet_realm_battle, PetRealmSettlementRequest};
use game_server::pet_realm::PetRealmManager;
use game_server::pet_service::ops::{fuse_pets_tx, learn_pet_book_tx};
use shared_proto::{BattleSide, HeroAppearance, ServerMsg, TalentAllocation, UnitRef};
use xianguide::chapters::{
    build_ch4_principle_cards, build_pet_capture_curve_summary, build_pet_catalog_role_summary,
    build_pet_skill_counter_chains,
};
use xianguide::GuideDomainEvent;

fn fast_track_through_ch3(db: &Database, data: &GameData, cid: u64, now: i64) {
    let _ = ack_tutorial_tip(db, data, cid, "ch1_01_world_hud", 1000, false, now + 1).unwrap();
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
    for (idx, ev) in [
        GuideDomainEvent::TalentsAllocated { points_spent: 1 },
        GuideDomainEvent::BattleCompleted {
            battle_kind: "dao_sparring".into(),
            drill_id: Some("drill_first_spar".into()),
            won: true,
        },
        GuideDomainEvent::VigorEarned {
            delta: 20,
            total_vigor: 140,
        },
        GuideDomainEvent::TipAcknowledged {
            step_id: "ch2_01_vigor_loop".into(),
            dwell_ms: 1500,
            hint_opened: false,
        },
        GuideDomainEvent::LifeSkillLearned {
            profession: "beast_taming".into(),
        },
        GuideDomainEvent::LifeCraftCompleted {
            profession: "beast_taming".into(),
            recipe_id: "beast_capture_jade_net".into(),
        },
        GuideDomainEvent::CommissionInteracted {
            action: "browse".into(),
        },
        GuideDomainEvent::EquipCrafted {
            appearance_id: "app_armor_qingyun_robe".into(),
        },
        GuideDomainEvent::EquipIdentified {
            slot: "armor".into(),
            grade: "Ding".into(),
        },
        GuideDomainEvent::EquipEquipped {
            slot: "armor".into(),
        },
        GuideDomainEvent::BoundItemSalvaged,
        GuideDomainEvent::GemSynthed {
            gem_kind: "xuantie".into(),
            target_level: 2,
        },
        GuideDomainEvent::GemSocketed {
            gem_kind: "xuantie".into(),
            level: 2,
        },
    ]
    .iter()
    .enumerate()
    {
        let _ = record_domain_event(db, data, cid, ev, now + 3 + idx as i64).unwrap();
    }
    let _ = submit_quiz_answer_tx(
        db,
        data,
        cid,
        "ch3_04_potential_and_jade",
        "quiz_ch3_potential_jade",
        1,
        1500,
        now + 20,
    )
    .unwrap();
    let _ = record_domain_event(
        db,
        data,
        cid,
        &GuideDomainEvent::EquipEnlightened {
            school: "yanyang".into(),
        },
        now + 21,
    )
    .unwrap();
    let _ = ack_tutorial_tip(
        db,
        data,
        cid,
        "ch3_05_enlightenment_and_burn:burn_rules",
        1200,
        false,
        now + 22,
    )
    .unwrap();
    let _ = ack_tutorial_tip(
        db,
        data,
        cid,
        "ch3_05_enlightenment_and_burn:market_tryon",
        1200,
        false,
        now + 23,
    )
    .unwrap();

    for sid in [
        "ch1_01_world_hud",
        "ch1_02_select_sect",
        "ch1_03_allocate_talents",
        "ch1_04_first_spar",
        "ch2_01_vigor_loop",
        "ch2_02_learn_life_skill",
        "ch2_03_first_craft",
        "ch2_04_commission_intro",
        "ch3_01_craft_and_identify",
        "ch3_02_equip_and_bag",
        "ch3_03_gem_synth_socket",
        "ch3_04_potential_and_jade",
        "ch3_05_enlightenment_and_burn",
    ] {
        let _ = claim_step_reward_tx(db, data, cid, sid, now + 24).unwrap();
    }
}

#[test]
fn ch04_guide_cards_ground_32_pets_38_general_pairs_10_specials_and_capture_curve() {
    let data = GameData::load_embedded().expect("embedded GameData");

    let roles = build_pet_catalog_role_summary(&data);
    assert_eq!(roles.len(), 5);
    let total_pets: usize = roles.iter().map(|r| r.archetype_count).sum();
    assert_eq!(total_pets, 32);

    let chains = build_pet_skill_counter_chains(&data);
    assert_eq!(chains.len(), 4);

    let curve = build_pet_capture_curve_summary(&data);
    assert_eq!(curve.map_id, "L01");
    assert_eq!(curve.base_rate_full_hp_bps, 2200);
    assert_eq!(curve.max_low_hp_bonus_bps, 5600);
    assert_eq!(curve.low_hp_floor_pct, 20);
    assert_eq!(curve.control_status_bonus_bps, 1000);
    assert_eq!(curve.min_rate_bps, 500);
    assert_eq!(curve.max_rate_bps, 9500);
    assert!(curve.hourly_require_victory);
    assert_eq!(curve.total_general_pairs, 38);
    assert_eq!(curve.total_special_skills, 10);
    assert_eq!(curve.max_skills_per_pet, 9);
    assert_eq!(curve.max_loadout_slots, 20);
    assert_eq!(curve.max_battle_summons, 5);

    let cards = build_ch4_principle_cards(&data);
    assert_eq!(cards.len(), 4);
    assert_eq!(cards[0].step_id, "ch4_01_enter_pet_realm");
    assert_eq!(cards[1].step_id, "ch4_02_capture_wild_pet");
    assert_eq!(cards[2].step_id, "ch4_03_pet_wash_and_book");
    assert_eq!(cards[3].step_id, "ch4_04_pet_fusion_and_loadout");
}

#[test]
fn new_wanderer_completes_pet_realm_enter_capture_wash_book_fusion_loadout_and_unlocks_ch5() {
    let db = Database::open_in_memory().expect("in-memory Turso db");
    let data = GameData::load_embedded().expect("embedded GameData");
    let now = now_unix_ms();

    let acc = AuthCharService::register(&db, "ch4_pet_u1", "secret_pass_123").unwrap();
    let (cid, _) =
        create_wanderer(&db, &data, acc, "万灵御兽弟子", &HeroAppearance::default()).unwrap();
    fast_track_through_ch3(&db, &data, cid, now);

    let pre = query_guide_snapshot(&db, &data, cid, now + 25).unwrap();
    assert_eq!(pre.current_step_id.as_deref(), Some("ch4_01_enter_pet_realm"));

    // 1. Step 4.1: Claim capture kit -> enter L01 -> burn lure incense via real PetRealmService
    let cap_kit =
        grant_starter_kit_tx(&db, &data, cid, "ch4_01_enter_pet_realm", false, now + 26)
            .expect("grant kit_ch4_pet_capture");
    assert_eq!(cap_kit.kit_id, "kit_ch4_pet_capture");
    assert!(cap_kit.granted_items.iter().all(|g| g.bound));

    let pet_realm = PetRealmManager::new();
    let lure_res = pet_realm
        .use_lure_incense(&db, &data, cid, now as u64 + 27)
        .expect("use bound lure incense in L01");
    assert!(lure_res > now as u64);

    let out1 = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::EnteredMap {
            map_id: "L01".into(),
        },
        now + 28,
    )
    .unwrap()
    .unwrap();
    assert_eq!(out1.newly_completed_steps, vec!["ch4_01_enter_pet_realm"]);
    let _ = claim_step_reward_tx(&db, &data, cid, "ch4_01_enter_pet_realm", now + 29).unwrap();

    // 2. Step 4.2: Real Pet Realm wild capture settlement -> automatically advances ch4_02!
    let mut rng = DeterministicRng::new(0xC4_4020_7777);
    let wild_pet = generate_pet(&data, 9_999_001, "pet_yunling", Grade::Ding, &mut rng).unwrap();
    let settle_req = PetRealmSettlementRequest {
        battle_id: 40201,
        map_id: "L01".into(),
        is_hourly_boss: false,
        spawn_id: None,
        seed: 40201,
        today: 20261213,
        winner: Some(BattleSide::TeamA),
        retreated_side: None,
        team_a_humans: vec![cid],
        effective_captures: vec![(
            cid,
            CapturedBattlePet {
                capturer_unit: UnitRef {
                    side: BattleSide::TeamA,
                    slot: 0,
                },
                target_unit: UnitRef {
                    side: BattleSide::TeamB,
                    slot: 0,
                },
                turn: 2,
                pet: wild_pet,
                escrowed_until_victory: false,
                tool_item_def_id: Some("item_pet_capture_rope".into()),
                rate_bps: 9100,
            },
        )],
        forfeited_escrow_count: 0,
    };
    let settled =
        settle_pet_realm_battle(&db, &data, &settle_req).expect("settle L01 wild capture");
    assert_eq!(settled.capture_notices.len(), 1);
    let captured_pet_id = match &settled.capture_notices[0].1 {
        ServerMsg::PetCapturedNotice { pet, .. } => pet.pet_id,
        other => panic!("expected PetCapturedNotice, got {other:?}"),
    };
    let _ = claim_step_reward_tx(&db, &data, cid, "ch4_02_capture_wild_pet", now + 31)
        .expect("ch4_02 must already be completed automatically by settle_pet_realm_battle");

    // 3. Step 4.3: Claim growth kit (wash pill + low skill book + 2 bound Ding embryo pets)
    let growth_kit =
        grant_starter_kit_tx(&db, &data, cid, "ch4_03_pet_wash_and_book", false, now + 32)
            .expect("grant kit_ch4_pet_growth");
    assert_eq!(growth_kit.kit_id, "kit_ch4_pet_growth");
    assert_eq!(growth_kit.granted_pet_ids.len(), 2);

    let _ = AuthCharService::wash_pet_aptitude_and_sync(&db, &data, cid, captured_pet_id)
        .expect("wash captured pet aptitude");
    let _ = record_domain_event(&db, &data, cid, &GuideDomainEvent::PetWashed, now + 33).unwrap();

    learn_pet_book_tx(&db, &data, cid, captured_pet_id, "p_phys_crit_low", 40301)
        .expect("learn bound low pet book p_phys_crit_low");
    let out3 = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::PetBookLearned {
            skill_id: "p_phys_crit_low".into(),
        },
        now + 34,
    )
    .unwrap()
    .unwrap();
    assert_eq!(out3.newly_completed_steps, vec!["ch4_03_pet_wash_and_book"]);
    let _ = claim_step_reward_tx(&db, &data, cid, "ch4_03_pet_wash_and_book", now + 35).unwrap();

    // 4. Step 4.4: Real twin bound embryo fusion (<= 9 skills) + 5-slot loadout assignment
    let embryo_a = growth_kit.granted_pet_ids[0];
    let embryo_b = growth_kit.granted_pet_ids[1];
    let fused = fuse_pets_tx(&db, &data, cid, embryo_a, embryo_b, 40401)
        .expect("fuse twin bound Ding embryos");
    assert!(fused.new_pet.skills.len() <= 9);
    let _ = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::PetFused {
            result_skill_count: fused.new_pet.skills.len() as u8,
        },
        now + 36,
    )
    .unwrap();

    let after_loadout =
        AuthCharService::set_pet_loadout_and_sync(&db, &data, cid, fused.new_pet.pet_id, 0)
            .expect("assign fused pet into loadout slot 0");
    assert!(after_loadout
        .pets
        .iter()
        .any(|p| p.pet_id == fused.new_pet.pet_id && p.loadout_slot == Some(0)));
    let out4 = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::PetLoadoutSet { slot_idx: 0 },
        now + 37,
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        out4.newly_completed_steps,
        vec!["ch4_04_pet_fusion_and_loadout"]
    );
    let _ =
        claim_step_reward_tx(&db, &data, cid, "ch4_04_pet_fusion_and_loadout", now + 38).unwrap();

    let final_snap = query_guide_snapshot(&db, &data, cid, now + 39).unwrap();
    assert_eq!(final_snap.completed_count, 17);
    assert_eq!(
        final_snap.current_step_id.as_deref(),
        Some("ch5_01_equip_artifact_dock")
    );
}
