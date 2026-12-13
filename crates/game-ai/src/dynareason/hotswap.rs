//! Lock-free-read RCU `DynamicKbSlot` and disk `.dkw`/`.dkwp` hot-reload watcher.

use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::SystemTime;

use crate::dynareason::codec::DKWP_MAGIC;
use crate::dynareason::hash::sha256_hex;
use crate::dynareason::weights::{apply_dkwp_patch_bytes, load_and_verify_dkw_bytes, KbWeights};

const MAX_ROLLBACK_HISTORY: usize = 16;

/// Outcome returned by a hot-swap or file-watch reload attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotSwapResult {
    Unchanged,
    Swapped { kb_version: String, kb_sha256: String },
    RejectedAndKeptActive { reason: String, active_kb_version: String },
}

/// Lock-free-read RCU slot holding the active `Arc<KbWeights>` across 1,000+ concurrent agents
/// with bounded `O(1)` rollback ring (zero unbounded snapshot retention).
pub struct DynamicKbSlot {
    active: RwLock<Arc<KbWeights>>,
    history: Mutex<VecDeque<Arc<KbWeights>>>,
    core_sha256: String,
    swap_count: AtomicU64,
    rollback_count: AtomicU64,
    rejected_count: AtomicU64,
}

impl DynamicKbSlot {
    pub fn new(initial: Arc<KbWeights>, core_sha256: String) -> Self {
        Self {
            active: RwLock::new(initial),
            history: Mutex::new(VecDeque::with_capacity(MAX_ROLLBACK_HISTORY)),
            core_sha256,
            swap_count: AtomicU64::new(0),
            rollback_count: AtomicU64::new(0),
            rejected_count: AtomicU64::new(0),
        }
    }

    #[inline]
    pub fn load(&self) -> Arc<KbWeights> {
        Arc::clone(&self.active.read().expect("DynamicKbSlot read lock"))
    }

    fn push_history(&self, prev: Arc<KbWeights>) {
        let mut hist = self.history.lock().expect("DynamicKbSlot history lock");
        if hist.len() >= MAX_ROLLBACK_HISTORY {
            hist.pop_front();
        }
        hist.push_back(prev);
    }

    pub fn swap_dkw_bytes(&self, raw: &[u8]) -> Result<Arc<KbWeights>, String> {
        match load_and_verify_dkw_bytes(raw, Some(&self.core_sha256)) {
            Ok(next) => {
                let mut guard = self.active.write().expect("DynamicKbSlot write lock");
                let prev = Arc::clone(&*guard);
                *guard = Arc::clone(&next);
                drop(guard);
                self.push_history(prev);
                self.swap_count.fetch_add(1, Ordering::Relaxed);
                Ok(next)
            }
            Err(e) => {
                self.rejected_count.fetch_add(1, Ordering::Relaxed);
                Err(e)
            }
        }
    }

    pub fn apply_dkwp_bytes(&self, raw: &[u8]) -> Result<Arc<KbWeights>, String> {
        let base = self.load();
        match apply_dkwp_patch_bytes(&base, raw, Some(&self.core_sha256)) {
            Ok(mut next) => {
                // Keep snapshot memory bounded by relying on DynamicKbSlot's ring instead of chained parents.
                if let Some(m) = Arc::get_mut(&mut next) {
                    m.rollback_parent = None;
                }
                let mut guard = self.active.write().expect("DynamicKbSlot write lock");
                if guard.header.kb_sha256 != base.header.kb_sha256 {
                    self.rejected_count.fetch_add(1, Ordering::Relaxed);
                    return Err("concurrent KB swap occurred during .dkwp patch verification".into());
                }
                let prev = Arc::clone(&*guard);
                *guard = Arc::clone(&next);
                drop(guard);
                self.push_history(prev);
                self.swap_count.fetch_add(1, Ordering::Relaxed);
                Ok(next)
            }
            Err(e) => {
                self.rejected_count.fetch_add(1, Ordering::Relaxed);
                Err(e)
            }
        }
    }

    /// O(1) atomic rollback to the immediate previous verified KB snapshot.
    pub fn rollback(&self) -> Result<Arc<KbWeights>, String> {
        let parent = self
            .history
            .lock()
            .expect("DynamicKbSlot history lock")
            .pop_back()
            .ok_or_else(|| "no rollback parent available".to_string())?;
        let mut guard = self.active.write().expect("DynamicKbSlot write lock");
        *guard = Arc::clone(&parent);
        self.swap_count.fetch_add(1, Ordering::Relaxed);
        self.rollback_count.fetch_add(1, Ordering::Relaxed);
        Ok(parent)
    }

    pub fn swap_count(&self) -> u64 { self.swap_count.load(Ordering::Relaxed) }
    pub fn rollback_count(&self) -> u64 { self.rollback_count.load(Ordering::Relaxed) }
    pub fn rejected_count(&self) -> u64 { self.rejected_count.load(Ordering::Relaxed) }
}

/// Lightweight mtime + length + SHA-256 watcher for zero-downtime disk `.dkw`/`.dkwp` hot-reload.
pub struct FileKbWatcher {
    path: PathBuf,
    state: Mutex<(Option<SystemTime>, u64, String)>,
}

impl FileKbWatcher {
    pub fn new(path: PathBuf) -> Self {
        let meta = fs::metadata(&path).ok();
        let mt = meta.as_ref().and_then(|m| m.modified().ok());
        let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let init_sha = fs::read(&path).map(|b| sha256_hex(&b)).unwrap_or_default();
        Self { path, state: Mutex::new((mt, len, init_sha)) }
    }

    /// Check disk file; if changed, verify & atomically swap into `slot` (auto-rejecting corrupt/mismatched files).
    pub fn poll_and_swap(&self, slot: &DynamicKbSlot) -> HotSwapResult {
        let Ok(meta) = fs::metadata(&self.path) else {
            return HotSwapResult::Unchanged;
        };
        let mt = meta.modified().ok();
        let len = meta.len();
        let mut st = self.state.lock().expect("FileKbWatcher lock");
        if st.0 == mt && st.1 == len {
            return HotSwapResult::Unchanged;
        }
        let Ok(raw) = fs::read(&self.path) else {
            return HotSwapResult::Unchanged;
        };
        let file_sha = sha256_hex(&raw);
        if file_sha == st.2 {
            st.0 = mt;
            st.1 = len;
            return HotSwapResult::Unchanged;
        }
        st.0 = mt;
        st.1 = len;
        st.2 = file_sha;
        let res = if raw.len() >= 8 && &raw[0..8] == DKWP_MAGIC {
            slot.apply_dkwp_bytes(&raw)
        } else {
            slot.swap_dkw_bytes(&raw)
        };
        match res {
            Ok(kb) => HotSwapResult::Swapped {
                kb_version: kb.header.kb_version.clone(),
                kb_sha256: kb.header.kb_sha256.clone(),
            },
            Err(reason) => HotSwapResult::RejectedAndKeptActive {
                reason,
                active_kb_version: slot.load().header.kb_version.clone(),
            },
        }
    }
}
