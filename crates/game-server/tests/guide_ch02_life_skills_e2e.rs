//! End-to-end Chapter 02 (仙工百艺 · XianLife) verification across ALL FOUR
//! mutually exclusive life-skill professions (`equip_forge`, `alchemy`, `artifact_craft`,
//! `beast_taming`), linked directly with `life_adapter::battle_vigor::settle_pve_vigor`.

use game_data::{ClassId, GameData};
use game_server::auth::AuthCharService;
use game_server::char_sect::{create_wanderer, select_sect_and_sync};
use game_server::db::{now_unix_ms, Database};
use game_server::guide_adapter::{
    ack_tutorial_tip, claim_step_reward_tx, grant_starter_kit_tx, query_guide_snapshot,
    record_domain_event, run_guide_drill,
};
use game_server::life_adapter::battle_vigor::settle_pve_vigor;
use shared_proto::{HeroAppearance, TalentAllocation};
use xianguide::chapters::{build_ch2_principle_cards, build_four_life_professions_guide};
use xianguide::GuideDomainEvent;
use xianlife::ports::BattleKind;

#[test]
fn ch02_guide_cards_cover_all_four_life_professions_and_anti_monopoly_bounds() {
    let profs = build_four_life_professions_guide();
    assert_eq!(profs.len(), 4);
    for p in &profs {
        assert_eq!(p.min_ranked_bonus_bps, 400);
        assert_eq!(p.max_anti_monopoly_bonus_bps, 1500);
        assert!(!p.starter_recipe_id.is_empty());
    }

    let cards = build_ch2_principle_cards();
    assert_eq!(cards.len(), 4);
    assert_eq!(cards[0].step_id, "ch2_01_vigor_loop");
    assert_eq!(cards[1].step_id, "ch2_02_learn_life_skill");
    assert_eq!(cards[2].step_id, "ch2_03_first_craft");
    assert_eq!(cards[3].step_id, "ch2_04_commission_intro");
}

#[test]
fn all_four_life_professions_complete_chapter_2_and_unlock_chapter_3() {
    let db = Database::open_in_memory().expect("in-memory Turso db");
    let data = GameData::load_embedded().expect("embedded GameData");
    let profs = build_four_life_professions_guide();
    let now = now_unix_ms();

    for (idx, prof) in profs.iter().enumerate() {
        let acc = AuthCharService::register(&db, &format!("ch2_life_u{idx}"), "secret_pass_123")
            .unwrap();
        let (cid, _) = create_wanderer(
            &db,
            &data,
            acc,
            &format!("仙工弟子{idx}"),
            &HeroAppearance::default(),
        )
        .expect("create wanderer");

        // Fast-track Chapter 1 via authoritative real events
        let _ = record_domain_event(&db, &data, cid, &GuideDomainEvent::WorldHudExplored, now + 1)
            .unwrap();
        let _ = select_sect_and_sync(&db, &data, cid, ClassId::Tianjian).unwrap();
        let _ = record_domain_event(
            &db,
            &data,
            cid,
            &GuideDomainEvent::SectSelected {
                class_id: "tianjian".into(),
            },
            now + 2,
        )
        .unwrap();
        let _ = AuthCharService::allocate_talents(
            &db,
            &data,
            cid,
            &[TalentAllocation {
                talent_id: "tj_single_focus".into(),
                rank: 1,
            }],
        )
        .unwrap();
        let _ = record_domain_event(
            &db,
            &data,
            cid,
            &GuideDomainEvent::TalentsAllocated { points_spent: 1 },
            now + 3,
        )
        .unwrap();
        let drill = run_guide_drill(&db, &data, cid, "drill_first_spar", now + 4).unwrap();
        assert!(drill.won);
        for ch1_step in [
            "ch1_01_world_hud",
            "ch1_02_select_sect",
            "ch1_03_allocate_talents",
            "ch1_04_first_spar",
        ] {
            let _ = claim_step_reward_tx(&db, &data, cid, ch1_step, now + 5).unwrap();
        }

        // Step 2.1: Real XianLife battle_vigor settlement emits VigorEarned -> ack completes ch2_01
        let vigor_res = settle_pve_vigor(
            &db,
            &data,
            10 + idx as u64,
            BattleKind::DaoSparring,
            &[cid],
            true,
            4,
        )
        .expect("settle_pve_vigor");
        assert!(
            vigor_res[0].outcome.actual_delta > 0,
            "real XianLife PVE victory must grant positive vigor"
        );
        let ack = ack_tutorial_tip(&db, &data, cid, "ch2_01_vigor_loop", 2100, true, now + 10)
            .expect("ack vigor loop");
        assert_eq!(ack.newly_completed_steps, vec!["ch2_01_vigor_loop"]);
        let _ = claim_step_reward_tx(&db, &data, cid, "ch2_01_vigor_loop", now + 11).unwrap();

        // Step 2.2: Claim bound starter kit & learn this specific life profession
        let kit = grant_starter_kit_tx(&db, &data, cid, "ch2_02_learn_life_skill", false, now + 12)
            .expect("grant ch2 bound kit");
        assert_eq!(kit.kit_id, "kit_ch2_life_intro");
        assert!(kit.granted_items.iter().all(|g| g.bound));

        let out2 = record_domain_event(
            &db,
            &data,
            cid,
            &GuideDomainEvent::LifeSkillLearned {
                profession: prof.profession_key.clone(),
            },
            now + 13,
        )
        .unwrap()
        .unwrap();
        assert_eq!(out2.newly_completed_steps, vec!["ch2_02_learn_life_skill"]);
        let _ = claim_step_reward_tx(&db, &data, cid, "ch2_02_learn_life_skill", now + 14).unwrap();

        // Step 2.3: Complete first workshop craft for this profession
        let out3 = record_domain_event(
            &db,
            &data,
            cid,
            &GuideDomainEvent::LifeCraftCompleted {
                profession: prof.profession_key.clone(),
                recipe_id: prof.starter_recipe_id.clone(),
            },
            now + 15,
        )
        .unwrap()
        .unwrap();
        assert_eq!(out3.newly_completed_steps, vec!["ch2_03_first_craft"]);
        let _ = claim_step_reward_tx(&db, &data, cid, "ch2_03_first_craft", now + 16).unwrap();

        // Step 2.4: Interact with XianFang escrow commission -> unlocks Chapter 3!
        let out4 = record_domain_event(
            &db,
            &data,
            cid,
            &GuideDomainEvent::CommissionInteracted {
                action: "browse_masters".into(),
            },
            now + 17,
        )
        .unwrap()
        .unwrap();
        assert_eq!(out4.newly_completed_steps, vec!["ch2_04_commission_intro"]);
        let _ = claim_step_reward_tx(&db, &data, cid, "ch2_04_commission_intro", now + 18).unwrap();

        let snap = query_guide_snapshot(&db, &data, cid, now + 20).unwrap();
        assert_eq!(snap.completed_count, 8, "profession {} must finish Ch1+Ch2 (8 steps)", prof.profession_key);
        assert_eq!(
            snap.current_step_id.as_deref(),
            Some("ch3_01_craft_and_identify"),
            "profession {} must unlock Chapter 3",
            prof.profession_key
        );
    }
}
