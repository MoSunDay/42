use game_core::{
    compute_character_base_stats, generate_pet, replay_and_verify, ArtifactInstance,
    ArtifactLoadout, BattleEngine, BattleInitState, BattleRecorder, BattleReplay, BattleUnitInit,
    DeterministicRng,
};
use game_data::{ClassId, FormationPos, GameData, Grade, PartyEffectKind};
use shared_proto::{BattleContext, BattleEvent, BattleSide, TurnCommand, UnitRef};

fn make_hero(
    data: &GameData,
    side: BattleSide,
    slot: u8,
    class_id: ClassId,
    pos: FormationPos,
    effect: PartyEffectKind,
) -> BattleUnitInit {
    let mut stats = compute_character_base_stats(data, class_id).unwrap();
    stats.crit_pct = 0; // deterministic non-crit baseline for exact multiplier assertions
    BattleUnitInit::hero(
        UnitRef { side, slot },
        format!("{class_id:?}#{slot}"),
        class_id,
        "hero_jianxiake",
        stats,
    )
    .with_formation(pos, effect)
}

fn single_hit_damage(
    data: &GameData,
    attacker_class: ClassId,
    attacker_effect: PartyEffectKind,
    defender_effect: PartyEffectKind,
    cmd: TurnCommand,
    seed: u64,
) -> u32 {
    let a = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let b = UnitRef { side: BattleSide::TeamB, slot: 0 };
    let mut ua = make_hero(data, BattleSide::TeamA, 0, attacker_class, FormationPos::new(2, 0), attacker_effect);
    ua.initial_rage = 150;
    let mut load = ArtifactLoadout::new();
    let art = ArtifactInstance::new(data, 7001, "art_pojun_sword", Grade::Yi, 10).unwrap();
    load.equip(data, art, 0).unwrap();
    ua = ua.with_artifacts(load);
    let ub = make_hero(data, BattleSide::TeamB, 0, ClassId::Tianjian, FormationPos::new(2, 1), defender_effect);

    let init = BattleInitState::new(
        1,
        BattleContext::PvpWild { map_id: "M06".into() },
        seed,
        vec![ua, ub],
    );
    let mut engine = BattleEngine::new(init, data).unwrap();
    engine.submit_command(a, cmd).unwrap();
    engine.submit_command(b, TurnCommand::Defend).unwrap();
    let res = engine.resolve_turn(data).unwrap();
    res.events
        .iter()
        .filter_map(|e| match e {
            BattleEvent::DamageDealt { actor, target, amount, shield_absorbed, .. }
                if *actor == a && *target == b =>
            {
                Some(amount + shield_absorbed)
            }
            _ => None,
        })
        .sum()
}

