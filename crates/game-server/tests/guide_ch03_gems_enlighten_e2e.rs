//! End-to-end Chapter 03 Second Half (宝石潜能与点化燃烧) verification:
//! 6 gems 2-to-1 synth & safe socket (`1..=6`), Lv7..=10 potential & Jia-grade Taixu Spirit Anchor
//! Jade counterfactual quiz (wrong -> explain -> retry -> pass), 4 enlightenment schools,
//! burn (+10% & renewal elixir) review, and market 3D try-on -> unlocks Chapter 4 (`ch4_01`).

use game_data::{ClassId, EnlightenmentSchool, GameData, GemKind, Grade};
use game_server::auth::AuthCharService;
use game_server::char_sect::{create_wanderer, select_sect_and_sync};
use game_server::db::{now_unix_ms, Database};
use game_server::economy::EconomyService;
use game_server::equip_forge;
use game_server::guide_adapter::{
    ack_tutorial_tip, claim_step_reward_tx, grant_starter_kit_tx, query_guide_snapshot,
    record_domain_event, run_guide_drill, submit_quiz_answer_tx,
};
use shared_proto::{HeroAppearance, TalentAllocation};
use xianguide::chapters::{
    build_burn_counterfactual_check, build_ch3_second_half_principle_cards,
    build_four_enlightenment_schools_guide, build_potential_safety_table, build_six_gems_guide,
};
use xianguide::GuideDomainEvent;

/// Fast-track through Ch1 + Ch2 + Ch3 first half with real crafted+identified+equipped armor.
fn setup_hero_at_ch3_03(db: &Database, data: &GameData, cid: u64, now: i64) -> u64 {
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
    let _ = record_domain_event(
        db,
        data,
        cid,
        &GuideDomainEvent::TalentsAllocated { points_spent: 1 },
        now + 3,
    )
    .unwrap();
    assert!(run_guide_drill(db, data, cid, "drill_first_spar", now + 4)
        .unwrap()
        .won);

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
    let _ = ack_tutorial_tip(db, data, cid, "ch2_01_vigor_loop", 1200, true, now + 6).unwrap();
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

    let kit3 =
        grant_starter_kit_tx(db, data, cid, "ch3_01_craft_and_identify", false, now + 10).unwrap();
    let (blank, _) =
        equip_forge::craft_equipment_and_sync(db, data, cid, "app_armor_qingyun_robe").unwrap();
    let _ = record_domain_event(
        db,
        data,
        cid,
        &GuideDomainEvent::EquipCrafted {
            appearance_id: blank.appearance_id.clone(),
        },
        now + 11,
    )
    .unwrap();
    let (ident, _) =
        equip_forge::identify_equipment_and_sync(db, data, cid, blank.item_id, 9001).unwrap();
    let _ = record_domain_event(
        db,
        data,
        cid,
        &GuideDomainEvent::EquipIdentified {
            slot: "armor".into(),
            grade: format!("{:?}", ident.grade),
        },
        now + 12,
    )
    .unwrap();
    let _ = AuthCharService::equip_item_and_sync(db, data, cid, ident.item_id).unwrap();
    let _ = record_domain_event(
        db,
        data,
        cid,
        &GuideDomainEvent::EquipEquipped {
            slot: "armor".into(),
        },
        now + 13,
    )
    .unwrap();
    let _ =
        EconomyService::salvage_bound_equipment(db, data, cid, kit3.granted_equip_ids[0]).unwrap();
    let _ = record_domain_event(db, data, cid, &GuideDomainEvent::BoundItemSalvaged, now + 14)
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
    ] {
        let _ = claim_step_reward_tx(db, data, cid, sid, now + 15).unwrap();
    }
    ident.item_id
}

#[test]
fn ch03_second_half_cards_ground_six_gems_potential_and_four_enlightenment_schools() {
    let data = GameData::load_embedded().expect("embedded GameData");

    let gems = build_six_gems_guide(&data);
    assert_eq!(gems.len(), 6);
    assert!(gems.iter().all(|g| g.value_per_level > 0 && !g.allowed_slots_zh.is_empty()));

    let pot = build_potential_safety_table(&data);
    assert_eq!(pot.len(), 4);
    assert_eq!(
        pot.iter().map(|p| (p.gem_level, p.extra_main_stat_pct as u32)).collect::<Vec<_>>(),
        vec![(7, 12), (8, 22), (9, 35), (10, 50)]
    );
    assert!(pot.iter().all(|p| p.guild_war_destroys_without_jade));

    let schools = build_four_enlightenment_schools_guide(&data);
    assert_eq!(schools.len(), 4);
    assert!(schools.iter().all(|s| s.resonances.len() == 3));

    let burn_quiz = build_burn_counterfactual_check(&data);
    assert_eq!(burn_quiz.correct_option_idx, 1);
    assert!(burn_quiz.explanation_zh.contains("九转续燃灵药"));

    let cards = build_ch3_second_half_principle_cards(&data);
    assert_eq!(cards.len(), 3);
    assert_eq!(cards[0].step_id, "ch3_03_gem_synth_socket");
    assert_eq!(cards[1].step_id, "ch3_04_potential_and_jade");
    assert_eq!(cards[2].step_id, "ch3_05_enlightenment_and_burn");
}

