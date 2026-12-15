//! Browser WASM (`wasm32-unknown-unknown`) platform adapter:
//! - Graphics: `wgpu` auto-detects **WebGPU** and seamlessly falls back to **WebGL2**.
//! - Classic 2.5D Turn-Based MMO Camera (locked 40° world / 36° battle overhead angle + smooth zoom).
//! - Real 10-Map Terrain & Props, 8-way smoothed pathfinding, pure mouse click/hold movement.
//! - Live `BattleClientState` turn-based event playback, binary `/ws`, and WebAudio unlock.

mod assets_export;
mod auto_nav;
mod npc_bond_bridge;
mod battle_api;
mod egui_bridge;
mod challenge_bridge;
mod font_bridge;
mod guide_bridge;
mod life_bridge;
mod locomotion;
mod overlay_battle;
mod overlay_world;
mod pet_realm_bridge;
mod render;
mod session_reset;
mod shortcuts;
mod tab_background;
mod tab_ops;
mod tab_session;
mod transport;
mod ui_items_bridge;
mod world_map;
mod world_nav;

pub use transport::{
    wasm_audio_catalog_load_count, wasm_audio_variant_count, wasm_export_blueprint_bundle_json,
    wasm_synthesize_audio_pcm, WebSocketTransport,
};
use transport::{BrowserSceneState, PendingWorldInteraction, SmoothPeerActor};

use std::collections::{BTreeMap, VecDeque};

use game_data::{ClassId, GameData};
use shared_proto::{BattleSide, CharSnapshot, UnitRef, PROTOCOL_VERSION};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{AudioContext, HtmlCanvasElement};
use xianforge_core::MapData;

use crate::atlas::ProceduralAtlas;
use crate::battle_scene::BattleClientState;
use crate::catalog::AssetCatalog;
use crate::gpu::{detect_hdr_scene_format, WgpuRenderer};
use crate::platform::{AudioUnlockState, BlueprintBundle, GraphicsBackendKind, PlatformBootInfo};
use crate::render_core::{Camera25D, ProceduralMeshCache, DEFAULT_WORLD_HALF_HEIGHT};
use crate::scene_layout::{map_spawn_tile, tile_to_world};

/// Browser WASM 2.5D procedural game client combining WebGPU/WebGL2 `wgpu`,
/// conventional fixed-angle turn-based camera, real 10-map pathfinding & click-to-move,
/// live `BattleClientState` event playback, binary `/ws`, and WebAudio unlock.
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    fn console_error_panic(s: &str);
}

fn install_wasm_panic_hook() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        std::panic::set_hook(Box::new(|info| {
            console_error_panic(&format!("[WASM PANIC] {info}"));
        }));
    });
}

