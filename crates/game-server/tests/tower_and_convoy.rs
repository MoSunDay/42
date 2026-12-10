use game_data::{ClassId, GemKind};
use game_server::auth::AuthCharService;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use game_server::tower_convoy::{ConvoyStatus, CONVOY_DEFAULT_TIMEOUT_MS};
use shared_proto::{
    ActivityCommand, AgentEventKind, BattleContext, ClientMsg, GameErrorCode, ServerMsg,
};

async fn create_ws_char(
    addr: std::net::SocketAddr,
    username: &str,
    name: &str,
    class_id: ClassId,
) -> (WsBinaryClient, u64) {
    let mut c = WsBinaryClient::connect(addr).await.unwrap();
    c.send_msg(&ClientMsg::Register {
        username: username.into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    assert!(matches!(c.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));
    c.send_msg(&ClientMsg::CreateChar {
        name: name.into(),
        class_id,
    })
    .await
    .unwrap();
    let cid = match c.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => s.char_id,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };
    (c, cid)
}

#[tokio::test]
async fn ws_nine_heavens_tower_separates_first_clear_progression_from_daily_10_floor_cap() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    gw.state.daily.set_override_day(Some(900));

    let (mut c, cid) =
        create_ws_char(gw.local_addr, "tower_climber", "问道剑修", ClassId::Tianjian).await;

    c.send_msg(&ClientMsg::EnterMap {
        map_id: "M01".into(),
    })
    .await
    .unwrap();
    assert!(matches!(c.recv_msg().await.unwrap(), ServerMsg::MapEntered { .. }));

    // 1. Skipping straight to Floor 5 before clearing Floors 1..4 rejected!
    c.send_msg(&ClientMsg::Activity(
        ActivityCommand::EnterNineHeavensTower { floor: 5 },
    ))
    .await
    .unwrap();
    assert!(matches!(
        c.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::BadRequest,
            ..
        }
    ));

    // 2. Climb Floors 1..=5 (including REAL Floor 5 Guardian BossScript!) via WS -> ZERO daily quota spent!
    for f in 1..=5u8 {
        c.send_msg(&ClientMsg::Activity(
            ActivityCommand::EnterNineHeavensTower { floor: f },
        ))
        .await
        .unwrap();
        match c.recv_msg().await.unwrap() {
            ServerMsg::ActivityFeedback {
                activity_id,
                summary,
                ..
            } => {
                assert_eq!(activity_id, "nine_heavens_tower");
                assert!(summary.contains("首通成功"), "expected first-clear msg: {summary}");
            }
            other => panic!("expected ActivityFeedback on floor {f}, got {other:?}"),
        }
        let snap = match c.recv_msg().await.unwrap() {
            ServerMsg::CharSnapshot(s) => *s,
            other => panic!("expected CharSnapshot on floor {f}, got {other:?}"),
        };
        let q = snap
            .daily_quotas
            .iter()
            .find(|q| q.activity_id == "nine_heavens_tower")
            .unwrap();
        assert_eq!(
            q.used_today, 0,
            "first-clear climb MUST NOT consume the daily 10-floor farming quota!"
        );
        assert_eq!(q.banked_charges, 10);
    }
    assert_eq!(gw.state.tower.highest_floor(&gw.state.db, cid), 5);

    // 3. Farm cleared Floor 5 exactly 10 times -> consumes all 10 daily farming quotas!
    for i in 1..=10u16 {
        let out = gw
            .state
            .tower
            .challenge_floor(
                &gw.state.db,
                &gw.state.data,
                &gw.state.daily,
                cid,
                "M01",
                5,
                Some(true),
                5000 + i as u64,
            )
            .unwrap();
        assert!(!out.is_first_clear && out.victory);
        assert_eq!(out.updated_quota.unwrap().used_today, i);
    }

    // 4. 11th daily farming clear on same day MUST fail with DailyQuotaExhausted!
    c.send_msg(&ClientMsg::Activity(
        ActivityCommand::EnterNineHeavensTower { floor: 5 },
    ))
    .await
    .unwrap();
    assert!(matches!(
        c.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::DailyQuotaExhausted,
            ..
        }
    ));

    // 5. Even with 0 daily farming quota left, pushing to NEW Floor 6 (first-clear) STILL succeeds!
    let f6 = gw
        .state
        .tower
        .challenge_floor(
            &gw.state.db,
            &gw.state.data,
            &gw.state.daily,
            cid,
            "M01",
            6,
            Some(true),
            6006,
        )
        .unwrap();
    assert!(f6.is_first_clear && f6.victory && f6.highest_floor_now == 6);

    c.close().await;
    gw.shutdown();
}

