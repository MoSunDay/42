use std::path::Path;
use std::time::Instant;

use game_client::platform::native::{probe_native_boot_info, NativeFrameTransport};
use game_client::{
    AudioUnlockState, BlueprintBundle, GraphicsBackendKind, PlatformTransport, TransportState,
    WgpuRenderer,
};
use game_data::{ClassId, GameData};
use shared_proto::{decode_frame, encode_frame, ClientMsg, ServerMsg, PROTOCOL_VERSION};

#[test]
fn single_file_blueprint_bundle_parses_fast_and_validates_100_percent() {
    let t0 = Instant::now();
    let bundle = BlueprintBundle::build_from_embedded();
    assert!(
        bundle.total_blueprints >= 130,
        "Expected >= 130 embedded blueprints, got {}",
        bundle.total_blueprints
    );
    assert_eq!(bundle.fnv1a64_digest.len(), 16);

    let compact = bundle.to_compact_json().expect("serialize blueprint bundle");
    // Uncompressed JSON stays compact (~235 KB raw -> ~33 KB gzip, well under 100 KB gzip budget!)
    assert!(
        compact.len() < 350 * 1024,
        "Compact blueprint bundle JSON unexpectedly large: {} bytes",
        compact.len()
    );

    let t_parse = Instant::now();
    let parsed = BlueprintBundle::from_json(&compact).expect("parse blueprint bundle");
    let catalog = parsed.into_catalog().expect("build catalog from bundle");
    let parse_ms = t_parse.elapsed().as_secs_f64() * 1000.0;
    assert!(
        parse_ms < 500.0,
        "First-screen blueprint bundle parse must stay << 1s, took {parse_ms:.1} ms"
    );

    let data = GameData::load_embedded().expect("game data");
    let report = catalog
        .validate_against_game_data(&data)
        .expect("bundle catalog passes 100% link validation");
    assert_eq!(report.artifacts_verified, 24);
    assert_eq!(report.maps_verified, 10);
    assert!(t0.elapsed().as_secs_f64() < 1.0);
}

#[test]
fn platform_transport_shares_exact_shared_proto_binary_ws_frames_and_boot_info() {
    let mut tr = NativeFrameTransport::new();
    assert_eq!(tr.state(), TransportState::Connected);

    // 1. Outbound ClientMsg encodes into exact shared-proto binary frame for /ws
    tr.send(&ClientMsg::CreateChar {
        name: "青云剑客".into(),
        class_id: ClassId::Tianjian,
    })
    .expect("encode ClientMsg");
    let raw_out = tr.pop_outbound_frame().expect("outbound binary frame");
    let (hdr, decoded_c2s): (_, ClientMsg) = decode_frame(&raw_out).expect("decode ClientMsg");
    assert_eq!(hdr.version, PROTOCOL_VERSION);
    assert_eq!(hdr.seq, 1);
    assert_eq!(
        decoded_c2s,
        ClientMsg::CreateChar {
            name: "青云剑客".into(),
            class_id: ClassId::Tianjian,
        }
    );

    // 2. Inbound ServerMsg binary frame decodes cleanly into typed queue
    let raw_in = encode_frame(
        7,
        &ServerMsg::Pong {
            server_time_ms: 120,
        },
    )
    .expect("encode ServerMsg");
    tr.push_inbound_frame(&raw_in).expect("push inbound binary frame");
    let received = tr.poll_incoming();
    assert_eq!(received.len(), 1);
    assert_eq!(
        received[0],
        ServerMsg::Pong {
            server_time_ms: 120,
        }
    );

    // 3. Boot info reports real adapter + backend + protocol version + bundle metadata
    let renderer = WgpuRenderer::new_headless().expect("native renderer");
    let bundle = BlueprintBundle::build_from_embedded();
    let boot = probe_native_boot_info(&renderer, &bundle);
    assert_eq!(boot.target, "native");
    assert_ne!(boot.graphics_backend, GraphicsBackendKind::Unknown);
    assert_eq!(boot.audio_unlock, AudioUnlockState::Unlocked);
    assert_eq!(boot.ws_protocol_version, PROTOCOL_VERSION);
    assert_eq!(boot.blueprint_count, bundle.total_blueprints);
    assert!(boot.blueprint_count >= 130);
    assert!(boot.blueprint_bundle_bytes > 50_000);
}

#[test]
fn web_client_shell_trunk_and_audio_worker_files_are_complete() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let web_dir = root.join("web-client");
    let trunk = std::fs::read_to_string(web_dir.join("Trunk.toml")).expect("Trunk.toml");
    let html = std::fs::read_to_string(web_dir.join("index.html")).expect("index.html");
    let worker = std::fs::read_to_string(web_dir.join("audio_worker.js")).expect("audio_worker.js");
    let script = std::fs::read_to_string(web_dir.join("build_wasm.sh")).expect("build_wasm.sh");

    assert!(trunk.contains("/ws"));
    assert!(html.contains("data-wasm-opt=\"z\""));
    assert!(html.contains("xianmeng-canvas"));
    assert!(html.contains("audio_worker.js"));
    assert!(html.contains("unlock_audio_on_gesture"));
    assert!(worker.contains("wasm_synthesize_audio_pcm"));
    assert!(script.contains("wasm32-unknown-unknown"));
    assert!(script.contains("wasm-release"));
}
