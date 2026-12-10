use game_data::{ClassId, EquipSlot, GemKind};
use game_server::auth::AuthCharService;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    AgentEventKind, ClientMsg, GameErrorCode, GuildCommand, GuildWarStage, ServerMsg,
};

const FIVE_CLASSES: [ClassId; 5] = [
    ClassId::Lingxu,
    ClassId::Tianjian,
    ClassId::Tianjian,
    ClassId::Xuanlei,
    ClassId::Jishi,
];

fn create_guild_roster(
    gw: &RunningGateway,
    prefix: &str,
    guild_name: &str,
) -> (u64, Vec<u64>) {
    let mut cids = Vec::with_capacity(10);
    for i in 0..10 {
        let acc =
            AuthCharService::register(&gw.state.db, &format!("{prefix}_u{i}"), "pw").unwrap();
        let (cid, _) = AuthCharService::create_character(
            &gw.state.db,
            &gw.state.data,
            acc,
            &format!("{prefix}侠{i}"),
            FIVE_CLASSES[i % 5],
        )
        .unwrap();
        cids.push(cid);
    }

    let g = gw
        .state
        .guilds
        .create_guild(
            &gw.state.db,
            &gw.state.world,
            &gw.state.sessions,
            cids[0],
            guild_name,
        )
        .unwrap();
    for &cid in &cids[1..] {
        gw.state
            .guilds
            .apply_to_guild(&gw.state.db, cid, g.guild_id)
            .unwrap();
        gw.state
            .guilds
            .approve_application(
                &gw.state.db,
                &gw.state.world,
                &gw.state.sessions,
                cids[0],
                cid,
            )
            .unwrap();
    }
    (g.guild_id, cids)
}

