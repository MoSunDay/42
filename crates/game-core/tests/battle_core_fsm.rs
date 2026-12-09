use game_core::{
    compute_character_base_stats, BattleEngine, BattleInitState, BattlePhase, BattleUnitInit,
    StatusEffect,
};
use game_data::{ClassId, GameData};
use shared_proto::{
    encode_frame, BattleContext, BattleEvent, BattleSide, ServerMsg, TurnCommand, UnitRef,
};

fn build_5v5_init(data: &GameData, seed: u64) -> BattleInitState {
    let classes = [
        ClassId::Lingxu,
        ClassId::Tianjian,
        ClassId::Tianjian,
        ClassId::Xuanlei,
        ClassId::Jishi,
    ];
    let mut units = Vec::with_capacity(10);
    for (slot, &cid) in classes.iter().enumerate() {
        let stats = compute_character_base_stats(data, cid).unwrap();
        let cls = data.class(cid).unwrap();
        units.push(BattleUnitInit::hero(
            UnitRef {
                side: BattleSide::TeamA,
                slot: slot as u8,
            },
            format!("甲队{}", cls.name),
            cid,
            cls.hero_asset_id.clone(),
            stats,
        ));
        units.push(BattleUnitInit::hero(
            UnitRef {
                side: BattleSide::TeamB,
                slot: slot as u8,
            },
            format!("乙队{}", cls.name),
            cid,
            cls.hero_asset_id.clone(),
            stats,
        ));
    }
    BattleInitState::new(
        2026_1201,
        BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M06".into(),
        },
        seed,
        units,
    )
}

#[test]
fn identical_init_seed_and_commands_are_byte_identical_across_100_runs() {
    let data = GameData::load_embedded().unwrap();
    let init = build_5v5_init(&data, 0xDEAD_BEEF_1234_5678);

    let run_once = || -> Vec<Vec<u8>> {
        let mut engine = BattleEngine::new(init.clone(), &data).unwrap();
        let mut frames = Vec::new();
        let mut seq = 1u32;

        for turn in 1..=6 {
            if engine.is_finished() {
                break;
            }
            // Submit explicit mixed commands for some units and leave others to timeout auto-pilot
            for slot in 0..3u8 {
                let a = UnitRef {
                    side: BattleSide::TeamA,
                    slot,
                };
                if engine.unit(a).is_some_and(|u| u.alive) {
                    let cmd = if slot == 0 && turn == 2 {
                        TurnCommand::UseMedicine {
                            medicine_id: "med_heal_a".into(),
                            target: UnitRef {
                                side: BattleSide::TeamA,
                                slot: 1,
                            },
                        }
                    } else {
                        TurnCommand::BasicAttack {
                            target: UnitRef {
                                side: BattleSide::TeamB,
                                slot,
                            },
                        }
                    };
                    engine.submit_command(a, cmd).unwrap();
                }
            }
            // Slot 4 (Jishi) protects Slot 1 on TeamB
            let b_prot = UnitRef {
                side: BattleSide::TeamB,
                slot: 4,
            };
            if engine.unit(b_prot).is_some_and(|u| u.alive) {
                engine
                    .submit_command(
                        b_prot,
                        TurnCommand::Protect {
                            ally: UnitRef {
                                side: BattleSide::TeamB,
                                slot: 1,
                            },
                        },
                    )
                    .unwrap();
            }

            let res = engine.resolve_turn(&data).unwrap();
            let wire_msg = ServerMsg::TurnResolution {
                battle_id: engine.battle_id(),
                turn: res.turn,
                events: res.events,
                snapshot: res.snapshot,
            };
            frames.push(encode_frame(seq, &wire_msg).unwrap());
            seq += 1;
        }
        frames
    };

    let baseline = run_once();
    assert_eq!(baseline.len(), 6);
    for run_idx in 1..100 {
        let current = run_once();
        assert_eq!(
            current, baseline,
            "determinism mismatch on run #{run_idx}"
        );
    }
}

