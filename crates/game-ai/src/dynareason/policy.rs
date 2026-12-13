//! Production `DynaReasonPolicy` implementing `game_ai::BattlePolicy` with:
//! - Shared `Arc<DynaReasonEngine>` across 1,000+ concurrent agents;
//! - Per-episode Tier-2 Fog-of-War `EpisodeFastWeights` (auto-reset across battles);
//! - Optional live `.dkw`/`.dkwp` disk file hot-reload watcher;
//! - Strict `DecisionBudget::max_duration_ms` timeout circuit breaker + authoritative legality
//!   mask sanitizer + calibrated `UtilityBattlePolicy` fallback (0 illegal commands guaranteed).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use shared_proto::{BattleEvent, BattleSide, TurnCommand};

use crate::budget::CombatProfile;
use crate::class_ai::StrategyConfig;
use crate::dynareason::forward::{DynaReasonEngine, EpisodeFastWeights};
use crate::dynareason::view_bridge::{extract_partial_view_turn, update_fast_weights_from_events};
use crate::dynareason::hotswap::HotSwapResult;
use crate::policy::{
    ActionProb, BattlePolicy, PartialBattleView, PolicyFailure, TeamPolicyOutput,
    UnitPolicyDecision, UtilityBattlePolicy,
};

#[derive(Debug, Clone)]
pub struct DynaReasonPolicyConfig {
    pub policy_id: String,
    /// Looped reasoning depth `T` (default `2` for `< 10ms` realtime NPC/1,000-agent server budget).
    pub num_steps: usize,
    /// Enable PonderNet/ACT early-exit when `num_steps > min_steps`.
    pub early_exit: bool,
    /// Enable automatic polling of `DynaReasonEngine::watcher` before each turn.
    pub auto_hot_reload: bool,
    /// Optional explicit safety budget override; if `None`, respects `view.budget.max_duration_ms`.
    pub max_duration_ms_override: Option<u64>,
    /// Fallback utility profile when timeout circuit breaker triggers.
    pub fallback_profile: CombatProfile,
}

impl Default for DynaReasonPolicyConfig {
    fn default() -> Self {
        Self {
            policy_id: "dynareason-policy".to_string(),
            num_steps: 2,
            early_exit: true,
            auto_hot_reload: true,
            max_duration_ms_override: None,
            fallback_profile: CombatProfile::Balanced,
        }
    }
}

/// Thread-safe telemetry counters shared across an `Arc<DynaReasonTelemetry>`.
#[derive(Default)]
pub struct DynaReasonTelemetry {
    pub turns_decided: AtomicU64,
    pub fallback_count: AtomicU64,
    pub illegal_repairs: AtomicU64,
    latencies_us: Mutex<Vec<u64>>,
}

#[derive(Debug, Clone)]
pub struct DynaReasonMetrics {
    pub turns_decided: u64,
    pub fallback_count: u64,
    pub illegal_repairs: u64,
    pub hotswap_count: u64,
    pub rollback_count: u64,
    pub rejected_packages: u64,
    pub active_kb_version: String,
    pub active_kb_sha256: String,
    pub p50_us: u64,
    pub p95_us: u64,
    pub p99_us: u64,
    pub max_us: u64,
}

impl DynaReasonTelemetry {
    pub fn record_turn(&self, elapsed_us: u64, fallback: bool, illegal_repairs: usize) {
        self.turns_decided.fetch_add(1, Ordering::Relaxed);
        if fallback {
            self.fallback_count.fetch_add(1, Ordering::Relaxed);
        }
        if illegal_repairs > 0 {
            self.illegal_repairs.fetch_add(illegal_repairs as u64, Ordering::Relaxed);
        }
        if let Ok(mut v) = self.latencies_us.lock() {
            v.push(elapsed_us);
        }
    }

