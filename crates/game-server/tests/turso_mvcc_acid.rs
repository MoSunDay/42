//! Pure-Rust Turso (`turso 0.9.0-pre.2`) multi-connection MVCC & WAL ACID verification:
//! - 16 concurrent `with_tx_async` (`BEGIN CONCURRENT`) writers contending on the same row
//! - MVCC write-write conflict rollback & retry with 100% silver conservation
//! - 5 consecutive database close + reopen durability cycles
//! - `DbJournalMode::Wal` compatibility mode + online `VACUUM INTO` hot backup integrity.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use game_server::db::{verify_foreign_keys_sql, Database, DbJournalMode};
use tokio::sync::Barrier;

static TEST_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_db_path(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("xianmeng_turso_{tag}_{nanos}_{seq}.sqlite"))
}

fn cleanup_db_files(path: &Path) {
    let base = path.to_string_lossy();
    for suffix in ["", "-wal", "-shm", "-log"] {
        let _ = std::fs::remove_file(format!("{base}{suffix}"));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn turso_mvcc_16_concurrent_async_tx_and_5_reopens() {
    let db_path = temp_db_path("mvcc16");
    let db = Database::open_with_mode_async(&db_path, DbJournalMode::Mvcc)
        .await
        .expect("open MVCC Turso DB");
    assert_eq!(db.journal_mode(), DbJournalMode::Mvcc);

    let journal_mode: String = db
        .with_conn(|c| Ok(c.query_row("PRAGMA journal_mode", (), |r| r.get(0))?))
        .expect("query PRAGMA journal_mode");
    assert_eq!(journal_mode.to_ascii_lowercase(), "mvcc");

    // Seed shared treasury + 16 concurrent payer accounts
    let (_, treasury_id) = db
        .tx_create_account_and_character("mvcc_treasury", "hash", "仙盟国库", "qingyun", 0)
        .unwrap();

    let mut payer_ids = Vec::with_capacity(16);
    for i in 0..16 {
        let (_, cid) = db
            .tx_create_account_and_character(
                &format!("mvcc_payer_{i}"),
                "hash",
                &format!("并发修士{i}"),
                "lingxu",
                100_000,
            )
            .unwrap();
        payer_ids.push(cid);
    }

    // Launch 16 simultaneous async MVCC `BEGIN CONCURRENT` transactions all updating treasury_id
    let barrier = Arc::new(Barrier::new(16));
    let mut handles = Vec::with_capacity(16);
    for pid in payer_ids.iter().copied() {
        let db_cl = db.clone();
        let bar = Arc::clone(&barrier);
        handles.push(tokio::spawn(async move {
            bar.wait().await;
            db_cl
                .with_tx_async(|conn| async move {
                    let updated = conn
                        .execute(
                            "UPDATE characters SET silver = silver - 10000 WHERE char_id = ?1 AND silver >= 10000",
                            [pid],
                        )
                        .await?;
                    assert_eq!(updated, 1);
                    conn.execute(
                        "UPDATE characters SET silver = silver + 10000 WHERE char_id = ?1",
                        [treasury_id],
                    )
                    .await?;
                    Ok(())
                })
                .await
        }));
    }

    for h in handles {
        h.await.expect("task join").expect("MVCC tx must commit via retry");
    }
    drop(db);

    // 5 full close + reopen durability cycles
    for round in 1..=5 {
        let reopened = Database::open_with_mode_async(&db_path, DbJournalMode::Mvcc)
            .await
            .unwrap_or_else(|e| panic!("reopen round {round} failed: {e}"));
        let treasury_silver: i64 = reopened
            .with_conn(|c| {
                verify_foreign_keys_sql(c)?;
                Ok(c.query_row(
                    "SELECT silver FROM characters WHERE char_id = ?1",
                    [treasury_id],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert_eq!(treasury_silver, 160_000, "round {round} treasury mismatch");

        let total_silver: i64 = reopened
            .with_conn(|c| Ok(c.query_row("SELECT SUM(silver) FROM characters", (), |r| r.get(0))?))
            .unwrap();
        assert_eq!(total_silver, 1_600_000, "round {round} total silver must be conserved");
    }

    cleanup_db_files(&db_path);
}

#[test]
fn turso_wal_mode_concurrency_and_vacuum_hot_backup() {
    let db_path = temp_db_path("wal_backup");
    let backup_path = temp_db_path("wal_backup_snapshot");

    let db = Database::open_with_mode(&db_path, DbJournalMode::Wal).expect("open WAL Turso DB");
    assert_eq!(db.journal_mode(), DbJournalMode::Wal);

    let (_, seller_id) = db
        .tx_create_account_and_character("wal_seller", "hash", "灵宝掌柜", "qingyun", 50_000)
        .unwrap();
    let (_, buyer_id) = db
        .tx_create_account_and_character("wal_buyer", "hash", "问道散修", "heshan", 200_000)
        .unwrap();

    // Concurrent multi-thread writes under WAL mode
    let mut threads = Vec::new();
    for _ in 0..8 {
        let db_cl = db.clone();
        threads.push(std::thread::spawn(move || {
            db_cl
                .with_concurrent_tx(|tx| {
                    tx.execute(
                        "UPDATE characters SET silver = silver - 1000 WHERE char_id = ?1",
                        [buyer_id],
                    )?;
                    tx.execute(
                        "UPDATE characters SET silver = silver + 1000 WHERE char_id = ?1",
                        [seller_id],
                    )?;
                    Ok(())
                })
                .expect("WAL tx succeeds");
        }));
    }
    for t in threads {
        t.join().unwrap();
    }

    // Perform online atomic `VACUUM INTO` hot backup while primary DB is still open
    let out = db.hot_backup_to(&backup_path).expect("VACUUM INTO hot backup");
    assert!(out.exists());

    // Open backup independently in MVCC mode & verify integrity + exact balances
    let restored = Database::open_with_mode(&backup_path, DbJournalMode::Mvcc)
        .expect("open VACUUM INTO backup in MVCC mode");
    let (s_bal, b_bal): (i64, i64) = restored
        .with_conn(|c| {
            verify_foreign_keys_sql(c)?;
            let s: i64 = c.query_row("SELECT silver FROM characters WHERE char_id = ?1", [seller_id], |r| r.get(0))?;
            let b: i64 = c.query_row("SELECT silver FROM characters WHERE char_id = ?1", [buyer_id], |r| r.get(0))?;
            Ok((s, b))
        })
        .unwrap();
    assert_eq!(s_bal, 58_000);
    assert_eq!(b_bal, 192_000);

    drop(restored);
    drop(db);
    cleanup_db_files(&db_path);
    cleanup_db_files(&backup_path);
}
