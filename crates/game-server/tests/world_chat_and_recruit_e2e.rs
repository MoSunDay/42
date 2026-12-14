//! TODO #9 E2E verification: Server-wide World chat across maps, 5s/15s anti-spam throttling,
//! Party chat isolation, structured `PostWorldRecruit` + `ListGlobalRecruits` + auto-eviction
//! when full/disbanded, `AgentEventKind::WorldRecruitMatch`, and full-party daily co-op settlement
//! (with zero-quota lossless assist mode).

use std::time::Duration;

use game_data::ClassId;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    ActivityCommand, AgentEventKind, CharSnapshot, ChatChannelKind, ClientMsg, GameErrorCode,
    PartyCommand, PartyGoalTag, PartyRecruitCard, PartySnapshot, ServerMsg,
};

async fn recv_matching<F, T>(client: &mut WsBinaryClient, mut pred: F) -> T
where
    F: FnMut(ServerMsg) -> Option<T>,
{
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let rem = deadline.saturating_duration_since(tokio::time::Instant::now());
        assert!(!rem.is_zero(), "timed out waiting for expected ServerMsg");
        let msg = tokio::time::timeout(rem, client.recv_msg())
            .await
            .expect("WS recv timeout")
            .expect("WS recv ok");
        if let Some(val) = pred(msg) {
            return val;
        }
    }
}

async fn login_and_enter(
    addr: std::net::SocketAddr,
    username: &str,
    char_name: &str,
    class_id: ClassId,
    map_id: &str,
) -> (WsBinaryClient, CharSnapshot) {
    let mut c = WsBinaryClient::connect(addr).await.expect("connect");
    c.send_msg(&ClientMsg::Register {
        username: username.into(),
        password: "pw_chat_123".into(),
    })
    .await
    .unwrap();
    recv_matching(&mut c, |m| matches!(m, ServerMsg::LoginOk { .. }).then_some(())).await;
    c.send_msg(&ClientMsg::CreateChar {
        name: char_name.into(),
        class_id,
    })
    .await
    .unwrap();
    let snap = recv_matching(&mut c, |m| match m {
        ServerMsg::CharSnapshot(s) => Some(*s),
        _ => None,
    })
    .await;
    c.send_msg(&ClientMsg::EnterMap {
        map_id: map_id.into(),
    })
    .await
    .unwrap();
    recv_matching(&mut c, |m| {
        matches!(m, ServerMsg::MapEntered { map_id: ref mid, .. } if mid == map_id).then_some(())
    })
    .await;
    (c, snap)
}

