//! Tests for O(1) `ItemUid` domain-tag routing, cross-table misrouting rejection,
//! data-driven `game_core::evaluate_tradable` gate, and indexed `market_listings` filtering.

use game_data::{ClassId, GameData, Grade, ItemCategory, ItemSubCategory};
use game_server::auth::AuthCharService;
use game_server::db::{Database, EntityDomainTag, ItemUid};
use game_server::inventory::{grant_items, ItemGrant};
use game_server::market::{
    MarketListTarget, MarketQueryFilter, MarketService, P2pOfferItem, P2pTradeManager, StallManager,
};
use shared_proto::{GameErrorCode, MarketItemPayload};

#[test]
fn item_uid_domain_routing_blocks_cross_table_spoofing_and_indexed_queries_work() {
    let db = Database::open_in_memory().unwrap();
    let data = GameData::load_embedded().unwrap();

    // 1. Verify composite index `idx_market_listings_cat_sub_grade` exists on `market_listings`!
    let idx_exists: i64 = db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT COUNT(1) FROM sqlite_master WHERE type = 'index' AND name = 'idx_market_listings_cat_sub_grade'",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(idx_exists, 1, "composite market category/sub_category/grade index must exist");

    let acc_s = AuthCharService::register(&db, "uid_seller", "pw").unwrap();
    let (seller, _) = AuthCharService::create_character(&db, &data, acc_s, "域签掌柜", ClassId::Tianjian).unwrap();
    let acc_b = AuthCharService::register(&db, "uid_buyer", "pw").unwrap();
    let (buyer, _) = AuthCharService::create_character(&db, &data, acc_b, "域签买家", ClassId::Lingxu).unwrap();

    // Grant domain-tagged Equipment UID, Artifact UID, and tradable + bound stacks via InventoryService
    let granted = grant_items(
        &db,
        &data,
        seller,
        &[
            ItemGrant::new("eq_weapon_qingfeng_sword", 1).with_grade(Grade::Yi),
            ItemGrant::new("art_taiqing_vase", 1).with_grade(Grade::Yi),
            ItemGrant::new("mat_taixu_prime_essence", 10),
            ItemGrant::bound("mat_taixu_prime_essence", 5),
            ItemGrant::new("elixir_burn_renewal", 3),
        ],
        "seed_market_uid_test",
    )
    .unwrap();
    let eq_uid = granted[0].item_uid.unwrap();
    let art_uid = granted[1].item_uid.unwrap();
    assert_eq!(ItemUid::domain(eq_uid), Some(EntityDomainTag::Equipment));
    assert_eq!(ItemUid::domain(art_uid), Some(EntityDomainTag::Artifact));

    // 2. Cross-table UID domain mismatch MUST be strictly rejected!
    assert_eq!(
        MarketService::list_equipment(&db, &data, seller, art_uid, 10_000).unwrap_err().error_code(),
        GameErrorCode::BadRequest,
        "Artifact-tagged UID must be blocked from list_equipment"
    );
    assert_eq!(
        MarketService::list_artifact(&db, &data, seller, eq_uid, 10_000).unwrap_err().error_code(),
        GameErrorCode::BadRequest,
        "Equipment-tagged UID must be blocked from list_artifact"
    );
    assert_eq!(
        MarketService::list_pet(&db, &data, seller, eq_uid, 10_000).unwrap_err().error_code(),
        GameErrorCode::BadRequest,
        "Equipment-tagged UID must be blocked from list_pet"
    );
    let forged_bad_domain = (0x7Fu64 << 44) | 99;
    assert_eq!(
        MarketService::list_target(&db, &data, seller, MarketListTarget::UniqueInstance { uid: forged_bad_domain }, 10_000)
            .unwrap_err()
            .error_code(),
        GameErrorCode::BadRequest,
        "forged unknown domain tag must be rejected"
    );

    // P2P cross-table UID mismatch MUST also be rejected!
    let p2p = P2pTradeManager::new();
    let tid = p2p.open_trade(seller, buyer).unwrap();
    assert_eq!(
        p2p.add_offer_item(&db, &data, tid, seller, P2pOfferItem::Artifact { item_id: eq_uid })
            .unwrap_err()
            .error_code(),
        GameErrorCode::BadRequest
    );
    assert_eq!(
        p2p.add_offer_item(&db, &data, tid, seller, P2pOfferItem::Equipment { item_id: art_uid })
            .unwrap_err()
            .error_code(),
        GameErrorCode::BadRequest
    );

    // 3. O(1) UniqueInstance & Canonical Stack listing + bound-stack anti-laundering protection
    let eq_lid = MarketService::list_target(&db, &data, seller, MarketListTarget::UniqueInstance { uid: eq_uid }, 25_000).unwrap();
    let art_lid = MarketService::list_target(&db, &data, seller, MarketListTarget::UniqueInstance { uid: art_uid }, 45_000).unwrap();
    // Seller has 10 unbound + 5 bound `mat_taixu_prime_essence` -> listing 12 MUST fail (never touch bound!)
    assert_eq!(
        MarketService::list_target(
            &db,
            &data,
            seller,
            MarketListTarget::Stack { item_def_id: "mat_taixu_prime_essence".into(), count: 12 },
            15_000
        )
        .unwrap_err()
        .error_code(),
        GameErrorCode::ItemNotFound
    );
    let mat_lid = MarketService::list_target(
        &db,
        &data,
        seller,
        MarketListTarget::Stack { item_def_id: "mat_taixu_prime_essence".into(), count: 6 },
        18_000,
    )
    .unwrap();
    let stall_mgr = StallManager::new();
    stall_mgr.open_stall(seller, "M01", 12, 14, "天京仙材摊").unwrap();
    let elixir_lid = stall_mgr
        .add_stall_target(
            &db,
            &data,
            seller,
            MarketListTarget::Stack { item_def_id: "elixir_burn_renewal".into(), count: 2 },
            32_000,
        )
        .unwrap();

    // 4. Indexed multi-dimensional query (`category` + `sub_category` + `item_def_id` + `price` range)
    let mats = MarketService::query_listings_filtered(
        &db,
        &data,
        MarketQueryFilter {
            category: Some(ItemCategory::Material),
            sub_category: Some(ItemSubCategory::ApexEssence),
            item_def_id: Some("mat_taixu_prime_essence"),
            grade: Some(Grade::Yi),
            min_price: Some(10_000),
            max_price: Some(20_000),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(mats.len(), 1);
    assert_eq!(mats[0].listing_id, mat_lid);
    assert_eq!(mats[0].item_def_id, "mat_taixu_prime_essence");
    assert_eq!(mats[0].category, "material");
    assert_eq!(mats[0].sub_category, "apex_essence");
    assert!(matches!(mats[0].item, MarketItemPayload::Stack { count: 6, .. }));

    let elixirs = MarketService::query_listings_filtered(
        &db,
        &data,
        MarketQueryFilter {
            category: Some(ItemCategory::Treasure),
            sub_category: Some(ItemSubCategory::BurnRenewal),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(elixirs.len(), 1);
    assert_eq!(elixirs[0].listing_id, elixir_lid);

    // 5. Purchase with 5% tax & cancel returning unbound stock to seller bag
    let (_, net, tax) = stall_mgr.buy_from_stall(&db, &data, buyer, seller, elixir_lid).unwrap();
    assert_eq!(tax, 1_600);
    assert_eq!(net, 30_400);
    let buyer_snap = AuthCharService::build_char_snapshot(&db, &data, buyer).unwrap();
    assert_eq!(buyer_snap.inventory.stack_count("elixir_burn_renewal", None), 2);
    assert_eq!(buyer_snap.burn_renewal_elixirs, 2);

    MarketService::cancel_listing(&db, seller, mat_lid).unwrap();
    MarketService::cancel_listing(&db, seller, eq_lid).unwrap();
    MarketService::cancel_listing(&db, seller, art_lid).unwrap();
    let seller_snap = AuthCharService::build_char_snapshot(&db, &data, seller).unwrap();
    // 10 unbound restored + 5 bound untouched = 15 total
    assert_eq!(seller_snap.inventory.stack_count("mat_taixu_prime_essence", None), 15);
}
