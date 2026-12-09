use game_core::{
    apply_medicine, apply_medicine_from_inventory, assert_medicine_tradable, is_medicine_tradable,
    BattleMedicineTracker, DeterministicRng, MedicineInventory, MedicineTargetState,
};
use game_data::{GameData, MedicineCategory};
use shared_proto::{BattleEvent, BattleSide, GameErrorCode, StatusEffectView, UnitRef};

fn actor_pet() -> UnitRef {
    UnitRef {
        side: BattleSide::TeamA,
        slot: 5,
    }
}

fn target_hero() -> UnitRef {
    UnitRef {
        side: BattleSide::TeamA,
        slot: 0,
    }
}

#[test]
fn same_turn_six_heal_and_mp_medicines_follow_exact_step_decay() {
    let data = GameData::load_embedded().unwrap();
    let mut rng = DeterministicRng::new(2026_1101);

    // 1. HealHp: 赤芝续脉膏 (base 1800) across 6 consecutive uses in a single turn
    let mut heal_target = MedicineTargetState::new(target_hero(), 20_000, 3_000);
    heal_target.hp = 100;

    let expected_reductions = [0u8, 0, 25, 50, 75, 100];
    let expected_multipliers = [1.00f32, 1.00, 0.75, 0.50, 0.25, 0.00];
    let expected_heal_values = [1800u32, 1800, 1350, 900, 450, 0];

    for i in 0..6 {
        assert_eq!(
            heal_target.tracker.next_turn_reduction_pct(&data.medicines),
            expected_reductions[i]
        );
        let outcome =
            apply_medicine(&data, actor_pet(), &mut heal_target, "med_heal_a", &mut rng).unwrap();
        assert_eq!(outcome.category, MedicineCategory::HealHp);
        assert_eq!(outcome.battle_count, (i + 1) as u8);
        assert_eq!(outcome.turn_count, (i + 1) as u8);
        assert_eq!(outcome.reduction_pct, expected_reductions[i]);
        assert!((outcome.multiplier - expected_multipliers[i]).abs() < 1e-6);
        assert_eq!(outcome.effective_value, expected_heal_values[i]);
        assert_eq!(outcome.actual_delta, expected_heal_values[i]);
        assert_eq!(outcome.succeeded, i < 5);

        let has_resisted_event = outcome
            .events
            .iter()
            .any(|ev| matches!(ev, BattleEvent::MedicineResisted { .. }));
        assert_eq!(has_resisted_event, i >= 2);
        if i == 5 {
            assert!(outcome.events.iter().any(|ev| matches!(
                ev,
                BattleEvent::MedicineResisted {
                    reduction_pct: 100,
                    fully_negated: true,
                    ..
                }
            )));
        }
    }
    assert_eq!(heal_target.hp, 100 + 1800 + 1800 + 1350 + 900 + 450);

    // 2. RestoreMp: 碧落回灵露 (base 950) across 6 consecutive uses in a single turn
    let mut mp_target = MedicineTargetState::new(target_hero(), 5_000, 10_000);
    mp_target.mp = 0;
    let expected_mp_values = [950u32, 950, 713, 475, 238, 0];

    for i in 0..6 {
        let outcome =
            apply_medicine(&data, actor_pet(), &mut mp_target, "med_mp_a", &mut rng).unwrap();
        assert_eq!(outcome.category, MedicineCategory::RestoreMp);
        assert_eq!(outcome.reduction_pct, expected_reductions[i]);
        assert_eq!(outcome.effective_value, expected_mp_values[i]);
        assert_eq!(outcome.actual_delta, expected_mp_values[i]);
        assert_eq!(outcome.succeeded, i < 5);
    }
    assert_eq!(mp_target.mp, 950 + 950 + 713 + 475 + 238);
}

