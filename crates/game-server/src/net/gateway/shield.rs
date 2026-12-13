//! Gateway-side `xian-shield-server` runtime: v2 Challenge-Response handshake,
//! schema fingerprint gate, per-frame HMAC/replay verification, and silent keepalive state.

use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use shared_proto::{encode_frame, GameErrorCode, ServerMsg, PROTOCOL_SCHEMA_HASH};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use xian_shield_server::{
    check_keepalive_timeout, compute_next_jitter_ms, issue_keepalive_challenge,
    issue_server_challenge, verify_client_proof_and_establish, verify_keepalive_proof,
    KeepaliveMonitorConfig, KeepaliveMonitorState, KeepaliveVerdict, RiskAction,
    ServerHandshakePolicy,
};
use xian_shield_wire::{
    csprng_bytes_32, decode_control_msg, decode_envelope_v2, encode_control_msg,
    encode_envelope_v2, open_authenticated_frame, sha256_multi, ClientHandshakeProof,
    FrameDirection, ReplayMode, ReplayWindowState, SecretKey32, SessionKeyChain,
    ShieldClientKind, ShieldKeepaliveProof, ShieldPolicyMode, ShieldWireError,
    FLAG_CONTROL_HANDSHAKE,
};

use crate::net::rfc6455::{read_ws_frame, write_ws_frame, WsError, WsOpcode};

pub fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn mode_to_u8(m: ShieldPolicyMode) -> u8 {
    match m {
        ShieldPolicyMode::Off => 0,
        ShieldPolicyMode::AuditOnly => 1,
        ShieldPolicyMode::EnforceCli => 2,
        ShieldPolicyMode::EnforceAll => 3,
    }
}

fn u8_to_mode(v: u8) -> ShieldPolicyMode {
    match v {
        0 => ShieldPolicyMode::Off,
        1 => ShieldPolicyMode::AuditOnly,
        2 => ShieldPolicyMode::EnforceCli,
        _ => ShieldPolicyMode::EnforceAll,
    }
}

/// Runtime metrics & policy shared across all gateway connections.
pub struct ShieldGatewayRuntime {
    mode_code: AtomicU8,
    pub build_key: Option<SecretKey32>,
    pub handshake_policy: ServerHandshakePolicy,
    pub keepalive_cfg: KeepaliveMonitorConfig,
    pub revoked_build_ids: Vec<String>,
    next_challenge_id: AtomicU64,
    next_binding_id: AtomicU64,
    pub v2_handshakes_ok: AtomicU64,
    pub v2_handshakes_rejected: AtomicU64,
    pub v2_mac_rejects: AtomicU64,
    pub v2_replay_rejects: AtomicU64,
    pub keepalive_kicks: AtomicU64,
    pub v1_connections: AtomicU64,
}

impl ShieldGatewayRuntime {
    pub fn current_mode(&self) -> ShieldPolicyMode {
        u8_to_mode(self.mode_code.load(Ordering::Relaxed))
    }

    pub fn set_mode(&self, mode: ShieldPolicyMode) {
        self.mode_code.store(mode_to_u8(mode), Ordering::Relaxed);
    }

    pub fn new(
        mode: ShieldPolicyMode,
        build_key: Option<SecretKey32>,
        challenge_min_ms: u64,
        challenge_max_ms: u64,
        challenge_timeout_ms: u64,
        revoked_build_ids: Vec<String>,
    ) -> Self {
        let mut keepalive_cfg = KeepaliveMonitorConfig::default();
        keepalive_cfg.jitter_min_ms = challenge_min_ms.max(50);
        keepalive_cfg.jitter_max_ms = challenge_max_ms.max(keepalive_cfg.jitter_min_ms);
        keepalive_cfg.challenge_timeout_ms = challenge_timeout_ms.max(50);
        keepalive_cfg.min_drift_sample_ms =
            keepalive_cfg.min_drift_sample_ms.min(keepalive_cfg.jitter_min_ms);

        Self {
            mode_code: AtomicU8::new(mode_to_u8(mode)),
            build_key,
            handshake_policy: ServerHandshakePolicy::default_for_schema(PROTOCOL_SCHEMA_HASH),
            keepalive_cfg,
            revoked_build_ids,
            next_challenge_id: AtomicU64::new(1),
            next_binding_id: AtomicU64::new(1),
            v2_handshakes_ok: AtomicU64::new(0),
            v2_handshakes_rejected: AtomicU64::new(0),
            v2_mac_rejects: AtomicU64::new(0),
            v2_replay_rejects: AtomicU64::new(0),
            keepalive_kicks: AtomicU64::new(0),
            v1_connections: AtomicU64::new(0),
        }
    }

    pub fn next_jitter_duration(&self) -> Duration {
        let rand = csprng_bytes_32().unwrap_or([0x42u8; 32]);
        let ms = compute_next_jitter_ms(
            &rand,
            self.keepalive_cfg.jitter_min_ms,
            self.keepalive_cfg.jitter_max_ms,
        );
        Duration::from_millis(ms)
    }
}

