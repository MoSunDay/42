//! Priority-ordered, concurrency-bounded, QPS/token-bucket rate-limited `WakeupScheduler`
//! preventing 1,000+ online agents from ever saturating the OpenCoder LLM gateway.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering as AtomOrd};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use shared_proto::AgentEventKind;
use tokio::sync::Semaphore;

/// Strict wakeup priority tier (`Critical > High > Normal`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum WakeupPriority {
    /// Routine daily planning / quota finished.
    Normal = 1,
    /// S-grade drop, guild rally ping, or low artifact charges.
    High = 2,
    /// Guild war countdown or live PVP convoy ambush!
    Critical = 3,
}

impl WakeupPriority {
    pub const fn from_event(kind: &AgentEventKind) -> Self {
        match kind {
            AgentEventKind::WarCountdown | AgentEventKind::Ambush => Self::Critical,
            AgentEventKind::SGradeDrop | AgentEventKind::GuildPing | AgentEventKind::ChargeLow => {
                Self::High
            }
            AgentEventKind::QuotaDone | AgentEventKind::PetRealmHourlySpawn | AgentEventKind::WorldRecruitMatch | AgentEventKind::PartyUpdated => Self::Normal,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WakeupRequest {
    pub seq: u64,
    pub agent_id: usize,
    pub priority: WakeupPriority,
    pub reason: String,
    pub prompt_tokens: usize,
}

impl Ord for WakeupRequest {
    fn cmp(&self, other: &Self) -> Ordering {
        // Higher priority first; FIFO (smaller seq) on ties!
        self.priority
            .cmp(&other.priority)
            .then_with(|| other.seq.cmp(&self.seq))
    }
}

impl PartialOrd for WakeupRequest {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SchedulerMetrics {
    pub enqueued: u64,
    pub dispatched: u64,
    pub deferred_by_qps: u64,
    pub peak_concurrent_sessions: usize,
    pub total_prompt_tokens: u64,
    pub avg_prompt_tokens: f64,
    pub critical_dispatched: u64,
    pub high_dispatched: u64,
    pub normal_dispatched: u64,
    pub configured_max_concurrency: usize,
    pub configured_qps_limit: f64,
}

struct TokenBucket {
    tokens: f64,
    capacity: f64,
    refill_per_sec: f64,
    last_refill: Instant,
}

impl TokenBucket {
    fn new(qps: f64) -> Self {
        let safe_qps = qps.max(1.0);
        // Tight burst capacity = max(1, ceil(qps * 0.25)) so sustained QPS strictly obeys ceiling
        let cap = (safe_qps * 0.25).ceil().max(1.0);
        Self {
            tokens: cap,
            capacity: cap,
            refill_per_sec: safe_qps,
            last_refill: Instant::now(),
        }
    }

    fn try_take(&mut self) -> Result<(), Duration> {
        let now = Instant::now();
        let dt = now.duration_since(self.last_refill).as_secs_f64();
        if dt > 0.0 {
            self.tokens = (self.tokens + dt * self.refill_per_sec).min(self.capacity);
            self.last_refill = now;
        }
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            Ok(())
        } else {
            let need = (1.0 - self.tokens) / self.refill_per_sec;
            Err(Duration::from_secs_f64(need.max(0.001)))
        }
    }
}

/// Global OpenCoder wakeup orchestrator shared by 1,000+ headless agents.
pub struct WakeupScheduler {
    max_concurrency: usize,
    qps_limit: f64,
    next_seq: AtomicU64,
    queue: Mutex<BinaryHeap<WakeupRequest>>,
    bucket: Mutex<TokenBucket>,
    slots: Arc<Semaphore>,
    active_sessions: AtomicUsize,
    peak_concurrent: AtomicUsize,
    enqueued: AtomicU64,
    dispatched: AtomicU64,
    deferred_by_qps: AtomicU64,
    total_prompt_tokens: AtomicU64,
    critical_dispatched: AtomicU64,
    high_dispatched: AtomicU64,
    normal_dispatched: AtomicU64,
}

impl WakeupScheduler {
    pub fn new(max_concurrency: usize, qps_limit: f64) -> Self {
        let mc = max_concurrency.max(1);
        let qps = qps_limit.max(1.0);
        Self {
            max_concurrency: mc,
            qps_limit: qps,
            next_seq: AtomicU64::new(1),
            queue: Mutex::new(BinaryHeap::new()),
            bucket: Mutex::new(TokenBucket::new(qps)),
            slots: Arc::new(Semaphore::new(mc)),
            active_sessions: AtomicUsize::new(0),
            peak_concurrent: AtomicUsize::new(0),
            enqueued: AtomicU64::new(0),
            dispatched: AtomicU64::new(0),
            deferred_by_qps: AtomicU64::new(0),
            total_prompt_tokens: AtomicU64::new(0),
            critical_dispatched: AtomicU64::new(0),
            high_dispatched: AtomicU64::new(0),
            normal_dispatched: AtomicU64::new(0),
        }
    }

    /// Push a wakeup request into the priority heap (`Critical > High > Normal`).
    pub fn enqueue(
        &self,
        agent_id: usize,
        priority: WakeupPriority,
        reason: impl Into<String>,
        prompt_tokens: usize,
    ) -> u64 {
        let seq = self.next_seq.fetch_add(1, AtomOrd::Relaxed);
        let req = WakeupRequest {
            seq,
            agent_id,
            priority,
            reason: reason.into(),
            prompt_tokens,
        };
        self.queue.lock().unwrap().push(req);
        self.enqueued.fetch_add(1, AtomOrd::Relaxed);
        seq
    }

    pub fn pending_count(&self) -> usize {
        self.queue.lock().unwrap().len()
    }

    /// Pop the highest-priority wakeup request strictly AFTER acquiring a global concurrency slot
    /// and QPS token, guaranteeing 100% preemption for newly arrived `Critical` events!
    pub async fn dispatch_next<F, Fut, T>(&self, handler: F) -> Option<(WakeupRequest, T)>
    where
        F: FnOnce(WakeupRequest) -> Fut,
        Fut: std::future::Future<Output = T>,
    {
        if self.queue.lock().unwrap().is_empty() {
            return None;
        }

        // 1. Acquire bounded global OpenCoder concurrency slot FIRST
        let _permit = self.slots.acquire().await.expect("scheduler semaphore open");

        // 2. Respect strict QPS token bucket ceiling BEFORE popping from the priority heap
        loop {
            if self.queue.lock().unwrap().is_empty() {
                return None;
            }
            let wait = {
                let mut b = self.bucket.lock().unwrap();
                b.try_take()
            };
            match wait {
                Ok(()) => break,
                Err(delay) => {
                    self.deferred_by_qps.fetch_add(1, AtomOrd::Relaxed);
                    tokio::time::sleep(delay).await;
                }
            }
        }

        // 3. Pop the strictly highest-priority pending item right at dispatch instant!
        let req = {
            let mut q = self.queue.lock().unwrap();
            q.pop()?
        };

        let cur = self.active_sessions.fetch_add(1, AtomOrd::SeqCst) + 1;
        let _ = self.peak_concurrent.fetch_max(cur, AtomOrd::SeqCst);

        self.dispatched.fetch_add(1, AtomOrd::Relaxed);
        self.total_prompt_tokens
            .fetch_add(req.prompt_tokens as u64, AtomOrd::Relaxed);
        match req.priority {
            WakeupPriority::Critical => {
                self.critical_dispatched.fetch_add(1, AtomOrd::Relaxed);
            }
            WakeupPriority::High => {
                self.high_dispatched.fetch_add(1, AtomOrd::Relaxed);
            }
            WakeupPriority::Normal => {
                self.normal_dispatched.fetch_add(1, AtomOrd::Relaxed);
            }
        }

        let res = handler(req.clone()).await;
        self.active_sessions.fetch_sub(1, AtomOrd::SeqCst);
        Some((req, res))
    }

    pub fn metrics(&self) -> SchedulerMetrics {
        let disp = self.dispatched.load(AtomOrd::Relaxed);
        let toks = self.total_prompt_tokens.load(AtomOrd::Relaxed);
        SchedulerMetrics {
            enqueued: self.enqueued.load(AtomOrd::Relaxed),
            dispatched: disp,
            deferred_by_qps: self.deferred_by_qps.load(AtomOrd::Relaxed),
            peak_concurrent_sessions: self.peak_concurrent.load(AtomOrd::SeqCst),
            total_prompt_tokens: toks,
            avg_prompt_tokens: if disp > 0 {
                toks as f64 / disp as f64
            } else {
                0.0
            },
            critical_dispatched: self.critical_dispatched.load(AtomOrd::Relaxed),
            high_dispatched: self.high_dispatched.load(AtomOrd::Relaxed),
            normal_dispatched: self.normal_dispatched.load(AtomOrd::Relaxed),
            configured_max_concurrency: self.max_concurrency,
            configured_qps_limit: self.qps_limit,
        }
    }
}
