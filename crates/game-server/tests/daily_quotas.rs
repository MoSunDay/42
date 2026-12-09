use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use game_data::{ClassId, GameData, GemKind};
use game_server::auth::AuthCharService;
use game_server::daily::{server_reset_day_from_unix_ms, DailyQuotaService};
use game_server::db::Database;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{ActivityCommand, ClientMsg, GameErrorCode, ServerMsg};

fn temp_db_path(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("xianmeng_daily_test_{tag}_{nanos}.sqlite"))
}

#[test]
fn reset_day_boundaries_roll_over_at_0500_cst() {
    // 2026-01-01 20:59:59 UTC == 2026-01-02 04:59:59 CST (UTC+8)
    let before_5am_cst = 1_767_301_199_000i64;
    // 2026-01-01 21:00:00 UTC == 2026-01-02 05:00:00 CST (UTC+8)
    let at_5am_cst = 1_767_301_200_000i64;
    assert_eq!(
        server_reset_day_from_unix_ms(before_5am_cst) + 1,
        server_reset_day_from_unix_ms(at_5am_cst)
    );
}

#[tokio::test]
async fn ws_dao_sparring_enforces_daily_limit_map_check_and_day_rollover() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    gw.state.daily.set_override_day(Some(100));

    let mut c = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    c.send_msg(&ClientMsg::Register {
        username: "sparrer_1".into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    assert!(matches!(c.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));

    c.send_msg(&ClientMsg::CreateChar {
        name: "演武剑徒".into(),
        class_id: ClassId::Tianjian,
    })
    .await
    .unwrap();
    let init_snap = match c.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => *s,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };
    let start_silver = init_snap.silver;

    // Enter M01 (天京仙城)
    c.send_msg(&ClientMsg::EnterMap {
        map_id: "M01".into(),
    })
    .await
    .unwrap();
    assert!(matches!(c.recv_msg().await.unwrap(), ServerMsg::MapEntered { .. }));

    // 1st & 2nd dao_sparring clears succeed and increment silver + items + quota
    let mut latest_snap = init_snap.clone();
    for attempt in 1..=2u16 {
        c.send_msg(&ClientMsg::Activity(ActivityCommand::StartDaoSparring))
            .await
            .unwrap();
        match c.recv_msg().await.unwrap() {
            ServerMsg::ActivityFeedback {
                activity_id,
                rewards_summary,
                ..
            } => {
                assert_eq!(activity_id, "dao_sparring");
                assert!(!rewards_summary.is_empty());
            }
            other => panic!("expected ActivityFeedback, got {other:?}"),
        }
        latest_snap = match c.recv_msg().await.unwrap() {
            ServerMsg::CharSnapshot(s) => *s,
            other => panic!("expected updated CharSnapshot, got {other:?}"),
        };
        let q = latest_snap
            .daily_quotas
            .iter()
            .find(|q| q.activity_id == "dao_sparring")
            .unwrap();
        assert_eq!(q.used_today, attempt);
        assert_eq!(q.banked_charges, 2 - attempt);
    }
    assert_eq!(latest_snap.silver, start_silver + 16_000);
    // All safe-zone C-grade reward items & Lv1 gems MUST remain non-tradable (A+ redline!)
    assert!(latest_snap.artifacts.iter().all(|a| !a.tradable));
    assert!(latest_snap.gems.iter().all(|g| !g.tradable));

    // 3rd attempt on Day 100 MUST be blocked with DailyQuotaExhausted & zero silver gain!
    c.send_msg(&ClientMsg::Activity(ActivityCommand::StartDaoSparring))
        .await
        .unwrap();
    assert!(matches!(
        c.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::DailyQuotaExhausted,
            ..
        }
    ));
    let snap_check = AuthCharService::build_char_snapshot_at_day(
        &gw.state.db,
        &gw.state.data,
        init_snap.char_id,
        100,
    )
    .unwrap();
    assert_eq!(snap_check.silver, start_silver + 16_000);

    // Jump to Day 101 -> quota automatically resets, but wrong map (M06) is blocked!
    gw.state.daily.set_override_day(Some(101));
    c.send_msg(&ClientMsg::EnterMap {
        map_id: "M06".into(),
    })
    .await
    .unwrap();
    assert!(matches!(c.recv_msg().await.unwrap(), ServerMsg::MapEntered { .. }));
    c.send_msg(&ClientMsg::Activity(ActivityCommand::StartDaoSparring))
        .await
        .unwrap();
    assert!(matches!(
        c.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::BadRequest,
            ..
        }
    ));

    // Return to M01 on Day 101 -> succeeds again!
    c.send_msg(&ClientMsg::EnterMap {
        map_id: "M01".into(),
    })
    .await
    .unwrap();
    assert!(matches!(c.recv_msg().await.unwrap(), ServerMsg::MapEntered { .. }));
    c.send_msg(&ClientMsg::Activity(ActivityCommand::StartDaoSparring))
        .await
        .unwrap();
    assert!(matches!(
        c.recv_msg().await.unwrap(),
        ServerMsg::ActivityFeedback { .. }
    ));
    let day101_snap = match c.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => *s,
        other => panic!("expected CharSnapshot on day 101, got {other:?}"),
    };
    assert_eq!(day101_snap.silver, start_silver + 24_000);
    let q101 = day101_snap
        .daily_quotas
        .iter()
        .find(|q| q.activity_id == "dao_sparring")
        .unwrap();
    assert_eq!(q101.used_today, 1);
    assert_eq!(q101.banked_charges, 1);

    c.close().await;
    gw.shutdown();
}

