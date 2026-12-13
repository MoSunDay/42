//! Schema v9 migration: losslessly repairs legacy SQLite `AUTOINCREMENT` tables opened in
//! pure-Rust Turso MVCC mode by ensuring every `AUTOINCREMENT` table owns its Turso sequence
//! backing table (`__turso_internal_seq___turso_internal_autoincrement_<table>`).
//!
//! Background: databases originally created by C SQLite (`rusqlite`/`sqlite3`) only record
//! high-water marks in `sqlite_sequence`. When opened in Turso MVCC mode (`journal_mode = 'mvcc'`),
//! Turso's `INSERT` bytecode reads `__turso_internal_seq___turso_internal_autoincrement_<table>`
//! and fails with `missing backing table for sequence` if the table predates Turso's `CREATE TABLE`.
//! Rebuilding any such table through Turso's native `CREATE TABLE ... AUTOINCREMENT` + row copy +
//! `ALTER TABLE ... RENAME TO` auto-provisions the backing table while preserving 100% of rows,
//! primary keys, secondary indexes, foreign keys, and `sqlite_sequence` watermarks.

use crate::db::{
    now_unix_ms, verify_foreign_keys_sql, DbError, OptionalExtension, TursoConn,
};
use shared_proto::GameErrorCode;

const BACKING_TABLE_PREFIX: &str = "__turso_internal_seq___turso_internal_autoincrement_";

/// Idempotently ensure every user table with `AUTOINCREMENT` has its Turso backing sequence table.
/// Fast zero-write no-op on databases already created or upgraded by Turso.
pub fn ensure_turso_autoincrement_backing_tables(conn: &TursoConn) -> Result<(), DbError> {
    let candidates = find_tables_missing_autoinc_backing(conn)?;
    if candidates.is_empty() {
        record_v9_if_missing(conn)?;
        return Ok(());
    }

    conn.pragma_update("foreign_keys", "OFF")?;
    let rebuild_res = (|| -> Result<(), DbError> {
        for (tbl, ddl) in &candidates {
            rebuild_table_for_turso_autoinc(conn, tbl, ddl)?;
        }
        record_v9_if_missing(conn)?;
        Ok(())
    })();
    let fk_restore = conn.pragma_update("foreign_keys", "ON");
    rebuild_res?;
    fk_restore?;
    verify_foreign_keys_sql(conn)
}

fn find_tables_missing_autoinc_backing(conn: &TursoConn) -> Result<Vec<(String, String)>, DbError> {
    let mut stmt = conn.prepare(
        "SELECT name, sql FROM sqlite_master
         WHERE type = 'table'
           AND sql IS NOT NULL
           AND name NOT LIKE 'sqlite_%'
           AND name NOT LIKE '__turso_%'
         ORDER BY name",
    )?;
    let mut rows = stmt.query(())?;
    let mut autoinc_tables = Vec::new();
    while let Some(row) = rows.next()? {
        let name: String = row.get(0)?;
        let sql: String = row.get(1)?;
        if sql.to_ascii_uppercase().contains("AUTOINCREMENT") {
            autoinc_tables.push((name, sql));
        }
    }
    drop(rows);
    drop(stmt);

    let mut missing = Vec::new();
    for (name, sql) in autoinc_tables {
        let backing = format!("{BACKING_TABLE_PREFIX}{}", name.to_ascii_lowercase());
        let exists: i64 = conn.query_row(
            "SELECT COUNT(1) FROM sqlite_master WHERE type = 'table' AND LOWER(name) = ?1",
            [backing.as_str()],
            |r| r.get(0),
        )?;
        if exists == 0 {
            missing.push((name, sql));
        }
    }
    Ok(missing)
}

