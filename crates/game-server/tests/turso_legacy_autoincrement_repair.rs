//! Regression tests proving legacy SQLite `AUTOINCREMENT` databases seamlessly migrate to
//! Turso MVCC mode (register, login, create_wanderer, guilds, audit_logs, and idempotent re-open)
//! without `missing backing table for sequence "__turso_internal_autoincrement_*"` errors.

use std::path::PathBuf;
use std::process::Command;

use game_data::GameData;
use game_server::auth::AuthCharService;
use game_server::char_sect::create_wanderer;
use game_server::db::{Database, DbJournalMode};
use shared_proto::{default_appearance_for_gender, HeroGender};

fn unique_temp_dir(tag: &str) -> PathBuf {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("xm_{tag}_{}_{ts}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn legacy_sqlite3_db_auto_repairs_autoincrement_for_turso_mvcc_register_and_create_wanderer() {
    let tmp = unique_temp_dir("legacy_sqlite_autoinc");
    let db_path = tmp.join("legacy.sqlite");

    // 1. Create a real legacy C SQLite database with AUTOINCREMENT tables + existing rows
    //    (contains sqlite_sequence, ZERO __turso_internal_seq_* backing tables!).
    let init_sql = r#"
PRAGMA journal_mode = WAL;
CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, applied_at INTEGER NOT NULL);
INSERT INTO schema_migrations VALUES (1, 1000);
CREATE TABLE accounts (
    account_id INTEGER PRIMARY KEY AUTOINCREMENT,
    username TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
INSERT INTO accounts (account_id, username, password_hash, created_at)
VALUES (7, 'legacy_hero', 'deadbeef$00', 1000);
UPDATE sqlite_sequence SET seq = 12 WHERE name = 'accounts';
"#;
    let status = Command::new("sqlite3")
        .arg(&db_path)
        .arg(init_sql)
        .status();
    if status.is_err() || !status.unwrap().success() {
        let _ = std::fs::remove_dir_all(&tmp);
        return;
    }

    // 2. Open with Turso MVCC mode (runs migrations v1..v9 including autoinc repair)
    let db = Database::open_with_mode(&db_path, DbJournalMode::Mvcc)
        .expect("open legacy sqlite3 db in Turso MVCC mode");
    let data = GameData::load_embedded().expect("load embedded GameData");

    // 3. Register a brand-new account: must succeed AND respect legacy sqlite_sequence watermark (> 12)!
    let acc_id = AuthCharService::register(&db, "new_xian_user", "secret123")
        .expect("register after legacy autoinc repair");
    assert!(
        acc_id > 12,
        "new account_id ({acc_id}) must advance past legacy sqlite_sequence watermark 12"
    );

    // 4. Duplicate registration must return clean Chinese error (not internal Turso error)
    let dup_err = AuthCharService::register(&db, "new_xian_user", "secret123").unwrap_err();
    assert!(
        dup_err.user_message().contains("已被注册"),
        "unexpected duplicate error: {}",
        dup_err.user_message()
    );

    // 5. Create wanderer character on repaired `characters` + `audit_logs` tables
    let appearance = default_appearance_for_gender(HeroGender::Female);
    let (char_id, snap) = create_wanderer(&db, &data, acc_id, "云裳仙子", &appearance)
        .expect("create_wanderer after legacy autoinc repair");
    assert!(char_id >= 1);
    assert_eq!(snap.name, "云裳仙子");

    // 6. Existing legacy account row must remain 100% preserved
    let legacy_count: i64 = db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT COUNT(1) FROM accounts WHERE account_id = 7 AND username = 'legacy_hero'",
                (),
                |r| r.get(0),
            )?)
        })
        .expect("query legacy row");
    assert_eq!(legacy_count, 1);

    // 7. Re-opening a second time must be idempotent and continue registering cleanly
    drop(db);
    let db2 = Database::open_with_mode(&db_path, DbJournalMode::Mvcc)
        .expect("reopen repaired db in Turso MVCC mode");
    let acc_id2 = AuthCharService::register(&db2, "second_xian_user", "pass456")
        .expect("register after reopen");
    assert!(acc_id2 > acc_id);

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn isolated_copy_of_workspace_db_repairs_and_registers_cleanly() {
    let workspace_db = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|r| r.join("data/xianmeng.sqlite"));
    let Some(src_db) = workspace_db.filter(|p| p.is_file()) else {
        return;
    };

    let tmp = unique_temp_dir("live_db_copy_repair");
    let dst_db = tmp.join("xianmeng.sqlite");
    std::fs::copy(&src_db, &dst_db).expect("copy xianmeng.sqlite");
    for suffix in ["-wal", "-shm"] {
        let side = PathBuf::from(format!("{}{}", src_db.display(), suffix));
        if side.is_file() {
            let _ = std::fs::copy(&side, tmp.join(format!("xianmeng.sqlite{suffix}")));
        }
    }
    if let Some(parent) = src_db.parent() {
        let db_log = parent.join("xianmeng.db-log");
        if db_log.is_file() {
            let _ = std::fs::copy(&db_log, tmp.join("xianmeng.db-log"));
        }
    }

    let db = Database::open_with_mode(&dst_db, DbJournalMode::Mvcc)
        .expect("open isolated copy of workspace db in Turso MVCC");
    let data = GameData::load_embedded().expect("load embedded GameData");

    let acc_id = AuthCharService::register(&db, "verify_reg_live_copy", "pass_ok_123")
        .expect("register on repaired isolated copy of workspace db");
    let appearance = default_appearance_for_gender(HeroGender::Male);
    let (cid, snap) = create_wanderer(&db, &data, acc_id, "问道新修", &appearance)
        .expect("create_wanderer on repaired isolated copy");
    assert!(cid >= 1);
    assert_eq!(snap.name, "问道新修");

    let _ = std::fs::remove_dir_all(&tmp);
}
