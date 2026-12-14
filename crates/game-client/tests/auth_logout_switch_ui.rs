//! Unit tests for pure-Rust `egui` logout & account-switch state transitions.

use game_client::ui::ui_auth_creator::{AuthCreatorUiState, AuthStage};
use game_client::ui::ui_settings::{show_system_settings_window, SystemSettingsState};
use game_client::ui::ui_skin::UiSkinCache;
use game_client::ui::ui_world_hud::WorldHudAction;
use shared_proto::{ClientMsg, GameErrorCode, ServerMsg};

#[test]
fn auth_creator_reset_to_login_allows_clean_account_switch() {
    let mut ui = AuthCreatorUiState::new();
    ui.username = "acct_a".into();
    ui.password = "pw_a".into();

    let mut out = Vec::new();
    ui.submit_login(true, false, &mut out);
    assert_eq!(out.len(), 1);
    assert!(matches!(&out[0], ClientMsg::Login { username, .. } if username == "acct_a"));
    assert_eq!(ui.pending, Some("login"));

    // Account A has no char -> enters CreateWanderer and generates a random char_name
    ui.apply_server_msg(&ServerMsg::LoginOk {
        session_token: "tok_a".into(),
        has_char: false,
    });
    assert_eq!(ui.stage, AuthStage::CreateWanderer);
    assert!(ui.pending.is_none());
    assert!(!ui.char_name.is_empty());

    // Logout back to login screen (clearing password & stale char_name)
    ui.reset_to_login(true, Some(("已退出当前账号，请输入账号重新登录".into(), false)));
    assert_eq!(ui.stage, AuthStage::Login);
    assert!(ui.char_name.is_empty());
    assert!(ui.password.is_empty());
    assert!(ui.pending.is_none());
    assert!(!ui.status_is_error);

    // Submit Account B cleanly
    ui.username = "acct_b".into();
    ui.password = "pw_b".into();
    out.clear();
    ui.submit_login(true, false, &mut out);
    assert_eq!(out.len(), 1);
    assert!(matches!(&out[0], ClientMsg::Login { username, .. } if username == "acct_b"));

    // Simulate server error on B then clean retry -> pending must clear
    ui.apply_server_msg(&ServerMsg::Error {
        code: GameErrorCode::AuthFailed,
        message: "通行密码错误".into(),
    });
    assert!(ui.pending.is_none());
    assert!(ui.status_is_error);

    out.clear();
    ui.submit_login(true, false, &mut out);
    assert_eq!(out.len(), 1);
    ui.apply_server_msg(&ServerMsg::LoginOk {
        session_token: "tok_b".into(),
        has_char: true,
    });
    assert!(ui.pending.is_none());
    assert!(!ui.status_is_error);
}

#[test]
fn settings_modal_renders_logout_switch_account_section_without_panic() {
    let ctx = egui::Context::default();
    let mut settings = SystemSettingsState {
        open: true,
        ..Default::default()
    };
    let mut hotkey_help_open = false;
    let mut skin = UiSkinCache::new();
    let mut actions: Vec<WorldHudAction> = Vec::new();

    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1280.0, 720.0),
        )),
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw, |ui| {
        show_system_settings_window(
            ui.ctx(),
            &mut settings,
            &mut hotkey_help_open,
            None,
            &mut skin,
            false,
            &mut actions,
        );
    });
    assert!(!out.shapes.is_empty(), "settings modal must render shapes");
    out.textures_delta.clear();
    assert!(settings.open, "settings stays open until user clicks a button");
}
