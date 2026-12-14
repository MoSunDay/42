//! High-level fleet orchestrator launching `N` balanced-sect Daily Squad agents
//! from a validated declarative `DailySquadPolicyConfig`, supporting both `--once` and `--daemon`.

use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use game_data::{ClassId, GameData};
use tokio::sync::watch;

use crate::scheduler::WakeupScheduler;

use super::config::{to_fsm_config, validate_policy, DailySquadPolicyConfig, DailySquadRunMode};
use super::metrics::{DailySquadMetricsCollector, DailySquadMetricsSnapshot};
use super::runtime::{
    run_agent_daily_squad, AgentRunOptions, AgentRunOutcome, AgentRuntimeHooks,
};
use super::ws_conn::AgentAccountSpec;

const BALANCED_SECTS: [ClassId; 4] = [
    ClassId::Lingxu,
    ClassId::Tianjian,
    ClassId::Xuanlei,
    ClassId::Jishi,
];

/// Combined report returned by [`run_daily_squad_fleet`].
#[derive(Debug, Clone)]
pub struct DailySquadFleetReport {
    pub cycles_executed: usize,
    pub metrics: DailySquadMetricsSnapshot,
    pub outcomes: Vec<AgentRunOutcome>,
}

/// Pure roster builder creating `agent_count` balanced 4-sect `AgentAccountSpec` definitions.
pub fn build_balanced_agent_roster(
    agent_count: usize,
    policy: &DailySquadPolicyConfig,
    password: &str,
) -> Vec<AgentAccountSpec> {
    (0..agent_count)
        .map(|idx| AgentAccountSpec {
            agent_idx: idx,
            username: format!("{}_{:03}", policy.account_prefix, idx + 1),
            password: password.to_string(),
            char_name: format!("{}{:02}", policy.char_name_prefix, idx + 1),
            class_id: BALANCED_SECTS[idx % BALANCED_SECTS.len()],
            initial_map: policy.initial_map.clone(),
        })
        .collect()
}

/// Validate policy fail-fast and run `agent_count` concurrent event-driven Daily Squad agents.
pub async fn run_daily_squad_fleet(
    server: &str,
    agent_count: usize,
    policy: &DailySquadPolicyConfig,
    password: &str,
    mut shutdown_rx: watch::Receiver<bool>,
) -> Result<DailySquadFleetReport, String> {
    if agent_count == 0 {
        return Err("agent_count must be >= 1".into());
    }
    let data = GameData::load_embedded().map_err(|e| format!("load GameData failed: {e}"))?;
    validate_policy(policy, &data)
        .map_err(|errs| format!("policy validation failed:\n- {}", errs.join("\n- ")))?;

    let mut cycles_executed = 0usize;
    let mut last_outcomes = Vec::new();
    let mut last_metrics = DailySquadMetricsCollector::new().snapshot(&[], 0);

    loop {
        if *shutdown_rx.borrow() {
            break;
        }
        cycles_executed += 1;
        let cycle_start = Instant::now();
        let collector = Arc::new(DailySquadMetricsCollector::new());
        let scheduler = Arc::new(WakeupScheduler::new(
            policy.max_llm_concurrency,
            policy.llm_qps_limit,
        ));
        let hooks = AgentRuntimeHooks {
            known_agent_char_ids: Arc::new(RwLock::new(Vec::new())),
            wakeup_scheduler: Some(scheduler),
            metric_sink: Some(collector.make_sink()),
        };
        let opts = AgentRunOptions {
            server: server.to_string(),
            fsm_cfg: to_fsm_config(policy),
            once_mode: true,
            max_run_duration: Duration::from_secs(policy.max_run_duration_secs),
            reconnect_max_attempts: policy.reconnect_max_attempts,
        };
        let roster = build_balanced_agent_roster(agent_count, policy, password);

        let mut handles = Vec::with_capacity(roster.len());
        for (i, spec) in roster.into_iter().enumerate() {
            let o = opts.clone();
            let h = hooks.clone();
            let s = shutdown_rx.clone();
            handles.push(tokio::spawn(async move {
                if i > 0 {
                    tokio::time::sleep(Duration::from_millis((i as u64).min(40) * 15)).await;
                }
                run_agent_daily_squad(spec, o, h, s, None).await
            }));
        }

        let mut outcomes = Vec::with_capacity(handles.len());
        for h in handles {
            if let Ok(o) = h.await {
                outcomes.push(o);
            }
        }
        let elapsed_ms = cycle_start.elapsed().as_millis() as u64;
        last_metrics = collector.snapshot(&outcomes, elapsed_ms);
        last_outcomes = outcomes;

        if policy.run_mode == DailySquadRunMode::Once {
            break;
        }

        let sleep_dur = Duration::from_secs(policy.daemon_cycle_interval_secs.max(5));
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    break;
                }
            }
            _ = tokio::time::sleep(sleep_dur) => {}
        }
    }

    Ok(DailySquadFleetReport {
        cycles_executed,
        metrics: last_metrics,
        outcomes: last_outcomes,
    })
}
