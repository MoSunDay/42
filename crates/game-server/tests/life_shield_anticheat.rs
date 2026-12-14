//! Todo 6.1 verification: cross-repo `PROTOCOL_SCHEMA_HASH` parity + live `/ws/v2` handshake,
//! PVP vigor win-trade/same-source boosting, commission snipe & craft macro detection.

use std::net::SocketAddr;
use std::path::Path;

use game_data::ClassId;
use game_server::net::gateway::anticheat_hooks::{BusinessAnticheatGuard, PreDispatchVerdict};
use game_server::net::rfc6455::{base64_encode, read_ws_frame, write_ws_frame, WsOpcode};
use game_server::net::{GatewayConfig, RunningGateway};
use shared_proto::{
    decode_bincode_payload, decode_frame, encode_bincode_payload, ClientMsg, GameErrorCode, LifeCommand,
    format_schema_fingerprint, LifeServerEvent, ServerMsg, PROTOCOL_SCHEMA_HASH,
    PROTOCOL_SCHEMA_SHORT_ID,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use xian_shield_client::{build_client_proof, finalize_client_handshake, ClientIdentityConfig};
use xian_shield_server::{RiskAction, RuleCode};
use xian_shield_wire::{
    decode_control_msg, decode_envelope_v2, encode_control_msg, encode_envelope_v2, open_frame,
    seal_frame, FrameDirection, SecretKey32, ServerHandshakeAck, ServerHelloChallenge,
    SessionKeyChain, ShieldClientKind, ShieldPolicyMode, FLAG_BUSINESS, FLAG_CONTROL_HANDSHAKE,
};

async fn ws_upgrade(addr: SocketAddr) -> TcpStream {
    let mut stream = TcpStream::connect(addr).await.expect("connect");
    let _ = stream.set_nodelay(true);
    let nonce = base64_encode(&[3, 1, 4, 1, 5, 9, 2, 6, 5, 3, 5, 8, 9, 7, 9, 3]);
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
        client_build_id: "build-life-61".into(),
        schema_hash,
    };
    let (pending, proof) = build_client_proof(&ch, &id, key).unwrap();
    let pf = encode_envelope_v2(
        FLAG_CONTROL_HANDSHAKE, 1, 0, [0u8; 32], &encode_control_msg(&proof).unwrap(),
    ).unwrap();
    write_ws_frame(stream, WsOpcode::Binary, &pf, Some([9, 8, 7, 6])).await.unwrap();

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
    let frame = seal_frame(chain, FrameDirection::ClientToServer, FLAG_BUSINESS, *seq, &raw).unwrap();
    *seq += 1;
    write_ws_frame(stream, WsOpcode::Binary, &frame, Some([4, 2, 4, 2])).await.unwrap();
}

async fn recv_v2(stream: &mut TcpStream, chain: &SessionKeyChain) -> ServerMsg {
    let ws = read_ws_frame(stream, false).await.unwrap();
    let (_hdr, payload) = open_frame(chain, FrameDirection::ServerToClient, 0, &ws.payload).unwrap();
    decode_bincode_payload(payload).unwrap()
}

