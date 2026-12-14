//! Pure-functional background-tab alert classification, keepalive scheduling, audio-chime
//! edge detection, and cross-tab duplicate-account warning formatting.

use shared_proto::{AgentEventKind, GameErrorCode, ServerMsg};

use crate::platform::tab_manager::TabAlertKind;

/// Keepalive Ping cadence for background tabs (seconds).
pub const BG_TAB_PING_INTERVAL_SECS: f32 = 8.0;

/// Reconnect backoff interval for disconnected background tabs (seconds).
pub const BG_TAB_RECONNECT_BACKOFF_SECS: f32 = 1.5;

/// Deterministic keepalive action emitted for an inactive tab on each frame tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeepaliveAction {
    None,
    SendPing,
    Reconnect,
}

/// Evaluate whether an inactive tab should send a heartbeat `Ping` or reopen its WebSocket.
pub fn evaluate_tab_keepalive(
    ws_connected: bool,
    ws_connecting: bool,
    now_sec: f32,
    last_ping_sec: f32,
    last_reconnect_sec: f32,
) -> KeepaliveAction {
    if ws_connected {
        if last_ping_sec <= 0.0 || (now_sec - last_ping_sec) >= BG_TAB_PING_INTERVAL_SECS {
            KeepaliveAction::SendPing
        } else {
            KeepaliveAction::None
        }
    } else if !ws_connecting
        && (last_reconnect_sec <= 0.0
            || (now_sec - last_reconnect_sec) >= BG_TAB_RECONNECT_BACKOFF_SECS)
    {
        KeepaliveAction::Reconnect
    } else {
        KeepaliveAction::None
    }
}

/// Classify a single `ServerMsg` received by an inactive background tab into `(alert, unread_delta)`.
pub fn classify_background_server_msg(msg: &ServerMsg) -> (TabAlertKind, u16) {
    match msg {
        ServerMsg::BattleStart(_)
        | ServerMsg::BattleReconnect(_)
        | ServerMsg::TurnResolution { .. } => (TabAlertKind::BattleActionRequired, 0),
        ServerMsg::PartyInviteReceived(_) => (TabAlertKind::PartyInvite, 1),
        ServerMsg::AgentAlert {
            kind: AgentEventKind::Ambush,
            ..
        } => (TabAlertKind::PvpAmbush, 1),
        ServerMsg::ChatBroadcast {
            channel: shared_proto::ChatChannelKind::Party | shared_proto::ChatChannelKind::Guild,
            ..
        }
        | ServerMsg::ChatBroadcast {
            recruit_card: Some(_),
            ..
        }
        | ServerMsg::GuildChatBroadcast { .. }
        | ServerMsg::PartyEventNotice { .. } => {
            (TabAlertKind::UnreadChat, 1)
        }
        ServerMsg::Error {
            code: GameErrorCode::DuplicateLogin | GameErrorCode::SessionInvalidated,
            ..
        } => (TabAlertKind::Disconnected, 1),
        _ => (TabAlertKind::None, 0),
    }
}

/// Merge an entire batch of background incoming messages onto `(current_alert, current_unread)`.
pub fn merge_background_messages(
    current_alert: TabAlertKind,
    current_unread: u16,
    msgs: &[ServerMsg],
) -> (TabAlertKind, u16) {
    let mut alert = current_alert;
    let mut unread = current_unread;
    for msg in msgs {
        let (next_a, delta) = classify_background_server_msg(msg);
        alert = alert.merge(next_a);
        unread = unread.saturating_add(delta);
    }
    (alert, unread)
}

/// Edge-triggered subtle chime guard: fires ONLY when an inactive tab escalates into an urgent alert.
pub const fn should_play_background_chime(prev: TabAlertKind, next: TabAlertKind) -> bool {
    matches!(
        next,
        TabAlertKind::BattleActionRequired | TabAlertKind::PartyInvite | TabAlertKind::PvpAmbush
    ) && next.priority() > prev.priority()
}

/// Format an in-card warning when the typed/selected username is already online in another tab.
pub fn duplicate_login_warning_text(existing_slot_1based: usize, username: &str) -> String {
    format!(
        "账号「{}」已在窗口 #{} 在线，继续登录将顶下原窗口",
        username.trim(),
        existing_slot_1based
    )
}