#[test]
fn quota_prechecks_failure_semantics_taixu_banking_and_safe_zone_map_drops() {
    let db = Database::open_in_memory().unwrap();
    let data = GameData::load_embedded().unwrap();
    let daily = DailyQuotaService::new();
    daily.set_override_day(Some(10));

    let acc = AuthCharService::register(&db, "quota_u", "pw").unwrap();
    let (cid, _) =
        AuthCharService::create_character(&db, &data, acc, "配额修士", ClassId::Jishi).unwrap();

    // 1. PVP-only activities MUST reject safe map M01 with ActivityRequiresPvpMap
    let err_hex = daily
        .validate_entry(&db, &data, cid, "hexagram_trials", "M01", 5, 1)
        .unwrap_err();
    assert_eq!(err_hex.error_code(), GameErrorCode::ActivityRequiresPvpMap);

    let err_convoy = daily
        .validate_entry(&db, &data, cid, "spirit_convoy", "M03", 1, 1)
        .unwrap_err();
    assert_eq!(
        err_convoy.error_code(),
        GameErrorCode::ActivityRequiresPvpMap
    );

    // 2. Party size minimum enforced (five_peaks_purge requires >= 3)
    let err_party = daily
        .validate_entry(&db, &data, cid, "five_peaks_purge", "M01", 1, 1)
        .unwrap_err();
    assert_eq!(err_party.error_code(), GameErrorCode::BadRequest);
    assert!(daily
        .validate_entry(&db, &data, cid, "five_peaks_purge", "M01", 3, 1)
        .is_ok());

    // 3. Defeat on star_mansions (failure_consumes_quota = false) keeps all 3 charges
    let q_defeat_sm = db
        .with_immediate_tx(|tx| {
            DailyQuotaService::consume_quota_in_tx(tx, &data, cid, "star_mansions", 1, false, 10)
        })
        .unwrap();
    assert_eq!(q_defeat_sm.used_today, 0);
    assert_eq!(q_defeat_sm.banked_charges, 3);

    // 4. Taixu Labyrinth (daily_limit = 1, max_banked_charges = 2, failure_consumes_quota = true)
    // Day 10: consume 1 on defeat -> 0 left
    let q_tx_d10 = db
        .with_immediate_tx(|tx| {
            DailyQuotaService::consume_quota_in_tx(tx, &data, cid, "taixu_labyrinth", 1, false, 10)
        })
        .unwrap();
    assert_eq!(q_tx_d10.used_today, 1);
    assert_eq!(q_tx_d10.banked_charges, 0);

    // Skip Days 11, 12, 13 -> on Day 13 banked charges accumulate up to max_banked_charges == 2 (never 3!)
    let q_tx_d13 = daily
        .query_activity_quota(&db, &data, cid, "taixu_labyrinth", 13)
        .unwrap();
    assert_eq!(q_tx_d13.used_today, 0);
    assert_eq!(q_tx_d13.banked_charges, 2);

    // Consume both banked charges on Day 13 -> 3rd fails!
    db.with_immediate_tx(|tx| {
        DailyQuotaService::consume_quota_in_tx(tx, &data, cid, "taixu_labyrinth", 1, true, 13)?;
        DailyQuotaService::consume_quota_in_tx(tx, &data, cid, "taixu_labyrinth", 1, true, 13)?;
        Ok(())
    })
    .unwrap();
    let over = db
        .with_immediate_tx(|tx| {
            DailyQuotaService::consume_quota_in_tx(tx, &data, cid, "taixu_labyrinth", 1, true, 13)
        })
        .unwrap_err();
    assert_eq!(over.error_code(), GameErrorCode::DailyQuotaExhausted);

    // 5. Safe-zone regional drop bundles (M02..M05) grant exact regional gems/artifacts & obey A+ redline
    db.with_immediate_tx(|tx| {
        for map_id in ["M02", "M03", "M04", "M05"] {
            let summary = DailyQuotaService::grant_safe_zone_map_bundle_in_tx(
                tx, &data, cid, map_id, 2026_05,
            )?;
            assert!(!summary.is_empty());
        }
        Ok(())
    })
    .unwrap();
    let snap = AuthCharService::build_char_snapshot_at_day(&db, &data, cid, 13).unwrap();
    assert!(snap
        .gems
        .iter()
        .any(|g| g.gem_kind == GemKind::Changsheng && g.count >= 3 && !g.tradable));
    assert!(snap
        .gems
        .iter()
        .any(|g| g.gem_kind == GemKind::Xuantie && g.count >= 3 && !g.tradable));
    assert!(snap
        .gems
        .iter()
        .any(|g| g.gem_kind == GemKind::Biyu && g.count >= 3 && !g.tradable));
    assert!(snap
        .artifacts
        .iter()
        .any(|a| a.artifact_id == "art_xuanjia_shield" && !a.tradable));
    assert!(snap
        .artifacts
        .iter()
        .any(|a| a.artifact_id == "art_ganlin_chalice" && !a.tradable));
}

