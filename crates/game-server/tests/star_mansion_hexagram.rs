use std::sync::Arc;

use game_data::{ClassId, GameData};
use game_server::auth::AuthCharService;
use game_server::challenges::{SpawnState, WorldChallengeManager, WorldSpawnKind};
use game_server::daily::DailyQuotaService;
use game_server::db::Database;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use game_server::world::WorldManager;
use shared_proto::{ActivityCommand, ClientMsg, GameErrorCode, ServerMsg};

#[test]
fn wave_spawner_places_hexagrams_strictly_on_pvp_maps_and_enforces_contention_mutex() {
    let data = GameData::load_embedded().unwrap();
    let mgr = Arc::new(WorldChallengeManager::new());
    let wave = mgr.spawn_wave(&data, 1);

    let stars: Vec<_> = wave
        .iter()
        .filter(|s| matches!(s.kind, WorldSpawnKind::StarMansion(_)))
        .collect();
    let hexes: Vec<_> = wave
        .iter()
        .filter(|s| matches!(s.kind, WorldSpawnKind::HexagramTrial(_)))
        .collect();
    assert_eq!(stars.len(), 4);
    assert_eq!(hexes.len(), 5);

    // Every single 六十四卦 spawn MUST be on an open-PVP map (M06..M10), NEVER M01..M05!
    for h in &hexes {
        assert!(
            data.map(&h.map_id).unwrap().is_pvp,
            "hexagram spawned on non-PVP map {}!",
            h.map_id
        );
    }

    // 8 concurrent threads race to claim the exact same Hexagram spawn -> EXACTLY 1 wins!
    let target = hexes[0].clone();
    let mut handles = Vec::new();
    for cid in 1..=8u64 {
        let m = mgr.clone();
        let map_id = target.map_id.clone();
        let sid = target.spawn_id;
        handles.push(std::thread::spawn(move || {
            m.try_claim_spawn(sid, "hexagram_trials", &map_id, cid)
        }));
    }
    let mut wins = 0usize;
    let mut busy = 0usize;
    for h in handles {
        match h.join().unwrap() {
            Ok(_) => wins += 1,
            Err(GameErrorCode::TargetBusyInBattle) => busy += 1,
            Err(other) => panic!("unexpected claim error: {other:?}"),
        }
    }
    assert_eq!(wins, 1);
    assert_eq!(busy, 7);

    // Defeat releases the spawn back to Available; Victory marks it Defeated permanently!
    mgr.finish_spawn(target.spawn_id, false);
    assert_eq!(
        mgr.get_spawn(target.spawn_id).unwrap().state,
        SpawnState::Available
    );
    assert!(mgr
        .try_claim_spawn(target.spawn_id, "hexagram_trials", &target.map_id, 99)
        .is_ok());
    mgr.finish_spawn(target.spawn_id, true);
    assert_eq!(
        mgr.get_spawn(target.spawn_id).unwrap().state,
        SpawnState::Defeated
    );
    assert_eq!(
        mgr.try_claim_spawn(target.spawn_id, "hexagram_trials", &target.map_id, 100),
        Err(GameErrorCode::InvalidTarget)
    );
}