#[test]
fn offense_and_damage_reduction_apply_exact_bidirectional_multipliers_without_reducing_healing() {
    let data = GameData::load_embedded().unwrap();
    let b_ref = UnitRef { side: BattleSide::TeamB, slot: 0 };

    // Verify across BasicAttack, Physical Skill, Magic Skill, and Offensive Artifact
    let cases = [
        (ClassId::Tianjian, TurnCommand::BasicAttack { target: b_ref }),
        (
            ClassId::Tianjian,
            TurnCommand::UseSkill { skill_id: "tianjian_triple_slash".into(), target: b_ref },
        ),
        (
            ClassId::Xuanlei,
            TurnCommand::UseSkill { skill_id: "xuanlei_chiyang_lotus".into(), target: b_ref },
        ),
        (
            ClassId::Tianjian,
            TurnCommand::UseArtifact { artifact_slot: 0, target: b_ref },
        ),
    ];

    for (class_id, cmd) in cases {
        let seed = 20261211;
        let base = single_hit_damage(&data, class_id, PartyEffectKind::Balanced, PartyEffectKind::Balanced, cmd.clone(), seed);
        let off_atk = single_hit_damage(&data, class_id, PartyEffectKind::Offense, PartyEffectKind::Balanced, cmd.clone(), seed);
        let off_def = single_hit_damage(&data, class_id, PartyEffectKind::Balanced, PartyEffectKind::Offense, cmd.clone(), seed);
        let dr_atk = single_hit_damage(&data, class_id, PartyEffectKind::DamageReduction, PartyEffectKind::Balanced, cmd.clone(), seed);
        let dr_def = single_hit_damage(&data, class_id, PartyEffectKind::Balanced, PartyEffectKind::DamageReduction, cmd.clone(), seed);

        assert!(base > 50, "baseline damage should be significant");
        let r_off_atk = off_atk as f32 / base as f32;
        let r_off_def = off_def as f32 / base as f32;
        let r_dr_atk = dr_atk as f32 / base as f32;
        let r_dr_def = dr_def as f32 / base as f32;

        assert!((r_off_atk - 1.15).abs() < 0.02, "Offense dealt ratio {r_off_atk:.3} != 1.15");
        assert!((r_off_def - 1.15).abs() < 0.02, "Offense taken ratio {r_off_def:.3} != 1.15");
        assert!((r_dr_atk - 0.85).abs() < 0.02, "DamageReduction dealt ratio {r_dr_atk:.3} != 0.85");
        assert!((r_dr_def - 0.85).abs() < 0.02, "DamageReduction taken ratio {r_dr_def:.3} != 0.85");
    }

    // DamageReduction MUST NOT reduce healing output ("减伤降低的是输出")
    let heal_with_effect = |effect: PartyEffectKind| -> u32 {
        let a = UnitRef { side: BattleSide::TeamA, slot: 0 };
        let b = UnitRef { side: BattleSide::TeamB, slot: 0 };
        let mut healer = make_hero(&data, BattleSide::TeamA, 0, ClassId::Jishi, FormationPos::new(1, 2), effect);
        healer.initial_hp = Some(500);
        let enemy = make_hero(&data, BattleSide::TeamB, 0, ClassId::Tianjian, FormationPos::new(2, 1), PartyEffectKind::Balanced);
        let init = BattleInitState::new(2, BattleContext::PvpWild { map_id: "M06".into() }, 999, vec![healer, enemy]);
        let mut engine = BattleEngine::new(init, &data).unwrap();
        engine.submit_command(a, TurnCommand::UseSkill { skill_id: "jishi_shield_heal".into(), target: a }).unwrap();
        engine.submit_command(b, TurnCommand::Defend).unwrap();
        let res = engine.resolve_turn(&data).unwrap();
        res.events.iter().filter_map(|e| match e {
            BattleEvent::Healed { actor, amount, .. } if *actor == a => Some(*amount),
            _ => None,
        }).sum()
    };
    let heal_bal = heal_with_effect(PartyEffectKind::Balanced);
    let heal_dr = heal_with_effect(PartyEffectKind::DamageReduction);
    assert!(heal_bal > 0);
    assert_eq!(heal_bal, heal_dr, "DamageReduction must not reduce healer output");
}

#[test]
fn speed_and_vitality_tradeoffs_deterministically_beat_jitter_and_scale_max_hp() {
    let data = GameData::load_embedded().unwrap();
    let base_stats = compute_character_base_stats(&data, ClassId::Lingxu).unwrap();
    let a = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let b = UnitRef { side: BattleSide::TeamB, slot: 0 };

    // 50 seeds: Speed hero ALWAYS acts before identical Balanced hero & scales HP by TOML hp_pct
    let spd_hp_mult = 1.0 + data.party_effect(PartyEffectKind::Speed).unwrap().hp_pct as f32 / 100.0;
    for seed in 1..=50u64 {
        let ua = make_hero(&data, BattleSide::TeamA, 0, ClassId::Lingxu, FormationPos::new(0, 0), PartyEffectKind::Speed);
        let ub = make_hero(&data, BattleSide::TeamB, 0, ClassId::Lingxu, FormationPos::new(0, 1), PartyEffectKind::Balanced);
        let mut eng = BattleEngine::new(
            BattleInitState::new(10 + seed, BattleContext::PvpWild { map_id: "M06".into() }, seed, vec![ua, ub]),
            &data,
        ).unwrap();
        assert_eq!(eng.unit(a).unwrap().stats.hp, ((base_stats.hp as f32) * spd_hp_mult).round() as u32);
        assert_eq!(eng.unit(a).unwrap().hp, eng.unit(a).unwrap().stats.hp);
        eng.submit_command(a, TurnCommand::BasicAttack { target: b }).unwrap();
        eng.submit_command(b, TurnCommand::BasicAttack { target: a }).unwrap();
        let res = eng.resolve_turn(&data).unwrap();
        assert_eq!(res.action_order[0], a, "Speed must beat Balanced on seed {seed}");
    }

    // 50 seeds: Vitality hero ALWAYS acts after identical Balanced hero & scales HP by TOML hp_pct
    let vit_hp_mult = 1.0 + data.party_effect(PartyEffectKind::Vitality).unwrap().hp_pct as f32 / 100.0;
    for seed in 101..=150u64 {
        let ua = make_hero(&data, BattleSide::TeamA, 0, ClassId::Lingxu, FormationPos::new(4, 2), PartyEffectKind::Vitality);
        let ub = make_hero(&data, BattleSide::TeamB, 0, ClassId::Lingxu, FormationPos::new(4, 1), PartyEffectKind::Balanced);
        let mut eng = BattleEngine::new(
            BattleInitState::new(100 + seed, BattleContext::PvpWild { map_id: "M06".into() }, seed, vec![ua, ub]),
            &data,
        ).unwrap();
        assert_eq!(eng.unit(a).unwrap().stats.hp, ((base_stats.hp as f32) * vit_hp_mult).round() as u32);
        assert_eq!(eng.unit(a).unwrap().hp, eng.unit(a).unwrap().stats.hp);
        eng.submit_command(a, TurnCommand::BasicAttack { target: b }).unwrap();
        eng.submit_command(b, TurnCommand::BasicAttack { target: a }).unwrap();
        let res = eng.resolve_turn(&data).unwrap();
        assert_eq!(res.action_order[0], b, "Balanced must act before Vitality on seed {seed}");
    }
}

