//! Non-blocking background-tab network keepalive, state advancement, audio isolation,
//! urgent alert aggregation & cross-tab duplicate-account conflict checks.

use shared_proto::ClientMsg;
use wasm_bindgen::prelude::*;

use crate::platform::account_store::current_unix_ms;
use crate::platform::tab_alerts::{
    duplicate_login_warning_text, evaluate_tab_keepalive, merge_background_messages,
    should_play_background_chime, KeepaliveAction,
};
use crate::platform::tab_manager::TabAlertKind;
use crate::platform::{PlatformTransport, TransportState};

use super::transport::WebSocketTransport;
use super::WasmBrowserClient;

impl WasmBrowserClient {
    /// Pump WS keepalive, incoming messages, and world/battle clocks across ALL inactive tabs
    /// WITHOUT performing any 3D GPU rendering, egui layout, or BGM/battle-SFX audio emission.
    pub(super) fn tick_background_tabs(&mut self, time_sec: f32, dt: f32) {
        let total = self.tab_slots.len();
        if total <= 1 {
            self.sync_active_duplicate_warning();
            return;
        }
        let orig_active_idx = self.active_tab_idx;

        for idx in 0..total {
            if idx == orig_active_idx {
                continue;
            }
            let Some(mut bg_tab) = self.tab_slots[idx].take() else {
                continue;
            };
            // O(1) temporary mount solely for headless logic/network pumping.
            self.swap_mounted_with_tab(&mut bg_tab);
            self.pump_single_background_tab(time_sec, dt);
            self.swap_mounted_with_tab(&mut bg_tab);
            self.tab_slots[idx] = Some(bg_tab);
        }
        self.active_tab_idx = orig_active_idx;
        self.sync_active_duplicate_warning();
    }

    fn pump_single_background_tab(&mut self, time_sec: f32, dt: f32) {
        let prev_alert = self.active_tab_alert;
        let (ws_connected, ws_connecting) = match self.transport.as_ref().map(|t| t.state()) {
            Some(TransportState::Connected) => (true, false),
            Some(TransportState::Connecting) => (false, true),
            _ => (false, false),
        };

        if !ws_connected && !ws_connecting && self.self_char_cache.is_some() {
            self.active_tab_alert = self.active_tab_alert.merge(TabAlertKind::Disconnected);
        } else if ws_connected && self.active_tab_alert == TabAlertKind::Disconnected {
            self.active_tab_alert = TabAlertKind::None;
        }

        match evaluate_tab_keepalive(
            ws_connected,
            ws_connecting,
            time_sec,
            self.active_tab_last_ping_sec,
            self.active_tab_last_reconnect_sec,
        ) {
            KeepaliveAction::SendPing => {
                self.active_tab_last_ping_sec = time_sec;
                if let Some(ref mut tr) = self.transport {
                    let _ = tr.send(&ClientMsg::Ping {
                        client_time_ms: current_unix_ms().max(0) as u64,
                    });
                }
            }
            KeepaliveAction::Reconnect => {
                self.active_tab_last_reconnect_sec = time_sec;
                let ws_url = self
                    .last_ws_url
                    .clone()
                    .or_else(|| self.default_ws_url.clone());
                if let Some(url) = ws_url {
                    if let Ok(tr) = WebSocketTransport::connect(&url) {
                        self.last_ws_url = Some(url);
                        self.transport = Some(tr);
                    }
                }
            }
            KeepaliveAction::None => {}
        }

        let msgs = self.drain_and_apply_server_messages();
        let (merged_alert, merged_unread) =
            merge_background_messages(self.active_tab_alert, self.active_tab_unread, &msgs);
        self.active_tab_alert = merged_alert;
        self.active_tab_unread = merged_unread;

        // Keep background battle & locomotion clocks alive without rendering 3D passes.
        if self.in_battle {
            self.battle_state.tick(dt);
            // Discard background battle SFX so switching tabs later never replays stale audio bursts.
            let _ = self.battle_state.drain_pending_sfx_cues();
        } else if self.scene_state.mode == "world" {
            self.step_world_locomotion(dt, time_sec);
        }
        self.last_frame_sec = time_sec;

        if should_play_background_chime(prev_alert, self.active_tab_alert) {
            self.bg_alert_chime_pending = true;
        }
    }

    /// Update the active tab's login duplicate-account conflict warning if its username is
    /// already logged into another open tab.
    pub(super) fn sync_active_duplicate_warning(&mut self) {
        if self.self_char_cache.is_some() {
            self.auth_creator_ui.duplicate_tab_warning = None;
            return;
        }
        let candidate = self.auth_creator_ui.username.trim();
        if candidate.is_empty() {
            self.auth_creator_ui.duplicate_tab_warning = None;
            return;
        }
        let mut found_slot: Option<usize> = None;
        for (idx, slot) in self.tab_slots.iter().enumerate() {
            if idx == self.active_tab_idx {
                continue;
            }
            if let Some(tab) = slot {
                let tab_authed = tab.self_char_cache.is_some()
                    || tab.auth_creator_ui.stage != crate::ui::ui_auth_creator::AuthStage::Login;
                if tab_authed && tab.auth_creator_ui.username.trim() == candidate {
                    found_slot = Some(idx + 1);
                    break;
                }
            }
        }
        self.auth_creator_ui.duplicate_tab_warning =
            found_slot.map(|slot_1b| (slot_1b, duplicate_login_warning_text(slot_1b, candidate)));
    }
}

#[wasm_bindgen]
impl WasmBrowserClient {
    /// Edge-triggered flag telling `boot_shell.js` to emit 1 subtle chime for an urgent background alert.
    pub fn take_background_alert_chime(&mut self) -> bool {
        let pending = self.bg_alert_chime_pending;
        self.bg_alert_chime_pending = false;
        pending
    }

    /// Return all distinct map IDs currently needed by active + background tabs for Tier-2 streaming.
    pub fn all_required_map_ids_json(&self) -> String {
        let mut ids: Vec<String> = Vec::with_capacity(self.tab_slots.len());
        if !self.active_map_id.is_empty() {
            ids.push(self.active_map_id.clone());
        }
        for tab in self.tab_slots.iter().flatten() {
            if !tab.active_map_id.is_empty() && !ids.contains(&tab.active_map_id) {
                ids.push(tab.active_map_id.clone());
            }
        }
        serde_json::to_string(&ids).unwrap_or_else(|_| "[]".to_string())
    }
}
