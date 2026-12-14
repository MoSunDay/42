//! Pure-Rust Shenwu / Menghuan keyboard shortcut dispatcher (`Alt+E/W/R/T/B/F/Q/G/C/D/X/P/M/K/A/S/H`,
//! `Tab`, `Esc`, and full in-battle command chords) exposed to the thin WASM shell.

use shared_proto::{AutoCombatPreset, ClientMsg, TurnCommand};
use wasm_bindgen::prelude::*;

use crate::battle_scene::CommandTab;
use crate::platform::PlatformTransport;
use crate::ui::bag_panel::NativeBagTab;
use crate::ui::growth_panel::GrowthTab;
use crate::ui::social_panel::SocialTab;
use crate::ui::ui_battle_rail::commit_turn_action;

use super::WasmBrowserClient;

fn normalize_letter(code: &str, key: &str) -> Option<char> {
    if let Some(rest) = code.strip_prefix("Key") {
        if let Some(ch) = rest.chars().next() {
            return Some(ch.to_ascii_lowercase());
        }
    }
    let mut chars = key.chars();
    let first = chars.next()?;
    if chars.next().is_none() && first.is_ascii_alphabetic() {
        Some(first.to_ascii_lowercase())
    } else {
        None
    }
}

impl WasmBrowserClient {
    fn toggle_bag_tab_shortcut(&mut self, target_tab: NativeBagTab) {
        if self.item_ui.bag_open && self.item_ui.bag_state.active_tab == target_tab {
            self.item_ui.bag_open = false;
        } else {
            self.item_ui.bag_state.active_tab = target_tab;
            self.item_ui.bag_open = true;
            if target_tab == NativeBagTab::MarketAllCategories {
                let q = crate::ui::bag_panel::build_market_filter_query(&self.item_ui.bag_state);
                self.send_shortcut_msg(&q);
            }
        }
    }

    fn toggle_growth_tab_shortcut(&mut self, target_tab: GrowthTab) {
        if self.rust_growth_panel_open && self.growth_panel.active_tab == target_tab {
            self.rust_growth_panel_open = false;
        } else {
            self.growth_panel.active_tab = target_tab;
            if let Some(ref snap) = self.self_char_cache {
                self.growth_panel.sync_char(snap.clone());
            }
            self.rust_growth_panel_open = true;
        }
    }

    fn toggle_social_tab_shortcut(&mut self, target_tab: SocialTab) {
        if self.rust_social_panel_open && self.social_panel.active_tab == target_tab {
            self.rust_social_panel_open = false;
        } else {
            self.social_panel.active_tab = target_tab;
            self.rust_social_panel_open = true;
            self.send_shortcut_msg(&ClientMsg::QueryGuildWar);
            if matches!(target_tab, SocialTab::MarketAPlus) {
                let msg = self.social_panel.request_market_query();
                self.send_shortcut_msg(&msg);
            } else if self.self_char_cache.as_ref().is_some_and(|c| c.guild_id.is_some()) {
                self.send_shortcut_msg(&ClientMsg::Guild(shared_proto::GuildCommand::Query));
            }
        }
    }

    fn send_shortcut_msg(&mut self, msg: &ClientMsg) {
        if let Some(ref mut tr) = self.transport {
            let _ = tr.send(msg);
        }
    }

