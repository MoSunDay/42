use std::path::PathBuf;

use game_data::ClassId;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    ActivityCommand, BattleSide, ClientMsg, ServerMsg, TurnCommand, UnitRef,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

async fn http_get(addr: std::net::SocketAddr, path: &str) -> String {
    let mut s = TcpStream::connect(addr).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).await.unwrap();
    String::from_utf8_lossy(&buf).into_owned()
}

#[tokio::test]
async fn interactive_pve_turn_based_battle_playthrough_retreat_and_web_dist_hosting() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cfg = GatewayConfig {
        web_root: Some(repo_root.join("web-client")),
        assets_root: Some(repo_root.join("assets")),
        ..Default::default()
    };
    let gw = RunningGateway::start(cfg).await.unwrap();

    // 1. Verify default web_root="web-client" auto-serves compiled web-client/dist/ artifacts
    let index_resp = http_get(gw.local_addr, "/").await;
    assert!(index_resp.starts_with("HTTP/1.1 200 OK"));
    assert!(index_resp.contains("xianmeng-canvas"));
    let js_resp = http_get(gw.local_addr, "/game_client.js").await;
    assert!(
        js_resp.starts_with("HTTP/1.1 200 OK"),
        "expected /game_client.js to be served via web-client/dist auto-fallback"
    );

    // 2. Login, create character, enter M01, move around
    let mut c = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    c.send_msg(&ClientMsg::Login {
        username: "solo_tester".into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    assert!(matches!(
        c.recv_msg().await.unwrap(),
        ServerMsg::LoginOk { has_char: false, .. }
    ));
    c.send_msg(&ClientMsg::CreateChar {
        name: "问道散修".into(),
        class_id: ClassId::Tianjian,
    })
    .await
    .unwrap();
    let initial_silver = match c.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => s.silver,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };
    c.send_msg(&ClientMsg::EnterMap {
        map_id: "M01".into(),
    })
    .await
    .unwrap();
    assert!(matches!(c.recv_msg().await.unwrap(), ServerMsg::MapEntered { .. }));

    // 3. Start an interactive PVE turn-based battle ("dao_sparring") and play turns to completion!
    c.send_msg(&ClientMsg::Activity(
        ActivityCommand::StartInteractiveBattle {
            encounter: "dao_sparring".into(),
        },
    ))
    .await
    .unwrap();
    let mut snap = match c.recv_msg().await.unwrap() {
        ServerMsg::BattleStart(b) => b,
        other => panic!("expected BattleStart, got {other:?}"),
    };
    assert_eq!(
        snap.turn_deadline_secs, 99,
        "each battle turn must grant 99 seconds of operation time"
    );
    assert!(
        snap.units.iter().any(|u| u.unit_ref.side == BattleSide::TeamA && u.is_pet),
        "player starter pet should auto-deploy onto TeamA front row"
    );
    assert!(
        snap.units.iter().any(|u| u.unit_ref.side == BattleSide::TeamB),
        "enemy AI squad must be present on TeamB"
    );

    // 3a. Verify SubmitTeamTurnCommands rejects commanding enemy units (TeamB)
    c.send_msg(&ClientMsg::SubmitTeamTurnCommands {
        battle_id: snap.battle_id,
        turn: snap.turn,
        commands: vec![(
            UnitRef {
                side: BattleSide::TeamB,
                slot: 0,
            },
            TurnCommand::Defend,
        )],
    })
    .await
    .unwrap();
    assert!(
        matches!(
            c.recv_msg().await.unwrap(),
            ServerMsg::Error {
                code: shared_proto::GameErrorCode::InvalidTarget,
                ..
            }
        ),
        "must reject commanding opposing team units"
    );

    // 3b. Verify SubmitTeamTurnCommands executes explicit commands for ALL TeamA units
    //     (Hero slot 0 + Active Pet slot 5 + Allied Hero slot 1 青云师妹) in one turn!
    let first_enemy = snap
        .units
        .iter()
        .find(|u| u.unit_ref.side == BattleSide::TeamB && u.alive)
        .unwrap()
        .unit_ref;
    c.send_msg(&ClientMsg::SubmitTeamTurnCommands {
        battle_id: snap.battle_id,
        turn: snap.turn,
        commands: vec![
            (
                UnitRef {
                    side: BattleSide::TeamA,
                    slot: 0,
                },
                TurnCommand::UseSkill {
                    skill_id: "tianjian_triple_slash".into(),
                    target: first_enemy,
                },
            ),
            (
                UnitRef {
                    side: BattleSide::TeamA,
                    slot: 5,
                },
                TurnCommand::BasicAttack {
                    target: first_enemy,
                },
            ),
            (
                UnitRef {
                    side: BattleSide::TeamA,
                    slot: 1,
                },
                TurnCommand::UseSkill {
                    skill_id: "jishi_spring_rain".into(),
                    target: UnitRef {
                        side: BattleSide::TeamA,
                        slot: 0,
                    },
                },
            ),
        ],
    })
    .await
    .unwrap();
    match c.recv_msg().await.unwrap() {
        ServerMsg::TurnResolution {
            turn,
            events,
            snapshot,
            ..
        } => {
            assert_eq!(turn, 1);
            assert!(
                events.iter().any(|e| matches!(
                    e,
                    shared_proto::BattleEvent::SkillCast {
                        actor: UnitRef { side: BattleSide::TeamA, slot: 0 },
                        skill_id,
                        ..
                    } if skill_id == "tianjian_triple_slash"
                )),
                "hero's explicit skill command must execute"
            );
            assert!(
                events.iter().any(|e| matches!(
                    e,
                    shared_proto::BattleEvent::SkillCast {
                        actor: UnitRef { side: BattleSide::TeamA, slot: 1 },
                        skill_id,
                        ..
                    } if skill_id == "jishi_spring_rain"
                )),
                "allied hero's explicit skill command must execute"
            );
            assert!(
                events.iter().any(|e| matches!(
                    e,
                    shared_proto::BattleEvent::DamageDealt {
                        actor: UnitRef { side: BattleSide::TeamA, slot: 5 },
                        ..
                    }
                )),
                "active pet's explicit basic attack command must execute"
            );
            assert_eq!(snapshot.turn_deadline_secs, 99);
            snap = snapshot;
        }
        other => panic!("expected TurnResolution for team batch turn 1, got {other:?}"),
    }

    let mut finished = false;
    let mut got_rewards = Vec::new();
    for _ in 0..25 {
        let enemy = snap
            .units
            .iter()
            .find(|u| u.unit_ref.side == BattleSide::TeamB && u.alive)
            .map(|u| u.unit_ref)
            .unwrap_or(UnitRef {
                side: BattleSide::TeamB,
                slot: 0,
            });
        c.send_msg(&ClientMsg::SubmitTurnCommand {
            battle_id: snap.battle_id,
            turn: snap.turn,
            char_cmd: TurnCommand::UseSkill {
                skill_id: "tianjian_triple_slash".into(),
                target: enemy,
            },
            pet_cmd: None,
        })
        .await
        .unwrap();

        match c.recv_msg().await.unwrap() {
            ServerMsg::TurnResolution {
                events,
                snapshot,
                ..
            } => {
                assert!(!events.is_empty(), "turn must emit real combat events");
                snap = snapshot;
                let any_b_alive = snap
                    .units
                    .iter()
                    .any(|u| u.unit_ref.side == BattleSide::TeamB && u.alive);
                let any_a_alive = snap
                    .units
                    .iter()
                    .any(|u| u.unit_ref.side == BattleSide::TeamA && u.alive);
                if !any_b_alive || !any_a_alive {
                    // Drain BattleEnd (+ refreshed CharSnapshot on victory)
                    match c.recv_msg().await.unwrap() {
                        ServerMsg::BattleEnd {
                            winner,
                            rewards_summary,
                            ..
                        } => {
                            got_rewards = rewards_summary;
                            if winner == Some(BattleSide::TeamA) {
                                if let ServerMsg::CharSnapshot(updated) = c.recv_msg().await.unwrap() {
                                    assert!(updated.silver > initial_silver);
                                }
                            }
                            finished = true;
                            break;
                        }
                        other => panic!("expected BattleEnd, got {other:?}"),
                    }
                }
            }
            other => panic!("expected TurnResolution, got {other:?}"),
        }
    }
    assert!(finished, "interactive PVE battle should finish cleanly");
    assert!(!got_rewards.is_empty());

    // 4. Verify retreat works cleanly in a second interactive PVE battle ("tower_trial")
    c.send_msg(&ClientMsg::Activity(
        ActivityCommand::StartInteractiveBattle {
            encounter: "tower_trial".into(),
        },
    ))
    .await
    .unwrap();
    let b2 = match c.recv_msg().await.unwrap() {
        ServerMsg::BattleStart(b) => b,
        other => panic!("expected BattleStart for tower_trial, got {other:?}"),
    };
    c.send_msg(&ClientMsg::SubmitTurnCommand {
        battle_id: b2.battle_id,
        turn: b2.turn,
        char_cmd: TurnCommand::Retreat,
        pet_cmd: None,
    })
    .await
    .unwrap();
    assert!(matches!(
        c.recv_msg().await.unwrap(),
        ServerMsg::TurnResolution { .. }
    ));
    assert!(matches!(
        c.recv_msg().await.unwrap(),
        ServerMsg::BattleEnd { .. }
    ));
}
