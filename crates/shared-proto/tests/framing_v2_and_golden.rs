//! Wire Frame v2 envelope tests & canonical Golden Binary Vectors contract snapshot.

use std::fs;
use std::path::Path;

use shared_proto::{
    decode_bincode_payload, decode_frame, decode_raw_frame_v2, encode_bincode_payload,
    encode_frame, encode_raw_frame_v2, parse_header_v2, peek_frame_version,
    try_decode_stream_raw_v2, v2_header_auth_prefix, ClientMsg, FrameHeaderV2, ProtoError,
    ServerMsg, FLAG_BUSINESS, FLAG_CONTROL_HANDSHAKE, FLAG_CONTROL_KEEPALIVE,
    FLAG_CONTROL_REKEY, FLAG_HAS_IDEMPOTENCY, FRAME_V2_HEADER_LEN, MAX_FRAME_PAYLOAD_BYTES,
    PROTOCOL_SCHEMA_FINGERPRINT, PROTOCOL_SCHEMA_SHORT_ID, PROTOCOL_VERSION, PROTOCOL_VERSION_V2,
};

fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn from_hex(hex: &str) -> Vec<u8> {
    let raw = hex.trim().as_bytes();
    assert_eq!(raw.len() % 2, 0);
    let mut out = Vec::with_capacity(raw.len() / 2);
    for pair in raw.as_chunks::<2>().0 {
        let hi = match pair[0] {
            b'0'..=b'9' => pair[0] - b'0',
            b'a'..=b'f' => pair[0] - b'a' + 10,
            _ => panic!("invalid hex char"),
        };
        let lo = match pair[1] {
            b'0'..=b'9' => pair[1] - b'0',
            b'a'..=b'f' => pair[1] - b'a' + 10,
            _ => panic!("invalid hex char"),
        };
        out.push((hi << 4) | lo);
    }
    out
}

fn build_golden_snapshot_json() -> String {
    let ping_msg = ClientMsg::Ping {
        client_time_ms: 1_765_500_000_000,
    };
    let move_msg = ClientMsg::MoveTo { x: 24, y: 18 };
    let pong_msg = ServerMsg::Pong {
        server_time_ms: 1_765_500_000_042,
    };

    let v1_ping = encode_frame(1, &ping_msg).unwrap();
    let v1_move = encode_frame(2, &move_msg).unwrap();
    let v1_pong = encode_frame(1, &pong_msg).unwrap();

    let ping_payload = encode_bincode_payload(&ping_msg).unwrap();
    let move_payload = encode_bincode_payload(&move_msg).unwrap();
    let pong_payload = encode_bincode_payload(&pong_msg).unwrap();

    let tag_a = [0xA5u8; 32];
    let tag_b = [0x5Au8; 32];
    let tag_c = [0x3Cu8; 32];

    let v2_ping = encode_raw_frame_v2(FLAG_BUSINESS, 1, 1, tag_a, &ping_payload).unwrap();
    let v2_move = encode_raw_frame_v2(
        FLAG_BUSINESS | FLAG_HAS_IDEMPOTENCY,
        42,
        2,
        tag_b,
        &move_payload,
    )
    .unwrap();
    let v2_control =
        encode_raw_frame_v2(FLAG_CONTROL_KEEPALIVE, 99, 3, tag_c, b"keepalive").unwrap();

    format!(
        "{{\n  \"protocol_version_v1\": {},\n  \"protocol_version_v2\": {},\n  \"frame_v2_header_len\": {},\n  \"max_frame_payload_bytes\": {},\n  \"schema_fingerprint\": \"{}\",\n  \"schema_short_id\": \"{}\",\n  \"v1_vectors\": [\n    {{\"name\": \"c2s_ping\", \"seq\": 1, \"frame_hex\": \"{}\"}},\n    {{\"name\": \"c2s_move_to\", \"seq\": 2, \"frame_hex\": \"{}\"}},\n    {{\"name\": \"s2c_pong\", \"seq\": 1, \"frame_hex\": \"{}\"}}\n  ],\n  \"v2_vectors\": [\n    {{\"name\": \"c2s_ping_v2\", \"flags\": {}, \"seq\": 1, \"key_epoch\": 1, \"auth_tag_hex\": \"{}\", \"payload_hex\": \"{}\", \"frame_hex\": \"{}\"}},\n    {{\"name\": \"c2s_move_idem_v2\", \"flags\": {}, \"seq\": 42, \"key_epoch\": 2, \"auth_tag_hex\": \"{}\", \"payload_hex\": \"{}\", \"frame_hex\": \"{}\"}},\n    {{\"name\": \"ctrl_keepalive_v2\", \"flags\": {}, \"seq\": 99, \"key_epoch\": 3, \"auth_tag_hex\": \"{}\", \"payload_hex\": \"{}\", \"frame_hex\": \"{}\"}}\n  ],\n  \"s2c_pong_payload_hex\": \"{}\"\n}}\n",
        PROTOCOL_VERSION,
        PROTOCOL_VERSION_V2,
        FRAME_V2_HEADER_LEN,
        MAX_FRAME_PAYLOAD_BYTES,
        PROTOCOL_SCHEMA_FINGERPRINT,
        PROTOCOL_SCHEMA_SHORT_ID,
        to_hex(&v1_ping),
        to_hex(&v1_move),
        to_hex(&v1_pong),
        FLAG_BUSINESS,
        to_hex(&tag_a),
        to_hex(&ping_payload),
        to_hex(&v2_ping),
        FLAG_BUSINESS | FLAG_HAS_IDEMPOTENCY,
        to_hex(&tag_b),
        to_hex(&move_payload),
        to_hex(&v2_move),
        FLAG_CONTROL_KEEPALIVE,
        to_hex(&tag_c),
        to_hex(b"keepalive"),
        to_hex(&v2_control),
        to_hex(&pong_payload),
    )
}