#[wasm_bindgen]
pub struct WasmBrowserClient {
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,
    renderer: WgpuRenderer,
    catalog: AssetCatalog,
    game_data: GameData,
    mesh_cache: ProceduralMeshCache,
    atlas: ProceduralAtlas,
    camera: Camera25D,
    world_zoom: f32,
    showcase_yaw_deg: f32,
    creator_zoom_anim: f32,
    scene_state: BrowserSceneState,
    // Loaded real MapData for the current world map
    active_map_id: String,
    active_map: Option<MapData>,
    // Smooth continuous world locomotion state (pure mouse click/hold + pathfinding)
    player_wx: f32,
    player_wz: f32,
    player_yaw_deg: f32,
    walk_path: VecDeque<(f32, f32)>,
    walk_dest_marker: Option<(f32, f32)>,
    wasd_dir: (f32, f32),
    is_walking: bool,
    pending_interaction: Option<PendingWorldInteraction>,
    arrived_interaction: Option<PendingWorldInteraction>,
    peers: BTreeMap<u64, SmoothPeerActor>,
    last_frame_sec: f32,
    last_sent_tile: (u16, u16),
    last_move_sync_sec: f32,
    // Live turn-based BattleClientState driving diagonal 10v10 playback, VFX & floating text
    self_char_cache: Option<CharSnapshot>,
    battle_state: BattleClientState,
    in_battle: bool,
    // Isolated 3D Skill Codex & Practice Dojo stage preview (never disturbs real battle/world state)
    dojo_state: Option<BattleClientState>,
    dojo_speed_scale: f32,
    // Transport & audio
    transport: Option<WebSocketTransport>,
    last_ws_url: Option<String>,
    audio_ctx: Option<AudioContext>,
    audio_unlock: AudioUnlockState,
    boot_info: PlatformBootInfo,
    // Pure-Rust WASM `egui 0.36` + `egui-wgpu 0.36` unified UI overlay runtime
    egui_host: crate::ui::egui_host::EguiHostState,
    egui_renderer: egui_wgpu::Renderer,
    backdrop_egui_ctx: egui::Context,
    backdrop_egui_renderer: egui_wgpu::Renderer,
    pet_workbench: crate::ui::pet_workbench::PetWorkbenchState,
    rust_pet_panel_open: bool,
    item_ui: crate::ui::item_workbench_host::XianItemUiState,
    battle_rail_ui: crate::ui::ui_battle_rail::BattleRailUiState,
    rust_battle_ui_enabled: bool,
    auth_creator_ui: crate::ui::ui_auth_creator::AuthCreatorUiState,
    remembered_accounts: crate::platform::account_store::RememberedAccountStore,
    sect_hall_ui: crate::ui::ui_sect_hall::SectHallUiState,
    rust_auth_ui_enabled: bool,
    world_hud_ui: crate::ui::ui_world_hud::WorldHudUiState,
    world_chat_ui: crate::ui::ui_world_chat::WorldChatUiState,
    party_panel: crate::ui::party_panel::PartyPanelState,
    party_ui_state: crate::ui::ui_party_formation::PartyFormationUiState,
    rust_world_ui_enabled: bool,
    growth_panel: crate::ui::growth_panel::GrowthPanelState,
    rust_growth_panel_open: bool,
    social_panel: crate::ui::social_panel::SocialPanelState,
    rust_social_panel_open: bool,
    life_ui: crate::ui::life_state::LifeClientState,
    life_wb_sel: crate::ui::life_workbench::LifeWorkbenchSelection,
    guide_ui: crate::ui::guide::GuideClientState,
    npc_bond_ui: crate::ui::npc_bond::NpcBondUiState,
    pending_cross_map_nav: Option<crate::ui::guide::AutoNavigateTarget>,
    challenge_dialogue_ui: crate::ui::ui_challenge_dialogue::ChallengeDialogueUiState,
    // Shared multi-tab host state (1..=5 isolated GameSessionTabs sharing single GPU/asset host)
    shared_cjk_font_bytes: Option<Vec<u8>>,
    shared_egui_ppp: f32,
    default_ws_url: Option<String>,
    tab_slots: Vec<Option<tab_session::GameSessionTab>>,
    active_tab_idx: usize,
    active_tab_id: u32,
    next_tab_id: u32,
    active_tab_alert: crate::platform::tab_manager::TabAlertKind,
    active_tab_unread: u16,
    active_tab_last_ping_sec: f32,
    active_tab_last_reconnect_sec: f32,
    bg_alert_chime_pending: bool,
    multi_tab_bar_ui: crate::ui::ui_multi_tab_bar::MultiTabBarUiState,
}


