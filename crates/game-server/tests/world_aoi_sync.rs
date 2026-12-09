use std::time::Duration;

use game_data::{ClassId, EquipSlot, GemKind};
use game_server::auth::AuthCharService;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{ClientMsg, GameErrorCode, ServerMsg};

async fn create_logged_in_player(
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
    let char_id = match c.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => s.char_id,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };
    (c, char_id)
}

#[tokio::test]
async fn ten_maps_exact_50pct_pvp_territory_owner_badge_and_unknown_map_reject() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();

    let maps = gw.state.world.list_maps();
    assert_eq!(maps.len(), 10);
    let pvp_count = maps.iter().filter(|m| m.is_pvp).count();
    let safe_count = maps.iter().filter(|m| !m.is_pvp).count();
    assert_eq!(pvp_count, 5);
    assert_eq!(safe_count, 5);

    // Safe map CANNOT be assigned an owner guild
    assert_eq!(
        gw.state
            .world
            .set_map_owner(None, "M01", Some(1), Some("仙盟".into()), 1),
        Err(GameErrorCode::SafeZoneNoPvp)
    );

    let (mut owner_c, owner_cid) =
        create_logged_in_player(gw.local_addr, "u_owner", "剑宗掌门", ClassId::Tianjian).await;
    let (mut guest_c, guest_cid) =
        create_logged_in_player(gw.local_addr, "u_guest", "散修客", ClassId::Lingxu).await;

    // Seed a guild in DB and assign M06 (苍莽剑冢) to guild_id = 1
    gw.state
        .db
        .with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO guilds (guild_id, name, leader_char_id, created_at) VALUES (1, '九霄仙盟', ?1, 1000)",
                [owner_cid as i64],
            )?;
            tx.execute(
                "UPDATE characters SET guild_id = 1 WHERE char_id = ?1",
                [owner_cid as i64],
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

    // Unknown map rejected cleanly
    owner_c
        .send_msg(&ClientMsg::EnterMap {
            map_id: "M99".into(),
        })
        .await
        .unwrap();
    assert!(matches!(
        owner_c.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::MapNotFound,
            ..
        }
    ));

    // Owner enters M06
    owner_c
        .send_msg(&ClientMsg::EnterMap {
            map_id: "M06".into(),
        })
        .await
        .unwrap();
    match owner_c.recv_msg().await.unwrap() {
        ServerMsg::MapEntered {
            map_id,
            is_pvp,
            owner_guild_id,
            owner_guild_name,
            entities,
        } => {
            assert_eq!(map_id, "M06");
            assert!(is_pvp);
            assert_eq!(owner_guild_id, Some(1));
            assert_eq!(owner_guild_name.as_deref(), Some("九霄仙盟"));
            let me = entities.iter().find(|e| e.char_id == owner_cid).unwrap();
            assert!(me.is_map_owner_guild);
        }
        other => panic!("expected MapEntered, got {other:?}"),
    }

    // Outsider enters M06 -> sees owner badge true & self false
    guest_c
        .send_msg(&ClientMsg::EnterMap {
            map_id: "M06".into(),
        })
        .await
        .unwrap();
    match guest_c.recv_msg().await.unwrap() {
        ServerMsg::MapEntered {
            map_id,
            is_pvp,
            owner_guild_id,
            entities,
            ..
        } => {
            assert_eq!(map_id, "M06");
            assert!(is_pvp);
            assert_eq!(owner_guild_id, Some(1));
            assert_eq!(entities.len(), 2);
            assert!(entities
                .iter()
                .find(|e| e.char_id == owner_cid)
                .unwrap()
                .is_map_owner_guild);
            assert!(!entities
                .iter()
                .find(|e| e.char_id == guest_cid)
                .unwrap()
                .is_map_owner_guild);
        }
        other => panic!("expected MapEntered for guest, got {other:?}"),
    }

    owner_c.close().await;
    guest_c.close().await;
    gw.shutdown();
}

