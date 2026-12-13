//! End-to-end live WebSocket gateway tests for `xian-shield-server` integration:
//! v2 Challenge-Response handshake, schema fingerprint enforcement, per-frame MAC & anti-replay,
//! silent background keepalive challenge/proof, live KeyRekey, and v1 client zero-regression.

use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::time::Duration;

use game_server::net::gateway::shield::derive_connection_att_digest;
use game_server::net::rfc6455::{base64_encode, read_ws_frame, write_ws_frame, WsOpcode};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    decode_bincode_payload, decode_frame, encode_bincode_payload, ClientMsg, GameErrorCode,
    ServerMsg, PROTOCOL_SCHEMA_HASH,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use xian_shield_client::{
    build_client_proof, finalize_client_handshake, ClientIdentityConfig, OpaqueAsyncChannel,
    OpaqueChannelError,
};
use xian_shield_wire::{
    advance_key_chain, compute_keepalive_proof_mac, csprng_bytes_32, decode_control_msg,
    decode_envelope_v2, encode_control_msg, encode_envelope_v2, open_frame, seal_frame,
    FrameDirection, SecretKey32, ServerHandshakeAck, ServerHelloChallenge, SessionKeyChain,
    ShieldClientKind, ShieldKeepaliveChallenge, ShieldKeepaliveProof, ShieldPolicyMode,
    DEFAULT_REKEY_GRACE_MS, FLAG_BUSINESS, FLAG_CONTROL_HANDSHAKE, FLAG_CONTROL_KEEPALIVE,
    FLAG_CONTROL_REKEY,
};

async fn ws_upgrade_raw(addr: SocketAddr, path: &str, extra_headers: &str) -> TcpStream {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let _ = stream.set_nodelay(true);
    let nonce = base64_encode(&[7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22]);
    let req = format!(
        "GET {path} HTTP/1.1\r\n\
         Host: {addr}\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: {nonce}\r\n\
         Sec-WebSocket-Version: 13\r\n\
         {extra_headers}\r\n"
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    stream.flush().await.unwrap();

    let mut head = Vec::with_capacity(256);
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).await.unwrap();
        head.push(byte[0]);
    }
    let head_str = String::from_utf8_lossy(&head);
    assert!(head_str.contains("101"), "expected 101, got {head_str}");
    stream
}

#[allow(clippy::result_large_err)]
async fn perform_client_v2_handshake(
    stream: &mut TcpStream,
    build_key: &SecretKey32,
    build_id: &str,
    schema_hash: [u8; 32],
) -> Result<SessionKeyChain, ServerMsg> {
    // 1. Read ServerHelloChallenge
    let ch_ws = read_ws_frame(stream, false).await.unwrap();
    let (_hdr, raw_ch) = decode_envelope_v2(&ch_ws.payload).unwrap();
    let challenge: ServerHelloChallenge = decode_control_msg(raw_ch).unwrap();

    // 2. Build & send ClientHandshakeProof (allow testing drifted schema against server)
    let mut fixed_ch = challenge.clone();
    fixed_ch.schema_hash = schema_hash;
    let id = ClientIdentityConfig {
        client_kind: ShieldClientKind::AgentCli,
        client_semver: "0.1.0".into(),
        client_build_id: build_id.into(),
        schema_hash,
    };
    let (pending, proof) = build_client_proof(&fixed_ch, &id, build_key).unwrap();
    let proof_payload = encode_control_msg(&proof).unwrap();
    let proof_frame =
        encode_envelope_v2(FLAG_CONTROL_HANDSHAKE, 1, 0, [0u8; 32], &proof_payload).unwrap();
    write_ws_frame(stream, WsOpcode::Binary, &proof_frame, Some([1, 2, 3, 4]))
        .await
        .unwrap();

    // 3. Read ServerHandshakeAck (or v1 desensitized ServerMsg::Error on rejection)
    let ack_ws = read_ws_frame(stream, false).await.unwrap();
    if let Ok((_h2, raw_ack)) = decode_envelope_v2(&ack_ws.payload) {
        let ack: ServerHandshakeAck = decode_control_msg(raw_ack).unwrap();
        let chain = finalize_client_handshake(pending, &ack).unwrap();
        Ok(chain)
    } else {
        let (_h1, err_msg): (_, ServerMsg) = decode_frame(&ack_ws.payload).unwrap();
        Err(err_msg)
    }
}

