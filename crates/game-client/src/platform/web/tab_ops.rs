//! Built-in multi-tab (`1..=5`) host operations & WASM exports on [`WasmBrowserClient`].
//!
//! Uses O(1) field swapping between the mounted active session on `WasmBrowserClient` and
//! `tab_slots: Vec<Option<GameSessionTab>>` so all 18 existing platform bridges remain zero-copy
//! and borrow-conflict free while strictly isolating every tab's WS transport, egui context, and state.

use std::mem::swap;

use wasm_bindgen::prelude::*;

use crate::platform::tab_manager::{
    compute_tab_display_title, TabAlertKind, TabSummary, MAX_MULTI_TABS,
};
use crate::platform::{PlatformTransport, TransportState};

use super::tab_session::GameSessionTab;
use super::WasmBrowserClient;

impl WasmBrowserClient {
    /// Zero-copy O(1) swap between the mounted active tab fields and an inactive `GameSessionTab`.
    pub(super) fn swap_mounted_with_tab(&mut self, other: &mut GameSessionTab) {
        swap(&mut self.active_tab_id, &mut other.tab_id);
        swap(&mut self.camera, &mut other.camera);
        swap(&mut self.world_zoom, &mut other.world_zoom);
        swap(&mut self.showcase_yaw_deg, &mut other.showcase_yaw_deg);
        swap(&mut self.creator_zoom_anim, &mut other.creator_zoom_anim);
        swap(&mut self.scene_state, &mut other.scene_state);
        swap(&mut self.active_map_id, &mut other.active_map_id);
        swap(&mut self.active_map, &mut other.active_map);
        swap(&mut self.player_wx, &mut other.player_wx);
        swap(&mut self.player_wz, &mut other.player_wz);
        swap(&mut self.player_yaw_deg, &mut other.player_yaw_deg);
        swap(&mut self.walk_path, &mut other.walk_path);
        swap(&mut self.walk_dest_marker, &mut other.walk_dest_marker);
        swap(&mut self.wasd_dir, &mut other.wasd_dir);
        swap(&mut self.is_walking, &mut other.is_walking);
        swap(&mut self.pending_interaction, &mut other.pending_interaction);
        swap(&mut self.arrived_interaction, &mut other.arrived_interaction);
        swap(&mut self.peers, &mut other.peers);
        swap(&mut self.last_frame_sec, &mut other.last_frame_sec);
        swap(&mut self.last_sent_tile, &mut other.last_sent_tile);
        swap(&mut self.last_move_sync_sec, &mut other.last_move_sync_sec);
        swap(&mut self.self_char_cache, &mut other.self_char_cache);
        swap(&mut self.battle_state, &mut other.battle_state);
        swap(&mut self.in_battle, &mut other.in_battle);
        swap(&mut self.dojo_state, &mut other.dojo_state);
        swap(&mut self.dojo_speed_scale, &mut other.dojo_speed_scale);
        swap(&mut self.transport, &mut other.transport);
        swap(&mut self.last_ws_url, &mut other.last_ws_url);
        swap(&mut self.egui_host, &mut other.egui_host);
        swap(&mut self.egui_renderer, &mut other.egui_renderer);
        swap(&mut self.pet_workbench, &mut other.pet_workbench);
        swap(&mut self.rust_pet_panel_open, &mut other.rust_pet_panel_open);
        swap(&mut self.item_ui, &mut other.item_ui);
        swap(&mut self.battle_rail_ui, &mut other.battle_rail_ui);
        swap(&mut self.rust_battle_ui_enabled, &mut other.rust_battle_ui_enabled);
        swap(&mut self.auth_creator_ui, &mut other.auth_creator_ui);
        swap(&mut self.sect_hall_ui, &mut other.sect_hall_ui);
        swap(&mut self.rust_auth_ui_enabled, &mut other.rust_auth_ui_enabled);
        swap(&mut self.world_hud_ui, &mut other.world_hud_ui);
        swap(&mut self.world_chat_ui, &mut other.world_chat_ui);
        swap(&mut self.party_panel, &mut other.party_panel);
        swap(&mut self.party_ui_state, &mut other.party_ui_state);
        swap(&mut self.rust_world_ui_enabled, &mut other.rust_world_ui_enabled);
        swap(&mut self.growth_panel, &mut other.growth_panel);
        swap(&mut self.rust_growth_panel_open, &mut other.rust_growth_panel_open);
        swap(&mut self.social_panel, &mut other.social_panel);
        swap(&mut self.rust_social_panel_open, &mut other.rust_social_panel_open);
        swap(&mut self.life_ui, &mut other.life_ui);
        swap(&mut self.life_wb_sel, &mut other.life_wb_sel);
        swap(&mut self.guide_ui, &mut other.guide_ui);
        swap(&mut self.npc_bond_ui, &mut other.npc_bond_ui);
        swap(&mut self.pending_cross_map_nav, &mut other.pending_cross_map_nav);
        swap(&mut self.challenge_dialogue_ui, &mut other.challenge_dialogue_ui);
        swap(&mut self.active_tab_alert, &mut other.alert);
        swap(&mut self.active_tab_unread, &mut other.unread_count);
        swap(&mut self.active_tab_last_ping_sec, &mut other.last_ping_sec);
        swap(
            &mut self.active_tab_last_reconnect_sec,
            &mut other.last_reconnect_sec,
        );
    }

