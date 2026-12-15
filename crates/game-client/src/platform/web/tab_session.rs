//! Per-tab isolated session container (`GameSessionTab`) for built-in up-to-5 multi-boxing.
//!
//! All GPU heavyweight objects (`wgpu::Surface`, `WgpuRenderer`, `AssetCatalog`, `GameData`,
//! `ProceduralAtlas`, `ProceduralMeshCache`) stay shared ONCE on [`super::WasmBrowserClient`],
//! while each `GameSessionTab` isolates its own `/ws` binary `WebSocketTransport`, `EguiHostState`
//! + `egui_wgpu::Renderer` texture namespace, auth/character/map/peers/battle state, and all UI panels.

use std::collections::{BTreeMap, VecDeque};

use game_data::{ClassId, GameData};
use shared_proto::{BattleSide, CharSnapshot, UnitRef};
use xianforge_core::MapData;

use crate::battle_scene::BattleClientState;
use crate::catalog::AssetCatalog;
use crate::platform::account_store::{
    current_unix_ms, pick_next_unused_account, RememberedAccountStore,
};
use crate::platform::tab_manager::{compute_tab_display_title, TabAlertKind, TabSummary};
use crate::platform::{PlatformTransport, TransportState};
use crate::render_core::{Camera25D, DEFAULT_WORLD_HALF_HEIGHT};
use crate::scene_layout::{map_spawn_tile, tile_to_world};

use super::transport::{
    BrowserSceneState, PendingWorldInteraction, SmoothPeerActor, WebSocketTransport,
};

pub(super) struct GameSessionTab {
    pub tab_id: u32,
    pub camera: Camera25D,
    pub world_zoom: f32,
    pub showcase_yaw_deg: f32,
    pub creator_zoom_anim: f32,
    pub scene_state: BrowserSceneState,
    pub active_map_id: String,
    pub active_map: Option<MapData>,
    pub player_wx: f32,
    pub player_wz: f32,
    pub player_yaw_deg: f32,
    pub walk_path: VecDeque<(f32, f32)>,
    pub walk_dest_marker: Option<(f32, f32)>,
    pub wasd_dir: (f32, f32),
    pub is_walking: bool,
    pub pending_interaction: Option<PendingWorldInteraction>,
    pub arrived_interaction: Option<PendingWorldInteraction>,
    pub peers: BTreeMap<u64, SmoothPeerActor>,
    pub last_frame_sec: f32,
    pub last_sent_tile: (u16, u16),
    pub last_move_sync_sec: f32,
    pub self_char_cache: Option<CharSnapshot>,
    pub battle_state: BattleClientState,
    pub in_battle: bool,
    pub dojo_state: Option<BattleClientState>,
    pub dojo_speed_scale: f32,
    pub transport: Option<WebSocketTransport>,
    pub last_ws_url: Option<String>,
    pub egui_host: crate::ui::egui_host::EguiHostState,
    pub egui_renderer: egui_wgpu::Renderer,
    pub pet_workbench: crate::ui::pet_workbench::PetWorkbenchState,
    pub rust_pet_panel_open: bool,
    pub item_ui: crate::ui::item_workbench_host::XianItemUiState,
    pub battle_rail_ui: crate::ui::ui_battle_rail::BattleRailUiState,
    pub rust_battle_ui_enabled: bool,
    pub auth_creator_ui: crate::ui::ui_auth_creator::AuthCreatorUiState,
    pub sect_hall_ui: crate::ui::ui_sect_hall::SectHallUiState,
    pub rust_auth_ui_enabled: bool,
    pub world_hud_ui: crate::ui::ui_world_hud::WorldHudUiState,
    pub world_chat_ui: crate::ui::ui_world_chat::WorldChatUiState,
    pub party_panel: crate::ui::party_panel::PartyPanelState,
    pub party_ui_state: crate::ui::ui_party_formation::PartyFormationUiState,
    pub rust_world_ui_enabled: bool,
    pub growth_panel: crate::ui::growth_panel::GrowthPanelState,
    pub rust_growth_panel_open: bool,
    pub social_panel: crate::ui::social_panel::SocialPanelState,
    pub rust_social_panel_open: bool,
    pub life_ui: crate::ui::life_state::LifeClientState,
    pub life_wb_sel: crate::ui::life_workbench::LifeWorkbenchSelection,
    pub guide_ui: crate::ui::guide::GuideClientState,
    pub npc_bond_ui: crate::ui::npc_bond::NpcBondUiState,
    pub pending_cross_map_nav: Option<crate::ui::guide::AutoNavigateTarget>,
    pub challenge_dialogue_ui: crate::ui::ui_challenge_dialogue::ChallengeDialogueUiState,
    pub alert: TabAlertKind,
    pub unread_count: u16,
    pub last_ping_sec: f32,
    pub last_reconnect_sec: f32,
}

