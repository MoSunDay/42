//! Browser WASM (`wasm32-unknown-unknown`) platform adapter:
//! - Graphics: `wgpu` auto-detects **WebGPU** and seamlessly falls back to **WebGL2**.
//! - Network: `web_sys::WebSocket` binary `/ws` frames reusing 100% identical `shared-proto` wire format.
//! - Audio: first-click `AudioContext` gesture unlock + Web Worker entry point `wasm_synthesize_audio_pcm`.
//! - Assets: single-file compressed `BlueprintBundle` (`< 100 KB` gzip) for `< 1s` browser first-screen boot.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use game_data::{ClassId, GameData};
use js_sys::{ArrayBuffer, Float32Array, Uint8Array};
use serde::Deserialize;
use shared_proto::{decode_frame, encode_frame, ClientMsg, ServerMsg, PROTOCOL_VERSION};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{AudioContext, BinaryType, HtmlCanvasElement, MessageEvent, WebSocket};
use xianforge_core::core::math3d::Vec3;

use crate::atlas::ProceduralAtlas;
use crate::audio_engine::AUDIO_SAMPLE_RATE;
use crate::catalog::AssetCatalog;
use crate::gpu::WgpuRenderer;
use crate::platform::{
    AudioUnlockState, BlueprintBundle, GraphicsBackendKind, PlatformBootInfo, PlatformTransport,
    TransportState,
};
use crate::render_core::{Camera25D, ProceduralMeshCache, SceneDrawRequest};

/// Browser `web_sys::WebSocket` transport sending/receiving `shared-proto` binary frames over `/ws`.
pub struct WebSocketTransport {
    ws: WebSocket,
    state: Rc<RefCell<TransportState>>,
    inbound: Rc<RefCell<VecDeque<ServerMsg>>>,
    next_seq: u32,
    _on_open: Closure<dyn FnMut()>,
    _on_message: Closure<dyn FnMut(MessageEvent)>,
    _on_error: Closure<dyn FnMut(JsValue)>,
    _on_close: Closure<dyn FnMut(JsValue)>,
}

impl WebSocketTransport {
    pub fn connect(url: &str) -> Result<Self, String> {
        let ws = WebSocket::new(url).map_err(|e| format!("WebSocket::new failed: {e:?}"))?;
        ws.set_binary_type(BinaryType::Arraybuffer);

        let state = Rc::new(RefCell::new(TransportState::Connecting));
        let inbound = Rc::new(RefCell::new(VecDeque::new()));

        let st_open = Rc::clone(&state);
        let on_open = Closure::wrap(Box::new(move || {
            *st_open.borrow_mut() = TransportState::Connected;
        }) as Box<dyn FnMut()>);
        ws.set_onopen(Some(on_open.as_ref().unchecked_ref()));

        let in_msg = Rc::clone(&inbound);
        let on_message = Closure::wrap(Box::new(move |ev: MessageEvent| {
            if let Ok(ab) = ev.data().dyn_into::<ArrayBuffer>() {
                let bytes = Uint8Array::new(&ab).to_vec();
                if let Ok((_hdr, msg)) = decode_frame::<ServerMsg>(&bytes) {
                    in_msg.borrow_mut().push_back(msg);
                }
            }
        }) as Box<dyn FnMut(MessageEvent)>);
        ws.set_onmessage(Some(on_message.as_ref().unchecked_ref()));

        let st_err = Rc::clone(&state);
        let on_error = Closure::wrap(Box::new(move |_ev: JsValue| {
            *st_err.borrow_mut() = TransportState::Error("WebSocket transport error".into());
        }) as Box<dyn FnMut(JsValue)>);
        ws.set_onerror(Some(on_error.as_ref().unchecked_ref()));

        let st_close = Rc::clone(&state);
        let on_close = Closure::wrap(Box::new(move |_ev: JsValue| {
            *st_close.borrow_mut() = TransportState::Disconnected;
        }) as Box<dyn FnMut(JsValue)>);
        ws.set_onclose(Some(on_close.as_ref().unchecked_ref()));

        Ok(Self {
            ws,
            state,
            inbound,
            next_seq: 1,
            _on_open: on_open,
            _on_message: on_message,
            _on_error: on_error,
            _on_close: on_close,
        })
    }
}

impl PlatformTransport for WebSocketTransport {
    fn state(&self) -> TransportState {
        self.state.borrow().clone()
    }

