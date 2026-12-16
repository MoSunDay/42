//! WASM `egui-wgpu` overlay pass, Pure-Rust Shenwu/Menghuan Pet Window hosting,
//! direct WASM binary `/ws` dispatch, and thin JS input/CJK-font/IME bridge on `WasmBrowserClient`.

use std::collections::HashMap;

use game_data::Grade;
use shared_proto::ClientMsg;
use wasm_bindgen::prelude::*;

use crate::platform::{PlatformTransport, TransportState};
use crate::render_core::{
    DEFAULT_WORLD_HALF_HEIGHT, MAX_WORLD_HALF_HEIGHT, MIN_WORLD_HALF_HEIGHT,
};
use crate::scene_layout::{tile_to_world, world_to_tile_f32};
use crate::ui::egui_host::EguiHostState;
use crate::ui::growth_panel::GrowthTab;
use crate::ui::party_panel::PartyPanelState;
use crate::ui::social_panel::SocialTab;
use crate::ui::ui_auth_creator::{show_auth_creator_overlay_with_catalog, AuthStage};
use crate::ui::ui_battle_rail::show_battle_rust_hud_with_assets;
use crate::ui::ui_chat_links::{resolve_link_to_inspect, ParsedChatItemLink};
use crate::ui::ui_growth::show_growth_window_with_catalog;
use crate::ui::ui_item_tooltip::ItemTooltipIntent;
use crate::ui::ui_party_formation::show_party_formation_window_with_catalog;
use crate::ui::ui_pet_workbench::show_pet_workbench_window_with_catalog;
use crate::ui::ui_sect_hall::show_sect_hall_ui_with_catalog;
use crate::ui::ui_social::show_social_window_with_catalog;
use crate::ui::ui_world_chat::show_world_chat_panel_with_catalog;
use crate::ui::ui_world_hud::{show_world_rust_hud_full, WorldHudAction, WorldHudContext};

use super::WasmBrowserClient;

