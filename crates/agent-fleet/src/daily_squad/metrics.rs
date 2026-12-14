//! Thread-safe structured observability collector & JSON snapshot for the
//! Agent Daily-Squad World-recruitment engine.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use super::runtime::AgentRunOutcome;
use super::{DailySquadPhase, SquadMetricEvent};

/// Structured JSON-serializable telemetry snapshot emitted by `agent-fleet daily-squad`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DailySquadMetricsSnapshot {
    pub agents_launched: usize,
    pub agents_completed: usize,
    pub parties_formed_total: u64,
    pub parties_merged_anti_livelock: u64,
    pub world_shouts_sent: u64,
    pub world_shouts_throttled: u64,
    pub avg_party_fill_ms: f64,
    pub p95_party_fill_ms: u64,
    pub human_agent_mixed_parties: u64,
    pub activities_completed_by_id: BTreeMap<String, u64>,
    pub daily_quota_completion_rate: f64,
    pub re_recruits_on_disconnect: u64,
    pub leader_handovers: u64,
    pub solo_fallbacks: u64,
    pub error_code_counts: BTreeMap<String, u64>,
    pub total_llm_calls_used: u64,
    pub wakeup_events_enqueued: u64,
    pub elapsed_ms: u64,
}

#[derive(Default)]
struct CollectorInner {
    parties_formed_total: u64,
    parties_merged_anti_livelock: u64,
    world_shouts_sent: u64,
    world_shouts_throttled: u64,
    fill_samples_ms: Vec<u64>,
    human_agent_mixed_parties: u64,
    activities_completed_by_id: BTreeMap<String, u64>,
    re_recruits_on_disconnect: u64,
    leader_handovers: u64,
    solo_fallbacks: u64,
    error_code_counts: BTreeMap<String, u64>,
}

/// Thread-safe metric aggregator attached to `AgentRuntimeHooks::metric_sink`.
#[derive(Default)]
pub struct DailySquadMetricsCollector {
    inner: Mutex<CollectorInner>,
}

impl DailySquadMetricsCollector {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record one structured pure FSM metric event.
    pub fn record(&self, ev: &SquadMetricEvent) {
        let mut g = self.inner.lock().unwrap();
        match ev {
            SquadMetricEvent::PartyFormed { fill_ms, human_mixed } => {
                g.parties_formed_total += 1;
                g.fill_samples_ms.push(*fill_ms);
                if *human_mixed {
                    g.human_agent_mixed_parties += 1;
                }
            }
            SquadMetricEvent::SmallSquadMerged => g.parties_merged_anti_livelock += 1,
            SquadMetricEvent::WorldShoutSent => g.world_shouts_sent += 1,
            SquadMetricEvent::WorldShoutThrottled => g.world_shouts_throttled += 1,
            SquadMetricEvent::ActivityDone(aid) => {
                *g.activities_completed_by_id.entry(aid.clone()).or_insert(0) += 1;
            }
            SquadMetricEvent::ReRecruitTriggered => g.re_recruits_on_disconnect += 1,
            SquadMetricEvent::LeaderHandover => g.leader_handovers += 1,
            SquadMetricEvent::SoloFallbackTriggered => g.solo_fallbacks += 1,
            SquadMetricEvent::ErrorObserved(code) => {
                *g.error_code_counts.entry(format!("{code:?}")).or_insert(0) += 1;
            }
        }
    }

    /// Build a callback closure suitable for `AgentRuntimeHooks::metric_sink`.
    pub fn make_sink(self: &Arc<Self>) -> Arc<dyn Fn(SquadMetricEvent) + Send + Sync> {
        let this = Arc::clone(self);
        Arc::new(move |ev| this.record(&ev))
    }

    /// Compile an immutable `DailySquadMetricsSnapshot` merging live event counters
    /// with per-agent `AgentRunOutcome` completion data.
    pub fn snapshot(
        &self,
        outcomes: &[AgentRunOutcome],
        elapsed_ms: u64,
    ) -> DailySquadMetricsSnapshot {
        let g = self.inner.lock().unwrap();
        let agents_launched = outcomes.len();
        let agents_completed = outcomes
            .iter()
            .filter(|o| o.final_phase == DailySquadPhase::Completed)
            .count();
        let daily_quota_completion_rate = if agents_launched > 0 {
            agents_completed as f64 / agents_launched as f64
        } else {
            0.0
        };
        let avg_party_fill_ms = if g.fill_samples_ms.is_empty() {
            0.0
        } else {
            let sum: u64 = g.fill_samples_ms.iter().sum();
            sum as f64 / g.fill_samples_ms.len() as f64
        };
        let p95_party_fill_ms = compute_p95_u64(&g.fill_samples_ms);
        let total_llm_calls_used: u64 = outcomes.iter().map(|o| o.llm_calls_used as u64).sum();
        let wakeup_events_enqueued: u64 = outcomes.iter().map(|o| o.wakeup_enqueued as u64).sum();

        DailySquadMetricsSnapshot {
            agents_launched,
            agents_completed,
            parties_formed_total: g.parties_formed_total,
            parties_merged_anti_livelock: g.parties_merged_anti_livelock,
            world_shouts_sent: g.world_shouts_sent,
            world_shouts_throttled: g.world_shouts_throttled,
            avg_party_fill_ms,
            p95_party_fill_ms,
            human_agent_mixed_parties: g.human_agent_mixed_parties,
            activities_completed_by_id: g.activities_completed_by_id.clone(),
            daily_quota_completion_rate,
            re_recruits_on_disconnect: g.re_recruits_on_disconnect,
            leader_handovers: g.leader_handovers,
            solo_fallbacks: g.solo_fallbacks,
            error_code_counts: g.error_code_counts.clone(),
            total_llm_calls_used,
            wakeup_events_enqueued,
            elapsed_ms,
        }
    }
}

/// Pure nearest-rank 95th percentile over unsigned millisecond samples.
pub fn compute_p95_u64(samples: &[u64]) -> u64 {
    if samples.is_empty() {
        return 0;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    let idx = ((sorted.len() * 95).div_ceil(100)).saturating_sub(1);
    sorted[idx.min(sorted.len() - 1)]
}
