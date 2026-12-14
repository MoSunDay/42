//! Comprehensive unit & deterministic replay tests for in-battle pet capture formulas,
//! same-turn multi-player race fairness, hourly Bing+ victory escrow, and replay verification.

use game_core::{
    build_wild_pet_unit_init, compute_capture_rate_bps, compute_character_base_stats,
    replay_and_verify, roll_guaranteed_bing_plus_pet, roll_wild_random_pet, BattleEngine,
    BattleInitState, BattleRecorder, BattleReplay, BattleUnitInit, DeterministicRng, StatusEffect,
};
use game_data::{ClassId, GameData, Grade};
use shared_proto::{BattleContext, BattleEvent, BattleSide, TurnCommand, UnitRef};

fn uref(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn make_hero(
    data: &GameData,
    side: BattleSide,
    slot: u8,
    cid: ClassId,
    name: &str,
    spd_override: Option<u32>,
    hp_override: Option<u32>,
) -> BattleUnitInit {
    let mut stats = compute_character_base_stats(data, cid).unwrap();
    if let Some(s) = spd_override {
        stats.spd = s;
    }
    if let Some(h) = hp_override {
        stats.hp = h;
    }
    let cls = data.class(cid).unwrap();
    BattleUnitInit::hero(uref(side, slot), name, cid, cls.hero_asset_id.clone(), stats)
}

#[test]
fn capture_rate_formula_enforces_hp_control_tool_and_grade_monotonicity() {
    let data = GameData::load_embedded().unwrap();
    let sealed = vec![StatusEffect::new("seal_both", 2, 0)];
    let dazed = vec![StatusEffect::new("dazed", 1, 0)];
    let confused = vec![StatusEffect::new("chaos", 2, 0)];

    // 1. Lower HP strictly increases capture rate up to <= 20% floor
    let r_full = compute_capture_rate_bps(&data, 2000, 2000, Grade::Bing, &[], None);
    let r_half = compute_capture_rate_bps(&data, 1000, 2000, Grade::Bing, &[], None);
    let r_low = compute_capture_rate_bps(&data, 300, 2000, Grade::Bing, &[], None);
    assert!(r_full < r_half && r_half < r_low, "full={r_full} half={r_half} low={r_low}");

    // 2. Control statuses (sealed / dazed / confused) boost capture rate cleanly
    let r_sealed = compute_capture_rate_bps(&data, 1000, 2000, Grade::Bing, &sealed, None);
    let r_dazed = compute_capture_rate_bps(&data, 1000, 2000, Grade::Bing, &dazed, None);
    let r_confused = compute_capture_rate_bps(&data, 1000, 2000, Grade::Bing, &confused, None);
    assert!(r_sealed > r_half && r_dazed == r_sealed && r_confused == r_sealed);

    // 3. Tool hierarchy: jade net > capture rope > bare-handed (especially for Bing+)
    let r_bare = compute_capture_rate_bps(&data, 1000, 2000, Grade::Yi, &[], None);
    let r_rope = compute_capture_rate_bps(
        &data,
        1000,
        2000,
        Grade::Yi,
        &[],
        Some("item_pet_capture_rope"),
    );
    let r_net = compute_capture_rate_bps(
        &data,
        1000,
        2000,
        Grade::Yi,
        &[],
        Some("item_pet_capture_jade_net"),
    );
    assert!(r_bare < r_rope && r_rope < r_net, "bare={r_bare} rope={r_rope} net={r_net}");

    // 4. Higher Tiangan grade strictly resists capture more strongly (Wu > Ding > Bing > Yi > Jia)
    let rates: Vec<u16> = Grade::all()
        .into_iter()
        .map(|g| compute_capture_rate_bps(&data, 1000, 2000, g, &[], Some("item_pet_capture_rope")))
        .collect();
    assert!(
        rates.windows(2).all(|w| w[0] > w[1]),
        "capture rate must strictly decrease Wu -> Jia: {rates:?}"
    );

    // 5. Bounds clamp cleanly inside [min_rate_bps, max_rate_bps]
    let min_b = data.pet_realm.capture_rules.min_rate_bps;
    let max_b = data.pet_realm.capture_rules.max_rate_bps;
    let r_min = compute_capture_rate_bps(&data, 2000, 2000, Grade::Jia, &[], None);
    let r_max = compute_capture_rate_bps(
        &data,
        10,
        2000,
        Grade::Wu,
        &sealed,
        Some("item_pet_capture_jade_net"),
    );
    assert!(r_min >= min_b && r_max <= max_b);
}

#[test]
fn solo_hidden_encounter_capture_ends_battle_when_last_enemy_and_grants_pet() {
    let data = GameData::load_embedded().unwrap();
    let mut rng = DeterministicRng::new(0x1111_2222);
    let wild_pet = roll_wild_random_pet(&data, 5001, &mut rng).unwrap();
    let mut wild_init =
        build_wild_pet_unit_init(&data, uref(BattleSide::TeamB, 5), wild_pet.clone(), false)
            .unwrap();
    // Low HP guarantees ~95% capture with jade net
    wild_init.initial_hp = Some((wild_init.stats.hp / 10).max(1));

    let hero = make_hero(&data, BattleSide::TeamA, 0, ClassId::Lingxu, "御灵侠客", Some(900), None);
    let init = BattleInitState::new(
        1001,
        BattleContext::PetRealm {
            map_id: "L01".into(),
            is_hourly_boss: false,
            spawn_id: None,
        },
        0xDEAD_BEEF,
        vec![hero, wild_init],
    );
    let mut engine = BattleEngine::new(init, &data).unwrap();
    // Hidden encounter wild pet keeps grade veiled before capture
    let snap0 = engine.snapshot();
    let b5 = snap0.units.iter().find(|u| u.unit_ref == uref(BattleSide::TeamB, 5)).unwrap();
    let meta0 = b5.wild_capture_meta().expect("wild_capture_meta present");
    assert!(meta0.capturable && !meta0.is_hourly_boss && meta0.revealed_grade.is_none());

    // Capture until succeeded (at 95% rate finishes within 1-2 turns deterministically)
    for _ in 0..5 {
        if engine.is_finished() {
            break;
        }
        engine
            .submit_command(
                uref(BattleSide::TeamA, 0),
                TurnCommand::CapturePet {
                    target: uref(BattleSide::TeamB, 5),
                    tool_item_def_id: Some("item_pet_capture_jade_net".into()),
                },
            )
            .unwrap();
        engine.resolve_turn(&data).unwrap();
    }

    assert!(engine.is_finished());
    let claimed = engine.effective_captured_pets();
    assert_eq!(claimed.len(), 1);
    assert_eq!(claimed[0].pet.archetype_id, wild_pet.archetype_id);
    assert!(!claimed[0].escrowed_until_victory);
    assert_eq!(engine.capture_tools_consumed().len(), engine.turn() as usize);
}

#[test]
fn multi_player_same_turn_capture_race_awards_fastest_and_skips_second_without_tool_loss() {
    let data = GameData::load_embedded().unwrap();
    let mut rng = DeterministicRng::new(0x2222_3333);
    let wild_pet = roll_wild_random_pet(&data, 6001, &mut rng).unwrap();
    let mut wild_init =
        build_wild_pet_unit_init(&data, uref(BattleSide::TeamB, 5), wild_pet, false).unwrap();
    wild_init.initial_hp = Some(1);
    // Keep a sturdy NPC alive so battle stays running through both heroes' actions
    let npc = make_hero(&data, BattleSide::TeamB, 0, ClassId::Jishi, "秘境守卫", Some(100), Some(9_000));
    let fast_hero = make_hero(&data, BattleSide::TeamA, 0, ClassId::Lingxu, "疾风队长", Some(1_200), None);
    let slow_hero = make_hero(&data, BattleSide::TeamA, 1, ClassId::Tianjian, "后手队员", Some(400), None);

    // Search deterministic seed where fast_hero succeeds on turn 1
    let mut verified_race = false;
    for seed in 1u64..40 {
        let init = BattleInitState::new(
            2000 + seed,
            BattleContext::PetRealm {
                map_id: "L01".into(),
                is_hourly_boss: false,
                spawn_id: None,
            },
            seed,
            vec![fast_hero.clone(), slow_hero.clone(), npc.clone(), wild_init.clone()],
        );
        let mut engine = BattleEngine::new(init, &data).unwrap();
        let cmd = TurnCommand::CapturePet {
            target: uref(BattleSide::TeamB, 5),
            tool_item_def_id: Some("item_pet_capture_jade_net".into()),
        };
        engine.submit_command(uref(BattleSide::TeamA, 0), cmd.clone()).unwrap();
        engine.submit_command(uref(BattleSide::TeamA, 1), cmd).unwrap();
        engine.submit_command(uref(BattleSide::TeamB, 0), TurnCommand::Defend).unwrap();
        engine.submit_command(uref(BattleSide::TeamB, 5), TurnCommand::Defend).unwrap();
        let res = engine.resolve_turn(&data).unwrap();

        if engine.captured_pets().len() == 1 {
            assert_eq!(engine.captured_pets()[0].capturer_unit, uref(BattleSide::TeamA, 0));
            // Only 1 jade net consumed: slow_hero skipped cleanly with "already_captured"!
            assert_eq!(engine.capture_tools_consumed().len(), 1);
            assert_eq!(engine.capture_tools_consumed()[0].actor, uref(BattleSide::TeamA, 0));
            assert!(res.events.iter().any(|e| matches!(
                e,
                BattleEvent::ActionSkipped { actor, reason }
                if *actor == uref(BattleSide::TeamA, 1) && reason == "already_captured"
            )));
            verified_race = true;
            break;
        }
    }
    assert!(verified_race, "must observe fastest-capture + already_captured skip");
}

#[test]
fn hourly_boss_capture_then_retreat_forfeits_escrow_while_victory_claims_and_replays_100pct() {
    let data = GameData::load_embedded().unwrap();
    let mut rng = DeterministicRng::new(0x7777_8888);
    let boss_pet = roll_guaranteed_bing_plus_pet(&data, 8888, &mut rng).unwrap();
    assert!(boss_pet.grade >= Grade::Bing && boss_pet.tradable);

    let mut wild_init =
        build_wild_pet_unit_init(&data, uref(BattleSide::TeamB, 5), boss_pet.clone(), true)
            .unwrap();
    wild_init.initial_hp = Some(1);

    let mut hero = make_hero(&data, BattleSide::TeamA, 0, ClassId::Tianjian, "破军侠", Some(1_100), Some(6_000));
    hero.stats.patk = 2_400;
    let guard = make_hero(&data, BattleSide::TeamB, 0, ClassId::Lingxu, "护灵禁卫", Some(200), Some(800));

    let make_init = |seed: u64| {
        BattleInitState::new(
            9000 + seed,
            BattleContext::PetRealm {
                map_id: "L01".into(),
                is_hourly_boss: true,
                spawn_id: Some(42),
            },
            seed,
            vec![hero.clone(), guard.clone(), wild_init.clone()],
        )
    };

    // Scenario A: Capture Bing+ summon on turn 1, then RETREAT on turn 2 -> escrow MUST be forfeited!
    let mut retreat_tested = false;
    for seed in 1u64..40 {
        let mut eng = BattleEngine::new(make_init(seed), &data).unwrap();
        let snap0 = eng.snapshot();
        let b5 = snap0.units.iter().find(|u| u.unit_ref == uref(BattleSide::TeamB, 5)).unwrap();
        let meta = b5.wild_capture_meta().unwrap();
        assert!(meta.is_hourly_boss && meta.escrow_locked && meta.revealed_grade == Some(boss_pet.grade));

        eng.submit_command(
            uref(BattleSide::TeamA, 0),
            TurnCommand::CapturePet {
                target: uref(BattleSide::TeamB, 5),
                tool_item_def_id: Some("item_pet_capture_jade_net".into()),
            },
        )
        .unwrap();
        eng.submit_command(uref(BattleSide::TeamB, 0), TurnCommand::Defend).unwrap();
        eng.submit_command(uref(BattleSide::TeamB, 5), TurnCommand::Defend).unwrap();
        eng.resolve_turn(&data).unwrap();

        if eng.captured_pets().len() == 1 {
            assert!(eng.captured_pets()[0].escrowed_until_victory);
            eng.submit_command(uref(BattleSide::TeamA, 0), TurnCommand::Retreat).unwrap();
            eng.submit_command(uref(BattleSide::TeamB, 0), TurnCommand::Defend).unwrap();
            eng.resolve_turn(&data).unwrap();
            assert!(eng.is_finished());
            assert_eq!(eng.retreated_side(), Some(BattleSide::TeamA));
            assert!(
                eng.effective_captured_pets().is_empty(),
                "retreating from hourly boss MUST forfeit escrowed Bing+ summon!"
            );
            retreat_tested = true;
            break;
        }
    }
    assert!(retreat_tested);

    // Scenario B: Capture Bing+ summon, then defeat guardian NPC -> claimed + 100% replay_and_verify!
    let mut victory_replay: Option<BattleReplay> = None;
    for seed in 1u64..40 {
        let mut rec = BattleRecorder::new(make_init(seed), &data).unwrap();
        rec.submit_command(
            uref(BattleSide::TeamA, 0),
            TurnCommand::CapturePet {
                target: uref(BattleSide::TeamB, 5),
                tool_item_def_id: Some("item_pet_capture_jade_net".into()),
            },
        )
        .unwrap();
        rec.submit_command(uref(BattleSide::TeamB, 0), TurnCommand::Defend).unwrap();
        rec.submit_command(uref(BattleSide::TeamB, 5), TurnCommand::Defend).unwrap();
        rec.resolve_turn(&data).unwrap();

        if rec.engine().captured_pets().len() == 1 {
            // Defeat remaining guardian NPC
            for _ in 0..5 {
                if rec.engine().is_finished() {
                    break;
                }
                rec.submit_command(
                    uref(BattleSide::TeamA, 0),
                    TurnCommand::BasicAttack {
                        target: uref(BattleSide::TeamB, 0),
                    },
                )
                .unwrap();
                rec.submit_command(uref(BattleSide::TeamB, 0), TurnCommand::Defend).unwrap();
                rec.resolve_turn(&data).unwrap();
            }
            assert!(rec.engine().is_finished());
            let claimed = rec.engine().effective_captured_pets();
            assert_eq!(claimed.len(), 1);
            assert_eq!(claimed[0].pet.grade, boss_pet.grade);
            assert!(claimed[0].pet.grade >= Grade::Bing);
            victory_replay = Some(rec.finalize());
            break;
        }
    }
    let replay = victory_replay.expect("must record hourly boss capture victory replay");
    let raw = replay.to_bytes().unwrap();
    let decoded = BattleReplay::from_bytes(&raw).unwrap();
    let summary = replay_and_verify(&decoded, &data).expect("capture replay must verify 100%");
    assert_eq!(summary.winner, Some(BattleSide::TeamA));
}

#[test]
fn capture_rejects_pet_actor_non_capturable_target_and_invalid_tool_without_spending() {
    let data = GameData::load_embedded().unwrap();
    let hero_a = make_hero(&data, BattleSide::TeamA, 0, ClassId::Lingxu, "主角", Some(900), None);
    let pet_a = BattleUnitInit::pet(
        uref(BattleSide::TeamA, 5),
        "己方灵兽",
        "pet_paopao",
        compute_character_base_stats(&data, ClassId::Tianjian).unwrap(),
    );
    let npc_b = make_hero(&data, BattleSide::TeamB, 0, ClassId::Tianjian, "不可捕NPC", Some(300), None);

    let init = BattleInitState::new(
        3001,
        BattleContext::PetRealm {
            map_id: "L01".into(),
            is_hourly_boss: false,
            spawn_id: None,
        },
        777,
        vec![hero_a, pet_a, npc_b],
    );
    let mut engine = BattleEngine::new(init, &data).unwrap();
    // Hero tries to capture non-capturable NPC, pet tries to capture NPC
    engine
        .submit_command(
            uref(BattleSide::TeamA, 0),
            TurnCommand::CapturePet {
                target: uref(BattleSide::TeamB, 0),
                tool_item_def_id: Some("item_pet_capture_rope".into()),
            },
        )
        .unwrap();
    engine
        .submit_command(
            uref(BattleSide::TeamA, 5),
            TurnCommand::CapturePet {
                target: uref(BattleSide::TeamB, 0),
                tool_item_def_id: None,
            },
        )
        .unwrap();
    engine.submit_command(uref(BattleSide::TeamB, 0), TurnCommand::Defend).unwrap();
    let res = engine.resolve_turn(&data).unwrap();

    assert!(engine.captured_pets().is_empty());
    assert!(engine.capture_tools_consumed().is_empty());
    assert!(res.events.iter().any(|e| matches!(
        e,
        BattleEvent::ActionSkipped { actor, reason }
        if *actor == uref(BattleSide::TeamA, 0) && reason == "target_not_capturable"
    )));
    assert!(res.events.iter().any(|e| matches!(
        e,
        BattleEvent::ActionSkipped { actor, reason }
        if *actor == uref(BattleSide::TeamA, 5) && reason == "only_alive_hero_can_capture"
    )));
}