impl WasmBrowserClient {
    /// Execute one pure-Rust `egui 0.36` UI frame and composite it onto `view` via `egui-wgpu` (`LoadOp::Load`).
    pub(super) fn render_egui_overlay_pass(
        &mut self,
        view: &wgpu::TextureView,
        time_sec: f32,
        scene_tris: usize,
    ) {
        let phys_w = self.surface_config.width.max(1);
        let phys_h = self.surface_config.height.max(1);
        let backend_name = format!("{:?}", self.boot_info.graphics_backend);
        self.egui_host.step_frame_clock(1.0 / 60.0);
        let cjk_loaded = self.egui_host.cjk_font_loaded();
        let cjk_bytes = self.egui_host.cjk_font_bytes();
        // On wasm32 `egui` builds with `default-features = false` (zero embedded Latin bloat);
        // wait until our async Noto Sans CJK SC subset font finishes loading before painting text.
        if !cjk_loaded {
            return;
        }

        // Pre-warm procedural XianForge pet icon textures (list 48px + portrait 64/112px) into egui cache
        let mut icon_map: HashMap<(String, Grade, u32), egui::TextureId> = HashMap::new();
        let show_battle_hud = self.in_battle && self.rust_battle_ui_enabled;
        if self.rust_pet_panel_open || show_battle_hud {
            let mut reqs: Vec<(String, Grade, u32)> = Vec::new();
            if self.rust_pet_panel_open {
                if let Some(ref snap) = self.pet_workbench.char_snap {
                    for p in &snap.pets {
                        let aid = self
                            .pet_workbench
                            .asset_id_for_archetype(&p.archetype_id)
                            .to_string();
                        reqs.push((aid.clone(), p.grade, 48));
                        if self.pet_workbench.selected_pet_id == Some(p.pet_id) {
                            reqs.push((aid, p.grade, 112));
                        }
                    }
                }
            }
            if show_battle_hud {
                for p in &self.battle_state.pet_roster {
                    let aid = self
                        .game_data
                        .pet(&p.archetype_id)
                        .map(|a| a.asset_id.clone())
                        .unwrap_or_else(|| "pet_paopao".into());
                    reqs.push((aid.clone(), p.grade, 48));
                    reqs.push((aid, p.grade, 64));
                }
            }
            for (aid, grade, sz) in reqs {
                if let Some(tid) = self
                    .egui_host
                    .ensure_procedural_icon(&self.catalog, &aid, grade, sz)
                {
                    icon_map.insert((aid, grade, sz), tid);
                }
            }
        }

        let mut pet_open = self.rust_pet_panel_open;
        let mut growth_open = self.rust_growth_panel_open;
        let mut social_open = self.rust_social_panel_open;
        let mut outbound: Vec<ClientMsg> = Vec::new();
        let mut hud_actions: Vec<WorldHudAction> = Vec::new();
        let mut clicked_chat_link: Option<ParsedChatItemLink> = None;
        let ws_connected = self
            .transport
            .as_ref()
            .is_some_and(|t| t.state() == TransportState::Connected);
        let show_auth_ui = self.rust_auth_ui_enabled && self.self_char_cache.is_none();
        let show_sect_ui =
            self.rust_auth_ui_enabled && self.self_char_cache.is_some() && !show_battle_hud;
        let show_world_hud =
            self.rust_world_ui_enabled && self.self_char_cache.is_some() && !show_battle_hud;
        let player_tile = world_to_tile_f32(self.player_wx, self.player_wz);
        let walk_dest_tile = self.walk_dest_marker.map(|(wx, wz)| {
            let (dx, dy) = world_to_tile_f32(wx, wz);
            (dx.round().max(0.0) as u16, dy.round().max(0.0) as u16)
        });
        let peer_tiles: Vec<(f32, f32)> = self
            .peers
            .values()
            .map(|p| world_to_tile_f32(p.wx, p.wz))
            .collect();
        let active_map_id = self.active_map_id.as_str();
        let active_map = self.active_map.as_ref();
        let guide_beacon_ctx = crate::ui::guide::GuideWorldBeaconCtx { active_map_id, active_map, player_world: (self.player_wx, self.player_wz), camera: &self.camera, viewport_w: phys_w, viewport_h: phys_h };
        let tab_summaries = self.collect_tab_summaries();
        let pet_wb = &mut self.pet_workbench;
        let growth_st = &mut self.growth_panel;
        let social_st = &mut self.social_panel;
        let item_ui = &mut self.item_ui;
        let battle_st = &mut self.battle_state;
        let battle_rail = &mut self.battle_rail_ui;
        let auth_ui = &mut self.auth_creator_ui;
        let sect_ui = &mut self.sect_hall_ui;
        let world_hud_ui = &mut self.world_hud_ui;
        let life_ui = &mut self.life_ui;
        let life_wb_sel = &mut self.life_wb_sel;
        let guide_ui = &mut self.guide_ui;
        let npc_bond_ui = &mut self.npc_bond_ui;
        let npc_talks_today = npc_bond_ui.talks_today_pair();
        let mut npc_modal_actions = Vec::new();
        let mut npc_roster_actions = Vec::new();
        let challenge_dialogue_ui = &mut self.challenge_dialogue_ui;
        let mut guide_actions = Vec::new();
        let (camera, ppp, mut pet_actions) = (self.camera, self.egui_host.pixels_per_point().max(0.5), super::pet_realm_bridge::PetRealmBridgeActions::default());
        let world_chat_ui = &mut self.world_chat_ui;
        let party_panel = &mut self.party_panel;
        let party_ui_state = &mut self.party_ui_state;
        let showcase_yaw = &mut self.showcase_yaw_deg;
        let char_snap = self.self_char_cache.as_ref();
        let game_data = &self.game_data;
        let catalog = &self.catalog;
        let multi_tab_bar_ui = &mut self.multi_tab_bar_ui;
        let mut tab_bar_action = None;

        let mut full_output = self
            .egui_host
            .run_frame(phys_w, phys_h, time_sec as f64, |ui, diag_open, ime_text| {
                tab_bar_action = crate::ui::ui_multi_tab_bar::show_multi_tab_bar(ui.ctx(), &tab_summaries, multi_tab_bar_ui);
                EguiHostState::render_probe_window(
                    ui,
                    diag_open,
                    ime_text,
                    cjk_loaded,
                    cjk_bytes,
                    &backend_name,
                    scene_tris,
                );
                if show_auth_ui {
                    show_auth_creator_overlay_with_catalog(
                        ui.ctx(),
                        auth_ui,
                        Some(catalog),
                        ws_connected,
                        time_sec as f64,
                        showcase_yaw,
                        &mut outbound,
                    );
                }
                if show_world_hud {
                    if let Some(snap) = char_snap {
                        let wctx = WorldHudContext {
                            char_snap: snap,
                            game_data,
                            active_map_id,
                            active_map,
                            player_tile,
                            walk_dest_tile,
                            peer_tiles: &peer_tiles,
                            party_member_count: party_panel.party.as_ref().map_or(0, |p| p.members.len()),
                            has_party_invite: party_panel.pending_invite.is_some(),
                        };
                        world_hud_ui.pet_realm.now_ms = js_sys::Date::now() as u64;
                        world_hud_ui.npc_talks_today = npc_talks_today;
                        world_hud_ui.daily_tracked_id = guide_ui.daily_tracker.pinned_activity_id.clone();
                        show_world_rust_hud_full(
                            ui.ctx(),
                            world_hud_ui,
                            &wctx,
                            Some(catalog),
                            &mut auth_ui.skin,
                            Some(&mut item_ui.icon_cache),
                            &mut outbound,
                            &mut hud_actions,
                        );
                        if let Some(lk) = show_world_chat_panel_with_catalog(
                            ui.ctx(),
                            world_chat_ui,
                            Some(snap),
                            game_data,
                            Some(catalog),
                            &mut auth_ui.skin,
                            &mut outbound,
                        ) {
                            clicked_chat_link = Some(lk);
                        }
                        show_party_formation_window_with_catalog(
                            ui.ctx(),
                            party_ui_state,
                            party_panel,
                            snap,
                            game_data,
                            Some(catalog),
                            &mut auth_ui.skin,
                            &mut outbound,
                        );
                    }
                }
                super::life_bridge::render_wasm_life_overlays(
                    ui.ctx(), life_ui, life_wb_sel, char_snap, game_data, Some(catalog), Some(&mut item_ui.icon_cache), show_world_hud, show_battle_hud,
                    0.016, (js_sys::Date::now()) as i64, &mut outbound,
                );
                super::guide_bridge::render_wasm_guide_overlays(
                    ui.ctx(), guide_ui, npc_talks_today, char_snap, game_data, Some(catalog), &mut auth_ui.skin,
                    show_world_hud, show_battle_hud, Some(&guide_beacon_ctx), 0.016, time_sec, &mut outbound, &mut guide_actions,
                );
                if show_world_hud {
                    crate::ui::npc_bond::show_npc_bond_modal(
                        ui.ctx(),
                        npc_bond_ui,
                        game_data,
                        active_map_id,
                        Some(catalog),
                        &mut auth_ui.skin,
                        &mut outbound,
                        &mut npc_modal_actions,
                    );
                    crate::ui::npc_bond::show_npc_roster_window(
                        ui.ctx(),
                        npc_bond_ui,
                        game_data,
                        Some(catalog),
                        &mut auth_ui.skin,
                        &mut outbound,
                        &mut npc_roster_actions,
                    );
                }
                super::challenge_bridge::render_wasm_challenge_overlays(
                    ui.ctx(), challenge_dialogue_ui, char_snap, game_data, catalog, &mut auth_ui.skin, Some(&mut item_ui.icon_cache), battle_st, show_battle_hud, 0.016, &mut outbound,
                );
                super::pet_realm_bridge::render_wasm_pet_realm_overlays(ui.ctx(), world_hud_ui, char_snap, active_map_id, active_map, game_data, &camera, phys_w, phys_h, ppp, time_sec, show_world_hud, Some(catalog), &mut auth_ui.skin, Some(&mut item_ui.icon_cache), &mut outbound, &mut pet_actions);
                if show_sect_ui {
                    show_sect_hall_ui_with_catalog(
                        ui.ctx(),
                        sect_ui,
                        Some(catalog),
                        &mut auth_ui.skin,
                        char_snap,
                        game_data,
                        show_battle_hud,
                        &mut outbound,
                    );
                }
                if pet_open && !show_battle_hud {
                    show_pet_workbench_window_with_catalog(
                        ui.ctx(),
                        &mut pet_open,
                        pet_wb,
                        Some(catalog),
                        &mut auth_ui.skin,
                        Some(&mut item_ui.icon_cache),
                        &mut outbound,
                    );
                }
                if !show_battle_hud && !show_auth_ui {
                    show_growth_window_with_catalog(
                        ui.ctx(),
                        &mut growth_open,
                        growth_st,
                        Some(catalog),
                        &mut auth_ui.skin,
                        Some(&mut item_ui.icon_cache),
                        &mut outbound,
                    );
                    show_social_window_with_catalog(
                        ui.ctx(),
                        &mut social_open,
                        social_st,
                        Some(catalog),
                        &mut auth_ui.skin,
                        Some(&mut item_ui.icon_cache),
                        &mut outbound,
                    );
                    item_ui.paint_all_skinned(
                        ui.ctx(),
                        char_snap,
                        game_data,
                        Some(catalog),
                        &mut auth_ui.skin,
                    );
                }
                if show_battle_hud {
                    show_battle_rust_hud_with_assets(
                        ui.ctx(), battle_st, battle_rail,
                        |aid, grade, sz| icon_map.get(&(aid.to_string(), grade, sz)).copied(),
                        Some(catalog), Some(&mut item_ui.icon_cache), char_snap, &mut outbound,
                    );
                    if world_hud_ui.settings.open {
                        crate::ui::ui_settings::show_system_settings_window(
                            ui.ctx(), &mut world_hud_ui.settings, &mut world_hud_ui.hotkey_help_open,
                            Some(catalog), &mut auth_ui.skin, true, &mut hud_actions,
                        );
                    }
                    if world_hud_ui.hotkey_help_open {
                        crate::ui::ui_char_stats::show_hotkey_help_window(ui.ctx(), &mut world_hud_ui.hotkey_help_open, Some(catalog), &mut auth_ui.skin);
                    }
                }
            });
        self.rust_pet_panel_open = pet_open;
        self.rust_growth_panel_open = growth_open;
        self.rust_social_panel_open = social_open;
        self.sync_system_settings_to_battle();
        super::guide_bridge::apply_guide_ui_actions(self, guide_actions, &mut outbound);
        super::npc_bond_bridge::apply_npc_modal_actions(self, npc_modal_actions, &mut outbound);
        super::npc_bond_bridge::apply_npc_roster_actions(self, npc_roster_actions, &mut outbound);
        super::pet_realm_bridge::apply_pet_realm_actions(self, pet_actions);
        if self.battle_rail_ui.exit_battle_requested {
            self.battle_rail_ui.exit_battle_requested = false;
            self.exit_battle_scene();
            self.scene_state.mode = "world".to_string();
        }
        if let Some(arrived) = self.arrived_interaction.take() {
            match arrived {
                super::transport::PendingWorldInteraction::Portal { target_map_id, .. } => {
                    outbound.push(ClientMsg::EnterMap { map_id: target_map_id });
                }
                super::transport::PendingWorldInteraction::Npc { label, .. } => {
                    if super::auto_nav::try_handle_npc_arrival(self, &label, &mut outbound) {
                    } else if self.self_char_cache.as_ref().is_some_and(|c| !c.sect_chosen)
                        && (label.contains("仙师") || label.contains("掌门") || label.contains("接引"))
                        && !label.contains("五岳")
                        && !label.contains("演武")
                    {
                        self.open_rust_sect_hall(true);
                    } else if super::pet_realm_bridge::try_route_pet_realm_npc_arrival(self, &label)
                        || super::challenge_bridge::try_route_challenge_npc_arrival(&label, &self.active_map_id, &mut outbound)
                    {
                    } else if label.contains("铁匠") || label.contains("打造") || label.contains("工坊") {
                        self.open_rust_growth_panel("forge");
                    } else if label.contains("灵兽") || label.contains("宠物") {
                        self.open_rust_pet_panel(true);
                    } else if label.contains("交易") || label.contains("坊市") || label.contains("商") {
                        self.item_ui.open_tab("market");
                        outbound.push(ClientMsg::MarketQuery { grade_filter: None, keyword: None });
                    } else {
                        self.open_rust_social_panel("codex");
                    }
                }
                super::transport::PendingWorldInteraction::PetRealmSpawn { spawn_id, .. } => self.world_hud_ui.pet_realm.pending_engage_spawn_id = Some(spawn_id),
            }
        }
        self.sync_auth_store_actions();
        self.apply_multi_tab_ui_action(tab_bar_action);
        let mut logout_triggered = false;
        if self.auth_creator_ui.logout_requested {
            logout_triggered = true;
            self.perform_logout_to_login(false, None, true);
        } else if show_auth_ui {
            self.scene_state.mode = self.auth_creator_ui.stage_str().to_string();
            self.scene_state.login_appearance = Some(self.auth_creator_ui.appearance.clone());
            self.scene_state.login_closeup = self.auth_creator_ui.closeup;
        }
        if let Some(link) = clicked_chat_link {
            if let Some(insp) = resolve_link_to_inspect(&link, &self.game_data) {
                self.item_ui.pinned_item = Some(insp);
            }
        }
        for intent in self.item_ui.drain_intents() {
            if let ItemTooltipIntent::ShareToChat { link_token } = intent {
                self.world_chat_ui.append_link_token(&link_token);
            }
        }
        for act in hud_actions {
            match act {
                WorldHudAction::WalkToTile(tx, ty) => {
                    let _ = self.start_world_path(tile_to_world(tx as f32, ty as f32));
                }
                WorldHudAction::ZoomDelta(d) => {
                    self.world_zoom = (self.world_zoom + d)
                        .clamp(MIN_WORLD_HALF_HEIGHT, MAX_WORLD_HALF_HEIGHT);
                }
                WorldHudAction::ZoomReset => {
                    self.world_zoom = DEFAULT_WORLD_HALF_HEIGHT;
                }
                WorldHudAction::OpenBagTab(tab) => {
                    self.item_ui.open_tab(tab);
                    if tab == "market" {
                        outbound.push(ClientMsg::MarketQuery {
                            grade_filter: None,
                            keyword: None,
                        });
                    }
                }
                WorldHudAction::TogglePets => {
                    let next = !self.rust_pet_panel_open;
                    self.open_rust_pet_panel(next);
                }
                WorldHudAction::ToggleParty => {
                    let next = !self.party_ui_state.open;
                    self.party_ui_state.open = next;
                    if next {
                        outbound.push(PartyPanelState::cmd_query());
                        outbound.push(PartyPanelState::cmd_list_nearby());
                    }
                }
                WorldHudAction::ToggleGrowth => {
                    let next = !self.rust_growth_panel_open;
                    self.rust_growth_panel_open = next;
                    if next {
                        if let Some(ref snap) = self.self_char_cache {
                            self.growth_panel.sync_char(snap.clone());
                        }
                    }
                }
                WorldHudAction::ToggleSocial => {
                    let next = !self.rust_social_panel_open;
                    self.rust_social_panel_open = next;
                    if next {
                        outbound.push(ClientMsg::QueryGuildWar);
                        if self.self_char_cache.as_ref().is_some_and(|c| c.guild_id.is_some()) {
                            outbound.push(ClientMsg::Guild(shared_proto::GuildCommand::Query));
                        }
                    }
                }
                WorldHudAction::ToggleLife => {
                    if self.life_ui.profile.profession.is_some() {
                        self.life_ui.workbench_open = !self.life_ui.workbench_open;
                    } else {
                        self.life_ui.profession_modal_open = !self.life_ui.profession_modal_open;
                    }
                    outbound.push(ClientMsg::Life(shared_proto::LifeCommand::QueryProfile));
                }
                WorldHudAction::OpenSectHall => {
                    self.open_rust_sect_hall(true);
                }
                WorldHudAction::OpenNpcRoster => {
                    self.npc_bond_ui.open_roster(&mut outbound);
                }
                WorldHudAction::DailyAction(da) => {
                    super::npc_bond_bridge::apply_daily_ui_actions(self, vec![da], &mut outbound);
                }
                WorldHudAction::LogoutToLogin => {
                    logout_triggered = true;
                    self.perform_logout_to_login(
                        true,
                        Some(("已退出当前账号，请输入账号重新登录".into(), false)),
                        true,
                    );
                }
            }
        }
        if logout_triggered {
            outbound.clear();
            let _ = self.item_ui.drain_outbound();
        } else {
            outbound.extend(self.item_ui.drain_outbound());
        }

        // Dispatch any ClientMsg emitted by pure-Rust egui widgets directly over binary `/ws`!
        if !outbound.is_empty() {
            if let Some(ref mut transport) = self.transport {
                for msg in &outbound {
                    let _ = transport.send(msg);
                }
            }
        }

        let device = self.renderer.device();
        let queue = self.renderer.queue();

        for (id, deltas) in &full_output.textures_delta.set {
            for delta in deltas {
                self.egui_renderer.update_texture(device, queue, *id, delta);
            }
        }

        if !full_output.shapes.is_empty() {
            let screen_desc = egui_wgpu::ScreenDescriptor {
                size_in_pixels: [phys_w, phys_h],
                pixels_per_point: full_output.pixels_per_point,
            };
            let paint_jobs = self
                .egui_host
                .ctx
                .tessellate(full_output.shapes, full_output.pixels_per_point);

            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("xianmeng_egui_overlay_encoder"),
            });
            let user_cmds = self.egui_renderer.update_buffers(
                device,
                queue,
                &mut encoder,
                &paint_jobs,
                &screen_desc,
            );
            {
                let rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("xianmeng_egui_overlay_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                let mut rp = rp.forget_lifetime();
                self.egui_renderer.render(&mut rp, &paint_jobs, &screen_desc);
            }
            let mut cmds = user_cmds;
            cmds.push(encoder.finish());
            queue.submit(cmds);
        }

