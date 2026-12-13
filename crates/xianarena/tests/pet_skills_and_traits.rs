use game_ai::{CombatProfile, StrategyConfig, TeamDecisionPlanner};
use game_core::{
    compute_character_base_stats, generate_pet, pet_slot_for_owner, replay_and_verify,
    BattleEngine, BattleInitState, BattleRecorder, BattleUnitInit, DeterministicRng, StatusEffect,
};
use game_data::{ClassId, GameData, Grade};
use shared_proto::{BattleContext, BattleEvent, BattleSide, TurnCommand, UnitRef};
use xianarena::mechanics::{audit_pet_mechanics, CANONICAL_PET_TRAITS};

fn uref(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn make_hero(
    data: &GameData,
    side: BattleSide,
    slot: u8,
    class_id: ClassId,
    name: &str,
) -> BattleUnitInit {
    let cls = data.class(class_id).unwrap();
    BattleUnitInit::hero(
        uref(side, slot),
        name,
        class_id,
        cls.hero_asset_id.clone(),
        compute_character_base_stats(data, class_id).unwrap(),
    )
}

#[test]
fn pet_mechanics_catalog_covers_all_15_traits_and_10_active_skills() {
    let data = GameData::load_embedded().expect("GameData redlines must pass");
    let cat = audit_pet_mechanics(&data).expect("pet mechanics audit must pass");
    assert_eq!(cat.pet_archetypes, 32);
    assert_eq!(cat.pet_active_skills, 10);
    assert_eq!(cat.declared_pet_traits, 15);
    assert_eq!(cat.canonical_pet_traits, CANONICAL_PET_TRAITS.len());
    assert_eq!(cat.canonical_pet_traits, 15);
}

#[test]
fn stealth_opening_blocks_non_perception_attacks_while_perception_fox_pierces_and_support_preserves_stealth() {
    let data = GameData::load_embedded().unwrap();
    let mut rng = DeterministicRng::new(2026_0101);
    let yunling = generate_pet(&data, 1, "pet_yunling", Grade::Yi, &mut rng).unwrap();
    let fox = generate_pet(&data, 2, "pet_jiuwei_fox", Grade::Yi, &mut rng).unwrap();

    let a0 = uref(BattleSide::TeamA, 0);
    let a0_pet = pet_slot_for_owner(a0).unwrap();
    let b0 = uref(BattleSide::TeamB, 0);
    let b0_pet = pet_slot_for_owner(b0).unwrap();

    let mut hero_a = make_hero(&data, BattleSide::TeamA, 0, ClassId::Tianjian, "甲天剑")
        .with_pet_roster(vec![yunling]);
    hero_a.initial_statuses.push(StatusEffect::new("seal_both", 2, 0));

    let mut hero_b = make_hero(&data, BattleSide::TeamB, 0, ClassId::Tianjian, "乙天剑")
        .with_pet_roster(vec![fox]);
    hero_b.stats.spd = 900;

    let mut eng = BattleEngine::new(
        BattleInitState::new(
            1001,
            BattleContext::PvpWild { map_id: "M06".into() },
            101,
            vec![hero_a, hero_b],
        ),
        &data,
    )
    .unwrap();

    // 云灵团 deploys stealthed (`stealth_opening`)
    assert!(eng.unit(a0_pet).unwrap().is_stealthed());
    assert!(eng.unit(b0_pet).unwrap().has_perception());

    // Turn 1:
    // - 乙天剑 (no perception) tries to basic-attack stealthed 云灵团 -> redirected to 甲天剑!
    // - 云灵团 casts 灵风净涤 on sealed 甲天剑 -> cleanses without spending medicine AND preserves stealth!
    // - 九尾仙狐 (has perception) casts 九幽业炎 on stealthed 云灵团 -> pierces stealth and deals damage!
    eng.submit_pair_commands(
        a0,
        TurnCommand::Defend,
        Some(TurnCommand::UseSkill {
            skill_id: "pet_yunling_swift_cleanse".into(),
            target: a0,
        }),
    )
    .unwrap();
    eng.submit_pair_commands(
        b0,
        TurnCommand::BasicAttack { target: a0_pet },
        Some(TurnCommand::UseSkill {
            skill_id: "pet_fox_soul_sear".into(),
            target: a0_pet,
        }),
    )
    .unwrap();

    let r1 = eng.resolve_turn(&data).unwrap();
    // 1. 乙天剑's attack did NOT hit stealthed 云灵团; it redirected to 甲天剑
    assert!(r1.events.iter().any(|e| matches!(
        e,
        BattleEvent::DamageDealt { actor, target, .. } if *actor == b0 && *target == a0
    )));
    assert!(!r1.events.iter().any(|e| matches!(
        e,
        BattleEvent::DamageDealt { actor, target, .. } if *actor == b0 && *target == a0_pet
    )));
    // 2. 云灵团 cleansed 甲天剑 without consuming medicine AND still has stealth (1 turn remaining)
    assert!(r1.events.iter().any(|e| matches!(
        e,
        BattleEvent::StatusCleansed { actor, target, removed_keys }
        if *actor == a0_pet && *target == a0 && removed_keys.contains(&"seal_both".to_string())
    )));
    assert_eq!(eng.unit(a0).unwrap().medicine_tracker.battle_used, 0);
    assert!(eng.unit(a0_pet).unwrap().is_stealthed());
    // 3. 九尾仙狐 (perception) pierced stealth and damaged 云灵团 + applied burn!
    assert!(r1.events.iter().any(|e| matches!(
        e,
        BattleEvent::DamageDealt { actor, target, amount, .. }
        if *actor == b0_pet && *target == a0_pet && *amount > 0
    )));
    assert!(r1.events.iter().any(|e| matches!(
        e,
        BattleEvent::StatusApplied { actor, target, status_key, .. }
        if *actor == b0_pet && *target == a0_pet && status_key == "burn"
    )));
    // 4. Cooldown on pet_yunling_swift_cleanse blocks immediate turn-2 recast
    eng.submit_pair_commands(
        a0,
        TurnCommand::Defend,
        Some(TurnCommand::UseSkill {
            skill_id: "pet_yunling_swift_cleanse".into(),
            target: a0,
        }),
    )
    .unwrap();
    eng.submit_pair_commands(b0, TurnCommand::Defend, Some(TurnCommand::Defend))
        .unwrap();
    let r2 = eng.resolve_turn(&data).unwrap();
    assert!(r2.events.iter().any(|e| matches!(
        e,
        BattleEvent::ActionSkipped { actor, reason }
        if *actor == a0_pet && reason == "skill_on_cooldown:pet_yunling_swift_cleanse"
    )));

    // 5. Offensive BasicAttack by stealthed pet breaks its own stealth immediately
    let mut eng_brk = BattleEngine::new(
        BattleInitState::new(
            1002,
            BattleContext::PvpWild { map_id: "M06".into() },
            202,
            vec![
                make_hero(&data, BattleSide::TeamA, 0, ClassId::Lingxu, "甲")
                    .with_pet_roster(vec![generate_pet(&data, 9, "pet_yunling", Grade::Yi, &mut rng).unwrap()]),
                make_hero(&data, BattleSide::TeamB, 0, ClassId::Jishi, "乙"),
            ],
        ),
        &data,
    )
    .unwrap();
    assert!(eng_brk.unit(a0_pet).unwrap().is_stealthed());
    eng_brk
        .submit_pair_commands(
            a0,
            TurnCommand::Defend,
            Some(TurnCommand::BasicAttack { target: b0 }),
        )
        .unwrap();
    eng_brk.submit_command(b0, TurnCommand::Defend).unwrap();
    eng_brk.resolve_turn(&data).unwrap();
    assert!(!eng_brk.unit(a0_pet).unwrap().is_stealthed());
}

#[test]
fn iron_shell_reduces_physical_damage_and_turtle_taunt_redirects_single_target_attacks() {
    let data = GameData::load_embedded().unwrap();
    let mut rng = DeterministicRng::new(2026_0102);
    let turtle = generate_pet(&data, 10, "pet_xuanjia_turtle", Grade::Yi, &mut rng).unwrap();
    let turtle_stats = turtle.compute_stats(&data).unwrap();

    // 1. Compare identical stats WITH iron_shell vs WITHOUT iron_shell under identical seed
    let a0 = uref(BattleSide::TeamA, 0);
    let b0 = uref(BattleSide::TeamB, 0);
    let make_case = |with_iron_shell: bool| -> u32 {
        let mut attacker = make_hero(&data, BattleSide::TeamA, 0, ClassId::Tianjian, "攻");
        attacker.stats.crit_pct = 0;
        let defender = BattleUnitInit::pet(b0, "受击龟", "pet_dahaigui", turtle_stats)
            .with_pet_meta(
                "pet_xuanjia_turtle",
                if with_iron_shell {
                    vec!["iron_shell".into()]
                } else {
                    vec![]
                },
            );
        let mut eng = BattleEngine::new(
            BattleInitState::new(
                1003,
                BattleContext::PvpWild { map_id: "M06".into() },
                555,
                vec![attacker, defender],
            ),
            &data,
        )
        .unwrap();
        eng.submit_command(a0, TurnCommand::BasicAttack { target: b0 })
            .unwrap();
        eng.submit_command(b0, TurnCommand::Defend).unwrap();
        let r = eng.resolve_turn(&data).unwrap();
        r.events
            .iter()
            .find_map(|e| match e {
                BattleEvent::DamageDealt { amount, .. } => Some(*amount),
                _ => None,
            })
            .unwrap()
    };
    let dmg_plain = make_case(false);
    let dmg_iron = make_case(true);
    assert!(
        dmg_iron < dmg_plain,
        "iron_shell ({dmg_iron}) must strictly mitigate physical damage vs plain ({dmg_plain})"
    );

    // 2. Turtle casts 不动如山 (`pet_turtle_fortify_taunt`) -> redirects enemy single-target strike off hero!
    let a0_pet = pet_slot_for_owner(a0).unwrap();
    let mut hero_a = make_hero(&data, BattleSide::TeamA, 0, ClassId::Xuanlei, "脆法")
        .with_pet_roster(vec![turtle]);
    hero_a.stats.spd = 200;
    let mut enemy_b = make_hero(&data, BattleSide::TeamB, 0, ClassId::Tianjian, "点杀剑");
    enemy_b.stats.spd = 120; // slower than turtle's 1.40x taunt speed!
    let mut eng2 = BattleEngine::new(
        BattleInitState::new(
            1004,
            BattleContext::PvpWild { map_id: "M06".into() },
            777,
            vec![hero_a, enemy_b],
        ),
        &data,
    )
    .unwrap();
    eng2.submit_pair_commands(
        a0,
        TurnCommand::Defend,
        Some(TurnCommand::UseSkill {
            skill_id: "pet_turtle_fortify_taunt".into(),
            target: a0_pet,
        }),
    )
    .unwrap();
    eng2.submit_command(
        b0,
        TurnCommand::UseSkill {
            skill_id: "tianjian_pierce_star".into(),
            target: a0,
        },
    )
    .unwrap();
    let res = eng2.resolve_turn(&data).unwrap();
    assert!(res.events.iter().any(|e| matches!(
        e,
        BattleEvent::DamageDealt { actor, target, .. } if *actor == b0 && *target == a0_pet
    )));
    assert!(!res.events.iter().any(|e| matches!(
        e,
        BattleEvent::DamageDealt { actor, target, .. } if *actor == b0 && *target == a0
    )));
}

#[test]
fn blessed_revive_and_double_strike_trigger_deterministically_with_expected_rates() {
    let data = GameData::load_embedded().unwrap();
    let mut rng = DeterministicRng::new(2026_0103);
    let turtle = generate_pet(&data, 20, "pet_xuanjia_turtle", Grade::Yi, &mut rng).unwrap();
    let chi = generate_pet(&data, 21, "pet_cangyuan_chi", Grade::Yi, &mut rng).unwrap();
    let turtle_stats = turtle.compute_stats(&data).unwrap();
    let chi_stats = chi.compute_stats(&data).unwrap();

    // 1. Blessed revive (`blessed_revive_med` = 25% -> 55% HP, max once per deployment)
    let a0 = uref(BattleSide::TeamA, 0);
    let b0 = uref(BattleSide::TeamB, 0);
    let mut revives = 0usize;
    let trials = 200usize;
    for seed in 1..=(trials as u64) {
        let mut killer = make_hero(&data, BattleSide::TeamA, 0, ClassId::Tianjian, "斩");
        killer.stats.patk = 9000;
        let def = BattleUnitInit::pet(b0, "神佑龟", "pet_dahaigui", turtle_stats)
            .with_pet_meta("pet_xuanjia_turtle", vec!["blessed_revive_med".into()]);
        let mut eng = BattleEngine::new(
            BattleInitState::new(
                seed,
                BattleContext::PvpWild { map_id: "M06".into() },
                seed * 97,
                vec![killer, def],
            ),
            &data,
        )
        .unwrap();
        eng.submit_command(a0, TurnCommand::BasicAttack { target: b0 })
            .unwrap();
        eng.submit_command(b0, TurnCommand::Defend).unwrap();
        let r = eng.resolve_turn(&data).unwrap();
        if r.events.iter().any(|e| matches!(e, BattleEvent::Revived { target, .. } if *target == b0))
        {
            revives += 1;
            assert!(eng.unit(b0).unwrap().alive);
            assert!(!eng.unit(b0).unwrap().pet_blessed_revive_available);
        }
    }
    assert!(
        (28..=78).contains(&revives),
        "expected ~25% blessed_revive_med triggers out of {trials}, got {revives}"
    );

    // 2. Double strike (`double_strike` = 35% second basic attack hit)
    let mut doubles = 0usize;
    for seed in 1..=(trials as u64) {
        let atk = BattleUnitInit::pet(a0, "连击螭", "pet_xiaoshenlong", chi_stats)
            .with_pet_meta("pet_cangyuan_chi", vec!["double_strike".into(), "vampiric".into()]);
        let mut dummy = make_hero(&data, BattleSide::TeamB, 0, ClassId::Jishi, "木桩");
        dummy.stats.hp = 20_000;
        let mut eng = BattleEngine::new(
            BattleInitState::new(
                seed + 1000,
                BattleContext::PvpWild { map_id: "M06".into() },
                seed * 131,
                vec![atk, dummy],
            ),
            &data,
        )
        .unwrap();
        eng.submit_command(a0, TurnCommand::BasicAttack { target: b0 })
            .unwrap();
        eng.submit_command(b0, TurnCommand::Defend).unwrap();
        let r = eng.resolve_turn(&data).unwrap();
        let hits = r
            .events
            .iter()
            .filter(|e| matches!(e, BattleEvent::DamageDealt { actor, target, .. } if *actor == a0 && *target == b0))
            .count();
        assert!(hits == 1 || hits == 2);
        if hits == 2 {
            doubles += 1;
        }
    }
    assert!(
        (45..=100).contains(&doubles),
        "expected ~35% double_strike triggers out of {trials}, got {doubles}"
    );
}

#[test]
fn all_ten_pet_active_skills_execute_cleanly_with_expected_effects() {
    let data = GameData::load_embedded().unwrap();
    let mut rng = DeterministicRng::new(2026_0104);
    let a0 = uref(BattleSide::TeamA, 0);
    let a0_pet = pet_slot_for_owner(a0).unwrap();
    let b0 = uref(BattleSide::TeamB, 0);

    for arch in &data.pets.archetypes {
        for ps in &arch.active_skills {
            let pet = generate_pet(&data, 500, &arch.id, Grade::Yi, &mut rng).unwrap();
            let mut hero_a = make_hero(&data, BattleSide::TeamA, 0, ClassId::Tianjian, "主")
                .with_pet_roster(vec![pet]);
            hero_a.initial_hp = Some(hero_a.stats.hp / 2);
            hero_a
                .initial_statuses
                .push(StatusEffect::new("seal_both", 2, 0));

            let mut enemy_b = make_hero(&data, BattleSide::TeamB, 0, ClassId::Jishi, "敌");
            enemy_b.stats.hp = 15_000;
            let mut enemy_b1 = make_hero(&data, BattleSide::TeamB, 1, ClassId::Xuanlei, "敌二");
            enemy_b1.stats.hp = 15_000;

            let mut eng = BattleEngine::new(
                BattleInitState::new(
                    2000,
                    BattleContext::GuildWar {
                        war_epoch: 1,
                        map_id: "M06".into(),
                    },
                    888,
                    vec![hero_a, enemy_b, enemy_b1],
                ),
                &data,
            )
            .unwrap();

            let target = match ps.target {
                game_data::TargetScope::SelfOnly => a0_pet,
                game_data::TargetScope::AllySingle
                | game_data::TargetScope::AllyMulti
                | game_data::TargetScope::AllyAll => a0,
                _ => b0,
            };

            eng.submit_pair_commands(
                a0,
                TurnCommand::Defend,
                Some(TurnCommand::UseSkill {
                    skill_id: ps.id.clone(),
                    target,
                }),
            )
            .unwrap();
            eng.submit_command(b0, TurnCommand::Defend).unwrap();
            eng.submit_command(uref(BattleSide::TeamB, 1), TurnCommand::Defend)
                .unwrap();

            let r = eng.resolve_turn(&data).unwrap();
            assert!(
                r.events.iter().any(|e| matches!(
                    e,
                    BattleEvent::SkillCast { actor, skill_id, mp_spent }
                    if *actor == a0_pet && skill_id == &ps.id && *mp_spent == ps.mp_cost
                )),
                "pet skill {} failed to cast cleanly: {:?}",
                ps.id,
                r.events
            );
            if ps.cooldown_turns > 0 {
                assert_eq!(
                    eng.unit(a0_pet).unwrap().skill_cooldown(&ps.id),
                    ps.cooldown_turns,
                    "cooldown for {} must tick from cd+1 down to cd after turn 1",
                    ps.id
                );
            }
        }
    }
}

#[test]
fn full_10v10_ai_battle_casts_pet_skills_and_passes_sha256_replay_verification() {
    let data = GameData::load_embedded().unwrap();
    let mut rng = DeterministicRng::new(2026_0105);
    let classes = [
        ClassId::Lingxu,
        ClassId::Tianjian,
        ClassId::Xuanlei,
        ClassId::Jishi,
        ClassId::Tianjian,
    ];
    let starter_pets = [
        "pet_yunling",
        "pet_cangyuan_chi",
        "pet_jiuwei_fox",
        "pet_xuanjia_turtle",
        "pet_moyu_golem",
    ];

    let mut units = Vec::new();
    for (slot, &cid) in classes.iter().enumerate() {
        let pet_a = generate_pet(&data, 100 + slot as u64, starter_pets[slot], Grade::Yi, &mut rng)
            .unwrap();
        let pet_b = generate_pet(&data, 200 + slot as u64, starter_pets[slot], Grade::Yi, &mut rng)
            .unwrap();
        units.push(
            make_hero(&data, BattleSide::TeamA, slot as u8, cid, &format!("甲{slot}"))
                .with_pet_roster(vec![pet_a]),
        );
        units.push(
            make_hero(&data, BattleSide::TeamB, slot as u8, cid, &format!("乙{slot}"))
                .with_pet_roster(vec![pet_b]),
        );
    }

    let mut init = BattleInitState::new(
        9001,
        BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M10".into(),
        },
        2026_9001,
        units,
    );
    init.max_turns = 12;

    let mut rec = BattleRecorder::new(init, &data).unwrap();
    let strat = StrategyConfig::from_profile(CombatProfile::GuildWarAllIn);
    let mut pet_skills_cast = 0usize;

    for _ in 0..12 {
        if rec.engine().is_finished() {
            break;
        }
        for side in [BattleSide::TeamA, BattleSide::TeamB] {
            let plan = TeamDecisionPlanner::decide_team_turn_with_strategy(
                rec.engine(),
                &data,
                side,
                &strat,
            );
            for (u, act) in plan.decisions {
                let _ = rec.submit_command(u, act.command);
            }
        }
        let res = rec.resolve_turn(&data).unwrap();
        for ev in &res.events {
            if let BattleEvent::SkillCast { actor, skill_id, .. } = ev {
                if actor.slot >= 5 && data.pet_skill(skill_id).is_some() {
                    pet_skills_cast += 1;
                }
            }
        }
        if res.finished {
            break;
        }
    }

    assert!(
        pet_skills_cast > 0,
        "game-ai must actively cast pet active skills in 10v10 battles"
    );

    let replay = rec.finalize();
    let bytes = replay.to_bytes().unwrap();
    let decoded = game_core::BattleReplay::from_bytes(&bytes).unwrap();
    let summary = replay_and_verify(&decoded, &data).expect("10v10 pet-skill replay SHA-256 must verify");
    assert_eq!(summary.final_digest, replay.final_digest);
}
