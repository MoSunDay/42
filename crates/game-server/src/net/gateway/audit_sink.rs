//! Asynchronous bounded batch writer & Turso query helpers for anti-cheat audit logs & sanctions.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use xian_shield_server::AuditEventRecord;

use crate::db::{params, Database, DbError};

pub const AUDIT_QUEUE_CAPACITY: usize = 4_096;
const AUDIT_BATCH_MAX: usize = 64;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedAuditRow {
    pub event_id: i64,
    pub ts_ms: i64,
    pub account_id: i64,
    pub char_id: Option<i64>,
    pub rule_code: String,
    pub severity_points: i64,
    pub cumulative_score: i64,
    pub action: String,
    pub enforced: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SanctionRow {
    pub account_id: i64,
    pub status: String,
    pub reason_code: String,
    pub updated_at_ms: i64,
    pub expires_at_ms: Option<i64>,
    pub appeal_note: String,
}

/// Spawn a non-blocking background batch writer persisting `AuditEventRecord` batches to Turso.
pub fn spawn_audit_batch_writer(
    db: Database,
    persisted_counter: Arc<AtomicU64>,
) -> mpsc::Sender<AuditEventRecord> {
    let (tx, mut rx) = mpsc::channel::<AuditEventRecord>(AUDIT_QUEUE_CAPACITY);
    tokio::spawn(async move {
        let mut batch: Vec<AuditEventRecord> = Vec::with_capacity(AUDIT_BATCH_MAX);
        let mut interval = tokio::time::interval(Duration::from_millis(120));
        loop {
            tokio::select! {
                maybe = rx.recv() => {
                    match maybe {
                        Some(rec) => {
                            batch.push(rec);
                            while batch.len() < AUDIT_BATCH_MAX {
                                match rx.try_recv() {
                                    Ok(more) => batch.push(more),
                                    Err(_) => break,
                                }
                            }
                            if batch.len() >= AUDIT_BATCH_MAX {
                                flush_batch(&db, &mut batch, &persisted_counter).await;
                            }
                        }
                        None => {
                            if !batch.is_empty() {
                                flush_batch(&db, &mut batch, &persisted_counter).await;
                            }
                            break;
                        }
                    }
                }
                _ = interval.tick() => {
                    if !batch.is_empty() {
                        flush_batch(&db, &mut batch, &persisted_counter).await;
                    }
                }
            }
        }
    });
    tx
}

async fn flush_batch(
    db: &Database,
    batch: &mut Vec<AuditEventRecord>,
    persisted_counter: &Arc<AtomicU64>,
) {
    let items = std::mem::take(batch);
    let count = items.len() as u64;
    let db_clone = db.clone();
    let res = tokio::task::spawn_blocking(move || persist_audit_batch(&db_clone, &items)).await;
    if matches!(res, Ok(Ok(()))) {
        persisted_counter.fetch_add(count, Ordering::Relaxed);
    }
}

pub fn persist_audit_batch(db: &Database, items: &[AuditEventRecord]) -> Result<(), DbError> {
    if items.is_empty() {
        return Ok(());
    }
    db.with_immediate_tx(|tx| {
        for rec in items {
            let rule_str = format!("{:?}", rec.rule);
            let action_str = format!("{:?}", rec.action);
            let enforced_i: i64 = if rec.enforced { 1 } else { 0 };
            tx.execute(
                "INSERT INTO anticheat_audit_events \
                 (ts_ms, account_id, char_id, rule_code, severity_points, cumulative_score, action, enforced, detail) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    rec.ts_ms as i64,
                    rec.account_id as i64,
                    rec.char_id.map(|c| c as i64),
                    rule_str,
                    rec.severity_points as i64,
                    rec.cumulative_score as i64,
                    action_str,
                    enforced_i,
                    rec.detail.clone(),
                ],
            )?;
            if rec.enforced && matches!(rec.action, xian_shield_server::RiskAction::SuspendAccount) {
                tx.execute(
                    "INSERT INTO anticheat_sanctions (account_id, status, reason_code, updated_at_ms, expires_at_ms, appeal_note) \
                     VALUES (?1, 'active', ?2, ?3, NULL, '') \
                     ON CONFLICT(account_id) DO UPDATE SET status='active', reason_code=excluded.reason_code, updated_at_ms=excluded.updated_at_ms",
                    params![rec.account_id as i64, format!("{:?}", rec.rule), rec.ts_ms as i64],
                )?;
            }
        }
        Ok(())
    })
}

pub fn query_persisted_audit_events(db: &Database, limit: usize) -> Result<Vec<PersistedAuditRow>, DbError> {
    let lim = limit.clamp(1, 500) as i64;
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(
            "SELECT event_id, ts_ms, account_id, char_id, rule_code, severity_points, \
             cumulative_score, action, enforced, detail \
             FROM anticheat_audit_events ORDER BY event_id DESC LIMIT ?1",
        )?;
        let mut rows = stmt.query(params![lim])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            out.push(PersistedAuditRow {
                event_id: r.get(0)?,
                ts_ms: r.get(1)?,
                account_id: r.get(2)?,
                char_id: r.get(3)?,
                rule_code: r.get(4)?,
                severity_points: r.get(5)?,
                cumulative_score: r.get(6)?,
                action: r.get(7)?,
                enforced: r.get::<_, i64>(8)? != 0,
                detail: r.get(9)?,
            });
        }
        Ok(out)
    })
}

pub fn query_sanctions(db: &Database, limit: usize) -> Result<Vec<SanctionRow>, DbError> {
    let lim = limit.clamp(1, 500) as i64;
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(
            "SELECT account_id, status, reason_code, updated_at_ms, expires_at_ms, appeal_note \
             FROM anticheat_sanctions ORDER BY updated_at_ms DESC LIMIT ?1",
        )?;
        let mut rows = stmt.query(params![lim])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            out.push(SanctionRow {
                account_id: r.get(0)?,
                status: r.get(1)?,
                reason_code: r.get(2)?,
                updated_at_ms: r.get(3)?,
                expires_at_ms: r.get(4)?,
                appeal_note: r.get(5)?,
            });
        }
        Ok(out)
    })
}

pub fn lift_sanction(db: &Database, account_id: u64, now_ms: i64, note: &str) -> Result<usize, DbError> {
    db.with_immediate_tx(|tx| {
        Ok(tx.execute(
            "UPDATE anticheat_sanctions SET status = 'lifted', updated_at_ms = ?1, appeal_note = ?2 \
             WHERE account_id = ?3",
            params![now_ms, note.to_string(), account_id as i64],
        )?)
    })
}
