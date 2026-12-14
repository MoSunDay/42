use game_data::GameData;
use xianlife::commission::{
    compute_commission_fee_split, is_commission_expired, validate_accept_and_settle_commission,
    validate_cancel_commission, validate_create_commission, CreateCommissionCheck,
};
use xianlife::error::LifeError;
use xianlife::ports::{
    CommissionOrder, CommissionStatus, LifeActionKind, LifeProfile, LifeSkillKind, VigorState,
};
use xianlife::spec::load_embedded_spec;

#[test]
fn commission_fee_split_conserves_gross_and_applies_5_pct_market_tax() {
    let split = compute_commission_fee_split(20_000, 500);
    assert_eq!(split.gross_fee_silver, 20_000);
    assert_eq!(split.tax_burned_silver, 1_000);
    assert_eq!(split.crafter_net_silver, 19_000);
    assert_eq!(
        split.tax_burned_silver + split.crafter_net_silver,
        split.gross_fee_silver
    );

    let odd = compute_commission_fee_split(1_001, 500);
    assert_eq!(
        odd.tax_burned_silver + odd.crafter_net_silver,
        odd.gross_fee_silver
    );
}

#[test]
fn commission_lifecycle_rejects_self_target_mismatch_expiry_and_wrong_profession() {
    let spec = load_embedded_spec(&GameData::load_embedded().unwrap()).unwrap();
    let now = 1_700_000_000_000_i64;

    // Self-targeted commission rejected.
    let self_req = CreateCommissionCheck {
        client_char_id: 10,
        target_crafter_char_id: Some(10),
        profession: LifeSkillKind::EquipForge,
        action: LifeActionKind::ForgeEquip,
        fee_silver: 10_000,
        recipe_silver_cost: 12_000,
        vigor_cost: 80,
        available_client_silver: 50_000,
        now_ms: now,
    };
    assert_eq!(
        validate_create_commission(&spec, &self_req),
        Err(LifeError::SelfCommissionForbidden)
    );

    // Valid targeted creation succeeds with 24h expiry.
    let valid_req = CreateCommissionCheck {
        target_crafter_char_id: Some(20),
        ..self_req
    };
    let plan = validate_create_commission(&spec, &valid_req).expect("valid plan");
    assert_eq!(plan.total_escrow_silver, 22_000);
    assert_eq!(plan.expires_at_ms, now + 24 * 3_600_000);

    let order = CommissionOrder {
        commission_id: 1,
        client_char_id: 10,
        target_crafter_char_id: Some(20),
        profession: LifeSkillKind::EquipForge,
        action: LifeActionKind::ForgeEquip,
        fee_silver: 10_000,
        status: CommissionStatus::Open,
        expires_at_ms: plan.expires_at_ms,
    };

    let master = LifeProfile {
        char_id: 20,
        profession: Some(LifeSkillKind::EquipForge),
        vigor: VigorState {
            current_vigor: 200,
            ..VigorState::default()
        },
        ..LifeProfile::default()
    };

    // Wrong target crafter rejected.
    let intruder = LifeProfile { char_id: 21, ..master };
    assert_eq!(
        validate_accept_and_settle_commission(&spec, &order, &intruder, 80, now + 1_000),
        Err(LifeError::CommissionTargetMismatch)
    );

    // Client accepting own open order rejected.
    let public_order = CommissionOrder {
        target_crafter_char_id: None,
        ..order.clone()
    };
    let client_as_smith = LifeProfile { char_id: 10, ..master };
    assert_eq!(
        validate_accept_and_settle_commission(&spec, &public_order, &client_as_smith, 80, now + 1_000),
        Err(LifeError::SelfCommissionForbidden)
    );

    // Wrong profession rejected.
    let wrong_prof = LifeProfile {
        profession: Some(LifeSkillKind::Alchemy),
        ..master
    };
    assert!(matches!(
        validate_accept_and_settle_commission(&spec, &order, &wrong_prof, 80, now + 1_000),
        Err(LifeError::ProfessionMismatch { .. })
    ));

    // Insufficient vigor rejected.
    let low_vigor = LifeProfile {
        vigor: VigorState {
            current_vigor: 30,
            ..VigorState::default()
        },
        ..master
    };
    assert_eq!(
        validate_accept_and_settle_commission(&spec, &order, &low_vigor, 80, now + 1_000),
        Err(LifeError::InsufficientVigor {
            required: 80,
            available: 30
        })
    );

    // Expired order cannot be accepted and flags `is_commission_expired`.
    assert!(is_commission_expired(&order, plan.expires_at_ms));
    assert!(matches!(
        validate_accept_and_settle_commission(&spec, &order, &master, 80, plan.expires_at_ms),
        Err(LifeError::InvalidCommissionState(_))
    ));

    // Valid accept returns exact 5% tax split.
    let split = validate_accept_and_settle_commission(&spec, &order, &master, 80, now + 10_000)
        .expect("settle split");
    assert_eq!(split.tax_burned_silver, 500);
    assert_eq!(split.crafter_net_silver, 9_500);

    // Cancel enforces ownership & open status.
    assert!(validate_cancel_commission(&order, 20).is_err());
    assert_eq!(
        validate_cancel_commission(&order, 10),
        Ok(CommissionStatus::Cancelled)
    );
}
