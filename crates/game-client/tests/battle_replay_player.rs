use game_client::{AssetCatalog, BattleClientState};
use game_core::{compute_character_base_stats, BattleEngine, BattleInitState, BattleUnitInit};
use game_data::{ClassId, GameData};
use shared_proto::{BattleContext, BattleSide, ServerMsg, TurnCommand, UnitRef};

#[test]
fn deterministic_battle_replay_supports_pause_step_jump_speed_and_oracle_curve() {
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

    let u_hero = BattleUnitInit::hero(
        hero_ref,
        "青云剑尊",
        ClassId::Tianjian,
        "hero_jianxiake",
        compute_character_base_stats(&data, ClassId::Tianjian).unwrap(),
    );
    let u_enemy = BattleUnitInit::hero(
        enemy_ref,
        "玄雷法尊",
        ClassId::Xuanlei,
        "hero_xiaoyaosh",
        compute_character_base_stats(&data, ClassId::Xuanlei).unwrap(),
    );
    let init = BattleInitState::new(
        9501,
        BattleContext::PveActivity {
            activity_id: "dao_sparring".into(),
            stage: 1,
        },
        31415,
        vec![u_hero, u_enemy],
    );
    let mut engine = BattleEngine::new(init, &data).unwrap();
    let mut client = BattleClientState::new(data.clone(), catalog, hero_ref, ClassId::Tianjian);
    let start_snap = engine.snapshot();
    let initial_enemy_hp = start_snap
        .units
        .iter()
        .find(|u| u.unit_ref == enemy_ref)
        .unwrap()
        .hp;
    client.apply_server_msg(ServerMsg::BattleStart(start_snap));

    // Resolve 2 full turns live so replay archive records 2 deterministic turns
    for _ in 0..2 {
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
            .submit_command(
                enemy_ref,
                TurnCommand::UseSkill {
                    skill_id: "xuanlei_sky_thunder".into(),
                    target: hero_ref,
                },
            )
            .unwrap();
        let res = engine.resolve_turn(&data).unwrap();
        client.apply_server_msg(ServerMsg::TurnResolution {
            battle_id: 9501,
            turn: res.turn,
            events: res.events,
            snapshot: res.snapshot,
        });
        for _ in 0..500 {
            client.tick(0.05);
            if !client.is_playing_events() {
                break;
            }
        }
        assert!(!client.is_playing_events());
    }

    assert_eq!(client.replay_turn_count(), 2);
    assert!(
        client.tactical_stats.ally.damage_dealt > 0,
        "tactical stats must track ally cumulative damage"
    );
    let turn1_end_enemy_hp = client
        .replay_archive
        .as_ref()
        .unwrap()
        .turns[0]
        .end_snapshot
        .units
        .iter()
        .find(|u| u.unit_ref == enemy_ref)
        .unwrap()
        .hp;
    assert!(turn1_end_enemy_hp < initial_enemy_hp);

    // 1. Enter replay mode -> resets cleanly to Turn 1 exact starting HP (zero drift!)
    assert!(client.enter_replay_mode());
    assert!(client.replay_state.active);
    assert_eq!(client.unit_snapshot(enemy_ref).unwrap().hp, initial_enemy_hp);

    // 2. Pause freezes director & HP completely
    client.replay_set_paused(true);
    let frozen_clock = client.director.as_ref().unwrap().seq_elapsed_sec;
    client.tick(0.5);
    assert!(
        (client.director.as_ref().unwrap().seq_elapsed_sec - frozen_clock).abs() < 1e-5,
        "paused replay must not advance director clock"
    );

    // 3. Step forward 1 action, then step backward 1 action -> restores exact initial HP cleanly!
    assert!(client.replay_step_action(1));
    assert!(client.replay_step_action(-1));
    assert_eq!(
        client.unit_snapshot(enemy_ref).unwrap().hp,
        initial_enemy_hp,
        "stepping back to action 0 must deterministically restore turn-start HP"
    );

    // 4. Jump straight to Turn 2 -> restores exact Turn 1 end HP with zero stale 3D overrides!
    assert!(client.replay_jump_to_turn(1));
    assert_eq!(client.replay_state.current_turn_idx, 1);
    assert_eq!(client.unit_snapshot(enemy_ref).unwrap().hp, turn1_end_enemy_hp);
    assert!(client.unit_overrides.is_empty());

    // 5. Playback at 2.0x speed completes remaining turn cleanly and pauses at end
    assert!((client.replay_set_speed(2.0) - 2.0).abs() < 1e-5);
    assert!((client.replay_set_speed(0.75) - 0.75).abs() < 1e-5);
    client.replay_set_speed(2.0);
    client.replay_set_paused(false);
    for _ in 0..400 {
        client.tick(0.05);
        if client.replay_state.completed_turn_end {
            break;
        }
    }
    assert!(
        client.replay_state.completed_turn_end,
        "expected completed_turn_end=true, got state={:?}, director_some={}",
        client.replay_state,
        client.director.is_some()
    );
    assert!(client.replay_state.paused);

    // 6. Exit replay restores post-battle state cleanly
    client.exit_replay_mode();
    assert!(!client.replay_state.active);
}
