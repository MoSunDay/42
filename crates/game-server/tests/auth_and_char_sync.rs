use std::time::{SystemTime, UNIX_EPOCH};

use game_core::compute_character_stats;
use game_data::{ClassId, GameData, GemKind};
use game_server::auth::{verify_password, AuthCharService};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{ClientMsg, GameErrorCode, ServerMsg, TalentAllocation};

fn temp_db_path(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("xianmeng_auth_test_{tag}_{nanos}.sqlite"))
}

#[tokio::test]
async fn strict_auth_register_login_and_salted_password_hash() {
    let gw = RunningGateway::start(GatewayConfig {
        allow_auto_register_on_login: false,
        ..Default::default()
    })
    .await
    .unwrap();
    let mut c = WsBinaryClient::connect(gw.local_addr).await.unwrap();

    // 1. Unknown user login MUST fail when strict auth enabled
    c.send_msg(&ClientMsg::Login {
        username: "nobody".into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    assert!(matches!(
        c.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::AuthFailed,
            ..
        }
    ));

    // 2. Register succeeds & stores stretched salted SHA-256 (never plaintext!)
    c.send_msg(&ClientMsg::Register {
        username: "alice_dao".into(),
        password: "StrongPassword!42".into(),
    })
    .await
    .unwrap();
    assert!(matches!(
        c.recv_msg().await.unwrap(),
        ServerMsg::LoginOk {
            has_char: false,
            ..
        }
    ));

    let stored_hash: String = gw
        .state
        .db
        .with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT password_hash FROM accounts WHERE username = 'alice_dao'",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_ne!(stored_hash, "StrongPassword!42");
    assert!(stored_hash.contains('$'));
    assert!(verify_password(&stored_hash, "StrongPassword!42"));
    assert!(!verify_password(&stored_hash, "WrongPassword"));

    // 3. Duplicate register rejected cleanly
    let mut c2 = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    c2.send_msg(&ClientMsg::Register {
        username: "alice_dao".into(),
        password: "other".into(),
    })
    .await
    .unwrap();
    assert!(matches!(
        c2.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::CharacterAlreadyExists,
            ..
        }
    ));

    // 4. Wrong password rejected
    c2.send_msg(&ClientMsg::Login {
        username: "alice_dao".into(),
        password: "wrong".into(),
    })
    .await
    .unwrap();
    assert!(matches!(
        c2.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::AuthFailed,
            ..
        }
    ));

    // 5. Correct password succeeds
    c2.send_msg(&ClientMsg::Login {
        username: "alice_dao".into(),
        password: "StrongPassword!42".into(),
    })
    .await
    .unwrap();
    assert!(matches!(
        c2.recv_msg().await.unwrap(),
        ServerMsg::LoginOk {
            has_char: false,
            ..
        }
    ));

    c.close().await;
    c2.close().await;
    gw.shutdown();
}