#[test]
fn mild_speed_jitter_flips_equal_speed_units_but_respects_clear_speed_advantage() {
    let data = GameData::load_embedded().unwrap();
    let mut base_stats = compute_character_base_stats(&data, ClassId::Tianjian).unwrap();
    base_stats.spd = 500;

    let a0 = UnitRef {
        side: BattleSide::TeamA,
        slot: 0,
    };
    let b0 = UnitRef {
        side: BattleSide::TeamB,
        slot: 0,
    };

    // Equal speed (500 vs 500): over 60 seeds, both A0 and B0 must win initiative at least 15 times
    let mut a_first = 0usize;
    let mut b_first = 0usize;
    for seed in 1..=60u64 {
        let init = BattleInitState::new(
            seed,
            BattleContext::PvpWild {
                map_id: "M06".into(),
            },
            seed * 7919,
            vec![
                BattleUnitInit::hero(a0, "甲剑", ClassId::Tianjian, "hero_jianxiake", base_stats),
                BattleUnitInit::hero(b0, "乙剑", ClassId::Tianjian, "hero_jianxiake", base_stats),
            ],
        );
        let mut engine = BattleEngine::new(init, &data).unwrap();
        engine
            .submit_command(a0, TurnCommand::BasicAttack { target: b0 })
            .unwrap();
        engine
            .submit_command(b0, TurnCommand::BasicAttack { target: a0 })
            .unwrap();
        let res = engine.resolve_turn(&data).unwrap();
        if res.action_order[0] == a0 {
            a_first += 1;
        } else {
            b_first += 1;
        }
    }
    assert!(a_first >= 15 && b_first >= 15, "jitter failed: a={a_first}, b={b_first}");

    // Clear speed advantage (600 vs 500: 600*0.95=570 > 500*1.05=525): fast unit MUST act first 100%
    let mut fast_stats = base_stats;
    fast_stats.spd = 600;
    for seed in 1..=50u64 {
        let init = BattleInitState::new(
            1000 + seed,
            BattleContext::PvpWild {
                map_id: "M06".into(),
            },
            seed * 3571,
            vec![
                BattleUnitInit::hero(a0, "快剑", ClassId::Tianjian, "hero_jianxiake", fast_stats),
                BattleUnitInit::hero(b0, "慢剑", ClassId::Tianjian, "hero_jianxiake", base_stats),
            ],
        );
        let mut engine = BattleEngine::new(init, &data).unwrap();
        engine
            .submit_command(a0, TurnCommand::BasicAttack { target: b0 })
            .unwrap();
        engine
            .submit_command(b0, TurnCommand::BasicAttack { target: a0 })
            .unwrap();
        let res = engine.resolve_turn(&data).unwrap();
        assert_eq!(res.action_order[0], a0);
    }
}

#[test]
fn timeout_autopilot_rest_interruption_shield_overflow_jishi_survive_and_wipe_victory() {
    let data = GameData::load_embedded().unwrap();
    let a0 = UnitRef {
        side: BattleSide::TeamA,
        slot: 0,
    };
    let b0 = UnitRef {
        side: BattleSide::TeamB,
        slot: 0,
    };

    // 1. Timeout auto-pilot + rest turn interruption & expiration
    let mut atk_stats = compute_character_base_stats(&data, ClassId::Tianjian).unwrap();
    atk_stats.patk = 1200;
    atk_stats.spd = 600;
    let mut def_stats = compute_character_base_stats(&data, ClassId::Jishi).unwrap();
    def_stats.hp = 1000;
    def_stats.pdef = 200;
    def_stats.spd = 400;

    let mut a_init = BattleUnitInit::hero(a0, "剑客", ClassId::Tianjian, "hero_jianxiake", atk_stats);
    a_init.initial_statuses.push(StatusEffect::new("rest", 1, 0));

    let mut b_init = BattleUnitInit::hero(b0, "医仙", ClassId::Jishi, "hero_xuancaie", def_stats);
    b_init.initial_shield = 400;

    let init = BattleInitState::new(
        99,
        BattleContext::PveActivity {
            activity_id: "nine_heavens_tower".into(),
            stage: 1,
        },
        42,
        vec![a_init, b_init],
    );
    let mut engine = BattleEngine::new(init, &data).unwrap();

    // Turn 1: submit NO commands (timeout auto-pilot). A0 is resting -> skipped; B0 (Jishi) defends.
    let t1 = engine.resolve_turn(&data).unwrap();
    assert!(!t1.finished);
    assert!(t1.events.iter().any(|e| matches!(
        e,
        BattleEvent::ActionSkipped { actor, reason } if *actor == a0 && reason == "resting"
    )));
    // Rest expired cleanly at end of Turn 1; B0 still has full shield 400 and HP 1000
    assert!(engine.unit(a0).unwrap().statuses.is_empty());
    assert_eq!(engine.unit(b0).unwrap().shield, 400);
    assert_eq!(engine.unit(b0).unwrap().hp, 1000);

    // Turn 2: A0 attacks B0 directly (heavy blow > 1400 raw damage -> breaks 400 shield, overflows HP,
    // triggers Jishi passive SurvivedFatalOneHp leaving 1 HP!).
    engine.unit_mut(a0).unwrap().stats.patk = 2000;
    engine
        .submit_command(a0, TurnCommand::BasicAttack { target: b0 })
        .unwrap();
    engine
        .submit_command(b0, TurnCommand::BasicAttack { target: a0 })
        .unwrap();
    let t2 = engine.resolve_turn(&data).unwrap();
    assert!(!t2.finished);
    assert!(t2.events.iter().any(|e| matches!(
        e,
        BattleEvent::DamageDealt {
            target,
            shield_absorbed: 400,
            amount,
            ..
        } if *target == b0 && *amount > 0
    )));
    assert!(t2
        .events
        .iter()
        .any(|e| matches!(e, BattleEvent::SurvivedFatalOneHp { unit } if *unit == b0)));
    assert_eq!(engine.unit(b0).unwrap().shield, 0);
    assert_eq!(engine.unit(b0).unwrap().hp, 1);
    assert!(engine.unit(b0).unwrap().alive);

    // Turn 3: Second lethal blow defeats B0 and finishes battle with TeamA victory!
    let t3 = engine.resolve_turn(&data).unwrap();
    assert!(t3.finished);
    assert_eq!(t3.winner, Some(BattleSide::TeamA));
    assert_eq!(
        engine.phase(),
        BattlePhase::Finished {
            winner: Some(BattleSide::TeamA)
        }
    );
    assert!(t3
        .events
        .iter()
        .any(|e| matches!(e, BattleEvent::UnitDefeated { unit } if *unit == b0)));
    assert!(t3.events.iter().any(|e| matches!(
        e,
        BattleEvent::BattleFinished {
            winner: Some(BattleSide::TeamA),
            total_turns: 3
        }
    )));
}

