//! Persisted, globally unique, restart-monotonic, domain-tagged `ItemUid(u64)` allocator
//! backed by Turso `global_id_sequences`.
//!
//! Bit layout (52-bit IEEE-754 JS `Number.MAX_SAFE_INTEGER`-lossless & SQLite `i64`-positive):
//! - Bits 44..51 (8 bits): [`EntityDomainTag`] (`0x01=Equipment`, `0x02=Artifact`, `0x03=Pet`, `0x04=UniqueMisc`)
//! - Bits 0..43 (44 bits): persisted monotonic sequence per domain (`1..=17_592_186_044_415`)
//! - Lock-free ~5ns CAS fast path via packed `AtomicU64` + atomic `1_000`-ID Turso batch refill.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use shared_proto::GameErrorCode;
use tokio::sync::Mutex as AsyncMutex;
use turso::Value as TursoValue;

use crate::db::turso_driver::{run_on_turso, TursoConn, TursoTx};
use crate::db::turso_values::is_retryable_turso_error;
use crate::db::{params, DbError};

pub const DOMAIN_SHIFT: u32 = 44;
pub const SEQ_MASK: u64 = (1u64 << DOMAIN_SHIFT) - 1;
pub const JS_MAX_SAFE_INTEGER: u64 = (1u64 << 53) - 1;
pub const DEFAULT_BATCH_SIZE: u64 = 1_000;
const MAX_REFILL_RETRIES: usize = 64;

/// Orthogonal 8-bit domain tag embedded in every [`ItemUid`] for O(1) cross-table type dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum EntityDomainTag {
    Equipment = 0x01,
    Artifact = 0x02,
    Pet = 0x03,
    UniqueMisc = 0x04,
}

impl EntityDomainTag {
    pub const ALL: [Self; 4] = [Self::Equipment, Self::Artifact, Self::Pet, Self::UniqueMisc];

    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0x01 => Some(Self::Equipment),
            0x02 => Some(Self::Artifact),
            0x03 => Some(Self::Pet),
            0x04 => Some(Self::UniqueMisc),
            _ => None,
        }
    }

    const fn slot_index(self) -> usize {
        (self as u8 - 1) as usize
    }
}

/// Globally unique, domain-tagged, persisted monotonic dynamic instance identifier (`ItemUid`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ItemUid(pub u64);

impl ItemUid {
    pub const fn compose(domain: EntityDomainTag, seq: u64) -> Self {
        Self(((domain.as_u8() as u64) << DOMAIN_SHIFT) | (seq & SEQ_MASK))
    }

    pub const fn domain(raw: u64) -> Option<EntityDomainTag> {
        if (raw >> (DOMAIN_SHIFT + 8)) != 0 {
            return None;
        }
        EntityDomainTag::from_u8(((raw >> DOMAIN_SHIFT) & 0xFF) as u8)
    }

    pub const fn seq(raw: u64) -> u64 {
        raw & SEQ_MASK
    }

    pub const fn is_js_safe(raw: u64) -> bool {
        raw <= JS_MAX_SAFE_INTEGER
    }

    pub const fn raw(self) -> u64 {
        self.0
    }
}

impl From<ItemUid> for u64 {
    fn from(uid: ItemUid) -> Self {
        uid.0
    }
}

struct DomainSlot {
    /// Packed atomic state: `[bits 44..63: remaining in batch][bits 0..43: next_seq]`.
    packed: AtomicU64,
    refill_mu: AsyncMutex<()>,
}

impl DomainSlot {
    fn new() -> Self {
        Self { packed: AtomicU64::new(0), refill_mu: AsyncMutex::new(()) }
    }

    fn try_pop(&self) -> Option<u64> {
        let mut cur = self.packed.load(Ordering::Acquire);
        loop {
            let rem = cur >> DOMAIN_SHIFT;
            if rem == 0 {
                return None;
            }
            let seq = cur & SEQ_MASK;
            let next_packed = ((rem - 1) << DOMAIN_SHIFT) | ((seq + 1) & SEQ_MASK);
            match self.packed.compare_exchange_weak(cur, next_packed, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => return Some(seq),
                Err(actual) => cur = actual,
            }
        }
    }