#[tokio::test]
async fn create_char_starter_kit_talents_and_live_gem_potential_jade_sync() {
    let data = GameData::load_embedded().unwrap();
    let gw = RunningGateway::start(GatewayConfig {
        allow_auto_register_on_login: false,
        ..Default::default()
    })
    .await
    .unwrap();
    let mut c = WsBinaryClient::connect(gw.local_addr).await.unwrap();

    c.send_msg(&ClientMsg::Register {
        username: "healer_main".into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    let session_token = match c.recv_msg().await.unwrap() {
        ServerMsg::LoginOk {
            session_token,
            has_char,
        } => {
            assert!(!has_char);
            session_token
        }
        other => panic!("expected LoginOk, got {other:?}"),
    };

    // 1. Create Jishi character -> instant starter kit + 6 base-1 core skills + 6 build points
    c.send_msg(&ClientMsg::CreateChar {
        name: "济世青莲".into(),
        class_id: ClassId::Jishi,
    })
    .await
    .unwrap();
    let init_snap = match c.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => *s,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };
    assert_eq!(init_snap.class_id, ClassId::Jishi);
    assert_eq!(init_snap.unlocked_skills.len(), 6);
    assert_eq!(init_snap.skill_points_total, 6);
    assert!(init_snap.talents.is_empty());
    assert!(
        init_snap.equipment.is_empty(),
        "new hero starts in default plain white under-robe (素白中衣) with zero pre-minted outer gear"
    );
    assert!(!init_snap.crafting_materials.is_empty());
    assert_eq!(init_snap.artifacts.len(), 2);
    assert_eq!(init_snap.pets.len(), 1);
    assert_eq!(init_snap.pets[0].archetype_id, "pet_yunling");
    assert_eq!(init_snap.medicines.len(), 2);
    assert_eq!(
        init_snap.stats,
        compute_character_stats(&data, ClassId::Jishi, &init_snap.equipment).unwrap()
    );

    // Duplicate character creation on same account rejected
    c.send_msg(&ClientMsg::CreateChar {
        name: "小号".into(),
        class_id: ClassId::Tianjian,
    })
    .await
    .unwrap();
    assert!(matches!(
        c.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::CharacterAlreadyExists,
            ..
        }
    ));

    // 2. Allocate mutually exclusive branches -> rejected with InvalidTalentAllocation
    c.send_msg(&ClientMsg::AllocateTalents {
        allocations: vec![
            TalentAllocation {
                talent_id: "js_phys_immune_ward".into(),
                rank: 1,
            },
            TalentAllocation {
                talent_id: "js_magic_aoe_wrath".into(),
                rank: 1,
            },
        ],
    })
    .await
    .unwrap();
    assert!(matches!(
        c.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::InvalidTalentAllocation,
            ..
        }
    ));

    // 3. Allocate valid 6-point tactical build unlocking `jishi_phys_ward` (1-turn phys immune ward)
    c.send_msg(&ClientMsg::AllocateTalents {
        allocations: vec![
            TalentAllocation {
                talent_id: "js_phys_immune_ward".into(),
                rank: 2,
            },
            TalentAllocation {
                talent_id: "js_group_heal".into(),
                rank: 2,
            },
            TalentAllocation {
                talent_id: "js_single_heal".into(),
                rank: 2,
            },
        ],
    })
    .await
    .unwrap();
    let talent_snap = match c.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => *s,
        other => panic!("expected CharSnapshot after AllocateTalents, got {other:?}"),
    };
    assert_eq!(talent_snap.unlocked_skills.len(), 7);
    assert!(talent_snap
        .unlocked_skills
        .iter()
        .any(|id| id == "jishi_phys_ward"));
    assert!(!talent_snap
        .unlocked_skills
        .iter()
        .any(|id| id == "jishi_lotus_wrath"));

    // 4. Forge -> Identify -> Equip a weapon from starter materials, then socket Lv1..Lv6 Chiyang gems!
    let (weapon_id, talent_snap) = game_server::equip_forge::craft_identify_and_equip(
        &gw.state.db,
        &data,
        init_snap.char_id,
        "app_weapon_qingfeng_sword",
        404,
    )
    .unwrap();
    for lvl in 1..=7u8 {
        AuthCharService::grant_gems(&gw.state.db, &data, init_snap.char_id, GemKind::Chiyang, lvl, 1)
            .unwrap();
    }

    let mut prev_patk = talent_snap.stats.patk;
    for lvl in 1..=6u8 {
        c.send_msg(&ClientMsg::SocketGem {
            equip_id: weapon_id,
            gem_kind: GemKind::Chiyang,
            target_level: lvl,
        })
        .await
        .unwrap();
        let snap = match c.recv_msg().await.unwrap() {
            ServerMsg::CharSnapshot(s) => *s,
            other => panic!("expected CharSnapshot after gem Lv{lvl}, got {other:?}"),
        };
        assert_eq!(
            snap.stats,
            compute_character_stats(&data, ClassId::Jishi, &snap.equipment).unwrap()
        );
        assert!(snap.stats.patk > prev_patk);
        prev_patk = snap.stats.patk;
    }

    // 5. Lv7 gem MUST be rejected before irreversible Potential activation!
    c.send_msg(&ClientMsg::SocketGem {
        equip_id: weapon_id,
        gem_kind: GemKind::Chiyang,
        target_level: 7,
    })
    .await
    .unwrap();
    assert!(matches!(
        c.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::PotentialActivationRequired,
            ..
        }
    ));

    // Unconfirmed activation rejected
    c.send_msg(&ClientMsg::ActivatePotential {
        equip_id: weapon_id,
        confirmed: false,
    })
    .await
    .unwrap();
    assert!(matches!(
        c.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::PotentialConfirmationRequired,
            ..
        }
    ));

    // Confirmed Potential activation succeeds & boosts stats immediately
    c.send_msg(&ClientMsg::ActivatePotential {
        equip_id: weapon_id,
        confirmed: true,
    })
    .await
    .unwrap();
    let pot_snap = match c.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => *s,
        other => panic!("expected CharSnapshot after ActivatePotential, got {other:?}"),
    };
    let w_after_pot = pot_snap
        .equipment
        .iter()
        .find(|e| e.item_id == weapon_id)
        .unwrap();
    assert!(w_after_pot.potential_active);
    assert_eq!(pot_snap.stats.patk, prev_patk);
    assert_eq!(
        pot_snap.stats,
        compute_character_stats(&data, ClassId::Jishi, &pot_snap.equipment).unwrap()
    );

    // Now Lv7 gem succeeds: adds BOTH Lv7 gem stats AND extra Potential main-stat % multiplier!
    c.send_msg(&ClientMsg::SocketGem {
        equip_id: weapon_id,
        gem_kind: GemKind::Chiyang,
        target_level: 7,
    })
    .await
    .unwrap();
    let lv7_snap = match c.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => *s,
        other => panic!("expected CharSnapshot after Lv7 gem, got {other:?}"),
    };
    let w_lv7 = lv7_snap
        .equipment
        .iter()
        .find(|e| e.item_id == weapon_id)
        .unwrap();
    assert_eq!(w_lv7.gem_level, 7);
    let chiyang_step = data
        .gems
        .gems
        .iter()
        .find(|g| g.kind == GemKind::Chiyang)
        .unwrap()
        .value_per_level;
    assert!(
        lv7_snap.stats.patk > pot_snap.stats.patk + chiyang_step,
        "Lv7 potential gem should add both gem stat and potential multiplier"
    );
    assert_eq!(
        lv7_snap.stats,
        compute_character_stats(&data, ClassId::Jishi, &lv7_snap.equipment).unwrap()
    );

    // 6. Grant 1 S-grade 「太虚定灵玉」 and apply via WS -> CharSnapshot reflects extension_charges == 1
    gw.state
        .db
        .with_immediate_tx(|tx| {
            tx.execute(
                "UPDATE characters SET spirit_anchor_jades = 1 WHERE char_id = ?1",
                [init_snap.char_id as i64],
            )?;
            Ok(())
        })
        .unwrap();
    c.send_msg(&ClientMsg::ApplySpiritAnchorJade {
        equip_id: weapon_id,
    })
    .await
    .unwrap();
    let jade_snap = match c.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => *s,
        other => panic!("expected CharSnapshot after jade, got {other:?}"),
    };
    assert_eq!(jade_snap.spirit_anchor_jades, 0);
    assert_eq!(
        jade_snap
            .equipment
            .iter()
            .find(|e| e.item_id == weapon_id)
            .unwrap()
            .extension_charges,
        1
    );

    // 7. Reconnect via ResumeSession -> immediately receives LoginOk(has_char=true) + persisted CharSnapshot!
    drop(c);
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    let mut c_resumed = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    c_resumed
        .send_msg(&ClientMsg::ResumeSession {
            token: session_token,
        })
        .await
        .unwrap();
    assert!(matches!(
        c_resumed.recv_msg().await.unwrap(),
        ServerMsg::LoginOk { has_char: true, .. }
    ));
    let resumed_snap = match c_resumed.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => *s,
        other => panic!("expected CharSnapshot on ResumeSession, got {other:?}"),
    };
    assert_eq!(resumed_snap.stats, jade_snap.stats);
    assert!(resumed_snap
        .unlocked_skills
        .iter()
        .any(|id| id == "jishi_phys_ward"));

    c_resumed.close().await;
    gw.shutdown();
}

