use game_data::{ClassId, GameData};
use game_server::auth::AuthCharService;
use game_server::daily::DailyQuotaService;
use game_server::db::Database;
use game_server::five_peaks::FivePeaksManager;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{ActivityCommand, ClientMsg, GameErrorCode, ServerMsg};

#[test]
fn five_peaks_instance_lifecycle_resume_anti_abandon_farm_and_exact_42k_rewards() {
    let db = Database::open_in_memory().unwrap();
    let data = GameData::load_embedded().unwrap();
    let daily = DailyQuotaService::new();
    daily.set_override_day(Some(300));
    let mgr = FivePeaksManager::new();

    let acc = AuthCharService::register(&db, "peaks_lead", "pw").unwrap();
    let (cid, init_snap) =
        AuthCharService::create_character(&db, &data, acc, "诛邪队长", ClassId::Tianjian).unwrap();

    // 1. Preconditions: wrong map & party < 3 rejected
    assert_eq!(
        mgr.enter_or_resume(&db, &data, &daily, cid, "M06", vec![cid, 2, 3])
            .unwrap_err()
            .error_code(),
        GameErrorCode::BadRequest
    );
    assert_eq!(
        mgr.enter_or_resume(&db, &data, &daily, cid, "M01", vec![cid])
            .unwrap_err()
            .error_code(),
        GameErrorCode::BadRequest
    );

    // 2. Enter instance on M01 -> clear Stage 1 & Stage 2 (per-stage checkpoints!)
    let inst = mgr
        .enter_or_resume(&db, &data, &daily, cid, "M01", vec![cid, 2, 3])
        .unwrap();
    assert_eq!(inst.current_stage, 1);
    assert_eq!(mgr.active_instance_count(), 1);

    let s1 = mgr
        .challenge_current_stage(&db, &data, &daily, inst.instance_id, Some(true), 1001)
        .unwrap();
    assert!(s1.victory && !s1.dungeon_completed && s1.stage == 1);
    let s2 = mgr
        .challenge_current_stage(&db, &data, &daily, inst.instance_id, Some(true), 1002)
        .unwrap();
    assert!(s2.victory && !s2.dungeon_completed && s2.stage == 2);

    // 3. Stage 3 defeat keeps stage at 3 & consumes 0 daily quota
    let s3_fail = mgr
        .challenge_current_stage(&db, &data, &daily, inst.instance_id, Some(false), 1003)
        .unwrap();
    assert!(!s3_fail.victory && s3_fail.stage == 3 && s3_fail.updated_quota.is_none());

    // 4. Disconnect & resume -> exact same instance_id at stage 3 with cleared [1, 2]!
    let resumed = mgr
        .enter_or_resume(&db, &data, &daily, cid, "M01", vec![cid, 2, 3])
        .unwrap();
    assert_eq!(resumed.instance_id, inst.instance_id);
    assert_eq!(resumed.current_stage, 3);
    assert_eq!(resumed.cleared_stages, vec![1, 2]);

    // 5. Anti-abandon-farm exploit check: abandoning & re-entering CANNOT replay Stages 1..2 for extra loot!
    assert!(mgr.abandon_instance(cid));
    assert_eq!(mgr.active_instance_count(), 0);
    let fresh = mgr
        .enter_or_resume(&db, &data, &daily, cid, "M01", vec![cid, 2, 3])
        .unwrap();
    assert_ne!(fresh.instance_id, inst.instance_id);
    assert_eq!(fresh.current_stage, 3);
    assert_eq!(fresh.cleared_stages, vec![1, 2]);

    // 6. Clear Stages 3, 4, 5 -> instance cleanly destroyed, exact +42,000 silver, >= 6 enlightenment stones!
    for stg in 3..=5u8 {
        let out = mgr
            .challenge_current_stage(
                &db,
                &data,
                &daily,
                fresh.instance_id,
                Some(true),
                2000 + stg as u64,
            )
            .unwrap();
        assert!(out.victory && out.stage == stg);
        if stg == 5 {
            assert!(out.dungeon_completed);
            let q = out.updated_quota.unwrap();
            assert_eq!(q.used_today, 1);
            assert_eq!(q.banked_charges, 0);
        }
    }
    assert_eq!(mgr.active_instance_count(), 0);

    let after = AuthCharService::build_char_snapshot_at_day(&db, &data, cid, 300).unwrap();
    assert_eq!(after.silver, init_snap.silver + 42_000);

    // Verify >= 6 enlightenment stones granted in inventory_stacks
    let stone_total: i64 = db
        .with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT COALESCE(SUM(count), 0) FROM inventory_stacks
                 WHERE owner_char_id = ?1 AND item_kind = 'enlightenment_stone'",
                [cid as i64],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(stone_total, 6); // 1 each on stages 1..4 + 2 on stage 5!

    // 7. Re-entering on Day 300 blocked with DailyQuotaExhausted; Day 301 allowed cleanly!
    assert_eq!(
        mgr.enter_or_resume(&db, &data, &daily, cid, "M01", vec![cid, 2, 3])
            .unwrap_err()
            .error_code(),
        GameErrorCode::DailyQuotaExhausted
    );
    daily.set_override_day(Some(301));
    let next_day = mgr
        .enter_or_resume(&db, &data, &daily, cid, "M01", vec![cid, 2, 3])
        .unwrap();
    assert_eq!(next_day.current_stage, 1);
}