    /// Collect all non-empty usernames currently active across all open tabs.
    pub(super) fn all_open_tab_usernames(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(self.tab_slots.len());
        let cur = self.auth_creator_ui.username.trim();
        if !cur.is_empty() {
            out.push(cur.to_string());
        }
        for slot in self.tab_slots.iter().flatten() {
            let u = slot.auth_creator_ui.username.trim();
            if !u.is_empty() {
                out.push(u.to_string());
            }
        }
        out
    }

    /// Install the shared Noto Sans CJK subset font across the active tab and all inactive tabs.
    pub(super) fn install_shared_cjk_font_all_tabs(&mut self, bytes: &[u8]) -> Result<u32, String> {
        self.shared_cjk_font_bytes = Some(bytes.to_vec());
        let n = self.egui_host.install_cjk_font(bytes.to_vec())? as u32;
        for tab in self.tab_slots.iter_mut().flatten() {
            let _ = tab.egui_host.install_cjk_font(bytes.to_vec());
        }
        Ok(n)
    }

    /// Keep HiDPI `pixels_per_point` synchronized across all open tabs on resize.
    pub(super) fn set_shared_egui_ppp_all_tabs(&mut self, ppp: f32) {
        self.shared_egui_ppp = ppp;
        self.egui_host.set_pixels_per_point(ppp);
        for tab in self.tab_slots.iter_mut().flatten() {
            tab.egui_host.set_pixels_per_point(ppp);
        }
    }

    /// Open a new isolated tab (hard cap `MAX_MULTI_TABS = 5`) and switch focus to it.
    pub(super) fn open_new_tab_internal(&mut self) -> Result<u32, String> {
        if self.tab_slots.len() >= MAX_MULTI_TABS {
            return Err(format!("内置多开最多支持 {MAX_MULTI_TABS} 个窗口"));
        }
        let open_users = self.all_open_tab_usernames();
        let active_refs: Vec<&str> = open_users.iter().map(String::as_str).collect();
        let new_id = self.next_tab_id;
        self.next_tab_id = self.next_tab_id.saturating_add(1);

        let ws_url = self
            .default_ws_url
            .as_deref()
            .or(self.last_ws_url.as_deref());
        let new_tab = GameSessionTab::new_fresh(
            new_id,
            self.renderer.device(),
            self.surface_config.format,
            &self.game_data,
            &self.catalog,
            self.shared_cjk_font_bytes.as_deref(),
            self.shared_egui_ppp,
            self.world_hud_ui.settings.clone(),
            &self.remembered_accounts,
            &active_refs,
            ws_url,
        );
        self.tab_slots.push(Some(new_tab));
        let target_idx = self.tab_slots.len() - 1;
        let _ = self.switch_tab_internal(target_idx);
        Ok(new_id)
    }

    /// Switch active rendering & input focus to `target_idx` (O(1) slot swap).
    pub(super) fn switch_tab_internal(&mut self, target_idx: usize) -> bool {
        if target_idx >= self.tab_slots.len() {
            return false;
        }
        if target_idx == self.active_tab_idx {
            self.clear_active_tab_read_alerts();
            return true;
        }
        let Some(mut incoming) = self.tab_slots[target_idx].take() else {
            return false;
        };
        self.wasd_dir = (0.0, 0.0);
        self.egui_host.push_pointer_gone();
        self.swap_mounted_with_tab(&mut incoming);
        // `incoming` now holds the previously mounted tab; store it back into the previous slot.
        let prev_idx = self.active_tab_idx;
        self.tab_slots[prev_idx] = Some(incoming);
        self.active_tab_idx = target_idx;
        self.clear_active_tab_read_alerts();
        true
    }

