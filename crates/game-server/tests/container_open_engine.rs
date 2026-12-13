//! Authoritative container / chest / pouch / choice-box opening engine integration & ACID tests.
//!
//! Covers:
//! 1. `RandomPool` single & batch (`<= 50`) opens (`box_gem_pouch_lv1_3`, `box_forge_material_satchel`,
//!    `box_guild_war_spoils` binding `item_treasure_chest`)
//! 2. `PlayerChoice` valid open (`box_minor_artifact_choice`, `box_pet_book_choice`)
//! 3. Illegal / missing / unauthorized choice interception (zero box loss, zero reward leak)
//! 4. Insufficient stock & batch > 50 rollback atomicity
//! 5. Turso MVCC concurrent multi-thread batch opening zero-overdraft & exact ledger conservation
//! 6. Live WS `ClientMsg::Inventory(InventoryAction::OpenContainerItem)` roundtrip

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use game_data::{ClassId, GameData, Grade, MAX_BATCH_OPEN_QTY};
use game_server::auth::AuthCharService;
use game_server::db::{Database, DbJournalMode, EntityDomainTag, ItemUid};
use game_server::inventory::{
    grant_items, open_container, query_character_stacks, query_item_ledger, ContainerKind,
    ItemGrant,
};
use shared_proto::{ClientMsg, GameErrorCode, InventoryAction, ServerMsg};

fn temp_db_path(label: &str) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(1);
    let id = N.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("xianitem_box_{}_{}_{}", std::process::id(), label, id));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    dir.join("containers.sqlite")
}