#[wasm_bindgen]
impl WasmBrowserClient {
    /// Boot the procedural client on `<canvas id="...">`, auto-selecting WebGPU with seamless WebGL2 fallback.
    pub async fn boot_on_canvas(
        canvas_id: &str,
        bundle_json: Option<String>,
    ) -> Result<WasmBrowserClient, JsValue> {
        install_wasm_panic_hook();
        let window = web_sys::window().ok_or_else(|| JsValue::from_str("Missing browser window"))?;
        let document = window
            .document()
            .ok_or_else(|| JsValue::from_str("Missing browser document"))?;
        let elem = document
            .get_element_by_id(canvas_id)
            .ok_or_else(|| JsValue::from_str(&format!("Canvas '#{canvas_id}' not found")))?;
        let canvas: HtmlCanvasElement = elem
            .dyn_into::<HtmlCanvasElement>()
            .map_err(|_| JsValue::from_str("Target element is not an HTMLCanvasElement"))?;

        let width = canvas.width().max(320);
        let height = canvas.height().max(240);

        let game_data = GameData::load_embedded()
            .map_err(|e| JsValue::from_str(&format!("load game-data failed: {e}")))?;

        let (catalog, bundle_bytes, bp_count) = match bundle_json {
            Some(ref json) if !json.is_empty() => {
                let b = BlueprintBundle::from_json(json).map_err(|e| JsValue::from_str(&e))?;
                let c = b.into_catalog().map_err(|e| JsValue::from_str(&e))?;
                (c, json.len(), b.total_blueprints)
            }
            _ => {
                let c = AssetCatalog::load_embedded().map_err(|e| JsValue::from_str(&e))?;
                let bytes = AssetCatalog::total_embedded_bytes();
                let count = c.visual_ids().count() + c.map_ids().count() + c.audio_ids().count();
                (c, bytes, count)
            }
        };

        // Prefer WebGPU, automatically fall back to WebGL2 (essential on non-HTTPS LAN IPs!)
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::BROWSER_WEBGPU | wgpu::Backends::GL;
        let instance = wgpu::util::new_instance_with_webgpu_detection(desc).await;

        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
            .map_err(|e| JsValue::from_str(&format!("create_surface failed: {e:?}")))?;

        let adapter = match instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                ..Default::default()
            })
            .await
        {
            Ok(a) => a,
            Err(_) => instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    compatible_surface: Some(&surface),
                    force_fallback_adapter: true,
                    ..Default::default()
                })
                .await
                .map_err(|e| JsValue::from_str(&format!("request_adapter failed: {e:?}")))?,
        };

        let adapter_info = adapter.get_info();
        let scene_format = detect_hdr_scene_format(&adapter);
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("xianmeng-wasm-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                memory_hints: wgpu::MemoryHints::Performance,
                trace: wgpu::Trace::Off,
            })
            .await
            .map_err(|e| JsValue::from_str(&format!("request_device failed: {e:?}")))?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let surface_config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width,
            height,
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &surface_config);

        let mut renderer = WgpuRenderer::from_device_with_scene_format(
            device,
            queue,
            adapter_info.clone(),
            format,
            scene_format,
        )
        .map_err(|e| JsValue::from_str(&e))?;
        let mut atlas = ProceduralAtlas::new(2048, 2048);
        atlas.mount_ui_kit().map_err(|e| JsValue::from_str(&e))?;
        renderer.sync_atlas(&mut atlas);

        let egui_host = crate::ui::egui_host::EguiHostState::new();
        let mut egui_renderer = egui_wgpu::Renderer::new(
            renderer.device(),
            format,
            egui_wgpu::RendererOptions::default(),
        );
        crate::gpu::ui_fx_pass::register_ui_fx_resources(renderer.device(), renderer.queue(), &mut egui_renderer, format);
        let backdrop_egui_ctx = egui::Context::default();
        let mut backdrop_egui_renderer = egui_wgpu::Renderer::new(
            renderer.device(),
            format,
            egui_wgpu::RendererOptions::default(),
        );
        crate::gpu::ui_fx_pass::register_ui_fx_resources(renderer.device(), renderer.queue(), &mut backdrop_egui_renderer, format);
        let pet_workbench = crate::ui::pet_workbench::PetWorkbenchState::new(game_data.clone());
        let growth_panel = crate::ui::growth_panel::GrowthPanelState::new(game_data.clone());
        let social_panel = crate::ui::social_panel::SocialPanelState::new(game_data.clone());

        let boot_info = PlatformBootInfo {
            target: "wasm32-unknown-unknown".to_string(),
            graphics_backend: GraphicsBackendKind::from_wgpu_backend(adapter_info.backend),
            adapter_name: adapter_info.name,
            audio_unlock: AudioUnlockState::LockedUntilGesture,
            ws_protocol_version: PROTOCOL_VERSION,
            blueprint_count: bp_count,
            blueprint_bundle_bytes: bundle_bytes,
        };

        let battle_state = BattleClientState::new(
            game_data.clone(),
            catalog.clone(),
            UnitRef {
                side: BattleSide::TeamA,
                slot: 0,
            },
            ClassId::Tianjian,
        );

        let initial_map = game_data
            .map("M01")
            .and_then(|spec| catalog.load_map(&spec.map_grid_id).ok());
        let (init_sx, init_sy) = initial_map
            .as_ref()
            .map(map_spawn_tile)
            .unwrap_or((11, 9));
        let (init_wx, init_wz) = tile_to_world(init_sx as f32, init_sy as f32);

        Ok(Self {
            surface,
            surface_config,
            renderer,
            catalog,
            game_data,
            mesh_cache: ProceduralMeshCache::new(),
            atlas,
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
            battle_state,
            in_battle: false,
            dojo_state: None,
            dojo_speed_scale: 1.0,
            transport: None,
            last_ws_url: None,
            audio_ctx: None,
            audio_unlock: AudioUnlockState::LockedUntilGesture,
            boot_info,
            egui_host,
            egui_renderer,
            backdrop_egui_ctx,
            backdrop_egui_renderer,
            pet_workbench,
            rust_pet_panel_open: false,
            item_ui: crate::ui::item_workbench_host::XianItemUiState::new(),
            battle_rail_ui: crate::ui::ui_battle_rail::BattleRailUiState::default(),
            rust_battle_ui_enabled: true,
            auth_creator_ui: {
                let store = crate::platform::account_store::load_remembered_accounts();
                let mut auth_ui = crate::ui::ui_auth_creator::AuthCreatorUiState::new();
                auth_ui.hydrate_from_store(&store, crate::platform::account_store::current_unix_ms());
                auth_ui
            },
            remembered_accounts: crate::platform::account_store::load_remembered_accounts(),
            sect_hall_ui: crate::ui::ui_sect_hall::SectHallUiState { delegated_to_xianguide: true, ..crate::ui::ui_sect_hall::SectHallUiState::default() },
            rust_auth_ui_enabled: true,
            world_hud_ui: crate::ui::ui_world_hud::WorldHudUiState::default(),
            world_chat_ui: crate::ui::ui_world_chat::WorldChatUiState::default(),
            party_panel: crate::ui::party_panel::PartyPanelState::new(),
            party_ui_state: crate::ui::ui_party_formation::PartyFormationUiState::default(),
            rust_world_ui_enabled: true,
            growth_panel,
            rust_growth_panel_open: false,
            social_panel,
            rust_social_panel_open: false,
            life_ui: crate::ui::life_state::LifeClientState::default(),
            life_wb_sel: crate::ui::life_workbench::LifeWorkbenchSelection::default(),
            guide_ui: crate::ui::guide::GuideClientState::new(),
            npc_bond_ui: crate::ui::npc_bond::NpcBondUiState::new(),
            pending_cross_map_nav: None,
            challenge_dialogue_ui: crate::ui::ui_challenge_dialogue::ChallengeDialogueUiState::default(),
            shared_cjk_font_bytes: None,
            shared_egui_ppp: 1.0,
            default_ws_url: None,
            tab_slots: vec![None],
            active_tab_idx: 0,
            active_tab_id: 1,
            next_tab_id: 2,
            active_tab_alert: crate::platform::tab_manager::TabAlertKind::None,
            active_tab_unread: 0,
            active_tab_last_ping_sec: 0.0,
            active_tab_last_reconnect_sec: 0.0,
            bg_alert_chime_pending: false,
            multi_tab_bar_ui: crate::ui::ui_multi_tab_bar::MultiTabBarUiState::default(),
        })
    }

    pub fn boot_info_json(&self) -> String {
        serde_json::to_string(&self.boot_info).unwrap_or_else(|_| "{}".to_string())
    }


    /// Return live projected 2D screen coordinates & HUD state for either `"world"` or `"battle"`.
    pub fn get_overlay_state_json(&self) -> String {
        let w = self.surface_config.width;
        let h = self.surface_config.height;
        if self.in_battle {
            self.build_battle_overlay_json(w, h)
        } else {
            self.build_world_overlay_json(w, h)
        }
    }
}
