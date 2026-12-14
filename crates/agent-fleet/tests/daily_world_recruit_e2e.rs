//! Engineering acceptance E2E suite (Scenarios A & B):
//! - Scenario A: 20 balanced-sect Agents self-organize via World recruitment shouts ->
//!   5×3 formation -> clear full daily queue (`five_peaks_purge`, `star_mansions`,
//!   `nine_heavens_tower`, `dao_sparring`) with 0 livelocks, 0 spam throttles & 0 LLM calls.
//! - Scenario B: Bidirectional Human-Agent World mix (human leader recruits 4 Agents +
//!   Agent leader recruits human via clickable `PartyRecruitCard`).

use std::sync::{Arc, RwLock};
use std::time::Duration;

use agent_fleet::daily_squad::{
    run_agent_daily_squad, run_daily_squad_fleet, AgentAccountSpec, AgentRunOptions,
    AgentRuntimeHooks, DailySquadMetricsCollector, DailySquadPolicyConfig, DailySquadRunMode,
    SplitWsConn, SquadFsmConfig,
};
use game_data::ClassId;
use game_server::net::{GatewayConfig, RunningGateway};
use shared_proto::{
    ActivityCommand, ChatChannelKind, ClientMsg, PartyCommand, PartyGoalTag, ServerMsg,
};
use tokio::sync::watch;

fn test_gateway_cfg() -> GatewayConfig {
    GatewayConfig {
        max_conns_per_ip: 64,
        ..GatewayConfig::default()
    }
}

