use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use game_core::TradeCheckInput;
use game_data::{ClassId, EnlightenmentSchool, GameData, GemKind, Grade};
use game_server::auth::AuthCharService;
use game_server::daily::{
    grant_artifact_in_tx, grant_enlightenment_stone_in_tx, grant_gems_in_tx, grant_medicine_in_tx,
};
use game_server::db::Database;
use game_server::market::{
    assert_item_tradeable, assert_pet_tradeable, MarketCategory, MarketService, P2pOfferItem,
    P2pTradeManager, StallManager,
};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{ClientMsg, GameErrorCode, MarketItemPayload, ServerMsg};

fn temp_db_path(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("xianmeng_market_test_{tag}_{nanos}.sqlite"))
}

fn seed_equipment(db: &Database, item_id: i64, owner_char_id: u64, grade: &str, name: &str) {
    let tradable = if matches!(grade, "Bing" | "Yi" | "Jia" | "B" | "A" | "S") { 1 } else { 0 };
    db.with_immediate_tx(|tx| {
        tx.execute(
            "INSERT INTO items_equipment (
                item_id, owner_char_id, slot, name, grade, primary_value, secondary_value,
                affixes_json, gem_kind, gem_level, potential_active, activated_war_epoch,
                extension_charges, enlightenment_json, tradable, location, version, updated_at
             ) VALUES (?1, ?2, 'weapon', ?3, ?4, 300, 120, '[]', NULL, 0, 0, NULL, 0, NULL, ?5, 'bag', 1, 1000)",
            game_server::db::params![item_id, owner_char_id as i64, name, grade, tradable],
        )?;
        Ok(())
    })
    .unwrap();
}