    fn handle_battle_alt_shortcut(&mut self, ch: char) -> bool {
        if ch == 's' {
            self.world_hud_ui.settings.open = !self.world_hud_ui.settings.open;
            return true;
        }
        if ch == 'h' {
            self.world_hud_ui.hotkey_help_open = !self.world_hud_ui.hotkey_help_open;
            return true;
        }
        let Some(turn) = self.battle_state.snapshot.as_ref().map(|s| s.turn) else {
            return false;
        };
        let playing = self.battle_state.is_playing_events();
        let submitted = self.battle_state.submitted_turn == Some(turn);
        let locked = playing || submitted || self.battle_state.settlement.is_some();
        let pet_phase = self.battle_rail_ui.queued_hero_cmd.is_some();

        match ch {
            'w' | 'q' if !locked => {
                self.battle_rail_ui.toggle_drawer_tab(CommandTab::Skills, &mut self.battle_state);
                true
            }
            'a' if !locked => {
                self.battle_rail_ui.begin_basic_attack_targeting(&mut self.battle_state);
                true
            }
            'e' if !locked => {
                self.battle_rail_ui.toggle_drawer_tab(CommandTab::Medicines, &mut self.battle_state);
                true
            }
            'r' if !locked && !pet_phase => {
                self.battle_rail_ui.toggle_drawer_tab(CommandTab::SummonPets, &mut self.battle_state);
                true
            }
            'f' if !locked && !pet_phase => {
                self.battle_rail_ui.toggle_drawer_tab(CommandTab::Artifacts, &mut self.battle_state);
                true
            }
            't' if !locked => {
                self.battle_rail_ui.begin_protect_targeting(&mut self.battle_state);
                true
            }
            'd' if !locked => {
                self.battle_rail_ui.pending_action = None;
                self.battle_state.set_hovered_skill(None);
                let mut outbound = Vec::new();
                commit_turn_action(&mut self.battle_rail_ui, &mut self.battle_state, TurnCommand::Defend, &mut outbound);
                for msg in &outbound {
                    self.send_shortcut_msg(msg);
                }
                true
            }
            'z' | 'g' => {
                let is_auto = self.battle_state.auto_preset != AutoCombatPreset::Manual;
                let next = if is_auto { AutoCombatPreset::Manual } else { AutoCombatPreset::Balanced };
                let msg = self.battle_state.set_auto_combat(next);
                self.send_shortcut_msg(&msg);
                true
            }
            'h' => {
                self.world_hud_ui.hotkey_help_open = !self.world_hud_ui.hotkey_help_open;
                true
            }
            _ => false,
        }
    }

    fn handle_world_alt_shortcut(&mut self, ch: char) -> bool {
        match ch {
            // Classic Shenwu core shortcuts
            'e' => self.toggle_bag_tab_shortcut(NativeBagTab::Bag),
            'w' => {
                self.world_hud_ui.stats_open = !self.world_hud_ui.stats_open;
            }
            'r' => {
                self.toggle_rust_pet_panel();
            }
            't' => {
                self.toggle_rust_party_panel();
            }
            'b' | 'f' => self.toggle_social_tab_shortcut(SocialTab::GuildHall),
            'q' => self.toggle_social_tab_shortcut(SocialTab::WorldDropCodex),
            'g' => self.toggle_growth_tab_shortcut(GrowthTab::EquipmentAndGems),
            'c' => self.toggle_growth_tab_shortcut(GrowthTab::TalentRoutes),
            'd' => self.toggle_growth_tab_shortcut(GrowthTab::ArtifactRecharge),
            'x' | 'v' => self.toggle_bag_tab_shortcut(NativeBagTab::MarketAllCategories),
            'p' => self.toggle_bag_tab_shortcut(NativeBagTab::Warehouse),
            'm' => {
                self.toggle_rust_world_map();
            }
            'k' => self.toggle_social_tab_shortcut(SocialTab::GuildWar),
            'a' => {
                let msg = crate::ui::challenge_tier_state::build_open_dialogue_msg(
                    game_data::DialogueChallengeKind::DaoSparring,
                    &self.active_map_id,
                    None,
                    None,
                );
                self.send_shortcut_msg(&msg);
            }
            's' => {
                self.world_hud_ui.settings.open = !self.world_hud_ui.settings.open;
            }
            'h' => {
                self.world_hud_ui.hotkey_help_open = !self.world_hud_ui.hotkey_help_open;
            }
            _ => return false,
        }
        true
    }

    pub(super) fn sync_system_settings_to_battle(&mut self) {
        if !self.world_hud_ui.settings.battle_sync_dirty {
            return;
        }
        self.world_hud_ui.settings.battle_sync_dirty = false;
        let cam = match self.world_hud_ui.settings.camera_preset {
            1 => crate::battle_camera::CameraMotionPreset::Reduced,
            2 => crate::battle_camera::CameraMotionPreset::Static,
            _ => crate::battle_camera::CameraMotionPreset::Standard,
        };
        let spd = match self.world_hud_ui.settings.battle_speed {
            1 => crate::battle_scene::PlaybackSpeedPreset::Brisk135x,
            2 => crate::battle_scene::PlaybackSpeedPreset::Swift175x,
            _ => crate::battle_scene::PlaybackSpeedPreset::Classic1x,
        };
        self.battle_state.set_camera_motion_preset(cam);
        self.battle_state.set_playback_speed(spd);
        if let Some(ref mut dojo) = self.dojo_state {
            dojo.set_camera_motion_preset(cam);
        }
    }
}

