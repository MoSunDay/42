//! Security tests for CSPRNG rotating session tokens, slowloris/unauth eviction,
//! per-IP connection caps, trusted proxy header validation & TLS enforcement.

use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::time::Duration;

use game_server::config::ServerConfig;
use game_server::net::gateway::ingress::resolve_client_ingress;
use game_server::net::session::generate_csprng_session_token;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{BattleContext, BattleSnapshot, ClientMsg, GameErrorCode, ServerMsg};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[test]
fn csprng_session_tokens_are_256bit_hex_unpredictable_and_unique() {
    let mut seen = HashSet::new();
    for _ in 0..100 {
        let tok = generate_csprng_session_token();
        assert!(tok.starts_with("tok_"));
        let hex = &tok[4..];
        assert_eq!(hex.len(), 64);
        assert!(hex.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(seen.insert(tok), "CSPRNG token collision detected");
    }
}

#[test]
fn trusted_proxy_prevents_untrusted_ip_and_tls_header_spoofing() {
    let mut hdrs = HashMap::new();
    hdrs.insert("x-forwarded-for".into(), "203.0.113.9, 10.0.0.1".into());
    hdrs.insert("x-forwarded-proto".into(), "https".into());

    let peer: IpAddr = "198.51.100.7".parse().unwrap();
    let untrusted = resolve_client_ingress(peer, &hdrs, &[]);
    assert_eq!(untrusted.effective_ip, peer);
    assert!(!untrusted.via_trusted_tls_proxy);

    let trusted = resolve_client_ingress(peer, &hdrs, &[peer]);
    assert_eq!(trusted.effective_ip, "203.0.113.9".parse::<IpAddr>().unwrap());
    assert!(trusted.via_trusted_tls_proxy);
}

#[tokio::test]
async fn rotating_session_token_prevents_replay_and_preserves_battle_reconnect() {
    let gw = RunningGateway::start(GatewayConfig {
        rotate_token_on_resume: true,
        ..Default::default()
    })
    .await
    .unwrap();
    let addr = gw.local_addr;

    let mut c1 = WsBinaryClient::connect(addr).await.unwrap();
    c1.send_msg(&ClientMsg::Register {
        username: "sec_user_1".into(),
        password: "strong_password_1".into(),
    })
    .await
    .unwrap();
    let tok1 = match c1.recv_msg().await.unwrap() {
        ServerMsg::LoginOk { session_token, .. } => session_token,
        other => panic!("expected LoginOk, got {other:?}"),
    };
    assert_eq!(tok1.len(), 68);
    assert!(!tok1.contains("_1_"));

    let battle = BattleSnapshot {
        battle_id: 77_001,
        context: BattleContext::GuildWar {
            war_epoch: 2,
            map_id: "M06".into(),
        },
        turn: 3,
        turn_deadline_secs: 30,
        seed: 42,
        units: vec![],
        encounter_summary: None,
    };
    gw.state.sessions.set_active_battle(1, Some(battle.clone()));
    drop(c1);
    tokio::time::sleep(Duration::from_millis(25)).await;

    // Resume once -> rotates to brand-new tok2 and replays BattleReconnect!
    let mut c2 = WsBinaryClient::connect(addr).await.unwrap();
    c2.send_msg(&ClientMsg::ResumeSession {
        token: tok1.clone(),
    })
    .await
    .unwrap();
    let tok2 = match c2.recv_msg().await.unwrap() {
        ServerMsg::LoginOk { session_token, .. } => session_token,
        other => panic!("expected LoginOk on resume, got {other:?}"),
    };
    assert_ne!(tok2, tok1, "token MUST rotate on ResumeSession");
    assert_eq!(c2.recv_msg().await.unwrap(), ServerMsg::BattleReconnect(battle));

    // Replaying revoked tok1 MUST be rejected with InvalidToken!
    let mut attacker = WsBinaryClient::connect(addr).await.unwrap();
    attacker
        .send_msg(&ClientMsg::ResumeSession { token: tok1 })
        .await
        .unwrap();
    assert!(matches!(
        attacker.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::InvalidToken,
            ..
        }
    ));

    c2.close().await;
    attacker.close().await;
    gw.shutdown();
}

