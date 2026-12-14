//! Verification suite for TODO #20:
//! - Cross-repo `PROTOCOL_SCHEMA_HASH` parity & live `/ws/v2` `xian-shield` handshake for Pet Realm
//! - Forged non-`L01` `EngagePetRealmSpawn` 100% interception & audit recording
//! - Anti-oscillation 2-tile bot step, constant-ms macro cadence & sub-80ms spawn-sniping heuristics
//! - 0% false positives on legitimate human exploration & compliant spawn engagement
//! - `/admin/anticheat/metrics` exposing `protocol_schema` & `pet_realm_bing_plus_captures_24h`

use std::net::SocketAddr;
use std::time::Duration;

use game_data::ClassId;
use game_server::net::gateway::anticheat_hooks::{BusinessAnticheatGuard, PreDispatchVerdict};
use game_server::net::rfc6455::{base64_encode, read_ws_frame, write_ws_frame, WsOpcode};
use game_server::net::{GatewayConfig, RunningGateway};
use std::path::Path;

use shared_proto::{
    decode_bincode_payload, decode_frame, encode_bincode_payload, format_schema_fingerprint,
    ClientMsg, ServerMsg, PROTOCOL_SCHEMA_HASH, PROTOCOL_SCHEMA_SHORT_ID, PROTOCOL_SCHEMA_SOURCES,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use xian_shield_client::{build_client_proof, finalize_client_handshake, ClientIdentityConfig};
use xian_shield_server::RuleCode;
use xian_shield_wire::{
    decode_control_msg, decode_envelope_v2, encode_control_msg, encode_envelope_v2, open_frame,
    seal_frame, FrameDirection, SecretKey32, ServerHandshakeAck, ServerHelloChallenge,
    SessionKeyChain, ShieldClientKind, ShieldPolicyMode, FLAG_BUSINESS, FLAG_CONTROL_HANDSHAKE,
};

async fn ws_upgrade_v2(addr: SocketAddr) -> TcpStream {
    let mut stream = TcpStream::connect(addr).await.expect("connect");
    let _ = stream.set_nodelay(true);
    let nonce = base64_encode(&[5, 4, 3, 2, 1, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0, 9]);
    let req = format!(
        "GET /ws/v2 HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {nonce}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    stream.flush().await.unwrap();
    let mut head = Vec::with_capacity(256);
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut b).await.unwrap();
        head.push(b[0]);
    }
    assert!(String::from_utf8_lossy(&head).contains("101"));
    stream
}

async fn try_v2_handshake(
    stream: &mut TcpStream,
    key: &SecretKey32,
    schema_hash: [u8; 32],
) -> Result<SessionKeyChain, Box<ServerMsg>> {
    let ch_ws = read_ws_frame(stream, false).await.unwrap();
    let (_, raw_ch) = decode_envelope_v2(&ch_ws.payload).unwrap();
    let mut ch: ServerHelloChallenge = decode_control_msg(raw_ch).unwrap();
    ch.schema_hash = schema_hash;
    let id = ClientIdentityConfig {
        client_kind: ShieldClientKind::AgentCli,
        client_semver: "0.1.0".into(),
        client_build_id: "build-pet-realm-20".into(),
        schema_hash,
    };
    let (pending, proof) = build_client_proof(&ch, &id, key).unwrap();
    let pf = encode_envelope_v2(
        FLAG_CONTROL_HANDSHAKE,
        1,
        0,
        [0u8; 32],
        &encode_control_msg(&proof).unwrap(),
    )
    .unwrap();
    write_ws_frame(stream, WsOpcode::Binary, &pf, Some([7, 3, 5, 1]))
        .await
        .unwrap();

    let ack_ws = read_ws_frame(stream, false).await.unwrap();
    if let Ok((_hdr, payload)) = decode_envelope_v2(&ack_ws.payload) {
        let ack: ServerHandshakeAck = decode_control_msg(payload).unwrap();
        Ok(finalize_client_handshake(pending, &ack).expect("finalize v2 handshake"))
    } else {
        let (_h1, err_msg): (_, ServerMsg) = decode_frame(&ack_ws.payload).unwrap();
        Err(Box::new(err_msg))
    }
}

