//! Production Graduated Smart NPC Canary Rollout & Routing Switchboard (`canary.rs`).
//!
//! 100% pure Rust and `wasm32-unknown-unknown` compatible:
//! - Controls per-mode neural canary rollout across all 5 《仙盟斩道》 high-skill modes:
//!   Hexagram Sovereign (六十四卦), Star Mansion Elite (二十八宿), Nine Heavens Tower
//!   (九重问道塔 35~50 层平滑梯度), Arena Grandmaster Mirror (论道演武宗师镜像),
//!   and Guild War Hybrid Squads (帮战人机混编).
//! - Deterministic `battle_id` hash bucketing for zero-drift A/B traffic splits.
//! - Smooth difficulty modulation via temperature sampling, Top-K prior truncation, and
//!   optional lookahead so low/mid floors never suffer sudden difficulty spikes.
//! - Automatic `FallbackGuardedPolicy` legality sanitization & `<15ms` SLA circuit-breaker.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::policy::{
    BattlePolicy, DifficultyNpcPolicy, DifficultyTier, FallbackGuardedPolicy, PartialBattleView,
    TeamPolicyOutput,
};

#[cfg(feature = "neural-runtime")]
use crate::neural::{extract_live_partial_tensors, LoadedModelSlot};
#[cfg(feature = "neural-runtime")]
use std::sync::RwLock;

/// Five production gameplay modes governed by the Smart NPC canary switchboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum GameModeCanaryKind {
    /// 六十四卦高阶挑战
    HexagramSovereign,
    /// 二十八宿精英挑战
    StarMansionElite,
    /// 九重问道塔（1..=50 层；默认 35~50 层平滑启用神经灰度）
    NineHeavensTower { floor: u8 },
    /// 论道演武“宗师镜像”
    ArenaGrandmasterMirror,
    /// 帮战人机混编队伍
    GuildWarHybridSquad,
}

impl GameModeCanaryKind {
    pub fn label_zh(self) -> String {
        match self {
            Self::HexagramSovereign => "六十四卦高阶挑战".into(),
            Self::StarMansionElite => "二十八宿精英".into(),
            Self::NineHeavensTower { floor } => format!("九重问道塔·第{floor}层"),
            Self::ArenaGrandmasterMirror => "论道演武·宗师镜像".into(),
            Self::GuildWarHybridSquad => "帮战人机混编队伍".into(),
        }
    }

    pub const fn mode_code(self) -> u64 {
        match self {
            Self::HexagramSovereign => 1,
            Self::StarMansionElite => 2,
            Self::NineHeavensTower { floor } => 100 + floor as u64,
            Self::ArenaGrandmasterMirror => 3,
            Self::GuildWarHybridSquad => 4,
        }
    }
}

/// Difficulty & SLA parameters governing one canary mode / tower floor.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CanaryDifficultyParams {
    /// Percentage (`0..=100`) of battles routed to the neural combat model.
    pub canary_traffic_pct: u8,
    /// Softmax temperature (`0.0` = sharp argmax; `>0.5` = softer stochastic variety).
    pub temperature: f32,
    /// Top-K prior truncation (`1` = pure argmax; `2..=4` = bounded diversity).
    pub top_k_prior_truncate: usize,
    /// Whether lightweight 1-ply neural value verification is allowed for high-tier encounters.
    pub enable_lookahead: bool,
    /// Calibrated non-neural fallback difficulty tier when outside canary bucket or on circuit-break.
    pub fallback_tier: DifficultyTier,
    /// Strict wall-clock SLA budget (ms) before circuit-breaker triggers fallback.
    pub max_latency_ms: u64,
}

/// Serializable server-side canary switchboard configuration (`game-server` ready).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SmartNpcCanaryConfig {
    pub enabled: bool,
    pub model_version: String,
    pub global_max_latency_ms: u64,
    pub tower_min_canary_floor: u8,
    pub hexagram: CanaryDifficultyParams,
    pub star_mansion: CanaryDifficultyParams,
    pub tower_floor_35: CanaryDifficultyParams,
    pub tower_floor_50: CanaryDifficultyParams,
    pub arena_mirror: CanaryDifficultyParams,
    pub guild_war_hybrid: CanaryDifficultyParams,
}

