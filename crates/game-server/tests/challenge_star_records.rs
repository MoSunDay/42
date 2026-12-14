//! Verifies Schema v13 idempotent migration (`character_challenge_star_records`),
//! DB reopen recovery, one-time `6★ 甲`/`7★ 甲+` first-clear milestones, `audit_logs`,
//! cross-challenge isolation, and live `OpenDialogue` / `QueryStarRecords` synchronization.

use game_data::{ChallengeStar, ClassId, DialogueChallengeKind, GameData};
use game_server::auth::AuthCharService;
use game_server::challenge_dialogue::{
    build_dialogue_offer, query_all_star_records, record_challenge_star_clear, DialogueOfferInput,
};
use game_server::daily::DailyQuotaService;
use game_server::db::{now_unix_ms, params, Database};
use game_server::party::PartyManager;
use shared_proto::ChallengeTierServerEvent;

#[test]
fn migration_v13_is_idempotent_and_recovers_star_records_across_db_reopen() {
    let data = GameData::load_embedded().unwrap();
    let db_path = std::env::temp_dir().join(format!(
        "xiantier_v13_test_{}_{}.db",
        std::process::id(),
        now_unix_ms()
    ));

    let cid = {
        let db = Database::open(&db_path).unwrap();
        let aid = AuthCharService::register(&db, "v13_persist_u", "pw").unwrap();
        let (cid, _) =
            AuthCharService::create_character(&db, &data, aid, "星录长存", ClassId::Tianjian)
                .unwrap();

        let r1 = record_challenge_star_clear(
            &db,
            &data,
            cid,
            DialogueChallengeKind::StarMansion,
            ChallengeStar::Star6Jia,
            7,
        )
        .unwrap();
        assert!(r1.first_clear_milestone.is_some());

        let r2 = record_challenge_star_clear(
            &db,
            &data,
            cid,
            DialogueChallengeKind::FivePeaksPurge,
            ChallengeStar::Star4Bing,
            12,
        )
        .unwrap();
        assert!(r2.first_clear_milestone.is_none());
        cid
    };

    // Reopen the same file DB -> re-runs all migrations including v13 idempotently
    let reopened = Database::open(&db_path).unwrap();
    let v13_rows: i64 = reopened
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT COUNT(1) FROM schema_migrations WHERE version = 13",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(v13_rows, 1, "schema_migrations must record version 13 strictly once");

    let all = query_all_star_records(&reopened, cid).unwrap();
    assert_eq!(all.len(), 7);
    let sm = all
        .iter()
        .find(|r| r.kind == DialogueChallengeKind::StarMansion)
        .unwrap();
    assert_eq!(sm.highest_cleared_star, Some(ChallengeStar::Star6Jia));
    assert_eq!(sm.first_clear_stars_mask, ChallengeStar::Star6Jia.bit_mask());
    assert_eq!(sm.total_clears, 1);
    assert_eq!(sm.fastest_turns_highest, Some(7));

    let fp = all
        .iter()
        .find(|r| r.kind == DialogueChallengeKind::FivePeaksPurge)
        .unwrap();
    assert_eq!(fp.highest_cleared_star, Some(ChallengeStar::Star4Bing));
    assert_eq!(fp.fastest_turns_highest, Some(12));

    // Uncleared challenge remains cleanly isolated
    let hex = all
        .iter()
        .find(|r| r.kind == DialogueChallengeKind::HexagramTrial)
        .unwrap();
    assert_eq!(hex.highest_cleared_star, None);
    assert_eq!(hex.first_clear_stars_mask, 0);
    assert_eq!(hex.total_clears, 0);

    let _ = std::fs::remove_file(&db_path);
}

