//! Live WebSocket integration tests for the async event-driven Daily Squad runtime:
//! 1. 5 agents self-organize via World recruitment shouts -> auto-configure 5×3 formation ->
//!    clear cooperative dailies (`five_peaks_purge` + `dao_sparring`) with 0 LLM calls.
//! 2. Chaos disconnect of 1 squad agent triggers seamless leader handover or offline-kick self-healing
//!    so the remaining 3 agents still finish their dailies without stalling.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent_fleet::daily_squad::{
    run_agent_daily_squad, AgentAccountSpec, AgentRunOptions, AgentRuntimeHooks, DailySquadPhase,
    SquadFsmConfig, SquadMetricEvent,
};
use agent_fleet::WakeupScheduler;
use game_data::ClassId;
use game_server::net::{GatewayConfig, RunningGateway};
use tokio::sync::{oneshot, watch};

fn test_gateway_cfg() -> GatewayConfig {
    GatewayConfig {
        max_conns_per_ip: 64,
        ..GatewayConfig::default()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn five_agent_live_runtime_forms_squad_and_clears_dailies_with_zero_llm_calls() {
    let gw = RunningGateway::start(test_gateway_cfg())
        .await
        .expect("start gateway");
    let srv = gw.local_addr.to_string();

    let metrics_log: Arc<Mutex<Vec<SquadMetricEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let metrics_sink_ref = Arc::clone(&metrics_log);
    let scheduler = Arc::new(WakeupScheduler::new(4, 10.0));
    let hooks = AgentRuntimeHooks {
        known_agent_char_ids: Arc::new(std::sync::RwLock::new(Vec::new())),
        wakeup_scheduler: Some(Arc::clone(&scheduler)),
        metric_sink: Some(Arc::new(move |ev| {
            metrics_sink_ref.lock().unwrap().push(ev);
        })),
    };

    let fsm_cfg = SquadFsmConfig {
        priority_activities: vec!["five_peaks_purge".into(), "dao_sparring".into()],
        include_pvp_activities: false,
        target_party_size: 5,
        min_depart_size: 3,
        shout_cooldown_ms: 15_500,
        fill_timeout_ms: 12_000,
        leader_jitter_max_ms: 1_400,
        max_leader_ratio: 0.30,
        offline_kick_grace_ms: 2_000,
        ..SquadFsmConfig::default()
    };
    let opts = AgentRunOptions {
        server: srv,
        fsm_cfg,
        once_mode: true,
        max_run_duration: Duration::from_secs(25),
        reconnect_max_attempts: 2,
    };

    let classes = [
        ClassId::Lingxu,
        ClassId::Tianjian,
        ClassId::Xuanlei,
        ClassId::Jishi,
        ClassId::Tianjian,
    ];
    let (_shutdown_tx, shutdown_rx) = watch::channel(false);

    let mut handles = Vec::new();
    for (idx, &cls) in classes.iter().enumerate() {
        let spec = AgentAccountSpec {
            agent_idx: idx,
            username: format!("rt5_agent_{idx}"),
            password: "pw123456".into(),
            char_name: format!("日常侠{idx}"),
            class_id: cls,
            initial_map: "M01".into(),
        };
        let o = opts.clone();
        let h = hooks.clone();
        let s = shutdown_rx.clone();
        handles.push(tokio::spawn(async move {
            run_agent_daily_squad(spec, o, h, s, None).await
        }));
    }

    let mut outcomes = Vec::new();
    for h in handles {
        outcomes.push(h.await.expect("join agent task"));
    }

    for out in &outcomes {
        assert_eq!(
            out.final_phase,
            DailySquadPhase::Completed,
            "agent {} did not complete: {:?}",
            out.name,
            out
        );
        assert_eq!(out.llm_calls_used, 0, "routine daily squad loop must use 0 LLM calls");
        assert!(
            out.completed_activities.iter().any(|a| a == "five_peaks_purge"),
            "agent {} must complete five_peaks_purge via cooperative party clear: {:?}",
            out.name,
            out.completed_activities
        );
        assert!(
            out.completed_activities.iter().any(|a| a == "dao_sparring"),
            "agent {} must complete dao_sparring: {:?}",
            out.name,
            out.completed_activities
        );
    }

    let emitted = metrics_log.lock().unwrap();
    assert!(
        emitted.iter().any(|m| matches!(m, SquadMetricEvent::PartyFormed { .. })),
        "expected PartyFormed metric: {:?}",
        *emitted
    );
    assert!(
        emitted.iter().any(|m| matches!(m, SquadMetricEvent::WorldShoutSent)),
        "expected WorldShoutSent metric: {:?}",
        *emitted
    );
    gw.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn runtime_chaos_disconnect_self_heals_via_handover_or_offline_kick() {
    let gw = RunningGateway::start(test_gateway_cfg())
        .await
        .expect("start gateway");
    let srv = gw.local_addr.to_string();

    let hooks = AgentRuntimeHooks::default();
    let fsm_cfg = SquadFsmConfig {
        priority_activities: vec!["five_peaks_purge".into(), "dao_sparring".into()],
        include_pvp_activities: false,
        target_party_size: 4,
        min_depart_size: 3,
        shout_cooldown_ms: 15_500,
        fill_timeout_ms: 8_000,
        leader_jitter_max_ms: 1_200,
        max_leader_ratio: 0.35,
        offline_kick_grace_ms: 1_500,
        ..SquadFsmConfig::default()
    };
    let opts = AgentRunOptions {
        server: srv,
        fsm_cfg,
        once_mode: true,
        max_run_duration: Duration::from_secs(25),
        reconnect_max_attempts: 2,
    };

    let classes = [ClassId::Lingxu, ClassId::Tianjian, ClassId::Xuanlei, ClassId::Jishi];
    let (_shutdown_tx, shutdown_rx) = watch::channel(false);
    let (chaos_tx, chaos_rx) = oneshot::channel::<()>();
    let mut chaos_opt = Some(chaos_rx);

    let mut handles = Vec::new();
    for (idx, &cls) in classes.iter().enumerate() {
        let spec = AgentAccountSpec {
            agent_idx: idx,
            username: format!("rt4_chaos_{idx}"),
            password: "pw123456".into(),
            char_name: format!("自愈侠{idx}"),
            class_id: cls,
            initial_map: "M01".into(),
        };
        let o = opts.clone();
        let h = hooks.clone();
        let s = shutdown_rx.clone();
        let disc = if idx == 0 { chaos_opt.take() } else { None };
        handles.push(tokio::spawn(async move {
            run_agent_daily_squad(spec, o, h, s, disc).await
        }));
    }

    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(1_800)).await;
        let _ = chaos_tx.send(());
    });

    let mut outcomes = Vec::new();
    for h in handles {
        outcomes.push(h.await.expect("join chaos agent"));
    }

    let survivors_completed = outcomes
        .iter()
        .filter(|o| o.agent_idx != 0 && o.final_phase == DailySquadPhase::Completed)
        .count();
    assert_eq!(
        survivors_completed, 3,
        "all 3 surviving agents must self-heal and complete dailies: {:?}",
        outcomes
    );
    gw.shutdown();
}