#[test]
fn random_pool_and_player_choice_validation_rollback_and_batch_limits() {
    let db = Database::open_in_memory().unwrap();
    let data = GameData::load_embedded().unwrap();
    let acc = AuthCharService::register(&db, "box_tester", "pw").unwrap();
    let (cid, init_snap) =
        AuthCharService::create_character(&db, &data, acc, "开箱掌柜", ClassId::Tianjian).unwrap();

    // Seed all 5 container types into bag
    grant_items(
        &db,
        &data,
        cid,
        &[
            ItemGrant::new("box_gem_pouch_lv1_3", 55),
            ItemGrant::new("box_forge_material_satchel", 5),
            ItemGrant::new("box_guild_war_spoils", 4),
            ItemGrant::new("box_minor_artifact_choice", 3),
            ItemGrant::new("box_pet_book_choice", 2),
        ],
        "seed_boxes",
    )
    .unwrap();

    // 1. Batch > 50 rejected cleanly with ZERO boxes consumed!
    let err_cap = open_container(&db, &data, cid, "box_gem_pouch_lv1_3", MAX_BATCH_OPEN_QTY + 1, None, 101)
        .unwrap_err();
    assert_eq!(err_cap.error_code(), GameErrorCode::BadRequest);
    let snap0 = AuthCharService::build_char_snapshot(&db, &data, cid).unwrap();
    assert_eq!(snap0.inventory.stack_count("box_gem_pouch_lv1_3", None), 55);

    // 2. RandomPool batch ×50 succeeds atomically in 1 tx & leaves exact 5!
    let batch50 = open_container(&db, &data, cid, "box_gem_pouch_lv1_3", 50, None, 202).unwrap();
    assert_eq!(batch50.qty_opened, 50);
    assert_eq!(batch50.rewards.len(), 50);
    assert!(batch50.summary.contains("初阶宝石灵囊"));
    let snap1 = AuthCharService::build_char_snapshot(&db, &data, cid).unwrap();
    assert_eq!(snap1.inventory.stack_count("box_gem_pouch_lv1_3", None), 5);
    let gem_sum: u32 = snap1.gems.iter().map(|g| g.count).sum();
    assert_eq!(gem_sum, 50, "all 50 gems from batch open must reconcile in InventoryView + legacy shadow");

    // 3. Insufficient stock rollback: own 5 pouches, attempt open 6 -> rejected, exact 5 left!
    let err_insuff = open_container(&db, &data, cid, "box_gem_pouch_lv1_3", 6, None, 303).unwrap_err();
    assert_eq!(err_insuff.error_code(), GameErrorCode::InsufficientCurrency);
    let snap2 = AuthCharService::build_char_snapshot(&db, &data, cid).unwrap();
    assert_eq!(snap2.inventory.stack_count("box_gem_pouch_lv1_3", None), 5);

    // 4. RandomPool rejects unexpected player choice argument
    let err_rand_choice = open_container(
        &db,
        &data,
        cid,
        "box_forge_material_satchel",
        1,
        Some("mat_taixu_prime_essence"),
        404,
    )
    .unwrap_err();
    assert_eq!(err_rand_choice.error_code(), GameErrorCode::BadRequest);
    assert_eq!(
        AuthCharService::build_char_snapshot(&db, &data, cid)
            .unwrap()
            .inventory
            .stack_count("box_forge_material_satchel", None),
        5
    );

    // 5. Open `box_guild_war_spoils` ×4 (bound to `item_treasure_chest` blueprint) -> guaranteed silver + spoils
    let spoils = open_container(&db, &data, cid, "box_guild_war_spoils", 4, None, 505).unwrap();
    assert_eq!(spoils.qty_opened, 4);
    assert!(spoils.rewards.len() >= 8); // 4 × (silver + 1 weighted spoil)
    let snap3 = AuthCharService::build_char_snapshot(&db, &data, cid).unwrap();
    assert_eq!(snap3.silver, init_snap.silver + 60_000);
    assert_eq!(snap3.inventory.stack_count("box_guild_war_spoils", None), 0);

    // 6. PlayerChoice illegal/missing choice interception (ZERO consumption!)
    assert_eq!(
        open_container(&db, &data, cid, "box_minor_artifact_choice", 1, None, 601)
            .unwrap_err()
            .error_code(),
        GameErrorCode::BadRequest
    );
    assert_eq!(
        open_container(
            &db,
            &data,
            cid,
            "box_minor_artifact_choice",
            1,
            Some("treasure_taixu_spirit_anchor_jade"),
            602
        )
        .unwrap_err()
        .error_code(),
        GameErrorCode::BadRequest
    );
    assert_eq!(
        open_container(
            &db,
            &data,
            cid,
            "box_minor_artifact_choice",
            1,
            Some("nonexistent_choice"),
            603
        )
        .unwrap_err()
        .error_code(),
        GameErrorCode::BadRequest
    );
    assert_eq!(
        AuthCharService::build_char_snapshot(&db, &data, cid)
            .unwrap()
            .inventory
            .stack_count("box_minor_artifact_choice", None),
        3,
        "illegal choice attempts must NEVER consume any boxes"
    );

    // 7. PlayerChoice valid batch open: 2× `box_minor_artifact_choice` -> 2 distinct Bing Artifact UIDs!
    let art_out = open_container(
        &db,
        &data,
        cid,
        "box_minor_artifact_choice",
        2,
        Some("art_chengfeng_seal"),
        701,
    )
    .unwrap();
    assert_eq!(art_out.rewards.len(), 2);
    let uid0 = art_out.rewards[0].item_uid.expect("uid0");
    let uid1 = art_out.rewards[1].item_uid.expect("uid1");
    assert_ne!(uid0, uid1);
    assert_eq!(ItemUid::domain(uid0), Some(EntityDomainTag::Artifact));
    assert_eq!(art_out.rewards[0].grade, Some(Grade::Bing));

    // 8. PlayerChoice valid open: `box_pet_book_choice` ×2 -> exact 2 pet books in InventoryView & legacy shadow
    let book_out = open_container(
        &db,
        &data,
        cid,
        "box_pet_book_choice",
        2,
        Some("book_pet_p_phys_combo_low"),
        801,
    )
    .unwrap();
    assert_eq!(book_out.rewards.len(), 1);
    assert_eq!(book_out.rewards[0].qty, 2);
    let snap4 = AuthCharService::build_char_snapshot(&db, &data, cid).unwrap();
    assert_eq!(snap4.inventory.stack_count("book_pet_p_phys_combo_low", None), 2);
    assert!(snap4.pet_skill_books.iter().any(|b| b.skill_id == "p_phys_combo_low" && b.count == 2));

    // Verify full ledger trail recorded both box debits and reward credits
    let ledger = query_item_ledger(&db, cid, Some("box_minor_artifact_choice"), None, 20).unwrap();
    let delta_sum: i64 = ledger.iter().map(|r| r.delta).sum();
    assert_eq!(delta_sum, 1, "3 seeded - 2 opened = 1 remaining");
}

