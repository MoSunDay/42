//! Cross-platform (Native + WASM) abstraction layer for graphics backend selection,
//! binary WebSocket `/ws` transport (`shared-proto`), WebAudio/Native audio unlock & worker bridge,
//! and single-file compressed `BlueprintBundle` first-screen fast boot.

pub mod account_store;
pub mod tab_alerts;
pub mod tab_manager;
#[cfg(not(target_arch = "wasm32"))]
pub mod native;
#[cfg(target_arch = "wasm32")]
pub mod web;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use shared_proto::{ClientMsg, ServerMsg};

use crate::assets::item_blueprints::ITEM_BLUEPRINTS;
use crate::assets::pet_blueprints::EXPANDED_PET_BLUEPRINTS;
use crate::assets::ui_blueprints::UI_BLUEPRINTS;
use crate::catalog::{AssetCatalog, AUDIO_BLUEPRINTS, MAP_BLUEPRINTS, VISUAL_BLUEPRINTS};

/// Active graphics backend chosen by `wgpu` at runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GraphicsBackendKind {
    Vulkan,
    Metal,
    Dx12,
    WebGpu,
    WebGl2,
    Unknown,
}

impl GraphicsBackendKind {
    pub fn from_wgpu_backend(b: wgpu::Backend) -> Self {
        match b {
            wgpu::Backend::Vulkan => Self::Vulkan,
            wgpu::Backend::Metal => Self::Metal,
            wgpu::Backend::Dx12 => Self::Dx12,
            wgpu::Backend::BrowserWebGpu => Self::WebGpu,
            wgpu::Backend::Gl => Self::WebGl2,
            _ => Self::Unknown,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Vulkan => "Vulkan",
            Self::Metal => "Metal",
            Self::Dx12 => "DX12",
            Self::WebGpu => "WebGPU",
            Self::WebGl2 => "WebGL2",
            Self::Unknown => "Unknown",
        }
    }
}

/// Platform graphics initialization strategy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsPreference {
    /// Native desktop: prefer Vulkan/Metal/DX12 hardware GPU with software fallback.
    NativeAuto,
    /// Browser WASM: prefer WebGPU first, seamlessly fall back to WebGL2 when unavailable.
    WebGpuWithWebGl2Fallback,
}

/// Browser Autoplay Policy state (desktop native starts immediately `Unlocked`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudioUnlockState {
    LockedUntilGesture,
    Unlocked,
}

/// Binary `/ws` network transport connection state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransportState {
    Disconnected,
    Connecting,
    Connected,
    Error(String),
}

/// Unified client->server / server->client binary framing interface (`shared-proto`).
pub trait PlatformTransport {
    fn state(&self) -> TransportState;
    fn send(&mut self, msg: &ClientMsg) -> Result<(), String>;
    fn poll_incoming(&mut self) -> Vec<ServerMsg>;
}

/// Single-file pure-text declarative blueprint bundle for `< 1s` browser first-screen loading
/// (`< 100 KB` gzipped, zero static PNG/WAV assets).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlueprintBundle {
    pub schema_version: u32,
    pub total_blueprints: usize,
    pub fnv1a64_digest: String,
    pub visuals: BTreeMap<String, String>,
    pub maps: BTreeMap<String, String>,
    pub audios: BTreeMap<String, String>,
    #[serde(default)]
    pub ui: BTreeMap<String, String>,
}

fn fnv1a64_hex(parts: &[&str]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for s in parts {
        for &b in s.as_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h ^= 0xff;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

impl BlueprintBundle {
    /// Pack all 130 embedded declarative blueprints into a single deterministic bundle.
    pub fn build_from_embedded() -> Self {
        let mut visuals = BTreeMap::new();
        let mut maps = BTreeMap::new();
        let mut audios = BTreeMap::new();
        let mut ui = BTreeMap::new();
        let mut hash_inputs: Vec<&str> = Vec::with_capacity(
            (VISUAL_BLUEPRINTS.len()
                + ITEM_BLUEPRINTS.len()
                + EXPANDED_PET_BLUEPRINTS.len()
                + MAP_BLUEPRINTS.len()
                + AUDIO_BLUEPRINTS.len()
                + UI_BLUEPRINTS.len())
                * 2,
        );

        for bp in VISUAL_BLUEPRINTS
            .iter()
            .chain(ITEM_BLUEPRINTS.iter())
            .chain(EXPANDED_PET_BLUEPRINTS.iter())
        {
            visuals.insert(bp.id.to_string(), bp.source.to_string());
            hash_inputs.push(bp.id);
            hash_inputs.push(bp.source);
        }
        for bp in MAP_BLUEPRINTS {
            maps.insert(bp.id.to_string(), bp.source.to_string());
            hash_inputs.push(bp.id);
            hash_inputs.push(bp.source);
        }
        for bp in AUDIO_BLUEPRINTS {
            audios.insert(bp.id.to_string(), bp.source.to_string());
            hash_inputs.push(bp.id);
            hash_inputs.push(bp.source);
        }
        for bp in UI_BLUEPRINTS {
            ui.insert(bp.id.to_string(), bp.source.to_string());
            hash_inputs.push(bp.id);
            hash_inputs.push(bp.source);
        }

        let total_blueprints = visuals.len() + maps.len() + audios.len() + ui.len();
        let fnv1a64_digest = fnv1a64_hex(&hash_inputs);

        Self {
            schema_version: 2,
            total_blueprints,
            fnv1a64_digest,
            visuals,
            maps,
            audios,
            ui,
        }
    }

    pub fn to_compact_json(&self) -> Result<String, String> {
        serde_json::to_string(self).map_err(|e| format!("Serialize BlueprintBundle: {e}"))
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|e| format!("Parse BlueprintBundle: {e}"))
    }

    pub fn into_catalog(&self) -> Result<AssetCatalog, String> {
        AssetCatalog::from_raw_maps_with_ui(&self.visuals, &self.maps, &self.audios, &self.ui)
    }
}

/// Platform runtime capabilities summary surfaced on the login/loading HUD.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformBootInfo {
    pub target: String,
    pub graphics_backend: GraphicsBackendKind,
    pub adapter_name: String,
    pub audio_unlock: AudioUnlockState,
    pub ws_protocol_version: u16,
    pub blueprint_count: usize,
    pub blueprint_bundle_bytes: usize,
}