#[tokio::test]
async fn nine_cell_spatial_aoi_isolates_far_moves_and_syncs_enter_leave_map_switch_disconnect() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();

    let (mut a, cid_a) =
        create_logged_in_player(gw.local_addr, "aoi_a", "青莲甲", ClassId::Jishi).await;
    let (mut b, cid_b) =
        create_logged_in_player(gw.local_addr, "aoi_b", "玄雷乙", ClassId::Xuanlei).await;
    let (mut c, cid_c) =
        create_logged_in_player(gw.local_addr, "aoi_c", "天剑丙", ClassId::Tianjian).await;

    // 1. A enters M01 at (10, 10)
    a.send_msg(&ClientMsg::EnterMap {
        map_id: "M01".into(),
    })
    .await
    .unwrap();
    assert!(matches!(a.recv_msg().await.unwrap(), ServerMsg::MapEntered { .. }));

    // 2. B enters M01 at (10, 10) -> B sees A in MapEntered; A gets AoiSync { entered: [B] }
    b.send_msg(&ClientMsg::EnterMap {
        map_id: "M01".into(),
    })
    .await
    .unwrap();
    match b.recv_msg().await.unwrap() {
        ServerMsg::MapEntered { entities, .. } => {
            assert_eq!(entities.len(), 2);
            assert!(entities.iter().any(|e| e.char_id == cid_a));
        }
        other => panic!("expected MapEntered for B, got {other:?}"),
    }
    match a.recv_msg().await.unwrap() {
        ServerMsg::AoiSync { entered, .. } => {
            assert_eq!(entered.len(), 1);
            assert_eq!(entered[0].char_id, cid_b);
        }
        other => panic!("expected AoiSync entered B on A, got {other:?}"),
    }

    // 3. C enters M01 at (10, 10) -> A & B receive entered [C]
    c.send_msg(&ClientMsg::EnterMap {
        map_id: "M01".into(),
    })
    .await
    .unwrap();
    assert!(matches!(c.recv_msg().await.unwrap(), ServerMsg::MapEntered { .. }));
    assert!(matches!(
        a.recv_msg().await.unwrap(),
        ServerMsg::AoiSync { entered, .. } if entered.len() == 1 && entered[0].char_id == cid_c
    ));
    assert!(matches!(
        b.recv_msg().await.unwrap(),
        ServerMsg::AoiSync { entered, .. } if entered.len() == 1 && entered[0].char_id == cid_c
    ));

    // 4. C moves far away to (100, 100) [cell (6,6), outside 3x3 of (0,0)] -> A & B get left: [C]; C gets left: [A, B]
    c.send_msg(&ClientMsg::MoveTo { x: 100, y: 100 })
        .await
        .unwrap();
    match c.recv_msg().await.unwrap() {
        ServerMsg::AoiSync { left, moved, .. } => {
            assert_eq!(moved, vec![(cid_c, 100, 100)]);
            assert!(left.contains(&cid_a) && left.contains(&cid_b));
        }
        other => panic!("expected AoiSync left on C, got {other:?}"),
    }
    assert!(matches!(
        a.recv_msg().await.unwrap(),
        ServerMsg::AoiSync { left, .. } if left == vec![cid_c]
    ));
    assert!(matches!(
        b.recv_msg().await.unwrap(),
        ServerMsg::AoiSync { left, .. } if left == vec![cid_c]
    ));

    // 5. While C moves locally inside far cell (100,100) -> (105,105), A MUST NOT receive any AOI spam!
    c.send_msg(&ClientMsg::MoveTo { x: 105, y: 105 })
        .await
        .unwrap();
    assert!(matches!(
        c.recv_msg().await.unwrap(),
        ServerMsg::AoiSync { moved, .. } if moved == vec![(cid_c, 105, 105)]
    ));
    let no_spam = tokio::time::timeout(Duration::from_millis(60), a.recv_msg()).await;
    assert!(no_spam.is_err(), "A should NOT receive out-of-AOI movement spam");

    // 6. C moves back into A/B's 9-cell AOI at (15, 15) -> C gets entered [A, B], A & B get entered [C]
    c.send_msg(&ClientMsg::MoveTo { x: 15, y: 15 }).await.unwrap();
    match c.recv_msg().await.unwrap() {
        ServerMsg::AoiSync { entered, .. } => {
            assert_eq!(entered.len(), 2);
            assert!(entered.iter().any(|e| e.char_id == cid_a));
            assert!(entered.iter().any(|e| e.char_id == cid_b));
        }
        other => panic!("expected C to see A & B re-enter AOI, got {other:?}"),
    }
    assert!(matches!(
        a.recv_msg().await.unwrap(),
        ServerMsg::AoiSync { entered, .. } if entered.len() == 1 && entered[0].char_id == cid_c
    ));
    assert!(matches!(
        b.recv_msg().await.unwrap(),
        ServerMsg::AoiSync { entered, .. } if entered.len() == 1 && entered[0].char_id == cid_c
    ));

    // 7. B switches map M01 -> M06 => A receives AoiSync { left: [B] }
    b.send_msg(&ClientMsg::EnterMap {
        map_id: "M06".into(),
    })
    .await
    .unwrap();
    assert!(matches!(
        b.recv_msg().await.unwrap(),
        ServerMsg::MapEntered { map_id, is_pvp: true, .. } if map_id == "M06"
    ));
    assert!(matches!(
        a.recv_msg().await.unwrap(),
        ServerMsg::AoiSync { left, .. } if left == vec![cid_b]
    ));

    // 8. C disconnects => A receives AoiSync { left: [C] }
    c.close().await;
    assert!(matches!(
        a.recv_msg().await.unwrap(),
        ServerMsg::AoiSync { left, .. } if left == vec![cid_c]
    ));

    a.close().await;
    b.close().await;
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert_eq!(gw.state.world.online_entity_count(), 0);
    gw.shutdown();
}

