//! Native desktop platform adapter (Vulkan/Metal/DX12 + `shared-proto` binary framing + background audio thread).

use std::collections::VecDeque;

use shared_proto::{decode_frame, encode_frame, ClientMsg, ServerMsg, PROTOCOL_VERSION};

use crate::gpu::WgpuRenderer;
use crate::platform::{
    AudioUnlockState, BlueprintBundle, GraphicsBackendKind, PlatformBootInfo, PlatformTransport,
    TransportState,
};

/// Native binary frame queue using 100% identical `shared-proto` wire framing as browser `/ws`.
pub struct NativeFrameTransport {
    state: TransportState,
    next_seq: u32,
    outbound_frames: VecDeque<Vec<u8>>,
    inbound_msgs: VecDeque<ServerMsg>,
}

impl Default for NativeFrameTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl NativeFrameTransport {
    pub fn new() -> Self {
        Self {
            state: TransportState::Connected,
            next_seq: 1,
            outbound_frames: VecDeque::new(),
            inbound_msgs: VecDeque::new(),
        }
    }

    /// Pop next binary `shared-proto` wire frame ready to write into an RFC 6455 Binary WS packet.
    pub fn pop_outbound_frame(&mut self) -> Option<Vec<u8>> {
        self.outbound_frames.pop_front()
    }

    /// Feed a raw binary frame received from `/ws` and decode into a typed `ServerMsg`.
    pub fn push_inbound_frame(&mut self, bytes: &[u8]) -> Result<(), String> {
        let (_hdr, msg): (_, ServerMsg) =
            decode_frame(bytes).map_err(|e| format!("Decode ServerMsg frame: {e}"))?;
        self.inbound_msgs.push_back(msg);
        Ok(())
    }
}

impl PlatformTransport for NativeFrameTransport {
    fn state(&self) -> TransportState {
        self.state.clone()
    }

    fn send(&mut self, msg: &ClientMsg) -> Result<(), String> {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        let bytes = encode_frame(seq, msg).map_err(|e| format!("Encode ClientMsg frame: {e}"))?;
        self.outbound_frames.push_back(bytes);
        Ok(())
    }

    fn poll_incoming(&mut self) -> Vec<ServerMsg> {
        self.inbound_msgs.drain(..).collect()
    }
}

/// Probe native `wgpu` adapter & bundle boot info.
pub fn probe_native_boot_info(renderer: &WgpuRenderer, bundle: &BlueprintBundle) -> PlatformBootInfo {
    let json_len = bundle.to_compact_json().map(|s| s.len()).unwrap_or(0);
    PlatformBootInfo {
        target: "native".to_string(),
        graphics_backend: GraphicsBackendKind::from_wgpu_backend(renderer.backend()),
        adapter_name: renderer.adapter_name().to_string(),
        audio_unlock: AudioUnlockState::Unlocked,
        ws_protocol_version: PROTOCOL_VERSION,
        blueprint_count: bundle.total_blueprints,
        blueprint_bundle_bytes: json_len,
    }
}
