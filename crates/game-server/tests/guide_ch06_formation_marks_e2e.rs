//! End-to-end Chapter 06 (结阵问道 · 5-Member Party, 5×3 Bidirectional Free Formation & Battle Marks)
//! verification: real solo-compatible `PartyManager` creation, preset application (`spearhead_rush`),
//! 5×3 coordinate drag, bidirectional `PartyEffectKind::Speed` (+11% spd / -32% hp, zero pet buff),
//! counterfactual formation quiz, and `drill_formation_marks` tactical battle -> unlocks Chapter 7.

use game_data::{ClassId, FormationPos, GameData, PartyEffectKind};
use game_server::auth::AuthCharService;
use game_server::char_sect::{create_wanderer, select_sect_and_sync};
use game_server::db::{now_unix_ms, Database};
use game_server::guide_adapter::{
    ack_tutorial_tip, claim_step_reward_tx, query_guide_snapshot, record_domain_event,
    run_guide_drill, submit_quiz_answer_tx,
};
use game_server::party::PartyManager;
use game_server::world::WorldManager;
use shared_proto::{HeroAppearance, PartyGoalTag, TalentAllocation};
use xianguide::chapters::{
    build_battle_command_marks_guide, build_ch6_principle_cards, build_formation_effects_guide,
    build_formation_presets_guide,
};
use xianguide::GuideDomainEvent;

fn fast_track_through_ch5(db: &Database, data: &GameData, cid: u64, now: i64) {
    let _ = ack_tutorial_tip(db, data, cid, "ch1_01_world_hud", 1000, false, now + 1).unwrap();
    let _ = select_sect_and_sync(db, data, cid, ClassId::Jishi).unwrap();
    let first_talent_id = data.class(ClassId::Jishi).unwrap().talents[0].id.clone();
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
        GuideDomainEvent::SectSelected {
            class_id: "jishi".into(),
        },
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
            profession: "alchemy".into(),
        },
        GuideDomainEvent::LifeCraftCompleted {
            profession: "alchemy".into(),
            recipe_id: "alch_heal_yi".into(),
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
            school: "qinglian".into(),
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
        GuideDomainEvent::ArtifactEquipped {
            artifact_id: "art_cangqiong_drum".into(),
            slot_idx: 2,
        },
        GuideDomainEvent::ArtifactRecharged {
            slot_idx: 2,
            added_charges: 2,
        },
        GuideDomainEvent::QuizPassed {
            quiz_id: "quiz_ch5_artifact_charge".into(),
        },
        GuideDomainEvent::BattleArtifactCast {
            artifact_id: "art_cangqiong_drum".into(),
        },
        GuideDomainEvent::BattleMedicineUsed {
            category: "heal_hp".into(),
            same_turn_count: 1,
        },
        GuideDomainEvent::BattleCompleted {
            battle_kind: "dao_sparring".into(),
            drill_id: Some("drill_artifact_med".into()),
            won: true,
        },
    ]
    .iter()
    .enumerate()
    {
        let _ = record_domain_event(db, data, cid, ev, now + 2 + idx as i64).unwrap();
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
        "ch5_01_equip_artifact_dock",
        "ch5_02_artifact_recharge_rule",
        "ch5_03_medicine_resistance_drill",
    ] {
        let _ = claim_step_reward_tx(db, data, cid, sid, now + 40).unwrap();
    }
}

#[test]
fn ch06_cards_ground_5_bidirectional_effects_6_presets_and_zero_pet_buff_redline() {
    let data = GameData::load_embedded().expect("embedded GameData");

    let effects = build_formation_effects_guide(&data);
    assert_eq!(effects.len(), 5);
    assert!(
        effects.iter().all(|e| e.is_bidirectional_or_neutral && !e.applies_to_pets),
        "all formation effects must obey zero-free-lunch trade-off and exclude pets"
    );
    let speed = effects
        .iter()
        .find(|e| e.effect == PartyEffectKind::Speed)
        .unwrap();
    assert_eq!((speed.spd_pct, speed.hp_pct), (11, -32));
    let vit = effects
        .iter()
        .find(|e| e.effect == PartyEffectKind::Vitality)
        .unwrap();
    assert_eq!((vit.hp_pct, vit.spd_pct), (45, -11));

    let presets = build_formation_presets_guide(&data);
    assert_eq!(presets.len(), 6);
    assert!(presets.iter().all(|p| p.positions.len() == 5));

    let marks = build_battle_command_marks_guide();
    assert_eq!(marks.len(), 5);

    let cards = build_ch6_principle_cards(&data);
    assert_eq!(cards.len(), 2);
    assert_eq!(cards[0].step_id, "ch6_01_party_and_formation");
    assert_eq!(cards[1].step_id, "ch6_02_battle_marks");
}

