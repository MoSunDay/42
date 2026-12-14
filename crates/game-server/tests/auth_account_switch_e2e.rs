//! Regression suite for account logout & account switching (`A -> logout -> B -> logout -> A`):
//! - Prevents same-WebSocket `DuplicateLogin` self-kick on re-login or re-resume
//! - Releases prior account session & world entity cleanly when switching accounts on the same WS
//! - Preserves cross-WebSocket `DuplicateLogin` security kick redline

use std::time::Duration;

use game_data::ClassId;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{ClientMsg, GameErrorCode, ServerMsg};

async fn expect_login_ok(c: &mut WsBinaryClient, expected_has_char: bool) -> String {
    match c.recv_msg().await.expect("expected LoginOk frame") {
        ServerMsg::LoginOk {
            session_token,
            has_char,
        } => {
            assert_eq!(has_char, expected_has_char, "unexpected has_char flag");
            session_token
        }
        other => panic!("expected ServerMsg::LoginOk, got {other:?}"),
    }
}

async fn expect_char_snapshot_id(c: &mut WsBinaryClient) -> u64 {
    match c.recv_msg().await.expect("expected CharSnapshot frame") {
        ServerMsg::CharSnapshot(snap) => snap.char_id,
        other => panic!("expected ServerMsg::CharSnapshot, got {other:?}"),
    }
}

#[tokio::test]
async fn same_ws_relogin_same_account_does_not_self_kick() {
    let gw = RunningGateway::start(GatewayConfig {
        allow_auto_register_on_login: true,
        ..Default::default()
    })
    .await
    .unwrap();
    let mut c = WsBinaryClient::connect(gw.local_addr).await.unwrap();

    c.send_msg(&ClientMsg::Login {
        username: "relogin_same_a".into(),
        password: "pw1".into(),
    })
    .await
    .unwrap();
    let tok1 = expect_login_ok(&mut c, false).await;
    assert_eq!(gw.state.sessions.online_count(), 1);
    assert_eq!(gw.state.sessions.total_sessions(), 1);

    // Re-login the exact same account on the same WS (e.g. after returning to Login screen)
    c.send_msg(&ClientMsg::Login {
        username: "relogin_same_a".into(),
        password: "pw1".into(),
    })
    .await
    .unwrap();
    let tok2 = expect_login_ok(&mut c, false).await;
    assert_ne!(tok1, tok2, "fresh login should rotate session token");
    assert_eq!(gw.state.sessions.online_count(), 1);
    assert_eq!(gw.state.sessions.total_sessions(), 1);

    // Same-WS ResumeSession must also succeed without kicking itself
    c.send_msg(&ClientMsg::ResumeSession { token: tok2 })
        .await
        .unwrap();
    let _tok3 = expect_login_ok(&mut c, false).await;
    assert_eq!(gw.state.sessions.online_count(), 1);
    assert_eq!(gw.state.sessions.total_sessions(), 1);
}

#[tokio::test]
async fn same_ws_switch_account_a_to_b_to_a_releases_prior_session_and_world_entity() {
    let gw = RunningGateway::start(GatewayConfig {
        allow_auto_register_on_login: true,
        ..Default::default()
    })
    .await
    .unwrap();
    let mut c = WsBinaryClient::connect(gw.local_addr).await.unwrap();

    // 1. Login A (no char) -> switch to B (no char) -> switch back to A (no char)
    c.send_msg(&ClientMsg::Login {
        username: "switch_a".into(),
        password: "pw1".into(),
    })
    .await
    .unwrap();
    let _ = expect_login_ok(&mut c, false).await;
    assert_eq!(gw.state.sessions.online_count(), 1);
    assert_eq!(gw.state.sessions.total_sessions(), 1);

    c.send_msg(&ClientMsg::Login {
        username: "switch_b".into(),
        password: "pw2".into(),
    })
    .await
    .unwrap();
    let _ = expect_login_ok(&mut c, false).await;
    assert_eq!(
        gw.state.sessions.online_count(),
        1,
        "Account A must not remain online after switching to Account B"
    );
    assert_eq!(gw.state.sessions.total_sessions(), 1);

    c.send_msg(&ClientMsg::Login {
        username: "switch_a".into(),
        password: "pw1".into(),
    })
    .await
    .unwrap();
    let _ = expect_login_ok(&mut c, false).await;
    assert_eq!(gw.state.sessions.online_count(), 1);
    assert_eq!(gw.state.sessions.total_sessions(), 1);

    // 2. Create character on A & enter M01
    c.send_msg(&ClientMsg::CreateChar {
        name: "切换剑修甲".into(),
        class_id: ClassId::Tianjian,
    })
    .await
    .unwrap();
    let cid_a = expect_char_snapshot_id(&mut c).await;

    c.send_msg(&ClientMsg::EnterMap {
        map_id: "M01".into(),
    })
    .await
    .unwrap();
    assert!(matches!(
        c.recv_msg().await.unwrap(),
        ServerMsg::MapEntered { .. }
    ));
    assert!(gw.state.world.get_entity(cid_a).is_some());

    // 3. Switch directly to B on same WS -> A must leave world cleanly, B logs in cleanly
    c.send_msg(&ClientMsg::Login {
        username: "switch_b".into(),
        password: "pw2".into(),
    })
    .await
    .unwrap();
    let _ = expect_login_ok(&mut c, false).await;
    assert!(
        gw.state.world.get_entity(cid_a).is_none(),
        "Account A entity must leave world when switching to Account B"
    );
    assert_eq!(gw.state.sessions.online_count(), 1);
    assert_eq!(gw.state.sessions.total_sessions(), 1);

    // 4. Create character on B & enter M01
    c.send_msg(&ClientMsg::CreateChar {
        name: "切换法修乙".into(),
        class_id: ClassId::Xuanlei,
    })
    .await
    .unwrap();
    let cid_b = expect_char_snapshot_id(&mut c).await;
    assert_ne!(cid_a, cid_b);

    c.send_msg(&ClientMsg::EnterMap {
        map_id: "M01".into(),
    })
    .await
    .unwrap();
    assert!(matches!(
        c.recv_msg().await.unwrap(),
        ServerMsg::MapEntered { .. }
    ));
    assert!(gw.state.world.get_entity(cid_b).is_some());

    // 5. Switch back to A (which now has char cid_a!) -> B leaves world, A gets CharSnapshot(cid_a)
    c.send_msg(&ClientMsg::Login {
        username: "switch_a".into(),
        password: "pw1".into(),
    })
    .await
    .unwrap();
    let _ = expect_login_ok(&mut c, true).await;
    let snap_id = expect_char_snapshot_id(&mut c).await;
    assert_eq!(snap_id, cid_a);
    assert!(gw.state.world.get_entity(cid_b).is_none());
    assert_eq!(gw.state.sessions.online_count(), 1);
    assert_eq!(gw.state.sessions.total_sessions(), 1);
}