async fn send_v2(stream: &mut TcpStream, chain: &SessionKeyChain, seq: &mut u64, msg: &ClientMsg) {
    let raw = encode_bincode_payload(msg).unwrap();
    let frame =
        seal_frame(chain, FrameDirection::ClientToServer, FLAG_BUSINESS, *seq, &raw).unwrap();
    *seq += 1;
    write_ws_frame(stream, WsOpcode::Binary, &frame, Some([2, 4, 6, 8]))
        .await
        .unwrap();
}

async fn recv_v2(stream: &mut TcpStream, chain: &SessionKeyChain) -> ServerMsg {
    let ws = tokio::time::timeout(Duration::from_secs(5), read_ws_frame(stream, false))
        .await
        .expect("v2 frame timeout")
        .expect("read v2 frame");
    let (_hdr, payload) = open_frame(chain, FrameDirection::ServerToClient, 0, &ws.payload).unwrap();
    decode_bincode_payload(payload).unwrap()
}

async fn http_get_admin(addr: SocketAddr, path: &str, token: &str) -> String {
    let mut s = TcpStream::connect(addr).await.unwrap();
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nX-Admin-Token: {token}\r\nConnection: close\r\n\r\n"
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut buf = String::new();
    s.read_to_string(&mut buf).await.unwrap();
    buf.split("\r\n\r\n").nth(1).unwrap_or("").to_string()
}