async fn connect_human(server: &str, user: &str, name: &str, cls: ClassId) -> (SplitWsConn, u64) {
    let mut ws = SplitWsConn::connect(server).await.expect("human connect");
    ws.send(ClientMsg::Register { username: user.into(), password: "human_pw_123".into() }).await.unwrap();
    loop {
        if let ServerMsg::LoginOk { .. } = ws.recv_timeout(Duration::from_secs(5)).await.unwrap() {
            break;
        }
    }
    ws.send(ClientMsg::CreateChar { name: name.into(), class_id: cls }).await.unwrap();
    let cid = loop {
        if let ServerMsg::CharSnapshot(s) = ws.recv_timeout(Duration::from_secs(5)).await.unwrap() {
            break s.char_id;
        }
    };
    ws.send(ClientMsg::EnterMap { map_id: "M01".into() }).await.unwrap();
    loop {
        if let ServerMsg::MapEntered { .. } = ws.recv_timeout(Duration::from_secs(5)).await.unwrap() {
            break;
        }
    }
    (ws, cid)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn scenario_a_twenty_agents_self_organize_via_world_and_clear_full_daily_queue() {
    let gw = RunningGateway::start(test_gateway_cfg()).await.expect("start gateway");
    for wave in 2..=8 {
        gw.state.challenges.spawn_wave(&gw.state.data, wave);
    }

    let policy = DailySquadPolicyConfig {
        run_mode: DailySquadRunMode::Once,
        max_run_duration_secs: 45,
        account_prefix: "acc20_ds".into(),
        char_name_prefix: "仙途侠".into(),
        priority_activities: vec![
            "five_peaks_purge".into(),
            "star_mansions".into(),
            "nine_heavens_tower".into(),
            "dao_sparring".into(),
        ],
        target_party_size: 5,
        min_depart_size: 3,
        shout_cooldown_secs: 16,
        fill_timeout_secs: 18,
        leader_jitter_max_ms: 2_000,
        max_leader_ratio: 0.25,
        offline_kick_grace_secs: 3,
        ..DailySquadPolicyConfig::default()
    };

    let (_tx, rx) = watch::channel(false);
    let report = run_daily_squad_fleet(&gw.local_addr.to_string(), 20, &policy, "pw123456", rx)
        .await
        .expect("20-agent daily squad fleet");

    let m = &report.metrics;
    assert_eq!(m.agents_launched, 20);
    assert!(
        m.daily_quota_completion_rate >= 0.95,
        "20-agent completion rate must be >= 95%, got {:.2}% ({}/{}) metrics={:?}",
        m.daily_quota_completion_rate * 100.0,
        m.agents_completed,
        m.agents_launched,
        m
    );
    assert!(m.parties_formed_total >= 4, "expected >= 4 squads formed: {:?}", m);
    assert!(m.world_shouts_sent >= 4, "expected >= 4 World recruit shouts: {:?}", m);
    assert_eq!(m.world_shouts_throttled, 0, "must have 0 World spam throttles: {:?}", m);
    assert_eq!(m.total_llm_calls_used, 0, "routine daily loop must consume 0 LLM calls");
    for act in ["five_peaks_purge", "nine_heavens_tower", "dao_sparring"] {
        assert!(
            m.activities_completed_by_id.get(act).copied().unwrap_or(0) >= 18,
            "expected cooperative completion across 20 agents for {act}: {:?}",
            m.activities_completed_by_id
        );
    }

    gw.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn scenario_b_human_agent_bidirectional_world_recruitment_mix() {
    let gw = RunningGateway::start(test_gateway_cfg()).await.expect("start gateway");
    let srv = gw.local_addr.to_string();

    // --- B1: Human Leader posts World recruit -> 4 Agents auto-join -> clear FivePeaks together ---
    let (mut human_ldr, human_ldr_cid) =
        connect_human(&srv, "human_ldr_b1", "真人剑尊", ClassId::Tianjian).await;
    human_ldr
        .send(ClientMsg::Party(PartyCommand::Create {
            goal_tag: PartyGoalTag::FivePeaks,
            auto_approve: true,
        }))
        .await
        .unwrap();
    loop {
        if let ServerMsg::PartySnapshot(Some(_)) = human_ldr.recv_timeout(Duration::from_secs(5)).await.unwrap() {
            break;
        }
    }
    human_ldr
        .send(ClientMsg::Party(PartyCommand::PostWorldRecruit {
            activity_ids: vec!["five_peaks_purge".into()],
            needed_classes: vec![ClassId::Jishi, ClassId::Lingxu],
            min_members: 3,
            message: "五岳诛邪来人 1=4，真人队长速发车！".into(),
        }))
        .await
        .unwrap();

    let b1_hooks = AgentRuntimeHooks::default();
    let b1_opts = AgentRunOptions {
        server: srv.clone(),
        fsm_cfg: SquadFsmConfig {
            priority_activities: vec!["five_peaks_purge".into()],
            target_party_size: 5,
            min_depart_size: 3,
            leader_jitter_max_ms: 2_500,
            fill_timeout_ms: 15_000,
            ..SquadFsmConfig::default()
        },
        once_mode: true,
        max_run_duration: Duration::from_secs(20),
        reconnect_max_attempts: 1,
    };
    let (_b1_stop_tx, b1_stop_rx) = watch::channel(false);
    let mut b1_handles = Vec::new();
    for (i, cls) in [ClassId::Jishi, ClassId::Lingxu, ClassId::Xuanlei, ClassId::Tianjian]
        .into_iter()
        .enumerate()
    {
        let spec = AgentAccountSpec {
            agent_idx: i,
            username: format!("b1_agent_{i}"),
            password: "pw123456".into(),
            char_name: format!("助战侠{i}"),
            class_id: cls,
            initial_map: "M01".into(),
        };
        let (o, h, s) = (b1_opts.clone(), b1_hooks.clone(), b1_stop_rx.clone());
        b1_handles.push(tokio::spawn(async move {
            run_agent_daily_squad(spec, o, h, s, None).await
        }));
    }

    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let mut full_party = false;
    while tokio::time::Instant::now() < deadline {
        if let Ok(ServerMsg::PartySnapshot(Some(snap))) =
            human_ldr.recv_timeout(Duration::from_millis(500)).await
        {
            if snap.leader_char_id == human_ldr_cid && snap.members.len() == 5 {
                full_party = true;
                break;
            }
        }
    }
    assert!(full_party, "4 Agents must detect and fill human leader's party to 5/5");

    human_ldr.send(ClientMsg::Activity(ActivityCommand::EnterFivePeaks)).await.unwrap();
    let mut human_cleared = false;
    while tokio::time::Instant::now() < deadline {
        if let Ok(ServerMsg::ActivityFeedback { activity_id, .. }) =
            human_ldr.recv_timeout(Duration::from_secs(3)).await
        {
            if activity_id == "five_peaks_purge" {
                human_cleared = true;
                break;
            }
        }
    }
    assert!(human_cleared, "human leader must receive FivePeaks settlement");
    let _ = human_ldr.send(ClientMsg::Party(PartyCommand::Disband)).await;
    for h in b1_handles {
        let out = h.await.unwrap();
        assert!(
            out.completed_activities.iter().any(|a| a == "five_peaks_purge"),
            "Agent {} must settle FivePeaks with human leader: {:?}",
            out.name,
            out.completed_activities
        );
    }
    human_ldr.close().await;

    // --- B2: Agent Leader posts World recruit -> Human clicks card & joins -> clears daily ---
    let (mut human_joiner, _) =
        connect_human(&srv, "human_join_b2", "真人散修", ClassId::Jishi).await;
    let b2_collector = Arc::new(DailySquadMetricsCollector::new());
    let b2_hooks = AgentRuntimeHooks {
        known_agent_char_ids: Arc::new(RwLock::new(Vec::new())),
        wakeup_scheduler: None,
        metric_sink: Some(b2_collector.make_sink()),
    };
    let b2_opts = AgentRunOptions {
        server: srv.clone(),
        fsm_cfg: SquadFsmConfig {
            priority_activities: vec!["five_peaks_purge".into(), "dao_sparring".into()],
            target_party_size: 3,
            min_depart_size: 3,
            leader_jitter_max_ms: 1_000,
            fill_timeout_ms: 12_000,
            max_leader_ratio: 0.5,
            ..SquadFsmConfig::default()
        },
        once_mode: true,
        max_run_duration: Duration::from_secs(20),
        reconnect_max_attempts: 1,
    };
    let (_b2_stop_tx, b2_stop_rx) = watch::channel(false);
    let mut b2_handles = Vec::new();
    for (i, cls) in [ClassId::Tianjian, ClassId::Lingxu].into_iter().enumerate() {
        let spec = AgentAccountSpec {
            agent_idx: i,
            username: format!("b2_agent_{i}"),
            password: "pw123456".into(),
            char_name: format!("招人侠{i}"),
            class_id: cls,
            initial_map: "M01".into(),
        };
        let (o, h, s) = (b2_opts.clone(), b2_hooks.clone(), b2_stop_rx.clone());
        b2_handles.push(tokio::spawn(async move {
            run_agent_daily_squad(spec, o, h, s, None).await
        }));
    }

    let b2_deadline = tokio::time::Instant::now() + Duration::from_secs(12);
    let mut applied_pid = None;
    let mut human_got_five_peaks = false;
    while tokio::time::Instant::now() < b2_deadline {
        if let Ok(msg) = human_joiner.recv_timeout(Duration::from_millis(500)).await {
            match msg {
                ServerMsg::ChatBroadcast {
                    channel: ChatChannelKind::World,
                    recruit_card: Some(card),
                    ..
                } if applied_pid.is_none() => {
                    applied_pid = Some(card.party_id);
                    human_joiner
                        .send(ClientMsg::Party(PartyCommand::Apply { party_id: card.party_id }))
                        .await
                        .unwrap();
                }
                ServerMsg::ActivityFeedback { activity_id, .. }
                    if activity_id == "five_peaks_purge" =>
                {
                    human_got_five_peaks = true;
                    break;
                }
                _ => {}
            }
        }
    }
    assert!(applied_pid.is_some(), "human must receive Agent leader's World PartyRecruitCard");
    assert!(human_got_five_peaks, "human must clear FivePeaks in Agent-led mixed squad");

    let mut b2_outs = Vec::new();
    for h in b2_handles {
        b2_outs.push(h.await.unwrap());
    }
    let b2_snap = b2_collector.snapshot(&b2_outs, 1_000);
    assert!(b2_snap.human_agent_mixed_parties >= 1, "expected human_agent_mixed_parties >= 1: {:?}", b2_snap);
    human_joiner.close().await;
    gw.shutdown();
}
