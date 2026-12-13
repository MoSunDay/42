use game_core::{
    activate_potential, apply_spirit_anchor_jade, generate_equipment, socket_gem,
    DeterministicRng, GemInventory, ItemLocation, OwnedEquipmentRecord, SettlementAction,
    WarSettlementEngine,
};
use game_data::{EnlightenmentSchool, EquipSlot, GameData, GemKind, Grade};
use shared_proto::{EnlightenmentView, GameErrorCode};

fn make_potential_weapon(
    data: &GameData,
    id: u64,
    grade: Grade,
    gem_level: u8,
    activate: bool,
    rng: &mut DeterministicRng,
) -> game_core::EquipmentInstance {
    let mut eq = generate_equipment(data, id, EquipSlot::Weapon, grade, rng).unwrap();
    let mut inv = GemInventory::new();
    for lvl in 1..=gem_level {
        inv.add(GemKind::Chiyang, lvl, 1);
    }
    for lvl in 1..=gem_level.min(6) {
        socket_gem(data, &mut eq, &mut inv, GemKind::Chiyang, lvl).unwrap();
    }
    if activate {
        activate_potential(data, &mut eq, 1, true).unwrap();
        for lvl in 7..=gem_level {
            socket_gem(data, &mut eq, &mut inv, GemKind::Chiyang, lvl).unwrap();
        }
    }
    eq.enlightenment = Some(EnlightenmentView {
        school: EnlightenmentSchool::Yanyang,
        grade,
        value: 60,
    });
    eq.equipped = true;
    eq
}

#[test]
fn five_epoch_settlement_infinite_jade_renewal_anti_dodge_and_idempotency() {
    let data = GameData::load_embedded().unwrap();
    let mut rng = DeterministicRng::new(4242);
    let mut engine = WarSettlementEngine::new();

    // 1. Safe Lv6 weapon (inactive potential) -> must survive ALL 5 epochs untouched
    let safe_w = make_potential_weapon(&data, 1, Grade::Yi, 6, false, &mut rng);
    // 2. Unprotected Lv8 potential weapon (equipped) -> destroyed after epoch 1
    let burn_w = make_potential_weapon(&data, 2, Grade::Yi, 8, true, &mut rng);
    // 3. Anti-dodge: Lv7 potential weapon hidden in Warehouse -> destroyed after epoch 1
    let mut wh_w = make_potential_weapon(&data, 3, Grade::Yi, 7, true, &mut rng);
    wh_w.equipped = false;
    // 4. Anti-dodge: Lv9 potential weapon listed on Market -> force-delisted & destroyed after epoch 1
    let mut mkt_w = make_potential_weapon(&data, 4, Grade::Jia, 9, true, &mut rng);
    mkt_w.equipped = false;
    // 5. Legendary S-grade Lv10 potential weapon continuously extended by 「太虚定灵玉」 across all 5 epochs!
    let mut jade_w = make_potential_weapon(&data, 5, Grade::Jia, 10, true, &mut rng);

    let mut jades = 5u32;
    // Cannot use Taixu Spirit Anchor Jade on safe inactive equipment
    let mut safe_copy = safe_w.clone();
    assert_eq!(
        apply_spirit_anchor_jade(&mut safe_copy, &mut jades)
            .unwrap_err()
            .error_code(),
        GameErrorCode::NotPotentialEquipment
    );
    assert_eq!(jades, 5);

    // Feed 1 jade before Epoch 1
    assert_eq!(apply_spirit_anchor_jade(&mut jade_w, &mut jades).unwrap(), 1);
    assert_eq!(jades, 4);

    let mut records = vec![
        OwnedEquipmentRecord { owner_char_id: 10, location: ItemLocation::Equipped, equip: safe_w },
        OwnedEquipmentRecord { owner_char_id: 10, location: ItemLocation::Equipped, equip: burn_w },
        OwnedEquipmentRecord { owner_char_id: 20, location: ItemLocation::Warehouse, equip: wh_w },
        OwnedEquipmentRecord {
            owner_char_id: 30,
            location: ItemLocation::MarketListing { listing_id: 9001 },
            equip: mkt_w,
        },
        OwnedEquipmentRecord { owner_char_id: 40, location: ItemLocation::Equipped, equip: jade_w },
    ];

    let winners = vec![("M06".to_string(), 100u64, "青云仙盟".to_string())];

    // ==================== EPOCH 1 ====================
    let out1 = engine.settle_war_epoch(1, &mut records, &winners);
    assert!(!out1.already_settled);
    assert_eq!(out1.destroyed_count, 3);
    assert_eq!(out1.extended_count, 1);
    assert_eq!(out1.delisted_market_ids, vec![9001]);

    // Safe weapon completely intact
    assert!(records[0].equip.destroyed_epoch.is_none());
    assert_eq!(records[0].equip.gem_level, 6);
    assert!(records[0].equip.enlightenment.is_some());

    // Equipped, warehouse, and market potential weapons all destroyed + gems/enlightenment wiped
    for idx in [1, 2, 3] {
        assert_eq!(records[idx].equip.destroyed_epoch, Some(1));
        assert!(!records[idx].equip.equipped);
        assert_eq!(records[idx].equip.gem_level, 0);
        assert!(records[idx].equip.gem_kind.is_none());
        assert!(records[idx].equip.enlightenment.is_none());
    }

    // Jade-extended weapon survived Epoch 1 with gem Lv10 & enlightenment intact, 0 remaining extensions
    assert!(records[4].equip.destroyed_epoch.is_none());
    assert_eq!(records[4].equip.gem_level, 10);
    assert!(records[4].equip.enlightenment.is_some());
    assert_eq!(records[4].equip.potential_state.extension_charges(), 0);
    assert_eq!(out1.audit_entries.iter().filter(|a| a.action == SettlementAction::ExtendedByJade).count(), 1);

    // IDEMPOTENCY: Re-running Epoch 1 must be a safe no-op!
    let dup1 = engine.settle_war_epoch(1, &mut records, &winners);
    assert!(dup1.already_settled);
    assert_eq!(dup1.destroyed_count, 0);
    assert!(records[4].equip.destroyed_epoch.is_none(), "duplicate epoch run must not destroy extended item");

    // ==================== EPOCHS 2..=5 (Unlimited Continuous Renewal!) ====================
    for epoch in 2..=5u32 {
        assert_eq!(apply_spirit_anchor_jade(&mut records[4].equip, &mut jades).unwrap(), 1);
        let out = engine.settle_war_epoch(epoch, &mut records, &winners);
        assert_eq!(out.destroyed_count, 0);
        assert_eq!(out.extended_count, 1);
        assert!(records[4].equip.destroyed_epoch.is_none());
        assert_eq!(records[4].equip.gem_level, 10);
    }
    assert_eq!(jades, 0);

    // ==================== EPOCH 6 (No more jades -> finally destroyed!) ====================
    assert_eq!(
        apply_spirit_anchor_jade(&mut records[4].equip, &mut jades)
            .unwrap_err()
            .error_code(),
        GameErrorCode::InsufficientSpiritAnchorJade
    );
    let out6 = engine.settle_war_epoch(6, &mut records, &winners);
    assert_eq!(out6.destroyed_count, 1);
    assert_eq!(records[4].equip.destroyed_epoch, Some(6));
    assert_eq!(records[4].equip.gem_level, 0);
    // Safe weapon STILL intact after 6 epochs!
    assert!(records[0].equip.destroyed_epoch.is_none());
    assert_eq!(records[0].equip.gem_level, 6);
}
