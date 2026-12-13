use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agent_fleet::{
    FleetConfig, HeadlessClientPool, WakeupPriority, WakeupScheduler,
    MAX_MEMORY_BUDGET_KB_PER_AGENT,
};
use game_server::net::{GatewayConfig, RunningGateway};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn wakeup_scheduler_enforces_priority_concurrency_and_qps_ceiling() {
    let max_conc = 4usize;
    let qps_limit = 60.0f64;
    let sched = Arc::new(WakeupScheduler::new(max_conc, qps_limit));

    // Enqueue 90 mixed requests (Normal first, then High, then Critical — Critical MUST drain FIRST!)
    for i in 0..30 {
        sched.enqueue(i, WakeupPriority::Normal, "daily_plan", 380);
    }
    for i in 30..60 {
        sched.enqueue(i, WakeupPriority::High, "s_grade_drop", 420);
    }
    for i in 60..90 {
        sched.enqueue(i, WakeupPriority::Critical, "war_countdown", 460);
    }
    assert_eq!(sched.pending_count(), 90);

    let order = Arc::new(Mutex::new(Vec::<WakeupPriority>::new()));
    let started = Instant::now();

    // Spawn 8 competing workers -> scheduler MUST clamp peak concurrency <= 4 and QPS <= 60/s!
    let mut workers = Vec::new();
    for _ in 0..8 {
        let sc = Arc::clone(&sched);
        let ord = Arc::clone(&order);
        workers.push(tokio::spawn(async move {
            while let Some((req, ())) = sc
                .dispatch_next(|r| {
                    let ord2 = Arc::clone(&ord);
                    async move {
                        ord2.lock().unwrap().push(r.priority);
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                })
                .await
            {
                let _ = req.agent_id;
            }
        }));
    }
    for w in workers {
        w.await.unwrap();
    }

    let elapsed = started.elapsed().as_secs_f64();
    let m = sched.metrics();
    assert_eq!(m.dispatched, 90);
    assert_eq!(m.critical_dispatched, 30);
    assert_eq!(m.high_dispatched, 30);
    assert_eq!(m.normal_dispatched, 30);
    assert!(
        m.peak_concurrent_sessions <= max_conc,
        "peak concurrency {} exceeded limit {}",
        m.peak_concurrent_sessions,
        max_conc
    );
    assert!(m.deferred_by_qps > 0, "QPS limiter must actively throttle burst");
    // 90 dispatches with burst ~15 at 60/s -> >= 1.0s elapsed (proves real QPS throttling!)
    assert!(
        elapsed >= 0.9,
        "90 requests at 60 QPS completed too fast ({elapsed:.2}s), limiter bypassed!"
    );

    // First 25 completions must be dominated by Critical (all 30 Critical popped before High/Normal!)
    let seq = order.lock().unwrap();
    let crit_in_first_32 = seq
        .iter()
        .take(32)
        .filter(|&&p| p == WakeupPriority::Critical)
        .count();
    assert!(
        crit_in_first_32 >= 28,
        "Critical wakeups must preempt High/Normal (got {crit_in_first_32}/30 in first 32)"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn thousand_headless_agents_login_switch_maps_run_macros_5v5_battles_and_self_heal() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start live gateway");
    let server = gw.local_addr.to_string();

    let pool = HeadlessClientPool::new(FleetConfig {
        server_addr: server,
        agent_count: 1000,
        max_concurrent_ws: 1000,
        max_concurrent_llm_sessions: 8,
        llm_qps_limit: 120.0,
        concurrent_5v5_battles: 24,
        // Inject transient disconnect every 250th agent (agents 250, 500, 750 -> auto ResumeSession!)
        inject_transient_fault_every_n: Some(250),
        // Inject 2 permanently faulty agents (998, 999) to prove strict fault isolation!
        inject_permanent_fault_ids: vec![998, 999],
    });

    let metrics = pool.run_fleet_cycle(true).await;

    // 1. Scale & Health: 998/1000 healthy online, 2/1000 cleanly isolated, >=3 reconnect self-heals!
    assert_eq!(metrics.target_agents, 1000);
    assert_eq!(
        metrics.online_agents, 998,
        "998 healthy agents must login/enter-map/run-macro cleanly (metrics={metrics:?})"
    );
    assert_eq!(metrics.isolated_faulty_agents, 2);
    assert!(
        metrics.reconnect_successes >= 3,
        "expected >= 3 reconnect self-heals, got {}",
        metrics.reconnect_successes
    );

    // 2. Per-agent memory footprint strictly < 200 KB!
    assert!(
        metrics.est_memory_per_agent_bytes < MAX_MEMORY_BUDGET_KB_PER_AGENT * 1024,
        "per-agent memory {} bytes exceeded 200 KB budget",
        metrics.est_memory_per_agent_bytes
    );

    // 3. Distributed across all 10 world maps (5 Safe + 5 PVP) & all 6 personas & 5 guilds!
    assert_eq!(metrics.map_distribution.len(), 10);
    assert_eq!(metrics.persona_distribution.len(), 6);
    assert_eq!(metrics.guild_distribution.len(), 5);
    assert!(metrics.activity_distribution.contains_key("dao_sparring"));
    assert!(metrics.activity_distribution.contains_key("pvp_patrol"));
    assert!(metrics.activity_distribution.contains_key("safe_daily"));

    // 4. All 24 concurrent 5v5 `game-ai` battles completed cleanly!
    assert_eq!(metrics.concurrent_5v5_battles_completed, 24);

    // 5. WakeupScheduler strictly obeyed concurrency <= 8 and dispatched priority wakeups!
    assert!(metrics.scheduler.dispatched >= 80);
    assert!(metrics.scheduler.peak_concurrent_sessions <= 8);
    assert!(metrics.scheduler.avg_prompt_tokens < 500.0);

    // 6. Live monitoring dashboard serializes cleanly to JSON
    let json_dash = serde_json::to_string(&metrics).expect("serialize dashboard metrics");
    assert!(json_dash.contains("\"online_agents\":998"));
}