    pub fn snapshot(&self, engine: &DynaReasonEngine) -> DynaReasonMetrics {
        let kb = engine.kb_slot.load();
        let mut lats = self.latencies_us.lock().map(|v| v.clone()).unwrap_or_default();
        lats.sort_unstable();
        let pct = |p: f64| -> u64 {
            if lats.is_empty() {
                return 0;
            }
            let idx = ((lats.len() as f64 * p).ceil() as usize).saturating_sub(1).min(lats.len() - 1);
            lats[idx]
        };
        DynaReasonMetrics {
            turns_decided: self.turns_decided.load(Ordering::Relaxed),
            fallback_count: self.fallback_count.load(Ordering::Relaxed),
            illegal_repairs: self.illegal_repairs.load(Ordering::Relaxed),
            hotswap_count: engine.kb_slot.swap_count(),
            rollback_count: engine.kb_slot.rollback_count(),
            rejected_packages: engine.kb_slot.rejected_count(),
            active_kb_version: kb.header.kb_version.clone(),
            active_kb_sha256: kb.header.kb_sha256.clone(),
            p50_us: pct(0.50),
            p95_us: pct(0.95),
            p99_us: pct(0.99),
            max_us: *lats.last().unwrap_or(&0),
        }
    }
}

/// Feature-gated `BattlePolicy` backed by frozen `DynaReasonEngine` + lock-free RCU `.dkw` weights.
pub struct DynaReasonPolicy {
    engine: Arc<DynaReasonEngine>,
    cfg: DynaReasonPolicyConfig,
    telemetry: Arc<DynaReasonTelemetry>,
    fallback: UtilityBattlePolicy,
    fast_weights: EpisodeFastWeights,
    last_turn: u16,
    episode_seq: u64,
    last_hotswap: HotSwapResult,
}

impl DynaReasonPolicy {
    pub fn new(engine: Arc<DynaReasonEngine>, cfg: DynaReasonPolicyConfig) -> Self {
        Self::with_shared_telemetry(engine, cfg, Arc::new(DynaReasonTelemetry::default()))
    }

    pub fn with_shared_telemetry(
        engine: Arc<DynaReasonEngine>,
        cfg: DynaReasonPolicyConfig,
        telemetry: Arc<DynaReasonTelemetry>,
    ) -> Self {
        let bb = &engine.cfg().bb;
        let fw = EpisodeFastWeights::new(1, bb.fw_heads, bb.fw_dk, bb.fw_dv);
        let fallback = UtilityBattlePolicy::new(
            format!("{}-fallback", cfg.policy_id),
            StrategyConfig::calibrated(cfg.fallback_profile),
        );
        Self {
            engine,
            cfg,
            telemetry,
            fallback,
            fast_weights: fw,
            last_turn: 0,
            episode_seq: 1,
            last_hotswap: HotSwapResult::Unchanged,
        }
    }

    pub fn engine(&self) -> &Arc<DynaReasonEngine> {
        &self.engine
    }

    pub fn fast_weights(&self) -> &EpisodeFastWeights {
        &self.fast_weights
    }

    pub fn last_hotswap_result(&self) -> &HotSwapResult {
        &self.last_hotswap
    }

    pub fn metrics(&self) -> DynaReasonMetrics {
        self.telemetry.snapshot(&self.engine)
    }

