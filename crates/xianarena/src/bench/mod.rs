//! High-throughput parallel 10v10 benchmark & determinism harness (`bench`).
//!
//! Measures multi-core `battles/min`, `turns/sec`, p50/p95/p99 per-turn latency,
//! and `BattleEngine::clone()` throughput (crucial for Initiative 04 SM-MCTS),
//! while optionally running a strict fast-vs-full determinism gate.

use std::time::Instant;

use game_core::BattleEngine;
use game_data::GameData;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::arena::{
    build_match_init, run_headless_10v10_match, run_single_10v10_match, ArenaError,
    ArenaMatchConfig,
};
use crate::loadout::{GearTierPreset, TeamCompPreset};

#[derive(Debug, Error)]
pub enum BenchError {
    #[error("thread pool creation failed: {0}")]
    ThreadPool(String),
    #[error("arena execution error: {0}")]
    Arena(#[from] ArenaError),
    #[error("determinism check failed on battle {battle_id}: {reason}")]
    DeterminismMismatch { battle_id: u64, reason: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchConfig {
    pub battles: usize,
    pub threads: usize,
    pub max_turns: u16,
    pub tier: GearTierPreset,
    pub seed: u64,
    pub headless: bool,
    pub clone_samples: usize,
    pub determinism_checks: usize,
}

impl Default for BenchConfig {
    fn default() -> Self {
        Self {
            battles: 512,
            threads: std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4),
            max_turns: 28,
            tier: GearTierPreset::SafeLv6,
            seed: 2026_4004,
            headless: false,
            clone_samples: 2000,
            determinism_checks: 4,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchReport {
    pub battles: usize,
    pub threads: usize,
    pub headless: bool,
    pub tier: String,
    pub elapsed_ms: f64,
    pub battles_per_sec: f64,
    pub battles_per_min: f64,
    pub total_turns: u64,
    pub turns_per_sec: f64,
    pub avg_turns_per_battle: f64,
    pub turn_latency_us_p50: f64,
    pub turn_latency_us_p95: f64,
    pub turn_latency_us_p99: f64,
    pub engine_clones_per_sec: f64,
    pub engine_clone_us: f64,
    pub determinism_checks_passed: usize,
    pub target_10k_per_min_pass: bool,
}

pub fn build_bench_configs(cfg: &BenchConfig) -> Vec<ArenaMatchConfig> {
    let comps = [
        TeamCompPreset::FlexLingxu,
        TeamCompPreset::FlexTianjian,
        TeamCompPreset::FlexXuanlei,
        TeamCompPreset::FlexJishi,
    ];
    let mut configs = Vec::with_capacity(cfg.battles);
    for i in 0..cfg.battles {
        let comp_a = comps[(i / 4) % 4];
        let comp_b = comps[i % 4];
        let mut m = ArenaMatchConfig::guild_war(
            i as u64 + 1,
            cfg.seed.wrapping_add(i as u64 * 7919),
            comp_a.build_team_specs(cfg.tier),
            comp_b.build_team_specs(cfg.tier),
        );
        m.max_turns = cfg.max_turns;
        configs.push(m);
    }
    configs
}

fn percentile_us(sorted_nanos: &[u64], pct: f64) -> f64 {
    if sorted_nanos.is_empty() {
        return 0.0;
    }
    let idx = (((sorted_nanos.len() - 1) as f64) * pct).round() as usize;
    let us = sorted_nanos[idx.min(sorted_nanos.len() - 1)] as f64 / 1000.0;
    (us * 100.0).round() / 100.0
}

/// Run a parallel 10v10 throughput benchmark + `BattleEngine::clone()` microbench +
/// optional fast-vs-full replay determinism gate.
pub fn run_throughput_bench(data: &GameData, cfg: &BenchConfig) -> Result<BenchReport, BenchError> {
    let threads = cfg.threads.max(1);
    let configs = build_bench_configs(cfg);

    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .map_err(|e| BenchError::ThreadPool(e.to_string()))?;

    let start = Instant::now();
    let (total_turns, mut all_turn_nanos): (u64, Vec<u64>) = pool.install(|| {
        if cfg.headless {
            let res: Result<Vec<(u16, Vec<u64>)>, ArenaError> = configs
                .par_iter()
                .map(|m| {
                    let (out, nanos) = run_headless_10v10_match(data, m)?;
                    Ok((out.turns, nanos))
                })
                .collect();
            res.map(|items| {
                let mut turns = 0u64;
                let mut nanos = Vec::new();
                for (t, ns) in items {
                    turns += t as u64;
                    nanos.extend(ns);
                }
                (turns, nanos)
            })
        } else {
            let res: Result<Vec<(u16, u64)>, ArenaError> = configs
                .par_iter()
                .map(|m| {
                    let t0 = Instant::now();
                    let out = run_single_10v10_match(data, m)?;
                    let per_turn = t0.elapsed().as_nanos() as u64 / out.telemetry.turns.max(1) as u64;
                    Ok((out.telemetry.turns, per_turn))
                })
                .collect();
            res.map(|items| {
                let mut turns = 0u64;
                let mut nanos = Vec::with_capacity(items.len());
                for (t, per_t) in items {
                    turns += t as u64;
                    nanos.push(per_t);
                }
                (turns, nanos)
            })
        }
    })?;
    let elapsed = start.elapsed();
    let elapsed_secs = elapsed.as_secs_f64().max(1e-6);
    let elapsed_ms = (elapsed_secs * 1000.0 * 100.0).round() / 100.0;

    all_turn_nanos.sort_unstable();
    let p50 = percentile_us(&all_turn_nanos, 0.50);
    let p95 = percentile_us(&all_turn_nanos, 0.95);
    let p99 = percentile_us(&all_turn_nanos, 0.99);

    // Measure `BattleEngine::clone()` throughput on a live 20-unit 10v10 engine
    let clone_samples = cfg.clone_samples.max(1);
    let (clone_init, _, _) = build_match_init(data, &configs[0])?;
    let sample_engine = BattleEngine::new(clone_init, data).map_err(ArenaError::from)?;
    let c_start = Instant::now();
    let mut checksum = 0usize;
    for _ in 0..clone_samples {
        let cloned = sample_engine.clone();
        checksum = checksum.wrapping_add(cloned.turn() as usize);
    }
    std::hint::black_box(checksum);
    let clone_secs = c_start.elapsed().as_secs_f64().max(1e-9);
    let clones_per_sec = ((clone_samples as f64 / clone_secs) * 100.0).round() / 100.0;
    let clone_us = ((clone_secs * 1_000_000.0 / clone_samples as f64) * 100.0).round() / 100.0;

    // Determinism gate: verify headless vs full-recorded+SHA256-verified replay produce identical outcome
    let checks = cfg.determinism_checks.min(configs.len());
    for m in configs.iter().take(checks) {
        let mut full_cfg = m.clone();
        full_cfg.record_replay = true;
        full_cfg.verify_replay = true;
        let full = run_single_10v10_match(data, &full_cfg)?;
        let (headless, _) = run_headless_10v10_match(data, m)?;
        if full.telemetry.turns != headless.turns || full.telemetry.winner != headless.winner {
            return Err(BenchError::DeterminismMismatch {
                battle_id: m.battle_id,
                reason: format!(
                    "full=({:?}, t={}) vs headless=({:?}, t={})",
                    full.telemetry.winner, full.telemetry.turns, headless.winner, headless.turns
                ),
            });
        }
        if full.verified_summary.is_none() {
            return Err(BenchError::DeterminismMismatch {
                battle_id: m.battle_id,
                reason: "replay_and_verify returned None".into(),
            });
        }
    }

    let battles_per_sec = ((cfg.battles as f64 / elapsed_secs) * 100.0).round() / 100.0;
    let battles_per_min = ((battles_per_sec * 60.0) * 100.0).round() / 100.0;
    let turns_per_sec = ((total_turns as f64 / elapsed_secs) * 100.0).round() / 100.0;
    let avg_turns = ((total_turns as f64 / cfg.battles.max(1) as f64) * 100.0).round() / 100.0;

    Ok(BenchReport {
        battles: cfg.battles,
        threads,
        headless: cfg.headless,
        tier: cfg.tier.label().to_string(),
        elapsed_ms,
        battles_per_sec,
        battles_per_min,
        total_turns,
        turns_per_sec,
        avg_turns_per_battle: avg_turns,
        turn_latency_us_p50: p50,
        turn_latency_us_p95: p95,
        turn_latency_us_p99: p99,
        engine_clones_per_sec: clones_per_sec,
        engine_clone_us: clone_us,
        determinism_checks_passed: checks,
        target_10k_per_min_pass: battles_per_min >= 10_000.0,
    })
}