#[test]
fn concurrent_twelve_threads_cannot_bypass_daily_quota_limit() {
    let db_path = temp_db_path("race_daily");
    let db = Database::open(&db_path).unwrap();
    let data = Arc::new(GameData::load_embedded().unwrap());
    let daily = Arc::new(DailyQuotaService::new());
    daily.set_override_day(Some(500));

    let acc = AuthCharService::register(&db, "racer_u", "pw").unwrap();
    let (cid, init_snap) =
        AuthCharService::create_character(&db, &data, acc, "并发刷子", ClassId::Xuanlei).unwrap();

    let mut handles = Vec::new();
    for _ in 0..12 {
        let h_db = db.open_independent_handle().unwrap();
        let h_data = data.clone();
        let h_daily = daily.clone();
        handles.push(std::thread::spawn(move || {
            h_daily.execute_dao_sparring(&h_db, &h_data, cid, "M01", true)
        }));
    }

    let mut ok_count = 0usize;
    let mut exhausted_count = 0usize;
    for h in handles {
        match h.join().unwrap() {
            Ok(_) => ok_count += 1,
            Err(e) if e.error_code() == GameErrorCode::DailyQuotaExhausted => exhausted_count += 1,
            Err(other) => panic!("unexpected concurrent error: {other:?}"),
        }
    }
    assert_eq!(ok_count, 2, "EXACTLY 2 daily clears permitted!");
    assert_eq!(exhausted_count, 10, "10 excess concurrent attempts rejected!");

    let final_snap = AuthCharService::build_char_snapshot_at_day(&db, &data, cid, 500).unwrap();
    assert_eq!(final_snap.silver, init_snap.silver + 16_000);

    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}