fn seed_pet(db: &Database, pet_id: i64, owner_char_id: u64, grade: &str, name: &str) {
    let tradable = if matches!(grade, "Bing" | "Yi" | "Jia" | "B" | "A" | "S") { 1 } else { 0 };
    db.with_immediate_tx(|tx| {
        tx.execute(
            "INSERT INTO character_pets (
                pet_id, owner_char_id, archetype_id, name, role, grade, aptitude,
                traits_json, loadout_slot, locked_for_listing, tradable, version, updated_at
             ) VALUES (?1, ?2, 'pet_cangyuan_chi', ?3, 'physical_burst', ?4, 92, '[]', NULL, 0, ?5, 1, 1000)",
            game_server::db::params![pet_id, owner_char_id as i64, name, grade, tradable],
        )?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn universal_a_plus_trade_gate_rejects_all_below_a_across_every_asset_class() {
    let data = GameData::load_embedded().unwrap();

    for bad in [Grade::Wu, Grade::Ding] {
        assert_eq!(
            assert_item_tradeable(&data, "eq_weapon_qingfeng_sword", TradeCheckInput::instance(bad, false, false, true))
                .unwrap_err()
                .error_code(),
            GameErrorCode::GradeBelowATradeForbidden
        );
        assert_eq!(
            assert_item_tradeable(&data, "art_hanyu_pendant", TradeCheckInput::instance(bad, false, false, true))
                .unwrap_err()
                .error_code(),
            GameErrorCode::GradeBelowATradeForbidden
        );
        assert_eq!(
            assert_pet_tradeable(bad, false)
                .unwrap_err()
                .error_code(),
            GameErrorCode::GradeBelowATradeForbidden
        );
        let stone_id = if bad == Grade::Wu { "stone_enlighten_yanyang_wu" } else { "stone_enlighten_yanyang_ding" };
        assert_eq!(
            assert_item_tradeable(&data, stone_id, TradeCheckInput::stack(false))
                .unwrap_err()
                .error_code(),
            GameErrorCode::GradeBelowATradeForbidden
        );
    }
    assert_eq!(
        assert_item_tradeable(&data, "med_heal_qingyuan_ding", TradeCheckInput::stack(false))
            .unwrap_err()
            .error_code(),
        GameErrorCode::GradeBelowATradeForbidden
    );

    for lvl in 1..=4u8 {
        let gem_id = format!("gem_chiyang_lv{lvl:02}");
        assert_eq!(
            assert_item_tradeable(&data, &gem_id, TradeCheckInput::stack(false))
                .unwrap_err()
                .error_code(),
            GameErrorCode::GradeBelowATradeForbidden
        );
    }

    assert_eq!(assert_item_tradeable(&data, "gem_chiyang_lv05", TradeCheckInput::stack(false)).unwrap().1, Grade::Yi);
    assert_eq!(assert_item_tradeable(&data, "gem_chiyang_lv07", TradeCheckInput::stack(false)).unwrap().1, Grade::Jia);
    assert_eq!(assert_item_tradeable(&data, "treasure_taixu_spirit_anchor_jade", TradeCheckInput::stack(false)).unwrap().1, Grade::Jia);
    assert_eq!(assert_item_tradeable(&data, "eq_weapon_qingfeng_sword", TradeCheckInput::instance(Grade::Bing, false, false, true)).unwrap().1, Grade::Bing);
    assert_eq!(assert_item_tradeable(&data, "eq_weapon_qingfeng_sword", TradeCheckInput::instance(Grade::Yi, false, false, true)).unwrap().1, Grade::Yi);
    assert_eq!(assert_item_tradeable(&data, "eq_weapon_qingfeng_sword", TradeCheckInput::instance(Grade::Jia, false, false, true)).unwrap().1, Grade::Jia);
}

#[tokio::test]
async fn ws_market_enforces_a_plus_redline_filtering_tax_and_cancel() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let data = &gw.state.data;
    let db = &gw.state.db;

    let mut seller = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    seller
        .send_msg(&ClientMsg::Register {
            username: "mkt_seller".into(),
            password: "pw".into(),
        })
        .await
        .unwrap();
    assert!(matches!(seller.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));
    seller
        .send_msg(&ClientMsg::CreateChar {
            name: "天机掌柜".into(),
            class_id: ClassId::Lingxu,
        })
        .await
        .unwrap();
    let seller_cid = match seller.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => s.char_id,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };

    let mut buyer = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    buyer
        .send_msg(&ClientMsg::Register {
            username: "mkt_buyer".into(),
            password: "pw".into(),
        })
        .await
        .unwrap();
    assert!(matches!(buyer.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));
    buyer
        .send_msg(&ClientMsg::CreateChar {
            name: "豪商客".into(),
            class_id: ClassId::Tianjian,
        })
        .await
        .unwrap();
    let buyer_cid = match buyer.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => s.char_id,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };

    // Seed Wu/Ding (bound/forbidden) & Bing/Yi/Jia (tradable) assets onto seller
    seed_equipment(db, 900_001, seller_cid, "Ding", "凡铁剑·丁");
    seed_equipment(db, 900_002, seller_cid, "Yi", "青霜名剑·乙");
    seed_pet(db, 900_003, seller_cid, "Ding", "小螭·丁");
    seed_pet(db, 900_004, seller_cid, "Yi", "苍渊灵螭·乙");

    let (art_ding_id, art_s_id) = db
        .with_immediate_tx(|tx| {
            let d = grant_artifact_in_tx(tx, data, seller_cid, "art_hanyu_pendant", Grade::Ding, 4)?;
            let s = grant_artifact_in_tx(tx, data, seller_cid, "art_guixu_gourd", Grade::Jia, 8)?;
            grant_gems_in_tx(tx, data, seller_cid, GemKind::Chiyang, 4, 2)?;
            grant_gems_in_tx(tx, data, seller_cid, GemKind::Chiyang, 5, 2)?;
            grant_enlightenment_stone_in_tx(tx, seller_cid, EnlightenmentSchool::Yanyang, Grade::Ding, 1)?;
            grant_enlightenment_stone_in_tx(tx, seller_cid, EnlightenmentSchool::Yanyang, Grade::Yi, 1)?;
            grant_medicine_in_tx(tx, data, seller_cid, "med_heal_c", 2)?;
            grant_medicine_in_tx(tx, data, seller_cid, "med_heal_a", 2)?;
            tx.execute(
                "UPDATE characters SET spirit_anchor_jades = 1 WHERE char_id = ?1",
                [seller_cid as i64],
            )?;
            Ok((d, s))
        })
        .unwrap();

    // 1. ALL below-Bing (Wu/Ding) listings MUST fail with GradeBelowATradeForbidden!
    for bad_id in [900_001u64, 900_003, art_ding_id] {
        seller
            .send_msg(&ClientMsg::MarketListItem {
                item_id: bad_id,
                price_silver: 10_000,
            })
            .await
            .unwrap();
        assert!(matches!(
            seller.recv_msg().await.unwrap(),
            ServerMsg::Error {
                code: GameErrorCode::GradeBelowATradeForbidden,
                ..
            }
        ));
    }
    assert_eq!(
        MarketService::list_gems(db, data, seller_cid, GemKind::Chiyang, 4, 1, 5_000)
            .unwrap_err()
            .error_code(),
        GameErrorCode::GradeBelowATradeForbidden
    );
    assert_eq!(
        MarketService::list_enlightenment_stones(
            db,
            data,
            seller_cid,
            EnlightenmentSchool::Yanyang,
            Grade::Ding,
            1,
            5_000,
        )
        .unwrap_err()
        .error_code(),
        GameErrorCode::GradeBelowATradeForbidden
    );
    assert_eq!(
        MarketService::list_medicines(db, data, seller_cid, "med_heal_c", 1, 5_000)
            .unwrap_err()
            .error_code(),
        GameErrorCode::GradeBelowATradeForbidden
    );

    // 2. Grade A/S assets succeed via WS & service API!
    seller
        .send_msg(&ClientMsg::MarketListItem {
            item_id: 900_002,
            price_silver: 20_000,
        })
        .await
        .unwrap();
    let eq_listing_id = match seller.recv_msg().await.unwrap() {
        ServerMsg::MarketTradeOk { listing_id, .. } => listing_id,
        other => panic!("expected MarketTradeOk for A equip, got {other:?}"),
    };

    seller
        .send_msg(&ClientMsg::MarketListItem {
            item_id: art_s_id,
            price_silver: 40_000,
        })
        .await
        .unwrap();
    let art_listing_id = match seller.recv_msg().await.unwrap() {
        ServerMsg::MarketTradeOk { listing_id, .. } => listing_id,
        other => panic!("expected MarketTradeOk for S artifact, got {other:?}"),
    };

    let pet_listing_id =
        MarketService::list_pet(db, data, seller_cid, 900_004, 15_000).unwrap();
    let gem_listing_id =
        MarketService::list_gems(db, data, seller_cid, GemKind::Chiyang, 5, 1, 12_000).unwrap();
    let _stone_listing_id = MarketService::list_enlightenment_stones(
        db,
        data,
        seller_cid,
        EnlightenmentSchool::Yanyang,
        Grade::Yi,
        1,
        18_000,
    )
    .unwrap();
    let _jade_listing_id =
        MarketService::list_spirit_anchor_jades(db, data, seller_cid, 1, 90_000).unwrap();

    // 3. Query filtering & price ascending sort via WS
    buyer
        .send_msg(&ClientMsg::MarketQuery {
            grade_filter: Some(Grade::Jia),
            keyword: None,
        })
        .await
        .unwrap();
    match buyer.recv_msg().await.unwrap() {
        ServerMsg::MarketListings { listings } => {
            assert_eq!(listings.len(), 2); // art_guixu_gourd (40k) + 太虚定灵玉 (90k)
            assert!(listings.iter().all(|l| l.grade == Grade::Jia));
            assert!(listings[0].price_silver <= listings[1].price_silver);
        }
        other => panic!("expected MarketListings, got {other:?}"),
    }

    // Category filter check
    let jade_only =
        MarketService::query_listings(db, data, None, Some(MarketCategory::Jade), None).unwrap();
    assert_eq!(jade_only.len(), 1);
    assert!(matches!(
        jade_only[0].item,
        MarketItemPayload::SpiritAnchorJade { count: 1 }
    ));

    // 4. Seller cancels pet listing -> pet unlocked cleanly
    seller
        .send_msg(&ClientMsg::MarketCancel {
            listing_id: pet_listing_id,
        })
        .await
        .unwrap();
    assert!(matches!(
        seller.recv_msg().await.unwrap(),
        ServerMsg::MarketTradeOk { .. }
    ));

    // 5. Buyer purchases A-weapon (20,000) via WS -> 5% tax = 1,000, seller nets +19,000!
    let seller_silver_before = db.get_character(seller_cid as i64).unwrap().unwrap().silver as u64;
    let buyer_silver_before = db.get_character(buyer_cid as i64).unwrap().unwrap().silver as u64;

    buyer
        .send_msg(&ClientMsg::MarketBuy {
            listing_id: eq_listing_id,
        })
        .await
        .unwrap();
    match buyer.recv_msg().await.unwrap() {
        ServerMsg::MarketTradeOk {
            listing_id,
            silver_balance,
        } => {
            assert_eq!(listing_id, eq_listing_id);
            assert_eq!(silver_balance, buyer_silver_before - 20_000);
        }
        other => panic!("expected MarketTradeOk on buy, got {other:?}"),
    }
    let buyer_snap = match buyer.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => *s,
        other => panic!("expected CharSnapshot after MarketBuy, got {other:?}"),
    };
    assert!(buyer_snap.equipment.iter().any(|e| e.item_id == 900_002));
    let seller_silver_after = db.get_character(seller_cid as i64).unwrap().unwrap().silver as u64;
    assert_eq!(seller_silver_after, seller_silver_before + 19_000);

    // Also buy Lv5 gem & S artifact via service API
    let _ = MarketService::buy_listing(db, data, buyer_cid, gem_listing_id).unwrap();
    let _ = MarketService::buy_listing(db, data, buyer_cid, art_listing_id).unwrap();
    let buyer_final = AuthCharService::build_char_snapshot(db, data, buyer_cid).unwrap();
    assert!(buyer_final
        .gems
        .iter()
        .any(|g| g.gem_kind == GemKind::Chiyang && g.level == 5 && g.count == 1));
    assert!(buyer_final
        .artifacts
        .iter()
        .any(|a| a.item_id == art_s_id));

    seller.close().await;
    buyer.close().await;
    gw.shutdown();
}