#[test]
fn next_turn_resets_resistance_while_battle_cap_blocks_eleventh_use() {
    let data = GameData::load_embedded().unwrap();
    let mut rng = DeterministicRng::new(2026_1102);

    let mut inv = MedicineInventory::new();
    inv.add(&data, "med_heal_c", 15).unwrap();

    let mut target = MedicineTargetState::new(target_hero(), 30_000, 2_000);
    target.hp = 500;

    // Turn 1: take 6 medicines -> ends at 100% resistance (battle total 6/10)
    for _ in 0..6 {
        apply_medicine_from_inventory(
            &data,
            &mut inv,
            actor_pet(),
            &mut target,
            "med_heal_c",
            &mut rng,
        )
        .unwrap();
    }
    assert_eq!(target.tracker.battle_used, 6);
    assert_eq!(target.tracker.turn_used, 6);
    assert_eq!(inv.count("med_heal_c"), 9);

    // End of Turn 1: resistance resets to 0%, battle count persists at 6/10
    target.tracker.on_turn_end();
    assert_eq!(target.tracker.turn_used, 0);
    assert_eq!(target.tracker.battle_used, 6);
    assert_eq!(target.tracker.remaining_battle_uses(&data.medicines), 4);

    // Turn 2: first medicine must be back at full 100% potency (900 HP for 青元活血散)
    let turn2_first = apply_medicine_from_inventory(
        &data,
        &mut inv,
        actor_pet(),
        &mut target,
        "med_heal_c",
        &mut rng,
    )
    .unwrap();
    assert_eq!(turn2_first.battle_count, 7);
    assert_eq!(turn2_first.turn_count, 1);
    assert_eq!(turn2_first.reduction_pct, 0);
    assert_eq!(turn2_first.effective_value, 900);
    assert!(turn2_first.succeeded);

    // Finish uses 8, 9, 10 across Turn 2 and Turn 3
    apply_medicine_from_inventory(&data, &mut inv, actor_pet(), &mut target, "med_heal_c", &mut rng)
        .unwrap();
    target.tracker.on_turn_end();
    apply_medicine_from_inventory(&data, &mut inv, actor_pet(), &mut target, "med_heal_c", &mut rng)
        .unwrap();
    let tenth = apply_medicine_from_inventory(
        &data,
        &mut inv,
        actor_pet(),
        &mut target,
        "med_heal_c",
        &mut rng,
    )
    .unwrap();
    assert_eq!(tenth.battle_count, 10);
    assert_eq!(tenth.reduction_pct, 0);
    assert!(tenth.succeeded);
    assert!(target.tracker.is_battle_capped(&data.medicines));
    assert_eq!(inv.count("med_heal_c"), 5);

    // Even after a brand new turn starts, the 11th medicine MUST be strictly rejected!
    target.tracker.on_turn_end();
    let hp_before = target.hp;
    let err = apply_medicine_from_inventory(
        &data,
        &mut inv,
        actor_pet(),
        &mut target,
        "med_heal_c",
        &mut rng,
    )
    .unwrap_err();
    assert_eq!(err.error_code(), GameErrorCode::BattleMedicineLimitReached);
    assert_eq!(target.tracker.battle_used, 10);
    assert_eq!(target.hp, hp_before);
    assert_eq!(inv.count("med_heal_c"), 5); // Inventory atomically preserved!
}

