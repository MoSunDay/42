use std::sync::{Arc, Barrier};
use std::thread;

use game_data::GameData;
use game_server::db::{ArtifactRow, Database, EquipmentRow};
use shared_proto::GameErrorCode;

fn temp_db_path(label: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "xianmeng_acid_{label}_{}_{nanos}.sqlite",
        std::process::id()
    ))
}

fn cleanup_sqlite_files(path: &std::path::Path) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(path.with_extension("sqlite-wal"));
    let _ = std::fs::remove_file(path.with_extension("sqlite-shm"));
}

#[test]
fn concurrent_artifact_market_list_vs_recharge_never_duplicates_or_loses_item() {
    let data = Arc::new(GameData::load_embedded().unwrap());
    let db_path = temp_db_path("art_race");
    let db = Database::open(&db_path).unwrap();
    let (_, char_id) = db
        .tx_create_account_and_character("art_owner", "hash1", "法器师", "lingxu", 500_000)
        .unwrap();

    for round in 0..20i64 {
        let target_id = 10_000 + round * 2;
        let sacrifice_id = 10_000 + round * 2 + 1;

        db.tx_insert_artifact(&ArtifactRow {
            item_id: target_id,
            owner_char_id: char_id,
            artifact_id: "art_pojun_sword".into(),
            grade: "A".into(),
            charges: 5,
            max_charges: 30,
            equipped_slot: Some(0),
            locked_for_listing: false,
            consumed: false,
            tradable: true,
            version: 1,
        })
        .unwrap();
        db.tx_insert_artifact(&ArtifactRow {
            item_id: sacrifice_id,
            owner_char_id: char_id,
            artifact_id: "art_pojun_sword".into(),
            grade: "A".into(),
            charges: 5,
            max_charges: 30,
            equipped_slot: None,
            locked_for_listing: false,
            consumed: false,
            tradable: true,
            version: 1,
        })
        .unwrap();

        let barrier = Arc::new(Barrier::new(2));
        let db_a = db.open_independent_handle().unwrap();
        let db_b = db.open_independent_handle().unwrap();
        let b_a = barrier.clone();
        let b_b = barrier.clone();
        let data_b = data.clone();

        let t_list = thread::spawn(move || {
            b_a.wait();
            db_a.tx_list_artifact_on_market(char_id, sacrifice_id, 80_000)
        });
        let t_recharge = thread::spawn(move || {
            b_b.wait();
            db_b.tx_recharge_artifact(&data_b, char_id, target_id, sacrifice_id)
        });

        let res_list = t_list.join().unwrap();
        let res_recharge = t_recharge.join().unwrap();

        // STRICT ACID INVARIANT: EXACTLY ONE succeeds and ONE fails!
        assert_ne!(
            res_list.is_ok(),
            res_recharge.is_ok(),
            "round {round}: list={res_list:?}, recharge={res_recharge:?}"
        );

        let target_after = db.get_artifact(target_id).unwrap().unwrap();
        let sac_after = db.get_artifact(sacrifice_id).unwrap().unwrap();
        if res_list.is_ok() {
            assert!(sac_after.locked_for_listing);
            assert!(!sac_after.consumed);
            assert_eq!(target_after.charges, 5);
        } else {
            assert!(sac_after.consumed);
            assert!(!sac_after.locked_for_listing);
            assert_eq!(target_after.charges, 10); // 5 + 5 (A-grade recharge)
        }
    }

    cleanup_sqlite_files(&db_path);
}