#[tokio::test]
async fn enforce_cli_full_v2_handshake_keepalive_rekey_and_v1_zero_regression() {
    let build_key = SecretKey32::from_bytes([0x4Bu8; 32]);
    let gw = RunningGateway::start(GatewayConfig {
        shield_mode: ShieldPolicyMode::EnforceCli,
        shield_build_key: Some(build_key.clone()),
        shield_challenge_min_ms: 80,
        shield_challenge_max_ms: 100,
        shield_challenge_timeout_ms: 2_000,
        shield_revoked_build_ids: vec!["build-revoked-000".into()],
        ..Default::default()
    })
    .await
    .unwrap();
    let addr = gw.local_addr;

    // 1. Official v2 CLI completes handshake, registers, answers background keepalive, rotates key & pings
    let mut s = ws_upgrade_raw(addr, "/ws/v2", "").await;
    let mut chain = perform_client_v2_handshake(&mut s, &build_key, "build-live-001", PROTOCOL_SCHEMA_HASH)
        .await
        .expect("valid CLI handshake must succeed");
    assert_eq!(gw.state.shield.v2_handshakes_ok.load(Ordering::Relaxed), 1);

    // Send authenticated Register
    let reg_payload = encode_bincode_payload(&ClientMsg::Register {
        username: "v2_agent_1".into(),
        password: "pw".into(),
    })
    .unwrap();
    let f1 = seal_frame(&chain, FrameDirection::ClientToServer, FLAG_BUSINESS, 1, &reg_payload).unwrap();
    write_ws_frame(&mut s, WsOpcode::Binary, &f1, Some([5, 6, 7, 8])).await.unwrap();

    // Receive LoginOk AND also handle any background keepalive challenge seamlessly!
    let mut got_login = false;
    let mut got_keepalive = false;
    let mut next_seq = 2u64;
    let att_digest = derive_connection_att_digest("build-live-001", &PROTOCOL_SCHEMA_HASH);

    for _ in 0..6 {
        let ws = tokio::time::timeout(Duration::from_secs(2), read_ws_frame(&mut s, false))
            .await
            .unwrap()
            .unwrap();
        let (hdr, raw) = open_frame(&chain, FrameDirection::ServerToClient, 10_000, &ws.payload).unwrap();
        if (hdr.flags & FLAG_CONTROL_KEEPALIVE) != 0 {
            let ch: ShieldKeepaliveChallenge = decode_control_msg(raw).unwrap();
            let mono = 10_000u64;
            let mac = compute_keepalive_proof_mac(
                &chain.current.k_c2s,
                chain.session_binding_id,
                &ch,
                mono,
                &att_digest,
            );
            let proof = ShieldKeepaliveProof {
                pulse_id: ch.pulse_id,
                client_mono_ms: mono,
                attestation_digest: att_digest,
                proof_mac: mac,
            };
            let p_bytes = encode_control_msg(&proof).unwrap();
            let pf = seal_frame(
                &chain,
                FrameDirection::ClientToServer,
                FLAG_CONTROL_KEEPALIVE,
                next_seq,
                &p_bytes,
            )
            .unwrap();
            next_seq += 1;
            write_ws_frame(&mut s, WsOpcode::Binary, &pf, Some([9, 9, 9, 9])).await.unwrap();
            got_keepalive = true;
        } else if (hdr.flags & FLAG_BUSINESS) != 0 {
            let msg: ServerMsg = decode_bincode_payload(raw).unwrap();
            if matches!(msg, ServerMsg::LoginOk { .. }) {
                got_login = true;
            }
        }
        if got_login && got_keepalive {
            break;
        }
    }
    assert!(got_login, "v2 authenticated Register must yield LoginOk");
    assert!(got_keepalive, "server must push silent background keepalive challenge");

    // Rotate key epoch 1 -> 2 over live socket, then send Ping sealed with epoch 2!
    let (chain_e2, notice) =
        advance_key_chain(&chain, csprng_bytes_32().unwrap(), 20_000, DEFAULT_REKEY_GRACE_MS).unwrap();
    let rekey_bytes = encode_control_msg(&notice).unwrap();
    let rf = seal_frame(
        &chain,
        FrameDirection::ClientToServer,
        FLAG_CONTROL_REKEY,
        next_seq,
        &rekey_bytes,
    )
    .unwrap();
    next_seq += 1;
    write_ws_frame(&mut s, WsOpcode::Binary, &rf, Some([2, 3, 4, 5])).await.unwrap();
    chain = chain_e2;

    let ping_bytes = encode_bincode_payload(&ClientMsg::Ping { client_time_ms: 999 }).unwrap();
    let pf_e2 =
        seal_frame(&chain, FrameDirection::ClientToServer, FLAG_BUSINESS, next_seq, &ping_bytes).unwrap();
    write_ws_frame(&mut s, WsOpcode::Binary, &pf_e2, Some([3, 4, 5, 6])).await.unwrap();

    let mut got_pong = false;
    for _ in 0..4 {
        let ws = read_ws_frame(&mut s, false).await.unwrap();
        let (hdr, raw) = open_frame(&chain, FrameDirection::ServerToClient, 20_500, &ws.payload).unwrap();
        if (hdr.flags & FLAG_BUSINESS) != 0
            && matches!(decode_bincode_payload::<ServerMsg>(raw).unwrap(), ServerMsg::Pong { .. }) {
                got_pong = true;
                break;
            }
    }
    assert!(got_pong, "Ping sealed under rotated epoch 2 must return Pong");

    // 2. Replaying old frame `pf_e2` MUST immediately trigger SessionInvalidated & bump replay metric
    write_ws_frame(&mut s, WsOpcode::Binary, &pf_e2, Some([4, 5, 6, 7])).await.unwrap();
    let kick_ws = read_ws_frame(&mut s, false).await.unwrap();
    let (_kh, kraw) = open_frame(&chain, FrameDirection::ServerToClient, 20_600, &kick_ws.payload).unwrap();
    assert!(matches!(
        decode_bincode_payload::<ServerMsg>(kraw).unwrap(),
        ServerMsg::Error { code: GameErrorCode::SessionInvalidated, .. }
    ));
    assert!(gw.state.shield.v2_replay_rejects.load(Ordering::Relaxed) >= 1);

    // 3. Drifted schema hash & revoked build ID rejected at handshake with ClientUpgradeRequired
    let mut bad_schema_s = ws_upgrade_raw(addr, "/ws/v2", "").await;
    let mut drifted = PROTOCOL_SCHEMA_HASH;
    drifted[0] ^= 0xff;
    let err = perform_client_v2_handshake(&mut bad_schema_s, &build_key, "build-live-001", drifted)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        ServerMsg::Error { code: GameErrorCode::ClientUpgradeRequired, .. }
    ));

    let mut rev_s = ws_upgrade_raw(addr, "/ws/v2", "").await;
    let err_rev = perform_client_v2_handshake(&mut rev_s, &build_key, "build-revoked-000", PROTOCOL_SCHEMA_HASH)
        .await
        .unwrap_err();
    assert!(matches!(
        err_rev,
        ServerMsg::Error { code: GameErrorCode::ClientUpgradeRequired, .. }
    ));

    // 4. Browser/Native v1 client on `/ws` works with 100% zero regression under EnforceCli!
    let mut web_v1 = WsBinaryClient::connect(addr).await.unwrap();
    web_v1.send_msg(&ClientMsg::Ping { client_time_ms: 123 }).await.unwrap();
    assert!(matches!(web_v1.recv_msg().await.unwrap(), ServerMsg::Pong { .. }));
    web_v1.close().await;

    gw.shutdown();
}

