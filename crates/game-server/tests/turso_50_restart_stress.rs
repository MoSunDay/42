//! Turso Dual-Mode (MVCC & WAL) 50-Restart + 16-Concurrent-Connection Stress Test.
//!
//! Simulates 50 full process close+reopen cycles in `DbJournalMode::Mvcc` AND 50 cycles in
//! `DbJournalMode::Wal`, driving 16 concurrent workers through item grants (ItemUid allocation),
//! container opening, Bag <-> Warehouse moves, batch salvaging, and P2P market trading.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use game_data::{GameData, Grade};
use game_server::db::migrate_v7::verify_turso_integrity_check;
use game_server::db::{
    verify_foreign_keys_sql, Database, DbJournalMode, EntityDomainTag, JS_MAX_SAFE_INTEGER,
};
use game_server::inventory::{
    grant_items, move_container, open_container, salvage_items, ContainerKind, ItemGrant,
    MoveTarget, SalvageTarget,
};
use game_server::market::MarketService;

static STRESS_SEQ: AtomicU64 = AtomicU64::new(1);

fn isolated_temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let seq = STRESS_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("xianmeng_stress_{tag}_{}_{nanos}_{seq}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create isolated tempdir");
    dir
}

fn run_50_restart_16_concurrent_stress(mode: DbJournalMode, tag: &str) {
    let data = Arc::new(GameData::load_embedded().expect("game-data"));
    let td = isolated_temp_dir(tag);
    let db_path = td.join(format!("stress_{tag}.sqlite"));
    let backup_path = td.join(format!("stress_{tag}_hot_backup.sqlite"));

    let char_ids: Vec<u64> = {
        let db = Database::open_with_mode(&db_path, mode).expect("initial open");
        let mut cids = Vec::with_capacity(16);
        for i in 0..16u64 {
            let (_, cid) = db
                .tx_create_account_and_character(
                    &format!("stress_{tag}_{i}"),
                    "hash",
                    &format!("压测道友{i}"),
                    "tianjian",
                    250_000,
                )
                .expect("create stress char");
            grant_items(
                &db,
                &data,
                cid as u64,
                &[
                    ItemGrant::new("box_gem_pouch_lv1_3", 4),
                    ItemGrant::new("mat_jianzhong_star_steel", 12),
                    ItemGrant::new("gem_chiyang_lv06", 6),
                    ItemGrant::new("eq_weapon_pojun_greatsword", 1).with_grade(Grade::Ding),
                ],
                "stress_seed",
            )
            .expect("seed stress items");
            cids.push(cid as u64);
        }
        cids
    };

    let mut seen_uids: HashSet<u64> = HashSet::new();

    for restart in 1..=50u64 {
        let db = Database::open_with_mode(&db_path, mode)
            .unwrap_or_else(|e| panic!("[{tag}] restart {restart} open failed: {e}"));

        let eq_uid = db.next_item_uid(EntityDomainTag::Equipment).expect("alloc eq uid");
        let art_uid = db.next_item_uid(EntityDomainTag::Artifact).expect("alloc art uid");
        assert!(eq_uid.raw() < JS_MAX_SAFE_INTEGER && art_uid.raw() < JS_MAX_SAFE_INTEGER);
        assert!(seen_uids.insert(eq_uid.raw()), "[{tag}] duplicate eq uid at restart {restart}");
        assert!(seen_uids.insert(art_uid.raw()), "[{tag}] duplicate art uid at restart {restart}");

        // 5 full waves × 16 concurrent threads = 80 concurrent multi-system transactions
        if restart % 10 == 0 {
            let mut handles = Vec::with_capacity(16);
            for (idx, &cid) in char_ids.iter().enumerate() {
                let db_cl = db.clone();
                let data_cl = Arc::clone(&data);
                let buyer_cid = char_ids[(idx + 1) % 16];
                handles.push(std::thread::spawn(move || {
                    let seed = restart * 100 + idx as u64;
                    match idx % 5 {
                        0 => {
                            let granted = grant_items(
                                &db_cl,
                                &data_cl,
                                cid,
                                &[
                                    ItemGrant::new("eq_weapon_qingfeng_sword", 1).with_grade(Grade::Ding),
                                    ItemGrant::new("mat_qingqiu_spirit_wood", 3),
                                ],
                                "stress_grant",
                            )
                            .expect("concurrent grant_items");
                            granted.into_iter().filter_map(|g| g.item_uid).collect::<Vec<u64>>()
                        }
                        1 => {
                            let _ = grant_items(&db_cl, &data_cl, cid, &[ItemGrant::new("box_gem_pouch_lv1_3", 1)], "rebox");
                            open_container(&db_cl, &data_cl, cid, "box_gem_pouch_lv1_3", 1, None, seed)
                                .expect("concurrent open_container");
                            Vec::new()
                        }
                        2 => {
                            let mv = MoveTarget::Stack {
                                item_def_id: "mat_jianzhong_star_steel".into(),
                                bound: Some(false),
                                qty: 2,
                            };
                            move_container(&db_cl, &data_cl, cid, &mv, ContainerKind::Bag, ContainerKind::Warehouse)
                                .expect("concurrent stash");
                            move_container(&db_cl, &data_cl, cid, &mv, ContainerKind::Warehouse, ContainerKind::Bag)
                                .expect("concurrent withdraw");
                            Vec::new()
                        }
                        3 => {
                            let granted = grant_items(
                                &db_cl,
                                &data_cl,
                                cid,
                                &[ItemGrant::new("eq_helmet_xuantie_helm", 1).with_grade(Grade::Ding)],
                                "stress_salvage_seed",
                            )
                            .expect("seed salvage");
                            let uid = granted[0].item_uid.expect("equip uid");
                            salvage_items(&db_cl, &data_cl, cid, &[SalvageTarget::Equipment { item_uid: uid }])
                                .expect("concurrent salvage");
                            vec![uid]
                        }
                        _ => {
                            let _ = grant_items(&db_cl, &data_cl, cid, &[ItemGrant::new("gem_chiyang_lv06", 2)], "remkt");
                            let lid = MarketService::list_stack_by_unit_price(
                                &db_cl, &data_cl, cid, "gem_chiyang_lv06", 2, 1_500,
                            )
                            .expect("concurrent market list");
                            MarketService::buy_listing_qty(&db_cl, &data_cl, buyer_cid, lid, Some(1))
                                .expect("concurrent partial market buy");
                            Vec::new()
                        }
                    }
                }));
            }
            for h in handles {
                for uid in h.join().expect("worker join") {
                    assert!(uid < JS_MAX_SAFE_INTEGER);
                    assert!(seen_uids.insert(uid), "[{tag}] duplicate concurrent ItemUid {uid}");
                }
            }
        }

        if restart == 50 {
            db.with_conn(|c| {
                verify_turso_integrity_check(c)?;
                verify_foreign_keys_sql(c)?;
                let neg_silver: i64 = c.query_row("SELECT COUNT(1) FROM characters WHERE silver < 0", [], |r| r.get(0))?;
                let neg_stacks: i64 = c.query_row("SELECT COUNT(1) FROM character_inventory_stacks WHERE count < 0", [], |r| r.get(0))?;
                assert_eq!(neg_silver, 0, "[{tag}] negative silver detected");
                assert_eq!(neg_stacks, 0, "[{tag}] negative stack detected");
                Ok(())
            })
            .expect("final integrity & non-negative audit");

            let bak = db.hot_backup_to(&backup_path).expect("final VACUUM INTO hot backup");
            assert!(bak.exists());
        }
    }

    let reopened_bak = Database::open_with_mode(&backup_path, mode).expect("reopen hot backup");
    reopened_bak
        .with_conn(|c| {
            verify_turso_integrity_check(c)?;
            verify_foreign_keys_sql(c)?;
            Ok(())
        })
        .expect("hot backup integrity check");
    drop(reopened_bak);
    let _ = std::fs::remove_dir_all(&td);
}

#[test]
fn turso_mvcc_and_wal_50_restarts_16_concurrent_ops_stress_test() {
    run_50_restart_16_concurrent_stress(DbJournalMode::Mvcc, "mvcc50");
    run_50_restart_16_concurrent_stress(DbJournalMode::Wal, "wal50");
}
