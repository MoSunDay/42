//! End-to-end integration test covering ALL 8 tradable item categories, unit/partial stack trading,
//! unbound cancel restoration, bound/below-Bing anti-laundering gates, WS Market* commands,
//! and upgraded Tiangan 5-tier + per-`ItemCategory` HTTP `GET /metrics` observability.

use game_data::{ClassId, Grade, ItemCategory};
use game_server::auth::AuthCharService;
use game_server::economy::GlobalEconomyMetrics;
use game_server::inventory::{grant_items, query_character_stacks, ContainerKind, ItemGrant};
use game_server::market::{MarketListTarget, MarketQueryFilter, MarketService};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{ClientMsg, GameErrorCode, ServerMsg};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

async fn http_get_json(addr: std::net::SocketAddr, path: &str) -> String {
    let mut s = TcpStream::connect(addr).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).await.unwrap();
    let text = String::from_utf8_lossy(&buf).to_string();
    let (_, body) = text.split_once("\r\n\r\n").expect("http header split");
    body.to_string()
}

#[tokio::test]
async fn all_eight_tradable_categories_partial_buy_anti_laundering_and_category_metrics() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let db = &gw.state.db;
    let data = &gw.state.data;

    // 1. Register Seller & Buyer via live WS
    let mut seller_ws = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    seller_ws.send_msg(&ClientMsg::Register { username: "full_cat_seller".into(), password: "pw".into() }).await.unwrap();
    let _ = seller_ws.recv_msg().await.unwrap();
    seller_ws.send_msg(&ClientMsg::CreateChar { name: "万宝商行".into(), class_id: ClassId::Tianjian }).await.unwrap();
    let seller = loop {
        if let ServerMsg::CharSnapshot(s) = seller_ws.recv_msg().await.unwrap() { break s.char_id; }
    };

    let mut buyer_ws = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    buyer_ws.send_msg(&ClientMsg::Register { username: "full_cat_buyer".into(), password: "pw".into() }).await.unwrap();
    let _ = buyer_ws.recv_msg().await.unwrap();
    buyer_ws.send_msg(&ClientMsg::CreateChar { name: "全品鉴客".into(), class_id: ClassId::Lingxu }).await.unwrap();
    let buyer = loop {
        if let ServerMsg::CharSnapshot(s) = buyer_ws.recv_msg().await.unwrap() { break s.char_id; }
    };
    // Give buyer ample silver for all 8 categories
    db.with_immediate_tx(|tx| {
        tx.execute("UPDATE characters SET silver = 2000000 WHERE char_id = ?1", [buyer as i64])?;
        Ok(())
    }).unwrap();
    let before_metrics: GlobalEconomyMetrics =
        serde_json::from_str(&http_get_json(gw.local_addr, "/metrics").await).unwrap();

    // 2. Seed ALL 8 tradable categories + bound/illegal items onto seller via InventoryService
    let seeded = grant_items(
        db,
        data,
        seller,
        &[
            // 8 Tradable categories:
            ItemGrant::new("eq_weapon_qingfeng_sword", 1).with_grade(Grade::Bing), // 1. equipment
            ItemGrant::new("art_taiqing_vase", 1).with_grade(Grade::Yi),           // 2. artifact
            ItemGrant::new("gem_chiyang_lv05", 4),                                 // 3. gem (Lv5+)
            ItemGrant::new("stone_enlighten_yanyang_bing", 4),                     // 4. enlightenment (Bing+)
            ItemGrant::new("med_heal_chizhi_yi", 6),                               // 5. medicine (Yi)
            ItemGrant::new("mat_jianzhong_star_steel", 10),                        // 6. material
            ItemGrant::new("elixir_burn_renewal", 4),                              // 7a. treasure (burn renewal)
            ItemGrant::new("elixir_pet_upgrade", 4),                               // 7b. treasure (upgrade pill)
            ItemGrant::new("elixir_pet_wash", 4),                                  // 7c. treasure (wash pill)
            ItemGrant::new("book_pet_p_phys_combo_low", 4),                        // 8a. pet_book
            ItemGrant::new("box_forge_material_satchel", 4),                       // 8b. container (tradable)
            // Bound & Redline forbidden items (MUST be strictly blocked!):
            ItemGrant::new("eq_weapon_pojun_greatsword", 1).with_grade(Grade::Ding),
            ItemGrant::new("art_hanyu_pendant", 1).with_grade(Grade::Ding),
            ItemGrant::new("gem_chiyang_lv04", 3),
            ItemGrant::new("stone_enlighten_yanyang_ding", 3),
            ItemGrant::new("med_heal_qingyuan_ding", 3),
            ItemGrant::new("mat_salvage_dust", 20),
            ItemGrant::new("box_gem_pouch_lv1_3", 3),
            ItemGrant::bound("mat_taixu_prime_essence", 5), // System-bound stack of tradable material!
        ],
        "seed_8cat_test",
    )
    .unwrap();
    let tradable_eq = seeded[0].item_uid.unwrap();
    let tradable_art = seeded[1].item_uid.unwrap();
    let bound_eq = seeded[11].item_uid.unwrap();
    let bound_art = seeded[12].item_uid.unwrap();

    // 3. Anti-laundering & Bing+ redline checks (ALL must fail!)
    for bad_uid in [bound_eq, bound_art] {
        assert_eq!(
            MarketService::list_item_by_id(db, data, seller, bad_uid, 5_000).unwrap_err().error_code(),
            GameErrorCode::GradeBelowATradeForbidden
        );
    }
    for bad_stack in [
        "gem_chiyang_lv04",
        "stone_enlighten_yanyang_ding",
        "med_heal_qingyuan_ding",
        "mat_salvage_dust",
        "box_gem_pouch_lv1_3",
    ] {
        assert_eq!(
            MarketService::list_stack_by_unit_price(db, data, seller, bad_stack, 1, 1_000)
                .unwrap_err()
                .error_code(),
            GameErrorCode::GradeBelowATradeForbidden,
            "redline must reject '{bad_stack}'"
        );
    }
    // Anti-laundering: bound stack of `mat_taixu_prime_essence` MUST NOT be listable!
    assert_eq!(
        MarketService::list_stack_by_unit_price(db, data, seller, "mat_taixu_prime_essence", 1, 5_000)
            .unwrap_err()
            .error_code(),
        GameErrorCode::ItemNotFound,
        "bound=1 stack must never be laundered through market listing"
    );

    // 4. List ALL 8 compliant categories (incl. live WS `MarketListStack` + `MarketQueryFiltered` + `MarketBuyQty`!)
    let eq_lid = MarketService::list_target(db, data, seller, MarketListTarget::UniqueInstance { uid: tradable_eq }, 20_000).unwrap();
    let art_lid = MarketService::list_target(db, data, seller, MarketListTarget::UniqueInstance { uid: tradable_art }, 30_000).unwrap();
    let gem_lid = MarketService::list_stack_by_unit_price(db, data, seller, "gem_chiyang_lv05", 4, 2_000).unwrap();
    let stone_lid = MarketService::list_stack_by_unit_price(db, data, seller, "stone_enlighten_yanyang_bing", 4, 1_500).unwrap();
    let med_lid = MarketService::list_stack_by_unit_price(db, data, seller, "med_heal_chizhi_yi", 6, 1_000).unwrap();
    let elixir_lid = MarketService::list_stack_by_unit_price(db, data, seller, "elixir_burn_renewal", 4, 5_000).unwrap();
    let pill_lid = MarketService::list_stack_by_unit_price(db, data, seller, "elixir_pet_upgrade", 4, 4_000).unwrap();
    let wash_lid = MarketService::list_stack_by_unit_price(db, data, seller, "elixir_pet_wash", 4, 2_500).unwrap();
    let book_lid = MarketService::list_stack_by_unit_price(db, data, seller, "book_pet_p_phys_combo_low", 4, 3_000).unwrap();
    let box_lid = MarketService::list_stack_by_unit_price(db, data, seller, "box_forge_material_satchel", 4, 3_500).unwrap();

    // List `mat_jianzhong_star_steel` ×10 @ 1,000/ea via live WS `ClientMsg::MarketListStack`!
    seller_ws
        .send_msg(&ClientMsg::MarketListStack {
            item_def_id: "mat_jianzhong_star_steel".into(),
            count: 10,
            unit_price_silver: 1_000,
        })
        .await
        .unwrap();
    let mat_lid = loop {
        if let ServerMsg::MarketTradeOk { listing_id, .. } = seller_ws.recv_msg().await.unwrap() {
            break listing_id;
        }
    };
    let _ = seller_ws.recv_msg().await.unwrap(); // CharSnapshot

    // Query `ItemCategory::Material` via live WS `ClientMsg::MarketQueryFiltered`!
    buyer_ws
        .send_msg(&ClientMsg::MarketQueryFiltered {
            category: Some(ItemCategory::Material),
            sub_category: None,
            item_def_id: Some("mat_jianzhong_star_steel".into()),
            grade_filter: Some(Grade::Bing),
            min_price: Some(5_000),
            max_price: Some(20_000),
            keyword: None,
        })
        .await
        .unwrap();
    match buyer_ws.recv_msg().await.unwrap() {
        ServerMsg::MarketListings { listings } => {
            assert_eq!(listings.len(), 1);
            assert_eq!(listings[0].listing_id, mat_lid);
            assert_eq!(listings[0].price_silver, 10_000);
        }
        other => panic!("expected MarketListings, got {other:?}"),
    }

    // 5. Partial buy via live WS `MarketBuyQty`: buy 4 of 10 `mat_jianzhong_star_steel` (4,000 silver, 5% tax = 200)!
    buyer_ws
        .send_msg(&ClientMsg::MarketBuyQty { listing_id: mat_lid, qty: Some(4) })
        .await
        .unwrap();
    loop {
        if matches!(buyer_ws.recv_msg().await.unwrap(), ServerMsg::CharSnapshot(_)) {
            break;
        }
    }
    // Verify 6 remaining active on listing @ 6,000 silver, then seller cancels remaining 6 -> unbound bag!
    let rem_mat = MarketService::query_listings_filtered(
        db,
        data,
        MarketQueryFilter { item_def_id: Some("mat_jianzhong_star_steel"), ..Default::default() },
    )
    .unwrap();
    assert_eq!(rem_mat.len(), 1);
    assert_eq!(rem_mat[0].price_silver, 6_000);
    MarketService::cancel_listing(db, seller, mat_lid).unwrap();
    let seller_mat_stacks = query_character_stacks(db, seller, Some(ContainerKind::Bag)).unwrap();
    let steel_row = seller_mat_stacks.iter().find(|s| s.item_def_id == "mat_jianzhong_star_steel").unwrap();
    assert_eq!(steel_row.count, 6);
    assert!(!steel_row.bound, "cancelled listing must return strictly unbound (bound=0)");

    // 6. Buy full/partial lots across ALL remaining 7 categories (leaving `wash_lid` active for metrics!)
    let (_, _, tax_eq) = MarketService::buy_listing(db, data, buyer, eq_lid).unwrap();
    let (_, _, tax_art) = MarketService::buy_listing(db, data, buyer, art_lid).unwrap();
    let (_, _, tax_gem) = MarketService::buy_listing_qty(db, data, buyer, gem_lid, Some(2)).unwrap();
    let (_, _, tax_stone) = MarketService::buy_listing(db, data, buyer, stone_lid).unwrap();
    let (_, _, tax_med) = MarketService::buy_listing_qty(db, data, buyer, med_lid, Some(3)).unwrap();
    let (_, _, tax_elixir) = MarketService::buy_listing(db, data, buyer, elixir_lid).unwrap();
    let (_, _, tax_pill) = MarketService::buy_listing(db, data, buyer, pill_lid).unwrap();
    let (_, _, tax_book) = MarketService::buy_listing(db, data, buyer, book_lid).unwrap();
    let (_, _, tax_box) = MarketService::buy_listing(db, data, buyer, box_lid).unwrap();
    let _ = wash_lid; // kept active to test active_listings metric!

    let expected_tax = 200 + tax_eq + tax_art + tax_gem + tax_stone + tax_med + tax_elixir + tax_pill + tax_book + tax_box;
    let buyer_snap = AuthCharService::build_char_snapshot(db, data, buyer).unwrap();
    assert_eq!(buyer_snap.inventory.stack_count("mat_jianzhong_star_steel", None), 4);
    assert_eq!(buyer_snap.inventory.stack_count("gem_chiyang_lv05", None), 2);
    assert_eq!(buyer_snap.inventory.stack_count("med_heal_chizhi_yi", None), 3);
    assert_eq!(buyer_snap.inventory.stack_count("book_pet_p_phys_combo_low", None), 4);
    assert_eq!(buyer_snap.inventory.stack_count("box_forge_material_satchel", None), 4);
    assert_eq!(buyer_snap.burn_renewal_elixirs, 4);
    assert_eq!(buyer_snap.pet_upgrade_pills, 4);

    // 7. Verify live HTTP `GET /metrics` uses Tiangan 5-tier grades & tracks ALL categories!
    let raw_json = http_get_json(gw.local_addr, "/metrics").await;
    assert!(!raw_json.contains("market_active_listings_a"), "legacy English _a metric must be removed");
    let metrics: GlobalEconomyMetrics = serde_json::from_str(&raw_json).unwrap();
    assert_eq!(metrics.equipment_stock_by_grade.bing, before_metrics.equipment_stock_by_grade.bing + 1);
    assert_eq!(metrics.equipment_stock_by_grade.ding, before_metrics.equipment_stock_by_grade.ding + 1);
    assert_eq!(metrics.artifact_stock_by_grade.yi, before_metrics.artifact_stock_by_grade.yi + 1);
    assert_eq!(metrics.artifact_stock_by_grade.ding, before_metrics.artifact_stock_by_grade.ding + 1);
    assert_eq!(metrics.market_tax_burned_silver, expected_tax);
    assert_eq!(metrics.market_sold_count, 10);
    // Verify active listings still include gem_lid (rem 2), med_lid (rem 3), wash_lid (rem 4)
    assert_eq!(metrics.market_active_listings_by_grade.bing, 1); // wash pill (Bing)
    assert_eq!(metrics.market_active_listings_by_grade.yi, 2);   // gem Lv5 (Yi) + med Yi

    // Verify per-ItemCategory metrics populated across ALL 8 traded categories!
    for cat in ["equipment", "artifact", "gem", "enlightenment", "medicine", "material", "treasure", "pet_book", "container"] {
        let cm = metrics.metrics_by_category.get(cat).expect("category metric present");
        assert!(cm.sold_count >= 1, "category '{cat}' must record >= 1 sale");
        assert!(cm.sold_volume_silver > 0, "category '{cat}' must record positive sold volume");
        assert!(cm.tax_burned_silver > 0, "category '{cat}' must record positive 5% tax burn");
        assert!(cm.stock_units > 0, "category '{cat}' must record live stock units");
    }

    seller_ws.close().await;
    buyer_ws.close().await;
    gw.shutdown();
}