#[tokio::test]
async fn turso_mvcc_concurrent_batch_container_open_zero_overdraft_and_ws_choice_open() {
    let path = temp_db_path("mvcc_race");
    let db = Arc::new(Database::open_with_mode(&path, DbJournalMode::Mvcc).unwrap());
    let data = Arc::new(GameData::load_embedded().unwrap());
    let acc = AuthCharService::register(&db, "box_racer", "pw").unwrap();
    let (cid, _) = AuthCharService::create_character(&db, &data, acc, "连开狂魔", ClassId::Lingxu).unwrap();

    // Seed 15 material satchels -> 10 concurrent threads each attempt batch open ×2 => EXACTLY 7 succeed, 1 left!
    grant_items(&db, &data, cid, &[ItemGrant::new("box_forge_material_satchel", 15)], "race_seed").unwrap();
    let mut handles = Vec::new();
    for i in 0..10u64 {
        let db_c = db.clone();
        let data_c = data.clone();
        handles.push(tokio::task::spawn_blocking(move || {
            open_container(&db_c, &data_c, cid, "box_forge_material_satchel", 2, None, 9000 + i).is_ok()
        }));
    }
    let mut ok = 0usize;
    for h in handles {
        if h.await.unwrap() {
            ok += 1;
        }
    }
    assert_eq!(ok, 7, "EXACTLY 7 of 10 concurrent batch×2 opens must succeed on 15 satchels");
    let rem: i64 = query_character_stacks(&db, cid, Some(ContainerKind::Bag))
        .unwrap()
        .into_iter()
        .filter(|s| s.item_def_id == "box_forge_material_satchel")
        .map(|s| s.count)
        .sum();
    assert_eq!(rem, 1, "exact 1 satchel must remain (15 - 7*2 = 1)");

    drop(db);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());

    // Live WS PlayerChoice OpenContainerItem check
    let gw = game_server::net::RunningGateway::start(Default::default()).await.unwrap();
    let mut ws = game_server::net::WsBinaryClient::connect(gw.local_addr).await.unwrap();
    ws.send_msg(&ClientMsg::Login { username: "ws_box_u".into(), password: "pw".into() }).await.unwrap();
    let _ = ws.recv_msg().await.unwrap();
    ws.send_msg(&ClientMsg::CreateChar { name: "自选开箱师".into(), class_id: ClassId::Jishi }).await.unwrap();
    let ws_cid = loop {
        if let ServerMsg::CharSnapshot(s) = ws.recv_msg().await.unwrap() {
            break s.char_id;
        }
    };
    grant_items(&gw.state.db, &gw.state.data, ws_cid, &[ItemGrant::new("box_pet_book_choice", 1)], "ws_seed").unwrap();
    ws.send_msg(&ClientMsg::Inventory(InventoryAction::OpenContainerItem {
        item_def_id: "box_pet_book_choice".into(),
        qty: 1,
        choice_item_def_id: Some("book_pet_p_revive_lotus_low".into()),
    }))
    .await
    .unwrap();
    let (mut got_fb, mut got_book) = (false, false);
    for _ in 0..6 {
        match ws.recv_msg().await.unwrap() {
            ServerMsg::CharSnapshot(s) => {
                if s.inventory.stack_count("book_pet_p_revive_lotus_low", None) == 1 {
                    got_book = true;
                }
            }
            ServerMsg::InventoryFeedback { summary, .. } => {
                assert!(summary.contains("百兽灵诀自选秘卷") && summary.contains("金莲续命"));
                got_fb = true;
                if got_book { break; }
            }
            _ => {}
        }
    }
    assert!(got_fb && got_book);
    gw.shutdown();
}
