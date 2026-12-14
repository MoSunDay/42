//! Todo #21 verification: cross-repo `protocol_contract_snapshot.json` parity + live `/ws/v2`
//! XianTier handshake, `anticheat_classify` star-dimension tagging, under-geared high-star
//! speed-clear anomaly detection + `audit_logs` (`action_type = 'challenge_star_anomaly'`),
//! and blind millisecond `StartChallenge` burst protection with zero false positives.

use std::net::SocketAddr;
use std::path::Path;

use game_data::{ChallengeStar, ClassId, DialogueChallengeKind};
use game_server::db::Database;
use game_server::net::gateway::anticheat_classify::{
    classify_challenge_tier_action, classify_contention_target, classify_msg_domain,
    ChallengeTierAnticheatTag,
};
use game_server::net::gateway::anticheat_hooks::{BusinessAnticheatGuard, PreDispatchVerdict};
use game_server::net::rfc6455::{base64_encode, read_ws_frame, write_ws_frame, WsOpcode};
use game_server::net::{GatewayConfig, RunningGateway};
use shared_proto::{
    decode_bincode_payload, decode_frame, encode_bincode_payload, format_schema_fingerprint,
    ChallengeTierCommand, ChallengeTierServerEvent, ClientMsg, ServerMsg, PROTOCOL_SCHEMA_HASH,
    PROTOCOL_SCHEMA_SHORT_ID,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use xian_shield_client::{build_client_proof, finalize_client_handshake, ClientIdentityConfig};
use xian_shield_server::{ActionDomain, RuleCode};
use xian_shield_wire::{
    decode_control_msg, decode_envelope_v2, encode_control_msg, encode_envelope_v2, open_frame,
    seal_frame, FrameDirection, SecretKey32, ServerHandshakeAck, ServerHelloChallenge,
    SessionKeyChain, ShieldClientKind, ShieldPolicyMode, FLAG_BUSINESS, FLAG_CONTROL_HANDSHAKE,
};

async fn ws_upgrade_v2(addr: SocketAddr) -> TcpStream {
    let mut stream = TcpStream::connect(addr).await.expect("connect");
    let _ = stream.set_nodelay(true);
    let nonce = base64_encode(&[7, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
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

async fn v2_handshake(stream: &mut TcpStream, key: &SecretKey32) -> SessionKeyChain {
    let ch_ws = read_ws_frame(stream, false).await.unwrap();
    let (_, raw_ch) = decode_envelope_v2(&ch_ws.payload).unwrap();
    let ch: ServerHelloChallenge = decode_control_msg(raw_ch).unwrap();
    assert_eq!(ch.schema_hash, PROTOCOL_SCHEMA_HASH);
    let id = ClientIdentityConfig {
        client_kind: ShieldClientKind::AgentCli,
        client_semver: "0.1.0".into(),
        client_build_id: "build-xiantier-21".into(),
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
    write_ws_frame(stream, WsOpcode::Binary, &pf, Some([1, 2, 3, 4]))
        .await
        .unwrap();
    let ack_ws = read_ws_frame(stream, false).await.unwrap();
    let (_hdr, payload) = decode_envelope_v2(&ack_ws.payload).unwrap_or_else(|_| {
        let (_, msg): (_, ServerMsg) = decode_frame(&ack_ws.payload).unwrap();
        panic!("v2 handshake failed with {msg:?}");
    });
    let ack: ServerHandshakeAck = decode_control_msg(payload).unwrap();
    finalize_client_handshake(pending, &ack).expect("finalize v2 handshake")
}

async fn send_v2(stream: &mut TcpStream, chain: &SessionKeyChain, seq: &mut u64, msg: &ClientMsg) {
    let raw = encode_bincode_payload(msg).unwrap();
    let frame = seal_frame(chain, FrameDirection::ClientToServer, FLAG_BUSINESS, *seq, &raw).unwrap();
    *seq += 1;
    write_ws_frame(stream, WsOpcode::Binary, &frame, Some([4, 2, 4, 2]))
        .await
        .unwrap();
}

async fn recv_v2(stream: &mut TcpStream, chain: &SessionKeyChain) -> ServerMsg {
    let ws = read_ws_frame(stream, false).await.unwrap();
    let (_hdr, payload) = open_frame(chain, FrameDirection::ServerToClient, 0, &ws.payload).unwrap();
    decode_bincode_payload(payload).unwrap()
}

#[test]
fn anticheat_classifier_tags_challenge_dialogue_and_star_dimensions() {
    let open = ClientMsg::ChallengeTier(ChallengeTierCommand::OpenDialogue {
        kind: DialogueChallengeKind::StarMansion,
        map_id: "M05".into(),
        spawn_id: Some(12),
        floor: None,
    });
    assert_eq!(classify_msg_domain(&open), ActionDomain::Query);
    assert_eq!(classify_contention_target(&open), None);
    assert_eq!(
        classify_challenge_tier_action(&open),
        Some(ChallengeTierAnticheatTag::OpenChallengeDialogue {
            kind: DialogueChallengeKind::StarMansion,
            map_id: "M05".into(),
        })
    );

    let start_star = ClientMsg::ChallengeTier(ChallengeTierCommand::StartChallenge {
        kind: DialogueChallengeKind::StarMansion,
        star: Some(ChallengeStar::Star7JiaPlus),
        map_id: "M05".into(),
        spawn_id: Some(12),
        floor: None,
        interactive: true,
    });
    assert_eq!(classify_msg_domain(&start_star), ActionDomain::Combat);
    assert_eq!(
        classify_contention_target(&start_star).as_deref(),
        Some("star:M05:12")
    );
    assert_eq!(
        classify_challenge_tier_action(&start_star),
        Some(ChallengeTierAnticheatTag::StartChallenge {
            kind: DialogueChallengeKind::StarMansion,
            star: Some(ChallengeStar::Star7JiaPlus),
            map_id: "M05".into(),
            interactive: true,
        })
    );

    let start_hex = ClientMsg::ChallengeTier(ChallengeTierCommand::StartChallenge {
        kind: DialogueChallengeKind::HexagramTrial,
        star: Some(ChallengeStar::Star6Jia),
        map_id: "M06".into(),
        spawn_id: Some(7),
        floor: None,
        interactive: false,
    });
    assert_eq!(
        classify_contention_target(&start_hex).as_deref(),
        Some("hex:M06:7")
    );
}

#[test]
fn undergeared_high_star_speed_clear_and_blind_burst_audit_and_score_with_zero_false_positives() {
    let db = Database::open_in_memory().expect("in-memory db");
    let guard = BusinessAnticheatGuard::new();
    let ip = [0xAB; 16];

    // 1. Legitimate matched-gear fast clears (`6★` vs `6★`, `7★` vs `7★`, or `1★` vs `1★`) -> ZERO false positives
    assert!(guard
        .check_challenge_star_clear_anomaly(
            Some(&db),
            10,
            100,
            DialogueChallengeKind::StarMansion,
            ChallengeStar::Star7JiaPlus,
            ChallengeStar::Star7JiaPlus,
            2,
            1_000_000,
            ShieldPolicyMode::EnforceAll,
            ShieldClientKind::WebWasm,
        )
        .is_none());
    assert!(guard
        .check_challenge_star_clear_anomaly(
            Some(&db),
            10,
            100,
            DialogueChallengeKind::DaoSparring,
            ChallengeStar::Star5Yi,
            ChallengeStar::Star1WuMinus,
            1,
            1_001_000,
            ShieldPolicyMode::EnforceAll,
            ShieldClientKind::WebWasm,
        )
        .is_none());
    assert_eq!(guard.account_risk_points(10), 0);

    // 2. Naked/Wu (`1★`) player speed-clearing `7★ 甲+` in 2 turns (`tier_gap = 6 >= 3`) -> flagged + audited!
    let dec = guard
        .check_challenge_star_clear_anomaly(
            Some(&db),
            20,
            200,
            DialogueChallengeKind::StarMansion,
            ChallengeStar::Star7JiaPlus,
            ChallengeStar::Star1WuMinus,
            2,
            2_000_000,
            ShieldPolicyMode::EnforceAll,
            ShieldClientKind::WebWasm,
        )
        .expect("under-geared 7★ speed-clear must trigger anomaly");
    assert!(dec.enforced);
    assert!(guard.account_risk_points(20) >= 55);
    assert!(guard
        .recent_audit_events(8)
        .iter()
        .any(|e| e.account_id == 20 && e.rule == RuleCode::ChallengeStarUndergearedSpeedClear));

    let audit_rows: Vec<(String, i64, String)> = db
        .with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT action_type, actor_char_id, detail_json FROM audit_logs WHERE action_type = 'challenge_star_anomaly'")
                .unwrap();
            let rows = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            Ok(rows)
        })
        .unwrap();
    assert_eq!(audit_rows.len(), 1);
    assert_eq!(audit_rows[0].1, 200);
    assert!(audit_rows[0].2.contains("ChallengeStarUndergearedSpeedClear"));
    assert!(audit_rows[0].2.contains("\"tier_gap\":6"));

    // 3. Dialogue-first human flow (`OpenDialogue` -> `StartChallenge`) -> ZERO blind-burst findings
    let open = ClientMsg::ChallengeTier(ChallengeTierCommand::OpenDialogue {
        kind: DialogueChallengeKind::NineHeavensTower,
        map_id: "M01".into(),
        spawn_id: None,
        floor: Some(1),
    });
    let start = ClientMsg::ChallengeTier(ChallengeTierCommand::StartChallenge {
        kind: DialogueChallengeKind::NineHeavensTower,
        star: Some(ChallengeStar::Star6Jia),
        map_id: "M01".into(),
        spawn_id: None,
        floor: Some(1),
        interactive: false,
    });
    assert_eq!(
        guard.check_pre_dispatch(
            30, Some(300), ip, &open, false, false, 3_000_000, ShieldPolicyMode::EnforceAll, ShieldClientKind::WebWasm
        ),
        PreDispatchVerdict::Allow
    );
    for i in 0..3u64 {
        assert_eq!(
            guard.check_pre_dispatch(
                30, Some(300), ip, &start, false, false, 3_000_100 + i * 250, ShieldPolicyMode::EnforceAll, ShieldClientKind::WebWasm
            ),
            PreDispatchVerdict::Allow
        );
    }
    assert_eq!(guard.account_risk_points(30), 0);

    // 4. Millisecond blind `StartChallenge` burst skipping `OpenDialogue` -> triggers `ChallengeStarBlindLaunchBurst`!
    for i in 0..3u64 {
        let _ = guard.check_pre_dispatch(
            40,
            Some(400),
            ip,
            &start,
            false,
            false,
            4_000_000 + i * 120,
            ShieldPolicyMode::EnforceAll,
            ShieldClientKind::WebWasm,
        );
    }
    assert!(
        guard.account_risk_points(40) >= 40,
        "blind millisecond burst must accumulate risk score, got {}",
        guard.account_risk_points(40)
    );
    assert!(guard
        .recent_audit_events(16)
        .iter()
        .any(|e| e.account_id == 40 && e.rule == RuleCode::ChallengeStarBlindLaunchBurst));
}

#[tokio::test]
async fn cross_repo_protocol_snapshot_parity_and_live_v2_xiantier_handshake() {
    // 1. Verify `/root/42` and `/root/xian-shield` golden protocol snapshots match compiled schema hash 100%
    let p_42 = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../shared-proto/tests/fixtures/protocol_contract_snapshot.json");
    let p_shield = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../xian-shield/crates/xian-shield-wire/tests/fixtures/protocol_contract_snapshot.json");
    let raw_42 = std::fs::read_to_string(&p_42).expect("read 42 protocol snapshot");
    let raw_shield = std::fs::read_to_string(&p_shield).expect("read xian-shield protocol snapshot");
    assert_eq!(raw_42, raw_shield, "42 and xian-shield protocol_contract_snapshot.json drifted!");
    let v: serde_json::Value = serde_json::from_str(&raw_42).unwrap();
    assert_eq!(
        v["schema_fingerprint"].as_str(),
        Some(format_schema_fingerprint(&PROTOCOL_SCHEMA_HASH).as_str())
    );
    assert_eq!(v["schema_short_id"].as_str(), Some(PROTOCOL_SCHEMA_SHORT_ID));

    // 2. Live `/ws/v2` encrypted handshake executing `ChallengeTier(OpenDialogue)` + `QueryStarRecords`
    let key = SecretKey32::from_bytes([0x42; 32]);
    let cfg = GatewayConfig {
        shield_mode: ShieldPolicyMode::EnforceAll,
        shield_build_key: Some(key.clone()),
        ..GatewayConfig::default()
    };
    let gw = RunningGateway::start(cfg).await.expect("start gateway");
    let mut stream = ws_upgrade_v2(gw.local_addr).await;
    let chain = v2_handshake(&mut stream, &key).await;
    let mut seq = 1u64;

    send_v2(
        &mut stream,
        &chain,
        &mut seq,
        &ClientMsg::Register {
            username: "shield_star_u1".into(),
            password: "pw".into(),
        },
    )
    .await;
    let _ = recv_v2(&mut stream, &chain).await;

    send_v2(
        &mut stream,
        &chain,
        &mut seq,
        &ClientMsg::CreateChar {
            name: "风控校验使".into(),
            class_id: ClassId::Tianjian,
        },
    )
    .await;
    loop {
        if matches!(recv_v2(&mut stream, &chain).await, ServerMsg::CharSnapshot(_)) {
            break;
        }
    }

    send_v2(
        &mut stream,
        &chain,
        &mut seq,
        &ClientMsg::ChallengeTier(ChallengeTierCommand::OpenDialogue {
            kind: DialogueChallengeKind::DaoSparring,
            map_id: "M01".into(),
            spawn_id: None,
            floor: None,
        }),
    )
    .await;
    loop {
        match recv_v2(&mut stream, &chain).await {
            ServerMsg::ChallengeTier(ChallengeTierServerEvent::DialogueOffer(offer)) => {
                assert_eq!(offer.options.len(), 7);
                break;
            }
            ServerMsg::AoiSync { .. } => continue,
            other => panic!("unexpected v2 reply to OpenDialogue: {other:?}"),
        }
    }
}