#[tokio::test]
async fn oob_move_rejected_potential_aura_broadcasts_and_position_persists_across_relogin() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();

    let (mut p1, cid1) =
        create_logged_in_player(gw.local_addr, "pos_p1", "御风者", ClassId::Lingxu).await;
    let (mut p2, _cid2) =
        create_logged_in_player(gw.local_addr, "pos_p2", "观战者", ClassId::Jishi).await;

    p1.send_msg(&ClientMsg::EnterMap {
        map_id: "M06".into(),
    })
    .await
    .unwrap();
    assert!(matches!(p1.recv_msg().await.unwrap(), ServerMsg::MapEntered { .. }));
    p2.send_msg(&ClientMsg::EnterMap {
        map_id: "M06".into(),
    })
    .await
    .unwrap();
    assert!(matches!(p2.recv_msg().await.unwrap(), ServerMsg::MapEntered { .. }));
    let _ = p1.recv_msg().await.unwrap(); // p2 entered

    // Out-of-bounds move rejected
    p1.send_msg(&ClientMsg::MoveTo { x: 999, y: 999 })
        .await
        .unwrap();
    assert!(matches!(
        p1.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::BadRequest,
            ..
        }
    ));

    // Socket Lv1..6 gem then activate potential on p1's equipped weapon -> p2 sees has_potential_aura == true immediately!
    let snap1 =
        AuthCharService::build_char_snapshot(&gw.state.db, &gw.state.data, cid1).unwrap();
    let weapon_id = snap1
        .equipment
        .iter()
        .find(|e| e.slot == EquipSlot::Weapon)
        .unwrap()
        .item_id;
    for lvl in 1..=6u8 {
        AuthCharService::grant_gems(
            &gw.state.db,
            &gw.state.data,
            cid1,
            GemKind::Chiyang,
            lvl,
            1,
        )
        .unwrap();
        AuthCharService::socket_gem_and_sync(
            &gw.state.db,
            &gw.state.data,
            cid1,
            weapon_id,
            GemKind::Chiyang,
            lvl,
        )
        .unwrap();
    }
    p1.send_msg(&ClientMsg::ActivatePotential {
        equip_id: weapon_id,
        confirmed: true,
    })
    .await
    .unwrap();
    assert!(matches!(p1.recv_msg().await.unwrap(), ServerMsg::CharSnapshot(_)));
    match p2.recv_msg().await.unwrap() {
        ServerMsg::AoiSync { entered, .. } => {
            assert_eq!(entered.len(), 1);
            assert_eq!(entered[0].char_id, cid1);
            assert!(entered[0].has_potential_aura);
        }
        other => panic!("expected potential aura refresh on p2, got {other:?}"),
    }

    // Move p1 to (42, 37), disconnect, re-login -> persisted map & coordinates intact!
    p1.send_msg(&ClientMsg::MoveTo { x: 42, y: 37 })
        .await
        .unwrap();
    assert!(matches!(p1.recv_msg().await.unwrap(), ServerMsg::AoiSync { .. }));
    p1.close().await;
    tokio::time::sleep(Duration::from_millis(30)).await;

    let mut p1_re = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    p1_re
        .send_msg(&ClientMsg::Login {
            username: "pos_p1".into(),
            password: "pw".into(),
        })
        .await
        .unwrap();
    assert!(matches!(
        p1_re.recv_msg().await.unwrap(),
        ServerMsg::LoginOk { has_char: true, .. }
    ));
    match p1_re.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => {
            assert_eq!(s.map_id, "M06");
            assert_eq!(s.pos_x, 42);
            assert_eq!(s.pos_y, 37);
        }
        other => panic!("expected CharSnapshot with persisted coords, got {other:?}"),
    }

    p1_re.close().await;
    p2.close().await;
    gw.shutdown();
}

#[tokio::test]
async fn sixty_concurrent_players_move_and_switch_maps_with_zero_leaks() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let addr = gw.local_addr;

    let mut handles = Vec::with_capacity(60);
    for i in 0..60u16 {
        handles.push(tokio::spawn(async move {
            let (mut c, _cid) = create_logged_in_player(
                addr,
                &format!("crowd_{i}"),
                &format!("仙客{i}"),
                ClassId::Tianjian,
            )
            .await;
            let map_id = if i % 2 == 0 { "M01" } else { "M06" };
            c.send_msg(&ClientMsg::EnterMap {
                map_id: map_id.into(),
            })
            .await
            .unwrap();
            // Drain until MapEntered arrives
            loop {
                if matches!(c.recv_msg().await.unwrap(), ServerMsg::MapEntered { .. }) {
                    break;
                }
            }
            c.send_msg(&ClientMsg::MoveTo {
                x: (i * 2) % 110,
                y: (i * 3) % 110,
            })
            .await
            .unwrap();
            let next_map = if i % 2 == 0 { "M07" } else { "M02" };
            c.send_msg(&ClientMsg::EnterMap {
                map_id: next_map.into(),
            })
            .await
            .unwrap();
            loop {
                if matches!(
                    c.recv_msg().await.unwrap(),
                    ServerMsg::MapEntered { map_id, .. } if map_id == next_map
                ) {
                    break;
                }
            }
            c.close().await;
        }));
    }

    for h in handles {
        h.await.unwrap();
    }

    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(gw.state.world.online_entity_count(), 0);
    gw.shutdown();
}
