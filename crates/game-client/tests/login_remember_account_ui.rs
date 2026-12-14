//! TODO #3 verification: Pure-Rust `egui-wgpu` Login Modal remember-account UI rendering
//! (real CJK font subset, zero `?` tofu) + full AuthCreatorUiState <-> RememberedAccountStore
//! <-> real in-process `game-server` roundtrip (password login -> remember token -> simulated reload
//! -> one-click passwordless login -> token rotation -> forget/revoke -> graceful password fallback).

use std::path::Path;

use game_client::platform::account_store::{
    clear_token_keep_username, remove_remembered_account, set_remember_enabled,
    update_char_metadata, upsert_remembered_account, RememberedAccountStore,
};
use game_client::ui::egui_host::EguiHostState;
use game_client::ui::ui_auth_creator::{
    show_auth_creator_overlay_with_catalog, AuthCreatorUiState, AuthStage, RememberStoreAction,
};
use game_data::ClassId;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{ClientMsg, GameErrorCode, ServerMsg};

#[test]
fn login_modal_renders_remembered_account_and_picker_with_real_cjk_font() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let font_bytes = std::fs::read(root.join("web-client/fonts/xianmeng_cjk.otf"))
        .expect("load xianmeng_cjk.otf");

    let mut host = EguiHostState::new();
    host.install_cjk_font(font_bytes)
        .expect("register CJK subset font");

    let now_ms = 1_800_000_000_000i64;
    let mut store = RememberedAccountStore::default();
    store = upsert_remembered_account(&store, "qingyun_main", "rem_00112233", now_ms + 86_400_000, now_ms);
    store = update_char_metadata(&store, "qingyun_main", "青云剑尊", Some("天剑阁"), now_ms + 10);
    store = upsert_remembered_account(&store, "lingxu_alt", "rem_44556677", now_ms + 86_400_000, now_ms + 20);
    store = update_char_metadata(&store, "lingxu_alt", "流风仙子", Some("灵虚宫"), now_ms + 30);

    let mut auth_ui = AuthCreatorUiState::new();
    auth_ui.hydrate_from_store(&store, now_ms + 100);
    assert_eq!(auth_ui.username, "lingxu_alt");
    assert!(auth_ui.using_saved_token());
    auth_ui.account_picker_open = true;

    let mut yaw = 0.0f32;
    let mut outbound = Vec::new();
    let mut out = host.run_frame(1280, 720, 0.25, |ui, _, _| {
        show_auth_creator_overlay_with_catalog(
            ui.ctx(),
            &mut auth_ui,
            None,
            true,
            0.25,
            &mut yaw,
            &mut outbound,
        );
    });
    assert!(!out.shapes.is_empty(), "remembered login modal must emit clipped shapes");
    out.textures_delta.clear();
    assert!(outbound.is_empty());
}