/// Active authenticated v2 connection state kept strictly inside `ws_session`.
pub struct ShieldV2State {
    pub chain: SessionKeyChain,
    pub replay: ReplayWindowState,
    pub keepalive: KeepaliveMonitorState,
    pub next_pulse_id: u64,
    pub expected_att_digest: [u8; 32],
    pub client_kind: ShieldClientKind,
    pub client_build_id: String,
}

impl ShieldV2State {
    pub fn open_inbound<'a>(
        &mut self,
        raw_ws_payload: &'a [u8],
        now_ms: u64,
        runtime: &ShieldGatewayRuntime,
    ) -> Result<(u16, &'a [u8]), ShieldWireError> {
        match open_authenticated_frame(
            &self.chain,
            FrameDirection::ClientToServer,
            now_ms,
            self.replay,
            raw_ws_payload,
        ) {
            Ok((hdr, payload, next_replay)) => {
                self.replay = next_replay;
                Ok((hdr.flags, payload))
            }
            Err(e) => {
                match e {
                    ShieldWireError::ReplayDetected => {
                        runtime.v2_replay_rejects.fetch_add(1, Ordering::Relaxed);
                    }
                    _ => {
                        runtime.v2_mac_rejects.fetch_add(1, Ordering::Relaxed);
                    }
                }
                Err(e)
            }
        }
    }

    pub fn issue_next_keepalive(
        &mut self,
        now_ms: u64,
        runtime: &ShieldGatewayRuntime,
    ) -> Result<Vec<u8>, ShieldWireError> {
        let pulse = self.next_pulse_id;
        self.next_pulse_id = self.next_pulse_id.saturating_add(1);
        let (next_ka, challenge) =
            issue_keepalive_challenge(self.keepalive.clone(), pulse, now_ms, &runtime.keepalive_cfg)?;
        self.keepalive = next_ka;
        encode_control_msg(&challenge)
    }

    pub fn check_keepalive_deadline(
        &mut self,
        now_ms: u64,
        runtime: &ShieldGatewayRuntime,
    ) -> Option<RiskAction> {
        let (next_ka, verdict) =
            check_keepalive_timeout(self.keepalive.clone(), now_ms, &runtime.keepalive_cfg);
        self.keepalive = next_ka;
        match verdict {
            Some(KeepaliveVerdict::Anomaly { action, .. }) => {
                if matches!(action, RiskAction::KickSession | RiskAction::SuspendAccount) {
                    runtime.keepalive_kicks.fetch_add(1, Ordering::Relaxed);
                }
                Some(action)
            }
            _ => None,
        }
    }

    pub fn handle_keepalive_proof(
        &mut self,
        raw_payload: &[u8],
        now_ms: u64,
        runtime: &ShieldGatewayRuntime,
    ) -> RiskAction {
        let Ok(proof) = decode_control_msg::<ShieldKeepaliveProof>(raw_payload) else {
            runtime.keepalive_kicks.fetch_add(1, Ordering::Relaxed);
            return RiskAction::KickSession;
        };
        let (next_ka, verdict) = verify_keepalive_proof(
            self.keepalive.clone(),
            &self.chain,
            &self.expected_att_digest,
            &proof,
            now_ms,
            &runtime.keepalive_cfg,
        );
        self.keepalive = next_ka;
        match verdict {
            KeepaliveVerdict::Healthy { .. } => RiskAction::Allow,
            KeepaliveVerdict::Anomaly { action, .. } => {
                if matches!(action, RiskAction::KickSession | RiskAction::SuspendAccount) {
                    runtime.keepalive_kicks.fetch_add(1, Ordering::Relaxed);
                }
                action
            }
        }
    }
}

/// Derive the connection-scoped expected attestation digest bound to `client_build_id`.
pub fn derive_connection_att_digest(client_build_id: &str, schema_hash: &[u8; 32]) -> [u8; 32] {
    sha256_multi(&[b"xian_conn_att_v1:", client_build_id.as_bytes(), schema_hash])
}

/// Send a desensitized rejection error frame and close the WebSocket cleanly.
async fn reject_handshake<T>(
    wr: &mut OwnedWriteHalf,
    code: GameErrorCode,
    msg: &str,
) -> Result<T, WsError> {
    if let Ok(frame) = encode_frame(
        1,
        &ServerMsg::Error {
            code,
            message: msg.to_string(),
        },
    ) {
        let _ = write_ws_frame(wr, WsOpcode::Binary, &frame, None).await;
    }
    let _ = write_ws_frame(wr, WsOpcode::Close, &[], None).await;
    Err(WsError::Protocol("shield handshake rejected".into()))
}

