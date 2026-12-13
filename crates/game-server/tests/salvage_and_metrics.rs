use game_data::{ClassId, EnlightenmentSchool, EquipSlot, GemKind, Grade};
use game_server::auth::AuthCharService;
use game_server::daily::grant_enlightenment_stone_in_tx;
use game_server::economy::{EconomyService, GlobalEconomyMetrics};
use game_server::market::MarketService;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{ClientMsg, GameErrorCode, ServerMsg};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

async fn http_get_body(addr: std::net::SocketAddr, path: &str) -> (String, String) {
    let mut s = TcpStream::connect(addr).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).await.unwrap();
    let full = String::from_utf8_lossy(&buf).to_string();
    let (head, body) = full.split_once("\r\n\r\n").unwrap();
    (head.to_string(), body.to_string())
}

fn seed_bag_equip(
    db: &game_server::db::Database,
    item_id: i64,
    owner: u64,
    grade: &str,
    name: &str,
) {
    let tradable = if matches!(grade, "Bing" | "Yi" | "Jia" | "B" | "A" | "S") { 1 } else { 0 };
    db.with_immediate_tx(|tx| {
        tx.execute(
            "INSERT INTO items_equipment (
                item_id, owner_char_id, slot, name, grade, primary_value, secondary_value,
                affixes_json, gem_kind, gem_level, potential_active, activated_war_epoch,
                extension_charges, enlightenment_json, tradable, location, version, updated_at
             ) VALUES (?1, ?2, 'weapon', ?3, ?4, 240, 100, '[]', NULL, 0, 0, NULL, 0, NULL, ?5, 'bag', 1, 1000)",
            game_server::db::params![item_id, owner as i64, name, grade, tradable],
        )?;
        Ok(())
    })
    .unwrap();
}