#[test]
fn daily_limits_3_and_2_failure_free_conqueror_bonus_and_ultra_rare_jade_drop() {
    let db = Database::open_in_memory().unwrap();
    let data = GameData::load_embedded().unwrap();
    let daily = DailyQuotaService::new();
    daily.set_override_day(Some(700));
    let world = WorldManager::new(&data, &db).unwrap();
    let mgr = WorldChallengeManager::new();

    let acc = AuthCharService::register(&db, "star_hunter", "pw").unwrap();
    let (cid, init_snap) =
        AuthCharService::create_character(&db, &data, acc, "观星宗主", ClassId::Tianjian).unwrap();

    // Assign player to Guild 1 owning M06 (+15% conqueror silver bonus!)
    db.with_immediate_tx(|tx| {
        tx.execute(
            "INSERT INTO guilds (guild_id, name, leader_char_id, created_at) VALUES (1, '紫微仙盟', ?1, 1000)",
            [cid as i64],
        )?;
        tx.execute(
            "UPDATE characters SET guild_id = 1 WHERE char_id = ?1",
            [cid as i64],
        )?;
        Ok(())
    })
    .unwrap();
    world
        .set_map_owner(Some(&db), "M06", Some(1), Some("紫微仙盟".into()), 1)
        .unwrap();

    let w1 = mgr.spawn_wave(&data, 1);
    let star_spawns: Vec<_> = w1
        .iter()
        .filter(|s| matches!(s.kind, WorldSpawnKind::StarMansion(_)))
        .cloned()
        .collect();
    let m06_hex = w1
        .iter()
        .find(|s| matches!(s.kind, WorldSpawnKind::HexagramTrial(_)) && s.map_id == "M06")
        .unwrap()
        .clone();

    // 1. Defeat on 二十八宿 consumes 0 quota and releases spawn back to Available!
    let defeat = mgr
        .execute_challenge(
            &db,
            &data,
            &daily,
            &world,
            cid,
            "star_mansions",
            &star_spawns[0].map_id,
            star_spawns[0].spawn_id,
            5,
            Some(false),
            101,
        )
        .unwrap();
    assert!(!defeat.victory);
    assert_eq!(defeat.updated_quota.used_today, 0);
    assert_eq!(
        mgr.get_spawn(star_spawns[0].spawn_id).unwrap().state,
        SpawnState::Available
    );

    // 2. Win 3 二十八宿 spawns -> 4th rejected with DailyQuotaExhausted!
    for (i, spawn) in star_spawns.iter().enumerate().take(3) {
        let ok = mgr
            .execute_challenge(
                &db,
                &data,
                &daily,
                &world,
                cid,
                "star_mansions",
                &spawn.map_id,
                spawn.spawn_id,
                5,
                Some(true),
                200 + i as u64,
            )
            .unwrap();
        assert!(ok.victory);
        assert_eq!(ok.updated_quota.used_today, (i + 1) as u16);
    }
    let fourth_star = mgr
        .execute_challenge(
            &db,
            &data,
            &daily,
            &world,
            cid,
            "star_mansions",
            &star_spawns[3].map_id,
            star_spawns[3].spawn_id,
            5,
            Some(true),
            299,
        )
        .unwrap_err();
    assert_eq!(fourth_star.error_code(), GameErrorCode::DailyQuotaExhausted);

    // 3. 六十四卦 on M06 (owned by player's guild -> +15% silver = 40,250!) + M07 -> 3rd rejected!
    let silver_before_hex = db.get_character(cid as i64).unwrap().unwrap().silver as u64;
    let hex1 = mgr
        .execute_challenge(
            &db,
            &data,
            &daily,
            &world,
            cid,
            "hexagram_trials",
            "M06",
            m06_hex.spawn_id,
            5,
            Some(true),
            301,
        )
        .unwrap();
    assert!(hex1.victory);
    assert_eq!(hex1.updated_quota.used_today, 1);
    let silver_after_hex1 = db.get_character(cid as i64).unwrap().unwrap().silver as u64;
    assert_eq!(
        silver_after_hex1 - silver_before_hex,
        35_000 * 115 / 100,
        "conqueror guild MUST receive +15% bonus silver on owned PVP map!"
    );

    let m07_hex = w1
        .iter()
        .find(|s| matches!(s.kind, WorldSpawnKind::HexagramTrial(_)) && s.map_id == "M07")
        .unwrap()
        .clone();
    let hex2 = mgr
        .execute_challenge(
            &db,
            &data,
            &daily,
            &world,
            cid,
            "hexagram_trials",
            "M07",
            m07_hex.spawn_id,
            5,
            Some(true),
            302,
        )
        .unwrap();
    assert_eq!(hex2.updated_quota.used_today, 2);

    // 3rd 六十四卦 on same day MUST be blocked with DailyQuotaExhausted!
    let m08_hex = w1
        .iter()
        .find(|s| matches!(s.kind, WorldSpawnKind::HexagramTrial(_)) && s.map_id == "M08")
        .unwrap()
        .clone();
    let hex3 = mgr
        .execute_challenge(
            &db,
            &data,
            &daily,
            &world,
            cid,
            "hexagram_trials",
            "M08",
            m08_hex.spawn_id,
            5,
            Some(true),
            303,
        )
        .unwrap_err();
    assert_eq!(hex3.error_code(), GameErrorCode::DailyQuotaExhausted);

    // Verify Hexagram drops regional crafting materials + 九转续燃灵药 (ZERO direct equipment drop!)
    let snap = AuthCharService::build_char_snapshot_at_day(&db, &data, cid, 700).unwrap();
    assert!(snap.silver > init_snap.silver);
    assert!(
        snap.equipment.is_empty(),
        "Hexagram clears must NOT directly drop equipment (Craft -> Identify ONLY)"
    );
    assert!(
        !snap.crafting_materials.is_empty(),
        "Hexagram clears must drop regional crafting materials"
    );
    assert!(
        snap.burn_renewal_elixirs >= 2,
        "Hexagram clears must drop 九转续燃灵药 (burn_renewal_elixirs)"
    );

    // 4. Verify ultra-rare 0.35% S-grade 「太虚定灵玉」 drop works across waves (1000 days sample -> ~3-4 jades)
    let mut jades_dropped = 0u32;
    let mut day = 800i64;
    for trial in 0..800u64 {
        if trial % 2 == 0 {
            day += 1;
            daily.set_override_day(Some(day));
        }
        let w = mgr.spawn_wave(&data, 10 + trial);
        let h = w
            .into_iter()
            .find(|s| matches!(s.kind, WorldSpawnKind::HexagramTrial(_)))
            .unwrap();
        let res = mgr
            .execute_challenge(
                &db,
                &data,
                &daily,
                &world,
                cid,
                "hexagram_trials",
                &h.map_id,
                h.spawn_id,
                5,
                Some(true),
                90_000 + trial * 1337,
            )
            .unwrap();
        if res
            .rewards_summary
            .iter()
            .any(|r| r.contains("太虚定灵玉"))
        {
            jades_dropped += 1;
            assert!(res.s_grade_alert.is_some());
        }
    }
    assert!(
        (1..=12).contains(&jades_dropped),
        "expected ultra-rare ~0.35% 太虚定灵玉 drops across 800 hexagram clears (~2.8 expected), got {jades_dropped}"
    );
}