impl Default for SmartNpcCanaryConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            model_version: "deploy_v1_int8".into(),
            global_max_latency_ms: 15,
            tower_min_canary_floor: 35,
            hexagram: CanaryDifficultyParams {
                canary_traffic_pct: 100,
                temperature: 0.35,
                top_k_prior_truncate: 2,
                enable_lookahead: true,
                fallback_tier: DifficultyTier::Grandmaster,
                max_latency_ms: 15,
            },
            star_mansion: CanaryDifficultyParams {
                canary_traffic_pct: 50,
                temperature: 0.70,
                top_k_prior_truncate: 3,
                enable_lookahead: false,
                fallback_tier: DifficultyTier::Master,
                max_latency_ms: 15,
            },
            tower_floor_35: CanaryDifficultyParams {
                canary_traffic_pct: 25,
                temperature: 1.15,
                top_k_prior_truncate: 4,
                enable_lookahead: false,
                fallback_tier: DifficultyTier::Elite,
                max_latency_ms: 12,
            },
            tower_floor_50: CanaryDifficultyParams {
                canary_traffic_pct: 100,
                temperature: 0.30,
                top_k_prior_truncate: 1,
                enable_lookahead: true,
                fallback_tier: DifficultyTier::Grandmaster,
                max_latency_ms: 15,
            },
            arena_mirror: CanaryDifficultyParams {
                canary_traffic_pct: 100,
                temperature: 0.0,
                top_k_prior_truncate: 1,
                enable_lookahead: true,
                fallback_tier: DifficultyTier::Grandmaster,
                max_latency_ms: 15,
            },
            guild_war_hybrid: CanaryDifficultyParams {
                canary_traffic_pct: 50,
                temperature: 0.55,
                top_k_prior_truncate: 2,
                enable_lookahead: false,
                fallback_tier: DifficultyTier::Master,
                max_latency_ms: 15,
            },
        }
    }
}

impl SmartNpcCanaryConfig {
    /// Resolve smooth difficulty parameters for any gameplay mode (interpolating Tower 35..=50).
    pub fn resolve_params(&self, mode: GameModeCanaryKind) -> CanaryDifficultyParams {
        if !self.enabled {
            return CanaryDifficultyParams {
                canary_traffic_pct: 0,
                temperature: 1.0,
                top_k_prior_truncate: 4,
                enable_lookahead: false,
                fallback_tier: DifficultyTier::Elite,
                max_latency_ms: self.global_max_latency_ms,
            };
        }
        match mode {
            GameModeCanaryKind::HexagramSovereign => self.hexagram,
            GameModeCanaryKind::StarMansionElite => self.star_mansion,
            GameModeCanaryKind::ArenaGrandmasterMirror => self.arena_mirror,
            GameModeCanaryKind::GuildWarHybridSquad => self.guild_war_hybrid,
            GameModeCanaryKind::NineHeavensTower { floor } => {
                if floor < self.tower_min_canary_floor {
                    let tier = if floor < 15 {
                        DifficultyTier::Novice
                    } else if floor < 25 {
                        DifficultyTier::Standard
                    } else {
                        DifficultyTier::Elite
                    };
                    CanaryDifficultyParams {
                        canary_traffic_pct: 0,
                        temperature: 1.4,
                        top_k_prior_truncate: 4,
                        enable_lookahead: false,
                        fallback_tier: tier,
                        max_latency_ms: self.global_max_latency_ms,
                    }
                } else {
                    let span = (50u8.saturating_sub(self.tower_min_canary_floor)).max(1) as f32;
                    let alpha =
                        ((floor.saturating_sub(self.tower_min_canary_floor)) as f32 / span)
                            .clamp(0.0, 1.0);
                    let pct = (self.tower_floor_35.canary_traffic_pct as f32
                        + alpha
                            * (self.tower_floor_50.canary_traffic_pct as f32
                                - self.tower_floor_35.canary_traffic_pct as f32))
                        .round()
                        .clamp(0.0, 100.0) as u8;
                    let temp = self.tower_floor_35.temperature
                        + alpha
                            * (self.tower_floor_50.temperature - self.tower_floor_35.temperature);
                    let top_k = ((self.tower_floor_35.top_k_prior_truncate as f32)
                        + alpha
                            * (self.tower_floor_50.top_k_prior_truncate as f32
                                - self.tower_floor_35.top_k_prior_truncate as f32))
                        .round()
                        .max(1.0) as usize;
                    let fallback_tier = if floor >= 45 {
                        DifficultyTier::Grandmaster
                    } else if floor >= 40 {
                        DifficultyTier::Master
                    } else {
                        DifficultyTier::Elite
                    };
                    CanaryDifficultyParams {
                        canary_traffic_pct: pct,
                        temperature: temp,
                        top_k_prior_truncate: top_k,
                        enable_lookahead: floor >= 45,
                        fallback_tier,
                        max_latency_ms: self.global_max_latency_ms,
                    }
                }
            }
        }
    }

