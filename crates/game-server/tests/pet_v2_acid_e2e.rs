//! End-to-End ACID & Binary WebSocket Integration Tests for Pet System v2:
//! - Migration v3 idempotency & `PetSnapshot` v2 persistence
//! - WS `LearnPetBook` -> `FusePets` (`<= 9` skills, parents consumed, silver sink)
//! - WS `UsePetUpgradePill` (Low -> High +7 score, rollback w/o pill loss when zero low skills)
//! - WS `IgnitePetBurn` (double-confirm +10% stats, hard lock vs Market / Fusion / Wash / Release)
//! - Atomic World Guild War burned-pet destruction across ALL locations + idempotency
//! - Real multi-thread OS WAL SQLite concurrent double-fusion anti-duplication stress test

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use game_core::build_rated_pet;
use game_data::{ClassId, GameData};
use game_server::auth::AuthCharService;
use game_server::db::Database;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use game_server::pet_service::{
    fuse_pets_tx, grant_pet, grant_pet_skill_book, grant_pet_upgrade_pills, ignite_pet_burn_tx,
};
use game_server::war_settlement::settle_war_epoch_atomic;
use shared_proto::{CharSnapshot, ClientMsg, ServerMsg};

fn temp_db_path(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    std::env::temp_dir().join(format!("xianmeng_pet_v2_{tag}_{nanos}.sqlite"))
}

async fn recv_matching<F>(ws: &mut WsBinaryClient, pred: F) -> ServerMsg
where
    F: Fn(&ServerMsg) -> bool,
{
    for _ in 0..20 {
        let msg = ws.recv_msg().await.expect("ws msg");
        if pred(&msg) {
            return msg;
        }
    }
    panic!("did not receive expected message within 20 frames");
}