#[tokio::test]
async fn ws_hexagram_challenge_runs_real_smart_npc_ai_and_links_with_conqueror_one_way_pvp() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();

    // Create owner guild member & rival on conquered PVP map M06
    let mut owner = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    owner
        .send_msg(&ClientMsg::Register {
            username: "hex_owner".into(),
            password: "pw".into(),
        })
        .await
        .unwrap();
    assert!(matches!(owner.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));
    owner
        .send_msg(&ClientMsg::CreateChar {
            name: "卦阵盟主".into(),
            class_id: ClassId::Tianjian,
        })
        .await
        .unwrap();
    let owner_cid = match owner.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => s.char_id,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };

    let mut rival = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    rival
        .send_msg(&ClientMsg::Register {
            username: "hex_rival".into(),
            password: "pw".into(),
        })
        .await
        .unwrap();
    assert!(matches!(rival.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));
    rival
        .send_msg(&ClientMsg::CreateChar {
            name: "抢星敌宗".into(),
            class_id: ClassId::Lingxu,
        })
        .await
        .unwrap();
    let rival_cid = match rival.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => s.char_id,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };

    gw.state
        .db
        .with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO guilds (guild_id, name, leader_char_id, created_at) VALUES (1, '玄天仙盟', ?1, 1000)",
                [owner_cid as i64],
            )?;
            tx.execute(
                "INSERT INTO guilds (guild_id, name, leader_char_id, created_at) VALUES (2, '赤煞帮', ?1, 1000)",
                [rival_cid as i64],
            )?;
            tx.execute(
                "UPDATE characters SET guild_id = 1 WHERE char_id = ?1",
                [owner_cid as i64],
            )?;
            tx.execute(
                "UPDATE characters SET guild_id = 2 WHERE char_id = ?1",
                [rival_cid as i64],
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
            Some("玄天仙盟".into()),
            1,
        )
        .unwrap();

    // Both enter M06
    for c in [&mut owner, &mut rival] {
        c.send_msg(&ClientMsg::EnterMap {
            map_id: "M06".into(),
        })
        .await
        .unwrap();
        loop {
            if matches!(c.recv_msg().await.unwrap(), ServerMsg::MapEntered { .. }) {
                break;
            }
        }
    }

    // Rival CANNOT ambush map owner while contesting the M06 Hexagram spawn!
    rival
        .send_msg(&ClientMsg::InitiatePvp {
            target_char_id: owner_cid,
        })
        .await
        .unwrap();
    loop {
        match rival.recv_msg().await.unwrap() {
            ServerMsg::AoiSync { .. } => continue,
            ServerMsg::Error {
                code: GameErrorCode::TargetIsMapOwnerProtected,
                ..
            } => break,
            other => panic!("expected TargetIsMapOwnerProtected, got {other:?}"),
        }
    }

    // Owner safely claims the real M06 Hexagram spawn via WS & fights real 10-artifact Sovereign AI!
    let m06_spawn = gw
        .state
        .challenges
        .list_available_spawns(Some("M06"))
        .into_iter()
        .find(|s| matches!(s.kind, WorldSpawnKind::HexagramTrial(_)))
        .unwrap();

    owner
        .send_msg(&ClientMsg::Activity(ActivityCommand::StartHexagramTrial {
            map_id: "M06".into(),
            spawn_id: m06_spawn.spawn_id,
        }))
        .await
        .unwrap();

    let mut saw_feedback = false;
    let mut saw_snap = false;
    while !(saw_feedback && saw_snap) {
        match owner.recv_msg().await.unwrap() {
            ServerMsg::ActivityFeedback { activity_id, .. } => {
                assert_eq!(activity_id, "hexagram_trials");
                saw_feedback = true;
            }
            ServerMsg::AgentAlert { .. } => {}
            ServerMsg::CharSnapshot(_) => {
                saw_snap = true;
            }
            ServerMsg::AoiSync { .. } => {}
            other => panic!("unexpected msg during WS hexagram challenge: {other:?}"),
        }
    }

    owner.close().await;
    rival.close().await;
    gw.shutdown();
}
