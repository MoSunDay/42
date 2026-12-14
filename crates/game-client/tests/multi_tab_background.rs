//! TODO #5 verification: Non-blocking background-tab keepalive scheduling, incoming ServerMsg
//! alert classification & priority merging, edge-triggered audio chime isolation, duplicate-login
//! warning text, and pure-functional (zero `class`) `web-client/boot_shell.js` contract.

use std::path::Path;

use game_client::platform::tab_alerts::{
    classify_background_server_msg, duplicate_login_warning_text, evaluate_tab_keepalive,
    merge_background_messages, should_play_background_chime, KeepaliveAction,
    BG_TAB_PING_INTERVAL_SECS, BG_TAB_RECONNECT_BACKOFF_SECS,
};
use game_client::platform::tab_manager::TabAlertKind;
use shared_proto::{AgentEventKind, GameErrorCode, PartyGoalTag, PartyInviteView, ServerMsg};

#[test]
fn background_keepalive_schedules_ping_and_reconnect_backoff() {
    assert_eq!(
        evaluate_tab_keepalive(true, false, 1.0, 0.0, 0.0),
        KeepaliveAction::SendPing
    );
    assert_eq!(
        evaluate_tab_keepalive(true, false, 5.0, 1.0, 0.0),
        KeepaliveAction::None
    );
    assert_eq!(
        evaluate_tab_keepalive(true, false, 1.0 + BG_TAB_PING_INTERVAL_SECS, 1.0, 0.0),
        KeepaliveAction::SendPing
    );
    assert_eq!(
        evaluate_tab_keepalive(false, true, 10.0, 1.0, 1.0),
        KeepaliveAction::None
    );
    assert_eq!(
        evaluate_tab_keepalive(false, false, 2.0, 1.0, 1.0),
        KeepaliveAction::None
    );
    assert_eq!(
        evaluate_tab_keepalive(
            false,
            false,
            1.0 + BG_TAB_RECONNECT_BACKOFF_SECS,
            1.0,
            1.0
        ),
        KeepaliveAction::Reconnect
    );
}

#[test]
fn background_messages_merge_by_priority_and_chime_only_on_urgent_upgrade() {
    let invite = ServerMsg::PartyInviteReceived(PartyInviteView {
        party_id: 77,
        leader_char_id: 101,
        leader_name: "青云剑尊".into(),
        goal_tag: PartyGoalTag::FivePeaks,
        member_count: 3,
        max_size: 5,
    });
    let chat = ServerMsg::GuildChatBroadcast {
        sender_char_id: 102,
        sender_name: "流风道君".into(),
        message: "五岳开组".into(),
    };
    let ambush = ServerMsg::AgentAlert {
        kind: AgentEventKind::Ambush,
        summary: "野外遇袭".into(),
        detail_json: "{}".into(),
    };
    let kick = ServerMsg::Error {
        code: GameErrorCode::DuplicateLogin,
        message: "账号已在别处登录".into(),
    };

    assert_eq!(
        classify_background_server_msg(&chat),
        (TabAlertKind::UnreadChat, 1)
    );
    assert_eq!(
        classify_background_server_msg(&invite),
        (TabAlertKind::PartyInvite, 1)
    );
    assert_eq!(
        classify_background_server_msg(&ambush),
        (TabAlertKind::PvpAmbush, 1)
    );
    assert_eq!(
        classify_background_server_msg(&kick),
        (TabAlertKind::Disconnected, 1)
    );

    let (alert1, unread1) =
        merge_background_messages(TabAlertKind::None, 0, &[chat.clone(), invite]);
    assert_eq!(alert1, TabAlertKind::PartyInvite);
    assert_eq!(unread1, 2);
    assert!(should_play_background_chime(TabAlertKind::None, alert1));
    // Re-receiving same-level alert must NOT re-trigger audio chime spam
    assert!(!should_play_background_chime(alert1, alert1));

    let (alert2, unread2) = merge_background_messages(alert1, unread1, &[ambush]);
    assert_eq!(alert2, TabAlertKind::PvpAmbush);
    assert_eq!(unread2, 3);
    assert!(should_play_background_chime(alert1, alert2));
    assert!(!should_play_background_chime(
        TabAlertKind::None,
        TabAlertKind::UnreadChat
    ));
}

#[test]
fn duplicate_warning_text_and_boot_shell_remain_class_free() {
    let warn = duplicate_login_warning_text(2, "hero_01");
    assert!(warn.contains("hero_01"));
    assert!(warn.contains("#2"));

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let shell_js = std::fs::read_to_string(root.join("web-client/boot_shell.js"))
        .expect("read boot_shell.js");
    assert!(shell_js.contains("take_background_alert_chime"));
    assert!(shell_js.contains("all_required_map_ids_json"));
    assert!(
        !shell_js.contains("class "),
        "web-client/boot_shell.js must stay strictly pure-functional (zero JS `class`)"
    );
}