        for id in &full_output.textures_delta.free {
            self.egui_renderer.free_texture(id);
        }
        full_output.textures_delta.clear();
    }
}

#[wasm_bindgen]
impl WasmBrowserClient {
    /// Load Noto Sans CJK SC font subset bytes fetched asynchronously by the browser shell.
    pub fn load_egui_cjk_font(&mut self, bytes: &[u8]) -> Result<u32, JsValue> {
        self.install_shared_cjk_font_all_tabs(bytes)
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn set_egui_pixels_per_point(&mut self, ppp: f32) {
        self.set_shared_egui_ppp_all_tabs(ppp);
    }

    pub fn egui_cjk_font_loaded(&self) -> bool {
        self.egui_host.cjk_font_loaded()
    }

    pub fn set_rust_ui_diag_visible(&mut self, visible: bool) {
        self.egui_host.diag_visible = visible;
    }

    pub fn rust_ui_diag_visible(&self) -> bool {
        self.egui_host.diag_visible
    }

    /// Open or close the 100% Pure-Rust WASM `egui-wgpu` Shenwu/Menghuan Summon Pet Window.
    pub fn open_rust_pet_panel(&mut self, open: bool) {
        self.rust_pet_panel_open = open;
        if open {
            if let Some(ref snap) = self.self_char_cache {
                self.pet_workbench.sync_snapshot(snap.clone());
            }
        }
    }

    pub fn toggle_rust_pet_panel(&mut self) -> bool {
        let next = !self.rust_pet_panel_open;
        self.open_rust_pet_panel(next);
        next
    }

    pub fn rust_pet_panel_open(&self) -> bool {
        self.rust_pet_panel_open
    }

    pub fn rust_battle_ui_active(&self) -> bool {
        self.in_battle && self.rust_battle_ui_enabled
    }

    pub fn set_rust_battle_ui_enabled(&mut self, enabled: bool) {
        self.rust_battle_ui_enabled = enabled;
    }

    pub fn rust_auth_ui_active(&self) -> bool {
        self.rust_auth_ui_enabled
    }

    pub fn set_rust_auth_ui_enabled(&mut self, enabled: bool) {
        self.rust_auth_ui_enabled = enabled;
    }

    pub fn rust_auth_stage(&self) -> String {
        if self.self_char_cache.is_some() {
            "world".to_string()
        } else {
            self.auth_creator_ui.stage_str().to_string()
        }
    }

    pub fn open_rust_sect_hall(&mut self, open: bool) {
        if open {
            if self.self_char_cache.as_ref().is_some_and(|s| s.sect_chosen) || self.in_battle {
                return;
            }
            self.sect_hall_ui.pending_pledge = false;
        }
        self.sect_hall_ui.modal_open = open;
    }

    pub fn rust_sect_hall_open(&self) -> bool {
        self.sect_hall_ui.modal_open
    }

    /// Force stage switch for verification / logout workflows (`"login"` | `"create"`).
    pub fn set_rust_auth_stage(&mut self, stage: &str) {
        match stage {
            "create" => self.auth_creator_ui.stage = AuthStage::CreateWanderer,
            "world" => self.auth_creator_ui.stage = AuthStage::InGame,
            _ => self.perform_logout_to_login(false, None, true),
        }
    }

    pub fn rust_world_ui_active(&self) -> bool {
        self.rust_world_ui_enabled && !self.in_battle && self.self_char_cache.is_some()
    }

    pub fn set_rust_world_ui_enabled(&mut self, enabled: bool) {
        self.rust_world_ui_enabled = enabled;
    }

    pub fn open_rust_party_panel(&mut self, open: bool) {
        self.party_ui_state.open = open;
        if open {
            if let Some(ref mut tr) = self.transport {
                let _ = tr.send(&PartyPanelState::cmd_query());
                let _ = tr.send(&PartyPanelState::cmd_list_nearby());
            }
        }
    }

    pub fn toggle_rust_party_panel(&mut self) -> bool {
        let next = !self.party_ui_state.open;
        self.open_rust_party_panel(next);
        next
    }

    pub fn rust_party_panel_open(&self) -> bool {
        self.party_ui_state.open
    }

    pub fn open_rust_world_map(&mut self, open: bool) {
        self.world_hud_ui.world_map_open = open;
    }

    pub fn toggle_rust_world_map(&mut self) -> bool {
        self.world_hud_ui.world_map_open = !self.world_hud_ui.world_map_open;
        self.world_hud_ui.world_map_open
    }

    pub fn rust_world_map_open(&self) -> bool {
        self.world_hud_ui.world_map_open
    }

    /// Open Pure-Rust Growth Workbench directly on `"equip" | "forge" | "enlighten" | "artifacts" | "talents"`.
    pub fn open_rust_growth_panel(&mut self, tab: &str) {
        self.growth_panel.active_tab = match tab.trim().to_ascii_lowercase().as_str() {
            "forge" | "craft" => GrowthTab::ForgeWorkshop,
            "enlighten" => GrowthTab::Enlightenment,
            "artifacts" | "artifact" => GrowthTab::ArtifactRecharge,
            "talents" | "talent" | "skills" => GrowthTab::TalentRoutes,
            _ => GrowthTab::EquipmentAndGems,
        };
        if let Some(ref snap) = self.self_char_cache {
            self.growth_panel.sync_char(snap.clone());
        }
        self.rust_growth_panel_open = true;
    }

    pub fn close_rust_growth_panel(&mut self) {
        self.rust_growth_panel_open = false;
    }

    pub fn rust_growth_panel_open(&self) -> bool {
        self.rust_growth_panel_open
    }

    /// Open Pure-Rust Social / Guild / War / Codex / Market panel (`"guild" | "war" | "codex" | "activities" | "market"`).
    pub fn open_rust_social_panel(&mut self, tab: &str) {
        self.social_panel.active_tab = match tab.trim().to_ascii_lowercase().as_str() {
            "war" | "guild_war" => SocialTab::GuildWar,
            "codex" | "activities" | "combat" => SocialTab::WorldDropCodex,
            "market" => SocialTab::MarketAPlus,
            _ => SocialTab::GuildHall,
        };
        self.rust_social_panel_open = true;
        if let Some(ref mut tr) = self.transport {
            let _ = tr.send(&ClientMsg::QueryGuildWar);
            if matches!(self.social_panel.active_tab, SocialTab::MarketAPlus) {
                let _ = tr.send(&self.social_panel.request_market_query());
            } else if self.self_char_cache.as_ref().is_some_and(|c| c.guild_id.is_some()) {
                let _ = tr.send(&ClientMsg::Guild(shared_proto::GuildCommand::Query));
            }
        }
    }

    pub fn close_rust_social_panel(&mut self) {
        self.rust_social_panel_open = false;
    }

    pub fn rust_social_panel_open(&self) -> bool {
        self.rust_social_panel_open
    }

    /// Return current active map ID (`M01`..`M10` or expansion map) for thin shell Tier-2 map streaming.
    pub fn current_map_id(&self) -> String {
        self.active_map_id.clone()
    }

    /// Close the top-most pure-Rust `egui` modal/window on Escape; returns true if anything closed.
    pub fn close_top_rust_window(&mut self) -> bool {
        if self.item_ui.pinned_item.is_some() { self.item_ui.pinned_item = None; return true; }
        if self.world_hud_ui.hotkey_help_open { self.world_hud_ui.hotkey_help_open = false; return true; }
        if self.world_hud_ui.settings.open { self.world_hud_ui.settings.open = false; return true; }
        if self.sect_hall_ui.modal_open { self.sect_hall_ui.modal_open = false; return true; }
        if self.world_hud_ui.daily_checklist_open { self.world_hud_ui.daily_checklist_open = false; return true; }
        if self.world_hud_ui.stats_open { self.world_hud_ui.stats_open = false; return true; }
        if self.world_hud_ui.world_map_open { self.world_hud_ui.world_map_open = false; return true; }
        if self.party_ui_state.open { self.party_ui_state.open = false; return true; }
        if self.rust_growth_panel_open { self.rust_growth_panel_open = false; return true; }
        if self.rust_social_panel_open { self.rust_social_panel_open = false; return true; }
        if self.item_ui.bag_open { self.item_ui.bag_open = false; return true; }
        if self.rust_pet_panel_open { self.rust_pet_panel_open = false; return true; }
        false
    }

    pub fn egui_pointer_move(&mut self, css_x: f32, css_y: f32) {
        self.egui_host.push_pointer_move(css_x, css_y);
    }

    pub fn egui_pointer_button(&mut self, css_x: f32, css_y: f32, button: u8, pressed: bool) {
        self.egui_host.push_pointer_button(css_x, css_y, button, pressed);
    }

    pub fn egui_pointer_gone(&mut self) {
        self.egui_host.push_pointer_gone();
    }

    pub fn egui_scroll(&mut self, dx: f32, dy: f32) {
        self.egui_host.push_scroll(dx, dy);
    }

    pub fn egui_key(
        &mut self,
        key: &str,
        pressed: bool,
        ctrl: bool,
        shift: bool,
        alt: bool,
        meta: bool,
    ) {
        self.egui_host.push_key(key, pressed, ctrl, shift, alt, meta);
    }

    pub fn egui_text(&mut self, text: &str) {
        self.egui_host.push_text(text);
    }

    pub fn egui_ime_preedit(&mut self, text: &str) {
        self.egui_host.push_ime_preedit(text);
    }

    pub fn egui_ime_commit(&mut self, text: &str) {
        self.egui_host.push_ime_commit(text);
    }

    pub fn egui_wants_pointer(&self) -> bool {
        self.egui_host.wants_pointer()
    }

    pub fn egui_wants_keyboard(&self) -> bool {
        self.egui_host.wants_keyboard()
    }

    pub fn egui_ime_rect_json(&self) -> String {
        serde_json::to_string(&self.egui_host.ime_cursor_rect()).unwrap_or_else(|_| "null".into())
    }

    pub fn egui_status_json(&self) -> String {
        serde_json::json!({
            "cjk_font_loaded": self.egui_host.cjk_font_loaded(),
            "cjk_font_bytes": self.egui_host.cjk_font_bytes(),
            "wants_pointer": self.egui_host.wants_pointer(),
            "wants_keyboard": self.egui_host.wants_keyboard(),
            "diag_visible": self.egui_host.diag_visible,
            "rust_pet_panel_open": self.rust_pet_panel_open,
            "rust_auth_ui_enabled": self.rust_auth_ui_enabled,
            "rust_auth_stage": self.rust_auth_stage(),
            "rust_auth_status": self.auth_creator_ui.status_text,
            "rust_auth_is_error": self.auth_creator_ui.status_is_error,
            "rust_auth_pending": self.auth_creator_ui.pending,
            "rust_ui_skins_loaded": self.auth_creator_ui.skin.loaded_count(),
            "rust_ui_blueprints_catalog": self.catalog.ui_blueprint_count(),
            "rust_sect_hall_open": self.sect_hall_ui.modal_open,
            "rust_world_ui_enabled": self.rust_world_ui_enabled,
            "active_map_id": self.active_map_id,
            "rust_party_panel_open": self.party_ui_state.open,
            "party_member_count": self.party_panel.party.as_ref().map_or(0, |p| p.members.len()),
            "chat_entry_count": self.world_chat_ui.entries.len(),
            "rust_world_map_open": self.world_hud_ui.world_map_open,
            "rust_char_stats_open": self.world_hud_ui.stats_open,
            "rust_settings_open": self.world_hud_ui.settings.open,
            "battle_pending_target": self.battle_rail_ui.pending_action.is_some(),
            "rust_growth_panel_open": self.rust_growth_panel_open,
            "rust_social_panel_open": self.rust_social_panel_open,
            "tryon_active": self.social_panel.tryon_preview.is_some(),
            "rust_bag_open": self.item_ui.bag_open,
            "item_icon_cache_len": self.item_ui.icon_cache.len(),
            "pixels_per_point": self.egui_host.pixels_per_point(),
            "icon_cache_len": self.egui_host.icon_cache_len(),
        })
        .to_string()
    }
}
