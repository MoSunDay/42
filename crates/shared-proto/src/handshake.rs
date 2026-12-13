//! Compile-time protocol schema fingerprint, client capability metadata, and pure-function
//! handshake compatibility evaluation (`wasm32-unknown-unknown` & Native compatible).

use serde::{Deserialize, Serialize};

use crate::framing::PROTOCOL_VERSION;

include!(concat!(env!("OUT_DIR"), "/protocol_schema_hash.rs"));

/// Supports legacy v1 plaintext frames (`[len][ver=1][seq][payload]`).
pub const CAP_FRAME_V1: u32 = 1 << 0;
/// Supports v2 authenticated wire envelope (`[len][ver=2][flags][seq64][epoch][mac][payload]`).
pub const CAP_FRAME_V2_AUTH: u32 = 1 << 1;
/// Supports deterministic action `idempotency_key` deduplication.
pub const CAP_IDEMPOTENCY: u32 = 1 << 2;
/// Supports Challenge-Response security handshake & silent keepalive proofs.
pub const CAP_SHIELD_HANDSHAKE: u32 = 1 << 3;
/// Supports battle snapshot replay on reconnect (`BattleReconnect`).
pub const CAP_BATTLE_RECONNECT: u32 = 1 << 4;

/// Default full capability bitmask advertised by up-to-date clients.
pub const DEFAULT_CLIENT_CAPABILITIES: u32 =
    CAP_FRAME_V1 | CAP_FRAME_V2_AUTH | CAP_IDEMPOTENCY | CAP_SHIELD_HANDSHAKE | CAP_BATTLE_RECONNECT;

/// Self-declared client runtime class (authoritatively corroborated during security handshake).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ClientKind {
    WebWasm,
    NativeClient,
    AgentCli,
    FleetSim,
}

/// Handshake metadata exchanged before any game business message is accepted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtocolHandshakeMeta {
    pub protocol_version: u16,
    pub schema_hash: [u8; 32],
    pub client_kind: ClientKind,
    pub client_semver: String,
    pub capabilities: u32,
}