#[test]
fn cleanse_seal_and_cleanse_debuff_are_strictly_separated_and_obey_resistance_curve() {
    let data = GameData::load_embedded().unwrap();
    let mut rng = DeterministicRng::new(2026_1103);

    let mut target = MedicineTargetState::new(target_hero(), 5_000, 2_000);
    target.hp = 3_000;
    target.statuses = vec![
        // Seals (ONLY removed by CleanseSeal)
        StatusEffectView { key: "seal_both".into(), remaining_turns: 2, value: 0 },
        StatusEffectView { key: "chaos".into(), remaining_turns: 2, value: 0 },
        // Non-seal debuffs (ONLY removed by CleanseDebuff)
        StatusEffectView { key: "burn".into(), remaining_turns: 2, value: 300 },
        StatusEffectView { key: "anti_heal".into(), remaining_turns: 2, value: 0 },
        StatusEffectView { key: "def_down_major".into(), remaining_turns: 3, value: 25 },
        StatusEffectView { key: "enemy_spd_down".into(), remaining_turns: 99, value: 10 },
        // Positive buffs (NEVER removed by either medicine)
        StatusEffectView { key: "shield".into(), remaining_turns: 2, value: 800 },
        StatusEffectView { key: "seal_immune".into(), remaining_turns: 1, value: 0 },
        StatusEffectView { key: "patk_pdef_up".into(), remaining_turns: 4, value: 15 },
    ];

    // 1st medicine this turn: CleanseSeal (100% guaranteed)
    let seal_out = apply_medicine(
        &data,
        actor_pet(),
        &mut target,
        "med_cleanse_seal_a",
        &mut rng,
    )
    .unwrap();
    assert!(seal_out.succeeded);
    assert_eq!(seal_out.reduction_pct, 0);
    assert_eq!(seal_out.removed_statuses, vec!["seal_both", "chaos"]);
    // All 4 debuffs + all 3 buffs MUST remain untouched!
    let keys_after_seal: Vec<&str> = target.statuses.iter().map(|s| s.key.as_str()).collect();
    assert_eq!(
        keys_after_seal,
        vec![
            "burn",
            "anti_heal",
            "def_down_major",
            "enemy_spd_down",
            "shield",
            "seal_immune",
            "patk_pdef_up"
        ]
    );

    // 2nd medicine this turn: CleanseDebuff (still 100% guaranteed)
    let debuff_out = apply_medicine(
        &data,
        actor_pet(),
        &mut target,
        "med_cleanse_debuff_a",
        &mut rng,
    )
    .unwrap();
    assert!(debuff_out.succeeded);
    assert_eq!(debuff_out.reduction_pct, 0);
    assert_eq!(
        debuff_out.removed_statuses,
        vec!["burn", "anti_heal", "def_down_major", "enemy_spd_down"]
    );
    // All 3 positive buffs MUST survive!
    let keys_after_debuff: Vec<&str> = target.statuses.iter().map(|s| s.key.as_str()).collect();
    assert_eq!(keys_after_debuff, vec!["shield", "seal_immune", "patk_pdef_up"]);

    // Verify probabilistic resistance curve on turn uses 3 (75%), 4 (50%), 5 (25%), 6 (0%)
    let trials = 4_000usize;
    for &(prior_turn_uses, expected_rate, med_id, status_key) in &[
        (2u8, 0.75f32, "med_cleanse_seal_c", "seal_magic_artifact_and_shred"),
        (3u8, 0.50f32, "med_cleanse_debuff_c", "burn"),
        (4u8, 0.25f32, "med_cleanse_seal_a", "seal_both"),
        (5u8, 0.00f32, "med_cleanse_debuff_a", "anti_heal"),
    ] {
        let mut successes = 0usize;
        for _ in 0..trials {
            let mut probe = MedicineTargetState::new(target_hero(), 4_000, 1_500);
            probe.tracker = BattleMedicineTracker {
                battle_used: prior_turn_uses,
                turn_used: prior_turn_uses,
            };
            probe.statuses.push(StatusEffectView {
                key: status_key.into(),
                remaining_turns: 2,
                value: 0,
            });
            let out = apply_medicine(&data, actor_pet(), &mut probe, med_id, &mut rng).unwrap();
            if out.succeeded {
                successes += 1;
                assert!(probe.statuses.is_empty());
            } else {
                assert_eq!(probe.statuses.len(), 1);
                assert_eq!(out.effective_value, 0);
            }
        }
        let observed = successes as f32 / trials as f32;
        if expected_rate == 0.0 {
            assert_eq!(successes, 0, "6th same-turn cleanse must strictly be 0%");
        } else {
            assert!(
                (observed - expected_rate).abs() < 0.03,
                "turn_use={} expected rate {}, got {:.4}",
                prior_turn_uses + 1,
                expected_rate,
                observed
            );
        }
    }
}