    fn run_fallible(&mut self, view: &PartialBattleView<'_>) -> Result<TeamPolicyOutput, PolicyFailure> {
        let budget_ms = self
            .cfg
            .max_duration_ms_override
            .unwrap_or(view.budget.max_duration_ms);

        // Reset Tier-2 episode memory cleanly whenever a new battle starts (turn stepped backwards).
        if view.turn < self.last_turn {
            self.episode_seq += 1;
            self.fast_weights = self.fast_weights.reset(self.episode_seq);
        }
        self.last_turn = view.turn;

        // Check disk hot-reload before starting the per-turn inference budget timer.
        if self.cfg.auto_hot_reload {
            self.last_hotswap = self.engine.poll_hot_reload();
        }
        let started = Instant::now();
        if budget_ms == 0 {
            return Err(PolicyFailure::Timeout { elapsed_ms: 0, budget_ms: 0 });
        }

        let kb = self.engine.kb_slot.load();
        let extracted = extract_partial_view_turn(view, &kb);
        let fw_ref = (self.fast_weights.events_written > 0).then_some(&self.fast_weights);
        let out = self
            .engine
            .forward_turn(
                &kb,
                &extracted.inputs,
                self.cfg.num_steps.max(1),
                self.cfg.early_exit,
                fw_ref,
            )
            .map_err(PolicyFailure::BackendUnavailable)?;

        let elapsed_us = started.elapsed().as_micros() as u64;
        if budget_ms > 0 && elapsed_us > budget_ms.saturating_mul(1000) {
            return Err(PolicyFailure::Timeout {
                elapsed_ms: elapsed_us / 1000,
                budget_ms,
            });
        }

        let mut decisions = Vec::with_capacity(extracted.actors.len());
        let mut illegal_repairs = 0usize;

        for (u_idx, &actor) in extracted.actors.iter().enumerate() {
            let cmds = &extracted.unit_commands[u_idx];
            let logits = &out.unit_logits[u_idx];
            let probs = &out.unit_probs[u_idx];

            // Pick highest-logit finite legal action; sanitize against authoritative BattleEngine.
            let mut best_idx = None;
            let mut best_logit = f32::NEG_INFINITY;
            for (i, &lg) in logits.iter().enumerate() {
                if lg.is_finite() && lg > best_logit {
                    best_logit = lg;
                    best_idx = Some(i);
                }
            }
            let (chosen_cmd, chosen_score) = match best_idx.and_then(|i| cmds.get(i).map(|c| (c.clone(), logits[i]))) {
                Some((cmd, sc)) if view.is_command_legal(actor, &cmd) => (cmd, sc),
                _ => {
                    illegal_repairs += 1;
                    let safe = cmds
                        .iter()
                        .find(|c| view.is_command_legal(actor, c))
                        .cloned()
                        .unwrap_or(TurnCommand::Defend);
                    (safe, 0.0)
                }
            };

            let action_probs: Vec<ActionProb> = cmds
                .iter()
                .zip(probs.iter())
                .map(|(cmd, &p)| ActionProb {
                    command: cmd.clone(),
                    probability: if p.is_finite() { p } else { 0.0 },
                    q_value: None,
                })
                .collect();

            decisions.push(UnitPolicyDecision {
                actor,
                command: chosen_cmd,
                score: chosen_score,
                reason: format!("dynareason(kb={},T={})", kb.header.kb_version, out.steps_executed),
                action_probs,
            });
        }

        let value_prob = ((out.value + 1.0) * 0.5).clamp(0.0, 1.0);
        Ok(TeamPolicyOutput {
            policy_id: self.cfg.policy_id.clone(),
            decisions,
            value_estimate: Some(value_prob),
            elapsed_us,
            fallback_triggered: false,
            illegal_repairs,
        })
    }
}

impl BattlePolicy for DynaReasonPolicy {
    fn policy_id(&self) -> &str {
        &self.cfg.policy_id
    }

    fn observe_turn(&mut self, side: BattleSide, turn: u16, events: &[BattleEvent]) {
        self.fast_weights = update_fast_weights_from_events(&self.fast_weights, side, turn, events);
    }

    fn try_decide_team_turn(
        &mut self,
        view: &PartialBattleView<'_>,
    ) -> Result<TeamPolicyOutput, PolicyFailure> {
        self.run_fallible(view)
    }

    fn decide_team_turn(&mut self, view: &PartialBattleView<'_>) -> TeamPolicyOutput {
        let started = Instant::now();
        match self.run_fallible(view) {
            Ok(out) => {
                self.telemetry.record_turn(out.elapsed_us, false, out.illegal_repairs);
                out
            }
            Err(_) => {
                let mut fb = self.fallback.decide_team_turn(view);
                fb.policy_id = self.cfg.policy_id.clone();
                fb.fallback_triggered = true;
                fb.elapsed_us = started.elapsed().as_micros() as u64;
                self.telemetry.record_turn(fb.elapsed_us, true, fb.illegal_repairs);
                fb
            }
        }
    }
}
