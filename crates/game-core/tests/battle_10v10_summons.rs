use game_core::{
    compute_character_base_stats, generate_pet, pet_slot_for_owner, BattleEngine, BattleInitState,
    BattleUnitInit, DeterministicRng, StatusEffect,
};
use game_data::{ClassId, GameData, Grade};
use shared_proto::{BattleContext, BattleEvent, BattleSide, GameErrorCode, TurnCommand, UnitRef};

fn uref(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn five_pet_roster(data: &GameData, seed: u64) -> Vec<game_core::PetInstance> {
    let mut rng = DeterministicRng::new(seed);
    let ids = [
        "pet_yunling",
        "pet_xuanjia_turtle",
        "pet_jiuwei_fox",
        "pet_cangyuan_chi",
        "pet_moyu_golem",
    ];
    ids.iter()
        .enumerate()
        .map(|(i, aid)| generate_pet(data, 900 + i as u64, aid, Grade::Yi, &mut rng).unwrap())
        .collect()
}

#[test]
fn starter_plus_four_resummons_total_five_and_sixth_or_dead_pet_rejected() {
    let data = GameData::load_embedded().unwrap();
    let a0 = uref(BattleSide::TeamA, 0);
    let a0_pet = pet_slot_for_owner(a0).unwrap();
    let b0 = uref(BattleSide::TeamB, 0);

    let mut hero_a = BattleUnitInit::hero(
        a0,
        "召灵使",
        ClassId::Jishi,
        "hero_xuancaie",
        compute_character_base_stats(&data, ClassId::Jishi).unwrap(),
    )
    .with_pet_roster(five_pet_roster(&data, 2026_1501));
    hero_a.stats.hp = 20_000;

    let mut enemy_b = BattleUnitInit::hero(
        b0,
        "清宠剑",
        ClassId::Tianjian,
        "hero_jianxiake",
        compute_character_base_stats(&data, ClassId::Tianjian).unwrap(),
    );
    enemy_b.stats.patk = 8_000; // guaranteed 1-shot on any front-row pet
    enemy_b.stats.spd = 900;
    enemy_b
        .initial_statuses
        .push(StatusEffect::new("perception", 99, 1)); // pierces 云灵团 stealth_opening

    let mut eng = BattleEngine::new(
        BattleInitState::new(
            1501,
            BattleContext::GuildWar {
                war_epoch: 1,
                map_id: "M06".into(),
            },
            42,
            vec![hero_a, enemy_b],
        ),
        &data,
    )
    .unwrap();

    // Starter pet (slot 0: 云灵团) auto-deployed at slot 5; summons_used == 1, remaining == 4
    assert_eq!(eng.unit(a0).unwrap().summons_used, 1);
    assert_eq!(eng.remaining_summons(&data, a0), 4);
    assert_eq!(eng.unit(a0_pet).unwrap().name, "云灵团");
    assert!(eng.unit(a0_pet).unwrap().alive);

    // Turn 1 (or 2 if blessed_revive triggers once): enemy kills starter pet (slot 0)
    let mut defeated_seen = false;
    for _ in 0..2 {
        if !eng.unit(a0_pet).unwrap().alive {
            break;
        }
        eng.submit_pair_commands(a0, TurnCommand::Defend, Some(TurnCommand::Defend))
            .unwrap();
        eng.submit_command(b0, TurnCommand::BasicAttack { target: a0_pet })
            .unwrap();
        let t1 = eng.resolve_turn(&data).unwrap();
        if t1
            .events
            .iter()
            .any(|e| matches!(e, BattleEvent::UnitDefeated { unit } if *unit == a0_pet))
        {
            defeated_seen = true;
            break;
        }
    }
    assert!(defeated_seen);
    assert!(!eng.unit(a0_pet).unwrap().alive);

    // Re-summoning already-defeated slot 0 MUST be strictly rejected (`PetAlreadyDefeated`)!
    assert_eq!(
        eng.validate_summon_pet(&data, a0, 0)
            .unwrap_err()
            .error_code(),
        GameErrorCode::PetAlreadyDefeated
    );

    // Summon remaining 4 pets (loadout slots 1, 2, 3, 4) across turns -> summons_used reaches 5/5
    let expected_names = ["玄甲灵龟", "九尾仙狐", "苍渊幼螭", "墨玉玄傀"];
    for (idx, expected_name) in expected_names.iter().enumerate() {
        let loadout_slot = (idx + 1) as u8;
        eng.submit_command(a0, TurnCommand::SummonPet { loadout_slot })
            .unwrap();
        eng.submit_command(b0, TurnCommand::Defend).unwrap();
        let res = eng.resolve_turn(&data).unwrap();
        let expected_used = (idx + 2) as u8;
        assert!(res.events.iter().any(|e| matches!(
            e,
            BattleEvent::PetSummoned {
                owner,
                pet_unit,
                pet_name,
                summons_used
            } if *owner == a0 && *pet_unit == a0_pet && pet_name == expected_name && *summons_used == expected_used
        )));
        assert_eq!(eng.unit(a0).unwrap().summons_used, expected_used);
        assert_eq!(eng.unit(a0_pet).unwrap().name, *expected_name);
        if *expected_name == "墨玉玄傀" {
            // Guardian shield trait grants opening absorbing shield!
            assert!(eng.unit(a0_pet).unwrap().shield > 0);
        }

        // Kill newly summoned pet (up to 2 strikes if blessed_revive triggers once)
        for _ in 0..2 {
            if !eng.unit(a0_pet).unwrap().alive {
                break;
            }
            eng.submit_pair_commands(a0, TurnCommand::Defend, Some(TurnCommand::Defend))
                .unwrap();
            eng.submit_command(b0, TurnCommand::BasicAttack { target: a0_pet })
                .unwrap();
            eng.resolve_turn(&data).unwrap();
        }
        assert!(!eng.unit(a0_pet).unwrap().alive);
    }

    assert_eq!(eng.unit(a0).unwrap().summons_used, 5);
    assert_eq!(eng.remaining_summons(&data, a0), 0);

    // Attempting a 6th summon MUST be rejected with BattleSummonLimitReached!
    assert_eq!(
        eng.validate_summon_pet(&data, a0, 1)
            .unwrap_err()
            .error_code(),
        GameErrorCode::BattleSummonLimitReached
    );
    eng.submit_command(a0, TurnCommand::SummonPet { loadout_slot: 1 })
        .unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();
    let t_cap = eng.resolve_turn(&data).unwrap();
    assert!(t_cap.events.iter().any(|e| matches!(
        e,
        BattleEvent::ActionSkipped { actor, reason }
        if *actor == a0 && reason.contains("BattleSummonLimitReached")
    )));
}

#[test]
fn twenty_carried_pets_allow_high_slot_summons_but_strictly_cap_battle_at_five() {
    let data = GameData::load_embedded().unwrap();
    assert_eq!(data.pets.max_loadout_slots, 20);
    assert_eq!(data.pets.max_battle_summons, 5);

    let a0 = uref(BattleSide::TeamA, 0);
    let a0_pet = pet_slot_for_owner(a0).unwrap();
    let b0 = uref(BattleSide::TeamB, 0);

    let mut rng = DeterministicRng::new(2026_2005);
    let archetypes = [
        "pet_yunling",
        "pet_xuanjia_turtle",
        "pet_jiuwei_fox",
        "pet_cangyuan_chi",
        "pet_moyu_golem",
    ];
    let carried_20: Vec<(u8, game_core::PetInstance)> = (0..20u8)
        .map(|slot| {
            let aid = archetypes[(slot as usize) % archetypes.len()];
            let mut pet = generate_pet(&data, 20_000 + slot as u64, aid, Grade::Yi, &mut rng).unwrap();
            pet.name = format!("携宠#{:02}", slot + 1);
            (slot, pet)
        })
        .collect();

    let mut hero_a = BattleUnitInit::hero(
        a0,
        "二十宠御灵师",
        ClassId::Jishi,
        "hero_xuancaie",
        compute_character_base_stats(&data, ClassId::Jishi).unwrap(),
    )
    .with_slotted_pet_roster(carried_20);
    hero_a.stats.hp = 30_000;

    let mut enemy_b = BattleUnitInit::hero(
        b0,
        "木桩试炼",
        ClassId::Tianjian,
        "hero_jianxiake",
        compute_character_base_stats(&data, ClassId::Tianjian).unwrap(),
    );
    enemy_b.stats.hp = 30_000;

    let mut eng = BattleEngine::new(
        BattleInitState::new(
            2005,
            BattleContext::GuildWar {
                war_epoch: 1,
                map_id: "M06".into(),
            },
            99,
            vec![hero_a, enemy_b],
        ),
        &data,
    )
    .unwrap();

    // All 20 carried pets enter battle; starter #0 auto-deploys as summon 1/5
    assert_eq!(eng.unit(a0).unwrap().pet_roster.len(), 20);
    assert_eq!(eng.unit(a0).unwrap().summons_used, 1);
    assert_eq!(eng.unit(a0_pet).unwrap().name, "携宠#01");

    // Player freely picks 4 tactical replacements from high carried slots (7, 12, 18, 19) -> total 5/5!
    for (step, slot) in [7u8, 12, 18, 19].into_iter().enumerate() {
        eng.submit_pair_commands(
            a0,
            TurnCommand::SummonPet { loadout_slot: slot },
            Some(TurnCommand::Defend),
        )
        .unwrap();
        eng.submit_command(b0, TurnCommand::Defend).unwrap();
        let res = eng.resolve_turn(&data).unwrap();
        let want_used = (step + 2) as u8;
        let want_name = format!("携宠#{:02}", slot + 1);
        assert!(
            res.events.iter().any(|e| matches!(
                e,
                BattleEvent::PetSummoned { owner, pet_name, summons_used, .. }
                if *owner == a0 && *pet_name == want_name && *summons_used == want_used
            )),
            "expected PetSummoned({want_name}, {want_used}), got events: {:?}",
            res.events
        );
        assert_eq!(eng.unit(a0_pet).unwrap().name, want_name);
    }

    assert_eq!(eng.unit(a0).unwrap().summons_used, 5);
    assert_eq!(eng.remaining_summons(&data, a0), 0);

    // Even though 15 carried pets (e.g. slot 15) are still alive & un-summoned, 6th summon MUST be rejected!
    assert_eq!(
        eng.validate_summon_pet(&data, a0, 15)
            .unwrap_err()
            .error_code(),
        GameErrorCode::BattleSummonLimitReached
    );
    // Out-of-bounds slot 20 (21st slot) MUST be rejected with PetLoadoutLimitReached!
    assert_eq!(
        eng.validate_summon_pet(&data, a0, 20)
            .unwrap_err()
            .error_code(),
        GameErrorCode::PetLoadoutLimitReached
    );
}

#[test]
fn active_healthy_pet_swap_replaces_front_row_unit_and_respects_same_turn_summon_wait() {
    let data = GameData::load_embedded().unwrap();
    let a0 = uref(BattleSide::TeamA, 0);
    let a0_pet = pet_slot_for_owner(a0).unwrap();
    let b0 = uref(BattleSide::TeamB, 0);

    let mut hero_a = BattleUnitInit::hero(
        a0,
        "换宠谋士",
        ClassId::Lingxu,
        "hero_lingxugong",
        compute_character_base_stats(&data, ClassId::Lingxu).unwrap(),
    )
    .with_pet_roster(five_pet_roster(&data, 2026_1502));
    hero_a.stats.spd = 900; // Master acts BEFORE starter pet!

    let enemy_b = BattleUnitInit::hero(
        b0,
        "木桩",
        ClassId::Jishi,
        "hero_xuancaie",
        compute_character_base_stats(&data, ClassId::Jishi).unwrap(),
    );
    let mut eng = BattleEngine::new(
        BattleInitState::new(
            1502,
            BattleContext::PvpWild { map_id: "M07".into() },
            77,
            vec![hero_a, enemy_b],
        ),
        &data,
    )
    .unwrap();

    assert_eq!(eng.unit(a0_pet).unwrap().name, "云灵团");
    assert!(eng.unit(a0_pet).unwrap().alive);

    // Master actively swaps healthy 云灵团 out for 玄甲灵龟 (slot 1) on Turn 1!
    eng.submit_pair_commands(
        a0,
        TurnCommand::SummonPet { loadout_slot: 1 },
        Some(TurnCommand::BasicAttack { target: b0 }),
    )
    .unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();
    let t1 = eng.resolve_turn(&data).unwrap();

    assert!(t1.events.iter().any(|e| matches!(
        e,
        BattleEvent::PetSummoned { pet_name, summons_used: 2, .. } if pet_name == "玄甲灵龟"
    )));
    assert_eq!(eng.unit(a0_pet).unwrap().name, "玄甲灵龟");
    // Newly swapped-in 玄甲灵龟 did NOT steal the recalled pet's queued attack on Turn 1!
    assert!(!t1
        .events
        .iter()
        .any(|e| matches!(e, BattleEvent::DamageDealt { actor, .. } if *actor == a0_pet)));

    // Turn 2: 玄甲灵龟 acts normally!
    eng.submit_pair_commands(
        a0,
        TurnCommand::Defend,
        Some(TurnCommand::BasicAttack { target: b0 }),
    )
    .unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();
    let t2 = eng.resolve_turn(&data).unwrap();
    assert!(t2
        .events
        .iter()
        .any(|e| matches!(e, BattleEvent::DamageDealt { actor, .. } if *actor == a0_pet)));
}

#[test]
fn speed_support_pet_cleanses_sealed_master_enabling_same_turn_cast() {
    let data = GameData::load_embedded().unwrap();
    let a0 = uref(BattleSide::TeamA, 0);
    let a0_pet = pet_slot_for_owner(a0).unwrap();
    let b0 = uref(BattleSide::TeamB, 0);

    // Master (Tianjian, spd ~324) starts SEALED (seal_both)
    let mut hero_a = BattleUnitInit::hero(
        a0,
        "剑客",
        ClassId::Tianjian,
        "hero_jianxiake",
        compute_character_base_stats(&data, ClassId::Tianjian).unwrap(),
    )
    .with_pet_roster(five_pet_roster(&data, 2026_1503)); // slot 0 = 云灵团 (spd ~550, swift_feed 1.20x!)
    hero_a.initial_statuses.push(StatusEffect::new("seal_both", 2, 0));

    let mut enemy_b = BattleUnitInit::hero(
        b0,
        "敌法",
        ClassId::Xuanlei,
        "hero_longtaizi",
        compute_character_base_stats(&data, ClassId::Xuanlei).unwrap(),
    );
    enemy_b.stats.hp = 10_000;

    let mut eng = BattleEngine::new(
        BattleInitState::new(
            1503,
            BattleContext::PvpWild { map_id: "M08".into() },
            88,
            vec![hero_a, enemy_b],
        ),
        &data,
    )
    .unwrap();

    // 云灵团 feeds 天醒解厄丹 to sealed master; master queues 破空孤星
    eng.submit_pair_commands(
        a0,
        TurnCommand::UseSkill {
            skill_id: "tianjian_pierce_star".into(),
            target: b0,
        },
        Some(TurnCommand::UseMedicine {
            medicine_id: "med_cleanse_seal_a".into(),
            target: a0,
        }),
    )
    .unwrap();
    eng.submit_command(b0, TurnCommand::Defend).unwrap();

    let res = eng.resolve_turn(&data).unwrap();
    // 云灵团 acted BEFORE master, cleansed seal_both, and master successfully cast 破空孤星 in Turn 1!
    let pet_pos = res.action_order.iter().position(|u| *u == a0_pet).unwrap();
    let master_pos = res.action_order.iter().position(|u| *u == a0).unwrap();
    assert!(pet_pos < master_pos, "swift 云灵团 must act before master");
    assert!(res.events.iter().any(|e| matches!(
        e,
        BattleEvent::StatusCleansed { actor, target, removed_keys }
        if *actor == a0_pet && *target == a0 && removed_keys.contains(&"seal_both".to_string())
    )));
    assert!(res.events.iter().any(|e| matches!(
        e,
        BattleEvent::SkillCast { actor, skill_id, .. }
        if *actor == a0 && skill_id == "tianjian_pierce_star"
    )));
    assert!(eng.unit(b0).unwrap().hp < 10_000);
}

#[test]
fn turtle_pet_last_speed_revive_prevents_corpse_camp_and_golem_protect_splits_damage() {
    let data = GameData::load_embedded().unwrap();
    let a0 = uref(BattleSide::TeamA, 0);
    let a0_pet = pet_slot_for_owner(a0).unwrap();
    let b0 = uref(BattleSide::TeamB, 0);

    let roster = five_pet_roster(&data, 2026_1504);
    let turtle = roster[1].clone(); // 玄甲灵龟 (spd ~135 — ultra slow!)
    let golem = roster[4].clone();  // 墨玉玄傀

    // 1. Fallen master + surviving slowest 玄甲灵龟 revives master AFTER fast enemy acts!
    let mut fallen_master = BattleUnitInit::hero(
        a0,
        "倒地主",
        ClassId::Xuanlei,
        "hero_longtaizi",
        compute_character_base_stats(&data, ClassId::Xuanlei).unwrap(),
    );
    fallen_master.initial_hp = Some(0); // dead at start of turn!
    let turtle_stats = turtle.compute_stats(&data).unwrap();
    let turtle_init = BattleUnitInit::pet(a0_pet, turtle.name.clone(), "pet_dahaigui", turtle_stats);

    let mut fast_enemy = BattleUnitInit::hero(
        b0,
        "守尸法",
        ClassId::Xuanlei,
        "hero_longtaizi",
        compute_character_base_stats(&data, ClassId::Xuanlei).unwrap(),
    );
    fast_enemy.stats.spd = 450; // way faster than turtle (~135)!

    let mut eng = BattleEngine::new(
        BattleInitState::new(
            1504,
            BattleContext::PvpWild { map_id: "M09".into() },
            99,
            vec![fallen_master, turtle_init, fast_enemy],
        ),
        &data,
    )
    .unwrap();

    // Enemy casts 九天玄雷 early; slowest 玄甲灵龟 feeds 太初复生丹 LAST -> master ends turn alive!
    eng.submit_command(
        a0_pet,
        TurnCommand::UseMedicine {
            medicine_id: "med_revive_s".into(),
            target: a0,
        },
    )
    .unwrap();
    eng.submit_command(
        b0,
        TurnCommand::UseSkill {
            skill_id: "xuanlei_sky_thunder".into(),
            target: a0_pet,
        },
    )
    .unwrap();
    let res = eng.resolve_turn(&data).unwrap();
    assert_eq!(res.action_order[0], b0);
    assert_eq!(*res.action_order.last().unwrap(), a0_pet);
    assert!(eng.unit(a0).unwrap().alive, "turtle last-speed revive must keep master alive!");
    assert_eq!(eng.unit(a0).unwrap().hp, 1400);

    // 2. 墨玉玄傀 protecting master splits 50% of enemy basic attack damage
    let master2 = BattleUnitInit::hero(
        a0,
        "被保主",
        ClassId::Lingxu,
        "hero_lingxugong",
        compute_character_base_stats(&data, ClassId::Lingxu).unwrap(),
    )
    .with_pet_roster(vec![golem]);
    let enemy2 = BattleUnitInit::hero(
        b0,
        "攻敌",
        ClassId::Tianjian,
        "hero_jianxiake",
        compute_character_base_stats(&data, ClassId::Tianjian).unwrap(),
    );
    let mut eng2 = BattleEngine::new(
        BattleInitState::new(
            1505,
            BattleContext::PvpWild { map_id: "M06".into() },
            105,
            vec![master2, enemy2],
        ),
        &data,
    )
    .unwrap();

    eng2.submit_pair_commands(
        a0,
        TurnCommand::Defend,
        Some(TurnCommand::Protect { ally: a0 }),
    )
    .unwrap();
    eng2.submit_command(b0, TurnCommand::BasicAttack { target: a0 })
        .unwrap();
    let r2 = eng2.resolve_turn(&data).unwrap();
    assert!(r2.events.iter().any(|e| matches!(
        e,
        BattleEvent::DamageDealt { target, protected_by: Some(prot), .. }
        if *target == a0 && *prot == a0_pet
    )));
}

#[test]
fn full_10v10_twenty_unit_battle_auto_deploys_and_resolves_deterministically() {
    let data = GameData::load_embedded().unwrap();
    let classes = [
        ClassId::Lingxu,
        ClassId::Tianjian,
        ClassId::Tianjian,
        ClassId::Xuanlei,
        ClassId::Jishi,
    ];

    let mut units = Vec::new();
    for (slot, &cid) in classes.iter().enumerate() {
        let stats = compute_character_base_stats(&data, cid).unwrap();
        let cls = data.class(cid).unwrap();
        units.push(
            BattleUnitInit::hero(
                uref(BattleSide::TeamA, slot as u8),
                format!("甲{}", cls.name),
                cid,
                cls.hero_asset_id.clone(),
                stats,
            )
            .with_pet_roster(five_pet_roster(&data, 100 + slot as u64)),
        );
        units.push(
            BattleUnitInit::hero(
                uref(BattleSide::TeamB, slot as u8),
                format!("乙{}", cls.name),
                cid,
                cls.hero_asset_id.clone(),
                stats,
            )
            .with_pet_roster(five_pet_roster(&data, 200 + slot as u64)),
        );
    }

    let init = BattleInitState::new(
        1010,
        BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M10".into(),
        },
        2026_1010,
        units,
    );

    let mut eng1 = BattleEngine::new(init.clone(), &data).unwrap();
    let mut eng2 = BattleEngine::new(init, &data).unwrap();
    // Auto-deployed 5 starter pets per side -> 20 total units on field!
    assert_eq!(eng1.snapshot().units.len(), 20);
    assert_eq!(eng1.snapshot().units.iter().filter(|u| u.is_pet).count(), 10);

    let r1 = eng1.resolve_turn(&data).unwrap();
    let r2 = eng2.resolve_turn(&data).unwrap();
    assert_eq!(r1, r2);
    assert_eq!(r1.action_order.len(), 20);
}
