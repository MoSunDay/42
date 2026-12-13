use game_data::{ClassId, GameData};
use game_server::auth::AuthCharService;
use game_server::daily::DailyQuotaService;
use game_server::db::Database;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use game_server::taixu::{
    TaixuBoard, TaixuLabyrinthManager, TaixuRunView, TaixuTileKind, VisibleTile, TAIXU_GRID_SIZE,
    TAIXU_MAX_STEPS,
};
use shared_proto::{ActivityCommand, ClientMsg, GameErrorCode, ServerMsg};

#[test]
fn hundred_procedural_12x12_boards_guarantee_boss_connectivity_and_fog_of_war() {
    for seed in 1..=100u64 {
        let board = TaixuBoard::generate(seed * 7919);
        assert_eq!(board.width as usize, TAIXU_GRID_SIZE);
        assert_eq!(board.height as usize, TAIXU_GRID_SIZE);
        assert_eq!(board.tile_at(0, 0), Some(TaixuTileKind::Start));
        assert_eq!(
            board.tile_at(board.boss_pos.0, board.boss_pos.1),
            Some(TaixuTileKind::FloorBoss)
        );
        assert!(
            board.is_boss_reachable_within_steps(TAIXU_MAX_STEPS),
            "seed {seed} produced unreachable Boss!"
        );
        let vis = board.visible_grid();
        assert_eq!(vis.len(), TAIXU_GRID_SIZE * TAIXU_GRID_SIZE);
        assert_eq!(vis[0], VisibleTile::Revealed(TaixuTileKind::Start));
        // Far corner (11, 11) MUST still be fogged at start!
        assert_eq!(
            vis[(TAIXU_GRID_SIZE - 1) * TAIXU_GRID_SIZE + (TAIXU_GRID_SIZE - 1)],
            VisibleTile::Fogged
        );
    }
}

#[test]
fn taixu_banked_quota_1_per_day_max_2_heuristic_auto_explore_and_artifact_recharge_supply() {
    let db = Database::open_in_memory().unwrap();
    let data = GameData::load_embedded().unwrap();
    let daily = DailyQuotaService::new();
    daily.set_override_day(Some(10));
    let mgr = TaixuLabyrinthManager::new();

    let acc = AuthCharService::register(&db, "taixu_pro", "pw").unwrap();
    let (cid, init_snap) =
        AuthCharService::create_character(&db, &data, acc, "太虚行者", ClassId::Lingxu).unwrap();
    let initial_artifacts = init_snap.artifacts.len();

    // 1. Wrong map (M06) rejected cleanly
    assert_eq!(
        mgr.enter_labyrinth(&db, &data, &daily, cid, "M06", 101)
            .unwrap_err()
            .error_code(),
        GameErrorCode::BadRequest
    );

    // 2. Day 10: Enter on M02 -> run heuristic auto-explorer to 25-step forced settlement!
    let (view, quota) = mgr
        .enter_labyrinth(&db, &data, &daily, cid, "M02", 20_26_31)
        .unwrap();
    assert_eq!(view.steps_remaining, TAIXU_MAX_STEPS);
    assert_eq!(quota.unwrap().banked_charges, 0);
    // Serializable JSON view check for client / xianmeng-cli
    let json = serde_json::to_string(&view).unwrap();
    let roundtrip: TaixuRunView = serde_json::from_str(&json).unwrap();
    assert_eq!(roundtrip.run_id, view.run_id);

    let outcome = mgr.auto_explore_to_completion(&db, &data, cid).unwrap();
    assert!(outcome.settled_and_exited);
    assert_eq!(outcome.run_view.steps_remaining, 0);
    assert!(outcome.run_view.boss_defeated);
    assert_eq!(mgr.active_run_count(), 0);

    let after_d10 = AuthCharService::build_char_snapshot_at_day(&db, &data, cid, 10).unwrap();
    assert_eq!(after_d10.silver, init_snap.silver + 26_000);
    assert!(
        after_d10.artifacts.len() >= initial_artifacts + 3,
        "Taixu Boss clear must supply >= 3 recharge artifact copies!"
    );

    // 2nd entry on Day 10 blocked!
    assert_eq!(
        mgr.enter_labyrinth(&db, &data, &daily, cid, "M01", 102)
            .unwrap_err()
            .error_code(),
        GameErrorCode::DailyQuotaExhausted
    );

    // 3. Skip Days 11, 12, 13 -> Day 13 has EXACTLY 2 banked charges (never 3!)
    daily.set_override_day(Some(13));
    for run_idx in 0..2u64 {
        let (_, q) = mgr
            .enter_labyrinth(&db, &data, &daily, cid, "M01", 300 + run_idx)
            .unwrap();
        assert_eq!(q.unwrap().banked_charges, (1 - run_idx) as u16);
        let res = mgr.auto_explore_to_completion(&db, &data, cid).unwrap();
        assert!(res.settled_and_exited);
    }
    // 3rd run on Day 13 blocked!
    assert_eq!(
        mgr.enter_labyrinth(&db, &data, &daily, cid, "M01", 399)
            .unwrap_err()
            .error_code(),
        GameErrorCode::DailyQuotaExhausted
    );
}