    /// Deterministic `[0, 100)` canary bucket for zero-drift A/B traffic routing.
    pub fn should_route_neural(&self, mode: GameModeCanaryKind, battle_id: u64) -> bool {
        let params = self.resolve_params(mode);
        if params.canary_traffic_pct == 0 {
            return false;
        }
        if params.canary_traffic_pct >= 100 {
            return true;
        }
        let h = battle_id
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add(mode.mode_code().wrapping_mul(0xBF58_476D_1CE4_E5B9));
        let bucket = ((h ^ (h >> 33)) % 100) as u8;
        bucket < params.canary_traffic_pct
    }
}

/// Telemetry counters exposed by `SmartNpcCanaryRouter` for online monitoring & SLA alerting.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CanaryTelemetrySnapshot {
    pub total_turns: u64,
    pub neural_turns: u64,
    pub fallback_rule_turns: u64,
    pub circuit_breaker_fallbacks: u64,
    pub illegal_repairs: u64,
    pub avg_latency_us: f64,
}

/// Decision envelope returned by `SmartNpcCanaryRouter::decide_turn_for_mode`.
#[derive(Debug, Clone)]
pub struct CanaryTurnDecision {
    pub output: TeamPolicyOutput,
    pub routed_to_neural: bool,
    pub params: CanaryDifficultyParams,
}

/// Thread-safe production canary router integrating neural models & calibrated fallback NPCs.
#[derive(Clone)]
pub struct SmartNpcCanaryRouter {
    config: SmartNpcCanaryConfig,
    #[cfg(feature = "neural-runtime")]
    model_slot: Option<Arc<RwLock<Arc<LoadedModelSlot>>>>,
    total_turns: Arc<AtomicU64>,
    neural_turns: Arc<AtomicU64>,
    fallback_rule_turns: Arc<AtomicU64>,
    circuit_breakers: Arc<AtomicU64>,
    illegal_repairs: Arc<AtomicU64>,
    total_latency_us: Arc<AtomicU64>,
}