#[test]
fn revive_medicine_handles_defeated_targets_and_resistance_negation() {
    let data = GameData::load_embedded().unwrap();
    let mut rng = DeterministicRng::new(2026_1104);

    let mut fallen = MedicineTargetState::new(target_hero(), 5_000, 2_000);
    fallen.alive = false;
    fallen.hp = 0;

    // Non-revive medicines MUST reject defeated units without touching battle counter
    for non_revive in [
        "med_heal_c",
        "med_heal_a",
        "med_mp_a",
        "med_cleanse_seal_a",
        "med_cleanse_debuff_a",
    ] {
        let err =
            apply_medicine(&data, actor_pet(), &mut fallen, non_revive, &mut rng).unwrap_err();
        assert_eq!(err.error_code(), GameErrorCode::InvalidTarget);
        assert_eq!(fallen.tracker.battle_used, 0);
    }

    // S-grade 太初复生丹 revives defeated target on turn use 1 (1400 HP)
    let revived =
        apply_medicine(&data, actor_pet(), &mut fallen, "med_revive_s", &mut rng).unwrap();
    assert!(revived.succeeded);
    assert!(revived.revived);
    assert!(fallen.alive);
    assert_eq!(fallen.hp, 1400);
    assert!(revived
        .events
        .iter()
        .any(|e| matches!(e, BattleEvent::Revived { hp_restored: 1400, .. })));

    // If fallen again on 6th medicine in the same turn (100% resistance), revive fails
    fallen.alive = false;
    fallen.hp = 0;
    fallen.tracker.turn_used = 5;
    let resisted =
        apply_medicine(&data, actor_pet(), &mut fallen, "med_revive_s", &mut rng).unwrap();
    assert!(!resisted.succeeded);
    assert!(!resisted.revived);
    assert!(!fallen.alive);
    assert_eq!(fallen.hp, 0);
    assert_eq!(resisted.reduction_pct, 100);
}

#[test]
fn medicine_inventory_enforces_grade_a_plus_trading_redline() {
    let data = GameData::load_embedded().unwrap();
    let mut inv = MedicineInventory::new();
    inv.add(&data, "med_heal_c", 10).unwrap();
    inv.add(&data, "med_mp_c", 5).unwrap();
    inv.add(&data, "med_heal_a", 4).unwrap();
    inv.add(&data, "med_revive_s", 2).unwrap();

    assert!(!is_medicine_tradable(&data, "med_heal_c").unwrap());
    assert!(is_medicine_tradable(&data, "med_heal_a").unwrap());
    assert!(is_medicine_tradable(&data, "med_revive_s").unwrap());

    // C-grade trading strictly blocked; inventory unchanged
    let err = inv.take_for_trade(&data, "med_heal_c", 1).unwrap_err();
    assert_eq!(err.error_code(), GameErrorCode::GradeBelowATradeForbidden);
    assert_eq!(inv.count("med_heal_c"), 10);
    assert_eq!(
        assert_medicine_tradable(&data, "med_mp_c")
            .unwrap_err()
            .error_code(),
        GameErrorCode::GradeBelowATradeForbidden
    );

    // A/S-grade trading permitted
    assert_eq!(inv.take_for_trade(&data, "med_heal_a", 2).unwrap(), 2);
    assert_eq!(inv.take_for_trade(&data, "med_revive_s", 1).unwrap(), 1);

    let stacks = inv.to_stacks(&data);
    assert_eq!(stacks.len(), 4);
    assert!(stacks.iter().any(|s| s.medicine_id == "med_heal_c" && !s.tradable));
    assert!(stacks.iter().any(|s| s.medicine_id == "med_revive_s" && s.tradable));
}