#[tokio::test]
async fn ws_taixu_labyrinth_step_by_step_enforces_adjacency_and_25_step_forced_settlement() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    gw.state.daily.set_override_day(Some(600));

    let mut c = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    c.send_msg(&ClientMsg::Register {
        username: "ws_taixu".into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    assert!(matches!(c.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));
    c.send_msg(&ClientMsg::CreateChar {
        name: "秘境探索者".into(),
        class_id: ClassId::Xuanlei,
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

    // 1. Enter Taixu Labyrinth over WS
    c.send_msg(&ClientMsg::Activity(ActivityCommand::EnterTaixuLabyrinth))
        .await
        .unwrap();
    let view: TaixuRunView = match c.recv_msg().await.unwrap() {
        ServerMsg::ActivityFeedback {
            activity_id,
            rewards_summary,
            ..
        } => {
            assert_eq!(activity_id, "taixu_labyrinth");
            serde_json::from_str(&rewards_summary[0]).unwrap()
        }
        other => panic!("expected ActivityFeedback on enter, got {other:?}"),
    };
    assert!(matches!(c.recv_msg().await.unwrap(), ServerMsg::CharSnapshot(_)));
    assert_eq!(view.steps_remaining, TAIXU_MAX_STEPS);

    // 2. Teleport jump (0,0) -> (5,5) rejected cleanly!
    c.send_msg(&ClientMsg::Activity(ActivityCommand::TaixuLabyrinthStep {
        x: 5,
        y: 5,
    }))
    .await
    .unwrap();
    assert!(matches!(
        c.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::BadRequest,
            ..
        }
    ));

    // 3. Pick a guaranteed walkable neighbor of (0,0) (either (1,0) or (0,1)) and oscillate 25 steps
    //    until forced settlement at step 0!
    let first_step = if view.visible_grid[1] != VisibleTile::Revealed(TaixuTileKind::Wall) {
        (1u8, 0u8)
    } else {
        (0u8, 1u8)
    };

    let mut final_snap = None;
    for step_idx in 0..TAIXU_MAX_STEPS {
        let (tx, ty) = if step_idx % 2 == 0 {
            first_step
        } else {
            (0u8, 0u8)
        };
        c.send_msg(&ClientMsg::Activity(ActivityCommand::TaixuLabyrinthStep {
            x: tx,
            y: ty,
        }))
        .await
        .unwrap();
        match c.recv_msg().await.unwrap() {
            ServerMsg::ActivityFeedback {
                activity_id,
                rewards_summary,
                ..
            } => {
                assert_eq!(activity_id, "taixu_labyrinth");
                if step_idx + 1 == TAIXU_MAX_STEPS {
                    assert!(!rewards_summary.is_empty());
                }
            }
            other => panic!("expected ActivityFeedback on step {step_idx}, got {other:?}"),
        }
        if step_idx + 1 == TAIXU_MAX_STEPS {
            match c.recv_msg().await.unwrap() {
                ServerMsg::CharSnapshot(s) => final_snap = Some(*s),
                other => panic!("expected final CharSnapshot on forced settlement, got {other:?}"),
            }
        }
    }

    let snap = final_snap.unwrap();
    assert!(snap.silver > init_snap.silver);
    assert!(snap.artifacts.len() >= init_snap.artifacts.len() + 2);
    assert_eq!(gw.state.taixu.active_run_count(), 0);

    c.close().await;
    gw.shutdown();
}