#[tokio::test]
async fn xian_shield_schema_fingerprint_parity_and_live_v2_life_handshake() {
    let fixture = Path::new("/root/xian-shield/crates/xian-shield-wire/tests/fixtures/protocol_contract_snapshot.json");
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(fixture).expect("read shield snapshot")).unwrap();
    assert_eq!(json["schema_fingerprint"].as_str(), Some(format_schema_fingerprint(&PROTOCOL_SCHEMA_HASH).as_str()));
    assert_eq!(json["schema_short_id"].as_str(), Some(PROTOCOL_SCHEMA_SHORT_ID));

    let build_key = SecretKey32::from_bytes([0x61u8; 32]);
    let cfg = GatewayConfig {
        shield_mode: ShieldPolicyMode::EnforceAll,
        shield_build_key: Some(build_key.clone()),
        ..GatewayConfig::default()
    };
    let gw = RunningGateway::start(cfg).await.expect("start gateway");

    // Drifted schema hash rejected
    let mut drifted = PROTOCOL_SCHEMA_HASH;
    drifted[0] ^= 0xFF;
    let mut bad_stream = ws_upgrade(gw.local_addr).await;
    let err = try_v2_handshake(&mut bad_stream, &build_key, drifted).await.unwrap_err();
    assert!(matches!(*err, ServerMsg::Error { code: GameErrorCode::ClientUpgradeRequired, .. }));

    // Canonical hash accepted and serves LifeCommand::QueryProfile
    let mut ok = ws_upgrade(gw.local_addr).await;
    let chain = try_v2_handshake(&mut ok, &build_key, PROTOCOL_SCHEMA_HASH).await.unwrap();
    let mut seq = 2u64;
    send_v2(&mut ok, &chain, &mut seq, &ClientMsg::Login { username: "shield_life_user".into(), password: "pass_ok_123".into() }).await;
    assert!(matches!(recv_v2(&mut ok, &chain).await, ServerMsg::LoginOk { .. }));
    send_v2(&mut ok, &chain, &mut seq, &ClientMsg::CreateChar { name: "御盾宗师".into(), class_id: ClassId::Tianjian }).await;
    assert!(matches!(recv_v2(&mut ok, &chain).await, ServerMsg::CharSnapshot(_)));
    send_v2(&mut ok, &chain, &mut seq, &ClientMsg::Life(LifeCommand::QueryProfile)).await;
    match recv_v2(&mut ok, &chain).await {
        ServerMsg::Life(LifeServerEvent::ProfileSnapshot(p)) => {
            assert_eq!(p.current_vigor, 120);
            assert_eq!(p.max_vigor, 1000);
        }
        other => panic!("expected ProfileSnapshot, got {other:?}"),
    }
    gw.shutdown();
}

#[test]
fn pvp_vigor_win_trade_and_same_source_alt_boosting_escalates_and_audits() {
    let guard = BusinessAnticheatGuard::new();
    guard.bind_account_source(101, [0xAAu8; 16]);
    guard.bind_account_source(102, [0xAAu8; 16]);
    guard.bind_account_source(201, [0xBBu8; 16]);

    // Benign PVP win -> 0 findings
    let clean = guard.record_life_vigor_win_trade_pair(
        101, 1001, Some(201), Some(2001), 9001, 1, false, 10_000,
        ShieldPolicyMode::EnforceAll, ShieldClientKind::AgentCli,
    );
    assert_eq!(clean.effective_action, RiskAction::Allow);
    assert!(clean.audit_records.is_empty());

    // 1-turn quick-retreat boosting against same-source alt -> LifeVigorWinTrade + SameSourceTradeCollusion -> Kick
    let boosted = guard.record_life_vigor_win_trade_pair(
        101, 1001, Some(102), Some(1002), 9002, 2, true, 12_000,
        ShieldPolicyMode::EnforceAll, ShieldClientKind::AgentCli,
    );
    assert!(boosted.enforced);
    assert!(matches!(boosted.effective_action, RiskAction::KickSession | RiskAction::SuspendAccount));
    assert!(boosted.audit_records.iter().any(|r| r.rule == RuleCode::LifeVigorWinTrade));
    assert!(boosted.audit_records.iter().any(|r| r.rule == RuleCode::SameSourceTradeCollusion));

    // Repeated 24h same-opponent wins (distinct IP) -> LifeVigorWinTrade throttle
    let repeat_farm = guard.record_life_vigor_win_trade_pair(
        201, 2001, Some(301), Some(3001), 9003, 5, false, 15_000,
        ShieldPolicyMode::EnforceAll, ShieldClientKind::WebWasm,
    );
    assert!(repeat_farm.enforced);
    assert!(matches!(repeat_farm.effective_action, RiskAction::DelayThrottle { .. } | RiskAction::SilentRechallenge));
    assert!(repeat_farm.audit_records.iter().any(|r| r.rule == RuleCode::LifeVigorWinTrade));
}