#[test]
fn six_and_seven_star_first_clear_milestones_are_strictly_idempotent_and_reflected_in_offers() {
    let data = GameData::load_embedded().unwrap();
    let db = Database::open_in_memory().unwrap();
    let daily = DailyQuotaService::new();
    daily.set_override_day(Some(3001));
    let parties = PartyManager::new();

    let aid = AuthCharService::register(&db, "v13_milestone_u", "pw").unwrap();
    let (cid, init_snap) =
        AuthCharService::create_character(&db, &data, aid, "首通问道客", ClassId::Xuanlei)
            .unwrap();

    // 1. Clear 4★ (no milestone)
    let c4 = record_challenge_star_clear(
        &db,
        &data,
        cid,
        DialogueChallengeKind::StarMansion,
        ChallengeStar::Star4Bing,
        9,
    )
    .unwrap();
    assert!(c4.first_clear_milestone.is_none());
    assert_eq!(c4.record.highest_cleared_star, Some(ChallengeStar::Star4Bing));
    assert_eq!(c4.record.fastest_turns_highest, Some(9));
    assert_eq!(
        AuthCharService::build_char_snapshot(&db, &data, cid).unwrap().silver,
        init_snap.silver
    );

    // 2. First clear of 6★ 甲 -> +30,000 silver + bound elixir + audit log
    let c6_a = record_challenge_star_clear(
        &db,
        &data,
        cid,
        DialogueChallengeKind::StarMansion,
        ChallengeStar::Star6Jia,
        8,
    )
    .unwrap();
    assert!(matches!(
        c6_a.first_clear_milestone,
        Some(ChallengeTierServerEvent::FirstClearMilestone {
            kind: DialogueChallengeKind::StarMansion,
            star: ChallengeStar::Star6Jia,
            ..
        })
    ));
    assert!(c6_a.world_broadcast.is_none());
    assert_eq!(
        AuthCharService::build_char_snapshot(&db, &data, cid).unwrap().silver,
        init_snap.silver + 30_000
    );

    // 3. Second clear of 6★ 甲 (faster: 5 turns) -> updates fastest, ZERO duplicate milestone!
    let c6_b = record_challenge_star_clear(
        &db,
        &data,
        cid,
        DialogueChallengeKind::StarMansion,
        ChallengeStar::Star6Jia,
        5,
    )
    .unwrap();
    assert!(c6_b.first_clear_milestone.is_none());
    assert!(c6_b.milestone_summary_lines.is_empty());
    assert_eq!(c6_b.record.fastest_turns_highest, Some(5));
    assert_eq!(c6_b.record.total_clears, 3);
    assert_eq!(
        AuthCharService::build_char_snapshot(&db, &data, cid).unwrap().silver,
        init_snap.silver + 30_000
    );

    // 4. First clear of 7★ 甲+ (11 turns) -> +60,000 silver + world broadcast + audit log
    let c7_a = record_challenge_star_clear(
        &db,
        &data,
        cid,
        DialogueChallengeKind::StarMansion,
        ChallengeStar::Star7JiaPlus,
        11,
    )
    .unwrap();
    assert!(matches!(
        c7_a.first_clear_milestone,
        Some(ChallengeTierServerEvent::FirstClearMilestone {
            kind: DialogueChallengeKind::StarMansion,
            star: ChallengeStar::Star7JiaPlus,
            ..
        })
    ));
    assert!(c7_a.world_broadcast.is_some());
    assert_eq!(c7_a.record.fastest_turns_highest, Some(11));
    assert_eq!(
        AuthCharService::build_char_snapshot(&db, &data, cid).unwrap().silver,
        init_snap.silver + 90_000
    );

    // 5. Second clear of 7★ 甲+ (slower: 16 turns) -> fastest stays 11, ZERO double grant!
    let c7_b = record_challenge_star_clear(
        &db,
        &data,
        cid,
        DialogueChallengeKind::StarMansion,
        ChallengeStar::Star7JiaPlus,
        16,
    )
    .unwrap();
    assert!(c7_b.first_clear_milestone.is_none());
    assert_eq!(c7_b.record.fastest_turns_highest, Some(11));
    assert_eq!(
        AuthCharService::build_char_snapshot(&db, &data, cid).unwrap().silver,
        init_snap.silver + 90_000
    );

    // 6. Lower 1★ clear never regresses highest_cleared_star, sets bit 0 in mask
    let c1 = record_challenge_star_clear(
        &db,
        &data,
        cid,
        DialogueChallengeKind::StarMansion,
        ChallengeStar::Star1WuMinus,
        3,
    )
    .unwrap();
    assert_eq!(c1.record.highest_cleared_star, Some(ChallengeStar::Star7JiaPlus));
    assert_eq!(c1.record.fastest_turns_highest, Some(11));

    // Verify exact 2 audit_logs rows (`6★` + `7★`, zero duplicates)
    let audit_cnt: i64 = db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT COUNT(1) FROM audit_logs WHERE action_type = 'challenge_star_first_clear' AND actor_char_id = ?1",
                params![cid as i64],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(audit_cnt, 2);

    // 7. Live dialogue offer echoes exact cleared_before badges & highest_cleared_star
    let offer = build_dialogue_offer(
        &db,
        &data,
        &daily,
        &parties,
        DialogueOfferInput {
            char_id: cid,
            kind: DialogueChallengeKind::StarMansion,
            map_id: "M06",
            spawn_id: Some(7),
            floor: None,
            today: 3001,
        },
    )
    .unwrap();
    assert_eq!(offer.highest_cleared_star, Some(ChallengeStar::Star7JiaPlus));
    let cleared_stars: Vec<u8> = offer
        .options
        .iter()
        .filter(|o| o.cleared_before)
        .map(|o| o.star.as_u8())
        .collect();
    assert_eq!(cleared_stars, vec![1, 4, 6, 7]);

    // 8. End-to-end activity hook: DaoSparring 6★ victory persists & triggers milestone ONCE
    let dao1 = daily
        .execute_dao_sparring_with_star(&db, &data, cid, "M01", Some(ChallengeStar::Star6Jia), true)
        .unwrap();
    assert!(dao1.rewards_summary.iter().any(|l| l.contains("首通荣誉")));
    let dao2 = daily
        .execute_dao_sparring_with_star(&db, &data, cid, "M01", Some(ChallengeStar::Star6Jia), true)
        .unwrap();
    assert!(
        !dao2.rewards_summary.iter().any(|l| l.contains("首通荣誉")),
        "second DaoSparring 6★ clear must never re-grant first-clear milestone"
    );
}
