//! Unit & contract tests for `IdempotencyKey` wire envelope and desensitized CLI error mapping.

use shared_proto::{
    decode_bincode_payload, derive_idempotency_key, encode_bincode_payload,
    format_idempotency_key_hex, map_game_error_for_cli, parse_idempotency_key_hex,
    requires_idempotency, unwrap_idempotent_payload, wrap_idempotent_payload, ClientMsg,
    DesensitizedErrorKind, GameErrorCode, InventoryAction, ProtoError, IDEMPOTENCY_KEY_LEN,
};

#[test]
fn idempotency_key_derivation_hex_and_wire_prefix_roundtrip() {
    let k1 = derive_idempotency_key("acct:42", "market.buy", b"listing=9001&qty=1");
    let k2 = derive_idempotency_key("acct:42", "market.buy", b"listing=9001&qty=1");
    let k3 = derive_idempotency_key("acct:42", "market.buy", b"listing=9002&qty=1");
    assert_eq!(k1, k2);
    assert_ne!(k1, k3);

    let hex = format_idempotency_key_hex(&k1);
    assert_eq!(hex.len(), IDEMPOTENCY_KEY_LEN * 2);
    assert_eq!(parse_idempotency_key_hex(&hex).unwrap(), k1);
    assert_eq!(
        parse_idempotency_key_hex(&format!("0x{hex}")).unwrap(),
        k1
    );
    let uuid_like = format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    );
    assert_eq!(parse_idempotency_key_hex(&uuid_like).unwrap(), k1);
    assert!(matches!(
        parse_idempotency_key_hex("deadbeef"),
        Err(ProtoError::Codec(_))
    ));

    let msg = ClientMsg::MarketBuy { listing_id: 9001 };
    let payload = encode_bincode_payload(&msg).unwrap();
    let wrapped = wrap_idempotent_payload(k1, &payload).unwrap();
    assert_eq!(wrapped.len(), IDEMPOTENCY_KEY_LEN + payload.len());
    let (unwrapped_key, raw_inner) = unwrap_idempotent_payload(&wrapped).unwrap();
    assert_eq!(unwrapped_key, k1);
    let decoded: ClientMsg = decode_bincode_payload(raw_inner).unwrap();
    assert_eq!(decoded, msg);

    assert!(matches!(
        unwrap_idempotent_payload(&[1u8; 8]),
        Err(ProtoError::TruncatedFrame { .. })
    ));
}

#[test]
fn requires_idempotency_classifies_mutations_vs_queries() {
    assert!(requires_idempotency(&ClientMsg::MarketBuy { listing_id: 1 }));
    assert!(requires_idempotency(&ClientMsg::SacrificeEquipmentForForge { item_id: 99 }));
    assert!(requires_idempotency(&ClientMsg::CraftEquipment {
        appearance_id: "app_sword_01".into()
    }));
    assert!(requires_idempotency(&ClientMsg::FusePets {
        main_pet_id: 10,
        sub_pet_id: 11
    }));
    assert!(requires_idempotency(&ClientMsg::Inventory(
        InventoryAction::OpenContainerItem {
            item_def_id: "box_gem_01".into(),
            qty: 1,
            choice_item_def_id: None,
        }
    )));

    assert!(!requires_idempotency(&ClientMsg::Ping { client_time_ms: 1 }));
    assert!(!requires_idempotency(&ClientMsg::QueryGuildWar));
    assert!(!requires_idempotency(&ClientMsg::Inventory(
        InventoryAction::QueryInventory
    )));
}

#[test]
fn desensitized_cli_error_mapping_never_leaks_internal_security_strings() {
    let sensitive_raw = "internal mac_tag verification failed on rule=speed_hack_v3 score=98";

    for code in [
        GameErrorCode::ProtocolMismatch,
        GameErrorCode::ClientUpgradeRequired,
    ] {
        let mapped = map_game_error_for_cli(code, sensitive_raw);
        assert_eq!(mapped.exit_code, 4);
        assert_eq!(mapped.kind, DesensitizedErrorKind::AuthOrUpgradeRequired);
        assert_eq!(mapped.code, "CLIENT_UPDATE_REQUIRED");
        assert!(!mapped.retryable);
        assert!(!mapped.message.contains("mac_tag"));
        assert!(!mapped.message.contains("speed_hack"));
    }

    for code in [
        GameErrorCode::SessionInvalidated,
        GameErrorCode::InvalidToken,
        GameErrorCode::DuplicateLogin,
        GameErrorCode::AuthFailed,
    ] {
        let mapped = map_game_error_for_cli(code, sensitive_raw);
        assert_eq!(mapped.exit_code, 4);
        assert_eq!(mapped.code, "SESSION_EXPIRED");
        assert!(!mapped.message.contains("mac_tag"));
        assert!(!mapped.message.contains("score="));
    }

    let rate = map_game_error_for_cli(GameErrorCode::RateLimited, sensitive_raw);
    assert_eq!(rate.exit_code, 1);
    assert_eq!(rate.kind, DesensitizedErrorKind::RetryableTransport);
    assert_eq!(rate.code, "TEMPORARILY_UNAVAILABLE");
    assert!(rate.retryable);
    assert!(!rate.message.contains("speed_hack"));

    let conflict = map_game_error_for_cli(GameErrorCode::IdempotencyConflict, "dup");
    assert_eq!(conflict.exit_code, 2);
    assert_eq!(conflict.code, "IDEMPOTENCY_CONFLICT");

    let biz = map_game_error_for_cli(
        GameErrorCode::GradeBelowATradeForbidden,
        "戊/丁品绑定装备不可上架交易行",
    );
    assert_eq!(biz.exit_code, 2);
    assert_eq!(biz.kind, DesensitizedErrorKind::BusinessRule);
    assert_eq!(biz.code, "GradeBelowATradeForbidden");
    assert!(biz.message.contains("不可上架"));
}
