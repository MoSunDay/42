//! Integration tests for Turso Schema v8 anti-cheat audit persistence, async batch writer
//! under burst load, and `X-Admin-Token`-protected Ops observability & hot-switch APIs.

use std::net::SocketAddr;
use std::time::Duration;

use game_server::net::{GatewayConfig, RunningGateway};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use xian_shield_wire::{ShieldClientKind, ShieldPolicyMode};

async fn http_req(addr: SocketAddr, method: &str, path: &str, token: Option<&str>) -> (u16, String) {
    let mut s = TcpStream::connect(addr).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n");
    if let Some(tok) = token {
        req.push_str(&format!("X-Admin-Token: {tok}\r\n"));
    }
    req.push_str("\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    s.flush().await.unwrap();
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).await.unwrap();
    let raw = String::from_utf8_lossy(&buf).into_owned();
    let status: u16 = raw
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let body = raw
        .split_once("\r\n\r\n")
        .map(|(_, b)| b.to_string())
        .unwrap_or_default();
    (status, body)
}

#[tokio::test]
async fn turso_audit_batch_persistence_and_admin_401_200_observability() {
    let admin_secret = "ephemeral-test-admin-token";
    let gw = RunningGateway::start(GatewayConfig {
        admin_token: Some(admin_secret.into()),
        shield_mode: ShieldPolicyMode::AuditOnly,
        ..Default::default()
    })
    .await
    .unwrap();
    let addr = gw.local_addr;

    // 1. Missing or wrong X-Admin-Token MUST return 401 Unauthorized on every anticheat endpoint
    for (method, path) in [
        ("GET", "/admin/anticheat/metrics"),
        ("GET", "/admin/anticheat/events"),
        ("GET", "/admin/anticheat/sanctions"),
        ("POST", "/admin/anticheat/mode/enforce_cli"),
        ("POST", "/admin/anticheat/unban/901"),
    ] {
        let (st_none, _) = http_req(addr, method, path, None).await;
        assert_eq!(st_none, 401, "{method} {path} without token MUST return 401");
        let (st_bad, _) = http_req(addr, method, path, Some("wrong-token")).await;
        assert_eq!(st_bad, 401, "{method} {path} with bad token MUST return 401");
    }

    // 2. Hot-switch rollout mode AuditOnly -> EnforceCli via authenticated POST
    let (st_mode, mode_body) = http_req(
        addr,
        "POST",
        "/admin/anticheat/mode/enforce_cli",
        Some(admin_secret),
    )
    .await;
    assert_eq!(st_mode, 200);
    assert!(mode_body.contains("EnforceCli"), "got {mode_body}");
    assert_eq!(gw.state.shield.current_mode(), ShieldPolicyMode::EnforceCli);

    // 3. Burst 100 laundering trades across accounts to produce 200 persisted audit events + sanctions
    let same_src = [0x99u8; 16];
    gw.state.anticheat.bind_account_source(501, same_src);
    gw.state.anticheat.bind_account_source(502, same_src);
    for i in 0..100u64 {
        let _ = gw.state.anticheat.record_market_trade(
            501,
            5001,
            502,
            1_000_000,
            10_000,
            10_000 + i,
            ShieldPolicyMode::EnforceCli,
            ShieldClientKind::AgentCli,
        );
    }

    // Wait briefly for async batch writer to flush all 200 events into Turso
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    while gw.state.anticheat.persisted_audit_count() < 200
        && tokio::time::Instant::now() < deadline
    {
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    assert_eq!(
        gw.state.anticheat.persisted_audit_count(),
        200,
        "async Turso audit writer must persist all 200 events with zero loss"
    );

    // 4. Query GET /admin/anticheat/metrics, /events, /sanctions and POST /unban/501
    let (st_m, m_body) = http_req(addr, "GET", "/admin/anticheat/metrics", Some(admin_secret)).await;
    assert_eq!(st_m, 200);
    let m_json: serde_json::Value = serde_json::from_str(&m_body).unwrap();
    assert_eq!(m_json["mode"], "EnforceCli");
    assert_eq!(m_json["audit_events_persisted"], 200);
    assert!(m_json["rule_hit_counts"]["MarketSilverLaundering"].as_u64().unwrap_or(0) >= 100);

    let (st_e, e_body) = http_req(addr, "GET", "/admin/anticheat/events", Some(admin_secret)).await;
    assert_eq!(st_e, 200);
    let e_json: serde_json::Value = serde_json::from_str(&e_body).unwrap();
    assert_eq!(e_json["persisted_count"], 100); // capped at LIMIT 100

    let (st_s, s_body) = http_req(addr, "GET", "/admin/anticheat/sanctions", Some(admin_secret)).await;
    assert_eq!(st_s, 200);
    let s_json: serde_json::Value = serde_json::from_str(&s_body).unwrap();
    assert_eq!(s_json["count"], 1);
    assert_eq!(s_json["sanctions"][0]["account_id"], 501);
    assert_eq!(s_json["sanctions"][0]["status"], "active");

    let (st_u, u_body) = http_req(addr, "POST", "/admin/anticheat/unban/501", Some(admin_secret)).await;
    assert_eq!(st_u, 200);
    let u_json: serde_json::Value = serde_json::from_str(&u_body).unwrap();
    assert_eq!(u_json["updated_rows"], 1);

    let (_, s2_body) = http_req(addr, "GET", "/admin/anticheat/sanctions", Some(admin_secret)).await;
    let s2_json: serde_json::Value = serde_json::from_str(&s2_body).unwrap();
    assert_eq!(s2_json["sanctions"][0]["status"], "lifted");

    gw.shutdown();
}
