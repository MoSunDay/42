//! Non-blocking bounded async AI telemetry sink for XianGuide:
//! - Caller threads ONLY execute `mpsc::Sender::try_send` (zero DB/disk blocking on gateway;
//!   queue-full safely drops & counts backpressure metrics instead of stalling gameplay).
//! - Background Tokio task drains batches into Turso (`ai_guide_trajectories`,
//!   `ai_guide_combat_pairs`) and optional rolling JSONL shard files with strict PII guardrails.
//! - Provides `encode_turn_obs_tensors_v1` binding directly to `xianarena::ml::encode_partial_obs`
//!   (`TOKENIZER_SCHEMA_VERSION = 1`: `global_ctx[16]`, `entities[20,64]`, `bench_pets[10,16]`).

use std::fs::{create_dir_all, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use game_core::BattleEngine;
use serde_json::{json, Value};
use shared_proto::BattleSide;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use xianarena::dataset::schema::{extract_partial_obs, FogOfWarTracker};
use xianarena::ml::encode_partial_obs;
use xianguide::telemetry::{
    validate_combat_tutorial_record, validate_macro_step, CombatDecisionGrade,
    CombatTutorialRecord, DataSourceKind, MacroDecisionStep, SplitBucket, TOKENIZER_SCHEMA_VERSION,
};

use crate::db::{now_unix_ms, params, Database, DbError};

/// Configuration for the bounded non-blocking telemetry pipeline.
#[derive(Debug, Clone)]
pub struct TelemetrySinkConfig {
    pub queue_capacity: usize,
    pub batch_size: usize,
    pub flush_interval_ms: u64,
    pub jsonl_dir: Option<PathBuf>,
}

impl Default for TelemetrySinkConfig {
    fn default() -> Self {
        Self {
            queue_capacity: 4_096,
            batch_size: 128,
            flush_interval_ms: 50,
            jsonl_dir: None,
        }
    }
}

/// Envelope accepted by the bounded async telemetry channel.
#[derive(Debug, Clone)]
pub enum TelemetryEnvelope {
    Macro(MacroDecisionStep),
    Combat(CombatTutorialRecord),
}

/// Lock-free atomic observability counters for backpressure & flush health.
#[derive(Debug, Default)]
pub struct TelemetrySinkMetrics {
    pub enqueued_macro: AtomicU64,
    pub enqueued_combat: AtomicU64,
    pub flushed_macro: AtomicU64,
    pub flushed_combat: AtomicU64,
    pub dropped_full: AtomicU64,
    pub rejected_invalid: AtomicU64,
}

/// Snapshot of [`TelemetrySinkMetrics`] counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TelemetryMetricsSnapshot {
    pub enqueued_macro: u64,
    pub enqueued_combat: u64,
    pub flushed_macro: u64,
    pub flushed_combat: u64,
    pub dropped_full: u64,
    pub rejected_invalid: u64,
}

impl TelemetrySinkMetrics {
    pub fn snapshot(&self) -> TelemetryMetricsSnapshot {
        TelemetryMetricsSnapshot {
            enqueued_macro: self.enqueued_macro.load(Ordering::Relaxed),
            enqueued_combat: self.enqueued_combat.load(Ordering::Relaxed),
            flushed_macro: self.flushed_macro.load(Ordering::Relaxed),
            flushed_combat: self.flushed_combat.load(Ordering::Relaxed),
            dropped_full: self.dropped_full.load(Ordering::Relaxed),
            rejected_invalid: self.rejected_invalid.load(Ordering::Relaxed),
        }
    }
}

/// Cheaply cloneable, non-blocking producer handle safe to call from any WS gateway handler.
#[derive(Clone)]
pub struct GuideTelemetryHandle {
    tx: mpsc::Sender<TelemetryEnvelope>,
    metrics: Arc<TelemetrySinkMetrics>,
}