#[test]
fn concurrent_16_buyers_racing_same_grade_a_listing_conserves_silver_and_single_owner() {
    let db_path = temp_db_path("buy_race");
    let db = Database::open(&db_path).unwrap();

    let (_, seller_id) = db
        .tx_create_account_and_character("seller_0", "h0", "青云掌柜", "tianjian", 100_000)
        .unwrap();
    let equip_id = 77_001i64;
    db.tx_insert_equipment(&EquipmentRow {
        item_id: equip_id,
        owner_char_id: seller_id,
        slot: "weapon".into(),
        name: "青锋灵剑".into(),
        grade: "A".into(),
        appearance_id: "app_weapon_qingfeng_sword".into(),
        identified: true,
        primary_value: 390,
        secondary_value: 340,
        affixes_json: "[]".into(),
        gem_kind: Some("chiyang".into()),
        gem_level: 6,
        potential_active: false,
        activated_war_epoch: None,
        extension_charges: 0,
        burn_active: false,
        burn_war_epoch: None,
        burn_renewal_charges: 0,
        burn_withered_epoch: None,
        enlightenment_json: None,
        tradable: true,
        location: "bag".into(),
        destroyed_epoch: None,
        version: 1,
        crafter_name: None,
        crafter_badge: None,
        guaranteed_min_grade: None,
    })
    .unwrap();

    let price = 100_000i64;
    let listing_id = db
        .tx_list_equipment_on_market(seller_id, equip_id, price)
        .unwrap();

    let num_buyers = 16usize;
    let mut buyer_ids = Vec::with_capacity(num_buyers);
    for i in 0..num_buyers {
        let (_, bid) = db
            .tx_create_account_and_character(
                &format!("buyer_{i}"),
                "hb",
                &format!("豪客{i}"),
                "xuanlei",
                200_000,
            )
            .unwrap();
        buyer_ids.push(bid);
    }
    let initial_total_silver: i64 = 100_000 + (num_buyers as i64) * 200_000;

    let barrier = Arc::new(Barrier::new(num_buyers));
    let mut handles = Vec::with_capacity(num_buyers);
    for &bid in &buyer_ids {
        let h_db = db.open_independent_handle().unwrap();
        let bar = barrier.clone();
        handles.push(thread::spawn(move || {
            bar.wait();
            (bid, h_db.tx_buy_market_listing(bid, listing_id, 5))
        }));
    }

    let mut winners = Vec::new();
    let mut losers = 0usize;
    for h in handles {
        let (bid, res) = h.join().unwrap();
        match res {
            Ok((net, tax)) => {
                assert_eq!(tax, 5_000);
                assert_eq!(net, 95_000);
                winners.push(bid);
            }
            Err(err) => {
                assert_eq!(err.error_code(), GameErrorCode::ListingAlreadySold);
                losers += 1;
            }
        }
    }

    assert_eq!(winners.len(), 1, "EXACTLY 1 buyer may win the race");
    assert_eq!(losers, num_buyers - 1);

    let winner_id = winners[0];
    let eq_after = db.get_equipment(equip_id).unwrap().unwrap();
    assert_eq!(eq_after.owner_char_id, winner_id);
    assert_eq!(eq_after.location, "bag");

    // Exact server-wide silver conservation (zero duplication, zero leak!)
    let mut final_total_silver = db.get_character(seller_id).unwrap().unwrap().silver;
    assert_eq!(final_total_silver, 195_000);
    for &bid in &buyer_ids {
        let s = db.get_character(bid).unwrap().unwrap().silver;
        if bid == winner_id {
            assert_eq!(s, 100_000);
        } else {
            assert_eq!(s, 200_000);
        }
        final_total_silver += s;
    }
    assert_eq!(final_total_silver + 5_000, initial_total_silver);

    cleanup_sqlite_files(&db_path);
}