#[tokio::test]
async fn ws_enter_five_peaks_executes_all_five_real_boss_script_stages_and_enforces_daily_cap() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    gw.state.daily.set_override_day(Some(400));

    let mut c = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    c.send_msg(&ClientMsg::Register {
        username: "ws_five_peaks".into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    assert!(matches!(c.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));
    c.send_msg(&ClientMsg::CreateChar {
        name: "五岳破阵师".into(),
        class_id: ClassId::Jishi,
    })
    .await
    .unwrap();
    let init_snap = match c.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => *s,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };

    c.send_msg(&ClientMsg::EnterMap {
        map_id: "M01".into(),
    })
    .await
    .unwrap();
    assert!(matches!(c.recv_msg().await.unwrap(), ServerMsg::MapEntered { .. }));

    // 1st run executes all 5 real BossScript stages (东岳双煞 / 西岳奇偶 / 南岳控怒 / 北岳噬灵 / 中岳五岳魔尊)!
    c.send_msg(&ClientMsg::Activity(ActivityCommand::EnterFivePeaks))
        .await
        .unwrap();

    let mut got_feedback = false;
    let mut final_snap = None;
    while !(got_feedback && final_snap.is_some()) {
        match c.recv_msg().await.unwrap() {
            ServerMsg::ActivityFeedback {
                activity_id,
                summary,
                rewards_summary,
            } => {
                assert_eq!(activity_id, "five_peaks_purge");
                assert!(summary.contains("5 关全通"), "unexpected summary: {summary}");
                assert!(rewards_summary.len() >= 10);
                got_feedback = true;
            }
            ServerMsg::AgentAlert { .. } => {}
            ServerMsg::CharSnapshot(s) => {
                final_snap = Some(*s);
            }
            other => panic!("unexpected msg during WS EnterFivePeaks: {other:?}"),
        }
    }
    let snap = final_snap.unwrap();
    assert_eq!(snap.silver, init_snap.silver + 42_000);
    let q = snap
        .daily_quotas
        .iter()
        .find(|q| q.activity_id == "five_peaks_purge")
        .unwrap();
    assert_eq!(q.used_today, 1);
    assert_eq!(q.banked_charges, 0);
    assert_eq!(gw.state.five_peaks.active_instance_count(), 0);

    // 2nd run on same day MUST fail with DailyQuotaExhausted!
    c.send_msg(&ClientMsg::Activity(ActivityCommand::EnterFivePeaks))
        .await
        .unwrap();
    assert!(matches!(
        c.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::DailyQuotaExhausted,
            ..
        }
    ));

    c.close().await;
    gw.shutdown();
}