#[tokio::test]
async fn opaque_async_channel_handles_business_idle_keepalive_and_desensitized_errors() {
    let build_key = SecretKey32::from_bytes([0x6Du8; 32]);
    let gw = RunningGateway::start(GatewayConfig {
        shield_mode: ShieldPolicyMode::EnforceCli,
        shield_build_key: Some(build_key.clone()),
        shield_challenge_min_ms: 50,
        shield_challenge_max_ms: 70,
        shield_challenge_timeout_ms: 250,
        shield_revoked_build_ids: vec!["build-revoked-999".into()],
        ..Default::default()
    })
    .await
    .unwrap();
    let url = format!("ws://{}/ws/v2", gw.local_addr);

    let good_id = ClientIdentityConfig {
        client_kind: ShieldClientKind::AgentCli,
        client_semver: "0.1.0".into(),
        client_build_id: "build-opaque-001".into(),
        schema_hash: PROTOCOL_SCHEMA_HASH,
    };

    // 1. Connect transparently via OpaqueAsyncChannel & register
    let ch = OpaqueAsyncChannel::connect(&url, None, &good_id, &build_key, Duration::from_secs(3))
        .await
        .expect("opaque channel handshake must succeed");

    let reg = encode_bincode_payload(&ClientMsg::Register {
        username: "opaque_agent_1".into(),
        password: "pw".into(),
    })
    .unwrap();
    ch.send_business(&reg, None).await.unwrap();
    let raw_login = tokio::time::timeout(Duration::from_secs(2), ch.recv_business())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        decode_bincode_payload::<ServerMsg>(&raw_login).unwrap(),
        ServerMsg::LoginOk { .. }
    ));

    // 2. Stay completely IDLE for 400ms (past challenge_timeout_ms=250ms & multiple pulses):
    //    background driver inside OpaqueAsyncChannel MUST answer keepalives silently with 0 kicks!
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(gw.state.shield.keepalive_kicks.load(Ordering::Relaxed), 0);

    // 3. Send idempotent Ping after idle survival and verify Pong
    let ping = encode_bincode_payload(&ClientMsg::Ping { client_time_ms: 42 }).unwrap();
    ch.send_business(&ping, Some([0x77u8; 16])).await.unwrap();
    let raw_pong = tokio::time::timeout(Duration::from_secs(2), ch.recv_business())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        decode_bincode_payload::<ServerMsg>(&raw_pong).unwrap(),
        ServerMsg::Pong { .. }
    ));
    ch.close().await.unwrap();

    // 4. Schema drift -> desensitized ClientUpgradeRequired
    let mut drifted_id = good_id.clone();
    drifted_id.schema_hash[0] ^= 0xFF;
    let err_schema = OpaqueAsyncChannel::connect(&url, None, &drifted_id, &build_key, Duration::from_secs(2))
        .await
        .err()
        .unwrap();
    assert_eq!(err_schema, OpaqueChannelError::ClientUpgradeRequired);

    // 5. Revoked build ID -> desensitized ClientUpgradeRequired
    let mut revoked_id = good_id.clone();
    revoked_id.client_build_id = "build-revoked-999".into();
    let err_revoked = OpaqueAsyncChannel::connect(&url, None, &revoked_id, &build_key, Duration::from_secs(2))
        .await
        .err()
        .unwrap();
    assert_eq!(err_revoked, OpaqueChannelError::ClientUpgradeRequired);

    // 6. Wrong build key -> desensitized SessionExpired (zero mention of hmac/key/mac)
    let wrong_key = SecretKey32::from_bytes([0x01u8; 32]);
    let err_key = OpaqueAsyncChannel::connect(&url, None, &good_id, &wrong_key, Duration::from_secs(2))
        .await
        .err()
        .unwrap();
    assert_eq!(err_key, OpaqueChannelError::SessionExpired);

    gw.shutdown();
}