#[test]
fn battle_turn_end_resets_same_turn_medicine_resistance_but_retains_battle_count() {
    let data = GameData::load_embedded().unwrap();
    let stats = compute_character_base_stats(&data, ClassId::Tianjian).unwrap();
    let a0 = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let a1 = UnitRef { side: BattleSide::TeamA, slot: 1 };
    let a2 = UnitRef { side: BattleSide::TeamA, slot: 2 };
    let b0 = UnitRef { side: BattleSide::TeamB, slot: 0 };

    let mut target_init = BattleUnitInit::hero(a0, "甲主", ClassId::Tianjian, "hero_jianxiake", stats);
    target_init.initial_hp = Some(100);
    target_init.stats.hp = 10_000;

    let init = BattleInitState::new(
        505,
        BattleContext::PvpWild { map_id: "M07".into() },
        777,
        vec![
            target_init,
            BattleUnitInit::hero(a1, "甲一", ClassId::Lingxu, "hero_lingxugong", stats),
            BattleUnitInit::hero(a2, "甲二", ClassId::Jishi, "hero_xuancaie", stats),
            BattleUnitInit::hero(b0, "乙敌", ClassId::Jishi, "hero_xuancaie", stats),
        ],
    );
    let mut engine = BattleEngine::new(init, &data).unwrap();

    // All 3 allies feed 青元活血散 (900 HP) to A0 in Turn 1 -> 100%, 100%, 75% (675 HP)!
    for actor in [a0, a1, a2] {
        engine
            .submit_command(
                actor,
                TurnCommand::UseMedicine {
                    medicine_id: "med_heal_c".into(),
                    target: a0,
                },
            )
            .unwrap();
    }
    engine.submit_command(b0, TurnCommand::Defend).unwrap();

    let t1 = engine.resolve_turn(&data).unwrap();
    let reductions: Vec<u8> = t1
        .events
        .iter()
        .filter_map(|ev| match ev {
            BattleEvent::MedicineApplied { reduction_pct, .. } => Some(*reduction_pct),
            _ => None,
        })
        .collect();
    assert_eq!(reductions, vec![0, 0, 25]);
    assert_eq!(engine.unit(a0).unwrap().hp, 100 + 900 + 900 + 675);
    // After EndOfTurnTick: battle count stays 3, same-turn resistance resets to 0!
    assert_eq!(engine.unit(a0).unwrap().medicine_tracker.battle_used, 3);
    assert_eq!(engine.unit(a0).unwrap().medicine_tracker.turn_used, 0);

    // Turn 2: feeding A0 again is back at 0% reduction (full 900 HP), battle count becomes 4!
    engine
        .submit_command(
            a0,
            TurnCommand::UseMedicine {
                medicine_id: "med_heal_c".into(),
                target: a0,
            },
        )
        .unwrap();
    engine.submit_command(a1, TurnCommand::Defend).unwrap();
    engine.submit_command(a2, TurnCommand::Defend).unwrap();
    engine.submit_command(b0, TurnCommand::Defend).unwrap();
    let t2 = engine.resolve_turn(&data).unwrap();
    assert!(t2.events.iter().any(|ev| matches!(
        ev,
        BattleEvent::MedicineApplied {
            battle_count: 4,
            turn_count: 1,
            reduction_pct: 0,
            effective_value: 900,
            ..
        }
    )));
}