    fn store_batch(&self, next_seq: u64, remaining: u64) {
        self.packed.store((remaining << DOMAIN_SHIFT) | (next_seq & SEQ_MASK), Ordering::Release);
    }
}

/// Thread-safe, lock-free-fast-path `ItemUid(u64)` allocator backed by Turso `global_id_sequences`.
#[derive(Clone)]
pub struct ItemUidAllocator {
    inner: Arc<turso::Database>,
    use_concurrent_tx: bool,
    batch_size: u64,
    slots: Arc<[DomainSlot; 4]>,
}

impl ItemUidAllocator {
    pub(crate) fn new(inner: Arc<turso::Database>, use_concurrent_tx: bool) -> Self {
        Self::with_batch_size(inner, use_concurrent_tx, DEFAULT_BATCH_SIZE)
    }

    pub(crate) fn with_batch_size(inner: Arc<turso::Database>, use_concurrent_tx: bool, batch_size: u64) -> Self {
        Self {
            inner,
            use_concurrent_tx,
            batch_size: batch_size.clamp(1, (1u64 << 19) - 1),
            slots: Arc::new([DomainSlot::new(), DomainSlot::new(), DomainSlot::new(), DomainSlot::new()]),
        }
    }

    /// Lock-free ~5ns fast path returning an ID immediately when the in-memory chunk is non-empty.
    pub fn try_pop_fast(&self, domain: EntityDomainTag) -> Option<ItemUid> {
        self.slots[domain.slot_index()].try_pop().map(|seq| ItemUid::compose(domain, seq))
    }

    /// Primary async allocator: lock-free CAS fast path; atomically pre-allocates `batch_size` (1000) in Turso.
    pub async fn next(&self, domain: EntityDomainTag) -> Result<ItemUid, DbError> {
        if let Some(uid) = self.try_pop_fast(domain) {
            return Ok(uid);
        }
        let slot = &self.slots[domain.slot_index()];
        let _guard = slot.refill_mu.lock().await;
        if let Some(seq) = slot.try_pop() {
            return Ok(ItemUid::compose(domain, seq));
        }
        let start_seq = self.reserve_batch_async(domain, self.batch_size).await?;
        slot.store_batch(start_seq + 1, self.batch_size.saturating_sub(1));
        Ok(ItemUid::compose(domain, start_seq))
    }

    /// Synchronous allocator for outside-transaction service entry points (`equip_forge`, `economy`).
    pub fn next_sync(&self, domain: EntityDomainTag) -> Result<ItemUid, DbError> {
        if let Some(uid) = self.try_pop_fast(domain) {
            return Ok(uid);
        }
        let alloc = self.clone();
        run_on_turso(async move { alloc.next(domain).await })
    }

    /// Deadlock-free & ACID-rollback-safe allocation inside an already-open [`TursoTx`].
    pub fn next_in_tx(&self, tx: &TursoTx<'_>, domain: EntityDomainTag) -> Result<ItemUid, DbError> {
        if let Some(uid) = self.try_pop_fast(domain) {
            return Ok(uid);
        }
        let tag = domain.as_u8() as i64;
        tx.execute("INSERT OR IGNORE INTO global_id_sequences (domain_tag, next_seq) VALUES (?1, 1)", params![tag])?;
        tx.execute("UPDATE global_id_sequences SET next_seq = next_seq + 1 WHERE domain_tag = ?1", params![tag])?;
        let end_seq: i64 = tx.query_row(
            "SELECT next_seq FROM global_id_sequences WHERE domain_tag = ?1",
            params![tag],
            |r| r.get(0),
        )?;
        Ok(ItemUid::compose(domain, (end_seq as u64).saturating_sub(1).max(1)))
    }