#[tokio::test]
async fn ws_e2e_book_fusion_pill_burn_locks_and_world_war_atomic_destruction() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let mut ws = WsBinaryClient::connect(gw.local_addr).await.unwrap();

    ws.send_msg(&ClientMsg::Register {
        username: "pet_master_v2".into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    assert!(matches!(ws.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));

    ws.send_msg(&ClientMsg::CreateChar {
        name: "灵兽宗师".into(),
        class_id: ClassId::Tianjian,
    })
    .await
    .unwrap();
    let snap0: CharSnapshot = match ws.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => *s,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };
    let cid = snap0.char_id;
    let data = &gw.state.data;

    // Seed 4 v2 pets: main + sub (for fusion), safe_pet (unburned survivor), future_pet (epoch 2 burn)
    let p_main = build_rated_pet(
        data, 90_001, "pet_cangyuan_chi", 122,
        vec![
            "sp_dragon_rend".into(), "p_phys_crit_low".into(), "p_ambush_low".into(),
            "p_might_low".into(), "p_vitality_low".into(),
        ],
        1,
    ).unwrap();
    let p_sub = build_rated_pet(
        data, 90_002, "pet_jianzhong_spirit", 120,
        vec![
            "sp_blade_tempest".into(), "p_lifesteal_low".into(), "p_iron_guard_low".into(),
            "p_revive_lotus_low".into(), "p_swift_low".into(),
        ],
        1,
    ).unwrap();
    let p_safe = build_rated_pet(
        data, 90_003, "pet_yunling", 108,
        vec!["p_stealth_low".into(), "p_swift_low".into()],
        1,
    ).unwrap();
    let p_future = build_rated_pet(
        data, 90_004, "pet_xuanjia_turtle", 118,
        vec!["p_iron_guard_high".into(), "p_vitality_high".into()],
        1,
    ).unwrap();
    for p in [&p_main, &p_sub, &p_safe, &p_future] {
        grant_pet(&gw.state.db, cid, p).unwrap();
    }
    grant_pet_upgrade_pills(&gw.state.db, cid, 2).unwrap();
    grant_pet_skill_book(&gw.state.db, cid, "p_pursuit_low", 1).unwrap();

    // 1. LearnPetBook over WS
    ws.send_msg(&ClientMsg::LearnPetBook { pet_id: 90_003, skill_id: "p_pursuit_low".into() }).await.unwrap();
    let snap_book = match recv_matching(&mut ws, |m| matches!(m, ServerMsg::CharSnapshot(_))).await {
        ServerMsg::CharSnapshot(s) => *s,
        _ => unreachable!(),
    };
    assert_eq!(snap_book.pet_upgrade_pills, 2);
    assert!(snap_book.pet_skill_books.is_empty(), "consumed 1 skill book");
    let safe_after_book = snap_book.pets.iter().find(|p| p.pet_id == 90_003).unwrap();
    assert!(safe_after_book.skills.contains(&"p_pursuit_low".to_string()));

    // 2. FusePets over WS (90_001 + 90_002 -> new offspring <= 9 skills, parents deleted, -25k silver)
    let silver_before = snap_book.silver;
    ws.send_msg(&ClientMsg::FusePets { main_pet_id: 90_001, sub_pet_id: 90_002 }).await.unwrap();
    let fused = match recv_matching(&mut ws, |m| matches!(m, ServerMsg::PetFusionResult { .. })).await {
        ServerMsg::PetFusionResult { new_pet, consumed_ids, silver_balance } => {
            assert_eq!(consumed_ids, [90_001, 90_002]);
            assert_eq!(silver_balance, silver_before - 25_000);
            assert!(new_pet.skills.len() >= 2 && new_pet.skills.len() <= 9);
            assert_eq!(new_pet.generation, 2);
            new_pet
        }
        _ => unreachable!(),
    };
    let snap_fused = match recv_matching(&mut ws, |m| matches!(m, ServerMsg::CharSnapshot(_))).await {
        ServerMsg::CharSnapshot(s) => *s,
        _ => unreachable!(),
    };
    assert!(!snap_fused.pets.iter().any(|p| p.pet_id == 90_001 || p.pet_id == 90_002));

    // 3. UsePetUpgradePill on p_safe (has low skills) -> upgrades 1 Low -> High (+7 score)
    let old_score = safe_after_book.rating_score;
    ws.send_msg(&ClientMsg::UsePetUpgradePill { pet_id: 90_003 }).await.unwrap();
    match recv_matching(&mut ws, |m| matches!(m, ServerMsg::PetSkillUpgraded { .. })).await {
        ServerMsg::PetSkillUpgraded { pet_id, from_skill_id, to_skill_id, new_rating_score, remaining_pills, .. } => {
            assert_eq!(pet_id, 90_003);
            assert!(from_skill_id.ends_with("_low") && to_skill_id.ends_with("_high"));
            assert_eq!(new_rating_score, old_score + 7);
            assert_eq!(remaining_pills, 1);
        }
        _ => unreachable!(),
    }
    let _ = recv_matching(&mut ws, |m| matches!(m, ServerMsg::CharSnapshot(_))).await;

    // Using pill on p_future (ZERO low skills) MUST return Error WITHOUT consuming remaining 1 pill!
    ws.send_msg(&ClientMsg::UsePetUpgradePill { pet_id: 90_004 }).await.unwrap();
    assert!(matches!(recv_matching(&mut ws, |m| matches!(m, ServerMsg::Error { .. })).await, ServerMsg::Error { .. }));
    let snap_check = AuthCharService::build_char_snapshot(&gw.state.db, data, cid).unwrap();
    assert_eq!(snap_check.pet_upgrade_pills, 1, "rejected upgrade pill MUST NOT be consumed");

    // 4. IgnitePetBurn: unconfirmed rejected, confirmed +10% all 7 base stats & locks Market/Fusion/Wash/Release
    ws.send_msg(&ClientMsg::IgnitePetBurn { pet_id: fused.pet_id, confirmed: false }).await.unwrap();
    assert!(matches!(recv_matching(&mut ws, |m| matches!(m, ServerMsg::Error { .. })).await, ServerMsg::Error { .. }));

    let before_hp = fused.stats.hp;
    ws.send_msg(&ClientMsg::IgnitePetBurn { pet_id: fused.pet_id, confirmed: true }).await.unwrap();
    let snap_burned = match recv_matching(&mut ws, |m| matches!(m, ServerMsg::CharSnapshot(_))).await {
        ServerMsg::CharSnapshot(s) => *s,
        _ => unreachable!(),
    };
    let burned_pet = snap_burned.pets.iter().find(|p| p.pet_id == fused.pet_id).unwrap();
    assert!(burned_pet.burn_active && !burned_pet.tradable);
    assert_eq!(burned_pet.burn_war_epoch, Some(1));
    assert_eq!(burned_pet.stats.hp, ((before_hp as f64) * 1.10).round() as u32);

    // Anti-evasion hard locks: Market / Fusion / Wash / Release ALL rejected!
    for forbidden in [
        ClientMsg::MarketListItem { item_id: fused.pet_id, price_silver: 10_000 },
        ClientMsg::FusePets { main_pet_id: fused.pet_id, sub_pet_id: 90_003 },
        ClientMsg::WashPetAptitude { pet_id: fused.pet_id },
        ClientMsg::ReleasePet { pet_id: fused.pet_id },
    ] {
        ws.send_msg(&forbidden).await.unwrap();
        assert!(
            matches!(recv_matching(&mut ws, |m| matches!(m, ServerMsg::Error { .. })).await, ServerMsg::Error { .. }),
            "burned pet MUST reject {forbidden:?}"
        );
    }

    // Ignite p_future for epoch 2 (must survive epoch 1 settlement!)
    ignite_pet_burn_tx(&gw.state.db, data, cid, 90_004, 2, true).unwrap();

    // 5. World Guild War Epoch 1 Atomic Settlement -> destroys epoch-1 burned pet, spares safe & epoch-2!
    let outcome = settle_war_epoch_atomic(
        &gw.state.db, data, &gw.state.world, &gw.state.guilds,
        &gw.state.guild_war, &gw.state.war_auctions, &gw.state.sessions,
        1, &[], 1, 777,
    ).unwrap();
    assert!(!outcome.already_settled);
    assert_eq!(outcome.destroyed_pets_count, 1);
    assert_eq!(outcome.affected_pets.len(), 1);
    assert_eq!(outcome.affected_pets[0].pet_id, fused.pet_id);

    // Online WS client receives WarSettlement report with personal_pets & refreshed CharSnapshot!
    match recv_matching(&mut ws, |m| matches!(m, ServerMsg::WarSettlement(_))).await {
        ServerMsg::WarSettlement(rep) => {
            assert_eq!(rep.destroyed_pets_count, 1);
            assert_eq!(rep.personal_pets.len(), 1);
            assert_eq!(rep.personal_pets[0].pet_id, fused.pet_id);
        }
        _ => unreachable!(),
    }
    let snap_post_war = match recv_matching(&mut ws, |m| matches!(m, ServerMsg::CharSnapshot(_))).await {
        ServerMsg::CharSnapshot(s) => *s,
        _ => unreachable!(),
    };
    assert!(!snap_post_war.pets.iter().any(|p| p.pet_id == fused.pet_id), "burned pet disappeared after world war");
    assert!(snap_post_war.pets.iter().any(|p| p.pet_id == 90_003), "unburned pet survived");
    assert!(snap_post_war.pets.iter().any(|p| p.pet_id == 90_004), "epoch-2 burned pet survived epoch 1");

    // Strictly idempotent on repeat epoch-1 call
    let repeat = settle_war_epoch_atomic(
        &gw.state.db, data, &gw.state.world, &gw.state.guilds,
        &gw.state.guild_war, &gw.state.war_auctions, &gw.state.sessions,
        1, &[], 1, 777,
    ).unwrap();
    assert!(repeat.already_settled && repeat.destroyed_pets_count == 0);

    // 6. ReleasePet succeeds cleanly on unburned pet 90_003
    ws.send_msg(&ClientMsg::ReleasePet { pet_id: 90_003 }).await.unwrap();
    let snap_rel = match recv_matching(&mut ws, |m| matches!(m, ServerMsg::CharSnapshot(_))).await {
        ServerMsg::CharSnapshot(s) => *s,
        _ => unreachable!(),
    };
    assert!(!snap_rel.pets.iter().any(|p| p.pet_id == 90_003));
    gw.shutdown();
}