impl GuideTelemetryHandle {
    /// Non-blocking enqueue for a validated Modality A `MacroDecisionStep`.
    pub fn try_enqueue_macro(&self, step: MacroDecisionStep) -> bool {
        if validate_macro_step(&step).is_err() {
            self.metrics.rejected_invalid.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        match self.tx.try_send(TelemetryEnvelope::Macro(step)) {
            Ok(()) => {
                self.metrics.enqueued_macro.fetch_add(1, Ordering::Relaxed);
                true
            }
            Err(_) => {
                self.metrics.dropped_full.fetch_add(1, Ordering::Relaxed);
                false
            }
        }
    }

    /// Non-blocking enqueue for a validated Modality B `CombatTutorialRecord`.
    pub fn try_enqueue_combat(&self, rec: CombatTutorialRecord) -> bool {
        if validate_combat_tutorial_record(&rec).is_err() {
            self.metrics.rejected_invalid.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        match self.tx.try_send(TelemetryEnvelope::Combat(rec)) {
            Ok(()) => {
                self.metrics.enqueued_combat.fetch_add(1, Ordering::Relaxed);
                true
            }
            Err(_) => {
                self.metrics.dropped_full.fetch_add(1, Ordering::Relaxed);
                false
            }
        }
    }

    pub fn metrics(&self) -> TelemetryMetricsSnapshot {
        self.metrics.snapshot()
    }
}

/// Owned runtime wrapper managing the background batch flusher task.
pub struct GuideTelemetrySink {
    handle: GuideTelemetryHandle,
    shutdown_tx: watch::Sender<bool>,
    worker: Option<JoinHandle<()>>,
}

impl GuideTelemetrySink {
    /// Spawn a bounded async background batch writer connected to `db` and optional JSONL directory.
    pub fn spawn(db: Database, cfg: TelemetrySinkConfig) -> Self {
        let cap = cfg.queue_capacity.max(1);
        let (tx, rx) = mpsc::channel::<TelemetryEnvelope>(cap);
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let metrics = Arc::new(TelemetrySinkMetrics::default());
        let worker_metrics = Arc::clone(&metrics);
        let worker = tokio::spawn(run_sink_worker(db, cfg, rx, shutdown_rx, worker_metrics));
        Self {
            handle: GuideTelemetryHandle { tx, metrics },
            shutdown_tx,
            worker: Some(worker),
        }
    }

    /// Construct a disconnected handle with an unpolled receiver for backpressure overflow tests.
    pub fn new_paused_for_backpressure_test(
        queue_capacity: usize,
    ) -> (GuideTelemetryHandle, mpsc::Receiver<TelemetryEnvelope>) {
        let (tx, rx) = mpsc::channel(queue_capacity.max(1));
        let metrics = Arc::new(TelemetrySinkMetrics::default());
        (GuideTelemetryHandle { tx, metrics }, rx)
    }

    pub fn handle(&self) -> GuideTelemetryHandle {
        self.handle.clone()
    }

    pub fn metrics(&self) -> TelemetryMetricsSnapshot {
        self.handle.metrics()
    }

    /// Signal background worker to drain all queued items and await final batch flush cleanly.
    pub async fn flush_and_shutdown(mut self) -> TelemetryMetricsSnapshot {
        let metrics = Arc::clone(&self.handle.metrics);
        let _ = self.shutdown_tx.send(true);
        drop(self.handle);
        if let Some(w) = self.worker.take() {
            let _ = w.await;
        }
        metrics.snapshot()
    }
}

/// Encode the live `BattleEngine` state into exact `XianArena` `TOKENIZER_SCHEMA_VERSION = 1`
/// float32 tensors (`global_ctx[16]`, `entities[20*64]`, `bench_pets[10*16]`) + `partial_obs`
/// snapshot so Python's `python/xianarena_ml/tokenizer.py` can cross-validate `< 1e-6`.
pub fn encode_turn_obs_tensors_v1(
    engine: &BattleEngine,
    observer_side: BattleSide,
    fog: &mut FogOfWarTracker,
) -> Value {
    let obs = extract_partial_obs(engine, observer_side, fog);
    let tensors = encode_partial_obs(&obs);
    json!({
        "schema_version": TOKENIZER_SCHEMA_VERSION,
        "global_ctx": tensors.global_ctx,
        "entities": tensors.entities,
        "bench_pets": tensors.bench_pets,
        "partial_obs": obs,
    })
}

async fn run_sink_worker(
    db: Database,
    cfg: TelemetrySinkConfig,
    mut rx: mpsc::Receiver<TelemetryEnvelope>,
    mut shutdown_rx: watch::Receiver<bool>,
    metrics: Arc<TelemetrySinkMetrics>,
) {
    let batch_cap = cfg.batch_size.max(1);
    let interval = Duration::from_millis(cfg.flush_interval_ms.max(5));
    let mut buf = Vec::with_capacity(batch_cap);

    loop {
        if buf.is_empty() {
            tokio::select! {
                biased;
                maybe = rx.recv() => match maybe {
                    Some(item) => buf.push(item),
                    None => break,
                },
                _ = shutdown_rx.changed() => {
                    while let Ok(item) = rx.try_recv() {
                        buf.push(item);
                    }
                    break;
                }
            }
        }
        let deadline = tokio::time::Instant::now() + interval;
        while buf.len() < batch_cap {
            match tokio::time::timeout_at(deadline, rx.recv()).await {
                Ok(Some(item)) => buf.push(item),
                Ok(None) => {
                    flush_batch(&db, cfg.jsonl_dir.as_ref(), &mut buf, &metrics);
                    return;
                }
                Err(_) => break,
            }
        }
        flush_batch(&db, cfg.jsonl_dir.as_ref(), &mut buf, &metrics);
        if *shutdown_rx.borrow() {
            while let Ok(item) = rx.try_recv() {
                buf.push(item);
            }
            break;
        }
    }
    if !buf.is_empty() {
        flush_batch(&db, cfg.jsonl_dir.as_ref(), &mut buf, &metrics);
    }
}

fn flush_batch(
    db: &Database,
    jsonl_dir: Option<&PathBuf>,
    buf: &mut Vec<TelemetryEnvelope>,
    metrics: &TelemetrySinkMetrics,
) {
    if buf.is_empty() {
        return;
    }
    let items: Vec<TelemetryEnvelope> = std::mem::take(buf);
    let mut macro_cnt = 0u64;
    let mut combat_cnt = 0u64;

    let res: Result<(), DbError> = db.with_immediate_tx(|tx| {
        for item in &items {
            match item {
                TelemetryEnvelope::Macro(m) => {
                    tx.execute(
                        "INSERT INTO ai_guide_trajectories (
                            schema_version, game_data_sha256, anon_player_id, split_bucket,
                            source_kind, guide_step_id, obs_snapshot_json, legal_actions_json,
                            chosen_action_json, decision_latency_ms, hint_opened,
                            post_obs_delta_json, shaped_reward, quality_flag, created_at
                         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 'clean', ?14)",
                        params![
                            i64::from(m.schema_version),
                            m.game_data_sha256.as_str(),
                            m.anon_player_id.as_str(),
                            split_str(m.split_bucket),
                            source_str(m.source_kind),
                            m.guide_step_id.as_str(),
                            serde_json::to_string(&m.obs_snapshot).unwrap_or_else(|_| "{}".into()),
                            serde_json::to_string(&m.legal_action_space).unwrap_or_else(|_| "[]".into()),
                            serde_json::to_string(&m.chosen_action).unwrap_or_else(|_| "{}".into()),
                            m.decision_latency_ms as i64,
                            if m.hint_opened { 1i64 } else { 0i64 },
                            serde_json::to_string(&m.post_obs_delta).unwrap_or_else(|_| "{}".into()),
                            f64::from(m.shaped_reward),
                            m.timestamp_ms
                        ],
                    )?;
                    macro_cnt += 1;
                }
                TelemetryEnvelope::Combat(c) => {
                    let dpo_str = c
                        .dpo_pair
                        .as_ref()
                        .and_then(|d| serde_json::to_string(d).ok());
                    tx.execute(
                        "INSERT INTO ai_guide_combat_pairs (
                            tokenizer_schema_version, game_data_sha256, anon_player_id, split_bucket,
                            source_kind, battle_kind, drill_id, turn, obs_tensors_json,
                            player_action_json, oracle_policy_json, oracle_value_v,
                            regret_delta_v_pct, decision_grade, dpo_pair_json, created_at
                         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                        params![
                            i64::from(c.tokenizer_schema_version),
                            c.game_data_sha256.as_str(),
                            c.anon_player_id.as_str(),
                            split_str(c.split_bucket),
                            source_str(c.source_kind),
                            c.battle_kind.as_str(),
                            c.drill_id.as_deref(),
                            i64::from(c.turn),
                            serde_json::to_string(&c.obs_tensors).unwrap_or_else(|_| "{}".into()),
                            serde_json::to_string(&c.player_action).unwrap_or_else(|_| "{}".into()),
                            serde_json::to_string(&c.oracle_policy_pi).unwrap_or_else(|_| "[]".into()),
                            f64::from(c.oracle_value_v),
                            f64::from(c.regret_delta_v_pct),
                            grade_str(c.decision_grade),
                            dpo_str,
                            now_unix_ms()
                        ],
                    )?;
                    combat_cnt += 1;
                }
            }
        }
        Ok(())
    });

    if res.is_ok() {
        metrics.flushed_macro.fetch_add(macro_cnt, Ordering::Relaxed);
        metrics.flushed_combat.fetch_add(combat_cnt, Ordering::Relaxed);
        if let Some(dir) = jsonl_dir {
            append_jsonl_shards(dir, &items);
        }
    }
}

fn append_jsonl_shards(dir: &PathBuf, items: &[TelemetryEnvelope]) {
    let _ = create_dir_all(dir);
    let macro_path = dir.join("macro_trajectories.jsonl");
    let combat_path = dir.join("combat_pairs.jsonl");
    let mut macro_file = OpenOptions::new().create(true).append(true).open(macro_path).ok();
    let mut combat_file = OpenOptions::new().create(true).append(true).open(combat_path).ok();
    for item in items {
        match item {
            TelemetryEnvelope::Macro(m) => {
                if let (Some(f), Ok(line)) = (macro_file.as_mut(), serde_json::to_string(m)) {
                    let _ = writeln!(f, "{line}");
                }
            }
            TelemetryEnvelope::Combat(c) => {
                if let (Some(f), Ok(line)) = (combat_file.as_mut(), serde_json::to_string(c)) {
                    let _ = writeln!(f, "{line}");
                }
            }
        }
    }
}

const fn split_str(s: SplitBucket) -> &'static str {
    match s {
        SplitBucket::Train => "train",
        SplitBucket::Val => "val",
        SplitBucket::Test => "test",
    }
}

const fn source_str(s: DataSourceKind) -> &'static str {
    match s {
        DataSourceKind::HumanOrganic => "human_organic",
        DataSourceKind::HumanVeteranReplay => "human_veteran_replay",
        DataSourceKind::AgentFleetPersona => "agent_fleet_persona",
        DataSourceKind::OracleSynthetic => "oracle_synthetic",
    }
}

const fn grade_str(g: CombatDecisionGrade) -> &'static str {
    match g {
        CombatDecisionGrade::Optimal => "optimal",
        CombatDecisionGrade::Good => "good",
        CombatDecisionGrade::Mistake => "mistake",
        CombatDecisionGrade::Blunder => "blunder",
    }
}