impl GameSessionTab {
    /// Construct a fresh isolated login-stage session tab sharing GPU device, catalog & game_data.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new_fresh(
        tab_id: u32,
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        game_data: &GameData,
        catalog: &AssetCatalog,
        shared_cjk_font: Option<&[u8]>,
        shared_ppp: f32,
        preserved_settings: crate::ui::ui_settings::SystemSettingsState,
        remembered_store: &RememberedAccountStore,
        active_usernames: &[&str],
        default_ws_url: Option<&str>,
    ) -> Self {
        let mut egui_host = crate::ui::egui_host::EguiHostState::new();
        egui_host.set_pixels_per_point(shared_ppp);
        if let Some(font_bytes) = shared_cjk_font {
            let _ = egui_host.install_cjk_font(font_bytes.to_vec());
        }
        let egui_renderer = egui_wgpu::Renderer::new(
            device,
            surface_format,
            egui_wgpu::RendererOptions::default(),
        );

        let initial_map = game_data
            .map("M01")
            .and_then(|spec| catalog.load_map(&spec.map_grid_id).ok());
        let (init_sx, init_sy) = initial_map.as_ref().map(map_spawn_tile).unwrap_or((11, 9));
        let (init_wx, init_wz) = tile_to_world(init_sx as f32, init_sy as f32);

        let now_ms = current_unix_ms();
        let mut auth_creator_ui = crate::ui::ui_auth_creator::AuthCreatorUiState::new();
        auth_creator_ui.remember_account = remembered_store.remember_enabled;
        auth_creator_ui.remembered_accounts = remembered_store.accounts.clone();
        if let Some(suggested) = pick_next_unused_account(remembered_store, active_usernames, now_ms)
        {
            auth_creator_ui.select_remembered_entry(suggested, now_ms);
        }

        let (transport, last_ws_url) = match default_ws_url {
            Some(url) if !url.is_empty() => (
                WebSocketTransport::connect(url).ok(),
                Some(url.to_string()),
            ),
            _ => (None, None),
        };

        let mut settings = preserved_settings;
        settings.open = false;

        Self {
            tab_id,
            camera: Camera25D::login_showcase(),
            world_zoom: DEFAULT_WORLD_HALF_HEIGHT,
            showcase_yaw_deg: 0.0,
            creator_zoom_anim: 0.0,
            scene_state: BrowserSceneState::default(),
            active_map_id: "M01".to_string(),
            active_map: initial_map,
            player_wx: init_wx,
            player_wz: init_wz,
            player_yaw_deg: 0.0,
            walk_path: VecDeque::new(),
            walk_dest_marker: None,
            wasd_dir: (0.0, 0.0),
            is_walking: false,
            pending_interaction: None,
            arrived_interaction: None,
            peers: BTreeMap::new(),
            last_frame_sec: 0.0,
            last_sent_tile: (init_sx as u16, init_sy as u16),
            last_move_sync_sec: 0.0,
            self_char_cache: None,
            battle_state: BattleClientState::new(
                game_data.clone(),
                catalog.clone(),
                UnitRef {
                    side: BattleSide::TeamA,
                    slot: 0,
                },
                ClassId::Tianjian,
            ),
            in_battle: false,
            dojo_state: None,
            dojo_speed_scale: 1.0,
            transport,
            last_ws_url,
            egui_host,
            egui_renderer,
            pet_workbench: crate::ui::pet_workbench::PetWorkbenchState::new(game_data.clone()),
            rust_pet_panel_open: false,
            item_ui: crate::ui::item_workbench_host::XianItemUiState::new(),
            battle_rail_ui: crate::ui::ui_battle_rail::BattleRailUiState::default(),
            rust_battle_ui_enabled: true,
            auth_creator_ui,
            sect_hall_ui: crate::ui::ui_sect_hall::SectHallUiState {
                delegated_to_xianguide: true,
                ..crate::ui::ui_sect_hall::SectHallUiState::default()
            },
            rust_auth_ui_enabled: true,
            world_hud_ui: crate::ui::ui_world_hud::WorldHudUiState {
                settings,
                ..crate::ui::ui_world_hud::WorldHudUiState::default()
            },
            world_chat_ui: crate::ui::ui_world_chat::WorldChatUiState::default(),
            party_panel: crate::ui::party_panel::PartyPanelState::new(),
            party_ui_state: crate::ui::ui_party_formation::PartyFormationUiState::default(),
            rust_world_ui_enabled: true,
            growth_panel: crate::ui::growth_panel::GrowthPanelState::new(game_data.clone()),
            rust_growth_panel_open: false,
            social_panel: crate::ui::social_panel::SocialPanelState::new(game_data.clone()),
            rust_social_panel_open: false,
            life_ui: crate::ui::life_state::LifeClientState::default(),
            life_wb_sel: crate::ui::life_workbench::LifeWorkbenchSelection::default(),
            guide_ui: crate::ui::guide::GuideClientState::new(),
            npc_bond_ui: crate::ui::npc_bond::NpcBondUiState::new(),
            pending_cross_map_nav: None,
            challenge_dialogue_ui:
                crate::ui::ui_challenge_dialogue::ChallengeDialogueUiState::default(),
            alert: TabAlertKind::None,
            unread_count: 0,
            last_ping_sec: 0.0,
            last_reconnect_sec: 0.0,
        }
    }

    /// Build a compact read-only [`TabSummary`] for an inactive stored tab.
    pub(super) fn build_summary(&self, slot_index: usize) -> TabSummary {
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
            tab_id: self.tab_id,
            slot_index,
            active: false,
            title: compute_tab_display_title(
                slot_index,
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
            alert: self.alert,
            unread_count: self.unread_count,
        }
    }
}
