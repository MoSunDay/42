//! Three-modality AI training telemetry contracts, deterministic `game_data_sha256` fingerprinting,
//! irreversible SHA-256 anonymization, leak-free train/val/test bucketing, PII scrubbing &
//! Golden JSON Schema validation.

pub mod combat_pair;
pub mod compiler;
pub mod golden_schema;
pub mod macro_traj;
pub mod rule_kb_export;

pub use combat_pair::*;
pub use compiler::*;
pub use golden_schema::*;
pub use macro_traj::*;
pub use rule_kb_export::*;

use game_data::GameData;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

/// Provenance bucket separating organic human trajectories from agent cold-start data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataSourceKind {
    HumanOrganic,
    HumanVeteranReplay,
    AgentFleetPersona,
    OracleSynthetic,
}

/// Deterministic zero-leakage dataset split keyed strictly on `anon_player_id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitBucket {
    Train,
    Val,
    Test,
}

/// Compute a deterministic 64-char lowercase SHA-256 fingerprint across embedded `GameData`
/// rulebooks so every exported AI sample is version-traceable across balance patches.
pub fn compute_game_data_sha256(data: &GameData) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"xianguide-gamedata-fp-v1:");
    let sections: [Result<String, serde_json::Error>; 10] = [
        serde_json::to_string(&data.newbie_guide),
        serde_json::to_string(&data.classes),
        serde_json::to_string(&data.equipment),
        serde_json::to_string(&data.gems),
        serde_json::to_string(&data.enlightenment),
        serde_json::to_string(&data.artifacts),
        serde_json::to_string(&data.medicines),
        serde_json::to_string(&data.party_formation),
        serde_json::to_string(&data.activities),
        serde_json::to_string(&data.pet_realm),
    ];
    for json in sections.into_iter().flatten() {
        hasher.update(json.as_bytes());
        hasher.update(b"\n");
    }
    encode_hex_lower(&hasher.finalize())
}

/// Compute an irreversible, lowercase hex SHA-256 anonymous player identifier.
pub fn anon_player_id(server_salt: &str, char_id: u64) -> String {
    let mut hasher = Sha256::new();
    hasher.update(server_salt.as_bytes());
    hasher.update(b":xianguide-anon-v1:");
    hasher.update(char_id.to_le_bytes());
    encode_hex_lower(&hasher.finalize())
}

/// Deterministically map an `anon_player_id` into `80% Train / 10% Val / 10% Test`
/// so no player's macro or combat trajectories can ever leak across dataset splits.
pub fn assign_split_bucket(anon_id: &str) -> SplitBucket {
    let digest = Sha256::digest(anon_id.as_bytes());
    let bucket_num = u16::from_le_bytes([digest[0], digest[1]]) % 100;
    if bucket_num < 80 {
        SplitBucket::Train
    } else if bucket_num < 90 {
        SplitBucket::Val
    } else {
        SplitBucket::Test
    }
}

/// Pure static PII/secret/LAN-IP scanner executed before persisting or exporting any payload.
pub fn contains_forbidden_pii(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    const FORBIDDEN_MARKERS: [&str; 22] = [
        "password",
        "passwd",
        "session_token",
        "auth_token",
        "access_token",
        "bearer ",
        "private_key",
        "-----begin ",
        "api_key",
        "secret_key",
        "username",
        "account_name",
        "char_name",
        "192.168.",
        "127.0.0.1",
        "10.0.",
        "172.16.",
        "localhost:",
        "postgres://",
        "mysql://",
        "sqlite://",
        "turso://",
    ];
    FORBIDDEN_MARKERS.iter().any(|m| lower.contains(m))
}

/// Pure recursive JSON sanitizer stripping forbidden PII/credential keys before telemetry export.
pub fn scrub_pii_from_json(value: &Value) -> Value {
    const FORBIDDEN_KEYS: [&str; 12] = [
        "username",
        "password",
        "passwd",
        "token",
        "session_token",
        "auth_token",
        "account_id",
        "account_name",
        "char_name",
        "ip",
        "client_ip",
        "email",
    ];
    match value {
        Value::Object(map) => {
            let mut clean = Map::new();
            for (k, v) in map {
                let kl = k.to_ascii_lowercase();
                if FORBIDDEN_KEYS.iter().any(|fk| kl == *fk || kl.contains("secret") || kl.contains("password")) {
                    continue;
                }
                clean.insert(k.clone(), scrub_pii_from_json(v));
            }
            Value::Object(clean)
        }
        Value::Array(arr) => Value::Array(arr.iter().map(scrub_pii_from_json).collect()),
        other => other.clone(),
    }
}

/// Lowercase hexadecimal encoding without extra crate dependencies.
pub fn encode_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Deterministic lowercase hex SHA-256 digest of an arbitrary byte slice.
pub fn sha256_hex(bytes: &[u8]) -> String {
    encode_hex_lower(&Sha256::digest(bytes))
}