    fn send(&mut self, msg: &ClientMsg) -> Result<(), String> {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        let bytes = encode_frame(seq, msg).map_err(|e| format!("Encode ClientMsg: {e}"))?;
        self.ws
            .send_with_u8_array(&bytes)
            .map_err(|e| format!("WebSocket binary send failed: {e:?}"))
    }

    fn poll_incoming(&mut self) -> Vec<ServerMsg> {
        self.inbound.borrow_mut().drain(..).collect()
    }
}

/// Web Worker entry point: synthesize any YAML BGM or SFX off the main thread into interleaved stereo `Float32Array`.
#[wasm_bindgen]
pub fn wasm_synthesize_audio_pcm(audio_id: &str, variant_seed: u32) -> Result<Float32Array, JsValue> {
    let catalog = AssetCatalog::load_embedded().map_err(|e| JsValue::from_str(&e))?;
    let buf = catalog
        .synthesize_audio(audio_id, variant_seed as u64)
        .map_err(|e| JsValue::from_str(&e))?;
    let mut interleaved = Vec::with_capacity(buf.left.len() * 2);
    for (l, r) in buf.left.iter().zip(buf.right.iter()) {
        interleaved.push(*l);
        interleaved.push(*r);
    }
    Ok(Float32Array::from(interleaved.as_slice()))
}

/// Export all 130 pure-text declarative blueprints as a single compact JSON bundle (`< 100 KB` gzip).
#[wasm_bindgen]
pub fn wasm_export_blueprint_bundle_json() -> Result<String, JsValue> {
    let bundle = BlueprintBundle::build_from_embedded();
    bundle.to_compact_json().map_err(|e| JsValue::from_str(&e))
}

#[derive(Debug, Clone, Deserialize)]
struct SceneActorDesc {
    asset_id: String,
    x: f32,
    #[serde(default)]
    y: f32,
    z: f32,
    #[serde(default = "default_scale")]
    scale: f32,
    #[serde(default)]
    yaw_deg: f32,
    #[serde(default)]
    potential_ignited: bool,
}

fn default_scale() -> f32 {
    1.0
}

#[derive(Debug, Clone, Deserialize)]
struct BrowserSceneState {
    /// `"login"` | `"world"` | `"battle"`
    mode: String,
    #[serde(default = "default_map_id")]
    map_id: String,
    #[serde(default = "default_selected_class")]
    selected_class: String,
    #[serde(default)]
    actors: Vec<SceneActorDesc>,
    #[serde(default)]
    active_vfx: Option<String>,
}

fn default_map_id() -> String {
    "M01".to_string()
}

fn default_selected_class() -> String {
    "tianjian".to_string()
}

impl Default for BrowserSceneState {
    fn default() -> Self {
        Self {
            mode: "login".to_string(),
            map_id: "M01".to_string(),
            selected_class: "tianjian".to_string(),
            actors: Vec::new(),
            active_vfx: None,
        }
    }
}

fn map_visual_theme(map_id: &str) -> (&'static str, &'static str, [f64; 4]) {
    match map_id {
        "M01" => ("scene_changan_pavilion", "scene_tile_flagstone", [0.06, 0.08, 0.14, 1.0]),
        "M02" => ("scene_peach_tree", "scene_tile_grass_jade", [0.07, 0.11, 0.12, 1.0]),
        "M03" => ("scene_yaowang_furnace", "scene_tile_grass_jade", [0.05, 0.11, 0.10, 1.0]),
        "M04" => ("scene_mozhu_bamboo", "scene_tile_grass_jade", [0.04, 0.10, 0.09, 1.0]),
        "M05" => ("scene_longgong_coral", "scene_tile_longgong_sea", [0.04, 0.09, 0.16, 1.0]),
        "M06" => ("scene_jianzhong_stele", "scene_tile_flagstone", [0.11, 0.07, 0.09, 1.0]),
        "M07" => ("scene_leize_thunder_pillar", "scene_tile_longgong_sea", [0.07, 0.06, 0.16, 1.0]),
        "M08" => ("scene_kunlun_ice_altar", "scene_tile_kunlun_frost", [0.07, 0.11, 0.18, 1.0]),
        "M09" => ("scene_huoshan_lava_altar", "scene_tile_volcanic_obsidian", [0.15, 0.05, 0.05, 1.0]),
        "M10" => ("scene_youming_rift_altar", "scene_tile_volcanic_obsidian", [0.08, 0.04, 0.13, 1.0]),
        _ => ("scene_changan_pavilion", "scene_tile_flagstone", [0.06, 0.08, 0.14, 1.0]),
    }
}