#[test]
fn m01_stall_and_dual_lock_p2p_trade_enforce_a_plus_gate_and_anti_bait_switch() {
    let db = Database::open_in_memory().unwrap();
    let data = GameData::load_embedded().unwrap();
    let stalls = StallManager::new();
    let p2p = P2pTradeManager::new();

    let acc_a = AuthCharService::register(&db, "stall_a", "pw").unwrap();
    let (cid_a, _) =
        AuthCharService::create_character(&db, &data, acc_a, "摆摊掌柜", ClassId::Jishi).unwrap();
    let acc_b = AuthCharService::register(&db, "stall_b", "pw").unwrap();
    let (cid_b, _) =
        AuthCharService::create_character(&db, &data, acc_b, "求购剑侠", ClassId::Tianjian).unwrap();

    seed_equipment(&db, 910_001, cid_a, "Ding", "绑定丁刀");
    seed_equipment(&db, 910_002, cid_a, "Bing", "仙鸣丙剑");
    seed_equipment(&db, 910_003, cid_a, "Jia", "绝世甲枪");
    db.with_immediate_tx(|tx| {
        grant_gems_in_tx(tx, &data, cid_b, GemKind::Liufeng, 3, 2)?;
        grant_gems_in_tx(tx, &data, cid_b, GemKind::Liufeng, 6, 1)?;
        tx.execute(
            "UPDATE characters SET spirit_anchor_jades = 1 WHERE char_id = ?1",
            [cid_a as i64],
        )?;
        Ok(())
    })
    .unwrap();

    // 1. Stall strictly limited to M01 天京仙城 + A+ redline!
    assert_eq!(
        stalls
            .open_stall(cid_a, "M06", 10, 10, "野外黑市")
            .unwrap_err()
            .error_code(),
        GameErrorCode::BadRequest
    );
    stalls.open_stall(cid_a, "M01", 20, 25, "天京珍宝阁").unwrap();
    assert_eq!(
        stalls
            .add_stall_item(&db, &data, cid_a, 910_001, 5_000)
            .unwrap_err()
            .error_code(),
        GameErrorCode::GradeBelowATradeForbidden
    );
    let stall_lid = stalls
        .add_stall_item(&db, &data, cid_a, 910_002, 20_000)
        .unwrap();
    let (_, seller_net, tax) = stalls
        .buy_from_stall(&db, &data, cid_b, cid_a, stall_lid)
        .unwrap();
    assert_eq!(tax, 1_000);
    assert_eq!(seller_net, 19_000);
    stalls.close_stall(&db, cid_a).unwrap();

    // 2. P2P Dual-Lock Direct Trade
    let tid = p2p.open_trade(cid_a, cid_b).unwrap();

    // Below-A equipment & Lv3 gem strictly rejected in P2P window!
    assert_eq!(
        p2p.add_offer_item(
            &db,
            &data,
            tid,
            cid_a,
            P2pOfferItem::Equipment { item_id: 910_001 },
        )
        .unwrap_err()
        .error_code(),
        GameErrorCode::GradeBelowATradeForbidden
    );
    assert_eq!(
        p2p.add_offer_item(
            &db,
            &data,
            tid,
            cid_b,
            P2pOfferItem::Gem {
                gem_kind: GemKind::Liufeng,
                level: 3,
                count: 1,
            },
        )
        .unwrap_err()
        .error_code(),
        GameErrorCode::GradeBelowATradeForbidden
    );

    // Valid A/S offers: A offers S-weapon + 1 太虚定灵玉; B offers Lv6 Liufeng gem + 50,000 silver
    p2p.add_offer_item(
        &db,
        &data,
        tid,
        cid_a,
        P2pOfferItem::Equipment { item_id: 910_003 },
    )
    .unwrap();
    p2p.add_offer_item(
        &db,
        &data,
        tid,
        cid_a,
        P2pOfferItem::SpiritAnchorJade { count: 1 },
    )
    .unwrap();
    p2p.add_offer_item(
        &db,
        &data,
        tid,
        cid_b,
        P2pOfferItem::Gem {
            gem_kind: GemKind::Liufeng,
            level: 6,
            count: 1,
        },
    )
    .unwrap();
    p2p.set_offer_silver(tid, cid_b, 50_000).unwrap();

    // Cannot confirm before BOTH lock!
    p2p.lock_trade(tid, cid_a).unwrap();
    assert_eq!(
        p2p.confirm_trade(&db, &data, tid, cid_a)
            .unwrap_err()
            .error_code(),
        GameErrorCode::BadRequest
    );

    // Anti-bait-and-switch: B locks, then B sneaks silver down to 1 -> BOTH locks reset!
    p2p.lock_trade(tid, cid_b).unwrap();
    p2p.set_offer_silver(tid, cid_b, 1).unwrap();
    assert_eq!(
        p2p.confirm_trade(&db, &data, tid, cid_a)
            .unwrap_err()
            .error_code(),
        GameErrorCode::BadRequest
    );

    // Restore honest silver 50,000, both lock, both confirm -> single ACID swap!
    p2p.set_offer_silver(tid, cid_b, 50_000).unwrap();
    p2p.lock_trade(tid, cid_a).unwrap();
    p2p.lock_trade(tid, cid_b).unwrap();
    assert!(!p2p.confirm_trade(&db, &data, tid, cid_a).unwrap());
    assert!(p2p.confirm_trade(&db, &data, tid, cid_b).unwrap());

    let snap_a = AuthCharService::build_char_snapshot(&db, &data, cid_a).unwrap();
    let snap_b = AuthCharService::build_char_snapshot(&db, &data, cid_b).unwrap();
    assert_eq!(snap_a.spirit_anchor_jades, 0);
    assert_eq!(snap_b.spirit_anchor_jades, 1);
    assert!(snap_b.equipment.iter().any(|e| e.item_id == 910_003));
    assert!(snap_a
        .gems
        .iter()
        .any(|g| g.gem_kind == GemKind::Liufeng && g.level == 6 && g.count == 1));
}