#[test]
fn concurrent_double_fusion_zero_duplication_and_migration_v3_idempotency() {
    let db_path = temp_db_path("concurrent_fusion");
    let data = Arc::new(GameData::load_embedded().unwrap());
    let db = Database::open(&db_path).unwrap();
    // Re-open same file-backed DB to verify migration v3 is strictly idempotent
    drop(Database::open(&db_path).unwrap());

    let acc = AuthCharService::register(&db, "conc_fuser", "pw").unwrap();
    let (cid, snap) = AuthCharService::create_character(&db, &data, acc, "并发炼灵者", ClassId::Lingxu).unwrap();

    let p1 = build_rated_pet(&data, 88_001, "pet_cangyuan_chi", 115, vec!["p_might_low".into(), "p_phys_crit_low".into()], 1).unwrap();
    let p2 = build_rated_pet(&data, 88_002, "pet_jiuwei_fox", 115, vec!["p_magic_amp_low".into(), "p_swift_low".into()], 1).unwrap();
    grant_pet(&db, cid, &p1).unwrap();
    grant_pet(&db, cid, &p2).unwrap();

    // 8 independent OS threads hammering SQLite WAL simultaneously on the same parents!
    let mut handles = Vec::new();
    for i in 0..8u64 {
        let h_db = db.open_independent_handle().unwrap();
        let h_data = Arc::clone(&data);
        handles.push(std::thread::spawn(move || {
            fuse_pets_tx(&h_db, &h_data, cid, 88_001, 88_002, 5000 + i).is_ok()
        }));
    }
    let ok_count: usize = handles.into_iter().map(|h| h.join().unwrap()).filter(|&ok| ok).count();
    assert_eq!(ok_count, 1, "strictly ONE concurrent fusion may succeed; zero duplication!");

    let after = AuthCharService::build_char_snapshot(&db, &data, cid).unwrap();
    assert_eq!(after.silver, snap.silver - 25_000, "silver deducted strictly once");
    assert!(!after.pets.iter().any(|p| p.pet_id == 88_001 || p.pet_id == 88_002));
    assert_eq!(after.pets.iter().filter(|p| p.generation == 2).count(), 1);

    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(db_path.with_extension("sqlite-wal"));
    let _ = std::fs::remove_file(db_path.with_extension("sqlite-shm"));
}