#[test]
fn pets_follow_owner_position_and_remain_100_percent_immune_to_party_effects() {
    let data = GameData::load_embedded().unwrap();
    let mut rng = DeterministicRng::new(777);
    let pet_0 = generate_pet(&data, 8001, "pet_cangyuan_chi", Grade::Yi, &mut rng).unwrap();
    let pet_1 = generate_pet(&data, 8002, "pet_yunling", Grade::Yi, &mut rng).unwrap();

    let run_pet_check = |owner_effect: PartyEffectKind, custom_pos: FormationPos| {
        let a = UnitRef { side: BattleSide::TeamA, slot: 0 };
        let pet_a = UnitRef { side: BattleSide::TeamA, slot: 5 };
        let b = UnitRef { side: BattleSide::TeamB, slot: 0 };
        let ua = make_hero(&data, BattleSide::TeamA, 0, ClassId::Tianjian, custom_pos, owner_effect)
            .with_pet_roster(vec![pet_0.clone(), pet_1.clone()]);
        let ub = make_hero(&data, BattleSide::TeamB, 0, ClassId::Tianjian, FormationPos::new(2, 1), PartyEffectKind::Balanced);

        let mut eng = BattleEngine::new(
            BattleInitState::new(500, BattleContext::PvpWild { map_id: "M06".into() }, 4242, vec![ua, ub]),
            &data,
        ).unwrap();
        let starter_pet = eng.unit(pet_a).expect("starter pet auto-deployed");
        assert_eq!(starter_pet.formation_pos, custom_pos, "starter pet must follow owner position");
        assert_eq!(starter_pet.party_effect, PartyEffectKind::Balanced);
        let starter_hp = starter_pet.stats.hp;
        let starter_spd = starter_pet.stats.spd;

        // Turn 1: pet attacks enemy (must deal identical damage regardless of owner's party effect)
        eng.submit_command(a, TurnCommand::Defend).unwrap();
        eng.submit_command(pet_a, TurnCommand::BasicAttack { target: b }).unwrap();
        eng.submit_command(b, TurnCommand::BasicAttack { target: pet_a }).unwrap();
        let t1 = eng.resolve_turn(&data).unwrap();
        let pet_dmg_dealt: u32 = t1.events.iter().filter_map(|e| match e {
            BattleEvent::DamageDealt { actor, target, amount, shield_absorbed, .. }
                if *actor == pet_a && *target == b => Some(amount + shield_absorbed),
            _ => None,
        }).sum();
        let pet_dmg_taken: u32 = t1.events.iter().filter_map(|e| match e {
            BattleEvent::DamageDealt { actor, target, amount, shield_absorbed, .. }
                if *actor == b && *target == pet_a => Some(amount + shield_absorbed),
            _ => None,
        }).sum();

        // Turn 2: swap to replacement pet in loadout slot 1 -> must also inherit owner's custom_pos & Balanced
        eng.submit_command(a, TurnCommand::SummonPet { loadout_slot: 1 }).unwrap();
        eng.submit_command(b, TurnCommand::Defend).unwrap();
        let _ = eng.resolve_turn(&data).unwrap();
        let swapped_pet = eng.unit(pet_a).expect("swapped pet");
        assert_eq!(swapped_pet.formation_pos, custom_pos, "swapped pet must also follow owner position");
        assert_eq!(swapped_pet.party_effect, PartyEffectKind::Balanced);

        (starter_hp, starter_spd, pet_dmg_dealt, pet_dmg_taken, swapped_pet.stats.hp, swapped_pet.stats.spd)
    };

    let custom_pos = FormationPos::new(3, 0);
    let baseline = run_pet_check(PartyEffectKind::Balanced, custom_pos);
    for effect in [
        PartyEffectKind::Offense,
        PartyEffectKind::DamageReduction,
        PartyEffectKind::Speed,
        PartyEffectKind::Vitality,
    ] {
        assert_eq!(
            run_pet_check(effect, custom_pos),
            baseline,
            "pet stats and damage must be 100% invariant when owner chooses {:?}",
            effect
        );
    }
}

