//! Engineering acceptance E2E suite (Scenario C — Chaos Fault Injection):
//! - C1: Regular member abruptly disconnects -> Agent leader kicks offline slot after grace &
//!   re-recruits replacement Agent from World -> full squad finishes `five_peaks_purge`.
//! - C2: Party leader abruptly disconnects -> server promotes next Agent -> promoted Agent emits
//!   `LeaderHandover`, kicks stale offline leader, and completes `five_peaks_purge` + `dao_sparring`.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use agent_fleet::daily_squad::{
    run_agent_daily_squad, AgentAccountSpec, AgentRunOptions, AgentRuntimeHooks,
    DailySquadMetricsCollector, DailySquadPhase, SplitWsConn, SquadFsmConfig,
};
use game_data::ClassId;
use game_server::net::{GatewayConfig, RunningGateway};
use shared_proto::{ClientMsg, PartyCommand, PartyGoalTag, ServerMsg};
use tokio::sync::watch;

fn test_gateway_cfg() -> GatewayConfig {
    GatewayConfig {
        max_conns_per_ip: 64,
        ..GatewayConfig::default()
    }
}

async fn connect_controlled(server: &str, user: &str, name: &str, cls: ClassId) -> SplitWsConn {
    let mut ws = SplitWsConn::connect(server).await.expect("connect");
    ws.send(ClientMsg::Register { username: user.into(), password: "chaos_pw_123".into() }).await.unwrap();
    loop {
        if let ServerMsg::LoginOk { .. } = ws.recv_timeout(Duration::from_secs(5)).await.unwrap() {
            break;
        }
    }
    ws.send(ClientMsg::CreateChar { name: name.into(), class_id: cls }).await.unwrap();
    loop {
        if let ServerMsg::CharSnapshot(_) = ws.recv_timeout(Duration::from_secs(5)).await.unwrap() {
            break;
        }
    }
    ws.send(ClientMsg::EnterMap { map_id: "M01".into() }).await.unwrap();
    loop {
        if let ServerMsg::MapEntered { .. } = ws.recv_timeout(Duration::from_secs(5)).await.unwrap() {
            break;
        }
    }
    ws
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn scenario_c1_member_disconnect_kick_and_world_rerecruit_replacement() {
    let gw = RunningGateway::start(test_gateway_cfg()).await.expect("start gateway");
    let srv = gw.local_addr.to_string();

    let mut dropper = connect_controlled(&srv, "chaos_dropper", "掉线队员", ClassId::Xuanlei).await;
    let c1_hooks = AgentRuntimeHooks::default();
    let c1_opts = AgentRunOptions {
        server: srv.clone(),
        fsm_cfg: SquadFsmConfig {
            priority_activities: vec!["five_peaks_purge".into()],
            target_party_size: 4,
            min_depart_size: 3,
            leader_jitter_max_ms: 900,
            fill_timeout_ms: 7_000,
            offline_kick_grace_ms: 900,
            max_leader_ratio: 0.5,
            ..SquadFsmConfig::default()
        },
        once_mode: true,
        max_run_duration: Duration::from_secs(20),
        reconnect_max_attempts: 1,
    };
    let (_stop_tx, stop_rx) = watch::channel(false);
    let mut handles = Vec::new();
    for (i, cls) in [ClassId::Tianjian, ClassId::Jishi].into_iter().enumerate() {
        let spec = AgentAccountSpec {
            agent_idx: i,
            username: format!("c1_agent_{i}"),
            password: "pw123456".into(),
            char_name: format!("稳健侠{i}"),
            class_id: cls,
            initial_map: "M01".into(),
        };
        let (o, h, s) = (c1_opts.clone(), c1_hooks.clone(), stop_rx.clone());
        handles.push(tokio::spawn(async move {
            run_agent_daily_squad(spec, o, h, s, None).await
        }));
    }

    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    let mut joined_then_dropped = false;
    let mut applied = false;
    while tokio::time::Instant::now() < deadline {
        if let Ok(msg) = dropper.recv_timeout(Duration::from_millis(400)).await {
            match msg {
                ServerMsg::ChatBroadcast { recruit_card: Some(card), .. } if !applied => {
                    applied = true;
                    let _ = dropper.send(ClientMsg::Party(PartyCommand::Apply { party_id: card.party_id })).await;
                }
                ServerMsg::PartySnapshot(Some(snap)) if snap.members.len() >= 2 => {
                    dropper.abort_immediately();
                    joined_then_dropped = true;
                    break;
                }
                _ => {}
            }
        }
    }
    assert!(joined_then_dropped, "dropper must join squad before chaos disconnect");

    tokio::time::sleep(Duration::from_millis(1_500)).await;
    let rep_spec = AgentAccountSpec {
        agent_idx: 2,
        username: "c1_replacement".into(),
        password: "pw123456".into(),
        char_name: "补位道友".into(),
        class_id: ClassId::Lingxu,
        initial_map: "M01".into(),
    };
    let (o, h, s) = (c1_opts.clone(), c1_hooks.clone(), stop_rx.clone());
    handles.push(tokio::spawn(async move {
        run_agent_daily_squad(rep_spec, o, h, s, None).await
    }));

    for h in handles {
        let out = h.await.unwrap();
        assert_eq!(
            out.final_phase,
            DailySquadPhase::Completed,
            "C1 agent {} must complete after kicking offline slot & re-recruiting: {:?}",
            out.name,
            out
        );
    }
    gw.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn scenario_c2_explicit_leader_disconnect_handover_completes_queue() {
    let gw = RunningGateway::start(test_gateway_cfg()).await.expect("start gateway");
    let srv = gw.local_addr.to_string();

    let mut old_ldr = connect_controlled(&srv, "chaos_old_ldr", "掉线队长", ClassId::Tianjian).await;
    old_ldr
        .send(ClientMsg::Party(PartyCommand::Create {
            goal_tag: PartyGoalTag::FivePeaks,
            auto_approve: true,
        }))
        .await
        .unwrap();
    loop {
        if let ServerMsg::PartySnapshot(Some(_)) = old_ldr.recv_timeout(Duration::from_secs(5)).await.unwrap() {
            break;
        }
    }
    old_ldr
        .send(ClientMsg::Party(PartyCommand::PostWorldRecruit {
            activity_ids: vec!["five_peaks_purge".into(), "dao_sparring".into()],
            needed_classes: vec![],
            min_members: 3,
            message: "五岳+演武 1=3 来人！".into(),
        }))
        .await
        .unwrap();

    let collector = Arc::new(DailySquadMetricsCollector::new());
    let hooks = AgentRuntimeHooks {
        known_agent_char_ids: Arc::new(RwLock::new(Vec::new())),
        wakeup_scheduler: None,
        metric_sink: Some(collector.make_sink()),
    };
    let opts = AgentRunOptions {
        server: srv.clone(),
        fsm_cfg: SquadFsmConfig {
            priority_activities: vec!["five_peaks_purge".into(), "dao_sparring".into()],
            target_party_size: 4,
            min_depart_size: 3,
            leader_jitter_max_ms: 2_500,
            fill_timeout_ms: 4_500,
            offline_kick_grace_ms: 1_000,
            ..SquadFsmConfig::default()
        },
        once_mode: true,
        max_run_duration: Duration::from_secs(20),
        reconnect_max_attempts: 1,
    };
    let (_stop_tx, stop_rx) = watch::channel(false);
    let mut handles = Vec::new();
    for (i, cls) in [ClassId::Jishi, ClassId::Lingxu, ClassId::Xuanlei].into_iter().enumerate() {
        let spec = AgentAccountSpec {
            agent_idx: i,
            username: format!("c2_agent_{i}"),
            password: "pw123456".into(),
            char_name: format!("接班侠{i}"),
            class_id: cls,
            initial_map: "M01".into(),
        };
        let (o, h, s) = (opts.clone(), hooks.clone(), stop_rx.clone());
        handles.push(tokio::spawn(async move {
            run_agent_daily_squad(spec, o, h, s, None).await
        }));
    }

    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    let mut leader_dropped = false;
    while tokio::time::Instant::now() < deadline {
        if let Ok(ServerMsg::PartySnapshot(Some(snap))) =
            old_ldr.recv_timeout(Duration::from_millis(400)).await
        {
            if snap.members.len() == 4 {
                old_ldr.abort_immediately();
                leader_dropped = true;
                break;
            }
        }
    }
    assert!(leader_dropped, "3 Agents must join old_ldr before abrupt leader disconnect");

    let mut outs = Vec::new();
    for h in handles {
        outs.push(h.await.unwrap());
    }
    for out in &outs {
        assert_eq!(
            out.final_phase,
            DailySquadPhase::Completed,
            "C2 agent {} must finish remaining queue after leader handover: {:?}",
            out.name,
            out
        );
    }
    let snap = collector.snapshot(&outs, 1_000);
    assert!(snap.leader_handovers >= 1, "expected leader_handovers >= 1: {:?}", snap);
    gw.shutdown();
}
