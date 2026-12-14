//! End-to-end Chapter 01 (破境立身) verification across ALL FOUR SECTS
//! (`Lingxu`, `Tianjian`, `Xuanlei`, `Jishi`):
//! CreateWanderer -> M01 HUD -> SelectSect -> Enter S01..S04 -> AllocateTalents ->
//! drill_first_spar -> claim all 4 rewards -> Chapter 1 (4/4) & Chapter 2 unlocked.

use game_data::{ClassId, GameData};
use game_server::auth::AuthCharService;
use game_server::char_sect::{create_wanderer, select_sect_and_sync};
use game_server::db::{now_unix_ms, Database};
use game_server::guide_adapter::{
    claim_step_reward_tx, query_guide_snapshot, record_domain_event, run_guide_drill,
};
use shared_proto::{HeroAppearance, TalentAllocation};
use xianguide::chapters::{build_ch1_principle_cards, build_four_sect_comparison, sect_map_id};
use xianguide::GuideDomainEvent;

#[test]
fn ch01_principle_cards_and_four_sect_radar_match_game_data() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let sects = build_four_sect_comparison(&data);
    assert_eq!(sects.len(), 4, "must expose all 4 sects for comparison");

    for s in &sects {
        assert!(!s.recommended_starter_talent_id.is_empty());
        assert!(
            data.expansion_map(&s.sect_map_id).is_some(),
            "sect map {} must exist",
            s.sect_map_id
        );
        assert!(s.skill_count >= 6);
    }

    let cards = build_ch1_principle_cards(&data);
    assert_eq!(cards.len(), 4);
    assert_eq!(cards[0].step_id, "ch1_01_world_hud");
    assert_eq!(cards[1].step_id, "ch1_02_select_sect");
    assert_eq!(cards[2].step_id, "ch1_03_allocate_talents");
    assert_eq!(cards[3].step_id, "ch1_04_first_spar");
}

#[test]
fn all_four_sects_complete_chapter_1_end_to_end_with_zero_dead_ends() {
    let db = Database::open_in_memory().expect("in-memory Turso db");
    let data = GameData::load_embedded().expect("embedded GameData");
    let sects = build_four_sect_comparison(&data);
    let now = now_unix_ms();

    for (idx, profile) in sects.iter().enumerate() {
        let cls = profile.class_id;
        let username = format!("ch1_sect_u{idx}");
        let char_name = format!("问道弟子{idx}");
        let acc = AuthCharService::register(&db, &username, "secret_pass_123").unwrap();
        let (cid, wanderer) = create_wanderer(&db, &data, acc, &char_name, &HeroAppearance::default())
            .expect("create wanderer");
        assert!(!wanderer.sect_chosen, "new wanderer must start un-sected");

        // Step 1: M01 world HUD exploration
        let out1 = record_domain_event(&db, &data, cid, &GuideDomainEvent::WorldHudExplored, now + 1)
            .unwrap()
            .unwrap();
        assert_eq!(out1.newly_completed_steps, vec!["ch1_01_world_hud"]);
        let _ = claim_step_reward_tx(&db, &data, cid, "ch1_01_world_hud", now + 2).unwrap();

        // Step 2: Real SelectSect -> preserves custom appearance & unlocks sect map S01..S04
        let pledged = select_sect_and_sync(&db, &data, cid, cls).expect("real select_sect_and_sync");
        assert!(pledged.sect_chosen);
        assert_eq!(pledged.class_id, cls);
        let out2 = record_domain_event(
            &db,
            &data,
            cid,
            &GuideDomainEvent::SectSelected {
                class_id: format!("{cls:?}").to_ascii_lowercase(),
            },
            now + 3,
        )
        .unwrap()
        .unwrap();
        assert_eq!(out2.newly_completed_steps, vec!["ch1_02_select_sect"]);
        let _ = claim_step_reward_tx(&db, &data, cid, "ch1_02_select_sect", now + 4).unwrap();

        // Optional visit to exclusive sect map S01..S04 succeeds cleanly
        let _ = record_domain_event(
            &db,
            &data,
            cid,
            &GuideDomainEvent::EnteredMap {
                map_id: sect_map_id(cls).into(),
            },
            now + 5,
        )
        .unwrap();

        // Step 3: Real AllocateTalents using sect's actual talent ID from classes.toml
        if cls == ClassId::Jishi {
            // Confirm Jishi mutex branch rejection when both exclusive talents are selected together
            let mutex_err = AuthCharService::allocate_talents(
                &db,
                &data,
                cid,
                &[
                    TalentAllocation {
                        talent_id: "js_phys_immune_ward".into(),
                        rank: 1,
                    },
                    TalentAllocation {
                        talent_id: "js_magic_aoe_wrath".into(),
                        rank: 1,
                    },
                ],
            );
            assert!(
                mutex_err.is_err(),
                "Jishi mutually exclusive talents must be rejected by server"
            );
        }

        let _ = AuthCharService::allocate_talents(
            &db,
            &data,
            cid,
            &[TalentAllocation {
                talent_id: profile.recommended_starter_talent_id.clone(),
                rank: 2,
            }],
        )
        .expect("real allocate_talents");

        let out3 = record_domain_event(
            &db,
            &data,
            cid,
            &GuideDomainEvent::TalentsAllocated { points_spent: 2 },
            now + 6,
        )
        .unwrap()
        .unwrap();
        assert_eq!(out3.newly_completed_steps, vec!["ch1_03_allocate_talents"]);
        let _ = claim_step_reward_tx(&db, &data, cid, "ch1_03_allocate_talents", now + 7).unwrap();

        // Step 4: Real drill_first_spar victory -> completes Chapter 1 & unlocks Chapter 2!
        let drill = run_guide_drill(&db, &data, cid, "drill_first_spar", now + 10)
            .expect("run drill_first_spar");
        assert!(drill.won, "sect {cls:?} must win drill_first_spar");
        assert!(drill.vigor_delta > 0, "winning first spar must grant vigor");

        let _ = claim_step_reward_tx(&db, &data, cid, "ch1_04_first_spar", now + 20).unwrap();

        let snap = query_guide_snapshot(&db, &data, cid, now + 30).unwrap();
        assert_eq!(snap.completed_count, 4, "sect {cls:?} must complete all 4 Ch1 steps");
        assert_eq!(
            snap.current_step_id.as_deref(),
            Some("ch2_01_vigor_loop"),
            "sect {cls:?} must unlock ch2_01_vigor_loop next"
        );
    }
}