    async fn reserve_batch_async(&self, domain: EntityDomainTag, count: u64) -> Result<u64, DbError> {
        let conn = self.inner.connect()?;
        conn.busy_timeout(Duration::from_secs(5))?;
        let begin_sql = if self.use_concurrent_tx { "BEGIN CONCURRENT" } else { "BEGIN IMMEDIATE" };
        let (tag, step) = (domain.as_u8() as i64, count as i64);

        for attempt in 0..=MAX_REFILL_RETRIES {
            let backoff = Duration::from_millis(((attempt + 1) as u64).min(16) * 2);
            if let Err(e) = conn.execute(begin_sql, ()).await {
                if is_retryable_turso_error(&e) && attempt < MAX_REFILL_RETRIES {
                    tokio::time::sleep(backoff).await;
                    continue;
                }
                return Err(DbError::Turso(e));
            }
            let step_res = advance_sequence_in_conn(&conn, tag, step, count).await;
            match step_res {
                Ok(start_seq) => match conn.execute("COMMIT", ()).await {
                    Ok(_) => return Ok(start_seq),
                    Err(e) if is_retryable_turso_error(&e) && attempt < MAX_REFILL_RETRIES => {
                        let _ = conn.execute("ROLLBACK", ()).await;
                        tokio::time::sleep(backoff).await;
                    }
                    Err(e) => {
                        let _ = conn.execute("ROLLBACK", ()).await;
                        return Err(DbError::Turso(e));
                    }
                },
                Err(err) if err.is_retryable() && attempt < MAX_REFILL_RETRIES => {
                    let _ = conn.execute("ROLLBACK", ()).await;
                    tokio::time::sleep(backoff).await;
                }
                Err(err) => {
                    let _ = conn.execute("ROLLBACK", ()).await;
                    return Err(err);
                }
            }
        }
        Err(DbError::rejected(GameErrorCode::InternalError, "uid allocator batch refill exceeded max retries"))
    }
}

async fn advance_sequence_in_conn(
    conn: &turso::Connection,
    tag: i64,
    step: i64,
    count: u64,
) -> Result<u64, DbError> {
    conn.execute(
        "INSERT OR IGNORE INTO global_id_sequences (domain_tag, next_seq) VALUES (?1, 1)",
        vec![TursoValue::Integer(tag)],
    )
    .await?;
    conn.execute(
        "UPDATE global_id_sequences SET next_seq = next_seq + ?1 WHERE domain_tag = ?2",
        vec![TursoValue::Integer(step), TursoValue::Integer(tag)],
    )
    .await?;
    let mut rows = conn
        .query("SELECT next_seq FROM global_id_sequences WHERE domain_tag = ?1", vec![TursoValue::Integer(tag)])
        .await?;
    let Some(row) = rows.next().await? else {
        return Err(DbError::rejected(GameErrorCode::InternalError, "global_id_sequences row missing"));
    };
    match row.get_value(0)? {
        TursoValue::Integer(v) => Ok((v as u64).saturating_sub(count)),
        other => Err(DbError::rejected(GameErrorCode::InternalError, format!("unexpected next_seq: {other:?}"))),
    }
}

/// Idempotently create `global_id_sequences` and advance every domain's high-watermark above
/// existing persisted maxima in `items_equipment` / `character_artifacts` / `character_pets`.
pub fn ensure_uid_sequences_and_seed(conn: &TursoConn) -> Result<(), DbError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS global_id_sequences (
            domain_tag INTEGER PRIMARY KEY,
            next_seq INTEGER NOT NULL CHECK(next_seq >= 1)
        );",
    )?;
    let scans: &[(EntityDomainTag, Option<(&str, &str)>)] = &[
        (EntityDomainTag::Equipment, Some(("items_equipment", "item_id"))),
        (EntityDomainTag::Artifact, Some(("character_artifacts", "item_id"))),
        (EntityDomainTag::Pet, Some(("character_pets", "pet_id"))),
        (EntityDomainTag::UniqueMisc, None),
    ];
    for &(domain, source) in scans {
        let mut hwm: u64 = 1;
        if let Some((table, col)) = source {
            let max_id: i64 = conn.query_row(&format!("SELECT COALESCE(MAX({col}), 0) FROM {table}"), (), |r| r.get(0))?;
            if max_id > 0 && ItemUid::domain(max_id as u64) == Some(domain) {
                hwm = ItemUid::seq(max_id as u64).saturating_add(1).max(1);
            }
        }
        conn.execute(
            "INSERT INTO global_id_sequences (domain_tag, next_seq) VALUES (?1, ?2)
             ON CONFLICT(domain_tag) DO UPDATE SET next_seq = MAX(next_seq, excluded.next_seq)",
            params![domain.as_u8() as i64, hwm as i64],
        )?;
    }
    Ok(())
}
