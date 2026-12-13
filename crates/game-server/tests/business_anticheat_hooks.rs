//! Integration tests for server-side business anti-cheat hooks:
//! movement anti-teleport + safe correction, idempotency key deduplication & market laundering audit.

use std::net::SocketAddr;

use game_data::ClassId;
use game_server::net::rfc6455::{base64_encode, read_ws_frame, write_ws_frame, WsOpcode};
use game_server::net::{GatewayConfig, RunningGateway};
use shared_proto::{
    decode_bincode_payload, derive_idempotency_key, encode_bincode_payload,
    wrap_idempotent_payload, ClientMsg, GameErrorCode, ServerMsg, PROTOCOL_SCHEMA_HASH,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use xian_shield_client::{
    build_client_proof, finalize_client_handshake, ClientIdentityConfig,
};
use xian_shield_server::{RiskAction, RuleCode};
use xian_shield_wire::{
    decode_control_msg, decode_envelope_v2, encode_control_msg, encode_envelope_v2, open_frame,
    seal_frame, FrameDirection, SecretKey32, ServerHandshakeAck, ServerHelloChallenge,
    SessionKeyChain, ShieldClientKind, ShieldPolicyMode, FLAG_BUSINESS, FLAG_CONTROL_HANDSHAKE,
    FLAG_HAS_IDEMPOTENCY,
};

async fn connect_v2_cli(addr: SocketAddr, key: &SecretKey32) -> (TcpStream, SessionKeyChain) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let _ = stream.set_nodelay(true);
    let nonce = base64_encode(&[11, 22, 33, 44, 55, 66, 77, 88, 99, 10, 20, 30, 40, 50, 60, 70]);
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

    let ch_ws = read_ws_frame(&mut stream, false).await.unwrap();
    let (_, raw_ch) = decode_envelope_v2(&ch_ws.payload).unwrap();
    let ch: ServerHelloChallenge = decode_control_msg(raw_ch).unwrap();
    let id = ClientIdentityConfig {
        client_kind: ShieldClientKind::AgentCli,
        client_semver: "0.1.0".into(),
        client_build_id: "build-ac-test".into(),
        schema_hash: PROTOCOL_SCHEMA_HASH,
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
    write_ws_frame(&mut stream, WsOpcode::Binary, &pf, Some([1, 2, 3, 4]))
        .await
        .unwrap();
    let ack_ws = read_ws_frame(&mut stream, false).await.unwrap();
    let (_, raw_ack) = decode_envelope_v2(&ack_ws.payload).unwrap();
    let ack: ServerHandshakeAck = decode_control_msg(raw_ack).unwrap();
    let chain = finalize_client_handshake(pending, &ack).unwrap();
    (stream, chain)
}

async fn send_v2_msg(
    stream: &mut TcpStream,
    chain: &SessionKeyChain,
    seq: &mut u64,
    msg: &ClientMsg,
    idem_key: Option<shared_proto::IdempotencyKey>,
) {
    let raw = encode_bincode_payload(msg).unwrap();
    let (flags, payload) = match idem_key {
        Some(k) => (
            FLAG_BUSINESS | FLAG_HAS_IDEMPOTENCY,
            wrap_idempotent_payload(k, &raw).unwrap(),
        ),
        None => (FLAG_BUSINESS, raw),
    };
    let f = seal_frame(chain, FrameDirection::ClientToServer, flags, *seq, &payload).unwrap();
    *seq += 1;
    write_ws_frame(stream, WsOpcode::Binary, &f, Some([3, 3, 3, 3]))
        .await
        .unwrap();
}

async fn recv_v2_business(stream: &mut TcpStream, chain: &SessionKeyChain) -> ServerMsg {
    loop {
        let ws = read_ws_frame(stream, false).await.unwrap();
        let (hdr, raw) = open_frame(chain, FrameDirection::ServerToClient, 10_000, &ws.payload).unwrap();
        if (hdr.flags & FLAG_BUSINESS) != 0 {
            return decode_bincode_payload(raw).unwrap();
        }
    }
}

#[tokio::test]
async fn teleport_rejection_idempotency_dedup_and_market_laundering_hooks() {
    let build_key = SecretKey32::from_bytes([0x5Cu8; 32]);
    let gw = RunningGateway::start(GatewayConfig {
        enforce_map_walkable: true,
        shield_mode: ShieldPolicyMode::EnforceCli,
        shield_build_key: Some(build_key.clone()),
        shield_challenge_min_ms: 60_000,
        shield_challenge_max_ms: 60_000,
        ..Default::default()
    })
    .await
    .unwrap();

    let (mut s, chain) = connect_v2_cli(gw.local_addr, &build_key).await;
    let mut seq = 1u64;

    // 1. Register + CreateChar + EnterMap M01
    send_v2_msg(
        &mut s,
        &chain,
        &mut seq,
        &ClientMsg::Register {
            username: "ac_hero".into(),
            password: "pw".into(),
        },
        None,
    )
    .await;
    assert!(matches!(recv_v2_business(&mut s, &chain).await, ServerMsg::LoginOk { .. }));

    send_v2_msg(
        &mut s,
        &chain,
        &mut seq,
        &ClientMsg::CreateChar {
            name: "反作弊剑客".into(),
            class_id: ClassId::Tianjian,
        },
        None,
    )
    .await;
    assert!(matches!(recv_v2_business(&mut s, &chain).await, ServerMsg::CharSnapshot(_)));

    send_v2_msg(
        &mut s,
        &chain,
        &mut seq,
        &ClientMsg::EnterMap {
            map_id: "M01".into(),
        },
        None,
    )
    .await;
    let spawn_xy = match recv_v2_business(&mut s, &chain).await {
        ServerMsg::MapEntered { entities, .. } => (entities[0].pos_x, entities[0].pos_y),
        other => panic!("expected MapEntered, got {other:?}"),
    };

    // 2. Attempt teleport leap across map -> MUST receive AoiSync safe correction + desensitized error
    let tp_x = spawn_xy.0.saturating_add(45).min(95);
    let tp_y = spawn_xy.1.saturating_add(35).min(95);
    send_v2_msg(&mut s, &chain, &mut seq, &ClientMsg::MoveTo { x: tp_x, y: tp_y }, None).await;
    let correction = recv_v2_business(&mut s, &chain).await;
    assert!(
        matches!(correction, ServerMsg::AoiSync { ref moved, .. } if moved == &vec![(1, spawn_xy.0, spawn_xy.1)]),
        "expected safe AoiSync correction back to spawn {spawn_xy:?}, got {correction:?}"
    );
    let err = recv_v2_business(&mut s, &chain).await;
    assert!(
        matches!(err, ServerMsg::Error { code: GameErrorCode::BadRequest, ref message } if !message.contains("Teleport")),
        "expected desensitized BadRequest, got {err:?}"
    );
    let audits = gw.state.anticheat.recent_audit_events(10);
    assert!(
        audits
            .iter()
            .any(|a| matches!(a.rule, RuleCode::MoveTeleport | RuleCode::MoveWallClip)),
        "audit ring must record movement violation: {audits:?}"
    );

    // 3. Duplicate IdempotencyKey on stateful mutation -> 1st runs, 2nd rejected with IdempotencyConflict!
    let idem = derive_idempotency_key("ac_hero", "market.buy", b"listing=404");
    send_v2_msg(
        &mut s,
        &chain,
        &mut seq,
        &ClientMsg::MarketBuy { listing_id: 404 },
        Some(idem),
    )
    .await;
    let first_resp = recv_v2_business(&mut s, &chain).await;
    assert!(
        matches!(first_resp, ServerMsg::Error { code: GameErrorCode::ListingNotFound, .. }),
        "first request must reach business handler, got {first_resp:?}"
    );

    send_v2_msg(
        &mut s,
        &chain,
        &mut seq,
        &ClientMsg::MarketBuy { listing_id: 404 },
        Some(idem),
    )
    .await;
    let dup_resp = recv_v2_business(&mut s, &chain).await;
    assert!(
        matches!(dup_resp, ServerMsg::Error { code: GameErrorCode::IdempotencyConflict, .. }),
        "duplicate idempotency key MUST be blocked before business execution, got {dup_resp:?}"
    );

    // 4. Market silver laundering + same-source collusion hook triggers audit & KickSession escalation
    let same_src = [0xAAu8; 16];
    gw.state.anticheat.bind_account_source(901, same_src);
    gw.state.anticheat.bind_account_source(902, same_src);
    let dec = gw.state.anticheat.record_market_trade(
        901,
        9001,
        902,
        1_000_000,
        20_000,
        50_000,
        ShieldPolicyMode::EnforceCli,
        ShieldClientKind::AgentCli,
    );
    assert_eq!(dec.effective_action, RiskAction::KickSession);
    assert_eq!(dec.audit_records.len(), 2);

    gw.shutdown();
}