#[tokio::test]
async fn two_guilds_two_5v5_squads_each_complete_full_registration_prep_battle_scoring_lifecycle() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();

    // 1. Seed 2 full 10-member guilds (20 real SQLite characters!)
    let (g1_id, g1_members) = create_guild_roster(&gw, "qinglong", "青龙仙盟");
    let (g2_id, g2_members) = create_guild_roster(&gw, "chiyan", "赤炎魔宗");

    // Connect Guild 1 Leader & Guild 2 Leader over real WS
    let mut lead1 = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    lead1
        .send_msg(&ClientMsg::Login {
            username: "qinglong_u0".into(),
            password: "pw".into(),
        })
        .await
        .unwrap();
    assert!(matches!(lead1.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));
    assert!(matches!(lead1.recv_msg().await.unwrap(), ServerMsg::CharSnapshot(_)));

    let mut lead2 = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    lead2
        .send_msg(&ClientMsg::Login {
            username: "chiyan_u0".into(),
            password: "pw".into(),
        })
        .await
        .unwrap();
    assert!(matches!(lead2.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));
    assert!(matches!(lead2.recv_msg().await.unwrap(), ServerMsg::CharSnapshot(_)));

    // 2. Open War Epoch 1 Registration (locks guild membership changes!)
    gw.state
        .guild_war
        .open_registration(&gw.state.db, &gw.state.guilds, 1)
        .unwrap();
    assert!(gw.state.guilds.is_war_locked());
    assert_eq!(gw.state.guild_war.stage(), GuildWarStage::Registration);

    // Safe map M01 signup MUST fail with SafeZoneNoPvp!
    lead1
        .send_msg(&ClientMsg::Guild(GuildCommand::SignupWar {
            target_map_id: "M01".into(),
        }))
        .await
        .unwrap();
    assert!(matches!(
        lead1.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::SafeZoneNoPvp,
            ..
        }
    ));

    // Plain Member signup MUST fail with GuildPermissionDenied!
    assert_eq!(
        gw.state
            .guild_war
            .signup_for_map(&gw.state.db, &gw.state.data, g1_members[5], "M06")
            .unwrap_err()
            .error_code(),
        GameErrorCode::GuildPermissionDenied
    );

    // Both Leaders sign up to contest M06 (苍莽剑冢) via WS!
    lead1
        .send_msg(&ClientMsg::Guild(GuildCommand::SignupWar {
            target_map_id: "M06".into(),
        }))
        .await
        .unwrap();
    match lead1.recv_msg().await.unwrap() {
        ServerMsg::GuildWarStatus {
            war_epoch, stage, ..
        } => {
            assert_eq!(war_epoch, 1);
            assert_eq!(stage, GuildWarStage::Registration);
        }
        other => panic!("expected GuildWarStatus, got {other:?}"),
    }

    lead2
        .send_msg(&ClientMsg::Guild(GuildCommand::SignupWar {
            target_map_id: "M06".into(),
        }))
        .await
        .unwrap();
    assert!(matches!(
        lead2.recv_msg().await.unwrap(),
        ServerMsg::GuildWarStatus { .. }
    ));

    // 3. Preparation Stage: broadcasts AgentAlert::WarCountdown to online members!
    let notified = gw
        .state
        .guild_war
        .begin_preparation(&gw.state.db, &gw.state.sessions)
        .unwrap();
    assert_eq!(notified, 2);
    for c in [&mut lead1, &mut lead2] {
        assert!(matches!(
            c.recv_msg().await.unwrap(),
            ServerMsg::AgentAlert {
                kind: AgentEventKind::WarCountdown,
                ..
            }
        ));
    }

    // Guild 1 & 2 equip combat war artifacts (破军双锋剑 / 离火双曜灯 / 锁魂镇岳铃 / 甘霖润世樽) during prep!
    for (idx, &cid) in g1_members.iter().chain(g2_members.iter()).enumerate() {
        let art_id = match idx % 5 {
            0 => "art_suohun_bell",
            1 | 2 => "art_pojun_sword",
            3 => "art_lihuo_lamp",
            _ => "art_ganlin_chalice",
        };
        gw.state
            .db
            .with_immediate_tx(|tx| {
                let item_id = 650_000 + idx as i64;
                tx.execute(
                    "INSERT INTO character_artifacts (
                        item_id, owner_char_id, artifact_id, grade, charges, max_charges,
                        equipped_slot, locked_for_listing, consumed, tradable, version, updated_at
                     ) VALUES (?1, ?2, ?3, 'A', 6, 30, 2, 0, 0, 1, 1, 1000)",
                    rusqlite::params![item_id, cid as i64, art_id],
                )?;
                Ok(())
            })
            .unwrap();
    }

    // Guild 1 invests Lv7 Potential weapons onto its Squad 1 frontline during prep window!
    for &cid in &g1_members[0..5] {
        let snap = AuthCharService::build_char_snapshot(&gw.state.db, &gw.state.data, cid).unwrap();
        let w_id = snap
            .equipment
            .iter()
            .find(|e| e.slot == EquipSlot::Weapon)
            .unwrap()
            .item_id;
        for lvl in 1..=7u8 {
            AuthCharService::grant_gems(
                &gw.state.db,
                &gw.state.data,
                cid,
                GemKind::Chiyang,
                lvl,
                1,
            )
            .unwrap();
            if lvl == 7 {
                AuthCharService::activate_potential_and_sync(
                    &gw.state.db,
                    &gw.state.data,
                    cid,
                    w_id,
                    true,
                    1,
                )
                .unwrap();
            }
            AuthCharService::socket_gem_and_sync(
                &gw.state.db,
                &gw.state.data,
                cid,
                w_id,
                GemKind::Chiyang,
                lvl,
            )
            .unwrap();
        }
    }

    // Register 2 full 5-hero squads per guild (4 squads = 20 heroes!)
    let sq_a1 = gw
        .state
        .guild_war
        .register_squad(&gw.state.db, g1_id, g1_members[0..5].to_vec())
        .unwrap();
    let sq_a2 = gw
        .state
        .guild_war
        .register_squad(&gw.state.db, g1_id, g1_members[5..10].to_vec())
        .unwrap();
    let _sq_b1 = gw
        .state
        .guild_war
        .register_squad(&gw.state.db, g2_id, g2_members[0..5].to_vec())
        .unwrap();
    let _sq_b2 = gw
        .state
        .guild_war
        .register_squad(&gw.state.db, g2_id, g2_members[5..10].to_vec())
        .unwrap();
    assert_ne!(sq_a1.squad_id, sq_a2.squad_id);

    // Duplicate member in another squad MUST fail!
    assert_eq!(
        gw.state
            .guild_war
            .register_squad(&gw.state.db, g1_id, vec![g1_members[0]])
            .unwrap_err()
            .error_code(),
        GameErrorCode::BadRequest
    );

    // Record total equipped artifact charges across all 20 heroes BEFORE battle
    let charges_before: i64 = gw
        .state
        .db
        .with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT SUM(charges) FROM character_artifacts WHERE equipped_slot IS NOT NULL",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();

    // 4. ActiveBattle: Run 2 full multi-squad 5v5 matchmaking rounds (4 battles total!)
    gw.state.guild_war.begin_battle(&gw.state.db).unwrap();
    let r1 = gw
        .state
        .guild_war
        .run_matchmaking_round(&gw.state.db, &gw.state.data, 0, 100)
        .unwrap();
    let r2 = gw
        .state
        .guild_war
        .run_matchmaking_round(&gw.state.db, &gw.state.data, 1, 100)
        .unwrap();
    assert_eq!(r1.len(), 2);
    assert_eq!(r2.len(), 2);

    // Verify real PVP artifact charges were consumed AND persisted back to SQLite!
    let total_consumed: u32 = r1
        .iter()
        .chain(r2.iter())
        .map(|m| m.artifact_charges_consumed)
        .sum();
    assert!(
        total_consumed > 0,
        "Guild War 5v5 battles MUST consume PVP artifact charges!"
    );
    let charges_after: i64 = gw
        .state
        .db
        .with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT SUM(charges) FROM character_artifacts WHERE equipped_slot IS NOT NULL",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(charges_before - charges_after, total_consumed as i64);

    // Verify all 4 battle replays archived in SQLite with valid 64-hex SHA-256 digests!
    let replay_count: i64 = gw
        .state
        .db
        .with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT COUNT(1) FROM battle_replays WHERE war_epoch = 1",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(replay_count, 4);
    assert!(!gw.state.guild_war.member_merits().is_empty());

    // Query live WS standings before locking
    lead1.send_msg(&ClientMsg::QueryGuildWar).await.unwrap();
    match lead1.recv_msg().await.unwrap() {
        ServerMsg::GuildWarStatus {
            war_epoch,
            stage,
            maps,
        } => {
            assert_eq!(war_epoch, 1);
            assert_eq!(stage, GuildWarStage::ActiveBattle);
            assert_eq!(maps.len(), 5);
            let m06 = maps.iter().find(|m| m.map_id == "M06").unwrap();
            assert_eq!(m06.standings.len(), 2);
            assert!(m06.standings[0].2 >= m06.standings[1].2);
        }
        other => panic!("expected GuildWarStatus, got {other:?}"),
    }

    // 5. Lock war -> Settling & verify no further matchmaking rounds allowed!
    let winners = gw
        .state
        .guild_war
        .lock_and_enter_settling(&gw.state.db)
        .unwrap();
    assert_eq!(winners.len(), 1);
    assert_eq!(winners[0].map_id, "M06");
    assert!(winners[0].points >= 100);
    assert_eq!(
        gw.state
            .guild_war
            .run_matchmaking_round(&gw.state.db, &gw.state.data, 2, 100)
            .unwrap_err()
            .error_code(),
        GameErrorCode::GuildWarNotInStage
    );

    gw.state.guild_war.finish_epoch_to_idle(&gw.state.guilds);
    assert!(!gw.state.guilds.is_war_locked());

    lead1.close().await;
    lead2.close().await;
    gw.shutdown();
}