#[tokio::test]
async fn ws_salvage_bound_items_forging_and_live_http_metrics_endpoint() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let db = &gw.state.db;
    let data = &gw.state.data;

    // 1. Register & create two players
    let mut p1 = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    p1.send_msg(&ClientMsg::Register {
        username: "econ_p1".into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    assert!(matches!(p1.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));
    p1.send_msg(&ClientMsg::CreateChar {
        name: "炼器师".into(),
        class_id: ClassId::Tianjian,
    })
    .await
    .unwrap();
    let snap1 = match p1.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => *s,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };
    let cid1 = snap1.char_id;

    let mut p2 = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    p2.send_msg(&ClientMsg::Register {
        username: "econ_p2".into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    assert!(matches!(p2.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));
    p2.send_msg(&ClientMsg::CreateChar {
        name: "宗门采买".into(),
        class_id: ClassId::Jishi,
    })
    .await
    .unwrap();
    let cid2 = match p2.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => s.char_id,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };

    // 2. Seed Wu(戊), Ding(丁), Yi(乙) bag gear + bound Ding & tradable Bing/Yi enlightenment stones on p1
    seed_bag_equip(db, 950_001, cid1, "Wu", "粗铁短刃·戊");
    seed_bag_equip(db, 950_002, cid1, "Ding", "青铁长剑·丁");
    seed_bag_equip(db, 950_003, cid1, "Yi", "霜华名剑·乙");
    db.with_immediate_tx(|tx| {
        grant_enlightenment_stone_in_tx(tx, cid1, EnlightenmentSchool::Jifeng, Grade::Ding, 19)?;
        grant_enlightenment_stone_in_tx(tx, cid1, EnlightenmentSchool::Jifeng, Grade::Bing, 1)?;
        Ok(())
    })
    .unwrap();

    // Equipped forged weapon cannot be salvaged
    let (equipped_w_id, snap1) = game_server::equip_forge::craft_identify_and_equip(
        db,
        &gw.state.data,
        cid1,
        "app_weapon_qingfeng_sword",
        101,
    )
    .unwrap();
    p1.send_msg(&ClientMsg::SalvageBoundItem {
        item_id: equipped_w_id,
    })
    .await
    .unwrap();
    assert!(matches!(
        p1.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::ItemLockedInTrade,
            ..
        }
    ));

    // Grade A gear protected from salvage
    p1.send_msg(&ClientMsg::SalvageBoundItem { item_id: 950_003 })
        .await
        .unwrap();
    assert!(matches!(
        p1.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::BadRequest,
            ..
        }
    ));

    // Salvage C (+10 dust) & B (+28 dust) gear via WS -> dust == 38, items removed from snapshot
    p1.send_msg(&ClientMsg::SalvageBoundItem { item_id: 950_001 })
        .await
        .unwrap();
    assert!(matches!(
        p1.recv_msg().await.unwrap(),
        ServerMsg::ActivityFeedback { .. }
    ));
    let after_c = match p1.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => *s,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };
    assert!(!after_c.equipment.iter().any(|e| e.item_id == 950_001));

    // Double-salvage same item cleanly rejected
    p1.send_msg(&ClientMsg::SalvageBoundItem { item_id: 950_001 })
        .await
        .unwrap();
    assert!(matches!(
        p1.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::ItemLockedInTrade,
            ..
        }
    ));

    p1.send_msg(&ClientMsg::SalvageBoundItem { item_id: 950_002 })
        .await
        .unwrap();
    assert!(matches!(
        p1.recv_msg().await.unwrap(),
        ServerMsg::ActivityFeedback { .. }
    ));
    assert!(matches!(p1.recv_msg().await.unwrap(), ServerMsg::CharSnapshot(_)));

    // Salvage 19 Ding(丁) enlightenment stones (+5 * 19 = +95 dust -> total dust == 5 + 10 + 95 = 110!)
    // Bing(丙)+ stones are tradable and protected from bound-only salvage!
    assert_eq!(
        EconomyService::salvage_bound_enlightenment_stones(
            db,
            data,
            cid1,
            EnlightenmentSchool::Jifeng,
            Grade::Bing,
            1,
        )
        .unwrap_err()
        .error_code(),
        GameErrorCode::BadRequest
    );
    let stone_salvage = EconomyService::salvage_bound_enlightenment_stones(
        db,
        data,
        cid1,
        EnlightenmentSchool::Jifeng,
        Grade::Ding,
        19,
    )
    .unwrap();
    assert_eq!(stone_salvage.dust_gained, 95);
    assert_eq!(stone_salvage.total_dust, 110);

    // 3. Craft a random equipment blank (costs 100 dust + 15,000 silver -> remaining dust == 10)
    let crafted =
        EconomyService::craft_random_equipment(db, data, cid1, EquipSlot::Armor, 20_26_28).unwrap();
    assert_eq!(crafted.remaining_dust, 10);
    assert_eq!(crafted.remaining_silver, snap1.silver - 15_000);
    assert_eq!(crafted.equipment.tradable, crafted.equipment.grade.is_tradable());

    // Crafting again with only 8 dust fails cleanly
    assert_eq!(
        EconomyService::craft_random_equipment(db, data, cid1, EquipSlot::Boots, 20_26_29)
            .unwrap_err()
            .error_code(),
        GameErrorCode::InsufficientCurrency
    );

    // 4. Execute an A+ market trade (950_003 at 20,000 -> 5% tax = 1,000)
    let lid = MarketService::list_equipment(db, data, cid1, 950_003, 20_000).unwrap();
    MarketService::buy_listing(db, data, cid2, lid).unwrap();

    // 5. Activate potential on 2 equipped pieces (p1 weapon & helmet), extend weapon with 1 太虚定灵玉,
    // leave 1 jade in p1 inventory, then settle War Epoch 1 (1 destroyed, 1 extended!)
    let (helmet_id, _) = game_server::equip_forge::craft_identify_and_equip(
        db,
        data,
        cid1,
        "app_helmet_qingyun_crown",
        102,
    )
    .unwrap();
    for (eq_id, gk) in [(equipped_w_id, GemKind::Chiyang), (helmet_id, GemKind::Xuantie)] {
        for lvl in 1..=6u8 {
            AuthCharService::grant_gems(db, data, cid1, gk, lvl, 1).unwrap();
            AuthCharService::socket_gem_and_sync(db, data, cid1, eq_id, gk, lvl).unwrap();
        }
        AuthCharService::activate_potential_and_sync(db, data, cid1, eq_id, true, 1).unwrap();
    }
    db.with_immediate_tx(|tx| {
        tx.execute(
            "UPDATE characters SET spirit_anchor_jades = 2 WHERE char_id = ?1",
            [cid1 as i64],
        )?;
        Ok(())
    })
    .unwrap();
    db.tx_apply_spirit_anchor_jade(cid1 as i64, equipped_w_id as i64)
        .unwrap();
    let war_sum = db.tx_settle_war_epoch_potential(1).unwrap();
    assert_eq!(war_sum.destroyed_count, 1);
    assert_eq!(war_sum.extended_count, 1);

    // 6. Query live HTTP `GET /metrics` endpoint and verify every counter against ground truth!
    let (head, body) = http_get_body(gw.local_addr, "/metrics").await;
    assert!(head.starts_with("HTTP/1.1 200 OK"), "unexpected head: {head}");
    assert!(head.contains("application/json"));

    let metrics: GlobalEconomyMetrics = serde_json::from_str(&body).unwrap();
    assert_eq!(metrics.total_characters, 2);
    assert_eq!(metrics.total_salvage_dust_supply, 10);
    assert_eq!(metrics.active_potential_equipment_count, 1);
    assert_eq!(metrics.potential_destroyed_total, 1);
    assert_eq!(metrics.last_war_epoch_settled, Some(1));
    assert_eq!(metrics.last_war_destroyed_count, 1);
    assert_eq!(metrics.spirit_anchor_jade_stock, 1);
    assert_eq!(metrics.spirit_anchor_jade_consumed_total, 1);
    assert_eq!(metrics.market_sold_count, 1);
    assert_eq!(metrics.market_sold_volume_silver, 20_000);
    assert_eq!(metrics.market_tax_burned_silver, 1_000);
    assert_eq!(metrics.bound_items_salvaged_total, 3); // C equip + B equip + B stones
    assert_eq!(metrics.crafted_equipment_total, 1);

    p1.close().await;
    p2.close().await;
    gw.shutdown();
}

