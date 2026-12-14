//! Browser `web_sys::WebSocket` transport, standalone WASM audio/blueprint exports,
//! and scene/interaction transfer structs.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use js_sys::{ArrayBuffer, Float32Array, Uint8Array};
use serde::{Deserialize, Serialize};
use shared_proto::{
    decode_frame, encode_frame, ClientMsg, EquippedAppearanceEntry, HeroAppearance, ServerMsg,
};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{BinaryType, MessageEvent, WebSocket};

use crate::assets::audio_runtime::{
    audio_blueprint_variants, resident_embedded_catalog, resident_embedded_catalog_load_count,
    synthesize_cached_interleaved_pcm,
};
use crate::platform::{BlueprintBundle, PlatformTransport, TransportState};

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

    /// Detach browser callbacks cleanly and close the underlying WebSocket connection.
    pub fn close(&self) {
        self.ws.set_onopen(None);
        self.ws.set_onmessage(None);
        self.ws.set_onerror(None);
        self.ws.set_onclose(None);
        *self.state.borrow_mut() = TransportState::Disconnected;
        let _ = self.ws.close();
    }
}

impl Drop for WebSocketTransport {
    fn drop(&mut self) {
        self.close();
    }
}

impl PlatformTransport for WebSocketTransport {
    fn state(&self) -> TransportState {
        match self.ws.ready_state() {
            WebSocket::CONNECTING => TransportState::Connecting,
            WebSocket::OPEN => TransportState::Connected,
            WebSocket::CLOSING | WebSocket::CLOSED => TransportState::Disconnected,
            _ => self.state.borrow().clone(),
        }
    }

    fn send(&mut self, msg: &ClientMsg) -> Result<(), String> {
        if self.ws.ready_state() != WebSocket::OPEN {
            *self.state.borrow_mut() = TransportState::Disconnected;
            return Err("WebSocket is not open".into());
        }
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        let bytes = encode_frame(seq, msg).map_err(|e| format!("Encode ClientMsg: {e}"))?;
        self.ws.send_with_u8_array(&bytes).map_err(|e| {
            *self.state.borrow_mut() = TransportState::Disconnected;
            format!("WebSocket binary send failed: {e:?}")
        })
    }

    fn poll_incoming(&mut self) -> Vec<ServerMsg> {
        self.inbound.borrow_mut().drain(..).collect()
    }
}

/// Web Worker entry point: synthesize any YAML BGM or SFX off the main thread into interleaved stereo `Float32Array`
/// using the process/Worker-resident `OnceLock<AssetCatalog>` (zero repeated YAML deserialization).
#[wasm_bindgen]
pub fn wasm_synthesize_audio_pcm(audio_id: &str, variant_seed: u32) -> Result<Float32Array, JsValue> {
    let interleaved = synthesize_cached_interleaved_pcm(audio_id, variant_seed)
        .map_err(|e| JsValue::from_str(&e))?;
    Ok(Float32Array::from(interleaved.as_slice()))
}

/// Query the declared `variants` count (`1..=8`) of an embedded audio blueprint using the resident catalog.
#[wasm_bindgen]
pub fn wasm_audio_variant_count(audio_id: &str) -> u32 {
    resident_embedded_catalog()
        .map(|cat| audio_blueprint_variants(cat, audio_id))
        .unwrap_or(1)
}

/// Diagnostic counter reporting how many times the Worker's resident catalog parsed embedded YAML (`<= 1`).
#[wasm_bindgen]
pub fn wasm_audio_catalog_load_count() -> u32 {
    resident_embedded_catalog_load_count() as u32
}