    /// Close `target_idx`, cleanly releasing its WebSocket transport and keeping `1..=5` tabs valid.
    pub(super) fn close_tab_internal(&mut self, target_idx: usize) -> bool {
        if target_idx >= self.tab_slots.len() {
            return false;
        }
        if self.tab_slots.len() == 1 {
            self.perform_logout_to_login(
                true,
                Some(("已重置当前窗口，可重新选择账号登录".to_string(), false)),
                true,
            );
            self.active_tab_alert = TabAlertKind::None;
            self.active_tab_unread = 0;
            return true;
        }
        if target_idx != self.active_tab_idx {
            // Dropping `GameSessionTab` automatically closes its `WebSocketTransport`.
            let _dropped = self.tab_slots.remove(target_idx);
            if target_idx < self.active_tab_idx {
                self.active_tab_idx = self.active_tab_idx.saturating_sub(1);
            }
            return true;
        }

        // Closing the active tab: swap in a neighbor first, then drop the closed tab cleanly.
        let neighbor_idx = if target_idx + 1 < self.tab_slots.len() {
            target_idx + 1
        } else {
            target_idx - 1
        };
        if !self.switch_tab_internal(neighbor_idx) {
            return false;
        }
        let _dropped = self.tab_slots.remove(target_idx);
        if target_idx < self.active_tab_idx {
            self.active_tab_idx = self.active_tab_idx.saturating_sub(1);
        }
        true
    }

    fn clear_active_tab_read_alerts(&mut self) {
        if matches!(
            self.active_tab_alert,
            TabAlertKind::UnreadChat | TabAlertKind::PartyInvite | TabAlertKind::PvpAmbush
        ) {
            self.active_tab_alert = TabAlertKind::None;
        }
        self.active_tab_unread = 0;
    }

    fn build_active_tab_summary(&self) -> TabSummary {
        let username = {
            let u = self.auth_creator_ui.username.trim();
            if u.is_empty() {
                None
            } else {
                Some(u.to_string())
            }
        };
        let char_name = self.self_char_cache.as_ref().map(|c| c.name.clone());
        let sect_zh = self.self_char_cache.as_ref().map(|c| {
            if c.sect_chosen {
                crate::ui::ui_world_hud::class_zh_name(c.class_id).to_string()
            } else {
                "散修".to_string()
            }
        });
        let party_size = self
            .party_panel
            .party
            .as_ref()
            .map(|p| p.members.len())
            .unwrap_or(0);
        let ws_connected = self
            .transport
            .as_ref()
            .is_some_and(|t| t.state() == TransportState::Connected);
        TabSummary {
            tab_id: self.active_tab_id,
            slot_index: self.active_tab_idx,
            active: true,
            title: compute_tab_display_title(
                self.active_tab_idx,
                char_name.as_deref(),
                username.as_deref(),
            ),
            username,
            char_name,
            sect_zh,
            stage: self.auth_creator_ui.stage_str().to_string(),
            in_battle: self.in_battle,
            in_party: party_size > 0,
            party_size,
            ws_connected,
            alert: self.active_tab_alert,
            unread_count: self.active_tab_unread,
        }
    }

    /// Execute a user action emitted by the pure-Rust top multi-tab bar.
    pub(super) fn apply_multi_tab_ui_action(
        &mut self,
        action: Option<crate::ui::ui_multi_tab_bar::MultiTabUiAction>,
    ) {
        match action {
            Some(crate::ui::ui_multi_tab_bar::MultiTabUiAction::SwitchTab(idx)) => {
                let _ = self.switch_tab_internal(idx);
            }
            Some(crate::ui::ui_multi_tab_bar::MultiTabUiAction::OpenNewTab) => {
                let _ = self.open_new_tab_internal();
            }
            Some(crate::ui::ui_multi_tab_bar::MultiTabUiAction::CloseTab(idx)) => {
                let _ = self.close_tab_internal(idx);
            }
            None => {}
        }
    }

    /// Collect ordered read-only summaries across all `1..=5` open tabs.
    pub(super) fn collect_tab_summaries(&self) -> Vec<TabSummary> {
        let mut out = Vec::with_capacity(self.tab_slots.len());
        for (idx, slot) in self.tab_slots.iter().enumerate() {
            if idx == self.active_tab_idx {
                out.push(self.build_active_tab_summary());
            } else if let Some(tab) = slot {
                out.push(tab.build_summary(idx));
            }
        }
        out
    }
}

#[wasm_bindgen]
impl WasmBrowserClient {
    pub fn tab_count(&self) -> usize {
        self.tab_slots.len()
    }

    pub fn max_tabs(&self) -> usize {
        MAX_MULTI_TABS
    }

    pub fn active_tab_index(&self) -> usize {
        self.active_tab_idx
    }

    pub fn open_new_tab(&mut self) -> Result<u32, JsValue> {
        self.open_new_tab_internal().map_err(|e| JsValue::from_str(&e))
    }

    pub fn switch_tab(&mut self, index: usize) -> bool {
        self.switch_tab_internal(index)
    }

    pub fn close_tab(&mut self, index: usize) -> bool {
        self.close_tab_internal(index)
    }

    pub fn tab_summaries_json(&self) -> String {
        serde_json::to_string(&self.collect_tab_summaries()).unwrap_or_else(|_| "[]".to_string())
    }
}
