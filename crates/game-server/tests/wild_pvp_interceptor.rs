use game_data::ClassId;
use game_server::auth::AuthCharService;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use game_server::pvp::evaluate_wild_pvp_challenge;
use shared_proto::{
    AgentEventKind, BattleContext, BattleEvent, BattleSide, ClientMsg, GameErrorCode, ServerMsg,
    TurnCommand, UnitRef,
};

async fn spawn_player(
    addr: std::net::SocketAddr,
    username: &str,
    char_name: &str,
    class_id: ClassId,
) -> (WsBinaryClient, u64) {
    let mut c = WsBinaryClient::connect(addr).await.unwrap();
    c.send_msg(&ClientMsg::Register {
        username: username.into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    assert!(matches!(c.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));
    c.send_msg(&ClientMsg::CreateChar {
        name: char_name.into(),
        class_id,
    })
    .await
    .unwrap();
    let cid = match c.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => s.char_id,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };
    (c, cid)
}

async fn enter_map_wait(c: &mut WsBinaryClient, map_id: &str) {
    c.send_msg(&ClientMsg::EnterMap {
        map_id: map_id.into(),
    })
    .await
    .unwrap();
    loop {
        if matches!(c.recv_msg().await.unwrap(), ServerMsg::MapEntered { .. }) {
            return;
        }
    }
}

async fn recv_until_error_or_battle(c: &mut WsBinaryClient) -> ServerMsg {
    loop {
        let msg = c.recv_msg().await.unwrap();
        match msg {
            ServerMsg::AoiSync { .. } => continue,
            other => return other,
        }
    }
}

#[test]
fn exhaustive_six_identity_combination_wild_pvp_matrix() {
    // 1. Safe maps (M01-M05, is_pvp = false): ALWAYS forbidden regardless of guilds/ownership!
    for owner in [None, Some(1)] {
        for att in [None, Some(1), Some(2)] {
            for tgt in [None, Some(1), Some(2)] {
                assert_eq!(
                    evaluate_wild_pvp_challenge(false, owner, att, tgt),
                    Err(GameErrorCode::SafeZoneNoPvp)
                );
            }
        }
    }

    // 2. Same guild on PVP map: ALWAYS forbidden (both owner guild and non-owner guild)!
    assert_eq!(
        evaluate_wild_pvp_challenge(true, Some(1), Some(1), Some(1)),
        Err(GameErrorCode::SameGuildProtected)
    );
    assert_eq!(
        evaluate_wild_pvp_challenge(true, Some(1), Some(2), Some(2)),
        Err(GameErrorCode::SameGuildProtected)
    );
    assert_eq!(
        evaluate_wild_pvp_challenge(true, None, Some(2), Some(2)),
        Err(GameErrorCode::SameGuildProtected)
    );

    // 3. Conquered PVP map (owner = Guild 1): Non-owner -> Owner STRICTLY FORBIDDEN!
    assert_eq!(
        evaluate_wild_pvp_challenge(true, Some(1), Some(2), Some(1)),
        Err(GameErrorCode::TargetIsMapOwnerProtected)
    );
    assert_eq!(
        evaluate_wild_pvp_challenge(true, Some(1), None, Some(1)),
        Err(GameErrorCode::TargetIsMapOwnerProtected)
    );

    // 4. Conquered PVP map (owner = Guild 1): Owner -> Non-owner ALLOWED (one-way privilege)!
    assert_eq!(
        evaluate_wild_pvp_challenge(true, Some(1), Some(1), Some(2)),
        Ok(())
    );
    assert_eq!(
        evaluate_wild_pvp_challenge(true, Some(1), Some(1), None),
        Ok(())
    );

    // 5. Conquered PVP map (owner = Guild 1): Outsider vs different Outsider ALLOWED!
    assert_eq!(
        evaluate_wild_pvp_challenge(true, Some(1), Some(2), Some(3)),
        Ok(())
    );
    assert_eq!(
        evaluate_wild_pvp_challenge(true, Some(1), None, Some(2)),
        Ok(())
    );
    assert_eq!(
        evaluate_wild_pvp_challenge(true, Some(1), None, None),
        Ok(())
    );

    // 6. Unclaimed PVP map (owner = None): Any non-same-guild pair ALLOWED!
    assert_eq!(
        evaluate_wild_pvp_challenge(true, None, Some(1), Some(2)),
        Ok(())
    );
    assert_eq!(
        evaluate_wild_pvp_challenge(true, None, Some(1), None),
        Ok(())
    );
    assert_eq!(evaluate_wild_pvp_challenge(true, None, None, None), Ok(()));
}

#[tokio::test]
async fn e2e_ws_wild_pvp_interceptor_conqueror_privilege_and_live_pvp_charge_deduction() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();

    // 4 players: owner_a1 & owner_a2 in Guild 1 (owns M06), rival_b in Guild 2, solo_c guildless
    let (mut owner_a1, cid_a1) =
        spawn_player(gw.local_addr, "pvp_a1", "剑宗盟主", ClassId::Tianjian).await;
    let (mut owner_a2, cid_a2) =
        spawn_player(gw.local_addr, "pvp_a2", "剑宗护法", ClassId::Jishi).await;
    let (mut rival_b, cid_b) =
        spawn_player(gw.local_addr, "pvp_b", "赤炎少主", ClassId::Xuanlei).await;
    let (mut solo_c, cid_c) =
        spawn_player(gw.local_addr, "pvp_c", "散修游侠", ClassId::Lingxu).await;

    // Seed Guild 1 (owns M06 苍莽剑冢) & Guild 2
    gw.state
        .db
        .with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO guilds (guild_id, name, leader_char_id, created_at) VALUES (1, '九霄仙盟', ?1, 1000)",
                [cid_a1 as i64],
            )?;
            tx.execute(
                "INSERT INTO guilds (guild_id, name, leader_char_id, created_at) VALUES (2, '赤炎魔宗', ?1, 1000)",
                [cid_b as i64],
            )?;
            tx.execute(
                "UPDATE characters SET guild_id = 1 WHERE char_id IN (?1, ?2)",
                [cid_a1 as i64, cid_a2 as i64],
            )?;
            tx.execute(
                "UPDATE characters SET guild_id = 2 WHERE char_id = ?1",
                [cid_b as i64],
            )?;
            Ok(())
        })
        .unwrap();
    gw.state
        .world
        .set_map_owner(
            Some(&gw.state.db),
            "M06",
            Some(1),
            Some("九霄仙盟".into()),
            1,
        )
        .unwrap();

    // Case 1: Safe map M01 -> PVP strictly rejected with SafeZoneNoPvp
    enter_map_wait(&mut owner_a1, "M01").await;
    enter_map_wait(&mut rival_b, "M01").await;
    owner_a1
        .send_msg(&ClientMsg::InitiatePvp {
            target_char_id: cid_b,
        })
        .await
        .unwrap();
    assert!(matches!(
        recv_until_error_or_battle(&mut owner_a1).await,
        ServerMsg::Error {
            code: GameErrorCode::SafeZoneNoPvp,
            ..
        }
    ));

    // Move all 4 players into conquered PVP map M06
    enter_map_wait(&mut owner_a1, "M06").await;
    enter_map_wait(&mut owner_a2, "M06").await;
    enter_map_wait(&mut rival_b, "M06").await;
    enter_map_wait(&mut solo_c, "M06").await;

    // Case 2: Same guild (owner_a1 -> owner_a2) rejected with SameGuildProtected
    owner_a1
        .send_msg(&ClientMsg::InitiatePvp {
            target_char_id: cid_a2,
        })
        .await
        .unwrap();
    assert!(matches!(
        recv_until_error_or_battle(&mut owner_a1).await,
        ServerMsg::Error {
            code: GameErrorCode::SameGuildProtected,
            ..
        }
    ));

    // Case 3a: Rival guild (rival_b) challenges map owner (owner_a1) -> TargetIsMapOwnerProtected!
    rival_b
        .send_msg(&ClientMsg::InitiatePvp {
            target_char_id: cid_a1,
        })
        .await
        .unwrap();
    assert!(matches!(
        recv_until_error_or_battle(&mut rival_b).await,
        ServerMsg::Error {
            code: GameErrorCode::TargetIsMapOwnerProtected,
            ..
        }
    ));

    // Case 3b: Guildless (solo_c) challenges map owner (owner_a1) -> TargetIsMapOwnerProtected!
    solo_c
        .send_msg(&ClientMsg::InitiatePvp {
            target_char_id: cid_a1,
        })
        .await
        .unwrap();
    assert!(matches!(
        recv_until_error_or_battle(&mut solo_c).await,
        ServerMsg::Error {
            code: GameErrorCode::TargetIsMapOwnerProtected,
            ..
        }
    ));

    // Case 4: Map owner (owner_a1) initiates one-way PVP against rival_b -> SUCCEEDS!
    owner_a1
        .send_msg(&ClientMsg::InitiatePvp {
            target_char_id: cid_b,
        })
        .await
        .unwrap();
    let battle_snap_a = match recv_until_error_or_battle(&mut owner_a1).await {
        ServerMsg::BattleStart(snap) => snap,
        other => panic!("expected BattleStart on owner_a1, got {other:?}"),
    };
    assert_eq!(
        battle_snap_a.context,
        BattleContext::PvpWild {
            map_id: "M06".into()
        }
    );
    let battle_id = battle_snap_a.battle_id;

    // Defender rival_b receives BattleStart AND AgentAlert::Ambush!
    let mut got_battle_b = false;
    let mut got_ambush_alert = false;
    while !(got_battle_b && got_ambush_alert) {
        match rival_b.recv_msg().await.unwrap() {
            ServerMsg::BattleStart(s) => {
                assert_eq!(s.battle_id, battle_id);
                got_battle_b = true;
            }
            ServerMsg::AgentAlert {
                kind: AgentEventKind::Ambush,
                ..
            } => {
                got_ambush_alert = true;
            }
            ServerMsg::AoiSync { .. } => {}
            other => panic!("unexpected msg on rival_b: {other:?}"),
        }
    }

    // While rival_b is in battle, solo_c cannot double-challenge rival_b -> TargetBusyInBattle!
    solo_c
        .send_msg(&ClientMsg::InitiatePvp {
            target_char_id: cid_b,
        })
        .await
        .unwrap();
    assert!(matches!(
        recv_until_error_or_battle(&mut solo_c).await,
        ServerMsg::Error {
            code: GameErrorCode::TargetBusyInBattle,
            ..
        }
    ));

    // Live Turn 1 inside Wild PVP:
    // - owner_a1 casts slot-0 artifact (`art_chengfeng_seal`, initial 4 charges, rage 40 <= 50)
    // - rival_b attempts Retreat -> blocked in PVP (`cannot_retreat_in_pvp`)!
    // Verifies BOTH `pvp_charge_consumed: true, remaining_charges: 3` persisted in SQLite AND no-retreat in PVP!
    owner_a1
        .send_msg(&ClientMsg::SubmitTurnCommand {
            battle_id,
            turn: 1,
            char_cmd: TurnCommand::UseArtifact {
                artifact_slot: 0,
                target: UnitRef {
                    side: BattleSide::TeamA,
                    slot: 0,
                },
            },
            pet_cmd: Some(TurnCommand::Defend),
        })
        .await
        .unwrap();
    rival_b
        .send_msg(&ClientMsg::SubmitTurnCommand {
            battle_id,
            turn: 1,
            char_cmd: TurnCommand::Retreat,
            pet_cmd: Some(TurnCommand::Defend),
        })
        .await
        .unwrap();

    let mut saw_pvp_charge_deducted = false;
    let mut saw_pvp_no_retreat = false;
    loop {
        match owner_a1.recv_msg().await.unwrap() {
            ServerMsg::TurnResolution { events, .. } => {
                for ev in events {
                    match ev {
                        BattleEvent::ArtifactCast {
                            artifact_id,
                            pvp_charge_consumed,
                            remaining_charges,
                            ..
                        } => {
                            assert_eq!(artifact_id, "art_chengfeng_seal");
                            assert!(pvp_charge_consumed);
                            assert_eq!(remaining_charges, 3);
                            saw_pvp_charge_deducted = true;
                        }
                        BattleEvent::ActionSkipped { reason, .. }
                            if reason == "cannot_retreat_in_pvp" =>
                        {
                            saw_pvp_no_retreat = true;
                        }
                        _ => {}
                    }
                }
                break;
            }
            ServerMsg::AoiSync { .. } => {}
            other => panic!("unexpected Turn 1 msg on owner_a1: {other:?}"),
        }
    }
    assert!(saw_pvp_charge_deducted);
    assert!(saw_pvp_no_retreat);
    // Drain Turn 1 TurnResolution on rival_b
    loop {
        if matches!(
            rival_b.recv_msg().await.unwrap(),
            ServerMsg::TurnResolution { .. }
        ) {
            break;
        }
    }

    // Verify SQLite immediately persisted the -1 PVP artifact charge (4 -> 3)!
    let a1_snap = AuthCharService::build_char_snapshot(&gw.state.db, &gw.state.data, cid_a1).unwrap();
    let slot0_art = a1_snap
        .artifacts
        .iter()
        .find(|a| a.equipped_slot == Some(0))
        .unwrap();
    assert_eq!(slot0_art.charges, 3);

    // Finish the wild PVP battle cleanly in subsequent turns so in_battle unlocks
    let mut current_turn = 2u16;
    let mut finished = false;
    let mut b_hero_alive = true;
    while !finished && current_turn <= 45 {
        let target_slot = if b_hero_alive { 0 } else { 5 };
        let hero_cmd = if current_turn <= 6 && current_turn.is_multiple_of(2) {
            TurnCommand::UseSkill {
                skill_id: "tianjian_sword_triple".into(),
                target: UnitRef {
                    side: BattleSide::TeamB,
                    slot: target_slot,
                },
            }
        } else {
            TurnCommand::BasicAttack {
                target: UnitRef {
                    side: BattleSide::TeamB,
                    slot: target_slot,
                },
            }
        };
        owner_a1
            .send_msg(&ClientMsg::SubmitTurnCommand {
                battle_id,
                turn: current_turn,
                char_cmd: hero_cmd,
                pet_cmd: Some(TurnCommand::BasicAttack {
                    target: UnitRef {
                        side: BattleSide::TeamB,
                        slot: target_slot,
                    },
                }),
            })
            .await
            .unwrap();
        if b_hero_alive {
            rival_b
                .send_msg(&ClientMsg::SubmitTurnCommand {
                    battle_id,
                    turn: current_turn,
                    char_cmd: TurnCommand::BasicAttack {
                        target: UnitRef {
                            side: BattleSide::TeamA,
                            slot: 5,
                        },
                    },
                    pet_cmd: Some(TurnCommand::Defend),
                })
                .await
                .unwrap();
        }

        // Read TurnResolution on both clients; check if BattleEnd follows
        let mut a_turn_done = false;
        while !a_turn_done {
            match owner_a1.recv_msg().await.unwrap() {
                ServerMsg::TurnResolution { snapshot, .. } => {
                    b_hero_alive = snapshot.units.iter().any(|u| {
                        u.unit_ref
                            == (UnitRef {
                                side: BattleSide::TeamB,
                                slot: 0,
                            })
                            && u.alive
                    });
                    let b_any_alive = snapshot
                        .units
                        .iter()
                        .any(|u| u.unit_ref.side == BattleSide::TeamB && u.alive);
                    if !b_any_alive {
                        finished = true;
                    }
                    a_turn_done = true;
                }
                ServerMsg::AoiSync { .. } => {}
                other => panic!("unexpected msg on owner_a1 turn {current_turn}: {other:?}"),
            }
        }
        loop {
            if matches!(
                rival_b.recv_msg().await.unwrap(),
                ServerMsg::TurnResolution { .. }
            ) {
                break;
            }
        }
        current_turn += 1;
    }
    assert!(finished, "owner_a1 should defeat defending rival_b cleanly");

    loop {
        match owner_a1.recv_msg().await.unwrap() {
            ServerMsg::BattleEnd { winner, .. } => {
                assert_eq!(winner, Some(BattleSide::TeamA));
                break;
            }
            ServerMsg::AoiSync { .. } => {}
            other => panic!("expected BattleEnd on owner_a1, got {other:?}"),
        }
    }
    loop {
        if matches!(rival_b.recv_msg().await.unwrap(), ServerMsg::BattleEnd { .. }) {
            break;
        }
    }

    // Case 5: Now that rival_b is out of battle, rival_b (Guild 2) CAN fight guildless solo_c on M06!
    rival_b
        .send_msg(&ClientMsg::InitiatePvp {
            target_char_id: cid_c,
        })
        .await
        .unwrap();
    assert!(matches!(
        recv_until_error_or_battle(&mut rival_b).await,
        ServerMsg::BattleStart(_)
    ));

    owner_a1.close().await;
    owner_a2.close().await;
    rival_b.close().await;
    solo_c.close().await;
    gw.shutdown();
}