impl SmartNpcCanaryRouter {
    /// Construct a rule-only canary router (works on default & `wasm32` targets).
    pub fn rule_only(config: SmartNpcCanaryConfig) -> Self {
        Self {
            config,
            #[cfg(feature = "neural-runtime")]
            model_slot: None,
            total_turns: Arc::new(AtomicU64::new(0)),
            neural_turns: Arc::new(AtomicU64::new(0)),
            fallback_rule_turns: Arc::new(AtomicU64::new(0)),
            circuit_breakers: Arc::new(AtomicU64::new(0)),
            illegal_repairs: Arc::new(AtomicU64::new(0)),
            total_latency_us: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Construct a neural-backed canary router with atomic hot-reloadable `LoadedModelSlot`.
    #[cfg(feature = "neural-runtime")]
    pub fn with_neural_slot(config: SmartNpcCanaryConfig, slot: Arc<LoadedModelSlot>) -> Self {
        Self {
            config,
            model_slot: Some(Arc::new(RwLock::new(slot))),
            total_turns: Arc::new(AtomicU64::new(0)),
            neural_turns: Arc::new(AtomicU64::new(0)),
            fallback_rule_turns: Arc::new(AtomicU64::new(0)),
            circuit_breakers: Arc::new(AtomicU64::new(0)),
            illegal_repairs: Arc::new(AtomicU64::new(0)),
            total_latency_us: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn config(&self) -> &SmartNpcCanaryConfig {
        &self.config
    }

    /// Decide one 10v10 team turn for `(mode, battle_id)` with automatic canary routing,
    /// smooth difficulty modulation, legality sanitization, and `<15ms` SLA circuit-breaker.
    pub fn decide_turn_for_mode(
        &self,
        mode: GameModeCanaryKind,
        battle_id: u64,
        view: &PartialBattleView<'_>,
    ) -> CanaryTurnDecision {
        let params = self.config.resolve_params(mode);
        let want_neural = self.config.should_route_neural(mode, battle_id);

        #[cfg(feature = "neural-runtime")]
        if want_neural {
            if let Some(ref lock) = self.model_slot {
                let active = Arc::clone(&lock.read().expect("canary slot lock"));
                let pol = CanaryNeuralTurnPolicy {
                    slot: active,
                    params,
                    mode_label: mode.label_zh(),
                };
                let mut guarded = FallbackGuardedPolicy::new(pol);
                let out = guarded.decide_team_turn(view);
                self.total_turns.fetch_add(1, Ordering::Relaxed);
                self.total_latency_us
                    .fetch_add(out.elapsed_us, Ordering::Relaxed);
                self.illegal_repairs
                    .fetch_add(out.illegal_repairs as u64, Ordering::Relaxed);
                if out.fallback_triggered {
                    self.circuit_breakers.fetch_add(1, Ordering::Relaxed);
                    self.fallback_rule_turns.fetch_add(1, Ordering::Relaxed);
                } else {
                    self.neural_turns.fetch_add(1, Ordering::Relaxed);
                }
                return CanaryTurnDecision {
                    routed_to_neural: !out.fallback_triggered,
                    output: out,
                    params,
                };
            }
        }

        let _ = want_neural;
        let mut fallback =
            FallbackGuardedPolicy::new(DifficultyNpcPolicy::new(params.fallback_tier));
        let out = fallback.decide_team_turn(view);
        self.total_turns.fetch_add(1, Ordering::Relaxed);
        self.fallback_rule_turns.fetch_add(1, Ordering::Relaxed);
        self.total_latency_us
            .fetch_add(out.elapsed_us, Ordering::Relaxed);
        self.illegal_repairs
            .fetch_add(out.illegal_repairs as u64, Ordering::Relaxed);
        CanaryTurnDecision {
            output: out,
            routed_to_neural: false,
            params,
        }
    }

    pub fn telemetry(&self) -> CanaryTelemetrySnapshot {
        let tot = self.total_turns.load(Ordering::Relaxed);
        let us = self.total_latency_us.load(Ordering::Relaxed);
        CanaryTelemetrySnapshot {
            total_turns: tot,
            neural_turns: self.neural_turns.load(Ordering::Relaxed),
            fallback_rule_turns: self.fallback_rule_turns.load(Ordering::Relaxed),
            circuit_breaker_fallbacks: self.circuit_breakers.load(Ordering::Relaxed),
            illegal_repairs: self.illegal_repairs.load(Ordering::Relaxed),
            avg_latency_us: if tot > 0 { us as f64 / tot as f64 } else { 0.0 },
        }
    }
}

#[cfg(feature = "neural-runtime")]
struct CanaryNeuralTurnPolicy {
    slot: Arc<LoadedModelSlot>,
    params: CanaryDifficultyParams,
    mode_label: String,
}

#[cfg(feature = "neural-runtime")]
impl BattlePolicy for CanaryNeuralTurnPolicy {
    fn policy_id(&self) -> &str {
        &self.mode_label
    }

    fn try_decide_team_turn(
        &mut self,
        view: &PartialBattleView<'_>,
    ) -> Result<TeamPolicyOutput, crate::policy::PolicyFailure> {
        #[cfg(not(target_arch = "wasm32"))]
        let t0 = std::time::Instant::now();

        let budget_ms = if view.budget.max_duration_ms == 0 {
            return Err(crate::policy::PolicyFailure::Timeout {
                elapsed_ms: 0,
                budget_ms: 0,
            });
        } else {
            view.budget.max_duration_ms.min(self.params.max_latency_ms)
        };

        let tensors = extract_live_partial_tensors(view.engine, view.side);
        let feat = self.slot.runtime.forward_partial_backbone_cached(
            &tensors.global_ctx,
            &tensors.entities,
            &tensors.bench_pets,
            &self.slot.kv_cache,
        );
        let decisions = self.slot.runtime.decode_team_turn_ar_with_params(
            view,
            &self.slot.catalog,
            &self.slot.kv_cache,
            &tensors,
            &feat,
            self.params.temperature,
            self.params.top_k_prior_truncate,
            view.budget.seed,
        );

        #[cfg(not(target_arch = "wasm32"))]
        let elapsed_us = t0.elapsed().as_micros() as u64;
        #[cfg(target_arch = "wasm32")]
        let elapsed_us = 0u64;

        let elapsed_ms = elapsed_us / 1000;
        if budget_ms > 0 && elapsed_ms > budget_ms {
            return Err(crate::policy::PolicyFailure::Timeout {
                elapsed_ms,
                budget_ms,
            });
        }
        Ok(TeamPolicyOutput {
            policy_id: format!("canary_neural:{}", self.mode_label),
            decisions,
            value_estimate: Some((0.5 * (feat.value_partial + 1.0)).clamp(0.0, 1.0)),
            elapsed_us,
            fallback_triggered: false,
            illegal_repairs: 0,
        })
    }

    fn decide_team_turn(&mut self, view: &PartialBattleView<'_>) -> TeamPolicyOutput {
        self.try_decide_team_turn(view)
            .unwrap_or_else(|_| TeamPolicyOutput {
                policy_id: format!("canary_neural:{}", self.mode_label),
                decisions: Vec::new(),
                value_estimate: None,
                elapsed_us: 0,
                fallback_triggered: true,
                illegal_repairs: 0,
            })
    }
}
