//! Async event-driven Daily Squad runtime executing the pure FSM over `SplitWsConn`.
//!
//! Pure `tokio::select!` event loop (zero busy polling) with exponential-backoff reconnect,
//! leader handover / offline-kick self-healing, and zero LLM calls for routine daily loops.

use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use game_data::{ClassId, GameData};
use shared_proto::{ClientMsg, PartyCommand};
use tokio::sync::{oneshot, watch};

use crate::scheduler::WakeupScheduler;

use super::runtime_bridge::{
    execute_actions, register_known_agent, translate_server_msg, ExecCtx, HEXAGRAM_MAPS,
    STAR_MANSION_MAPS,
};
use super::state_machine::step;
use super::ws_conn::{authenticate_and_enter, reconnect_and_resume, AgentAccountSpec, SplitWsConn};
use super::{
    DailySquadPhase, DailySquadState, SquadEvent, SquadFsmConfig, SquadMetricEvent, SquadRole,
};

/// Shared fleet-wide runtime hooks (pure dependency injection, zero global singletons).
#[derive(Clone, Default)]
pub struct AgentRuntimeHooks {
    pub known_agent_char_ids: Arc<RwLock<Vec<u64>>>,
    pub wakeup_scheduler: Option<Arc<WakeupScheduler>>,
    pub metric_sink: Option<Arc<dyn Fn(SquadMetricEvent) + Send + Sync>>,
}

/// Execution knobs for running one Daily Squad agent loop.
#[derive(Debug, Clone)]
pub struct AgentRunOptions {
    pub server: String,
    pub fsm_cfg: SquadFsmConfig,
    pub once_mode: bool,
    pub max_run_duration: Duration,
    pub reconnect_max_attempts: u8,
}

impl Default for AgentRunOptions {
    fn default() -> Self {
        Self {
            server: "127.0.0.1:8080".into(),
            fsm_cfg: SquadFsmConfig::default(),
            once_mode: true,
            max_run_duration: Duration::from_secs(90),
            reconnect_max_attempts: 3,
        }
    }
}