#[tokio::test]
async fn live_ws_twenty_pet_carry_slots_and_21st_slot_rejection() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let mut ws = WsBinaryClient::connect(gw.local_addr).await.unwrap();

    ws.send_msg(&ClientMsg::Register {
        username: "carry20_user".into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    let _ = recv_matching(&mut ws, |m| matches!(m, ServerMsg::LoginOk { .. })).await;
    ws.send_msg(&ClientMsg::CreateChar {
        name: "二十宠修士".into(),
        class_id: ClassId::Jishi,
    })
    .await
    .unwrap();
    let snap: CharSnapshot = match recv_matching(&mut ws, |m| matches!(m, ServerMsg::CharSnapshot(_))).await {
        ServerMsg::CharSnapshot(s) => *s,
        _ => unreachable!(),
    };

    let archetypes = [
        "pet_yunling",
        "pet_xuanjia_turtle",
        "pet_jiuwei_fox",
        "pet_cangyuan_chi",
        "pet_moyu_golem",
    ];
    let mut pet_ids = Vec::with_capacity(21);
    for idx in 0..21usize {
        let pid = 99_000 + idx as u64;
        let pet = build_rated_pet(
            &gw.state.data,
            pid,
            archetypes[idx % archetypes.len()],
            105,
            vec!["p_swift_low".into()],
            1,
        )
        .unwrap();
        grant_pet(&gw.state.db, snap.char_id, &pet).unwrap();
        pet_ids.push(pid);
    }

    let mut last_snap = snap;
    for slot in 0..20u8 {
        ws.send_msg(&ClientMsg::SetPetLoadout {
            pet_id: pet_ids[slot as usize],
            loadout_slot: slot,
        })
        .await
        .unwrap();
        if let ServerMsg::CharSnapshot(s) =
            recv_matching(&mut ws, |m| matches!(m, ServerMsg::CharSnapshot(_))).await
        {
            last_snap = *s;
        }
    }
    let carried: Vec<u8> = last_snap
        .pets
        .iter()
        .filter_map(|p| p.loadout_slot)
        .collect();
    assert_eq!(carried.len(), 20, "all 20 carried slots (0..20) must persist");
    assert!(carried.contains(&0) && carried.contains(&19));

    // 21st slot (index 20) MUST be rejected with PetLoadoutLimitReached
    ws.send_msg(&ClientMsg::SetPetLoadout {
        pet_id: pet_ids[20],
        loadout_slot: 20,
    })
    .await
    .unwrap();
    match recv_matching(&mut ws, |m| matches!(m, ServerMsg::Error { .. })).await {
        ServerMsg::Error { code, .. } => {
            assert_eq!(code, shared_proto::GameErrorCode::PetLoadoutLimitReached);
        }
        other => panic!("expected PetLoadoutLimitReached, got {other:?}"),
    }

    // Switching starter (pet_ids[5] -> slot 0) MUST swap previous starter (pet_ids[0]) to slot 5 (never kick out!)
    ws.send_msg(&ClientMsg::SetPetLoadout {
        pet_id: pet_ids[5],
        loadout_slot: 0,
    })
    .await
    .unwrap();
    let swapped = match recv_matching(&mut ws, |m| matches!(m, ServerMsg::CharSnapshot(_))).await {
        ServerMsg::CharSnapshot(s) => *s,
        _ => unreachable!(),
    };
    assert_eq!(
        swapped.pets.iter().find(|p| p.pet_id == pet_ids[5]).and_then(|p| p.loadout_slot),
        Some(0)
    );
    assert_eq!(
        swapped.pets.iter().find(|p| p.pet_id == pet_ids[0]).and_then(|p| p.loadout_slot),
        Some(5),
        "previous starter must remain carried after switching starter"
    );

    // Setting slot = 255 (u8::MAX) cleanly puts pet to rest (`loadout_slot = None`)
    ws.send_msg(&ClientMsg::SetPetLoadout {
        pet_id: pet_ids[19],
        loadout_slot: u8::MAX,
    })
    .await
    .unwrap();
    let rested = match recv_matching(&mut ws, |m| matches!(m, ServerMsg::CharSnapshot(_))).await {
        ServerMsg::CharSnapshot(s) => *s,
        _ => unreachable!(),
    };
    assert_eq!(
        rested.pets.iter().find(|p| p.pet_id == pet_ids[19]).and_then(|p| p.loadout_slot),
        None
    );
    assert_eq!(rested.pets.iter().filter(|p| p.loadout_slot.is_some()).count(), 19);
    gw.shutdown();
}