#[wasm_bindgen]
impl WasmBrowserClient {
    /// Unified Shenwu / Menghuan keyboard shortcut handler; returns `true` when consumed (caller calls `preventDefault`).
    pub fn handle_shenwu_shortcut(
        &mut self,
        code: &str,
        key: &str,
        alt: bool,
        ctrl: bool,
        shift: bool,
        meta: bool,
    ) -> bool {
        if let Some(tab_intent) =
            crate::platform::tab_manager::parse_tab_shortcut(code, key, alt, ctrl, shift, meta)
        {
            return match tab_intent {
                crate::platform::tab_manager::TabShortcutIntent::SwitchToSlot(idx) => {
                    self.switch_tab_internal(idx)
                }
                crate::platform::tab_manager::TabShortcutIntent::OpenNewTab => {
                    self.open_new_tab_internal().is_ok()
                }
            };
        }

        // Dev diagnostic probe moved to F10 / Ctrl+Alt+D / Alt+Shift+D so Alt+R is strictly Pets!
        let is_diag = code == "F10"
            || key == "F10"
            || (alt && (ctrl || shift) && normalize_letter(code, key) == Some('d'));
        if is_diag {
            self.egui_host.diag_visible = !self.egui_host.diag_visible;
            return true;
        }

        if key == "Escape" || code == "Escape" {
            if self.in_battle && self.rust_battle_ui_enabled {
                if self.world_hud_ui.hotkey_help_open {
                    self.world_hud_ui.hotkey_help_open = false;
                    return true;
                }
                if self.world_hud_ui.settings.open {
                    self.world_hud_ui.settings.open = false;
                    return true;
                }
                if self.battle_rail_ui.cancel_pending_action(&mut self.battle_state) {
                    return true;
                }
                if self.battle_rail_ui.drawer_open {
                    self.battle_rail_ui.drawer_open = false;
                    self.battle_state.set_hovered_skill(None);
                    return true;
                }
                return false;
            }
            return self.close_top_rust_window();
        }

        if alt && !ctrl && !meta && !shift {
            let Some(ch) = normalize_letter(code, key) else {
                return false;
            };
            if self.in_battle && self.rust_battle_ui_enabled {
                return self.handle_battle_alt_shortcut(ch);
            }
            if self.rust_world_ui_active() {
                return self.handle_world_alt_shortcut(ch);
            }
            return false;
        }

        if !alt && !ctrl && !meta && self.rust_world_ui_active() {
            if code == "Tab" || key == "Tab" {
                self.toggle_rust_world_map();
                return true;
            }
            // Backward-compatible single-key fallback aliases
            if let Some(ch) = normalize_letter(code, key) {
                match ch {
                    'b' => self.toggle_bag_tab_shortcut(NativeBagTab::Bag),
                    'p' => {
                        self.toggle_rust_pet_panel();
                    }
                    'u' => {
                        self.toggle_rust_party_panel();
                    }
                    'm' => {
                        self.toggle_rust_world_map();
                    }
                    'g' => self.toggle_growth_tab_shortcut(GrowthTab::EquipmentAndGems),
                    'k' => self.toggle_growth_tab_shortcut(GrowthTab::TalentRoutes),
                    'l' => self.toggle_social_tab_shortcut(SocialTab::GuildHall),
                    _ => return false,
                }
                return true;
            }
        }
        false
    }

    pub fn open_rust_char_stats(&mut self, open: bool) {
        self.world_hud_ui.stats_open = open;
    }

    pub fn toggle_rust_char_stats(&mut self) -> bool {
        self.world_hud_ui.stats_open = !self.world_hud_ui.stats_open;
        self.world_hud_ui.stats_open
    }

    pub fn rust_char_stats_open(&self) -> bool {
        self.world_hud_ui.stats_open
    }

    pub fn rust_settings_open(&self) -> bool {
        self.world_hud_ui.settings.open
    }

    pub fn toggle_rust_settings(&mut self) -> bool {
        self.world_hud_ui.settings.open = !self.world_hud_ui.settings.open;
        self.world_hud_ui.settings.open
    }

    pub fn audio_settings_json(&self) -> String {
        let (bgm, sfx) = self.world_hud_ui.settings.effective_audio_gains();
        format!(r#"{{"bgm":{bgm:.3},"sfx":{sfx:.3}}}"#)
    }

    pub fn battle_pending_target_active(&self) -> bool {
        self.in_battle && self.battle_rail_ui.pending_action.is_some()
    }

    pub fn cancel_battle_pending_target(&mut self) -> bool {
        if self.in_battle {
            self.battle_rail_ui.cancel_pending_action(&mut self.battle_state)
        } else {
            false
        }
    }
}