#[test]
fn db_enforces_a_plus_redline_and_idempotent_crash_safe_war_settlement() {
    let db_path = temp_db_path("war_settle");
    {
        let db = Database::open(&db_path).unwrap();
        let (_, cid) = db
            .tx_create_account_and_character("war_hero", "hw", "镇岳剑仙", "tianjian", 500_000)
            .unwrap();
        db.tx_grant_spirit_anchor_jades(cid, 2).unwrap();

        // 1. Grade B equipment strictly rejected from A+ market!
        db.tx_insert_equipment(&EquipmentRow {
            item_id: 9001,
            owner_char_id: cid,
            slot: "helmet".into(),
            name: "玄铁冠".into(),
            grade: "B".into(),
            appearance_id: "app_helmet_xuantie_helm".into(),
            identified: true,
            primary_value: 200,
            secondary_value: 150,
            affixes_json: "[]".into(),
            gem_kind: None,
            gem_level: 0,
            potential_active: false,
            activated_war_epoch: None,
            extension_charges: 0,
            burn_active: false,
            burn_war_epoch: None,
            burn_renewal_charges: 0,
            burn_withered_epoch: None,
            enlightenment_json: None,
            tradable: false,
            location: "bag".into(),
            destroyed_epoch: None,
            version: 1,
            crafter_name: None,
            crafter_badge: None,
            guaranteed_min_grade: None,
        })
        .unwrap();
        let err = db.tx_list_equipment_on_market(cid, 9001, 10_000).unwrap_err();
        assert_eq!(err.error_code(), GameErrorCode::GradeBelowATradeForbidden);

        // Even raw SQL INSERT of Grade Ding(丁) or Wu(戊) into market_listings fails DB CHECK constraint!
        for bad_g in ["Wu", "Ding", "C", "D"] {
            let sql_check = db.with_conn(|conn| {
                Ok(conn.execute(
                    "INSERT INTO market_listings (seller_char_id, item_type, item_ref_id, item_payload_json, grade, price_silver, status, version, created_at)
                     VALUES (?1, 'equipment', 9001, '{}', ?2, 10000, 'active', 1, 1)",
                    game_server::db::params![cid, bad_g],
                ))
            })
            .unwrap();
            assert!(
                sql_check.is_err(),
                "DB CHECK constraint must block Grade {bad_g} market inserts (only Bing+ 丙/乙/甲 allowed)"
            );
        }

        // 2. Potential-activated gear across warehouse, market_listing, and equipped (extended x2 with 太虚定灵玉!)
        for (id, loc) in [(9010, "equipped"), (9011, "warehouse"), (9012, "bag")] {
            db.tx_insert_equipment(&EquipmentRow {
                item_id: id,
                owner_char_id: cid,
                slot: "weapon".into(),
                name: format!("潜能神兵{id}"),
                grade: "S".into(),
                appearance_id: "app_weapon_pojun_greatsword".into(),
                identified: true,
                primary_value: 520,
                secondary_value: 460,
                affixes_json: "[]".into(),
                gem_kind: Some("chiyang".into()),
                gem_level: 8,
                potential_active: true,
                activated_war_epoch: Some(1),
                extension_charges: 0,
                burn_active: false,
                burn_war_epoch: None,
                burn_renewal_charges: 0,
                burn_withered_epoch: None,
                enlightenment_json: Some(r#"{"school":"yanyang","value":60}"#.into()),
                tradable: true,
                location: loc.into(),
                destroyed_epoch: None,
                version: 1,
                crafter_name: None,
                crafter_badge: None,
                guaranteed_min_grade: None,
            })
            .unwrap();
        }
        // Try hiding 9012 on market listing to dodge war destruction -> MUST still be destroyed!
        let _listing_9012 = db.tx_list_equipment_on_market(cid, 9012, 999_999).unwrap();
        // Extend 9010 TWICE with S-grade 太虚定灵玉!
        assert_eq!(db.tx_apply_spirit_anchor_jade(cid, 9010).unwrap(), 1);
        assert_eq!(db.tx_apply_spirit_anchor_jade(cid, 9010).unwrap(), 2);
        assert_eq!(db.get_character(cid).unwrap().unwrap().spirit_anchor_jades, 0);

        // Settle War Epoch 1
        let sum1 = db.tx_settle_war_epoch_potential(1).unwrap();
        assert!(!sum1.already_settled);
        assert_eq!(sum1.extended_count, 1);
        assert_eq!(sum1.destroyed_count, 2); // Both warehouse 9011 and market_listing 9012 destroyed!

        // Replay settlement for Epoch 1 (simulating crash recovery retry) -> 100% IDEMPOTENT!
        let sum1_retry = db.tx_settle_war_epoch_potential(1).unwrap();
        assert!(sum1_retry.already_settled);
        assert_eq!(sum1_retry.destroyed_count, 0);
        assert_eq!(sum1_retry.extended_count, 0);
    }

    // Reopen from disk to prove WAL durability across process restart!
    {
        let reopened = Database::open(&db_path).unwrap();
        let eq_9010 = reopened.get_equipment(9010).unwrap().unwrap();
        let eq_9011 = reopened.get_equipment(9011).unwrap().unwrap();
        let eq_9012 = reopened.get_equipment(9012).unwrap().unwrap();

        assert_eq!(eq_9010.location, "equipped");
        assert_eq!(eq_9010.extension_charges, 1); // 2 -> 1 (NOT 0 from retry!)
        assert_eq!(eq_9011.location, "destroyed");
        assert_eq!(eq_9011.destroyed_epoch, Some(1));
        assert!(eq_9011.enlightenment_json.is_none());
        assert_eq!(eq_9012.location, "destroyed");
        assert!(reopened.count_audit_logs(Some("war_potential_destroyed")).unwrap() == 2);
    }

    cleanup_sqlite_files(&db_path);
}