/// Execute the server side of the Wire Frame v2 Challenge-Response handshake before any business msg.
pub async fn run_server_v2_handshake(
    rd: &mut OwnedReadHalf,
    wr: &mut OwnedWriteHalf,
    runtime: &ShieldGatewayRuntime,
    timeout: Duration,
) -> Result<ShieldV2State, WsError> {
    let Some(ref build_key) = runtime.build_key else {
        runtime.v2_handshakes_rejected.fetch_add(1, Ordering::Relaxed);
        return reject_handshake(
            wr,
            GameErrorCode::InternalError,
            "service temporarily unavailable",
        )
        .await;
    };

    let challenge_id = runtime.next_challenge_id.fetch_add(1, Ordering::Relaxed);
    let now = now_unix_ms();
    let (pending, challenge) =
        issue_server_challenge(&runtime.handshake_policy, challenge_id, now)
            .map_err(|_| WsError::Protocol("challenge generation failed".into()))?;
    let challenge_payload = encode_control_msg(&challenge)
        .map_err(|_| WsError::Protocol("challenge encode failed".into()))?;
    let challenge_frame = encode_envelope_v2(
        FLAG_CONTROL_HANDSHAKE,
        1,
        0,
        [0u8; 32],
        &challenge_payload,
    )
    .map_err(|_| WsError::Protocol("challenge envelope failed".into()))?;
    write_ws_frame(wr, WsOpcode::Binary, &challenge_frame, None).await?;

    let ws_frame = match tokio::time::timeout(timeout, read_ws_frame(rd, true)).await {
        Ok(Ok(f)) if f.opcode == WsOpcode::Binary => f,
        _ => {
            runtime.v2_handshakes_rejected.fetch_add(1, Ordering::Relaxed);
            return reject_handshake(wr, GameErrorCode::SessionInvalidated, "session expired")
                .await;
        }
    };

    let (hdr, raw_proof) = match decode_envelope_v2(&ws_frame.payload) {
        Ok(v) if (v.0.flags & FLAG_CONTROL_HANDSHAKE) != 0 => v,
        _ => {
            runtime.v2_handshakes_rejected.fetch_add(1, Ordering::Relaxed);
            return reject_handshake(
                wr,
                GameErrorCode::ClientUpgradeRequired,
                "client upgrade required",
            )
            .await;
        }
    };
    let _ = hdr;

    let proof: ClientHandshakeProof = match decode_control_msg(raw_proof) {
        Ok(p) => p,
        Err(_) => {
            runtime.v2_handshakes_rejected.fetch_add(1, Ordering::Relaxed);
            return reject_handshake(
                wr,
                GameErrorCode::ClientUpgradeRequired,
                "client upgrade required",
            )
            .await;
        }
    };

    if runtime
        .revoked_build_ids
        .iter()
        .any(|rev| rev == &proof.client_build_id)
    {
        runtime.v2_handshakes_rejected.fetch_add(1, Ordering::Relaxed);
        return reject_handshake(
            wr,
            GameErrorCode::ClientUpgradeRequired,
            "client upgrade required",
        )
        .await;
    }

    let binding_id = runtime.next_binding_id.fetch_add(1, Ordering::Relaxed);
    let (chain, ack) = match verify_client_proof_and_establish(
        pending,
        &proof,
        &runtime.handshake_policy,
        build_key,
        binding_id,
        now_unix_ms(),
    ) {
        Ok(res) => res,
        Err(ShieldWireError::SchemaMismatch) => {
            runtime.v2_handshakes_rejected.fetch_add(1, Ordering::Relaxed);
            return reject_handshake(
                wr,
                GameErrorCode::ClientUpgradeRequired,
                "client upgrade required",
            )
            .await;
        }
        Err(_) => {
            runtime.v2_handshakes_rejected.fetch_add(1, Ordering::Relaxed);
            return reject_handshake(wr, GameErrorCode::SessionInvalidated, "session expired")
                .await;
        }
    };

    let ack_payload = encode_control_msg(&ack)
        .map_err(|_| WsError::Protocol("ack encode failed".into()))?;
    let ack_frame =
        encode_envelope_v2(FLAG_CONTROL_HANDSHAKE, 2, 0, [0u8; 32], &ack_payload)
            .map_err(|_| WsError::Protocol("ack envelope failed".into()))?;
    write_ws_frame(wr, WsOpcode::Binary, &ack_frame, None).await?;

    runtime.v2_handshakes_ok.fetch_add(1, Ordering::Relaxed);
    let expected_att_digest =
        derive_connection_att_digest(&proof.client_build_id, &chain.schema_hash);

    Ok(ShieldV2State {
        chain,
        replay: ReplayWindowState::new(ReplayMode::StrictMonotonic),
        keepalive: KeepaliveMonitorState::default(),
        next_pulse_id: 1,
        expected_att_digest,
        client_kind: proof.client_kind,
        client_build_id: proof.client_build_id,
    })
}