/// Browser WASM 2.5D procedural game client combining WebGPU/WebGL2 `wgpu`, binary `/ws`, and WebAudio unlock.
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
    scene_state: BrowserSceneState,
    transport: Option<WebSocketTransport>,
    audio_ctx: Option<AudioContext>,
    audio_unlock: AudioUnlockState,
    boot_info: PlatformBootInfo,
}

#[wasm_bindgen]
impl WasmBrowserClient {
    /// Boot the procedural client on `<canvas id="...">`, auto-selecting WebGPU with seamless WebGL2 fallback.
    pub async fn boot_on_canvas(canvas_id: &str, bundle_json: Option<String>) -> Result<WasmBrowserClient, JsValue> {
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

        let mut renderer = WgpuRenderer::from_device(device, queue, adapter_info.clone(), format)
            .map_err(|e| JsValue::from_str(&e))?;
        let mut atlas = ProceduralAtlas::new(2048, 2048);
        atlas.mount_ui_kit().map_err(|e| JsValue::from_str(&e))?;
        renderer.sync_atlas(&mut atlas);

        let boot_info = PlatformBootInfo {
            target: "wasm32-unknown-unknown".to_string(),
            graphics_backend: GraphicsBackendKind::from_wgpu_backend(adapter_info.backend),
            adapter_name: adapter_info.name,
            audio_unlock: AudioUnlockState::LockedUntilGesture,
            ws_protocol_version: PROTOCOL_VERSION,
            blueprint_count: bp_count,
            blueprint_bundle_bytes: bundle_bytes,
        };

        Ok(Self {
            surface,
            surface_config,
            renderer,
            catalog,
            game_data,
            mesh_cache: ProceduralMeshCache::new(),
            atlas,
            camera: Camera25D {
                target: Vec3::new(0.0, 0.8, 0.0),
                half_height: 3.3,
                yaw_deg: 0.0,
                pitch_deg: 25.0,
                distance: 20.0,
                outline_px: 1.25,
            },
            scene_state: BrowserSceneState::default(),
            transport: None,
            audio_ctx: None,
            audio_unlock: AudioUnlockState::LockedUntilGesture,
            boot_info,
        })
    }

    pub fn boot_info_json(&self) -> String {
        serde_json::to_string(&self.boot_info).unwrap_or_else(|_| "{}".to_string())
    }

    /// Expose embedded authoritative `GameData` tables (classes, talents, 10 maps, 24 artifacts,
    /// 6 gems, 7 daily activities, 5 pets, 4 medicine categories) to the browser HUD.
    pub fn game_data_catalog_json(&self) -> String {
        serde_json::json!({
            "classes": &self.game_data.classes,
            "maps": &self.game_data.maps,
            "artifacts": &self.game_data.artifacts,
            "gems": &self.game_data.gems,
            "activities": &self.game_data.activities,
            "pets": &self.game_data.pets,
            "medicines": &self.game_data.medicines,
        })
        .to_string()
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width < 16 || height < 16 {
            return;
        }
        self.surface_config.width = width;
        self.surface_config.height = height;
        self.surface.configure(self.renderer.device(), &self.surface_config);
    }

    /// Orbit or zoom the 2.5D camera interactively (mouse drag / wheel).
    pub fn adjust_camera(&mut self, yaw_delta_deg: f32, zoom_delta: f32) {
        self.camera.yaw_deg = (self.camera.yaw_deg + yaw_delta_deg) % 360.0;
        self.camera.half_height = (self.camera.half_height + zoom_delta).clamp(2.0, 7.5);
    }

    /// Update the live 2.5D rendered scene (`login` | `world` | `battle`, map, live AOI actors, VFX).
    pub fn set_scene_state_json(&mut self, json: &str) -> Result<(), JsValue> {
        let parsed: BrowserSceneState = serde_json::from_str(json)
            .map_err(|e| JsValue::from_str(&format!("Invalid scene state JSON: {e}")))?;
        self.scene_state = parsed;
        Ok(())
    }

    /// Connect to the authoritative Rust server `/ws` using identical `shared-proto` binary frames.
    pub fn connect_ws(&mut self, ws_url: &str) -> Result<(), JsValue> {
        let tr = WebSocketTransport::connect(ws_url).map_err(|e| JsValue::from_str(&e))?;
        self.transport = Some(tr);
        Ok(())
    }