fn rebuild_table_for_turso_autoinc(
    conn: &TursoConn,
    table: &str,
    original_ddl: &str,
) -> Result<(), DbError> {
    let open_paren = original_ddl.find('(').ok_or_else(|| {
        DbError::rejected(
            GameErrorCode::InternalError,
            format!("cannot locate '(' in CREATE TABLE DDL for '{table}'"),
        )
    })?;
    let tmp_table = format!("{table}__turso_autoinc_rebuild");
    let escaped_tbl = table.replace('"', "\"\"");
    let escaped_tmp = tmp_table.replace('"', "\"\"");

    // Capture explicit secondary indexes and pre-rebuild row count & legacy watermark
    let index_sqls = list_table_index_sqls(conn, table)?;
    let old_count: i64 = conn.query_row(
        &format!(r#"SELECT COUNT(1) FROM "{escaped_tbl}""#),
        (),
        |r| r.get(0),
    )?;
    let legacy_seq = read_sqlite_sequence_watermark(conn, table)?;

    // Clean any leftover temp table from a previously interrupted attempt
    let _ = conn.execute(&format!(r#"DROP TABLE IF EXISTS "{escaped_tmp}""#), ());

    // 1. Create temp table with Turso's native CREATE TABLE ... AUTOINCREMENT bytecode
    let create_tmp_sql = format!(
        r#"CREATE TABLE "{escaped_tmp}" {}"#,
        &original_ddl[open_paren..]
    );
    conn.execute_batch(&create_tmp_sql)?;

    // 2. Losslessly copy every row preserving original primary key IDs
    conn.execute(
        &format!(r#"INSERT INTO "{escaped_tmp}" SELECT * FROM "{escaped_tbl}""#),
        (),
    )?;
    let new_count: i64 = conn.query_row(
        &format!(r#"SELECT COUNT(1) FROM "{escaped_tmp}""#),
        (),
        |r| r.get(0),
    )?;
    if new_count != old_count {
        let _ = conn.execute(&format!(r#"DROP TABLE IF EXISTS "{escaped_tmp}""#), ());
        return Err(DbError::rejected(
            GameErrorCode::InternalError,
            format!(
                "lossless rebuild count mismatch for '{table}': expected {old_count}, copied {new_count}"
            ),
        ));
    }

    // 3. Swap legacy table -> Turso-native table (ALTER TABLE RENAME rewrites backing table entry!)
    conn.execute(&format!(r#"DROP TABLE "{escaped_tbl}""#), ())?;
    conn.execute(
        &format!(r#"ALTER TABLE "{escaped_tmp}" RENAME TO "{escaped_tbl}""#),
        (),
    )?;

    // 4. Recreate secondary indexes
    for idx_sql in index_sqls {
        conn.execute_batch(&idx_sql)?;
    }

    // 5. Advance Turso sequence past legacy sqlite_sequence watermark if rows were ever deleted
    if let Some(seq) = legacy_seq {
        if seq > 0 {
            let seq_name = format!("__turso_internal_autoincrement_{}", table.to_ascii_lowercase())
                .replace('\'', "''");
            let _ = conn.query_row(
                &format!("SELECT setval('{seq_name}', {seq}, true)"),
                (),
                |r| r.get::<_, i64>(0),
            );
        }
    }
    Ok(())
}

fn list_table_index_sqls(conn: &TursoConn, table: &str) -> Result<Vec<String>, DbError> {
    let mut stmt = conn.prepare(
        "SELECT sql FROM sqlite_master WHERE type = 'index' AND tbl_name = ?1 AND sql IS NOT NULL",
    )?;
    let mut rows = stmt.query([table])?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        let sql: String = row.get(0)?;
        out.push(sql);
    }
    Ok(out)
}

fn read_sqlite_sequence_watermark(conn: &TursoConn, table: &str) -> Result<Option<i64>, DbError> {
    let has_seq: i64 = conn.query_row(
        "SELECT COUNT(1) FROM sqlite_master WHERE type = 'table' AND name = 'sqlite_sequence'",
        (),
        |r| r.get(0),
    )?;
    if has_seq == 0 {
        return Ok(None);
    }
    Ok(conn
        .query_row(
            "SELECT seq FROM sqlite_sequence WHERE name = ?1",
            [table],
            |r| r.get(0),
        )
        .optional()?)
}

fn record_v9_if_missing(conn: &TursoConn) -> Result<(), DbError> {
    let applied: i64 = conn.query_row(
        "SELECT COUNT(1) FROM schema_migrations WHERE version = 9",
        (),
        |r| r.get(0),
    )?;
    if applied == 0 {
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (9, ?1)",
            [now_unix_ms()],
        )?;
    }
    Ok(())
}