#[test]
fn commission_script_snipe_and_multi_account_sync_snipe_are_blocked_without_false_positives() {
    let guard = BusinessAnticheatGuard::new();

    // Human-paced accepts (>= 1500ms apart) -> 0 false positives
    for i in 0..4u64 {
        let v = guard.check_pre_dispatch(
            501, Some(5001), [0x11u8; 16],
            &ClientMsg::Life(LifeCommand::AcceptCommission { commission_id: 100 + i }),
            false, false, 100_000 + i * 1_500, ShieldPolicyMode::EnforceAll, ShieldClientKind::WebWasm,
        );
        assert_eq!(v, PreDispatchVerdict::Allow);
    }
    assert_eq!(guard.total_audit_events(), 0);

    // 10ms script sniper -> RateLimited + LifeCommissionSnipe audit
    let _ = guard.check_pre_dispatch(
        601, Some(6001), [0x99u8; 16],
        &ClientMsg::Life(LifeCommand::AcceptCommission { commission_id: 201 }),
        false, false, 200_000, ShieldPolicyMode::EnforceAll, ShieldClientKind::AgentCli,
    );
    let snipe = guard.check_pre_dispatch(
        601, Some(6001), [0x99u8; 16],
        &ClientMsg::Life(LifeCommand::AcceptCommission { commission_id: 202 }),
        false, false, 200_010, ShieldPolicyMode::EnforceAll, ShieldClientKind::AgentCli,
    );
    assert_eq!(snipe, PreDispatchVerdict::Reject(GameErrorCode::RateLimited));
    assert!(guard.recent_audit_events(10).iter().any(|e| e.rule == RuleCode::LifeCommissionSnipe));

    // 3 same-source accounts sync-sniping same commission within 20ms -> MultiAccountSyncSnipe
    for (idx, acc) in [701u64, 702, 703].into_iter().enumerate() {
        let _ = guard.check_pre_dispatch(
            acc, Some(acc * 10), [0x77u8; 16],
            &ClientMsg::Life(LifeCommand::AcceptCommission { commission_id: 999 }),
            false, false, 300_000 + (idx as u64) * 10, ShieldPolicyMode::EnforceAll, ShieldClientKind::AgentCli,
        );
    }
    assert!(guard.recent_audit_events(10).iter().any(|e| e.rule == RuleCode::MultiAccountSyncSnipe));
}

#[test]
fn life_craft_macro_low_entropy_and_burst_detection_keeps_human_crafting_clean() {
    let guard = BusinessAnticheatGuard::new();
    let craft = ClientMsg::Life(LifeCommand::ExecuteBrewMedicine {
        recipe_id: "recipe_brew_heal_jiuzhuan".into(),
    });

    // Human crafting cadence (390..710ms natural spread) -> 0 false positives
    let mut ts = 10_000u64;
    for dt in [0u64, 420, 680, 390, 540, 710, 460, 590, 480, 630] {
        ts += dt;
        let v = guard.check_pre_dispatch(
            801, Some(8001), [0x22u8; 16], &craft, false, false, ts,
            ShieldPolicyMode::EnforceAll, ShieldClientKind::WebWasm,
        );
        assert_eq!(v, PreDispatchVerdict::Allow);
    }
    assert_eq!(guard.total_audit_events(), 0);

    // Fixed-interval low-entropy crafting macro (250ms ± 2ms) -> LifeCraftBotCadence
    let mut bot_ts = 50_000u64;
    for dt in [0u64, 250, 251, 249, 250, 252, 250, 249, 251] {
        bot_ts += dt;
        let _ = guard.check_pre_dispatch(
            901, Some(9001), [0x88u8; 16], &craft, false, false, bot_ts,
            ShieldPolicyMode::EnforceAll, ShieldClientKind::AgentCli,
        );
    }
    assert!(guard
        .recent_audit_events(10)
        .iter()
        .any(|e| e.rule == RuleCode::LifeCraftBotCadence && e.detail.contains("low_entropy")));

    // Sub-120ms burst crafting -> immediate RateLimited
    let _ = guard.check_pre_dispatch(
        902, Some(9002), [0x88u8; 16], &craft, false, false, 80_000,
        ShieldPolicyMode::EnforceAll, ShieldClientKind::AgentCli,
    );
    let burst = guard.check_pre_dispatch(
        902, Some(9002), [0x88u8; 16], &craft, false, false, 80_040,
        ShieldPolicyMode::EnforceAll, ShieldClientKind::AgentCli,
    );
    assert_eq!(burst, PreDispatchVerdict::Reject(GameErrorCode::RateLimited));
}