#[test]
fn pet_realm_anticheat_rules_zero_false_positives_and_full_bot_snipe_detection() {
    assert!(
        PROTOCOL_SCHEMA_SOURCES.contains(&"src/pet_realm.rs"),
        "PROTOCOL_SCHEMA_SOURCES must include src/pet_realm.rs"
    );
    let guard = BusinessAnticheatGuard::new();
    let mode = ShieldPolicyMode::EnforceAll;
    let ck = ShieldClientKind::WebWasm;

    // 1. Legitimate player meandering across L01 with natural jitter + human pauses -> 0 findings!
    let human_path = [
        (28, 30, 1_000u64),
        (29, 30, 1_460),
        (30, 30, 2_010),
        (30, 29, 2_390),
        (31, 29, 3_120),
        (31, 28, 3_590),
        (30, 28, 4_250),
        (29, 28, 4_710),
        (29, 27, 5_680),
        (28, 27, 6_140),
        (28, 26, 6_890),
        (27, 26, 7_420),
    ];
    for &(x, y, ts) in &human_path {
        assert_eq!(
            guard.check_pet_realm_step(100, 1001, x, y, ts, mode, ck),
            PreDispatchVerdict::Allow
        );
    }
    guard.record_pet_realm_spawn_broadcast(701, 10_000);
    // Legitimate human click 320ms after spawn broadcast -> Allow & 0 audit events!
    assert_eq!(
        guard.check_pet_realm_spawn_engage(100, 1001, 701, "L01", "L01", 10_320, mode, ck),
        PreDispatchVerdict::Allow
    );
    assert_eq!(guard.total_audit_events(), 0, "legitimate player must incur 0 false positives");

    // 2. Mechanical A<->B 2-tile oscillation bot -> flagged & audited!
    let mut osc_hit = false;
    let mut ts = 20_000u64;
    for i in 0..12 {
        let (x, y) = if i % 2 == 0 { (20, 20) } else { (21, 20) };
        ts += 240 + (i as u64 % 3) * 35; // slight jitter, pure spatial oscillation
        let v = guard.check_pet_realm_step(200, 2001, x, y, ts, mode, ck);
        if v != PreDispatchVerdict::Allow {
            osc_hit = true;
        }
    }
    assert!(
        guard
            .recent_audit_events(20)
            .iter()
            .any(|r| r.account_id == 200 && r.rule == RuleCode::PetRealmBotStepOscillation),
        "A<->B 2-tile oscillation must record PetRealmBotStepOscillation audit"
    );
    assert!(osc_hit, "repeated A<->B oscillation must trigger enforcement");

    // 3. Constant-ms cadence macro walking in straight line (exact 220ms intervals, 0ms jitter)
    let mut ts3 = 40_000u64;
    for i in 0..12u16 {
        ts3 += 220;
        let _ = guard.check_pet_realm_step(300, 3001, 10 + i, 15, ts3, mode, ck);
    }
    assert!(
        guard
            .recent_audit_events(50)
            .iter()
            .any(|r| r.account_id == 300 && r.rule == RuleCode::PetRealmBotStepOscillation),
        "constant-ms bot cadence must record PetRealmBotStepOscillation audit"
    );

    // 4. Sub-80ms hourly spawn-sniping macro (2 consecutive spawns at 25ms and 30ms latency)
    guard.record_pet_realm_spawn_broadcast(801, 60_000);
    guard.record_pet_realm_spawn_broadcast(802, 70_000);
    // First sub-80ms hit alone does NOT false-positive
    assert_eq!(
        guard.check_pet_realm_spawn_engage(400, 4001, 801, "L01", "L01", 60_025, mode, ck),
        PreDispatchVerdict::Allow
    );
    // Second consecutive sub-80ms hit triggers PetRealmSpawnMacroSnipe!
    let v_snipe =
        guard.check_pet_realm_spawn_engage(400, 4001, 802, "L01", "L01", 70_030, mode, ck);
    assert!(
        guard
            .recent_audit_events(50)
            .iter()
            .any(|r| r.account_id == 400 && r.rule == RuleCode::PetRealmSpawnMacroSnipe),
        "consecutive <80ms spawn engagements must record PetRealmSpawnMacroSnipe (verdict={v_snipe:?})"
    );

    // 5. Forged non-L01 engage attempt -> immediately recorded as PetRealmForgedEngageContext
    let _ = guard.check_pet_realm_spawn_engage(500, 5001, 802, "M01", "L01", 70_500, mode, ck);
    assert!(
        guard
            .recent_audit_events(50)
            .iter()
            .any(|r| r.account_id == 500 && r.rule == RuleCode::PetRealmForgedEngageContext),
        "non-L01 EngagePetRealmSpawn must record PetRealmForgedEngageContext"
    );
}

