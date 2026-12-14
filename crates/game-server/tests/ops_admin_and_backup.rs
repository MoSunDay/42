//! Tests for TODO #52 release config (`server.toml`), ops Admin API (`/admin/war/*` & `/admin/backup`),
//! SQLite WAL hot backup + rollback data fidelity, and packaging/deployment deliverables.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use game_data::ClassId;
use game_server::auth::AuthCharService;
use game_server::config::ServerConfig;
use game_server::db::Database;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{ClientMsg, ServerMsg};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

fn tmp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let p = std::env::temp_dir().join(format!("xianmeng_ops_test_{tag}_{nanos}"));
    std::fs::create_dir_all(&p).unwrap();
    p
}

async fn http_req(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    admin_token: Option<&str>,
) -> (u16, String) {
    let mut s = TcpStream::connect(addr).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n");
    if let Some(tok) = admin_token {
        req.push_str(&format!("X-Admin-Token: {tok}\r\n"));
    }
    req.push_str("\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    s.flush().await.unwrap();

    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let code: u16 = head
        .lines()
        .next()
        .unwrap_or("")
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    (code, body.to_string())
}

#[test]
fn root_server_toml_package_script_and_deployment_manual_are_complete() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let repo_root = manifest_dir.parent().unwrap().parent().unwrap();

    let server_toml_path = repo_root.join("server.toml");
    assert!(server_toml_path.exists(), "server.toml missing at repo root");
    let cfg = ServerConfig::load_file(&server_toml_path).expect("parse root server.toml");
    assert!(
        cfg.guild_war.admin_token.is_empty(),
        "tracked server.toml must not hardcode admin_token credentials"
    );
    let mut cfg_with_tok = cfg.clone();
    cfg_with_tok.guild_war.admin_token = "test-runtime-token".into();
    let gw_cfg = cfg_with_tok
        .to_gateway_config(repo_root)
        .expect("resolve GatewayConfig");
    assert_eq!(gw_cfg.bind_addr.port(), 8080);
    assert!(gw_cfg.admin_token.is_some());
    assert!(gw_cfg.web_root.is_some());
    assert!(gw_cfg.assets_root.is_some());

    let pkg_sh = repo_root.join("scripts/package.sh");
    assert!(pkg_sh.exists(), "scripts/package.sh missing");
    let pkg_text = std::fs::read_to_string(&pkg_sh).unwrap();
    for needle in [
        "xianforge",
        "game-server",
        "game-client",
        "wasm32-unknown-unknown",
        "build_wasm.sh",
        "server.toml",
        "SHA256SUMS.txt",
    ] {
        assert!(pkg_text.contains(needle), "scripts/package.sh missing `{needle}`");
    }

    let deploy_md = repo_root.join("features/platform/ops-and-deployment/index.md");
    assert!(deploy_md.exists(), "features/platform/ops-and-deployment/index.md missing");
    let doc_text = std::fs::read_to_string(&deploy_md).unwrap();
    for needle in [
        "server.toml",
        "/admin/war/register",
        "/admin/war/settle",
        "/admin/backup",
        "VACUUM INTO",
        "game-client",
        "WASM",
    ] {
        assert!(doc_text.contains(needle), "features/platform/ops-and-deployment/index.md missing `{needle}`");
    }
}

#[tokio::test]
async fn admin_war_stage_triggers_token_guard_and_live_sqlite_hot_backup_rollback() {
    let dir = tmp_dir("admin_backup");
    let db_path = dir.join("live.sqlite");
    let backup_dir = dir.join("backups");

    let gw = RunningGateway::start(GatewayConfig {
        db_path: Some(db_path.clone()),
        backup_dir: backup_dir.clone(),
        admin_token: Some("secret-ops-token".into()),
        ..GatewayConfig::default()
    })
    .await
    .unwrap();

    // 1. Missing or wrong X-Admin-Token MUST return 401 Unauthorized
    let (st_no_tok, _) = http_req(gw.local_addr, "GET", "/admin/war/status", None).await;
    assert_eq!(st_no_tok, 401);
    let (st_bad_tok, _) =
        http_req(gw.local_addr, "POST", "/admin/war/register", Some("wrong")).await;
    assert_eq!(st_bad_tok, 401);

    // 2. Connect live WS client and persist a character BEFORE hot backup
    let mut c = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    c.send_msg(&ClientMsg::Register {
        username: "backup_hero".into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    assert!(matches!(c.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));
    c.send_msg(&ClientMsg::CreateChar {
        name: "备份剑客".into(),
        class_id: ClassId::Tianjian,
    })
    .await
    .unwrap();
    let cid = match c.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => s.char_id,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };

    // 3. Trigger live online SQLite WAL hot backup via POST /admin/backup
    let (st_bk, body_bk) =
        http_req(gw.local_addr, "POST", "/admin/backup", Some("secret-ops-token")).await;
    assert_eq!(st_bk, 200, "backup failed: {body_bk}");
    let bk_json: serde_json::Value = serde_json::from_str(&body_bk).unwrap();
    assert_eq!(bk_json["ok"], true);
    let bk_path = PathBuf::from(bk_json["backup_path"].as_str().unwrap());
    assert!(bk_path.exists());
    assert!(bk_json["bytes"].as_u64().unwrap() > 4_096);

    // 4. Open backup snapshot independently and verify exact character fidelity (rollback proof!)
    let restored_db = Database::open(&bk_path).unwrap();
    let restored_snap =
        AuthCharService::build_char_snapshot(&restored_db, &gw.state.data, cid).unwrap();
    assert_eq!(restored_snap.name, "备份剑客");
    assert_eq!(restored_snap.class_id, ClassId::Tianjian);

    // 5. Manually step through ALL 5 Guild War stages via HTTP Admin API!
    let (s0, b0) =
        http_req(gw.local_addr, "GET", "/admin/war/status", Some("secret-ops-token")).await;
    assert_eq!(s0, 200);
    assert!(b0.contains("Idle"));

    for (endpoint, expected_stage) in [
        ("/admin/war/register", "Registration"),
        ("/admin/war/prepare", "Preparation"),
        ("/admin/war/battle", "ActiveBattle"),
        ("/admin/war/settle", "next_war_epoch"),
        ("/admin/war/idle", "Idle"),
    ] {
        let (code, body) =
            http_req(gw.local_addr, "POST", endpoint, Some("secret-ops-token")).await;
        assert_eq!(code, 200, "endpoint {endpoint} failed: {body}");
        assert!(
            body.contains(expected_stage),
            "endpoint {endpoint} missing `{expected_stage}` in {body}"
        );
    }

    c.close().await;
    gw.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}