#[tokio::test]
async fn pvp_spirit_convoy_conqueror_immunity_raid_battle_split_timeout_and_daily_3_cap() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    gw.state.daily.set_override_day(Some(950));

    let (mut owner, cid_owner) =
        create_ws_char(gw.local_addr, "cv_owner", "剑冢护舟使", ClassId::Tianjian).await;
    let (mut rival, cid_rival) =
        create_ws_char(gw.local_addr, "cv_rival", "劫舟煞客", ClassId::Xuanlei).await;

    // Seed Guild 1 (owns M06 苍莽剑冢) & Guild 2
    gw.state
        .db
        .with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO guilds (guild_id, name, leader_char_id, created_at) VALUES (1, '九霄仙盟', ?1, 1000)",
                [cid_owner as i64],
            )?;
            tx.execute(
                "INSERT INTO guilds (guild_id, name, leader_char_id, created_at) VALUES (2, '赤煞盟', ?1, 1000)",
                [cid_rival as i64],
            )?;
            tx.execute(
                "UPDATE characters SET guild_id = 1 WHERE char_id = ?1",
                [cid_owner as i64],
            )?;
            tx.execute(
                "UPDATE characters SET guild_id = 2 WHERE char_id = ?1",
                [cid_rival as i64],
            )?;
            Ok(())
        })
        .unwrap();
    gw.state
        .world
        .set_map_owner(
            Some(&gw.state.db),
            "M06",
            Some(1),
            Some("九霄仙盟".into()),
            1,
        )
        .unwrap();

    // 1. Safe map M01 convoy MUST be rejected with ActivityRequiresPvpMap!
    owner
        .send_msg(&ClientMsg::Activity(ActivityCommand::StartSpiritConvoy {
            map_id: "M01".into(),
        }))
        .await
        .unwrap();
    assert!(matches!(
        owner.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::ActivityRequiresPvpMap,
            ..
        }
    ));

    // Move both players onto PVP map M06
    for c in [&mut owner, &mut rival] {
        c.send_msg(&ClientMsg::EnterMap {
            map_id: "M06".into(),
        })
        .await
        .unwrap();
        loop {
            if matches!(c.recv_msg().await.unwrap(), ServerMsg::MapEntered { .. }) {
                break;
            }
        }
    }

    // 2. Owner starts convoy #1 on M06 via WS -> Rival attempting to raid is STRICTLY BLOCKED!
    owner
        .send_msg(&ClientMsg::Activity(ActivityCommand::StartSpiritConvoy {
            map_id: "M06".into(),
        }))
        .await
        .unwrap();
    let owner_convoy_id: u64 = loop {
        match owner.recv_msg().await.unwrap() {
            ServerMsg::ActivityFeedback {
                activity_id,
                rewards_summary,
                ..
            } => {
                assert_eq!(activity_id, "spirit_convoy");
                let id_str = rewards_summary[0].strip_prefix("convoy_id:").unwrap();
                break id_str.parse::<u64>().unwrap();
            }
            ServerMsg::AoiSync { .. } => continue,
            other => panic!("expected ActivityFeedback for convoy start, got {other:?}"),
        }
    };
    assert!(matches!(owner.recv_msg().await.unwrap(), ServerMsg::CharSnapshot(_)));

    // Rival tries to raid map-owner's convoy -> TargetIsMapOwnerProtected (100% raid immunity!)
    let now = game_server::db::now_unix_ms();
    assert_eq!(
        gw.state.convoys.attempt_raid_convoy(
            &gw.state.db,
            &gw.state.data,
            &gw.state.world,
            &gw.state.sessions,
            &gw.state.pvp,
            cid_rival,
            owner_convoy_id,
            now,
            950,
        ),
        Err(GameErrorCode::TargetIsMapOwnerProtected)
    );

    // Owner arrives cleanly -> +15% conqueror bonus silver (48,000 * 1.15 = 55,200) + M06 Chiyang gem!
    let owner_silver_before = gw
        .state
        .db
        .get_character(cid_owner as i64)
        .unwrap()
        .unwrap()
        .silver as u64;
    let owner_done = gw
        .state
        .convoys
        .complete_convoy(
            &gw.state.db,
            &gw.state.data,
            &gw.state.world,
            owner_convoy_id,
            now + 10_000,
            777,
        )
        .unwrap();
    assert!(!owner_done.escort_rewards.is_empty());
    let owner_snap =
        AuthCharService::build_char_snapshot_at_day(&gw.state.db, &gw.state.data, cid_owner, 950)
            .unwrap();
    assert_eq!(owner_snap.silver, owner_silver_before + 55_200);
    assert!(owner_snap
        .gems
        .iter()
        .any(|g| g.gem_kind == GemKind::Chiyang && g.level >= 4));

    // 3. Rival starts convoy #2 on M06 -> Owner raids Rival's convoy -> LIVE BattleContext::PvpWild + Ambush!
    let (rival_convoy, _) = gw
        .state
        .convoys
        .start_convoy(
            &gw.state.db,
            &gw.state.data,
            &gw.state.daily,
            &gw.state.world,
            cid_rival,
            "M06",
            now,
            CONVOY_DEFAULT_TIMEOUT_MS,
        )
        .unwrap();
    assert_eq!(gw.state.convoys.list_active_convoys(Some("M06")).len(), 1);

    let raid_battle = gw
        .state
        .convoys
        .attempt_raid_convoy(
            &gw.state.db,
            &gw.state.data,
            &gw.state.world,
            &gw.state.sessions,
            &gw.state.pvp,
            cid_owner,
            rival_convoy.convoy_id,
            now + 5_000,
            950,
        )
        .unwrap();
    assert_eq!(
        raid_battle.context,
        BattleContext::PvpWild {
            map_id: "M06".into()
        }
    );

    // Verify raided escort receives BattleStart AND AgentAlert::Ambush over WS!
    let mut got_start = false;
    let mut got_ambush = false;
    while !(got_start && got_ambush) {
        match rival.recv_msg().await.unwrap() {
            ServerMsg::BattleStart(_) => got_start = true,
            ServerMsg::AgentAlert {
                kind: AgentEventKind::Ambush,
                ..
            } => got_ambush = true,
            ServerMsg::AoiSync { .. } => {}
            other => panic!("unexpected msg on raided escort: {other:?}"),
        }
    }

    // Settle raid victory for raider -> 40% silver (19,200) to raider + 60% silver (28,800) to escort!
    let raider_before = gw
        .state
        .db
        .get_character(cid_owner as i64)
        .unwrap()
        .unwrap()
        .silver as u64;
    let escort_before = gw
        .state
        .db
        .get_character(cid_rival as i64)
        .unwrap()
        .unwrap()
        .silver as u64;
    let raid_settle = gw
        .state
        .convoys
        .settle_raid_outcome(&gw.state.db, &gw.state.data, rival_convoy.convoy_id, true)
        .unwrap()
        .unwrap();
    assert!(!raid_settle.raider_rewards.is_empty());
    assert_eq!(
        gw.state.db.get_character(cid_owner as i64).unwrap().unwrap().silver as u64,
        raider_before + 19_200
    );
    assert_eq!(
        gw.state.db.get_character(cid_rival as i64).unwrap().unwrap().silver as u64,
        escort_before + 28_800
    );

    // 4. Timeout check: convoy #2 for owner expires cleanly with zero reward; #3 completes; #4 blocked by 3/day cap!
    let (timed_out_cv, _) = gw
        .state
        .convoys
        .start_convoy(
            &gw.state.db,
            &gw.state.data,
            &gw.state.daily,
            &gw.state.world,
            cid_owner,
            "M07",
            now,
            5_000,
        )
        .unwrap();
    assert_eq!(
        gw.state
            .convoys
            .complete_convoy(
                &gw.state.db,
                &gw.state.data,
                &gw.state.world,
                timed_out_cv.convoy_id,
                now + 10_000,
                888,
            )
            .unwrap_err()
            .error_code(),
        GameErrorCode::BadRequest
    );
    assert_eq!(
        gw.state
            .convoys
            .get_convoy(timed_out_cv.convoy_id)
            .unwrap()
            .status,
        ConvoyStatus::TimedOut
    );

    // 3rd convoy for owner on same day succeeds, 4th rejected with DailyQuotaExhausted!
    let (cv3, q3) = gw
        .state
        .convoys
        .start_convoy(
            &gw.state.db,
            &gw.state.data,
            &gw.state.daily,
            &gw.state.world,
            cid_owner,
            "M08",
            now + 12_000,
            CONVOY_DEFAULT_TIMEOUT_MS,
        )
        .unwrap();
    assert_eq!(q3.used_today, 3);
    gw.state
        .convoys
        .complete_convoy(
            &gw.state.db,
            &gw.state.data,
            &gw.state.world,
            cv3.convoy_id,
            now + 20_000,
            999,
        )
        .unwrap();

    assert_eq!(
        gw.state
            .convoys
            .start_convoy(
                &gw.state.db,
                &gw.state.data,
                &gw.state.daily,
                &gw.state.world,
                cid_owner,
                "M08",
                now + 25_000,
                CONVOY_DEFAULT_TIMEOUT_MS,
            )
            .unwrap_err()
            .error_code(),
        GameErrorCode::DailyQuotaExhausted
    );

    owner.close().await;
    rival.close().await;
    gw.shutdown();
}
