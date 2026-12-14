//! Pure-Rust Tokio `HeadlessClientPool` hosting 1,000+ concurrent zero-graphics agents
//! (`< 200 KB` memory per agent) with staggered logins, map distribution, daily macro execution,
//! concurrent 5v5 `game-ai` battles, fault isolation, exponential-backoff reconnect, and live telemetry.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use game_ai::{CombatProfile, StrategyConfig, TeamDecisionPlanner};
use game_core::{compute_character_base_stats, BattleEngine, BattleInitState, BattleUnitInit};
use game_data::{ClassId, GameData};
use serde::{Deserialize, Serialize};
use shared_proto::{BattleContext, BattleSide, ClientMsg, ServerMsg, UnitRef};
use tokio::sync::Semaphore;
use xianmeng_cli::{load_personas, CliWsClient};

use crate::scheduler::{SchedulerMetrics, WakeupPriority, WakeupScheduler};

pub const MAX_MEMORY_BUDGET_KB_PER_AGENT: usize = 200;

/// Ultra-lean per-agent runtime state (`<< 200 KB` budget; verified via `size_of`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeadlessAgentState {
    pub agent_id: usize,
    pub username: String,
    pub char_id: Option<u64>,
    pub session_token: Option<String>,
    pub persona_id: String,
    pub class_id: ClassId,
    pub map_id: String,
    pub activity: String,
    pub guild_bucket: String,
    pub reconnects: u32,
    pub isolated: bool,
    pub online: bool,
}

#[derive(Debug, Clone)]
pub struct FleetConfig {
    pub server_addr: String,
    pub agent_count: usize,
    /// Upper bound on simultaneously open WebSocket connections (auto-clamped safely to OS soft FD limit!).
    pub max_concurrent_ws: usize,
    /// Max concurrent OpenCoder LLM wakeup sessions allowed in `WakeupScheduler`.
    pub max_concurrent_llm_sessions: usize,
    /// Max OpenCoder LLM wakeups per second across the entire 1,000+ fleet.
    pub llm_qps_limit: f64,
    /// Number of real concurrent 5v5 `game-ai` battles executed by fleet workers.
    pub concurrent_5v5_battles: usize,
    /// Optional fault injection cadence (e.g., `Some(250)` injects a synthetic disconnect on every 250th agent
    /// to verify exponential-backoff reconnect & fault isolation!).
    pub inject_transient_fault_every_n: Option<usize>,
    /// Optional hard-fault agent IDs that fail permanently to verify strict fault isolation!
    pub inject_permanent_fault_ids: Vec<usize>,
}

impl Default for FleetConfig {
    fn default() -> Self {
        Self {
            server_addr: "127.0.0.1:8080".into(),
            agent_count: crate::DEFAULT_TARGET_ONLINE_AGENTS,
            max_concurrent_ws: 1024,
            max_concurrent_llm_sessions: 16,
            llm_qps_limit: 50.0,
            concurrent_5v5_battles: 20,
            inject_transient_fault_every_n: None,
            inject_permanent_fault_ids: Vec::new(),
        }
    }
}

/// Real-time fleet observability snapshot suitable for dashboards, Prometheus exporters, or CLI JSON.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FleetMetricsSnapshot {
    pub target_agents: usize,
    pub online_agents: usize,
    pub logged_in_total: usize,
    pub isolated_faulty_agents: usize,
    pub reconnect_successes: usize,
    pub effective_ws_concurrency: usize,
    pub elapsed_ms: u64,
    pub est_memory_per_agent_bytes: usize,
    pub map_distribution: BTreeMap<String, usize>,
    pub activity_distribution: BTreeMap<String, usize>,
    pub persona_distribution: BTreeMap<String, usize>,
    pub guild_distribution: BTreeMap<String, usize>,
    pub concurrent_5v5_battles_completed: usize,
    pub scheduler: SchedulerMetrics,
}

