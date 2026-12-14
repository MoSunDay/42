//! TODO #1 E2E verification: Turso Schema v14 `account_remember_tokens`, hashed-only persistence,
//! cross-restart WebSocket `LoginWithRememberToken`, atomic rotation anti-replay, explicit
//! revocation, per-account slot cap pruning, and anti-cheat domain classification.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use game_data::ClassId;
use game_server::auth_remember::{
    active_remember_token_count, hash_remember_token, issue_remember_token,
    MAX_ACTIVE_REMEMBER_TOKENS_PER_ACCOUNT,
};
use game_server::db::{now_unix_ms, Database};
use game_server::net::gateway::anticheat_classify::classify_msg_domain;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{ClientMsg, GameErrorCode, ServerMsg};
use xian_shield_server::ActionDomain;

fn temp_db_path(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "xianmeng_remember_v14_{tag}_{}_{}.sqlite",
        std::process::id(),
        nanos
    ))
}

fn cleanup_db_files(path: &PathBuf) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(format!("{}-wal", path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", path.display()));
    let _ = std::fs::remove_file(format!("{}-lg", path.display()));
}

fn gateway_config_for(db_path: PathBuf) -> GatewayConfig {
    GatewayConfig {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        db_path: Some(db_path),
        allow_auto_register_on_login: false,
        ..GatewayConfig::default()
    }
}

#[test]
fn migrate_v14_idempotent_and_slot_cap_prunes_oldest_tokens() {
    let path = temp_db_path("idempotent");
    cleanup_db_files(&path);

    let db1 = Database::open(&path).expect("open v14 fresh db");
    let v14_rows: i64 = db1
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT COUNT(1) FROM schema_migrations WHERE version = 14",
                (),
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(v14_rows, 1);

    let acc_id = game_server::auth::AuthCharService::register(&db1, "slot_cap_user", "pw_123456")
        .expect("register account");
    let base_ms = now_unix_ms();
    let mut issued = Vec::new();
    for idx in 0..(MAX_ACTIVE_REMEMBER_TOKENS_PER_ACCOUNT + 3) {
        let rec = issue_remember_token(
            &db1,
            acc_id,
            &format!("Tab#{idx}"),
            base_ms + (idx as i64) * 10,
        )
        .expect("issue token");
        issued.push(rec);
    }

    let active = active_remember_token_count(&db1, acc_id, base_ms + 1_000).unwrap();
    assert_eq!(active, MAX_ACTIVE_REMEMBER_TOKENS_PER_ACCOUNT);

    // Raw token must NEVER appear in DB; only its SHA-256 hash is stored.
    let newest = issued.last().unwrap();
    let raw_hits: i64 = db1
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT COUNT(1) FROM account_remember_tokens WHERE token_hash = ?1",
                [newest.remember_token.as_str()],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(raw_hits, 0);

    let hash_hits: i64 = db1
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT COUNT(1) FROM account_remember_tokens WHERE token_hash = ?1 AND revoked = 0",
                [hash_remember_token(&newest.remember_token).as_str()],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(hash_hits, 1);

    // Oldest 3 tokens must be auto-revoked; newest 12 remain active.
    let oldest = &issued[0];
    let oldest_err = game_server::auth_remember::authenticate_with_remember_token(
        &db1,
        "slot_cap_user",
        &oldest.remember_token,
        false,
        base_ms + 2_000,
    )
    .expect_err("oldest pruned token must be rejected");
    assert_eq!(oldest_err.error_code(), GameErrorCode::InvalidToken);
    drop(db1);

    // Re-opening the same DB must keep v14 idempotent and tokens intact.
    let db2 = Database::open(&path).expect("reopen v14 db");
    let ok = game_server::auth_remember::authenticate_with_remember_token(
        &db2,
        "slot_cap_user",
        &newest.remember_token,
        false,
        base_ms + 3_000,
    )
    .expect("newest token survives reopen");
    assert_eq!(ok.account_id, acc_id);
    drop(db2);
    cleanup_db_files(&path);
}

#[tokio::test]
async fn remember_token_ws_survives_server_restart_rotates_and_revokes() {
    let path = temp_db_path("ws_restart");
    cleanup_db_files(&path);

    // Anti-cheat classifier must map all 3 messages to ActionDomain::Auth
    assert_eq!(
        classify_msg_domain(&ClientMsg::IssueRememberToken {
            device_label: "Web".into(),
        }),
        ActionDomain::Auth
    );
    assert_eq!(
        classify_msg_domain(&ClientMsg::LoginWithRememberToken {
            username: "u".into(),
            remember_token: "rem_x".into(),
            rotate: true,
        }),
        ActionDomain::Auth
    );
    assert_eq!(
        classify_msg_domain(&ClientMsg::RevokeRememberToken {
            remember_token: "rem_x".into(),
        }),
        ActionDomain::Auth
    );

    // Phase 1: Boot server #1, register + create character + issue remember token.
    let gw1 = RunningGateway::start(gateway_config_for(path.clone()))
        .await
        .expect("spawn gw1");
    let mut c1 = WsBinaryClient::connect(gw1.local_addr).await.expect("connect c1");

    // Unauthenticated IssueRememberToken must fail with AuthFailed.
    c1.send_msg(&ClientMsg::IssueRememberToken {
        device_label: "unauth".into(),
    })
    .await
    .unwrap();
    match c1.recv_msg().await.unwrap() {
        ServerMsg::Error { code, .. } => assert_eq!(code, GameErrorCode::AuthFailed),
        other => panic!("expected AuthFailed, got {other:?}"),
    }

    c1.send_msg(&ClientMsg::Register {
        username: "remember_hero".into(),
        password: "secret_password_01".into(),
    })
    .await
    .unwrap();
    assert!(matches!(
        c1.recv_msg().await.unwrap(),
        ServerMsg::LoginOk { has_char: false, .. }
    ));

    c1.send_msg(&ClientMsg::CreateChar {
        name: "凌霄剑客".into(),
        class_id: ClassId::Tianjian,
    })
    .await
    .unwrap();
    let created_char_id = match c1.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(snap) => {
            assert_eq!(snap.name, "凌霄剑客");
            snap.char_id
        }
        other => panic!("expected CharSnapshot, got {other:?}"),
    };

    c1.send_msg(&ClientMsg::IssueRememberToken {
        device_label: "BrowserTab#1".into(),
    })
    .await
    .unwrap();
    let token_v1 = match c1.recv_msg().await.unwrap() {
        ServerMsg::RememberTokenIssued {
            username,
            remember_token,
            expires_at_ms,
        } => {
            assert_eq!(username, "remember_hero");
            assert!(remember_token.starts_with("rem_"));
            assert!(expires_at_ms > now_unix_ms());
            remember_token
        }
        other => panic!("expected RememberTokenIssued, got {other:?}"),
    };

    drop(c1);
    gw1.shutdown();

    // Phase 2: Boot brand-new server #2 on the same Turso DB file (simulating full restart!).
    let gw2 = RunningGateway::start(gateway_config_for(path.clone()))
        .await
        .expect("spawn gw2");
    let mut c2 = WsBinaryClient::connect(gw2.local_addr).await.expect("connect c2");

    // Wrong username with valid token must fail uniformly with InvalidToken.
    c2.send_msg(&ClientMsg::LoginWithRememberToken {
        username: "wrong_user".into(),
        remember_token: token_v1.clone(),
        rotate: true,
    })
    .await
    .unwrap();
    match c2.recv_msg().await.unwrap() {
        ServerMsg::Error { code, .. } => assert_eq!(code, GameErrorCode::InvalidToken),
        other => panic!("expected InvalidToken for wrong username, got {other:?}"),
    }

    // Valid token_v1 logs in across restart and rotates to token_v2!
    c2.send_msg(&ClientMsg::LoginWithRememberToken {
        username: "remember_hero".into(),
        remember_token: token_v1.clone(),
        rotate: true,
    })
    .await
    .unwrap();
    assert!(matches!(
        c2.recv_msg().await.unwrap(),
        ServerMsg::LoginOk { has_char: true, .. }
    ));
    let token_v2 = match c2.recv_msg().await.unwrap() {
        ServerMsg::RememberTokenIssued {
            username,
            remember_token,
            ..
        } => {
            assert_eq!(username, "remember_hero");
            assert_ne!(remember_token, token_v1);
            remember_token
        }
        other => panic!("expected rotated RememberTokenIssued, got {other:?}"),
    };
    match c2.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(snap) => {
            assert_eq!(snap.char_id, created_char_id);
            assert_eq!(snap.name, "凌霄剑客");
        }
        other => panic!("expected CharSnapshot after remember login, got {other:?}"),
    }

    // Phase 3: Replaying rotated-out token_v1 must be rejected!
    let mut c3 = WsBinaryClient::connect(gw2.local_addr).await.expect("connect c3");
    c3.send_msg(&ClientMsg::LoginWithRememberToken {
        username: "remember_hero".into(),
        remember_token: token_v1.clone(),
        rotate: true,
    })
    .await
    .unwrap();
    match c3.recv_msg().await.unwrap() {
        ServerMsg::Error { code, .. } => assert_eq!(code, GameErrorCode::InvalidToken),
        other => panic!("expected InvalidToken on replayed token_v1, got {other:?}"),
    }

    // Phase 4: Unauthenticated explicit revocation of token_v2 succeeds and invalidates it.
    c3.send_msg(&ClientMsg::RevokeRememberToken {
        remember_token: token_v2.clone(),
    })
    .await
    .unwrap();
    assert_eq!(
        c3.recv_msg().await.unwrap(),
        ServerMsg::RememberTokenRevoked { revoked: true }
    );

    c3.send_msg(&ClientMsg::LoginWithRememberToken {
        username: "remember_hero".into(),
        remember_token: token_v2,
        rotate: false,
    })
    .await
    .unwrap();
    match c3.recv_msg().await.unwrap() {
        ServerMsg::Error { code, .. } => assert_eq!(code, GameErrorCode::InvalidToken),
        other => panic!("expected InvalidToken after revoke, got {other:?}"),
    }

    drop(c3);
    drop(c2);
    gw2.shutdown();
    cleanup_db_files(&path);
}