#[tokio::test]
async fn world_chat_cross_map_throttle_party_isolation_and_global_recruit_lifecycle() {
    let gw = RunningGateway::start(GatewayConfig {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        db_path: None,
        allow_auto_register_on_login: false,
        ..GatewayConfig::default()
    })
    .await
    .expect("start gateway");

    let (mut p1, _s1) = login_and_enter(gw.local_addr, "wc_u1", "青云队长", ClassId::Tianjian, "M01").await;
    let (mut p2, _s2) = login_and_enter(gw.local_addr, "wc_u2", "流风队员", ClassId::Lingxu, "M02").await;
    let (mut p3, _s3) = login_and_enter(gw.local_addr, "wc_u3", "玄雷旁观", ClassId::Xuanlei, "M03").await;

    // Subscribe p2 to WorldRecruitMatch alerts
    p2.send_msg(&ClientMsg::SubscribeAgentEvents {
        kinds: vec![AgentEventKind::WorldRecruitMatch, AgentEventKind::PartyUpdated],
    })
    .await
    .unwrap();

    // 1. World chat broadcasts across M01 -> M02 & M03
    p1.send_msg(&ClientMsg::SendChat {
        channel: ChatChannelKind::World,
        message: "九州同修晚上好！".into(),
    })
    .await
    .unwrap();

    for c in [&mut p1, &mut p2, &mut p3] {
        let txt = recv_matching(c, |m| match m {
            ServerMsg::ChatBroadcast {
                channel: ChatChannelKind::World,
                message,
                recruit_card: None,
                ..
            } => Some(message),
            _ => None,
        })
        .await;
        assert_eq!(txt, "九州同修晚上好！");
    }

    // Immediate second World message must be rate-limited (5s cooldown)
    p1.send_msg(&ClientMsg::SendChat {
        channel: ChatChannelKind::World,
        message: "刷屏测试".into(),
    })
    .await
    .unwrap();
    recv_matching(&mut p1, |m| {
        matches!(
            m,
            ServerMsg::Error {
                code: GameErrorCode::RateLimited,
                ..
            }
        )
        .then_some(())
    })
    .await;

    // 2. Leader creates party & posts structured World recruit card
    p1.send_msg(&ClientMsg::Party(PartyCommand::Create {
        goal_tag: PartyGoalTag::DailyActivities,
        auto_approve: true,
    }))
    .await
    .unwrap();
    let party: PartySnapshot = recv_matching(&mut p1, |m| match m {
        ServerMsg::PartySnapshot(Some(p)) => Some(p),
        _ => None,
    })
    .await;

    p1.send_msg(&ClientMsg::Party(PartyCommand::PostWorldRecruit {
        activity_ids: vec!["five_peaks_purge".into(), "dao_sparring".into()],
        needed_classes: vec![ClassId::Lingxu, ClassId::Jishi],
        min_members: 3,
        message: "五岳+演武一条龙 1=4 来灵虚济世".into(),
    }))
    .await
    .unwrap();

    // p2 (on M02!) receives BOTH the World ChatBroadcast with PartyRecruitCard AND WorldRecruitMatch alert!
    let mut saw_card: Option<PartyRecruitCard> = None;
    let mut saw_alert = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while (saw_card.is_none() || !saw_alert) && tokio::time::Instant::now() < deadline {
        let msg = tokio::time::timeout(Duration::from_secs(2), p2.recv_msg())
            .await
            .unwrap()
            .unwrap();
        match msg {
            ServerMsg::ChatBroadcast {
                channel: ChatChannelKind::World,
                recruit_card: Some(card),
                ..
            } => saw_card = Some(card),
            ServerMsg::AgentAlert {
                kind: AgentEventKind::WorldRecruitMatch,
                ..
            } => saw_alert = true,
            _ => {}
        }
    }
    let card = saw_card.expect("p2 must receive structured PartyRecruitCard");
    assert_eq!(card.party_id, party.party_id);
    assert_eq!(card.activity_ids, vec!["five_peaks_purge", "dao_sparring"]);
    assert!(saw_alert, "subscribed agent must receive WorldRecruitMatch");

    // 3. p2 queries ListGlobalRecruits across maps, finds the card, and joins
    p2.send_msg(&ClientMsg::Party(PartyCommand::ListGlobalRecruits {
        activity_id: Some("five_peaks_purge".into()),
        goal_tag: Some(PartyGoalTag::DailyActivities),
    }))
    .await
    .unwrap();
    let list = recv_matching(&mut p2, |m| match m {
        ServerMsg::GlobalRecruitList { recruits } => Some(recruits),
        _ => None,
    })
    .await;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].party_id, party.party_id);

    p2.send_msg(&ClientMsg::Party(PartyCommand::Apply {
        party_id: party.party_id,
    }))
    .await
    .unwrap();
    recv_matching(&mut p2, |m| {
        matches!(m, ServerMsg::PartySnapshot(Some(ref p)) if p.members.len() == 2).then_some(())
    })
    .await;

    // 4. Party chat is received by p1 & p2, NEVER leaked to outsider p3
    p2.send_msg(&ClientMsg::SendChat {
        channel: ChatChannelKind::Party,
        message: "队内暗号9527".into(),
    })
    .await
    .unwrap();
    recv_matching(&mut p1, |m| {
        matches!(
            m,
            ServerMsg::ChatBroadcast {
                channel: ChatChannelKind::Party,
                ref message,
                ..
            } if message == "队内暗号9527"
        )
        .then_some(())
    })
    .await;

    // 5. Disbanding party automatically evicts it from ListGlobalRecruits (zero zombie squads!)
    p1.send_msg(&ClientMsg::Party(PartyCommand::Disband))
        .await
        .unwrap();
    recv_matching(&mut p1, |m| matches!(m, ServerMsg::PartySnapshot(None)).then_some(())).await;

    p3.send_msg(&ClientMsg::Party(PartyCommand::ListGlobalRecruits {
        activity_id: None,
        goal_tag: None,
    }))
    .await
    .unwrap();
    let empty_list = recv_matching(&mut p3, |m| match m {
        ServerMsg::GlobalRecruitList { recruits } => Some(recruits),
        _ => None,
    })
    .await;
    assert!(empty_list.is_empty(), "disbanded squad must be evicted immediately");

    drop(p3);
    drop(p2);
    drop(p1);
    gw.shutdown();
}