/// Export all 130 pure-text declarative blueprints as a single compact JSON bundle (`< 100 KB` gzip).
#[wasm_bindgen]
pub fn wasm_export_blueprint_bundle_json() -> Result<String, JsValue> {
    let bundle = BlueprintBundle::build_from_embedded();
    bundle.to_compact_json().map_err(|e| JsValue::from_str(&e))
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct PeerInputDesc {
    pub(super) char_id: u64,
    pub(super) name: String,
    #[serde(default)]
    pub(super) guild_name: Option<String>,
    #[serde(default)]
    pub(super) is_map_owner_guild: bool,
    pub(super) asset_id: String,
    pub(super) tile_x: u16,
    pub(super) tile_y: u16,
    #[serde(default)]
    pub(super) potential_ignited: bool,
    #[serde(default)]
    pub(super) in_battle: bool,
    #[serde(default)]
    pub(super) party_id: Option<u64>,
    #[serde(default)]
    pub(super) is_party_leader: bool,
    #[serde(default)]
    pub(super) party_follow_index: Option<u8>,
    #[serde(default)]
    pub(super) equipped_appearances: Vec<EquippedAppearanceEntry>,
    #[serde(default)]
    pub(super) appearance: Option<HeroAppearance>,
}

#[derive(Debug, Clone)]
pub(super) struct SmoothPeerActor {
    pub(super) char_id: u64,
    pub(super) name: String,
    pub(super) guild_name: Option<String>,
    pub(super) is_map_owner_guild: bool,
    pub(super) asset_id: String,
    pub(super) equipped_appearances: Vec<EquippedAppearanceEntry>,
    pub(super) appearance: Option<HeroAppearance>,
    pub(super) wx: f32,
    pub(super) wz: f32,
    pub(super) target_wx: f32,
    pub(super) target_wz: f32,
    pub(super) yaw_deg: f32,
    pub(super) is_walking: bool,
    pub(super) potential_ignited: bool,
    pub(super) in_battle: bool,
    pub(super) party_id: Option<u64>,
    pub(super) is_party_leader: bool,
    pub(super) party_follow_index: Option<u8>,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct BrowserSceneState {
    /// `"login"` | `"world"` | `"battle"`
    pub(super) mode: String,
    #[serde(default = "default_map_id")]
    pub(super) map_id: String,
    #[serde(default = "default_selected_class")]
    pub(super) selected_class: String,
    #[serde(default = "default_hero_asset")]
    pub(super) self_asset_id: String,
    #[serde(default)]
    pub(super) self_name: String,
    #[serde(default)]
    pub(super) self_guild_name: Option<String>,
    #[serde(default)]
    pub(super) self_is_lord: bool,
    #[serde(default)]
    pub(super) self_is_party_leader: bool,
    #[serde(default)]
    pub(super) self_party_follow_index: Option<u8>,
    #[serde(default)]
    pub(super) self_potential_ignited: bool,
    #[serde(default)]
    pub(super) self_equipped_appearances: Vec<EquippedAppearanceEntry>,
    #[serde(default)]
    pub(super) self_appearance: Option<HeroAppearance>,
    #[serde(default)]
    pub(super) login_appearance: Option<HeroAppearance>,
    #[serde(default)]
    pub(super) login_closeup: bool,
    #[serde(default)]
    pub(super) has_territory_lord: bool,
    #[serde(default)]
    pub(super) peers: Vec<PeerInputDesc>,
}

fn default_map_id() -> String {
    "M01".to_string()
}

fn default_selected_class() -> String {
    "tianjian".to_string()
}

fn default_hero_asset() -> String {
    "hero_jianxiake".to_string()
}

impl Default for BrowserSceneState {
    fn default() -> Self {
        Self {
            mode: "login".to_string(),
            map_id: "M01".to_string(),
            selected_class: "tianjian".to_string(),
            self_asset_id: "hero_jianxiake".to_string(),
            self_name: String::new(),
            self_guild_name: None,
            self_is_lord: false,
            self_is_party_leader: false,
            self_party_follow_index: None,
            self_potential_ignited: false,
            self_equipped_appearances: Vec::new(),
            self_appearance: None,
            login_appearance: None,
            login_closeup: false,
            has_territory_lord: false,
            peers: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind")]
pub(super) enum PendingWorldInteraction {
    #[serde(rename = "npc")]
    Npc {
        label: String,
        asset_id: String,
        wx: f32,
        wz: f32,
    },
    #[serde(rename = "portal")]
    Portal {
        label: String,
        target_map_id: String,
        wx: f32,
        wz: f32,
    },
    #[serde(rename = "pet_realm_spawn")]
    PetRealmSpawn {
        spawn_id: u64,
        label: String,
        wx: f32,
        wz: f32,
    },
}