#[test]
fn twelve_concurrent_buyers_racing_one_spirit_anchor_jade_have_zero_duplication() {
    let db_path = temp_db_path("jade_race");
    let db = Database::open(&db_path).unwrap();
    let data = Arc::new(GameData::load_embedded().unwrap());

    let acc_s = AuthCharService::register(&db, "jade_seller", "pw").unwrap();
    let (seller_cid, _) =
        AuthCharService::create_character(&db, &data, acc_s, "定灵卖主", ClassId::Lingxu).unwrap();
    db.with_immediate_tx(|tx| {
        tx.execute(
            "UPDATE characters SET spirit_anchor_jades = 1 WHERE char_id = ?1",
            [seller_cid as i64],
        )?;
        Ok(())
    })
    .unwrap();
    let lid = MarketService::list_spirit_anchor_jades(&db, &data, seller_cid, 1, 50_000).unwrap();

    let mut buyer_cids = Vec::new();
    for i in 0..12 {
        let acc = AuthCharService::register(&db, &format!("jb_{i}"), "pw").unwrap();
        let (cid, _) = AuthCharService::create_character(
            &db,
            &data,
            acc,
            &format!("买家{i}"),
            ClassId::Tianjian,
        )
        .unwrap();
        buyer_cids.push(cid);
    }

    let mut handles = Vec::new();
    for cid in buyer_cids.iter().copied() {
        let h_db = db.open_independent_handle().unwrap();
        let h_data = data.clone();
        handles.push(std::thread::spawn(move || {
            MarketService::buy_listing(&h_db, &h_data, cid, lid)
        }));
    }

    let mut wins = 0usize;
    let mut sold_errs = 0usize;
    for h in handles {
        match h.join().unwrap() {
            Ok(_) => wins += 1,
            Err(e) if e.error_code() == GameErrorCode::ListingAlreadySold => sold_errs += 1,
            Err(other) => panic!("unexpected buyer error: {other:?}"),
        }
    }
    assert_eq!(wins, 1);
    assert_eq!(sold_errs, 11);

    let total_jades: i64 = db
        .with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT SUM(spirit_anchor_jades) FROM characters",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(total_jades, 1, "EXACTLY 1 太虚定灵玉 exists across all accounts!");

    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}