#[tokio::test]
async fn live_v2_shield_handshake_schema_parity_forged_engage_block_and_admin_metrics() {
    let dir = std::env::temp_dir().join(format!(
        "xianpetrealm_shield_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("shield.db");

    let build_key = SecretKey32::from_bytes([0x5Au8; 32]);
    let admin_tok = "pet-realm-shield-audit-test-tok".to_string();
    // 0. Cross-repo protocol_contract_snapshot.json parity between /root/42 and /root/xian-shield
    let shield_snap = Path::new("/root/xian-shield/crates/xian-shield-wire/tests/fixtures/protocol_contract_snapshot.json");
    let snap_json: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(shield_snap).expect("read xian-shield snapshot"),
    )
    .unwrap();
    assert_eq!(
        snap_json["schema_fingerprint"].as_str(),
        Some(format_schema_fingerprint(&PROTOCOL_SCHEMA_HASH).as_str())
    );
    assert_eq!(snap_json["schema_short_id"].as_str(), Some(PROTOCOL_SCHEMA_SHORT_ID));

    let cfg = GatewayConfig {
        db_path: Some(db_path),
        admin_token: Some(admin_tok.clone()),
        shield_mode: ShieldPolicyMode::EnforceAll,
        shield_build_key: Some(build_key.clone()),
        ..GatewayConfig::default()
    };
    let gw = RunningGateway::start(cfg).await.expect("start gateway");
    let addr = gw.local_addr;

    // 1. Drifted schema hash must be rejected at /ws/v2 handshake
    let mut drifted = PROTOCOL_SCHEMA_HASH;
    drifted[0] ^= 0xFF;
    let mut s_bad = ws_upgrade_v2(addr).await;
    let bad_res = try_v2_handshake(&mut s_bad, &build_key, drifted).await;
    assert!(bad_res.is_err(), "drifted schema hash must be rejected");

    // 2. Canonical PROTOCOL_SCHEMA_HASH succeeds /ws/v2 handshake and serves PetRealm protocol
    let mut s_ok = ws_upgrade_v2(addr).await;
    let chain = try_v2_handshake(&mut s_ok, &build_key, PROTOCOL_SCHEMA_HASH)
        .await
        .expect("canonical schema handshake must succeed");
    let mut seq = 2u64;

    send_v2(
        &mut s_ok,
        &chain,
        &mut seq,
        &ClientMsg::Login {
            username: "shield_pet_tester".into(),
            password: "pass_ok_123".into(),
        },
    )
    .await;
    let _ = recv_v2(&mut s_ok, &chain).await;
    send_v2(
        &mut s_ok,
        &chain,
        &mut seq,
        &ClientMsg::CreateChar {
            name: "风控测灵使".into(),
            class_id: ClassId::Tianjian,
        },
    )
    .await;
    assert!(matches!(recv_v2(&mut s_ok, &chain).await, ServerMsg::CharSnapshot(_)));
    send_v2(&mut s_ok, &chain, &mut seq, &ClientMsg::EnterMap { map_id: "M01".into() }).await;
    assert!(matches!(recv_v2(&mut s_ok, &chain).await, ServerMsg::MapEntered { .. }));

    // Query L01 status over encrypted v2 works cleanly
    send_v2(
        &mut s_ok,
        &chain,
        &mut seq,
        &ClientMsg::QueryPetRealmStatus {
            map_id: "L01".into(),
        },
    )
    .await;
    let mut got_status = false;
    for _ in 0..4 {
        if let ServerMsg::PetRealmStatus { map_id, .. } = recv_v2(&mut s_ok, &chain).await {
            assert_eq!(map_id, "L01");
            got_status = true;
            break;
        }
    }
    assert!(got_status, "must receive PetRealmStatus over /ws/v2");

    // 3. Forged EngagePetRealmSpawn while sitting in M01 must be intercepted & recorded in audit ring!
    send_v2(
        &mut s_ok,
        &chain,
        &mut seq,
        &ClientMsg::EngagePetRealmSpawn { spawn_id: 9999 },
    )
    .await;
    let err = recv_v2(&mut s_ok, &chain).await;
    assert!(
        matches!(err, ServerMsg::Error { .. }),
        "forged non-L01 EngagePetRealmSpawn must be rejected with ServerMsg::Error, got {err:?}"
    );
    assert!(
        gw.state
            .anticheat
            .recent_audit_events(20)
            .iter()
            .any(|r| r.rule == RuleCode::PetRealmForgedEngageContext),
        "forged non-L01 EngagePetRealmSpawn must be recorded in anticheat audit ring"
    );

    // 4. Ops /admin/anticheat/metrics reports protocol_schema & pet_realm_bing_plus_captures_24h
    let body = http_get_admin(addr, "/admin/anticheat/metrics", &admin_tok).await;
    let v: serde_json::Value = serde_json::from_str(&body).expect("metrics JSON");
    assert_eq!(v["ok"], true);
    assert_eq!(v["protocol_schema"], PROTOCOL_SCHEMA_SHORT_ID);
    assert!(v["v2_handshakes_ok"].as_u64().unwrap_or(0) >= 1);
    assert!(v["pet_realm_bing_plus_captures_24h"].is_i64());

    gw.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}
