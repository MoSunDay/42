//! End-to-end Chapter 05 (仙器玄丹 · 24 Tactical Artifacts & 4 Medicine Resistance) verification:
//! 10-slot artifact equip -> same-artifact recharge -> PVE 0 / PVP -1 counterfactual quiz
//! -> `drill_artifact_med` tactical battle (verifying 0 PVE charge deduction + medicine resistance
//! teaching) -> unlocks Chapter 6 (`ch6_01_party_and_formation`).

use game_data::{ClassId, GameData};
use game_server::auth::AuthCharService;
use game_server::char_sect::{create_wanderer, select_sect_and_sync};
use game_server::db::{now_unix_ms, Database};
use game_server::guide_adapter::{
    ack_tutorial_tip, claim_step_reward_tx, grant_starter_kit_tx, query_guide_snapshot,
    record_domain_event, run_guide_drill, submit_quiz_answer_tx,
};
use shared_proto::{HeroAppearance, TalentAllocation};
use xianguide::chapters::{
    build_artifact_category_summary, build_artifact_recharge_rules, build_ch5_principle_cards,
    build_medicine_resistance_guide,
};
use xianguide::GuideDomainEvent;

fn fast_track_through_ch4(db: &Database, data: &GameData, cid: u64, now: i64) {
    let _ = ack_tutorial_tip(db, data, cid, "ch1_01_world_hud", 1000, false, now + 1).unwrap();
    let _ = select_sect_and_sync(db, data, cid, ClassId::Xuanlei).unwrap();
    let _ = record_domain_event(
        db,
        data,
        cid,
        &GuideDomainEvent::SectSelected {
            class_id: "xuanlei".into(),
        },
        now + 2,
    )
    .unwrap();
    let first_talent_id = data
        .class(ClassId::Xuanlei)
        .expect("Xuanlei class")
        .talents[0]
        .id
        .clone();
    let _ = AuthCharService::allocate_talents(
        db,
        data,
        cid,
        &[TalentAllocation {
            talent_id: first_talent_id,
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
            profession: "artifact_craft".into(),
        },
        GuideDomainEvent::LifeCraftCompleted {
            profession: "artifact_craft".into(),
            recipe_id: "art_essence_embryo".into(),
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
        GuideDomainEvent::QuizPassed {
            quiz_id: "quiz_ch3_potential_jade".into(),
        },
        GuideDomainEvent::EquipEnlightened {
            school: "youming".into(),
        },
        GuideDomainEvent::EquipBurnReviewed,
        GuideDomainEvent::MarketTryOnInspected,
        GuideDomainEvent::EnteredMap {
            map_id: "L01".into(),
        },
        GuideDomainEvent::WildPetCaptured {
            map_id: "L01".into(),
            grade: "Ding".into(),
        },
        GuideDomainEvent::PetWashed,
        GuideDomainEvent::PetBookLearned {
            skill_id: "p_phys_crit_low".into(),
        },
        GuideDomainEvent::PetFused {
            result_skill_count: 5,
        },
        GuideDomainEvent::PetLoadoutSet { slot_idx: 0 },
    ]
    .iter()
    .enumerate()
    {
        let _ = record_domain_event(db, data, cid, ev, now + 3 + idx as i64).unwrap();
    }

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
        "ch4_01_enter_pet_realm",
        "ch4_02_capture_wild_pet",
        "ch4_03_pet_wash_and_book",
        "ch4_04_pet_fusion_and_loadout",
    ] {
        let _ = claim_step_reward_tx(db, data, cid, sid, now + 30).unwrap();
    }
}

#[test]
fn ch05_cards_ground_24_artifacts_10_slots_recharge_and_4_medicine_resistance() {
    let data = GameData::load_embedded().expect("embedded GameData");

    let cats = build_artifact_category_summary(&data);
    assert_eq!(cats.len(), 5);
    let total_art: usize = cats.iter().map(|c| c.count).sum();
    assert_eq!(total_art, 24);

    let rules = build_artifact_recharge_rules(&data);
    assert_eq!(rules.total_artifacts, 24);
    assert_eq!(rules.max_equipped, 10);
    assert_eq!(rules.max_charges, 30);
    assert_eq!(rules.pve_charge_cost, 0);
    assert_eq!(rules.pvp_charge_cost, 1);
    assert_eq!(rules.recharge_wu_to_jia, [1, 2, 3, 5, 8]);

    let (med_cats, res_steps) = build_medicine_resistance_guide(&data);
    assert_eq!(med_cats.len(), 4);
    assert!(med_cats[0].has_revive);
    assert_eq!(
        res_steps.iter().map(|s| s.reduction_pct).collect::<Vec<_>>(),
        vec![0, 0, 25, 50, 75, 100]
    );

    let cards = build_ch5_principle_cards(&data);
    assert_eq!(cards.len(), 3);
    assert_eq!(cards[0].step_id, "ch5_01_equip_artifact_dock");
    assert_eq!(cards[1].step_id, "ch5_02_artifact_recharge_rule");
    assert_eq!(cards[2].step_id, "ch5_03_medicine_resistance_drill");
}

#[test]
fn new_wanderer_completes_ch5_equip_recharge_quiz_and_artifact_med_drill_unlocking_ch6() {
    let db = Database::open_in_memory().expect("in-memory Turso db");
    let data = GameData::load_embedded().expect("embedded GameData");
    let now = now_unix_ms();

    let acc = AuthCharService::register(&db, "ch5_art_u1", "secret_pass_123").unwrap();
    let (cid, _) =
        create_wanderer(&db, &data, acc, "仙器玄丹弟子", &HeroAppearance::default()).unwrap();
    fast_track_through_ch4(&db, &data, cid, now);

    let pre = query_guide_snapshot(&db, &data, cid, now + 31).unwrap();
    assert_eq!(
        pre.current_step_id.as_deref(),
        Some("ch5_01_equip_artifact_dock")
    );

    // 1. Step 5.1: Claim kit_ch5_artifact_med -> equip 1st bound art_cangqiong_drum into dock slot 2
    let kit = grant_starter_kit_tx(&db, &data, cid, "ch5_01_equip_artifact_dock", false, now + 32)
        .expect("grant kit_ch5_artifact_med");
    assert_eq!(kit.kit_id, "kit_ch5_artifact_med");
    assert!(kit.granted_items.iter().all(|g| g.bound));

    let drum_ids: Vec<u64> = kit
        .granted_items
        .iter()
        .filter(|g| g.item_def_id == "art_cangqiong_drum")
        .filter_map(|g| g.item_uid)
        .collect();
    assert_eq!(
        drum_ids.len(),
        2,
        "kit_ch5_artifact_med must mint 2 bound art_cangqiong_drum instances (equip + recharge)"
    );

    let after_equip = AuthCharService::equip_artifact_and_sync(&db, &data, cid, drum_ids[0], 2)
        .expect("equip tutorial drum into artifact dock slot 2");
    let slot2 = after_equip
        .artifacts
        .iter()
        .find(|a| a.equipped_slot == Some(2))
        .expect("slot 2 must hold equipped drum");
    assert_eq!(slot2.charges, 6);

    let out1 = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::ArtifactEquipped {
            artifact_id: "art_cangqiong_drum".into(),
            slot_idx: 2,
        },
        now + 33,
    )
    .unwrap()
    .unwrap();
    assert_eq!(out1.newly_completed_steps, vec!["ch5_01_equip_artifact_dock"]);
    let _ = claim_step_reward_tx(&db, &data, cid, "ch5_01_equip_artifact_dock", now + 34).unwrap();

    // 2. Step 5.2: Real same-artifact recharge (+2 charges for Ding) + PVE/PVP counterfactual quiz
    let after_recharge =
        AuthCharService::recharge_artifact_slot_and_sync(&db, &data, cid, 2, drum_ids[1])
            .expect("recharge slot 2 using duplicate bound Ding drum");
    let slot2_recharged = after_recharge
        .artifacts
        .iter()
        .find(|a| a.equipped_slot == Some(2))
        .expect("slot 2 still occupied after recharge");
    assert_eq!(
        slot2_recharged.charges, 8,
        "Ding-grade same-artifact recharge must add +2 charges (6 -> 8)"
    );

    let _ = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::ArtifactRecharged {
            slot_idx: 2,
            added_charges: 2,
        },
        now + 35,
    )
    .unwrap();

    let wrong = submit_quiz_answer_tx(
        &db,
        &data,
        cid,
        "ch5_02_artifact_recharge_rule",
        "quiz_ch5_artifact_charge",
        0,
        1700,
        now + 36,
    )
    .expect("wrong quiz option");
    assert!(!wrong.correct);
    assert!(wrong.explanation_zh.contains("0 充能消耗"));

    let right = submit_quiz_answer_tx(
        &db,
        &data,
        cid,
        "ch5_02_artifact_recharge_rule",
        "quiz_ch5_artifact_charge",
        1,
        1400,
        now + 37,
    )
    .expect("correct quiz option");
    assert!(right.correct);
    assert_eq!(
        right.transition.as_ref().unwrap().newly_completed_steps,
        vec!["ch5_02_artifact_recharge_rule"]
    );
    let _ =
        claim_step_reward_tx(&db, &data, cid, "ch5_02_artifact_recharge_rule", now + 38).unwrap();

    // 3. Step 5.3: Run real deterministic `drill_artifact_med` PVE battle -> 0 charge cost & unlocks ch6
    let drill = run_guide_drill(&db, &data, cid, "drill_artifact_med", now + 40)
        .expect("run drill_artifact_med");
    assert!(drill.won);
    assert!(drill.turns_played >= 1);

    // Verify PVE drill incurred ZERO charge loss on the character's equipped slot 2 artifact
    let snap_post_drill = AuthCharService::build_char_snapshot(&db, &data, cid).unwrap();
    let slot2_post = snap_post_drill
        .artifacts
        .iter()
        .find(|a| a.equipped_slot == Some(2))
        .unwrap();
    assert_eq!(
        slot2_post.charges, 8,
        "PVE teaching drill must deduct 0 artifact charges"
    );

    let _ = claim_step_reward_tx(&db, &data, cid, "ch5_03_medicine_resistance_drill", now + 41)
        .expect("drill_artifact_med must have completed ch5_03 automatically");

    let final_snap = query_guide_snapshot(&db, &data, cid, now + 42).unwrap();
    assert_eq!(final_snap.completed_count, 20);
    assert_eq!(
        final_snap.current_step_id.as_deref(),
        Some("ch6_01_party_and_formation")
    );
}