    pub fn transport_state(&self) -> String {
        match self.transport.as_ref().map(|t| t.state()) {
            Some(TransportState::Connecting) => "Connecting".to_string(),
            Some(TransportState::Connected) => "Connected".to_string(),
            Some(TransportState::Disconnected) => "Disconnected".to_string(),
            Some(TransportState::Error(e)) => format!("Error:{e}"),
            None => "None".to_string(),
        }
    }

    /// Universal typed bridge: send ANY `shared_proto::ClientMsg` JSON over binary `/ws`.
    pub fn send_client_msg_json(&mut self, json: &str) -> Result<(), JsValue> {
        let msg: ClientMsg = serde_json::from_str(json)
            .map_err(|e| JsValue::from_str(&format!("Invalid ClientMsg JSON: {e}")))?;
        let tr = self
            .transport
            .as_mut()
            .ok_or_else(|| JsValue::from_str("WebSocket not connected"))?;
        tr.send(&msg).map_err(|e| JsValue::from_str(&e))
    }

    pub fn send_login(&mut self, username: &str, password: &str) -> Result<(), JsValue> {
        let tr = self
            .transport
            .as_mut()
            .ok_or_else(|| JsValue::from_str("WebSocket not connected"))?;
        tr.send(&ClientMsg::Login {
            username: username.to_string(),
            password: password.to_string(),
        })
        .map_err(|e| JsValue::from_str(&e))
    }

    pub fn send_create_character(&mut self, name: &str, class_name: &str) -> Result<(), JsValue> {
        let tr = self
            .transport
            .as_mut()
            .ok_or_else(|| JsValue::from_str("WebSocket not connected"))?;
        let class_id = match class_name {
            "lingxu" => ClassId::Lingxu,
            "tianjian" => ClassId::Tianjian,
            "xuanlei" => ClassId::Xuanlei,
            "jishi" => ClassId::Jishi,
            _ => return Err(JsValue::from_str("Invalid class_id")),
        };
        tr.send(&ClientMsg::CreateChar {
            name: name.to_string(),
            class_id,
        })
        .map_err(|e| JsValue::from_str(&e))
    }

    pub fn send_move(&mut self, x: u16, y: u16) -> Result<(), JsValue> {
        let tr = self
            .transport
            .as_mut()
            .ok_or_else(|| JsValue::from_str("WebSocket not connected"))?;
        tr.send(&ClientMsg::MoveTo { x, y })
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn poll_server_messages_json(&mut self) -> String {
        let msgs = self
            .transport
            .as_mut()
            .map(|t| t.poll_incoming())
            .unwrap_or_default();
        serde_json::to_string(&msgs).unwrap_or_else(|_| "[]".to_string())
    }

    /// Call from first browser click/keydown to unlock WebAudio `AudioContext`.
    pub fn unlock_audio_on_gesture(&mut self) -> Result<(), JsValue> {
        let ctx = match &self.audio_ctx {
            Some(c) => c.clone(),
            None => {
                let c = AudioContext::new()?;
                self.audio_ctx = Some(c.clone());
                c
            }
        };
        let _ = ctx.resume()?;
        self.audio_unlock = AudioUnlockState::Unlocked;
        self.boot_info.audio_unlock = AudioUnlockState::Unlocked;
        Ok(())
    }

    /// Play stereo interleaved PCM synthesized off-thread inside `audio_worker.js`.
    pub fn play_worker_pcm(&self, interleaved_pcm: &Float32Array, loop_bgm: bool) -> Result<(), JsValue> {
        let ctx = self
            .audio_ctx
            .as_ref()
            .ok_or_else(|| JsValue::from_str("AudioContext locked: call unlock_audio_on_gesture first"))?;
        let raw = interleaved_pcm.to_vec();
        let frames = raw.len() / 2;
        if frames == 0 {
            return Ok(());
        }
        let abuf = ctx.create_buffer(2, frames as u32, AUDIO_SAMPLE_RATE as f32)?;
        let mut left = Vec::with_capacity(frames);
        let mut right = Vec::with_capacity(frames);
        for i in 0..frames {
            left.push(raw[i * 2]);
            right.push(raw[i * 2 + 1]);
        }
        abuf.copy_to_channel(&left, 0)?;
        abuf.copy_to_channel(&right, 1)?;
        let src = ctx.create_buffer_source()?;
        src.set_buffer(Some(&abuf));
        src.set_loop(loop_bgm);
        src.connect_with_audio_node(&ctx.destination())?;
        src.start()?;
        Ok(())
    }

    /// Render one live 60 FPS frame matching the active scene (`login` | `world` | `battle`).
    pub fn render_frame(&mut self, time_sec: f32) -> Result<u32, JsValue> {
        self.renderer.sync_atlas(&mut self.atlas);
        let output = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex)
            | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
            other => {
                return Err(JsValue::from_str(&format!(
                    "Surface frame unavailable: {other:?}"
                )));
            }
        };
        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let (landmark, tile, clear_col) = map_visual_theme(&self.scene_state.map_id);
        let mut draws: Vec<SceneDrawRequest> = Vec::with_capacity(32);