#[tokio::test]
async fn character_and_talent_bonuses_persist_across_full_gateway_restart() {
    let db_path = temp_db_path("restart_sync");
    let expected_snap;

    // Boot 1: register, create Lingxu, invest speed + seal-artifact build
    {
        let gw = RunningGateway::start(GatewayConfig {
            db_path: Some(db_path.clone()),
            allow_auto_register_on_login: false,
            ..Default::default()
        })
        .await
        .unwrap();
        let mut c = WsBinaryClient::connect(gw.local_addr).await.unwrap();
        c.send_msg(&ClientMsg::Register {
            username: "sealer_pro".into(),
            password: "pw".into(),
        })
        .await
        .unwrap();
        assert!(matches!(c.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));

        c.send_msg(&ClientMsg::CreateChar {
            name: "灵虚一速".into(),
            class_id: ClassId::Lingxu,
        })
        .await
        .unwrap();
        let base_snap = match c.recv_msg().await.unwrap() {
            ServerMsg::CharSnapshot(s) => *s,
            other => panic!("expected CharSnapshot, got {other:?}"),
        };

        c.send_msg(&ClientMsg::AllocateTalents {
            allocations: vec![
                TalentAllocation {
                    talent_id: "lx_speed_mastery".into(),
                    rank: 3,
                },
                TalentAllocation {
                    talent_id: "lx_seal_artifact".into(),
                    rank: 2,
                },
                TalentAllocation {
                    talent_id: "lx_thunder_focus".into(),
                    rank: 1,
                },
            ],
        })
        .await
        .unwrap();
        let boosted_snap = match c.recv_msg().await.unwrap() {
            ServerMsg::CharSnapshot(s) => *s,
            other => panic!("expected boosted CharSnapshot, got {other:?}"),
        };
        assert!(boosted_snap.stats.spd > base_snap.stats.spd);
        assert_eq!(
            boosted_snap.stats.seal_hit_pct,
            base_snap.stats.seal_hit_pct + 11
        );
        expected_snap = boosted_snap;

        c.close().await;
        gw.shutdown();
    }

    // Boot 2: fresh server instance opening same SQLite WAL DB
    {
        let gw = RunningGateway::start(GatewayConfig {
            db_path: Some(db_path.clone()),
            allow_auto_register_on_login: false,
            ..Default::default()
        })
        .await
        .unwrap();
        let mut c = WsBinaryClient::connect(gw.local_addr).await.unwrap();
        c.send_msg(&ClientMsg::Login {
            username: "sealer_pro".into(),
            password: "pw".into(),
        })
        .await
        .unwrap();
        assert!(matches!(
            c.recv_msg().await.unwrap(),
            ServerMsg::LoginOk { has_char: true, .. }
        ));
        let restored_snap = match c.recv_msg().await.unwrap() {
            ServerMsg::CharSnapshot(s) => *s,
            other => panic!("expected restored CharSnapshot, got {other:?}"),
        };
        assert_eq!(restored_snap.char_id, expected_snap.char_id);
        assert_eq!(restored_snap.stats, expected_snap.stats);
        assert_eq!(restored_snap.talents, expected_snap.talents);

        c.close().await;
        gw.shutdown();
    }

    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}
