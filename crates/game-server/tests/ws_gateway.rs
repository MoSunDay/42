use std::path::PathBuf;
use std::time::Duration;

use game_server::net::{compute_ws_accept_key, GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    BattleContext, BattleSnapshot, ClientMsg, GameErrorCode, ServerMsg,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[test]
fn rfc6455_accept_key_matches_official_spec_vector() {
    assert_eq!(
        compute_ws_accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
    );
}

async fn http_get(addr: std::net::SocketAddr, path: &str) -> String {
    let mut s = TcpStream::connect(addr).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).await.unwrap();
    String::from_utf8_lossy(&buf).to_string()
}

#[tokio::test]
async fn http_static_hosting_serves_blueprints_health_and_blocks_traversal() {
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let gw = RunningGateway::start(GatewayConfig {
        assets_root: Some(assets_dir),
        ..Default::default()
    })
    .await
    .unwrap();

    let health = http_get(gw.local_addr, "/health").await;
    assert!(health.starts_with("HTTP/1.1 200 OK"));
    assert!(health.contains(r#""status":"ok""#));

    let index = http_get(gw.local_addr, "/").await;
    assert!(index.starts_with("HTTP/1.1 200 OK"));
    assert!(index.contains("text/html"));

    // Serve real procedural XianForge YAML blueprint over HTTP!
    let bp = http_get(gw.local_addr, "/assets/characters/hero_lingxugong.yaml").await;
    assert!(bp.starts_with("HTTP/1.1 200 OK"), "unexpected response: {bp}");
    assert!(bp.contains("hero_lingxugong"));

    // Path traversal MUST return 403 Forbidden!
    let attack = http_get(gw.local_addr, "/assets/../../etc/passwd").await;
    assert!(
        attack.starts_with("HTTP/1.1 403 Forbidden"),
        "expected 403 Forbidden, got: {attack}"
    );

    gw.shutdown();
}

#[tokio::test]
async fn two_hundred_concurrent_ws_binary_clients_succeed_cleanly() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let addr = gw.local_addr;

    let mut handles = Vec::with_capacity(200);
    for i in 0..200u64 {
        handles.push(tokio::spawn(async move {
            let mut client = WsBinaryClient::connect(addr).await.unwrap();
            client
                .send_msg(&ClientMsg::Login {
                    username: format!("fleet_user_{i}"),
                    password: "pw".into(),
                })
                .await
                .unwrap();
            let auth = client.recv_msg().await.unwrap();
            assert!(matches!(auth, ServerMsg::LoginOk { .. }));

            client
                .send_msg(&ClientMsg::Ping {
                    client_time_ms: 1_700_000_000 + i,
                })
                .await
                .unwrap();
            let pong = client.recv_msg().await.unwrap();
            assert!(matches!(pong, ServerMsg::Pong { .. }));

            client.close().await;
        }));
    }

    for h in handles {
        h.await.unwrap();
    }

    // Give detach tasks a tiny tick to settle, then verify total_sessions == 200 and online == 0
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(gw.state.sessions.total_sessions(), 200);
    assert_eq!(gw.state.sessions.online_count(), 0);

    gw.shutdown();
}

#[tokio::test]
async fn duplicate_login_kicks_old_client_and_reconnect_replays_active_battle() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let addr = gw.local_addr;

    // 1. Client 1 logs in
    let mut c1 = WsBinaryClient::connect(addr).await.unwrap();
    c1.send_msg(&ClientMsg::Login {
        username: "sword_hero".into(),
        password: "secret".into(),
    })
    .await
    .unwrap();
    let _tok1 = match c1.recv_msg().await.unwrap() {
        ServerMsg::LoginOk { session_token, .. } => session_token,
        other => panic!("expected LoginOk, got {other:?}"),
    };

    // 2. Client 2 logs into the EXACT same account -> Client 1 MUST receive DuplicateLogin kick!
    let mut c2 = WsBinaryClient::connect(addr).await.unwrap();
    c2.send_msg(&ClientMsg::Login {
        username: "sword_hero".into(),
        password: "secret".into(),
    })
    .await
    .unwrap();
    let tok2 = match c2.recv_msg().await.unwrap() {
        ServerMsg::LoginOk { session_token, .. } => session_token,
        other => panic!("expected LoginOk on c2, got {other:?}"),
    };

    let kick_msg = c1.recv_msg().await.unwrap();
    assert!(matches!(
        kick_msg,
        ServerMsg::Error {
            code: GameErrorCode::DuplicateLogin,
            ..
        }
    ));

    // 3. Attach an active battle snapshot to Client 2's session (session_id == 2), then drop c2 abruptly!
    let expected_battle = BattleSnapshot {
        battle_id: 99_887,
        context: BattleContext::GuildWar {
            war_epoch: 3,
            map_id: "M06".into(),
        },
        turn: 4,
        turn_deadline_secs: 30,
        seed: 2026_2222,
        units: vec![],
        encounter_summary: None,
    };
    gw.state
        .sessions
        .set_active_battle(2, Some(expected_battle.clone()));
    drop(c2);
    tokio::time::sleep(Duration::from_millis(30)).await;

    // 4. Client 3 reconnects with tok2 -> MUST immediately replay AuthOk + BattleStarted(exact_battle)!
    let mut c3 = WsBinaryClient::connect(addr).await.unwrap();
    c3.send_msg(&ClientMsg::ResumeSession {
        token: tok2.clone(),
    })
    .await
    .unwrap();

    let resumed_auth = c3.recv_msg().await.unwrap();
    assert!(matches!(
        resumed_auth,
        ServerMsg::LoginOk { session_token, .. } if session_token == tok2
    ));
    let replayed_battle = c3.recv_msg().await.unwrap();
    assert_eq!(replayed_battle, ServerMsg::BattleReconnect(expected_battle));

    // Invalid token rejected cleanly
    let mut c_bad = WsBinaryClient::connect(addr).await.unwrap();
    c_bad
        .send_msg(&ClientMsg::ResumeSession {
            token: "tok_bogus_999".into(),
        })
        .await
        .unwrap();
    assert!(matches!(
        c_bad.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::InvalidToken,
            ..
        }
    ));

    c3.close().await;
    c_bad.close().await;
    gw.shutdown();
}

#[tokio::test]
async fn per_connection_rate_limiter_throttles_flood_cleanly() {
    let gw = RunningGateway::start(GatewayConfig {
        rate_limit_burst: 3.0,
        rate_limit_per_sec: 1.0,
        ..Default::default()
    })
    .await
    .unwrap();

    let mut client = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    let mut pongs = 0usize;
    let mut rate_limited = 0usize;
    for i in 0..6u64 {
        client
            .send_msg(&ClientMsg::Ping { client_time_ms: i })
            .await
            .unwrap();
        match client.recv_msg().await.unwrap() {
            ServerMsg::Pong { .. } => pongs += 1,
            ServerMsg::Error {
                code: GameErrorCode::RateLimited,
                ..
            } => rate_limited += 1,
            other => panic!("unexpected response: {other:?}"),
        }
    }
    assert_eq!(pongs, 3);
    assert_eq!(rate_limited, 3);

    client.close().await;
    gw.shutdown();
}
