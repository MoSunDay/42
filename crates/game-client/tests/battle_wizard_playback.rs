use game_client::{AssetCatalog, BattleClientState};
use game_core::{compute_character_base_stats, BattleEngine, BattleInitState, BattleUnitInit};
use game_data::{ClassId, GameData};
use shared_proto::{BattleContext, BattleSide, ServerMsg, TurnCommand, UnitRef};

#[test]
fn battle_client_per_unit_wizard_99s_timer_and_progressive_playback() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let hero_ref = UnitRef {
        side: BattleSide::TeamA,
        slot: 0,
    };
    let ally_ref = UnitRef {
        side: BattleSide::TeamA,
        slot: 1,
    };
    let pet_ref = UnitRef {
        side: BattleSide::TeamA,
        slot: 5,
    };
    let enemy_ref = UnitRef {
        side: BattleSide::TeamB,
        slot: 0,
    };

    let mut u_hero = BattleUnitInit::hero(
        hero_ref,
        "青云剑尊",
        ClassId::Tianjian,
        "hero_jianxiake",
        compute_character_base_stats(&data, ClassId::Tianjian).unwrap(),
    );
    u_hero.initial_rage = 50;
    let u_ally = BattleUnitInit::hero(
        ally_ref,
        "青云师妹",
        ClassId::Jishi,
        "hero_xuancaie",
        compute_character_base_stats(&data, ClassId::Jishi).unwrap(),
    );
    let u_pet = BattleUnitInit::pet(
        pet_ref,
        "云灵团",
        "pet_yunling",
        compute_character_base_stats(&data, ClassId::Tianjian).unwrap(),
    );
    let u_enemy = BattleUnitInit::hero(
        enemy_ref,
        "演武剑修",
        ClassId::Tianjian,
        "hero_jianxiake_xuanwu",
        compute_character_base_stats(&data, ClassId::Tianjian).unwrap(),
    );

    let init = BattleInitState::new(
        9001,
        BattleContext::PveActivity {
            activity_id: "dao_sparring".into(),
            stage: 1,
        },
        42,
        vec![u_hero, u_ally, u_pet, u_enemy],
    );
    let mut engine = BattleEngine::new(init, &data).unwrap();
    let mut client = BattleClientState::new(data.clone(), catalog, hero_ref, ClassId::Tianjian);
    client.apply_server_msg(ServerMsg::BattleStart(engine.snapshot()));

    // 1. 99-second turn timer + ordered per-unit controllable roster [Hero, Pet, Ally]
    assert!((client.turn_countdown_secs - 99.0).abs() < 0.05);
    assert_eq!(client.controllable_units(), vec![hero_ref, pet_ref, ally_ref]);

    // 2. Per-unit skill panels match each unit's real sect (Tianjian / 2 pet active skills / Jishi)
    assert!(client
        .skill_buttons_for_unit(hero_ref)
        .iter()
        .any(|s| s.skill_id == "tianjian_triple_slash"));
    let pet_skills = client.skill_buttons_for_unit(pet_ref);
    assert_eq!(pet_skills.len(), 2, "pet_yunling must expose its 2 active skills");
    assert!(pet_skills.iter().any(|s| s.skill_id == "pet_yunling_swift_cleanse"));
    assert!(pet_skills.iter().any(|s| s.skill_id == "pet_yunling_gale_boost"));
    assert!(client
        .skill_buttons_for_unit(ally_ref)
        .iter()
        .any(|s| s.skill_id == "jishi_spring_rain"));

    // 3. Resolve turn 1 after commanding all 3 friendly units
    engine
        .submit_command(
            hero_ref,
            TurnCommand::UseSkill {
                skill_id: "tianjian_triple_slash".into(),
                target: enemy_ref,
            },
        )
        .unwrap();
    engine
        .submit_command(pet_ref, TurnCommand::BasicAttack { target: enemy_ref })
        .unwrap();
    engine
        .submit_command(
            ally_ref,
            TurnCommand::UseSkill {
                skill_id: "jishi_spring_rain".into(),
                target: hero_ref,
            },
        )
        .unwrap();
    engine
        .submit_command(enemy_ref, TurnCommand::BasicAttack { target: hero_ref })
        .unwrap();
    let res = engine.resolve_turn(&data).unwrap();
    let enemy_hp_before = client.unit_snapshot(enemy_ref).unwrap().hp;

    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 9001,
        turn: res.turn,
        events: res.events,
        snapshot: res.snapshot,
    });
    assert!(client.is_playing_events());

    // 4. During sequential playback: timer pauses, melee unit dashes toward target,
    //    enemy HP decrements progressively BEFORE turn advances to Turn 2!
    let timer_before_playback = client.turn_countdown_secs;
    let mut saw_dash = false;
    let mut saw_mid_playback_hp_drop = false;
    for _ in 0..300 {
        client.tick(0.05);
        if client.is_playing_events() {
            assert!(
                (client.turn_countdown_secs - timer_before_playback).abs() < 1e-4,
                "countdown must stay paused while animations play"
            );
            assert_eq!(client.snapshot.as_ref().unwrap().turn, 1);
            if client.unit_overrides.values().any(|ov| {
                (ov.world_offset[0].powi(2) + ov.world_offset[2].powi(2)).sqrt() > 0.35
            }) {
                saw_dash = true;
            }
            if client.unit_snapshot(enemy_ref).unwrap().hp < enemy_hp_before {
                saw_mid_playback_hp_drop = true;
            }
        } else {
            break;
        }
    }
    assert!(!client.is_playing_events(), "playback must finish cleanly");
    assert!(saw_dash, "melee attacker must visibly dash toward target during playback");
    assert!(
        saw_mid_playback_hp_drop,
        "enemy HP bar must update progressively during playback before next turn begins"
    );
    // 5. After playback finishes: advances to Turn 2 and resets countdown to 99s!
    assert_eq!(client.snapshot.as_ref().unwrap().turn, 2);
    assert!((client.turn_countdown_secs - 99.0).abs() < 0.1);
}