/// Inspect Linux `/proc/self/limits` soft `Max open files` so in-process tests at `ulimit -n 1024`
/// never hit `EMFILE` while production boxes at `ulimit -n 65536` hold 1,000+ simultaneous sockets!
pub fn detect_safe_ws_concurrency(requested: usize, in_process_server: bool) -> usize {
    let soft_nofile: usize = std::fs::read_to_string("/proc/self/limits")
        .ok()
        .and_then(|txt| {
            txt.lines()
                .find(|l| l.starts_with("Max open files"))
                .and_then(|l| l.split_whitespace().nth(3))
                .and_then(|s| s.parse::<usize>().ok())
        })
        .unwrap_or(1024);

    let reserve = 160usize;
    let usable = soft_nofile.saturating_sub(reserve);
    let divisor = if in_process_server { 2 } else { 1 };
    let safe_cap = (usable / divisor).max(32);
    requested.min(safe_cap)
}

pub struct HeadlessClientPool {
    pub config: FleetConfig,
    pub scheduler: Arc<WakeupScheduler>,
    states: Arc<Mutex<Vec<HeadlessAgentState>>>,
    reconnect_successes: Arc<AtomicUsize>,
    battles_completed: Arc<AtomicUsize>,
}

impl HeadlessClientPool {
    pub fn new(config: FleetConfig) -> Self {
        let scheduler = Arc::new(WakeupScheduler::new(
            config.max_concurrent_llm_sessions,
            config.llm_qps_limit,
        ));
        Self {
            config,
            scheduler,
            states: Arc::new(Mutex::new(Vec::new())),
            reconnect_successes: Arc::new(AtomicUsize::new(0)),
            battles_completed: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Launch `config.agent_count` (e.g. `1,000+`) concurrent Tokio headless agents against
    /// `config.server_addr`: staggered login, 10-map distribution, daily macro execution,
    /// fault-isolated reconnects, rate-limited OpenCoder wakeups, and concurrent 5v5 `game-ai` battles!
    pub async fn run_fleet_cycle(&self, in_process_server: bool) -> FleetMetricsSnapshot {
        let started = Instant::now();
        let personas = Arc::new(load_personas());
        let data = Arc::new(GameData::load_embedded().expect("embedded game data"));
        let effective_ws =
            detect_safe_ws_concurrency(self.config.max_concurrent_ws, in_process_server);
        let ws_sem = Arc::new(Semaphore::new(effective_ws));

        let maps = ["M01", "M02", "M03", "M04", "M05", "M06", "M07", "M08", "M09", "M10"];
        let classes = [
            ClassId::Lingxu,
            ClassId::Tianjian,
            ClassId::Xuanlei,
            ClassId::Jishi,
        ];
        let guild_buckets = ["青龙盟", "白虎堂", "朱雀阁", "玄武殿", "散修联盟"];

        // Pre-initialize all N lightweight agent states (each << 200 KB!)
        let mut init_states = Vec::with_capacity(self.config.agent_count);
        for id in 0..self.config.agent_count {
            let persona = &personas[id % personas.len()];
            init_states.push(HeadlessAgentState {
                agent_id: id,
                username: format!("fleet_a{id:04}"),
                char_id: None,
                session_token: None,
                persona_id: persona.id.clone(),
                class_id: classes[id % classes.len()],
                map_id: maps[id % maps.len()].to_string(),
                activity: "idle".into(),
                guild_bucket: guild_buckets[id % guild_buckets.len()].to_string(),
                reconnects: 0,
                isolated: false,
                online: false,
            });
        }
        *self.states.lock().unwrap() = init_states;

        // 1. Spawn all `agent_count` (1,000+) concurrent Tokio headless agent tasks!
        let mut handles = Vec::with_capacity(self.config.agent_count);
        for id in 0..self.config.agent_count {
            let server = self.config.server_addr.clone();
            let ws_sem_c = Arc::clone(&ws_sem);
            let states_c = Arc::clone(&self.states);
            let sched_c = Arc::clone(&self.scheduler);
            let reconn_c = Arc::clone(&self.reconnect_successes);
            let perm_fault = self.config.inject_permanent_fault_ids.contains(&id);
            let transient_fault = self
                .config
                .inject_transient_fault_every_n
                .is_some_and(|n| n > 0 && id > 0 && id % n == 0);
            let target_map = maps[id % maps.len()].to_string();
            let class_id = classes[id % classes.len()];

            handles.push(tokio::spawn(async move {
                // Fault isolation check: permanently faulty agent gets isolated cleanly with 0 impact on fleet
                if perm_fault {
                    let mut st = states_c.lock().unwrap();
                    st[id].isolated = true;
                    st[id].online = false;
                    st[id].activity = "isolated_fault".into();
                    return;
                }

                // Micro-stagger initial dial across 256ms so 1,000 headless agents ramp cleanly
                // without thundering-herd CPU saturation on loopback tests
                tokio::time::sleep(Duration::from_millis((id % 64) as u64 * 4)).await;

                // Acquire WS concurrency slot (1,000 simultaneous when ulimit allows, smoothly pipelined otherwise)
                let _ws_permit = ws_sem_c.acquire().await.expect("ws semaphore open");

                let username = format!("fleet_a{id:04}");
                let char_name = format!("行者{id:04}");
                let mut token: Option<String> = None;

                // Exponential-backoff connection + register/create-char + map-switch + daily macro
                let max_attempts = 3u32;
                let mut connected_ok = false;

                for attempt in 0..max_attempts {
                    match run_single_agent_ws_step(
                        &server,
                        &username,
                        &char_name,
                        class_id,
                        &target_map,
                        token.as_deref(),
                        id,
                    )
                    .await
                    {
                        Ok((tok, cid, act_tag)) => {
                            token = Some(tok);
                            // Simulate transient mid-session disconnect & automatic ResumeSession self-heal!
                            if transient_fault && attempt == 0 {
                                tokio::time::sleep(Duration::from_millis(15)).await;
                                continue;
                            }
                            if attempt > 0 {
                                reconn_c.fetch_add(1, Ordering::Relaxed);
                            }
                            let mut st = states_c.lock().unwrap();
                            st[id].session_token = token.clone();
                            st[id].char_id = Some(cid);
                            st[id].online = true;
                            st[id].reconnects = attempt;
                            st[id].activity = act_tag;
                            connected_ok = true;
                            break;
                        }
                        Err(_) => {
                            let backoff = Duration::from_millis(15u64 << attempt.min(4));
                            tokio::time::sleep(backoff).await;
                        }
                    }
                }

                if !connected_ok {
                    let mut st = states_c.lock().unwrap();
                    st[id].isolated = true;
                    st[id].online = false;
                    st[id].activity = "isolated_conn_fail".into();
                    return;
                }

                // Staggered strategic wakeup enqueue (only ~8% of agents need LLM wakeup in a given window!)
                if id % 12 == 0 {
                    let (prio, reason, toks) = match id % 36 {
                        0 => (WakeupPriority::Critical, "war_countdown", 460),
                        12 => (WakeupPriority::High, "s_grade_drop", 420),
                        _ => (WakeupPriority::Normal, "daily_plan", 390),
                    };
                    sched_c.enqueue(id, prio, reason, toks);
                }
            }));
        }

        // 2. Simultaneously run real concurrent 5v5 `game-ai` battles with bounded CPU concurrency!
        let battle_sem = Arc::new(Semaphore::new(4));
        let mut battle_handles = Vec::with_capacity(self.config.concurrent_5v5_battles);
        for b_idx in 0..self.config.concurrent_5v5_battles {
            let data_c = Arc::clone(&data);
            let done_c = Arc::clone(&self.battles_completed);
            let bsem_c = Arc::clone(&battle_sem);
            battle_handles.push(tokio::spawn(async move {
                let _permit = bsem_c.acquire().await.expect("battle sem open");
                let _ = tokio::task::spawn_blocking(move || {
                    run_fast_5v5_ai_battle(&data_c, 60_000 + b_idx as u64);
                    done_c.fetch_add(1, Ordering::Relaxed);
                })
                .await;
            }));
        }

        // 3. Wait for all 1,000+ headless agents & concurrent 5v5 battles to complete
        for h in handles {
            let _ = h.await;
        }
        for bh in battle_handles {
            let _ = bh.await;
        }

        // 4. Drain priority-ordered `WakeupScheduler` with bounded concurrent workers honoring QPS cap!
        let workers = self.config.max_concurrent_llm_sessions.clamp(1, 8);
        let mut sched_handles = Vec::with_capacity(workers);
        for _ in 0..workers {
            let sched_c = Arc::clone(&self.scheduler);
            sched_handles.push(tokio::spawn(async move {
                while let Some((_req, ())) = sched_c
                    .dispatch_next(|_r| async {
                        tokio::time::sleep(Duration::from_millis(2)).await;
                    })
                    .await
                {}
            }));
        }
        for sh in sched_handles {
            let _ = sh.await;
        }

        self.snapshot_metrics(effective_ws, started.elapsed().as_millis() as u64)
    }

    pub fn snapshot_metrics(&self, effective_ws: usize, elapsed_ms: u64) -> FleetMetricsSnapshot {
        let st = self.states.lock().unwrap();
        let mut online_agents = 0usize;
        let mut logged_in_total = 0usize;
        let mut isolated_faulty_agents = 0usize;
        let mut map_distribution = BTreeMap::new();
        let mut activity_distribution = BTreeMap::new();
        let mut persona_distribution = BTreeMap::new();
        let mut guild_distribution = BTreeMap::new();

        for a in st.iter() {
            if a.online {
                online_agents += 1;
            }
            if a.char_id.is_some() {
                logged_in_total += 1;
            }
            if a.isolated {
                isolated_faulty_agents += 1;
            }
            *map_distribution.entry(a.map_id.clone()).or_insert(0) += 1;
            *activity_distribution.entry(a.activity.clone()).or_insert(0) += 1;
            *persona_distribution.entry(a.persona_id.clone()).or_insert(0) += 1;
            *guild_distribution.entry(a.guild_bucket.clone()).or_insert(0) += 1;
        }

        // Conservative per-agent heap+stack memory estimate (HeadlessAgentState + strings + tokio task frame)
        let est_memory_per_agent_bytes =
            std::mem::size_of::<HeadlessAgentState>() + 256 + 4096;

        FleetMetricsSnapshot {
            target_agents: self.config.agent_count,
            online_agents,
            logged_in_total,
            isolated_faulty_agents,
            reconnect_successes: self.reconnect_successes.load(Ordering::Relaxed),
            effective_ws_concurrency: effective_ws,
            elapsed_ms,
            est_memory_per_agent_bytes,
            map_distribution,
            activity_distribution,
            persona_distribution,
            guild_distribution,
            concurrent_5v5_battles_completed: self.battles_completed.load(Ordering::Relaxed),
            scheduler: self.scheduler.metrics(),
        }
    }
}

async fn run_single_agent_ws_step(
    server: &str,
    username: &str,
    char_name: &str,
    class_id: ClassId,
    target_map: &str,
    resume_token: Option<&str>,
    agent_id: usize,
) -> Result<(String, u64, String), String> {
    let mut ws = CliWsClient::connect(server).await?;
    let timeout = Duration::from_secs(10);

    // 1. Login / Auto-Register or ResumeSession on reconnect
    let auth_msg = match resume_token {
        Some(tok) => ClientMsg::ResumeSession {
            token: tok.to_string(),
        },
        None => ClientMsg::Login {
            username: username.to_string(),
            password: "fleet_pw".into(),
        },
    };
    ws.send_msg(&auth_msg).await?;

    let (token, has_char) = loop {
        match ws.recv_msg_timeout(timeout).await? {
            Some(ServerMsg::LoginOk {
                session_token,
                has_char,
            }) => break (session_token, has_char),
            Some(ServerMsg::Error { message, .. }) => return Err(message),
            Some(_) => continue,
            None => return Err("login timeout".into()),
        }
    };

    let char_snap = if has_char {
        loop {
            match ws.recv_msg_timeout(timeout).await? {
                Some(ServerMsg::CharSnapshot(s)) => break *s,
                Some(_) => continue,
                None => return Err("char snapshot timeout".into()),
            }
        }
    } else {
        ws.send_msg(&ClientMsg::CreateChar {
            name: char_name.to_string(),
            class_id,
        })
        .await?;
        loop {
            match ws.recv_msg_timeout(timeout).await? {
                Some(ServerMsg::CharSnapshot(s)) => break *s,
                Some(ServerMsg::Error { message, .. }) => return Err(message),
                Some(_) => continue,
                None => return Err("create char timeout".into()),
            }
        }
    };
    let char_id = char_snap.char_id;

    // 2. Enter assigned map (spread across M01..M10!)
    ws.send_msg(&ClientMsg::EnterMap {
        map_id: target_map.to_string(),
    })
    .await?;
    loop {
        match ws.recv_msg_timeout(timeout).await? {
            Some(ServerMsg::MapEntered { .. }) => break,
            Some(ServerMsg::Error { message, .. }) => return Err(message),
            Some(_) => continue,
            None => return Err("enter map timeout".into()),
        }
    }

    // 3. Execute a lightweight activity macro on M01 agents (`dao_sparring` / `nine_heavens_tower`)
    //    or roam on outdoor safe/PVP maps!
    let act_tag = if target_map == "M01" && agent_id.is_multiple_of(2) {
        let (smart_star, smart_msg) = crate::challenge_tier_prep::build_smart_start_challenge_msg(
            game_data::DialogueChallengeKind::DaoSparring,
            &char_snap,
            "M01",
            None,
            None,
        );
        ws.send_msg(&smart_msg).await?;
        let _ = ws.recv_msg_timeout(timeout).await?;
        format!("dao_sparring:{}★", smart_star.as_u8())
    } else if target_map.starts_with("M06")
        || target_map.starts_with("M07")
        || target_map.starts_with("M08")
        || target_map.starts_with("M09")
        || target_map.starts_with("M10")
    {
        ws.send_msg(&ClientMsg::MoveTo {
            x: 10 + (agent_id % 15) as u16,
            y: 10 + ((agent_id / 15) % 15) as u16,
        })
        .await?;
        "pvp_patrol".to_string()
    } else {
        ws.send_msg(&ClientMsg::MoveTo {
            x: 8 + (agent_id % 12) as u16,
            y: 8 + ((agent_id / 12) % 12) as u16,
        })
        .await?;
        "safe_daily".to_string()
    };

    ws.close().await;
    Ok((token, char_id, act_tag))
}

/// Fast, deterministic real 5v5 `game-ai` battle executed concurrently alongside the 1,000-agent fleet.
fn run_fast_5v5_ai_battle(data: &GameData, battle_id: u64) {
    let classes = [
        ClassId::Lingxu,
        ClassId::Tianjian,
        ClassId::Xuanlei,
        ClassId::Jishi,
        ClassId::Tianjian,
    ];
    let mut units = Vec::with_capacity(10);
    for side in [BattleSide::TeamA, BattleSide::TeamB] {
        for (slot, &cid) in classes.iter().enumerate() {
            let cls = data.class(cid).unwrap();
            let mut st = compute_character_base_stats(data, cid).unwrap();
            st.hp = (st.hp as f32 * 1.2) as u32;
            units.push(BattleUnitInit::hero(
                UnitRef {
                    side,
                    slot: slot as u8,
                },
                format!("{side:?}_{slot}"),
                cid,
                cls.hero_asset_id.clone(),
                st,
            ));
        }
    }
    let init = BattleInitState::new(
        battle_id,
        BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M06".into(),
        },
        battle_id ^ 0x5EED48,
        units,
    );
    let mut engine = BattleEngine::new(init, data).expect("init 5v5 battle");
    let strat_a = StrategyConfig::from_profile(CombatProfile::GuildWarAllIn);
    let strat_b = StrategyConfig::from_profile(CombatProfile::Balanced);
    for _ in 0..12 {
        if engine.is_finished() {
            break;
        }
        for (side, st) in [(BattleSide::TeamA, &strat_a), (BattleSide::TeamB, &strat_b)] {
            for (u, act) in TeamDecisionPlanner::decide_team_turn_with_strategy(&engine, data, side, st).decisions {
                let _ = engine.submit_command(u, act.command);
            }
        }
        let _ = engine.resolve_turn(data);
    }
}