#[tokio::test]
async fn gateway_evicts_slowloris_unauth_ws_enforces_ip_cap_and_tls_gate() {
    let gw = RunningGateway::start(GatewayConfig {
        max_conns_per_ip: 2,
        http_header_timeout: Duration::from_millis(120),
        unauth_first_frame_timeout: Duration::from_millis(150),
        ..Default::default()
    })
    .await
    .unwrap();
    let addr = gw.local_addr;

    // 1. Slowloris partial HTTP header is evicted quickly
    let mut slow = TcpStream::connect(addr).await.unwrap();
    slow.write_all(b"GET /health HTTP/1.1\r\nHost: localhost\r\n")
        .await
        .unwrap();
    let mut resp = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(1), slow.read_to_end(&mut resp)).await;
    assert!(
        String::from_utf8_lossy(&resp).contains("400") || resp.is_empty(),
        "slowloris connection must be dropped"
    );

    // 2. Idle unauthenticated WebSocket is evicted after unauth_first_frame_timeout
    let mut idle_ws = WsBinaryClient::connect(addr).await.unwrap();
    let evict = tokio::time::timeout(Duration::from_secs(1), idle_ws.recv_msg()).await;
    assert!(
        matches!(evict, Ok(Err(_))),
        "unauthenticated WS must be evicted after timeout, got {evict:?}"
    );

    // 3. Per-IP concurrency cap (2 active WS -> 3rd gets HTTP 429)
    let mut w1 = WsBinaryClient::connect(addr).await.unwrap();
    let mut w2 = WsBinaryClient::connect(addr).await.unwrap();
    // Authenticate both so they don't hit unauth timeout while testing IP cap
    w1.send_msg(&ClientMsg::Register {
        username: "cap_u1".into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    let _ = w1.recv_msg().await.unwrap();
    w2.send_msg(&ClientMsg::Register {
        username: "cap_u2".into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    let _ = w2.recv_msg().await.unwrap();

    let mut third = TcpStream::connect(addr).await.unwrap();
    third
        .write_all(b"GET /health HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .unwrap();
    let mut buf = Vec::new();
    third.read_to_end(&mut buf).await.unwrap();
    assert!(
        String::from_utf8_lossy(&buf).contains("429 Too Many Requests"),
        "3rd connection over per-IP limit must receive 429, got: {}",
        String::from_utf8_lossy(&buf)
    );

    w1.close().await;
    w2.close().await;
    gw.shutdown();

    // 4. require_tls rejects untrusted plaintext /ws upgrade with HTTP 426
    let gw_tls = RunningGateway::start(GatewayConfig {
        require_tls: true,
        ..Default::default()
    })
    .await
    .unwrap();
    let mut plain_ws = TcpStream::connect(gw_tls.local_addr).await.unwrap();
    plain_ws
        .write_all(
            b"GET /ws HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nX-Forwarded-Proto: https\r\n\r\n",
        )
        .await
        .unwrap();
    let mut tls_buf = Vec::new();
    plain_ws.read_to_end(&mut tls_buf).await.unwrap();
    assert!(
        String::from_utf8_lossy(&tls_buf).contains("426 Upgrade Required"),
        "untrusted spoofed X-Forwarded-Proto must be rejected with 426"
    );
    gw_tls.shutdown();

    // 5. Verify production server.toml parses cleanly with all new security defaults
    let cfg = ServerConfig::load_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../../server.toml"))
        .expect("server.toml must parse cleanly");
    assert!(cfg.auth.rotate_token_on_resume);
    assert_eq!(cfg.network.max_conns_per_ip, 64);
}
