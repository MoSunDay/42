//! Thread-safe TTL action idempotency deduplication store preventing double-charge on retries.

use std::collections::HashMap;
use std::sync::Mutex;

use shared_proto::{GameErrorCode, IdempotencyKey};

const IDEMPOTENCY_TTL_MS: u64 = 300_000;
const MAX_IDEMPOTENCY_ENTRIES: usize = 32_768;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdemStatus {
    InFlight,
    Completed,
}

#[derive(Debug, Clone, Copy)]
struct IdemEntry {
    created_ms: u64,
    status: IdemStatus,
}

/// In-memory bounded TTL idempotency registry keyed by `(account_id, 16-byte IdempotencyKey)`.
#[derive(Default)]
pub struct IdempotencyStore {
    inner: Mutex<HashMap<(u64, [u8; 16]), IdemEntry>>,
}

impl IdempotencyStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn begin(
        &self,
        account_id: u64,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<(), GameErrorCode> {
        let mut map = self.inner.lock().unwrap();
        if map.len() >= MAX_IDEMPOTENCY_ENTRIES {
            map.retain(|_, v| now_ms.saturating_sub(v.created_ms) <= IDEMPOTENCY_TTL_MS);
        }
        let k = (account_id, key.0);
        if let Some(existing) = map.get(&k) {
            if now_ms.saturating_sub(existing.created_ms) <= IDEMPOTENCY_TTL_MS {
                return Err(GameErrorCode::IdempotencyConflict);
            }
        }
        map.insert(
            k,
            IdemEntry {
                created_ms: now_ms,
                status: IdemStatus::InFlight,
            },
        );
        Ok(())
    }

    pub fn finish(&self, account_id: u64, key: IdempotencyKey, now_ms: u64) {
        let mut map = self.inner.lock().unwrap();
        map.insert(
            (account_id, key.0),
            IdemEntry {
                created_ms: now_ms,
                status: IdemStatus::Completed,
            },
        );
    }

    pub fn status(&self, account_id: u64, key: IdempotencyKey) -> Option<IdemStatus> {
        self.inner
            .lock()
            .unwrap()
            .get(&(account_id, key.0))
            .map(|e| e.status)
    }

    pub fn active_count(&self) -> usize {
        self.inner.lock().unwrap().len()
    }
}