/// Server-side compatibility policy governing version, schema fingerprint, and capability gates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompatibilityPolicy {
    pub supported_versions: [u16; 2],
    pub expected_schema_hash: [u8; 32],
    pub expected_fingerprint: String,
    pub min_cli_semver: (u16, u16, u16),
    pub required_cli_capabilities: u32,
    pub server_capabilities: u32,
    pub require_strict_schema: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CompatibilityRejectReason {
    VersionUnsupported,
    SchemaFingerprintMismatch,
    ClientSemverTooOld,
    MissingRequiredCapability,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompatibilityDecision {
    Compatible {
        negotiated_version: u16,
        negotiated_capabilities: u32,
    },
    UpgradeRequired {
        reason: CompatibilityRejectReason,
        expected_fingerprint: String,
    },
}

/// Pure constructor for standard handshake metadata using the compiled `PROTOCOL_SCHEMA_HASH`.
pub fn default_handshake_meta(
    client_kind: ClientKind,
    client_semver: impl Into<String>,
    capabilities: u32,
) -> ProtocolHandshakeMeta {
    ProtocolHandshakeMeta {
        protocol_version: PROTOCOL_VERSION,
        schema_hash: PROTOCOL_SCHEMA_HASH,
        client_kind,
        client_semver: client_semver.into(),
        capabilities,
    }
}

/// Pure constructor for default production server compatibility policy.
pub fn default_server_compatibility_policy() -> CompatibilityPolicy {
    CompatibilityPolicy {
        supported_versions: [PROTOCOL_VERSION, 2],
        expected_schema_hash: PROTOCOL_SCHEMA_HASH,
        expected_fingerprint: PROTOCOL_SCHEMA_FINGERPRINT.to_string(),
        min_cli_semver: (0, 1, 0),
        required_cli_capabilities: CAP_FRAME_V2_AUTH | CAP_SHIELD_HANDSHAKE,
        server_capabilities: DEFAULT_CLIENT_CAPABILITIES,
        require_strict_schema: true,
    }
}

/// Pure parser for `MAJOR.MINOR.PATCH` (strips optional `-prerelease`/`+build` suffixes).
pub fn parse_semver(raw: &str) -> Option<(u16, u16, u16)> {
    let core = raw.trim().split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major: u16 = parts.next()?.parse().ok()?;
    let minor: u16 = parts.next()?.parse().ok()?;
    let patch: u16 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// Constant-time 32-byte digest comparison preventing timing side channels.
pub fn constant_time_eq_32(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for i in 0..32 {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

/// Pure protocol handshake compatibility evaluator shared by server, CLI, and clients.
pub fn evaluate_protocol_compatibility(
    policy: &CompatibilityPolicy,
    client: &ProtocolHandshakeMeta,
) -> CompatibilityDecision {
    if !policy.supported_versions.contains(&client.protocol_version) {
        return CompatibilityDecision::UpgradeRequired {
            reason: CompatibilityRejectReason::VersionUnsupported,
            expected_fingerprint: policy.expected_fingerprint.clone(),
        };
    }

    if policy.require_strict_schema
        && !constant_time_eq_32(&policy.expected_schema_hash, &client.schema_hash)
    {
        return CompatibilityDecision::UpgradeRequired {
            reason: CompatibilityRejectReason::SchemaFingerprintMismatch,
            expected_fingerprint: policy.expected_fingerprint.clone(),
        };
    }

    if matches!(client.client_kind, ClientKind::AgentCli) {
        match parse_semver(&client.client_semver) {
            Some(ver) if ver >= policy.min_cli_semver => {}
            _ => {
                return CompatibilityDecision::UpgradeRequired {
                    reason: CompatibilityRejectReason::ClientSemverTooOld,
                    expected_fingerprint: policy.expected_fingerprint.clone(),
                };
            }
        }
        if (client.capabilities & policy.required_cli_capabilities)
            != policy.required_cli_capabilities
        {
            return CompatibilityDecision::UpgradeRequired {
                reason: CompatibilityRejectReason::MissingRequiredCapability,
                expected_fingerprint: policy.expected_fingerprint.clone(),
            };
        }
    }

    let negotiated_capabilities = client.capabilities & policy.server_capabilities;
    CompatibilityDecision::Compatible {
        negotiated_version: client.protocol_version,
        negotiated_capabilities,
    }
}

/// Pure Rust source canonicalizer mirroring `build.rs` so tests and cross-repo audits
/// can independently verify `PROTOCOL_SCHEMA_HASH` sensitivity to schema changes.
pub fn canonicalize_schema_source(src: &str) -> String {
    let trimmed_tests = match src.find("#[cfg(test)]") {
        Some(idx) => &src[..idx],
        None => src,
    };

    let bytes = trimmed_tests.as_bytes();
    let len = bytes.len();
    let mut no_comments = String::with_capacity(len);
    let mut i = 0usize;
    let mut in_string = false;
    let mut block_depth = 0usize;

    while i < len {
        if block_depth > 0 {
            if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                block_depth += 1;
                i += 2;
            } else if i + 1 < len && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                block_depth -= 1;
                i += 2;
                if block_depth == 0 {
                    no_comments.push(' ');
                }
            } else {
                i += 1;
            }
            continue;
        }
        if in_string {
            let ch = trimmed_tests[i..].chars().next().unwrap();
            no_comments.push(ch);
            if ch == '\\' && i + 1 < len {
                let next_ch = trimmed_tests[i + 1..].chars().next().unwrap();
                no_comments.push(next_ch);
                i += 1 + next_ch.len_utf8();
                continue;
            }
            if ch == '"' {
                in_string = false;
            }
            i += ch.len_utf8();
            continue;
        }
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            no_comments.push(' ');
            continue;
        }
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            block_depth = 1;
            i += 2;
            continue;
        }
        let ch = trimmed_tests[i..].chars().next().unwrap();
        if ch == '"' {
            in_string = true;
        }
        no_comments.push(ch);
        i += ch.len_utf8();
    }

    let mut out = String::with_capacity(no_comments.len());
    let mut prev_space = true;
    for ch in no_comments.chars() {
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Pure-Rust FIPS 180-4 SHA-256 helper matching `build.rs` digest calculation.
pub fn compute_sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        let vars = [a, b, c, d, e, f, g, hh];
        for i in 0..8 {
            h[i] = h[i].wrapping_add(vars[i]);
        }
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Pure lowercase hex formatter for 32-byte protocol digests.
pub fn format_schema_fingerprint(hash: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &b in hash {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}