#[tokio::test]
async fn disconnect_a_then_login_b_and_back_to_a_across_fresh_sockets() {
    let gw = RunningGateway::start(GatewayConfig {
        allow_auto_register_on_login: true,
        reconnect_grace: Duration::from_secs(60),
        ..Default::default()
    })
    .await
    .unwrap();

    // Socket 1: Login A + create char + enter world, then close cleanly
    let cid_a = {
        let mut c1 = WsBinaryClient::connect(gw.local_addr).await.unwrap();
        c1.send_msg(&ClientMsg::Login {
            username: "fresh_a".into(),
            password: "pw1".into(),
        })
        .await
        .unwrap();
        let _ = expect_login_ok(&mut c1, false).await;
        c1.send_msg(&ClientMsg::CreateChar {
            name: "断线重登甲".into(),
            class_id: ClassId::Lingxu,
        })
        .await
        .unwrap();
        let cid = expect_char_snapshot_id(&mut c1).await;
        c1.send_msg(&ClientMsg::EnterMap {
            map_id: "M01".into(),
        })
        .await
        .unwrap();
        let _ = c1.recv_msg().await.unwrap();
        cid
    };

    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(gw.state.world.get_entity(cid_a).is_none());
    assert_eq!(gw.state.sessions.online_count(), 0);

    // Socket 2: Login B + create char + enter world, then close cleanly
    let cid_b = {
        let mut c2 = WsBinaryClient::connect(gw.local_addr).await.unwrap();
        c2.send_msg(&ClientMsg::Login {
            username: "fresh_b".into(),
            password: "pw2".into(),
        })
        .await
        .unwrap();
        let _ = expect_login_ok(&mut c2, false).await;
        c2.send_msg(&ClientMsg::CreateChar {
            name: "断线重登乙".into(),
            class_id: ClassId::Jishi,
        })
        .await
        .unwrap();
        let cid = expect_char_snapshot_id(&mut c2).await;
        c2.send_msg(&ClientMsg::EnterMap {
            map_id: "M01".into(),
        })
        .await
        .unwrap();
        let _ = c2.recv_msg().await.unwrap();
        cid
    };

    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(gw.state.world.get_entity(cid_b).is_none());

    // Socket 3: Re-login A within reconnect_grace window -> succeeds immediately with CharSnapshot(cid_a)
    let mut c3 = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    c3.send_msg(&ClientMsg::Login {
        username: "fresh_a".into(),
        password: "pw1".into(),
    })
    .await
    .unwrap();
    let _ = expect_login_ok(&mut c3, true).await;
    assert_eq!(expect_char_snapshot_id(&mut c3).await, cid_a);
    assert_eq!(gw.state.sessions.online_count(), 1);
}

#[tokio::test]
async fn different_ws_same_account_still_kicks_old_connection_with_duplicate_login() {
    let gw = RunningGateway::start(GatewayConfig {
        allow_auto_register_on_login: true,
        ..Default::default()
    })
    .await
    .unwrap();

    let mut ws1 = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    ws1.send_msg(&ClientMsg::Login {
        username: "dup_guard_a".into(),
        password: "pw1".into(),
    })
    .await
    .unwrap();
    let _ = expect_login_ok(&mut ws1, false).await;

    let mut ws2 = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    ws2.send_msg(&ClientMsg::Login {
        username: "dup_guard_a".into(),
        password: "pw1".into(),
    })
    .await
    .unwrap();
    let _ = expect_login_ok(&mut ws2, false).await;

    // ws1 MUST receive DuplicateLogin kick
    let kick_msg = ws1.recv_msg().await.expect("ws1 must receive DuplicateLogin kick");
    assert!(
        matches!(
            kick_msg,
            ServerMsg::Error {
                code: GameErrorCode::DuplicateLogin,
                ..
            }
        ),
        "expected DuplicateLogin kick on ws1, got {kick_msg:?}"
    );
    assert_eq!(gw.state.sessions.online_count(), 1);
}