#[test]
fn all_five_pet_archetypes_expose_ten_active_skills_and_preaim_and_cast() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let hero_ref = UnitRef {
        side: BattleSide::TeamA,
        slot: 0,
    };
    let enemy_ref = UnitRef {
        side: BattleSide::TeamB,
        slot: 0,
    };

    let archetypes = [
        ("pet_yunling", "云灵团", "pet_paopao", "pet_yunling_swift_cleanse"),
        ("pet_xuanjia_turtle", "玄甲灵龟", "pet_dahaigui", "pet_turtle_bastion_shell"),
        ("pet_jiuwei_fox", "九尾仙狐", "pet_linghu", "pet_fox_triple_flame"),
        ("pet_cangyuan_chi", "苍渊幼螭", "pet_xiaoshenlong", "pet_chi_dragon_frenzy"),
        ("pet_moyu_golem", "墨玉玄傀", "mob_rune_golem", "pet_golem_aegis_pulse"),
    ];

    let mut total_unique_skills = std::collections::BTreeSet::new();
    for (idx, (arch_id, name, asset_id, expected_skill)) in archetypes.iter().enumerate() {
        let pet_ref = UnitRef {
            side: BattleSide::TeamA,
            slot: 5,
        };
        let u_hero = BattleUnitInit::hero(
            hero_ref,
            "青云剑尊",
            ClassId::Tianjian,
            "hero_jianxiake",
            compute_character_base_stats(&data, ClassId::Tianjian).unwrap(),
        );
        let mut u_pet = BattleUnitInit::pet(
            pet_ref,
            *name,
            *asset_id,
            compute_character_base_stats(&data, ClassId::Tianjian).unwrap(),
        );
        u_pet.pet_archetype_id = Some((*arch_id).to_string());
        let u_enemy = BattleUnitInit::hero(
            enemy_ref,
            "木桩修士",
            ClassId::Tianjian,
            "hero_jianxiake_xuanwu",
            compute_character_base_stats(&data, ClassId::Tianjian).unwrap(),
        );
        let init = BattleInitState::new(
            9100 + idx as u64,
            BattleContext::PveActivity {
                activity_id: "dao_sparring".into(),
                stage: 1,
            },
            77 + idx as u64,
            vec![u_hero, u_pet, u_enemy],
        );
        let mut engine = BattleEngine::new(init, &data).unwrap();
        let mut client =
            BattleClientState::new(data.clone(), catalog.clone(), hero_ref, ClassId::Tianjian);
        client.apply_server_msg(ServerMsg::BattleStart(engine.snapshot()));

        let buttons = client.skill_buttons_for_unit(pet_ref);
        assert_eq!(buttons.len(), 2, "archetype {arch_id} must expose 2 active skills");
        assert!(
            buttons.iter().any(|b| b.skill_id == *expected_skill && b.enabled),
            "expected skill {expected_skill} enabled for {arch_id}"
        );
        for b in &buttons {
            total_unique_skills.insert(b.skill_id.clone());
        }

        // Verify 3D pre-aim preview works for pet active skills
        client.active_command_unit = Some(pet_ref);
        client.set_hovered_skill(Some((*expected_skill).to_string()));
        let pre = client.resolve_pre_aim_preview();
        assert!(pre.is_some(), "3D pre-aim must resolve for pet skill {expected_skill}");

        // Verify executing the pet active skill through BattleEngine + Director playback works cleanly
        let tgt = if expected_skill.contains("cleanse")
            || expected_skill.contains("bastion")
            || expected_skill.contains("aegis")
        {
            hero_ref
        } else {
            enemy_ref
        };
        engine
            .submit_command(hero_ref, TurnCommand::Defend)
            .unwrap();
        engine
            .submit_command(
                pet_ref,
                TurnCommand::UseSkill {
                    skill_id: (*expected_skill).to_string(),
                    target: tgt,
                },
            )
            .unwrap();
        engine
            .submit_command(enemy_ref, TurnCommand::Defend)
            .unwrap();
        let res = engine.resolve_turn(&data).unwrap();
        assert!(
            res.events
                .iter()
                .any(|e| matches!(e, shared_proto::BattleEvent::SkillCast { skill_id, .. } if skill_id == expected_skill)),
            "engine must emit SkillCast for pet skill {expected_skill}"
        );
        client.apply_server_msg(ServerMsg::TurnResolution {
            battle_id: 9100 + idx as u64,
            turn: res.turn,
            events: res.events,
            snapshot: res.snapshot,
        });
        assert!(client.is_playing_events());
        for _ in 0..400 {
            client.tick(0.05);
            if !client.is_playing_events() {
                break;
            }
        }
        assert!(!client.is_playing_events());
    }

    assert_eq!(
        total_unique_skills.len(),
        10,
        "all 5 pet archetypes must cover all 10 active pet skills"
    );
}

