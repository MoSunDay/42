//! Deterministic action `IdempotencyKey` wire envelope & desensitized Server->CLI error mapping.
//!
//! When `FLAG_HAS_IDEMPOTENCY` is set on a Wire Frame v2 packet, the payload begins with a
//! 16-byte big-endian `IdempotencyKey` followed immediately by the canonical bincode `ClientMsg`.

use serde::{Deserialize, Serialize};

use crate::errors::GameErrorCode;
use crate::framing::{ProtoError, MAX_FRAME_PAYLOAD_BYTES};
use crate::handshake::compute_sha256;
use crate::inventory::InventoryAction;
use crate::challenge_tier::ChallengeTierCommand;
use crate::life_skill::LifeCommand;
use crate::guide::GuideClientMsg;
use crate::messages::ClientMsg;

/// Byte length of an action idempotency key prefix on the wire.
pub const IDEMPOTENCY_KEY_LEN: usize = 16;

/// 128-bit deterministic or random idempotency key preventing duplicate charges on retry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct IdempotencyKey(pub [u8; IDEMPOTENCY_KEY_LEN]);

/// Optional per-request tracing and deduplication metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RequestMeta {
    pub request_id: u64,
    pub idempotency_key: Option<IdempotencyKey>,
}

/// High-level desensitized CLI error category aligned with exit codes `1 / 2 / 4`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DesensitizedErrorKind {
    /// Exit code `1`: transient transport / throttling error safe to retry with backoff.
    RetryableTransport,
    /// Exit code `2`: authoritative game business rule rejection (`error.code` preserved).
    BusinessRule,
    /// Exit code `4`: session invalidation or client upgrade required (never leaks internals).
    AuthOrUpgradeRequired,
}

/// Desensitized CLI error view safe to surface directly to an LLM Agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesensitizedCliError {
    pub exit_code: i32,
    pub kind: DesensitizedErrorKind,
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

/// Derive a deterministic 128-bit `IdempotencyKey` from account scope, command tag, and canonical args.
pub fn derive_idempotency_key(
    account_scope: &str,
    cmd_tag: &str,
    nonce_or_args: &[u8],
) -> IdempotencyKey {
    let mut input = Vec::with_capacity(account_scope.len() + cmd_tag.len() + nonce_or_args.len() + 16);
    input.extend_from_slice(b"xian_idem_v1:");
    input.extend_from_slice(account_scope.as_bytes());
    input.push(0);
    input.extend_from_slice(cmd_tag.as_bytes());
    input.push(0);
    input.extend_from_slice(nonce_or_args);
    let digest = compute_sha256(&input);
    let mut key = [0u8; IDEMPOTENCY_KEY_LEN];
    key.copy_from_slice(&digest[..IDEMPOTENCY_KEY_LEN]);
    IdempotencyKey(key)
}