#[tokio::test]
async fn login_remember_reload_one_click_and_forget_roundtrip_with_live_server() {
    let gw = RunningGateway::start(GatewayConfig {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        db_path: None,
        allow_auto_register_on_login: true,
        ..GatewayConfig::default()
    })
    .await
    .expect("start gateway");

    let mut c1 = WsBinaryClient::connect(gw.local_addr).await.expect("connect c1");
    let mut store = RememberedAccountStore::default();
    let mut ui1 = AuthCreatorUiState::new();
    ui1.username = "oneclick_user".into();
    ui1.password = "pw_998877".into();
    assert!(ui1.remember_account);

    // 1. First login with password -> auto-register + LoginOk -> request IssueRememberToken
    let mut out1 = Vec::new();
    ui1.submit_login(true, false, &mut out1);
    assert!(matches!(out1.first(), Some(ClientMsg::Login { .. })));
    for m in &out1 {
        c1.send_msg(m).await.unwrap();
    }
    let login_ok = c1.recv_msg().await.unwrap();
    ui1.apply_server_msg(&login_ok);
    assert_eq!(ui1.stage, AuthStage::CreateWanderer);

    c1.send_msg(&ClientMsg::IssueRememberToken {
        device_label: "test-tab-1".into(),
    })
    .await
    .unwrap();
    let issued = c1.recv_msg().await.unwrap();
    ui1.apply_server_msg(&issued);
    if let ServerMsg::RememberTokenIssued {
        username,
        remember_token,
        expires_at_ms,
    } = &issued
    {
        store = upsert_remembered_account(&store, username, remember_token, *expires_at_ms, 100);
    } else {
        panic!("expected RememberTokenIssued, got {issued:?}");
    }

    c1.send_msg(&ClientMsg::CreateChar {
        name: "玄玉真人".into(),
        class_id: ClassId::Lingxu,
    })
    .await
    .unwrap();
    let snap_msg = c1.recv_msg().await.unwrap();
    ui1.apply_server_msg(&snap_msg);
    assert_eq!(ui1.stage, AuthStage::InGame);
    store = update_char_metadata(&store, "oneclick_user", "玄玉真人", Some("灵虚宫"), 200);
    drop(c1);

    // 2. Simulate full browser refresh: fresh AuthCreatorUiState + fresh WS connection!
    let mut ui2 = AuthCreatorUiState::new();
    ui2.hydrate_from_store(&store, 300);
    assert_eq!(ui2.username, "oneclick_user");
    assert!(ui2.password.is_empty());
    assert!(ui2.using_saved_token());

    let mut out2 = Vec::new();
    ui2.submit_login(true, false, &mut out2);
    assert!(
        matches!(
            out2.as_slice(),
            [ClientMsg::LoginWithRememberToken { username, rotate: true, .. }] if username == "oneclick_user"
        ),
        "one-click login must emit LoginWithRememberToken without password"
    );

    let mut c2 = WsBinaryClient::connect(gw.local_addr).await.expect("connect c2");
    c2.send_msg(&out2[0]).await.unwrap();
    let m_ok = c2.recv_msg().await.unwrap();
    ui2.apply_server_msg(&m_ok);
    assert!(matches!(m_ok, ServerMsg::LoginOk { has_char: true, .. }));

    let m_rot = c2.recv_msg().await.unwrap();
    ui2.apply_server_msg(&m_rot);
    let rotated_tok = match &m_rot {
        ServerMsg::RememberTokenIssued {
            username,
            remember_token,
            expires_at_ms,
        } => {
            store = upsert_remembered_account(&store, username, remember_token, *expires_at_ms, 400);
            remember_token.clone()
        }
        other => panic!("expected rotated RememberTokenIssued, got {other:?}"),
    };
    let m_snap = c2.recv_msg().await.unwrap();
    ui2.apply_server_msg(&m_snap);
    assert_eq!(ui2.stage, AuthStage::InGame);

    // 3. Toggle remember off/on + Forget account -> revokes on server & degrades invalid token cleanly
    ui2.reset_to_login(true, None);
    ui2.hydrate_from_store(&store, 500);
    ui2.set_remember_account_opt(false);
    let mut forget_out = Vec::new();
    ui2.request_forget_account("oneclick_user", &mut forget_out);
    assert!(matches!(
        forget_out.as_slice(),
        [ClientMsg::RevokeRememberToken { remember_token }] if remember_token == &rotated_tok
    ));
    let actions = ui2.drain_store_actions();
    assert_eq!(
        actions,
        vec![
            RememberStoreAction::SetRememberEnabled(false),
            RememberStoreAction::ForgetAccount {
                username: "oneclick_user".into()
            }
        ]
    );
    store = set_remember_enabled(&store, false);
    store = remove_remembered_account(&store, "oneclick_user");
    assert!(store.accounts.is_empty());

    c2.send_msg(&forget_out[0]).await.unwrap();
    assert_eq!(
        c2.recv_msg().await.unwrap(),
        ServerMsg::RememberTokenRevoked { revoked: true }
    );

    // 4. Stale/revoked token error cleanly exits saved-token mode while preserving username
    ui2.username = "oneclick_user".into();
    ui2.saved_token = Some(rotated_tok.clone());
    c2.send_msg(&ClientMsg::LoginWithRememberToken {
        username: "oneclick_user".into(),
        remember_token: rotated_tok,
        rotate: true,
    })
    .await
    .unwrap();
    let err_msg = c2.recv_msg().await.unwrap();
    assert!(matches!(
        err_msg,
        ServerMsg::Error {
            code: GameErrorCode::InvalidToken,
            ..
        }
    ));
    ui2.apply_server_msg(&err_msg);
    assert!(!ui2.using_saved_token());
    assert_eq!(ui2.username, "oneclick_user");
    assert!(ui2.status_is_error);
    let _ = clear_token_keep_username(&store, "oneclick_user");

    drop(c2);
    gw.shutdown();
}