#[test]
fn forging_200_blanks_produces_tradable_a_and_s_equipment_matching_weights() {
    let db = game_server::db::Database::open_in_memory().unwrap();
    let data = game_data::GameData::load_embedded().unwrap();
    let acc = AuthCharService::register(&db, "smith_pro", "pw").unwrap();
    let (cid, _) =
        AuthCharService::create_character(&db, &data, acc, "欧皇铁匠", ClassId::Xuanlei).unwrap();

    db.with_immediate_tx(|tx| {
        tx.execute(
            "UPDATE characters SET salvage_dust = 25000, silver = 5000000 WHERE char_id = ?1",
            [cid as i64],
        )?;
        Ok(())
    })
    .unwrap();

    let mut counts = [0usize; 5]; // 戊(Wu), 丁(Ding), 丙(Bing), 乙(Yi), 甲(Jia)
    for i in 0..200u64 {
        let out = EconomyService::craft_random_equipment(
            &db,
            &data,
            cid,
            EquipSlot::Weapon,
            10_000 + i * 7919,
        )
        .unwrap();
        match out.equipment.grade {
            Grade::Wu => {
                assert!(!out.equipment.tradable);
                counts[0] += 1;
            }
            Grade::Ding => {
                assert!(!out.equipment.tradable);
                counts[1] += 1;
            }
            Grade::Bing => {
                assert!(out.equipment.tradable);
                counts[2] += 1;
            }
            Grade::Yi => {
                assert!(out.equipment.tradable);
                counts[3] += 1;
            }
            Grade::Jia => {
                assert!(out.equipment.tradable);
                counts[4] += 1;
            }
        }
    }

    assert!(counts[0] >= 20, "expected >=20 Wu(戊) crafts, got {:?}", counts);
    assert!(counts[1] >= 40, "expected >=40 Ding(丁) crafts, got {:?}", counts);
    assert!(counts[2] >= 35, "expected >=35 Bing(丙) tradable crafts, got {:?}", counts);
    assert!(counts[3] >= 10, "expected >=10 Yi(乙) tradable crafts, got {:?}", counts);
    assert!(counts[4] >= 1, "expected >=1 Jia(甲) tradable craft, got {:?}", counts);
}
