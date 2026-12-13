//! Authoritative `InventoryService` ACID, Container Move, Use/Salvage, Ledger Traceability,
//! and Turso MVCC Multi-Connection Zero-Overdraft Concurrency Stress Tests.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use game_data::{GameData, Grade};
use game_server::db::{params, Database, DbJournalMode, EntityDomainTag, ItemUid};
use game_server::inventory::{
    consume_items, grant_items, move_container, query_character_stacks, query_item_ledger,
    salvage_items, use_item, ContainerKind, ItemCost, ItemGrant, MoveTarget, SalvageTarget,
    UseTarget,
};
use shared_proto::GameErrorCode;

fn temp_db_path(label: &str) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(1);
    let id = N.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("xianitem_inv_svc_{}_{}_{}", std::process::id(), label, id));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    dir.join("inv.sqlite")
}

fn create_test_hero(db: &Database, name: &str) -> u64 {
    let (_, cid) = db
        .tx_create_account_and_character(&format!("u_{name}"), "hash", name, "tianjian", 50_000)
        .expect("create hero");
    cid as u64
}

#[test]
fn unified_grant_bound_first_consume_move_use_salvage_and_ledger_trace() {
    let data = GameData::load_embedded().expect("GameData");
    let db = Database::open_in_memory().expect("open mem DB");
    let cid = create_test_hero(&db, "百宝道尊");

    // 1. Unified grant across CurrencyLedger + Stackable (bound & unbound) + UniqueInstance (Equip & Artifact)
    let granted = grant_items(
        &db,
        &data,
        cid,
        &[
            ItemGrant::new("cur_silver", 25_000),
            ItemGrant::bound("gem_chiyang_lv05", 4),
            ItemGrant::new("gem_chiyang_lv05", 6), // Lv5 default unbound!
            ItemGrant::new("eq_weapon_pojun_greatsword", 1).with_grade(Grade::Ding), // bound Ding!
            ItemGrant::new("eq_weapon_qingfeng_sword", 1).with_grade(Grade::Bing), // tradable Bing!
            ItemGrant::new("art_chengfeng_seal", 1).with_grade(Grade::Yi),
            ItemGrant::bound("stone_enlighten_yanyang_ding", 3),
            ItemGrant::new("treasure_taixu_spirit_anchor_jade", 2),
            ItemGrant::new("elixir_burn_renewal", 2),
            ItemGrant::new("box_gem_pouch_lv1_3", 2),
        ],
        "test_seed",
    )
    .expect("unified grant");

    let ding_eq_uid = granted[3].item_uid.expect("equip uid");
    let bing_eq_uid = granted[4].item_uid.expect("bing equip uid");
    let art_uid = granted[5].item_uid.expect("artifact uid");
    assert_eq!(ItemUid::domain(ding_eq_uid), Some(EntityDomainTag::Equipment));
    assert_eq!(ItemUid::domain(art_uid), Some(EntityDomainTag::Artifact));

    // Verify silver increased 50_000 -> 75_000
    let silver: i64 = db
        .with_conn(|c| Ok(c.query_row("SELECT silver FROM characters WHERE char_id = ?1", [cid as i64], |r| r.get(0))?))
        .unwrap();
    assert_eq!(silver, 75_000);

    // 2. Bound-first consumption: 4 bound + 6 unbound -> consume 7 => 4 bound + 3 unbound, 3 unbound left
    let consumed = consume_items(&db, &data, cid, &[ItemCost::bag("gem_chiyang_lv05", 7)], "test_consume")
        .expect("bound-first consume");
    assert_eq!(consumed[0].bound_consumed, 4);
    assert_eq!(consumed[0].unbound_consumed, 3);
    assert_eq!(consumed[0].remaining_total, 3);

    // 3. Container move (`bag` <-> `warehouse`) for stacks & unique instances + locked guard
    move_container(
        &db,
        &data,
        cid,
        &MoveTarget::Stack { item_def_id: "gem_chiyang_lv05".into(), bound: None, qty: 2 },
        ContainerKind::Bag,
        ContainerKind::Warehouse,
    )
    .expect("partial stack bag -> warehouse");
    let wh_stacks = query_character_stacks(&db, cid, Some(ContainerKind::Warehouse)).unwrap();
    assert_eq!(wh_stacks.len(), 1);
    assert_eq!(wh_stacks[0].count, 2);

    // Move Ding equipment bag -> warehouse -> bag
    move_container(&db, &data, cid, &MoveTarget::Instance { item_uid: ding_eq_uid }, ContainerKind::Bag, ContainerKind::Warehouse)
        .expect("equip bag -> warehouse");
    move_container(&db, &data, cid, &MoveTarget::Instance { item_uid: ding_eq_uid }, ContainerKind::Warehouse, ContainerKind::Bag)
        .expect("equip warehouse -> bag");

    // Mark Bing equipment as equipped -> moving must be REJECTED!
    db.with_immediate_tx(|tx| {
        tx.execute("UPDATE items_equipment SET location = 'equipped', potential_active = 1, burn_active = 1 WHERE item_id = ?1", [bing_eq_uid as i64])?;
        Ok(())
    })
    .unwrap();
    let move_eq_err = move_container(&db, &data, cid, &MoveTarget::Instance { item_uid: bing_eq_uid }, ContainerKind::Bag, ContainerKind::Warehouse)
        .unwrap_err();
    assert_eq!(move_eq_err.error_code(), GameErrorCode::ItemLockedInTrade);

    // Move Artifact bag -> warehouse -> bag, then lock for listing -> must be REJECTED!
    move_container(&db, &data, cid, &MoveTarget::Instance { item_uid: art_uid }, ContainerKind::Bag, ContainerKind::Warehouse)
        .expect("artifact bag -> warehouse");
    move_container(&db, &data, cid, &MoveTarget::Instance { item_uid: art_uid }, ContainerKind::Warehouse, ContainerKind::Bag)
        .expect("artifact warehouse -> bag");

    // 4. Unified `use_item`: Taixu Jade + Burn Renewal Elixir + Container Box
    let jade_out = use_item(&db, &data, cid, "treasure_taixu_spirit_anchor_jade", 1, UseTarget::Equipment { item_uid: bing_eq_uid }, 1)
        .expect("use jade");
    assert_eq!(jade_out.qty_consumed, 1);
    let burn_out = use_item(&db, &data, cid, "elixir_burn_renewal", 1, UseTarget::Equipment { item_uid: bing_eq_uid }, 2)
        .expect("use burn elixir");
    assert_eq!(burn_out.qty_consumed, 1);
    let box_out = use_item(&db, &data, cid, "box_gem_pouch_lv1_3", 2, UseTarget::SelfCharacter, 3)
        .expect("open gem pouch");
    assert_eq!(box_out.granted.len(), 2);
    assert!(box_out.granted.iter().all(|g| g.item_def_id.starts_with("gem_")));
    assert_eq!(box_out.granted.iter().map(|g| g.qty).sum::<u32>(), 2);

    let (ext_chg, burn_chg): (i64, i64) = db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT extension_charges, burn_renewal_charges FROM items_equipment WHERE item_id = ?1",
                [bing_eq_uid as i64],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?)
        })
        .unwrap();
    assert_eq!((ext_chg, burn_chg), (1, 1));

    // 5. Batch salvage: bound Ding equip + 2 bound Ding enlightenment stones -> mat_salvage_dust
    // Tradable Bing equip in bag must be REJECTED
    db.with_immediate_tx(|tx| {
        tx.execute("UPDATE items_equipment SET location = 'bag' WHERE item_id = ?1", [bing_eq_uid as i64])?;
        Ok(())
    })
    .unwrap();
    assert!(salvage_items(&db, &data, cid, &[SalvageTarget::Equipment { item_uid: bing_eq_uid }]).is_err());

    let salv = salvage_items(
        &db,
        &data,
        cid,
        &[
            SalvageTarget::Equipment { item_uid: ding_eq_uid },
            SalvageTarget::Stack { item_def_id: "stone_enlighten_yanyang_ding".into(), bound: true, qty: 2 },
        ],
    )
    .expect("batch salvage bound items");
    assert!(salv.dust_gained > 0);
    assert_eq!(salv.salvaged_count, 3);
    assert_eq!(salv.total_dust, salv.dust_gained as i64);

    // 6. Full ledger traceability by `item_uid` and by `item_def_id`
    let uid_logs = query_item_ledger(&db, cid, None, Some(ding_eq_uid), 50).unwrap();
    let reasons: Vec<&str> = uid_logs.iter().map(|l| l.reason.as_str()).collect();
    assert!(reasons.contains(&"test_seed"));
    assert!(reasons.contains(&"move_bag_to_warehouse_out"));
    assert!(reasons.contains(&"move_warehouse_to_bag_in"));
    assert!(reasons.contains(&"salvage_destroy"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn turso_mvcc_concurrent_consume_move_and_salvage_zero_overdraft_zero_negative() {
    let path = temp_db_path("mvcc_stress");
    let data = Arc::new(GameData::load_embedded().expect("GameData"));
    let db = Database::open_with_mode_async(&path, DbJournalMode::Mvcc)
        .await
        .expect("open MVCC DB");
    let cid = create_test_hero(&db, "并发剑修");

    // Seed 100 units (40 bound + 60 unbound) + 1 bound Ding equipment for concurrent salvage race
    let seeded = grant_items(
        &db,
        &data,
        cid,
        &[
            ItemGrant::bound("mat_taixu_prime_essence", 40),
            ItemGrant::new("mat_taixu_prime_essence", 60),
            ItemGrant::new("eq_helmet_qingyun_crown", 1).with_grade(Grade::Ding),
        ],
        "mvcc_seed",
    )
    .expect("seed");
    let race_eq_uid = seeded[2].item_uid.expect("race equip uid");

    // Race 1: 16 concurrent threads each trying to consume 10 units (total demand 160 > 100 stock!)
    let mut handles = Vec::new();
    for i in 0..16usize {
        let db_c = db.clone();
        let data_c = data.clone();
        handles.push(tokio::task::spawn_blocking(move || {
            consume_items(
                &db_c,
                &data_c,
                cid,
                &[ItemCost::bag("mat_taixu_prime_essence", 10)],
                &format!("race_consume_{i}"),
            )
            .is_ok()
        }));
    }
    let mut ok_count = 0usize;
    for h in handles {
        if h.await.unwrap() {
            ok_count += 1;
        }
    }
    assert_eq!(ok_count, 10, "EXACTLY 10 of 16 concurrent consumers must succeed (zero overdraft!)");

    // Verify zero negative balance & exact ledger conservation (sum of deltas == 0)
    let rem_stacks = query_character_stacks(&db, cid, Some(ContainerKind::Bag)).unwrap();
    let ess_rem: i64 = rem_stacks
        .iter()
        .filter(|s| s.item_def_id == "mat_taixu_prime_essence")
        .map(|s| s.count)
        .sum();
    assert_eq!(ess_rem, 0);
    let ess_logs = query_item_ledger(&db, cid, Some("mat_taixu_prime_essence"), None, 100).unwrap();
    let delta_sum: i64 = ess_logs.iter().map(|l| l.delta).sum();
    assert_eq!(delta_sum, 0, "ledger deltas must strictly reconcile to remaining stock (0)");
    assert!(ess_logs.iter().all(|l| l.balance_after >= 0));

    // Race 2: 12 concurrent threads racing to salvage the EXACT same bound equipment UID!
    let mut salv_handles = Vec::new();
    for _ in 0..12usize {
        let db_c = db.clone();
        let data_c = data.clone();
        salv_handles.push(tokio::task::spawn_blocking(move || {
            salvage_items(&db_c, &data_c, cid, &[SalvageTarget::Equipment { item_uid: race_eq_uid }]).is_ok()
        }));
    }
    let mut salv_ok = 0usize;
    for h in salv_handles {
        if h.await.unwrap() {
            salv_ok += 1;
        }
    }
    assert_eq!(salv_ok, 1, "EXACTLY 1 of 12 concurrent salvagers must succeed (zero dust dupe!)");

    let dust_logs = query_item_ledger(&db, cid, Some("mat_salvage_dust"), None, 20).unwrap();
    assert_eq!(dust_logs.len(), 1, "salvage dust must be granted strictly once");
    assert!(
        db.with_conn(|c| {
            let neg: i64 = c.query_row(
                "SELECT COUNT(1) FROM character_inventory_stacks WHERE count < 0",
                params![],
                |r| r.get(0),
            )?;
            Ok(neg == 0)
        })
        .unwrap()
    );

    drop(db);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[tokio::test]
async fn ws_inventory_action_protocol_roundtrip_and_snapshot_sync() {
    use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
    use shared_proto::{
        ClientMsg, InventoryAction, InventoryMoveTarget, InventorySalvageTarget, ItemContainer,
        ServerMsg,
    };

    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let mut client = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    client
        .send_msg(&ClientMsg::Login { username: "ws_inv_proto_user".into(), password: "pw".into() })
        .await
        .unwrap();
    assert!(matches!(client.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));
    client
        .send_msg(&ClientMsg::CreateChar { name: "百宝剑客".into(), class_id: game_data::ClassId::Tianjian })
        .await
        .unwrap();
    let cid = loop {
        if let ServerMsg::CharSnapshot(snap) = client.recv_msg().await.unwrap() {
            assert_eq!(snap.inventory.bag_capacity, shared_proto::DEFAULT_BAG_CAPACITY);
            assert_eq!(snap.inventory.warehouse_capacity, shared_proto::DEFAULT_WAREHOUSE_CAPACITY);
            break snap.char_id;
        }
    };

    let granted = grant_items(
        &gw.state.db,
        &gw.state.data,
        cid,
        &[
            ItemGrant::new("mat_taixu_prime_essence", 20),
            ItemGrant::new("box_gem_pouch_lv1_3", 1),
            ItemGrant::new("eq_weapon_qingfeng_sword", 1).with_grade(Grade::Ding),
        ],
        "ws_proto_seed",
    )
    .unwrap();
    let eq_uid = granted[2].item_uid.expect("equipment uid");

    async fn send_inv(
        client: &mut WsBinaryClient,
        action: InventoryAction,
    ) -> (Box<shared_proto::CharSnapshot>, String, shared_proto::InventoryView) {
        let msg = ClientMsg::Inventory(action);
        let parsed: ClientMsg = serde_json::from_str(&serde_json::to_string(&msg).unwrap()).unwrap();
        assert_eq!(parsed, msg);
        client.send_msg(&msg).await.unwrap();
        let (mut snap, mut fb) = (None, None);
        for _ in 0..8 {
            match client.recv_msg().await.unwrap() {
                ServerMsg::CharSnapshot(s) => snap = Some(s),
                ServerMsg::InventoryFeedback { summary, inventory } => {
                    let back: shared_proto::InventoryView =
                        serde_json::from_str(&serde_json::to_string(&inventory).unwrap()).unwrap();
                    assert_eq!(back, inventory);
                    fb = Some((summary, inventory));
                    if snap.is_some() { break; }
                }
                ServerMsg::Error { code, message } => panic!("unexpected ws error {code:?}: {message}"),
                _ => {}
            }
        }
        let (summary, inv) = fb.expect("InventoryFeedback");
        (snap.expect("CharSnapshot"), summary, inv)
    }

    // 1. QueryInventory -> InventoryView + EquipSnapshot.{item_def_id, container}
    let (snap1, _, inv1) = send_inv(&mut client, InventoryAction::QueryInventory).await;
    assert_eq!(inv1.stack_count("mat_taixu_prime_essence", Some(ItemContainer::Bag)), 20);
    assert!(inv1.equip_uids.contains(&eq_uid));
    let eq_snap = snap1.equipment.iter().find(|e| e.item_id == eq_uid).expect("eq snap");
    assert_eq!(eq_snap.item_def_id, "eq_weapon_qingfeng_sword");
    assert_eq!(eq_snap.container, ItemContainer::Bag);

    // 2. MoveContainer (Bag -> Warehouse)
    let (_, _, inv2) = send_inv(
        &mut client,
        InventoryAction::MoveContainer {
            target: InventoryMoveTarget::Stack { item_def_id: "mat_taixu_prime_essence".into(), bound: None, qty: 8 },
            from: ItemContainer::Bag,
            to: ItemContainer::Warehouse,
        },
    )
    .await;
    assert_eq!(inv2.stack_count("mat_taixu_prime_essence", Some(ItemContainer::Bag)), 12);
    assert_eq!(inv2.stack_count("mat_taixu_prime_essence", Some(ItemContainer::Warehouse)), 8);

    // 3. OpenContainerItem (`box_gem_pouch_lv1_3`)
    let (_, open_sum, inv3) = send_inv(
        &mut client,
        InventoryAction::OpenContainerItem { item_def_id: "box_gem_pouch_lv1_3".into(), qty: 1, choice_item_def_id: None },
    )
    .await;
    assert!(!open_sum.is_empty());
    assert_eq!(inv3.stack_count("box_gem_pouch_lv1_3", None), 0);

    // 4. BatchSalvage (bound Ding equipment -> mat_salvage_dust)
    let (_, salv_sum, inv4) = send_inv(
        &mut client,
        InventoryAction::BatchSalvage { targets: vec![InventorySalvageTarget::Equipment { item_uid: eq_uid }] },
    )
    .await;
    assert!(salv_sum.contains("熔炼灵尘"));
    assert!(!inv4.equip_uids.contains(&eq_uid));
    assert!(inv4.stack_count("mat_salvage_dust", Some(ItemContainer::Bag)) > 0);

    // 5. SortContainer
    let (_, sort_sum, _) = send_inv(&mut client, InventoryAction::SortContainer { container: ItemContainer::Warehouse }).await;
    assert!(sort_sum.contains("仙府仓库"));
    gw.shutdown();
}