#[test]
fn five_same_effects_free_formation_and_replay_verification_detect_tampering() {
    let data = GameData::load_embedded().unwrap();
    let pos_a = [
        FormationPos::new(2, 0),
        FormationPos::new(1, 1),
        FormationPos::new(3, 1),
        FormationPos::new(0, 2),
        FormationPos::new(4, 2),
    ];
    let pos_b = [
        FormationPos::new(0, 0),
        FormationPos::new(4, 0),
        FormationPos::new(1, 1),
        FormationPos::new(3, 1),
        FormationPos::new(2, 2),
    ];
    let classes = [ClassId::Lingxu, ClassId::Tianjian, ClassId::Xuanlei, ClassId::Jishi, ClassId::Tianjian];

    let mut units = Vec::new();
    for slot in 0..5u8 {
        // TeamA: all 5 members choose Offense (valid duplicate effect!)
        units.push(make_hero(&data, BattleSide::TeamA, slot, classes[slot as usize], pos_a[slot as usize], PartyEffectKind::Offense));
        // TeamB: all 5 members choose DamageReduction
        units.push(make_hero(&data, BattleSide::TeamB, slot, classes[slot as usize], pos_b[slot as usize], PartyEffectKind::DamageReduction));
    }

    let init = BattleInitState::new(
        9001,
        BattleContext::GuildWar { war_epoch: 1, map_id: "M06".into() },
        20269001,
        units,
    );
    let mut rec = BattleRecorder::new(init, &data).unwrap();
    let snap = rec.engine().snapshot();
    for slot in 0..5u8 {
        let ua = snap.units.iter().find(|u| u.unit_ref == UnitRef { side: BattleSide::TeamA, slot }).unwrap();
        assert_eq!(ua.formation_pos, pos_a[slot as usize]);
        assert_eq!(ua.party_effect, PartyEffectKind::Offense);
        let ub = snap.units.iter().find(|u| u.unit_ref == UnitRef { side: BattleSide::TeamB, slot }).unwrap();
        assert_eq!(ub.formation_pos, pos_b[slot as usize]);
        assert_eq!(ub.party_effect, PartyEffectKind::DamageReduction);
    }

    // Play 2 deterministic turns
    for _ in 0..2 {
        for slot in 0..5u8 {
            let a = UnitRef { side: BattleSide::TeamA, slot };
            let b = UnitRef { side: BattleSide::TeamB, slot };
            if rec.engine().unit(a).is_some_and(|u| u.alive) {
                let _ = rec.submit_command(a, TurnCommand::BasicAttack { target: UnitRef { side: BattleSide::TeamB, slot: 0 } });
            }
            if rec.engine().unit(b).is_some_and(|u| u.alive) {
                let _ = rec.submit_command(b, TurnCommand::BasicAttack { target: UnitRef { side: BattleSide::TeamA, slot: 0 } });
            }
        }
        let _ = rec.resolve_turn(&data).unwrap();
    }

    let replay = rec.finalize();
    let raw = replay.to_bytes().unwrap();
    let decoded = BattleReplay::from_bytes(&raw).unwrap();
    replay_and_verify(&decoded, &data).expect("replay with custom formation & 5 effects must verify 100%");

    // Tampering party_effect MUST fail verification
    let mut tampered_effect = decoded.clone();
    tampered_effect.init_state.units[0].party_effect = PartyEffectKind::Balanced;
    assert!(replay_and_verify(&tampered_effect, &data).is_err(), "tampering party_effect must fail replay verification");

    // Tampering formation_pos MUST fail verification
    let mut tampered_pos = decoded;
    tampered_pos.init_state.units[0].formation_pos = Some(FormationPos::new(4, 2));
    assert!(replay_and_verify(&tampered_pos, &data).is_err(), "tampering formation_pos must fail replay verification");
}
