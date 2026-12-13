use game_core::{
    activate_potential, assert_gem_tradable, compute_character_stats, generate_equipment,
    socket_gem, strip_gem, DeterministicRng, GemInventory, PotentialState,
};
use game_data::{ClassId, EquipSlot, GameData, GemKind, Grade};
use shared_proto::GameErrorCode;

#[test]
fn gem_2_to_1_synthesis_and_tradable_threshold() {
    let data = GameData::load_embedded().unwrap();
    let mut inv = GemInventory::new();

    // 16 Lv1 gems -> 8 Lv2 -> 4 Lv3 -> 2 Lv4 -> 1 Lv5 (becomes tradable!)
    inv.add(GemKind::Chiyang, 1, 16);
    for _ in 0..8 {
        assert_eq!(inv.synth_gem(&data, GemKind::Chiyang, 1).unwrap(), 2);
    }
    for _ in 0..4 {
        assert_eq!(inv.synth_gem(&data, GemKind::Chiyang, 2).unwrap(), 3);
    }
    for _ in 0..2 {
        assert_eq!(inv.synth_gem(&data, GemKind::Chiyang, 3).unwrap(), 4);
    }
    assert_eq!(inv.synth_gem(&data, GemKind::Chiyang, 4).unwrap(), 5);
    assert_eq!(inv.count(GemKind::Chiyang, 5), 1);

    // Lv1..=4 non-tradable, Lv5..=10 tradable
    assert_eq!(
        assert_gem_tradable(&data, 4).unwrap_err().error_code(),
        GameErrorCode::GradeBelowATradeForbidden
    );
    assert!(assert_gem_tradable(&data, 5).is_ok());

    // Cannot synthesize past Lv10
    inv.add(GemKind::Chiyang, 10, 2);
    assert_eq!(
        inv.synth_gem(&data, GemKind::Chiyang, 10).unwrap_err().error_code(),
        GameErrorCode::MaxGemLevelReached
    );
}

#[test]
fn hard_blocks_gem_above_6_until_potential_activated_and_potential_is_irreversible() {
    let data = GameData::load_embedded().unwrap();
    let mut rng = DeterministicRng::new(999);
    let mut weapon = generate_equipment(&data, 1001, EquipSlot::Weapon, Grade::Yi, &mut rng).unwrap();
    weapon.equipped = true;

    let mut inv = GemInventory::new();
    for lvl in 1..=10 {
        inv.add(GemKind::Chiyang, lvl, 2);
    }
    inv.add(GemKind::Liufeng, 1, 1);

    // Wrong gem type for weapon slot must be rejected
    assert_eq!(
        socket_gem(&data, &mut weapon, &mut inv, GemKind::Liufeng, 1)
            .unwrap_err()
            .error_code(),
        GameErrorCode::InvalidSlotForGem
    );

    // Cannot activate potential before reaching Lv 6
    assert_eq!(
        activate_potential(&data, &mut weapon, 1, true).unwrap_err().error_code(),
        GameErrorCode::BadRequest
    );

    // Socket safely up to Lv 6
    for lvl in 1..=6 {
        socket_gem(&data, &mut weapon, &mut inv, GemKind::Chiyang, lvl).unwrap();
    }
    assert_eq!(weapon.gem_level, 6);
    assert_eq!(weapon.potential_state, PotentialState::Inactive);
    let stats_lv6 = compute_character_stats(&data, ClassId::Tianjian, &[weapon.to_snapshot()]).unwrap();

    // REDLINE: Attempting Lv 7 without activating potential MUST fail with PotentialActivationRequired!
    let err7 = socket_gem(&data, &mut weapon, &mut inv, GemKind::Chiyang, 7).unwrap_err();
    assert_eq!(err7.error_code(), GameErrorCode::PotentialActivationRequired);
    assert_eq!(inv.count(GemKind::Chiyang, 7), 2, "failed socketing must not consume gem");

    // Activating potential without explicit confirmation must fail
    assert_eq!(
        activate_potential(&data, &mut weapon, 1, false).unwrap_err().error_code(),
        GameErrorCode::PotentialConfirmationRequired
    );

    // Confirm potential activation -> unlocks 7..=10 and adds escalating potential bonuses
    activate_potential(&data, &mut weapon, 1, true).unwrap();
    assert_eq!(
        weapon.potential_state,
        PotentialState::Active {
            activated_war_epoch: 1,
            extension_charges: 0
        }
    );

    let mut prev_patk = stats_lv6.patk;
    for lvl in 7..=10 {
        socket_gem(&data, &mut weapon, &mut inv, GemKind::Chiyang, lvl).unwrap();
        let st = compute_character_stats(&data, ClassId::Tianjian, &[weapon.to_snapshot()]).unwrap();
        assert!(
            st.patk > prev_patk + 40,
            "Lv {lvl} potential must significantly exceed previous level (prev={prev_patk}, now={})",
            st.patk
        );
        prev_patk = st.patk;
    }

    // ANTI-EXPLOIT: Stripping/swapping gem CANNOT clear PotentialState::Active!
    strip_gem(&mut weapon).unwrap();
    assert_eq!(weapon.gem_level, 0);
    assert!(
        weapon.potential_state.is_active(),
        "stripping gem must never revoke irreversible potential destruction flag"
    );
}
