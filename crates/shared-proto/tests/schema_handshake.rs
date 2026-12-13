//! Compile-time `PROTOCOL_SCHEMA_HASH` sensitivity & handshake compatibility tests.

use std::fs;
use std::path::Path;

use shared_proto::{
    canonicalize_schema_source, compute_sha256, default_handshake_meta,
    default_server_compatibility_policy, evaluate_protocol_compatibility,
    format_schema_fingerprint, parse_semver, ClientKind, CompatibilityDecision,
    CompatibilityRejectReason, CAP_FRAME_V1, CAP_FRAME_V2_AUTH, CAP_IDEMPOTENCY,
    CAP_SHIELD_HANDSHAKE, DEFAULT_CLIENT_CAPABILITIES, PROTOCOL_SCHEMA_FINGERPRINT,
    PROTOCOL_SCHEMA_HASH, PROTOCOL_SCHEMA_SHORT_ID, PROTOCOL_SCHEMA_SOURCES, PROTOCOL_VERSION,
};

fn recompute_hash_with_override(override_rel: Option<(&str, &str)>) -> [u8; 32] {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut combined = Vec::with_capacity(64 * 1024);
    for &rel in PROTOCOL_SCHEMA_SOURCES {
        let src = match override_rel {
            Some((target, replacement)) if target == rel => replacement.to_string(),
            _ => fs::read_to_string(manifest_dir.join(rel)).expect("read schema source"),
        };
        let canonical = canonicalize_schema_source(&src);
        combined.extend_from_slice(rel.as_bytes());
        combined.push(0);
        combined.extend_from_slice(canonical.as_bytes());
        combined.push(b'\n');
    }
    compute_sha256(&combined)
}

#[test]
fn compile_time_schema_hash_matches_independent_recomputation() {
    assert_ne!(PROTOCOL_SCHEMA_HASH, [0u8; 32]);
    assert_eq!(PROTOCOL_SCHEMA_FINGERPRINT.len(), 64);
    assert_eq!(
        format_schema_fingerprint(&PROTOCOL_SCHEMA_HASH),
        PROTOCOL_SCHEMA_FINGERPRINT
    );
    assert_eq!(PROTOCOL_SCHEMA_SHORT_ID, &PROTOCOL_SCHEMA_FINGERPRINT[..16]);
    assert_eq!(recompute_hash_with_override(None), PROTOCOL_SCHEMA_HASH);
}

#[test]
fn schema_hash_changes_on_variant_or_field_mutation_but_ignores_comments() {
    let msg_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/messages.rs");
    let orig = fs::read_to_string(&msg_path).expect("read messages.rs");

    // 1. Adding comments and extra blank lines MUST NOT change the schema hash.
    let commented = format!("// harmless comment\n/* block /* nested */ comment */\n\n{orig}\n// trailing\n");
    assert_eq!(
        recompute_hash_with_override(Some(("src/messages.rs", &commented))),
        PROTOCOL_SCHEMA_HASH
    );

    // 2. Swapping two enum variants MUST change the schema hash.
    let target = "    Ping { client_time_ms: u64 },\n    Register { username: String, password: String },";
    let swapped = orig.replacen(
        target,
        "    Register { username: String, password: String },\n    Ping { client_time_ms: u64 },",
        1,
    );
    assert_ne!(swapped, orig, "target pattern must match messages.rs");
    assert_ne!(
        recompute_hash_with_override(Some(("src/messages.rs", &swapped))),
        PROTOCOL_SCHEMA_HASH
    );

    // 3. Changing a field type MUST change the schema hash.
    let mutated_field = orig.replacen("Ping { client_time_ms: u64 }", "Ping { client_time_ms: u32 }", 1);
    assert_ne!(
        recompute_hash_with_override(Some(("src/messages.rs", &mutated_field))),
        PROTOCOL_SCHEMA_HASH
    );
}

#[test]
fn handshake_compatibility_matrix() {
    let policy = default_server_compatibility_policy();

    // 1. Exact matching AgentCli succeeds and negotiates capabilities.
    let ok_cli = default_handshake_meta(ClientKind::AgentCli, "0.1.0", DEFAULT_CLIENT_CAPABILITIES);
    assert_eq!(
        evaluate_protocol_compatibility(&policy, &ok_cli),
        CompatibilityDecision::Compatible {
            negotiated_version: PROTOCOL_VERSION,
            negotiated_capabilities: DEFAULT_CLIENT_CAPABILITIES,
        }
    );

    // 2. Schema hash drift is rejected immediately.
    let mut drifted = ok_cli.clone();
    drifted.schema_hash[0] ^= 0xff;
    assert_eq!(
        evaluate_protocol_compatibility(&policy, &drifted),
        CompatibilityDecision::UpgradeRequired {
            reason: CompatibilityRejectReason::SchemaFingerprintMismatch,
            expected_fingerprint: PROTOCOL_SCHEMA_FINGERPRINT.to_string(),
        }
    );

    // 3. Unsupported wire version is rejected.
    let mut bad_ver = ok_cli.clone();
    bad_ver.protocol_version = 99;
    assert_eq!(
        evaluate_protocol_compatibility(&policy, &bad_ver),
        CompatibilityDecision::UpgradeRequired {
            reason: CompatibilityRejectReason::VersionUnsupported,
            expected_fingerprint: PROTOCOL_SCHEMA_FINGERPRINT.to_string(),
        }
    );

    // 4. Outdated CLI semver is rejected.
    let mut strict_policy = policy.clone();
    strict_policy.min_cli_semver = (0, 2, 0);
    assert_eq!(
        evaluate_protocol_compatibility(&strict_policy, &ok_cli),
        CompatibilityDecision::UpgradeRequired {
            reason: CompatibilityRejectReason::ClientSemverTooOld,
            expected_fingerprint: PROTOCOL_SCHEMA_FINGERPRINT.to_string(),
        }
    );

    // 5. CLI missing required v2/shield capability is rejected, while WebWasm with v1 passes.
    let weak_cli = default_handshake_meta(ClientKind::AgentCli, "0.2.0", CAP_FRAME_V1);
    assert_eq!(
        evaluate_protocol_compatibility(&policy, &weak_cli),
        CompatibilityDecision::UpgradeRequired {
            reason: CompatibilityRejectReason::MissingRequiredCapability,
            expected_fingerprint: PROTOCOL_SCHEMA_FINGERPRINT.to_string(),
        }
    );

    let web_client = default_handshake_meta(
        ClientKind::WebWasm,
        "0.1.0",
        CAP_FRAME_V1 | CAP_IDEMPOTENCY,
    );
    assert_eq!(
        evaluate_protocol_compatibility(&policy, &web_client),
        CompatibilityDecision::Compatible {
            negotiated_version: PROTOCOL_VERSION,
            negotiated_capabilities: CAP_FRAME_V1 | CAP_IDEMPOTENCY,
        }
    );

    // 6. Semver parser checks.
    assert_eq!(parse_semver("1.2.3"), Some((1, 2, 3)));
    assert_eq!(parse_semver("0.1.0-rc.1+build42"), Some((0, 1, 0)));
    assert_eq!(parse_semver("bad"), None);
    const { assert!(CAP_FRAME_V2_AUTH != 0 && CAP_SHIELD_HANDSHAKE != 0) };
}
