//! Pure-functional built-in multi-tab session coordinator (hard cap `MAX_MULTI_TABS = 5`).
//!
//! Compiles on both Native and `wasm32` so all slot lifecycle invariants, cap enforcement,
//! close-tab index preservation, duplicate-login conflict detection, and alert badge priorities
//! are exhaustively unit-tested natively and reused directly by the WASM client & egui tab bar.

use serde::{Deserialize, Serialize};

/// Hard built-in multi-box concurrency ceiling (5 concurrent isolated client sessions).
pub const MAX_MULTI_TABS: usize = 5;

/// Background/active alert severity displayed as a pill dot on the built-in top tab strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TabAlertKind {
    #[default]
    None,
    UnreadChat,
    PartyInvite,
    BattleActionRequired,
    PvpAmbush,
    Disconnected,
}

impl TabAlertKind {
    /// Higher number indicates higher urgency when merging multiple background events on one tab.
    pub const fn priority(self) -> u8 {
        match self {
            Self::None => 0,
            Self::UnreadChat => 1,
            Self::PartyInvite => 2,
            Self::BattleActionRequired => 3,
            Self::Disconnected => 4,
            Self::PvpAmbush => 5,
        }
    }

    /// Pure priority merge keeping the more urgent alert badge.
    pub const fn merge(self, incoming: Self) -> Self {
        if incoming.priority() >= self.priority() {
            incoming
        } else {
            self
        }
    }

    /// Short Chinese indicator tooltip/badge label (all glyphs covered by `xianmeng_cjk.otf`).
    pub const fn label_zh(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::UnreadChat => Some("新消息"),
            Self::PartyInvite => Some("组队邀请"),
            Self::BattleActionRequired => Some("待操作"),
            Self::Disconnected => Some("断线"),
            Self::PvpAmbush => Some("遇袭"),
        }
    }
}

/// Read-only per-tab status summary rendered by the top Guofeng tab bar & exported to diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabSummary {
    pub tab_id: u32,
    pub slot_index: usize,
    pub active: bool,
    pub title: String,
    pub username: Option<String>,
    pub char_name: Option<String>,
    pub sect_zh: Option<String>,
    pub stage: String,
    pub in_battle: bool,
    pub in_party: bool,
    pub party_size: usize,
    pub ws_connected: bool,
    pub alert: TabAlertKind,
    pub unread_count: u16,
}

/// Lightweight metadata entry tracked by [`TabRoster`] for pure lifecycle & duplicate-login checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabRosterSlot {
    pub tab_id: u32,
    pub username: Option<String>,
    pub char_name: Option<String>,
    pub in_battle: bool,
    pub alert: TabAlertKind,
    pub unread_count: u16,
}

/// Immutable-style ordered roster of `1..=5` built-in game tabs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabRoster {
    pub slots: Vec<TabRosterSlot>,
    pub active_index: usize,
    pub next_tab_id: u32,
}

/// Outcome describing how the host should react after closing a tab slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseTabOutcome {
    OutOfBounds,
    ClosedInactive { removed_tab_id: u32 },
    ClosedActiveSwitchedTo { removed_tab_id: u32, next_active_index: usize },
    ResetLastTabToLogin { tab_id: u32 },
}

impl TabRoster {
    /// Initial single-tab roster starting with `tab_id = 1`.
    pub fn single_initial() -> Self {
        Self {
            slots: vec![TabRosterSlot {
                tab_id: 1,
                username: None,
                char_name: None,
                in_battle: false,
                alert: TabAlertKind::None,
                unread_count: 0,
            }],
            active_index: 0,
            next_tab_id: 2,
        }
    }
}

/// Returns `true` if another tab may be opened (`slots.len() < MAX_MULTI_TABS`).
pub fn can_open_new_tab(roster: &TabRoster) -> bool {
    roster.slots.len() < MAX_MULTI_TABS
}

/// Purely open a new tab and switch focus to it, rejecting once `MAX_MULTI_TABS` is reached.
pub fn open_tab(roster: &TabRoster) -> Result<(TabRoster, u32), &'static str> {
    if !can_open_new_tab(roster) {
        return Err("内置多开最多支持 5 个窗口");
    }
    let mut next = roster.clone();
    let new_id = next.next_tab_id;
    next.next_tab_id = next.next_tab_id.saturating_add(1);
    next.slots.push(TabRosterSlot {
        tab_id: new_id,
        username: None,
        char_name: None,
        in_battle: false,
        alert: TabAlertKind::None,
        unread_count: 0,
    });
    next.active_index = next.slots.len() - 1;
    Ok((next, new_id))
}

/// Purely switch active focus to `target_index` if in bounds, clearing read-only unread counters.
pub fn switch_tab(roster: &TabRoster, target_index: usize) -> Option<TabRoster> {
    if target_index >= roster.slots.len() {
        return None;
    }
    let mut next = roster.clone();
    next.active_index = target_index;
    if let Some(slot) = next.slots.get_mut(target_index) {
        if matches!(slot.alert, TabAlertKind::UnreadChat | TabAlertKind::PartyInvite) {
            slot.alert = TabAlertKind::None;
        }
        slot.unread_count = 0;
    }
    Some(next)
}