/// Format an `IdempotencyKey` as a 32-character lowercase hex string.
pub fn format_idempotency_key_hex(key: &IdempotencyKey) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(IDEMPOTENCY_KEY_LEN * 2);
    for &b in &key.0 {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Parse a 32-character hex string (optional `0x` prefix or UUID hyphens ignored) into `IdempotencyKey`.
pub fn parse_idempotency_key_hex(raw: &str) -> Result<IdempotencyKey, ProtoError> {
    let cleaned: String = raw
        .trim()
        .strip_prefix("0x")
        .unwrap_or(raw.trim())
        .chars()
        .filter(|&c| c != '-')
        .collect();
    if cleaned.len() != IDEMPOTENCY_KEY_LEN * 2 {
        return Err(ProtoError::Codec(
            "idempotency key must be 32 hex characters (16 bytes)".into(),
        ));
    }
    let bytes = cleaned.as_bytes();
    let mut key = [0u8; IDEMPOTENCY_KEY_LEN];
    for (idx, pair) in bytes.as_chunks::<2>().0.iter().enumerate() {
        let hi = hex_val(pair[0]).ok_or_else(|| ProtoError::Codec("invalid hex in key".into()))?;
        let lo = hex_val(pair[1]).ok_or_else(|| ProtoError::Codec("invalid hex in key".into()))?;
        key[idx] = (hi << 4) | lo;
    }
    Ok(IdempotencyKey(key))
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Prefix a raw bincode payload with a 16-byte `IdempotencyKey` for `FLAG_HAS_IDEMPOTENCY` frames.
pub fn wrap_idempotent_payload(
    key: IdempotencyKey,
    bincode_payload: &[u8],
) -> Result<Vec<u8>, ProtoError> {
    let total = IDEMPOTENCY_KEY_LEN + bincode_payload.len();
    if total > MAX_FRAME_PAYLOAD_BYTES {
        return Err(ProtoError::FrameTooLarge {
            size: total,
            max: MAX_FRAME_PAYLOAD_BYTES,
        });
    }
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&key.0);
    out.extend_from_slice(bincode_payload);
    Ok(out)
}

/// Split a `FLAG_HAS_IDEMPOTENCY` payload into `(IdempotencyKey, bincode_payload)`.
pub fn unwrap_idempotent_payload(bytes: &[u8]) -> Result<(IdempotencyKey, &[u8]), ProtoError> {
    if bytes.len() < IDEMPOTENCY_KEY_LEN {
        return Err(ProtoError::TruncatedFrame {
            needed: IDEMPOTENCY_KEY_LEN,
            available: bytes.len(),
        });
    }
    let mut key = [0u8; IDEMPOTENCY_KEY_LEN];
    key.copy_from_slice(&bytes[..IDEMPOTENCY_KEY_LEN]);
    Ok((IdempotencyKey(key), &bytes[IDEMPOTENCY_KEY_LEN..]))
}

/// Pure classifier returning `true` for high-value stateful mutations that MUST attach
/// an `IdempotencyKey` on retryable CLI/Agent transport paths.
pub fn requires_idempotency(msg: &ClientMsg) -> bool {
    match msg {
        ClientMsg::CraftEquipment { .. }
        | ClientMsg::IdentifyEquipment { .. }
        | ClientMsg::SacrificeEquipmentForForge { .. }
        | ClientMsg::BurnEquipment { .. }
        | ClientMsg::RenewEquipmentBurn { .. }
        | ClientMsg::SynthGem { .. }
        | ClientMsg::SocketGem { .. }
        | ClientMsg::ActivatePotential { .. }
        | ClientMsg::ApplySpiritAnchorJade { .. }
        | ClientMsg::EnlightenEquip { .. }
        | ClientMsg::SalvageBoundItem { .. }
        | ClientMsg::RechargeArtifact { .. }
        | ClientMsg::WashPetAptitude { .. }
        | ClientMsg::FusePets { .. }
        | ClientMsg::UsePetUpgradePill { .. }
        | ClientMsg::LearnPetBook { .. }
        | ClientMsg::IgnitePetBurn { .. }
        | ClientMsg::ReleasePet { .. }
        | ClientMsg::MarketListItem { .. }
        | ClientMsg::MarketListStack { .. }
        | ClientMsg::MarketBuy { .. }
        | ClientMsg::MarketBuyQty { .. } => true,
        ClientMsg::Inventory(action) => matches!(
            action,
            InventoryAction::UseItem { .. }
                | InventoryAction::BatchSalvage { .. }
                | InventoryAction::OpenContainerItem { .. }
                | InventoryAction::MoveContainer { .. }
        ),
        ClientMsg::Life(cmd) => !matches!(
            cmd,
            LifeCommand::QueryProfile
                | LifeCommand::QueryLeaderboard { .. }
                | LifeCommand::QueryCommissions { .. }
        ),
        ClientMsg::ChallengeTier(ChallengeTierCommand::StartChallenge { .. }) => true,
        ClientMsg::Guide(cmd) => !matches!(cmd, GuideClientMsg::QueryGuideState),
        _ => false,
    }
}

/// Pure Server -> CLI desensitized error mapper.
///
/// Protocol, session, and rate-control errors are ALWAYS normalized to safe generic messages
/// so zero internal verification or risk-engine logic can ever leak to an Agent.
pub fn map_game_error_for_cli(code: GameErrorCode, raw_message: &str) -> DesensitizedCliError {
    match code {
        GameErrorCode::ProtocolMismatch | GameErrorCode::ClientUpgradeRequired => {
            DesensitizedCliError {
                exit_code: 4,
                kind: DesensitizedErrorKind::AuthOrUpgradeRequired,
                code: "CLIENT_UPDATE_REQUIRED".into(),
                message: "client version is incompatible with server; please upgrade xiancli".into(),
                retryable: false,
            }
        }
        GameErrorCode::AuthFailed
        | GameErrorCode::InvalidToken
        | GameErrorCode::DuplicateLogin
        | GameErrorCode::SessionInvalidated => DesensitizedCliError {
            exit_code: 4,
            kind: DesensitizedErrorKind::AuthOrUpgradeRequired,
            code: "SESSION_EXPIRED".into(),
            message: "session is no longer valid; please sign in again".into(),
            retryable: false,
        },
        GameErrorCode::RateLimited => DesensitizedCliError {
            exit_code: 1,
            kind: DesensitizedErrorKind::RetryableTransport,
            code: "TEMPORARILY_UNAVAILABLE".into(),
            message: "request rate exceeded; please retry after a short backoff".into(),
            retryable: true,
        },
        GameErrorCode::InternalError => DesensitizedCliError {
            exit_code: 1,
            kind: DesensitizedErrorKind::RetryableTransport,
            code: "TEMPORARILY_UNAVAILABLE".into(),
            message: "server temporarily unavailable; please retry shortly".into(),
            retryable: true,
        },
        GameErrorCode::IdempotencyConflict => DesensitizedCliError {
            exit_code: 2,
            kind: DesensitizedErrorKind::BusinessRule,
            code: "IDEMPOTENCY_CONFLICT".into(),
            message: "operation with this idempotency key is already in progress or completed"
                .into(),
            retryable: false,
        },
        other => DesensitizedCliError {
            exit_code: 2,
            kind: DesensitizedErrorKind::BusinessRule,
            code: format!("{other:?}"),
            message: raw_message.to_string(),
            retryable: false,
        },
    }
}