        // Ground procedural tile deck
        for gx in -2..=2 {
            for gz in -2..=1 {
                let mut t = SceneDrawRequest::new(tile, [gx as f32 * 2.2, -0.08, gz as f32 * 2.2]);
                t.scale = 1.15;
                draws.push(t);
            }
        }

        match self.scene_state.mode.as_str() {
            "world" => {
                let mut prop = SceneDrawRequest::new(landmark, [0.0, 0.0, -3.5]);
                prop.scale = 1.35;
                draws.push(prop);

                let mut banner = SceneDrawRequest::new("scene_guild_banner", [-3.4, 0.0, -2.5]);
                banner.scale = 1.1;
                draws.push(banner);

                let mut portal = SceneDrawRequest::new("scene_portal", [3.6, 0.0, -2.5]);
                portal.time_sec = time_sec;
                portal.scale = 1.05;
                draws.push(portal);

                for a in &self.scene_state.actors {
                    if self.catalog.has_visual(&a.asset_id) {
                        let mut r = SceneDrawRequest::new(a.asset_id.clone(), [a.x, a.y, a.z]);
                        r.scale = a.scale;
                        r.yaw_deg = a.yaw_deg;
                        r.time_sec = time_sec;
                        r.potential_ignited = a.potential_ignited;
                        draws.push(r);
                    }
                }
            }
            "battle" => {
                let mut prop = SceneDrawRequest::new(landmark, [0.0, 0.0, -4.4]);
                prop.scale = 1.25;
                draws.push(prop);

                for a in &self.scene_state.actors {
                    if self.catalog.has_visual(&a.asset_id) {
                        let mut r = SceneDrawRequest::new(a.asset_id.clone(), [a.x, a.y, a.z]);
                        r.scale = a.scale;
                        r.yaw_deg = a.yaw_deg;
                        r.time_sec = time_sec;
                        r.potential_ignited = a.potential_ignited;
                        draws.push(r);
                    }
                }
                if let Some(vfx_id) = &self.scene_state.active_vfx {
                    if self.catalog.has_visual(vfx_id) {
                        let mut v = SceneDrawRequest::new(vfx_id.clone(), [0.0, 0.75, 0.0]);
                        v.time_sec = time_sec;
                        v.scale = 1.45;
                        draws.push(v);
                    }
                }
            }
            _ => {
                // Login / Class Selection Showcase
                let mut pav = SceneDrawRequest::new("scene_changan_pavilion", [0.0, 0.0, -3.2]);
                pav.scale = 1.35;
                draws.push(pav);

                let showcase = [
                    ("lingxu", "hero_lingxugong", -2.4, 0.3),
                    ("tianjian", "hero_jianxiake", -0.8, 0.5),
                    ("xuanlei", "hero_longtaizi", 0.8, 0.5),
                    ("jishi", "hero_xuancaie", 2.4, 0.3),
                ];
                for (cid, aid, x, z) in showcase {
                    let selected = self.scene_state.selected_class == cid;
                    let mut r = SceneDrawRequest::new(aid, [x, 0.0, if selected { z + 0.55 } else { z }]);
                    r.time_sec = time_sec;
                    r.scale = if selected { 1.18 } else { 0.96 };
                    r.potential_ignited = selected;
                    if selected {
                        r.yaw_deg = (time_sec * 22.0).sin() * 18.0;
                    }
                    draws.push(r);
                }
            }
        }

        let stats = self
            .renderer
            .render_to_surface_view(
                &view,
                &self.catalog,
                &mut self.mesh_cache,
                self.surface_config.width,
                self.surface_config.height,
                &self.camera,
                time_sec,
                clear_col,
                &draws,
            )
            .map_err(|e| JsValue::from_str(&e))?;
        self.renderer.queue().present(output);
        Ok(stats.triangles_submitted as u32)
    }
}