/// Purely close `target_index`, preserving invariant `1 <= slots.len() <= MAX_MULTI_TABS`.
pub fn close_tab(roster: &TabRoster, target_index: usize) -> (TabRoster, CloseTabOutcome) {
    if target_index >= roster.slots.len() {
        return (roster.clone(), CloseTabOutcome::OutOfBounds);
    }
    let mut next = roster.clone();
    if next.slots.len() == 1 {
        let tab_id = next.slots[0].tab_id;
        next.slots[0] = TabRosterSlot {
            tab_id,
            username: None,
            char_name: None,
            in_battle: false,
            alert: TabAlertKind::None,
            unread_count: 0,
        };
        next.active_index = 0;
        return (next, CloseTabOutcome::ResetLastTabToLogin { tab_id });
    }

    let removed = next.slots.remove(target_index);
    if target_index == next.active_index {
        let next_idx = target_index.min(next.slots.len() - 1);
        next.active_index = next_idx;
        (
            next,
            CloseTabOutcome::ClosedActiveSwitchedTo {
                removed_tab_id: removed.tab_id,
                next_active_index: next_idx,
            },
        )
    } else {
        if target_index < next.active_index {
            next.active_index = next.active_index.saturating_sub(1);
        }
        (
            next,
            CloseTabOutcome::ClosedInactive {
                removed_tab_id: removed.tab_id,
            },
        )
    }
}

/// Collect trimmed non-empty usernames currently active on tabs other than `exclude_tab_id`.
pub fn active_usernames_excluding(roster: &TabRoster, exclude_tab_id: u32) -> Vec<String> {
    roster
        .slots
        .iter()
        .filter(|s| s.tab_id != exclude_tab_id)
        .filter_map(|s| s.username.as_deref().map(str::trim).filter(|u| !u.is_empty()))
        .map(str::to_string)
        .collect()
}

/// Return 1-based slot number if `candidate_username` is already logged in on another tab.
pub fn find_duplicate_username_slot(
    roster: &TabRoster,
    candidate_username: &str,
    exclude_tab_id: u32,
) -> Option<usize> {
    let needle = candidate_username.trim();
    if needle.is_empty() {
        return None;
    }
    roster.slots.iter().enumerate().find_map(|(idx, slot)| {
        if slot.tab_id != exclude_tab_id
            && slot.username.as_deref().map(str::trim) == Some(needle)
        {
            Some(idx + 1)
        } else {
            None
        }
    })
}

/// Keyboard shortcut intent for built-in 1..=5 multi-tab switching & opening.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabShortcutIntent {
    SwitchToSlot(usize),
    OpenNewTab,
}

/// Pure zero-conflict multi-tab hotkey parser (strictly avoids all Shenwu `Alt+<letter>`, `Tab`, `Esc`, `F10`).
/// Supports `F1`..`F5`, `Alt+1`..`Alt+5`, `Ctrl+1`..`Ctrl+5` for switching, and `Alt+N` / `Ctrl+Shift+T` for new tab.
pub fn parse_tab_shortcut(
    code: &str,
    key: &str,
    alt: bool,
    ctrl: bool,
    shift: bool,
    meta: bool,
) -> Option<TabShortcutIntent> {
    if !alt && !ctrl && !shift && !meta {
        let f_slot = match code {
            "F1" => Some(0),
            "F2" => Some(1),
            "F3" => Some(2),
            "F4" => Some(3),
            "F5" => Some(4),
            _ => match key {
                "F1" => Some(0),
                "F2" => Some(1),
                "F3" => Some(2),
                "F4" => Some(3),
                "F5" => Some(4),
                _ => None,
            },
        };
        if let Some(slot) = f_slot {
            return Some(TabShortcutIntent::SwitchToSlot(slot));
        }
    }

    let digit_slot = match code {
        "Digit1" => Some(0),
        "Digit2" => Some(1),
        "Digit3" => Some(2),
        "Digit4" => Some(3),
        "Digit5" => Some(4),
        _ => match key {
            "1" => Some(0),
            "2" => Some(1),
            "3" => Some(2),
            "4" => Some(3),
            "5" => Some(4),
            _ => None,
        },
    };
    if let Some(slot) = digit_slot {
        if !meta && !shift && (alt ^ ctrl) {
            return Some(TabShortcutIntent::SwitchToSlot(slot));
        }
    }

    if alt && !ctrl && !shift && !meta && (code == "KeyN" || key.eq_ignore_ascii_case("n")) {
        return Some(TabShortcutIntent::OpenNewTab);
    }
    if ctrl && shift && !alt && !meta && (code == "KeyT" || key.eq_ignore_ascii_case("t")) {
        return Some(TabShortcutIntent::OpenNewTab);
    }
    None
}

/// Format compact tab caption (`角色名` > `账号` > `窗口 #N`).
pub fn compute_tab_display_title(
    slot_index: usize,
    char_name: Option<&str>,
    username: Option<&str>,
) -> String {
    if let Some(cname) = char_name.map(str::trim).filter(|s| !s.is_empty()) {
        return cname.to_string();
    }
    if let Some(uname) = username.map(str::trim).filter(|s| !s.is_empty()) {
        return uname.to_string();
    }
    format!("窗口 {}", slot_index + 1)
}