/// Final telemetry summary returned when one agent's daily-squad task finishes.
#[derive(Debug, Clone)]
pub struct AgentRunOutcome {
    pub agent_idx: usize,
    pub char_id: u64,
    pub name: String,
    pub class_id: ClassId,
    pub final_phase: DailySquadPhase,
    pub final_role: SquadRole,
    pub completed_activities: Vec<String>,
    pub remaining_activities: usize,
    pub party_id: Option<u64>,
    pub metrics_emitted: Vec<SquadMetricEvent>,
    pub wakeup_enqueued: usize,
    pub llm_calls_used: usize,
    pub error: Option<String>,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// Event-driven async task driving one Agent through World recruitment -> party formation ->
/// daily task completion with fault self-healing and zero LLM micro-management.
pub async fn run_agent_daily_squad(
    spec: AgentAccountSpec,
    opts: AgentRunOptions,
    hooks: AgentRuntimeHooks,
    mut shutdown_rx: watch::Receiver<bool>,
    mut force_disconnect_rx: Option<oneshot::Receiver<()>>,
) -> AgentRunOutcome {
    let data = match GameData::load_embedded() {
        Ok(d) => d,
        Err(e) => return failed_outcome(&spec, format!("load GameData failed: {e}")),
    };

    let mut ws = match SplitWsConn::connect(&opts.server).await {
        Ok(c) => c,
        Err(e) => return failed_outcome(&spec, e),
    };
    let (session_token, snap) = match authenticate_and_enter(&mut ws, &spec).await {
        Ok(v) => v,
        Err(e) => {
            ws.close().await;
            return failed_outcome(&spec, e);
        }
    };

    register_known_agent(&hooks.known_agent_char_ids, snap.char_id);
    let mut state = DailySquadState::new(
        snap.char_id,
        snap.name.clone(),
        snap.class_id,
        snap.map_id.clone(),
    );
    let mut ctx = ExecCtx {
        tower_floor: 1,
        star_map_idx: spec.agent_idx % STAR_MANSION_MAPS.len(),
        hex_map_idx: spec.agent_idx % HEXAGRAM_MAPS.len(),
        wakeup_enqueued: 0,
        metrics_emitted: Vec::new(),
    };

    let start_ms = now_ms();
    let deadline = tokio::time::Instant::now() + opts.max_run_duration;
    let mut next_wake_ms = start_ms + 500;
    let mut completed_since_ms: Option<i64> = None;

    let (s1, a1) = step(state, SquadEvent::Start { now_ms: start_ms }, &opts.fsm_cfg, &data);
    let (s2, a2) = step(
        s1,
        SquadEvent::QuotaSnapshot {
            quotas: snap.daily_quotas,
            current_map: snap.map_id,
            now_ms: start_ms,
        },
        &opts.fsm_cfg,
        &data,
    );
    state = s2;
    let mut init_acts = a1;
    init_acts.extend(a2);
    if let Err(e) = execute_actions(&ws, &data, &hooks, &mut ctx, init_acts, &mut next_wake_ms).await {
        ws.close().await;
        return build_outcome(&spec, &state, &ctx, Some(e));
    }

    let mut reconnects_used: u8 = 0;

    loop {
        if *shutdown_rx.borrow() || tokio::time::Instant::now() >= deadline {
            break;
        }
        if opts.once_mode && state.phase == DailySquadPhase::Completed {
            if state.role != SquadRole::Member || state.active_party.is_none() {
                if state.role == SquadRole::Leader && state.active_party.is_some() {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    let _ = ws.send(ClientMsg::Party(PartyCommand::Disband)).await;
                }
                break;
            }
            let done_at = *completed_since_ms.get_or_insert_with(now_ms);
            if now_ms().saturating_sub(done_at) >= 1_500 {
                let _ = ws.send(ClientMsg::Party(PartyCommand::Leave)).await;
                break;
            }
        }

        let wait_ms = next_wake_ms.saturating_sub(now_ms()).clamp(80, 1_000) as u64;
        let sleep_fut = tokio::time::sleep(Duration::from_millis(wait_ms));
        tokio::pin!(sleep_fut);

        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    if state.active_party.is_some() {
                        let _ = ws.send(ClientMsg::Party(PartyCommand::Leave)).await;
                    }
                    break;
                }
            }
            _ = wait_force_disconnect(&mut force_disconnect_rx) => {
                ws.abort_immediately();
                return build_outcome(&spec, &state, &ctx, Some("forced_chaos_disconnect".into()));
            }
            incoming = ws.recv() => {
                match incoming {
                    Some(Ok(msg)) => {
                        reconnects_used = 0;
                        let ts = now_ms();
                        if let Some(ev) = translate_server_msg(msg, &data, &spec, &state, &hooks, &mut ctx, ts) {
                            let (next_st, acts) = step(state, ev, &opts.fsm_cfg, &data);
                            state = next_st;
                            let _ = execute_actions(&ws, &data, &hooks, &mut ctx, acts, &mut next_wake_ms).await;
                        }
                    }
                    other => {
                        let err_msg = match other {
                            Some(Err(e)) => e,
                            _ => "eof".to_string(),
                        };
                        if *shutdown_rx.borrow() || reconnects_used >= opts.reconnect_max_attempts {
                            ws.close().await;
                            return build_outcome(&spec, &state, &ctx, Some(format!("ws_disconnected: {err_msg}")));
                        }
                        reconnects_used += 1;
                        let backoff_ms = 200u64 * (1u64 << (reconnects_used - 1).min(3));
                        tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                        match reconnect_and_resume(&opts.server, &session_token, &state.current_map).await {
                            Ok((new_ws, maybe_snap)) => {
                                ws = new_ws;
                                if let Some(cs) = maybe_snap {
                                    let (next_st, acts) = step(
                                        state,
                                        SquadEvent::QuotaSnapshot {
                                            quotas: cs.daily_quotas,
                                            current_map: cs.map_id,
                                            now_ms: now_ms(),
                                        },
                                        &opts.fsm_cfg,
                                        &data,
                                    );
                                    state = next_st;
                                    let _ = execute_actions(&ws, &data, &hooks, &mut ctx, acts, &mut next_wake_ms).await;
                                }
                            }
                            Err(re) if reconnects_used >= opts.reconnect_max_attempts => {
                                return build_outcome(&spec, &state, &ctx, Some(format!("reconnect failed: {re}")));
                            }
                            Err(_) => {}
                        }
                    }
                }
            }
            () = &mut sleep_fut => {
                let ts = now_ms();
                next_wake_ms = ts + 1_000;
                let (next_st, acts) = step(state, SquadEvent::Tick { now_ms: ts }, &opts.fsm_cfg, &data);
                state = next_st;
                let _ = execute_actions(&ws, &data, &hooks, &mut ctx, acts, &mut next_wake_ms).await;
            }
        }
    }

    ws.close().await;
    build_outcome(&spec, &state, &ctx, None)
}

async fn wait_force_disconnect(rx: &mut Option<oneshot::Receiver<()>>) {
    match rx.as_mut() {
        Some(r) => {
            let _ = r.await;
        }
        None => std::future::pending::<()>().await,
    }
}

fn failed_outcome(spec: &AgentAccountSpec, err: String) -> AgentRunOutcome {
    AgentRunOutcome {
        agent_idx: spec.agent_idx,
        char_id: 0,
        name: spec.char_name.clone(),
        class_id: spec.class_id,
        final_phase: DailySquadPhase::Idle,
        final_role: SquadRole::Undecided,
        completed_activities: Vec::new(),
        remaining_activities: 0,
        party_id: None,
        metrics_emitted: Vec::new(),
        wakeup_enqueued: 0,
        llm_calls_used: 0,
        error: Some(err),
    }
}

fn build_outcome(
    spec: &AgentAccountSpec,
    state: &DailySquadState,
    ctx: &ExecCtx,
    error: Option<String>,
) -> AgentRunOutcome {
    AgentRunOutcome {
        agent_idx: spec.agent_idx,
        char_id: state.char_id,
        name: state.name.clone(),
        class_id: state.class_id,
        final_phase: state.phase,
        final_role: state.role,
        completed_activities: state.completed_activities.clone(),
        remaining_activities: state.planned_queue.len(),
        party_id: state.active_party.as_ref().map(|p| p.party_id),
        metrics_emitted: ctx.metrics_emitted.clone(),
        wakeup_enqueued: ctx.wakeup_enqueued,
        llm_calls_used: 0,
        error,
    }
}