#[test]
fn v2_envelope_roundtrip_streaming_and_anti_oom_guards() {
    let msg = ClientMsg::MoveTo { x: 10, y: 20 };
    let payload = encode_bincode_payload(&msg).unwrap();
    let tag = [0x7Eu8; 32];

    let raw = encode_raw_frame_v2(
        FLAG_BUSINESS | FLAG_CONTROL_HANDSHAKE | FLAG_CONTROL_REKEY,
        123_456_789,
        7,
        tag,
        &payload,
    )
    .unwrap();
    assert_eq!(peek_frame_version(&raw).unwrap(), PROTOCOL_VERSION_V2);
    assert_eq!(raw.len(), FRAME_V2_HEADER_LEN + payload.len());

    let (hdr, decoded_payload) = decode_raw_frame_v2(&raw).unwrap();
    assert_eq!(
        hdr,
        FrameHeaderV2 {
            payload_len: payload.len() as u32,
            version: PROTOCOL_VERSION_V2,
            flags: FLAG_BUSINESS | FLAG_CONTROL_HANDSHAKE | FLAG_CONTROL_REKEY,
            seq: 123_456_789,
            key_epoch: 7,
            auth_tag: tag,
        }
    );
    assert_eq!(&raw[0..18], &v2_header_auth_prefix(&hdr));
    let decoded_msg: ClientMsg = decode_bincode_payload(decoded_payload).unwrap();
    assert_eq!(decoded_msg, msg);

    // Streaming incremental decode across arbitrary chunk boundaries
    let mut stream_buf = Vec::new();
    stream_buf.extend_from_slice(&raw[..12]);
    assert!(try_decode_stream_raw_v2(&mut stream_buf).unwrap().is_none());
    stream_buf.extend_from_slice(&raw[12..]);
    let (s_hdr, s_payload) = try_decode_stream_raw_v2(&mut stream_buf)
        .unwrap()
        .expect("complete v2 frame");
    assert_eq!(s_hdr, hdr);
    assert_eq!(s_payload, payload);
    assert!(stream_buf.is_empty());

    // Anti-OOM pre-allocation rejection
    let mut oom_hdr = [0u8; FRAME_V2_HEADER_LEN];
    oom_hdr[0..4].copy_from_slice(&((MAX_FRAME_PAYLOAD_BYTES as u32) + 1).to_be_bytes());
    oom_hdr[4..6].copy_from_slice(&PROTOCOL_VERSION_V2.to_be_bytes());
    oom_hdr[6..8].copy_from_slice(&FLAG_BUSINESS.to_be_bytes());
    assert!(matches!(
        parse_header_v2(&oom_hdr),
        Err(ProtoError::FrameTooLarge { .. })
    ));

    // Unknown flags rejection
    assert!(matches!(
        encode_raw_frame_v2(0x8000, 1, 1, tag, &payload),
        Err(ProtoError::Codec(_))
    ));

    // Version mismatch rejection
    let mut bad_ver = raw.clone();
    bad_ver[4..6].copy_from_slice(&99u16.to_be_bytes());
    assert!(matches!(
        peek_frame_version(&bad_ver),
        Err(ProtoError::VersionMismatch { actual: 99, .. })
    ));

    // Trailing bytes rejection
    let mut trailing = raw.clone();
    trailing.push(0xff);
    assert!(matches!(
        decode_raw_frame_v2(&trailing),
        Err(ProtoError::Codec(_))
    ));

    // v1 version peek compatibility
    let v1 = encode_frame(1, &msg).unwrap();
    assert_eq!(peek_frame_version(&v1).unwrap(), PROTOCOL_VERSION);
    let (_h1, m1): (_, ClientMsg) = decode_frame(&v1).unwrap();
    assert_eq!(m1, msg);
}

#[test]
fn golden_protocol_contract_snapshot_matches_exactly() {
    let fixture_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/protocol_contract_snapshot.json");
    let expected = build_golden_snapshot_json();
    if std::env::var("UPDATE_GOLDEN").ok().as_deref() == Some("1") {
        if let Some(parent) = fixture_path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&fixture_path, &expected).unwrap();
    }
    let actual = fs::read_to_string(&fixture_path)
        .expect("protocol_contract_snapshot.json must exist; run with UPDATE_GOLDEN=1 to refresh");
    assert_eq!(
        actual, expected,
        "protocol_contract_snapshot.json drifted from compiled shared-proto schema/framing!"
    );

    // Verify we can decode the stored v1 hex back to exact typed messages
    let ping_hex = expected
        .split("\"c2s_ping\", \"seq\": 1, \"frame_hex\": \"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let (h1, decoded): (_, ClientMsg) = decode_frame(&from_hex(ping_hex)).unwrap();
    assert_eq!(h1.seq, 1);
    assert_eq!(
        decoded,
        ClientMsg::Ping {
            client_time_ms: 1_765_500_000_000
        }
    );
}
