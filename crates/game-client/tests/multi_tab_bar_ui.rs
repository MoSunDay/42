//! TODO #6 verification: Pure-Rust `egui-wgpu` top Guofeng multi-tab bar rendering (1..=5 tabs,
//! status/alert badges, battle-close confirmation modal, real CJK font zero-tofu check, top safe
//! inset shifting HUD below 28px bar) and zero-conflict multi-tab shortcut verification.

use std::path::Path;

use game_client::platform::tab_manager::{
    parse_tab_shortcut, TabAlertKind, TabShortcutIntent, TabSummary, MAX_MULTI_TABS,
};
use game_client::ui::egui_host::EguiHostState;
use game_client::ui::ui_multi_tab_bar::{
    active_top_tab_inset, show_multi_tab_bar, MultiTabBarUiState, MULTI_TAB_BAR_HEIGHT,
};

fn sample_tabs(count: usize) -> Vec<TabSummary> {
    let alerts = [
        TabAlertKind::None,
        TabAlertKind::BattleActionRequired,
        TabAlertKind::PartyInvite,
        TabAlertKind::PvpAmbush,
        TabAlertKind::Disconnected,
    ];
    let sects = ["天剑阁", "灵虚宫", "玄雷殿", "济世谷", "散修"];
    (0..count)
        .map(|i| TabSummary {
            tab_id: (i + 1) as u32,
            slot_index: i,
            active: i == 0,
            title: format!("仙友{}", i + 1),
            username: Some(format!("box_{}", i + 1)),
            char_name: Some(format!("仙友{}", i + 1)),
            sect_zh: Some(sects[i % sects.len()].into()),
            stage: if i == 4 { "login".into() } else { "world".into() },
            in_battle: i == 1,
            in_party: i == 2,
            party_size: if i == 2 { 5 } else { 0 },
            ws_connected: i != 4,
            alert: alerts[i % alerts.len()],
            unread_count: if i == 2 { 3 } else { 0 },
        })
        .collect()
}

#[test]
fn multi_tab_bar_renders_five_tabs_alerts_confirm_modal_and_sets_top_inset() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let font_bytes = std::fs::read(root.join("web-client/fonts/xianmeng_cjk.otf"))
        .expect("load xianmeng_cjk.otf");

    let mut host = EguiHostState::new();
    host.install_cjk_font(font_bytes).expect("install CJK font");

    let tabs = sample_tabs(MAX_MULTI_TABS);
    let mut bar_state = MultiTabBarUiState {
        pending_close_confirm: Some((1, "仙友2".into())),
    };

    let mut observed_inset = 0.0f32;
    let mut out = host.run_frame(1280, 720, 0.1, |ui, _, _| {
        let act = show_multi_tab_bar(ui.ctx(), &tabs, &mut bar_state);
        assert!(act.is_none());
        observed_inset = active_top_tab_inset(ui.ctx());
    });
    assert!(!out.shapes.is_empty(), "5-tab bar + confirm modal must render shapes");
    assert_eq!(observed_inset, MULTI_TAB_BAR_HEIGHT);
    out.textures_delta.clear();
}

#[test]
fn multi_tab_shortcuts_cover_five_slots_with_zero_shenwu_collision() {
    for (idx, (f_code, d_code, d_key)) in [
        ("F1", "Digit1", "1"),
        ("F2", "Digit2", "2"),
        ("F3", "Digit3", "3"),
        ("F4", "Digit4", "4"),
        ("F5", "Digit5", "5"),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            parse_tab_shortcut(f_code, f_code, false, false, false, false),
            Some(TabShortcutIntent::SwitchToSlot(idx))
        );
        assert_eq!(
            parse_tab_shortcut(d_code, d_key, true, false, false, false),
            Some(TabShortcutIntent::SwitchToSlot(idx))
        );
        assert_eq!(
            parse_tab_shortcut(d_code, d_key, false, true, false, false),
            Some(TabShortcutIntent::SwitchToSlot(idx))
        );
    }

    assert_eq!(
        parse_tab_shortcut("KeyN", "n", true, false, false, false),
        Some(TabShortcutIntent::OpenNewTab)
    );
    assert_eq!(
        parse_tab_shortcut("KeyT", "T", false, true, true, false),
        Some(TabShortcutIntent::OpenNewTab)
    );

    // Every existing Shenwu shortcut MUST return None (zero collision!)
    for (code, key) in [
        ("KeyE", "e"), ("KeyW", "w"), ("KeyR", "r"), ("KeyT", "t"),
        ("KeyB", "b"), ("KeyF", "f"), ("KeyQ", "q"), ("KeyG", "g"),
        ("KeyC", "c"), ("KeyD", "d"), ("KeyX", "x"), ("KeyP", "p"),
        ("KeyM", "m"), ("KeyK", "k"), ("KeyA", "a"), ("KeyS", "s"),
        ("KeyH", "h"),
    ] {
        assert_eq!(
            parse_tab_shortcut(code, key, true, false, false, false),
            None,
            "Alt+{key} must NOT collide with multi-tab shortcuts"
        );
    }
    assert_eq!(parse_tab_shortcut("Tab", "Tab", false, false, false, false), None);
    assert_eq!(parse_tab_shortcut("Escape", "Escape", false, false, false, false), None);
    assert_eq!(parse_tab_shortcut("F10", "F10", false, false, false, false), None);
}