#[test]
fn solo_wanderer_completes_ch6_party_formation_quiz_and_marks_drill_unlocking_ch7() {
    let db = Database::open_in_memory().expect("in-memory Turso db");
    let data = GameData::load_embedded().expect("embedded GameData");
    let world = WorldManager::new(&data, &db).expect("world manager");
    let party_mgr = PartyManager::new();
    let now = now_unix_ms();

    let acc = AuthCharService::register(&db, "ch6_party_u1", "secret_pass_123").unwrap();
    let (cid, _) =
        create_wanderer(&db, &data, acc, "结阵问道弟子", &HeroAppearance::default()).unwrap();
    fast_track_through_ch5(&db, &data, cid, now);

    let pre = query_guide_snapshot(&db, &data, cid, now + 45).unwrap();
    assert_eq!(
        pre.current_step_id.as_deref(),
        Some("ch6_01_party_and_formation")
    );

    // 1. Step 6.1: Solo zero-wait party creation -> 5x3 preset -> drag position -> Speed effect
    let created = party_mgr
        .create_party(&db, &data, &world, cid, PartyGoalTag::DailyActivities, true)
        .expect("create solo-compatible teaching party");
    let pid = created.party_id.expect("party_id");
    let snap0 = party_mgr.snapshot_for_party(pid, &db, &data, &world).unwrap();
    assert_eq!(snap0.members.len(), 1);

    let _ = party_mgr
        .apply_formation_preset(&db, &data, &world, cid, "spearhead_rush")
        .expect("apply spearhead_rush 5x3 preset");
    let snap1 = party_mgr.snapshot_for_party(pid, &db, &data, &world).unwrap();
    assert_eq!(
        snap1.members[0].formation_pos,
        FormationPos { col: 2, row: 0 }
    );

    let _ = party_mgr
        .set_member_position(
            &db,
            &data,
            &world,
            cid,
            cid,
            FormationPos { col: 1, row: 2 },
        )
        .expect("drag leader to (1, 2) on 5x3 grid");
    let snap2 = party_mgr.snapshot_for_party(pid, &db, &data, &world).unwrap();
    assert_eq!(
        snap2.members[0].formation_pos,
        FormationPos { col: 1, row: 2 }
    );

    let _ = party_mgr
        .set_member_effect(&db, &data, &world, cid, cid, PartyEffectKind::Speed)
        .expect("switch leader slot effect to Speed (+11% spd / -32% hp)");
    let snap3 = party_mgr.snapshot_for_party(pid, &db, &data, &world).unwrap();
    assert_eq!(snap3.members[0].effect, PartyEffectKind::Speed);

    let _ = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::PartyFormationAdjusted {
            effect_id: "speed".into(),
        },
        now + 46,
    )
    .unwrap();

    // Counterfactual quiz verifying bidirectional trade-off & zero pet buff
    let wrong = submit_quiz_answer_tx(
        &db,
        &data,
        cid,
        "ch6_01_party_and_formation",
        "quiz_ch6_formation_tradeoff",
        0,
        1500,
        now + 47,
    )
    .unwrap();
    assert!(!wrong.correct);
    assert!(wrong.explanation_zh.contains("召唤兽严格不吃阵法数值"));

    let right = submit_quiz_answer_tx(
        &db,
        &data,
        cid,
        "ch6_01_party_and_formation",
        "quiz_ch6_formation_tradeoff",
        1,
        1200,
        now + 48,
    )
    .unwrap();
    assert!(right.correct);
    assert_eq!(
        right.transition.as_ref().unwrap().newly_completed_steps,
        vec!["ch6_01_party_and_formation"]
    );
    let _ = claim_step_reward_tx(&db, &data, cid, "ch6_01_party_and_formation", now + 49).unwrap();

    // 2. Step 6.2: Run `drill_formation_marks` (auto-emits BattleMarkSet + BattleCompleted)
    let drill = run_guide_drill(&db, &data, cid, "drill_formation_marks", now + 50)
        .expect("run drill_formation_marks");
    assert!(drill.won);

    let _ = claim_step_reward_tx(&db, &data, cid, "ch6_02_battle_marks", now + 51)
        .expect("drill_formation_marks must complete ch6_02 automatically");

    let final_snap = query_guide_snapshot(&db, &data, cid, now + 52).unwrap();
    assert_eq!(final_snap.completed_count, 22);
    assert_eq!(
        final_snap.current_step_id.as_deref(),
        Some("ch7_01_nine_heavens_tower")
    );
}