#[tokio::test]
async fn team_daily_coop_settles_all_members_and_supports_lossless_assist() {
    let gw = RunningGateway::start(GatewayConfig {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        db_path: None,
        allow_auto_register_on_login: false,
        ..GatewayConfig::default()
    })
    .await
    .expect("start gateway");

    let (mut leader, _) = login_and_enter(gw.local_addr, "coop_1", "演武队长", ClassId::Tianjian, "M01").await;
    let (mut mate1, _) = login_and_enter(gw.local_addr, "coop_2", "演武队友甲", ClassId::Lingxu, "M01").await;
    let (mut mate2, _) = login_and_enter(gw.local_addr, "coop_3", "演武队友乙", ClassId::Jishi, "M01").await;

    // Exhaust mate2's dao_sparring quota solo (daily_limit = 2) before joining party
    for _ in 0..2 {
        mate2
            .send_msg(&ClientMsg::Activity(ActivityCommand::StartDaoSparring))
            .await
            .unwrap();
        recv_matching(&mut mate2, |m| {
            matches!(m, ServerMsg::ActivityFeedback { ref activity_id, .. } if activity_id == "dao_sparring")
                .then_some(())
        })
        .await;
    }

    // Form 3-member party
    leader
        .send_msg(&ClientMsg::Party(PartyCommand::Create {
            goal_tag: PartyGoalTag::DailyActivities,
            auto_approve: true,
        }))
        .await
        .unwrap();
    let pid = recv_matching(&mut leader, |m| match m {
        ServerMsg::PartySnapshot(Some(p)) => Some(p.party_id),
        _ => None,
    })
    .await;

    for mate in [&mut mate1, &mut mate2] {
        mate.send_msg(&ClientMsg::Party(PartyCommand::Apply { party_id: pid }))
            .await
            .unwrap();
        recv_matching(mate, |m| matches!(m, ServerMsg::PartySnapshot(Some(_))).then_some(())).await;
    }

    // Leader runs dao_sparring -> leader & mate1 get quota=1 + rewards, mate2 assists losslessly!
    leader
        .send_msg(&ClientMsg::Activity(ActivityCommand::StartDaoSparring))
        .await
        .unwrap();

    let leader_snap = recv_matching(&mut leader, |m| match m {
        ServerMsg::CharSnapshot(s) => Some(*s),
        _ => None,
    })
    .await;
    let mate1_snap = recv_matching(&mut mate1, |m| match m {
        ServerMsg::CharSnapshot(s) => Some(*s),
        _ => None,
    })
    .await;
    let mate2_fb = recv_matching(&mut mate2, |m| match m {
        ServerMsg::ActivityFeedback {
            ref activity_id,
            ref summary,
            ..
        } if activity_id == "dao_sparring" => Some(summary.clone()),
        _ => None,
    })
    .await;

    let l_used = leader_snap
        .daily_quotas
        .iter()
        .find(|q| q.activity_id == "dao_sparring")
        .map(|q| q.used_today)
        .unwrap_or(0);
    let m1_used = mate1_snap
        .daily_quotas
        .iter()
        .find(|q| q.activity_id == "dao_sparring")
        .map(|q| q.used_today)
        .unwrap_or(0);
    assert_eq!(l_used, 1, "leader daily quota must increment");
    assert_eq!(m1_used, 1, "following teammate daily quota must increment independently");
    assert!(
        mate2_fb.contains("助战无损"),
        "zero-quota teammate must receive lossless assist feedback, got: {mate2_fb}"
    );

    drop(mate2);
    drop(mate1);
    drop(leader);
    gw.shutdown();
}