#[test]
fn new_wanderer_completes_ch3_gems_potential_quiz_enlighten_burn_and_unlocks_ch4() {
    let db = Database::open_in_memory().expect("in-memory Turso db");
    let data = GameData::load_embedded().expect("embedded GameData");
    let now = now_unix_ms();

    let acc = AuthCharService::register(&db, "ch3_gem_u1", "secret_pass_123").unwrap();
    let (cid, _) =
        create_wanderer(&db, &data, acc, "玄石弟子", &HeroAppearance::default()).unwrap();
    let armor_id = setup_hero_at_ch3_03(&db, &data, cid, now);

    // 1. ch3_03: Grant bound kit -> real 2-to-1 SynthGem -> real safe Lv2 SocketGem
    let kit = grant_starter_kit_tx(&db, &data, cid, "ch3_03_gem_synth_socket", false, now + 20)
        .expect("grant kit_ch3_gem_enlighten");
    assert_eq!(kit.kit_id, "kit_ch3_gem_enlighten");
    assert!(kit.granted_items.iter().all(|g| g.bound));

    let before_gem = AuthCharService::build_char_snapshot(&db, &data, cid).unwrap();
    // Real game rule: empty gem sockets must socket Lv1 first, then upgrade Lv1 -> Lv2!
    let _ = AuthCharService::socket_gem_and_sync(&db, &data, cid, armor_id, GemKind::Xuantie, 1)
        .expect("socket Lv1 Xuantie gem into empty armor slot");
    let _ = AuthCharService::synth_gem_and_sync(&db, &data, cid, GemKind::Xuantie, 1)
        .expect("synth remaining 2x Lv1 -> Lv2 Xuantie gem");
    let _ = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::GemSynthed {
            gem_kind: "xuantie".into(),
            target_level: 2,
        },
        now + 21,
    )
    .unwrap();

    let after_gem =
        AuthCharService::socket_gem_and_sync(&db, &data, cid, armor_id, GemKind::Xuantie, 2)
            .expect("upgrade socketed armor gem Lv1 -> Lv2");
    assert!(after_gem.stats.pdef > before_gem.stats.pdef);
    let armor_after_gem = after_gem.equipment.iter().find(|e| e.item_id == armor_id).unwrap();
    assert_eq!(armor_after_gem.gem_level, 2);
    assert!(!armor_after_gem.potential_active, "Lv2 gem must remain in safe zone");

    let out3 = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::GemSocketed {
            gem_kind: "xuantie".into(),
            level: 2,
        },
        now + 22,
    )
    .unwrap()
    .unwrap();
    assert_eq!(out3.newly_completed_steps, vec!["ch3_03_gem_synth_socket"]);
    let _ = claim_step_reward_tx(&db, &data, cid, "ch3_03_gem_synth_socket", now + 23).unwrap();

    // 2. ch3_04: Counterfactual quiz (wrong -> immediate explanation -> retry -> pass)
    let wrong = submit_quiz_answer_tx(
        &db,
        &data,
        cid,
        "ch3_04_potential_and_jade",
        "quiz_ch3_potential_jade",
        0,
        2400,
        now + 24,
    )
    .expect("submit wrong option");
    assert!(!wrong.correct);
    assert!(wrong.explanation_zh.contains("太虚定灵玉"));
    assert!(wrong.transition.is_none());

    let right = submit_quiz_answer_tx(
        &db,
        &data,
        cid,
        "ch3_04_potential_and_jade",
        "quiz_ch3_potential_jade",
        1,
        1900,
        now + 25,
    )
    .expect("submit correct option");
    assert!(right.correct);
    assert_eq!(
        right.transition.as_ref().unwrap().newly_completed_steps,
        vec!["ch3_04_potential_and_jade"]
    );
    let _ = claim_step_reward_tx(&db, &data, cid, "ch3_04_potential_and_jade", now + 26).unwrap();

    // Verify both initial wrong attempt (`quiz_submitted`) & passing completion (`step_completed`)
    // landed in character_guide_step_logs for AI hard-example telemetry
    let quiz_log_cnt: i64 = db
        .with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT COUNT(*) FROM character_guide_step_logs
                 WHERE char_id = ?1 AND step_id = 'ch3_04_potential_and_jade'
                   AND event_kind IN ('quiz_submitted', 'step_completed')",
                [cid as i64],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(quiz_log_cnt, 2);

    // 3. ch3_05: Real EnlightenEquip + burn rule review + market 3D try-on (zero irreversible risk)
    let after_enlighten = AuthCharService::enlighten_equip_and_sync(
        &db,
        &data,
        cid,
        armor_id,
        EnlightenmentSchool::Yanyang,
        Grade::Wu,
    )
    .expect("enlighten armor with bound Wu Yanyang stone");
    let armor_final = after_enlighten.equipment.iter().find(|e| e.item_id == armor_id).unwrap();
    assert!(armor_final.enlightenment.is_some());
    assert!(!armor_final.burn_active && !armor_final.potential_active);

    let _ = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::EquipEnlightened {
            school: "yanyang".into(),
        },
        now + 27,
    )
    .unwrap();
    let _ = ack_tutorial_tip(
        &db,
        &data,
        cid,
        "ch3_05_enlightenment_and_burn:burn_rules",
        2200,
        true,
        now + 28,
    )
    .unwrap();
    let out5 = ack_tutorial_tip(
        &db,
        &data,
        cid,
        "ch3_05_enlightenment_and_burn:market_tryon",
        1800,
        false,
        now + 29,
    )
    .unwrap();
    assert_eq!(out5.newly_completed_steps, vec!["ch3_05_enlightenment_and_burn"]);
    let _ = claim_step_reward_tx(&db, &data, cid, "ch3_05_enlightenment_and_burn", now + 30).unwrap();

    let final_snap = query_guide_snapshot(&db, &data, cid, now + 31).unwrap();
    assert_eq!(final_snap.completed_count, 13);
    assert_eq!(
        final_snap.current_step_id.as_deref(),
        Some("ch4_01_enter_pet_realm")
    );
}
