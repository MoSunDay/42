//! Authoritative item lifecycle ledger (`item_ledger_logs`) persistence & traceability queries.

use crate::db::{now_unix_ms, params, DbError, TursoConn, TursoTx};

/// Immutable ledger write descriptor recorded atomically alongside every inventory mutation.
#[derive(Debug, Clone, Copy)]
pub struct LedgerRecord<'a> {
    pub char_id: u64,
    pub item_def_id: &'a str,
    pub item_uid: Option<u64>,
    pub container: &'a str,
    pub delta: i64,
    pub balance_after: i64,
    pub bound: bool,
    pub reason: &'a str,
    pub counterparty_char_id: Option<u64>,
    pub detail_json: &'a str,
}

/// Persisted ledger entry returned by traceability queries (`query_item_ledger`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemLedgerRow {
    pub ledger_id: i64,
    pub char_id: u64,
    pub item_def_id: String,
    pub item_uid: Option<u64>,
    pub container: String,
    pub delta: i64,
    pub balance_after: i64,
    pub bound: bool,
    pub reason: String,
    pub counterparty_char_id: Option<u64>,
    pub detail_json: String,
    pub created_at: i64,
}

/// Insert an immutable audit row into `item_ledger_logs` inside the active ACID transaction.
pub fn record_item_ledger_in_tx(tx: &TursoTx<'_>, rec: LedgerRecord<'_>) -> Result<(), DbError> {
    let detail = if rec.detail_json.is_empty() {
        "{}"
    } else {
        rec.detail_json
    };
    tx.execute(
        "INSERT INTO item_ledger_logs (
            char_id, item_def_id, item_uid, container, delta, balance_after,
            bound, reason, counterparty_char_id, detail_json, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            rec.char_id as i64,
            rec.item_def_id,
            rec.item_uid.map(|u| u as i64),
            rec.container,
            rec.delta,
            rec.balance_after.max(0),
            if rec.bound { 1i64 } else { 0i64 },
            rec.reason,
            rec.counterparty_char_id.map(|c| c as i64),
            detail,
            now_unix_ms()
        ],
    )?;
    Ok(())
}

/// Query full-lifecycle item ledger history filtered by `char_id`, optional `item_def_id`,
/// and optional `item_uid` (ordered newest-first).
pub fn query_ledger_in_conn(
    conn: &TursoConn,
    char_id: u64,
    item_def_id: Option<&str>,
    item_uid: Option<u64>,
    limit: usize,
) -> Result<Vec<ItemLedgerRow>, DbError> {
    let lim = limit.clamp(1, 500) as i64;
    let mut stmt = conn.prepare(
        "SELECT ledger_id, char_id, item_def_id, item_uid, container, delta, balance_after,
                bound, reason, counterparty_char_id, detail_json, created_at
         FROM item_ledger_logs
         WHERE char_id = ?1
           AND (?2 IS NULL OR item_def_id = ?2)
           AND (?3 IS NULL OR item_uid = ?3)
         ORDER BY ledger_id DESC
         LIMIT ?4",
    )?;
    let mut rows = stmt.query(params![
        char_id as i64,
        item_def_id,
        item_uid.map(|u| u as i64),
        lim
    ])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        out.push(ItemLedgerRow {
            ledger_id: r.get(0)?,
            char_id: r.get::<_, i64>(1)? as u64,
            item_def_id: r.get(2)?,
            item_uid: r.get::<_, Option<i64>>(3)?.map(|v| v as u64),
            container: r.get(4)?,
            delta: r.get(5)?,
            balance_after: r.get(6)?,
            bound: r.get::<_, i64>(7)? != 0,
            reason: r.get(8)?,
            counterparty_char_id: r.get::<_, Option<i64>>(9)?.map(|v| v as u64),
            detail_json: r.get(10)?,
            created_at: r.get(11)?,
        });
    }
    Ok(out)
}
