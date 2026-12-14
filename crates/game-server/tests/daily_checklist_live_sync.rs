//! End-to-end WebSocket acceptance tests for live Daily Checklist (`日常清单`) server sync:
//! 1. Fresh `CharSnapshot.daily_quotas` & `OpenDialogue` report exact remaining charges (zero double-counting).
//! 2. Interactive PVE victory (`StartChallenge { interactive: true }`) consumes 1 daily quota, pushes
//!    refreshed `CharSnapshot` immediately, and enforces anti-infinite-farm once exhausted.
//! 3. `TaixuLabyrinth` via star dialogue & `SpiritConvoy` on `M06` push refreshed `CharSnapshot` immediately.
//! 4. Multi-day logical rollover resets daily counts and banks `taixu_labyrinth` up to `2`.

use game_data::{ChallengeStar, ClassId, DialogueChallengeKind};
use game_server::auth::AuthCharService;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    ActivityCommand, BattleSide, BattleSnapshot, ChallengeTierCommand, ChallengeTierServerEvent,
    CharSnapshot, ClientMsg, ServerMsg, TurnCommand, UnitRef,
};

async fn recv_non_aoi(c: &mut WsBinaryClient) -> ServerMsg {
    loop {
        let msg = c.recv_msg().await.unwrap();
        if !matches!(msg, ServerMsg::AoiSync { .. }) {
            return msg;
        }
    }
}

fn find_quota<'a>(snap: &'a CharSnapshot, id: &str) -> &'a shared_proto::DailyQuotaEntry {
    snap.daily_quotas
        .iter()
        .find(|q| q.activity_id == id)
        .unwrap_or_else(|| panic!("missing quota entry for {id}"))
}

async fn play_interactive_pve_to_victory(
    c: &mut WsBinaryClient,
    mut bsnap: BattleSnapshot,
) -> (Vec<String>, CharSnapshot) {
    let mut rewards = Vec::new();
    for _ in 0..30 {
        let target = bsnap
            .units
            .iter()
            .find(|u| u.unit_ref.side == BattleSide::TeamB && u.alive)
            .map(|u| u.unit_ref)
            .unwrap_or(UnitRef {
                side: BattleSide::TeamB,
                slot: 0,
            });
        c.send_msg(&ClientMsg::SubmitTurnCommand {
            battle_id: bsnap.battle_id,
            turn: bsnap.turn,
            char_cmd: TurnCommand::UseSkill {
                skill_id: "tianjian_triple_slash".into(),
                target,
            },
            pet_cmd: None,
        })
        .await
        .unwrap();

        loop {
            match recv_non_aoi(c).await {
                ServerMsg::TurnResolution { snapshot, .. } => {
                    bsnap = snapshot;
                    let any_b = bsnap
                        .units
                        .iter()
                        .any(|u| u.unit_ref.side == BattleSide::TeamB && u.alive);
                    let any_a = bsnap
                        .units
                        .iter()
                        .any(|u| u.unit_ref.side == BattleSide::TeamA && u.alive);
                    if any_a && any_b {
                        break;
                    }
                }
                ServerMsg::BattleEnd {
                    winner,
                    rewards_summary,
                    ..
                } => {
                    assert_eq!(winner, Some(BattleSide::TeamA), "expected TeamA victory");
                    rewards = rewards_summary;
                }
                ServerMsg::CharSnapshot(s) => {
                    return (rewards, *s);
                }
                ServerMsg::ChallengeTier(_) | ServerMsg::Life(_) => {}
                other => panic!("unexpected msg during interactive PVE: {other:?}"),
            }
        }
    }
    panic!("interactive PVE battle did not finish within 30 turns");
}

#[tokio::test]
async fn daily_checklist_server_sync_covers_dialogue_interactive_taixu_convoy_and_rollover() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    gw.state.daily.set_override_day(Some(500));

    let mut c = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    c.send_msg(&ClientMsg::Login {
        username: "daily_live_sync".into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    assert!(matches!(recv_non_aoi(&mut c).await, ServerMsg::LoginOk { .. }));

    c.send_msg(&ClientMsg::CreateChar {
        name: "日课真君".into(),
        class_id: ClassId::Tianjian,
    })
    .await
    .unwrap();
    let init_snap = match recv_non_aoi(&mut c).await {
        ServerMsg::CharSnapshot(s) => *s,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };
    assert_eq!(init_snap.daily_quotas.len(), 7);
    assert_eq!(find_quota(&init_snap, "dao_sparring").used_today, 0);
    assert_eq!(find_quota(&init_snap, "dao_sparring").banked_charges, 2);

    c.send_msg(&ClientMsg::EnterMap { map_id: "M01".into() }).await.unwrap();
    assert!(matches!(recv_non_aoi(&mut c).await, ServerMsg::MapEntered { .. }));

    // 1. OpenDialogue MUST report exact remaining_daily_quota == 2 (never double-counted as 4!)
    c.send_msg(&ClientMsg::ChallengeTier(ChallengeTierCommand::OpenDialogue {
        kind: DialogueChallengeKind::DaoSparring,
        map_id: "M01".into(),
        spawn_id: None,
        floor: None,
    }))
    .await
    .unwrap();
    match recv_non_aoi(&mut c).await {
        ServerMsg::ChallengeTier(ChallengeTierServerEvent::DialogueOffer(offer)) => {
            assert_eq!(offer.remaining_daily_quota, 2);
            assert_eq!(offer.daily_limit, 2);
        }
        other => panic!("expected DialogueOffer, got {other:?}"),
    }

    // 2. Win two interactive PVE DaoSparring runs -> consumes quota 0->1->2 and pushes CharSnapshot each time!
    let mut prev_silver = init_snap.silver;
    for expected_used in 1..=2u16 {
        c.send_msg(&ClientMsg::ChallengeTier(ChallengeTierCommand::StartChallenge {
            kind: DialogueChallengeKind::DaoSparring,
            star: Some(ChallengeStar::Star1WuMinus),
            map_id: "M01".into(),
            spawn_id: None,
            floor: None,
            interactive: true,
        }))
        .await
        .unwrap();
        let bsnap = loop {
            match recv_non_aoi(&mut c).await {
                ServerMsg::BattleStart(b) => break b,
                ServerMsg::ChallengeTier(_) => {}
                other => panic!("expected BattleStart, got {other:?}"),
            }
        };
        let (rewards, snap_after) = play_interactive_pve_to_victory(&mut c, bsnap).await;
        assert!(rewards.iter().any(|l| l.contains("日常进度")));
        assert!(snap_after.silver > prev_silver, "quota-backed victory must grant silver");
        prev_silver = snap_after.silver;
        let q = find_quota(&snap_after, "dao_sparring");
        assert_eq!(q.used_today, expected_used);
        assert_eq!(q.banked_charges, 2 - expected_used);
    }

    // 3. 3rd interactive PVE DaoSparring win -> exhausted quota grants ZERO extra silver (anti-infinite-farm)!
    c.send_msg(&ClientMsg::ChallengeTier(ChallengeTierCommand::StartChallenge {
        kind: DialogueChallengeKind::DaoSparring,
        star: Some(ChallengeStar::Star1WuMinus),
        map_id: "M01".into(),
        spawn_id: None,
        floor: None,
        interactive: true,
    }))
    .await
    .unwrap();
    let bsnap3 = loop {
        match recv_non_aoi(&mut c).await {
            ServerMsg::BattleStart(b) => break b,
            ServerMsg::ChallengeTier(_) => {}
            other => panic!("expected BattleStart #3, got {other:?}"),
        }
    };
    let (rewards3, snap3) = play_interactive_pve_to_victory(&mut c, bsnap3).await;
    assert!(rewards3.iter().any(|l| l.contains("奖励配额已满")));
    assert_eq!(snap3.silver, prev_silver, "exhausted interactive victory must not farm silver");
    assert_eq!(find_quota(&snap3, "dao_sparring").used_today, 2);
    assert_eq!(find_quota(&snap3, "dao_sparring").banked_charges, 0);

    // 4. TaixuLabyrinth via star dialogue immediately pushes refreshed CharSnapshot (`used_today=1, banked=0`)
    c.send_msg(&ClientMsg::ChallengeTier(ChallengeTierCommand::StartChallenge {
        kind: DialogueChallengeKind::TaixuLabyrinth,
        star: Some(ChallengeStar::Star1WuMinus),
        map_id: "M01".into(),
        spawn_id: None,
        floor: None,
        interactive: false,
    }))
    .await
    .unwrap();
    assert!(matches!(
        recv_non_aoi(&mut c).await,
        ServerMsg::ActivityFeedback { ref activity_id, .. } if activity_id == "taixu_labyrinth"
    ));
    let taixu_snap = match recv_non_aoi(&mut c).await {
        ServerMsg::CharSnapshot(s) => *s,
        other => panic!("expected refreshed CharSnapshot after Taixu entry, got {other:?}"),
    };
    assert_eq!(find_quota(&taixu_snap, "taixu_labyrinth").used_today, 1);
    assert_eq!(find_quota(&taixu_snap, "taixu_labyrinth").banked_charges, 0);

    // 5. SpiritConvoy on M06 immediately pushes refreshed CharSnapshot (`used_today=1, banked=2`)
    c.send_msg(&ClientMsg::EnterMap { map_id: "M06".into() }).await.unwrap();
    assert!(matches!(recv_non_aoi(&mut c).await, ServerMsg::MapEntered { .. }));
    c.send_msg(&ClientMsg::Activity(ActivityCommand::StartSpiritConvoy {
        map_id: "M06".into(),
    }))
    .await
    .unwrap();
    assert!(matches!(
        recv_non_aoi(&mut c).await,
        ServerMsg::ActivityFeedback { ref activity_id, .. } if activity_id == "spirit_convoy"
    ));
    let convoy_snap = match recv_non_aoi(&mut c).await {
        ServerMsg::CharSnapshot(s) => *s,
        other => panic!("expected refreshed CharSnapshot after SpiritConvoy start, got {other:?}"),
    };
    assert_eq!(find_quota(&convoy_snap, "spirit_convoy").used_today, 1);
    assert_eq!(find_quota(&convoy_snap, "spirit_convoy").banked_charges, 2);

    // 6. Rollover +2 days -> dao_sparring resets (0/2, banked=2) and taixu banks to 2/1!
    gw.state.daily.set_override_day(Some(502));
    let rolled = AuthCharService::build_char_snapshot_at_day(
        &gw.state.db,
        &gw.state.data,
        init_snap.char_id,
        502,
    )
    .unwrap();
    assert_eq!(find_quota(&rolled, "dao_sparring").used_today, 0);
    assert_eq!(find_quota(&rolled, "dao_sparring").banked_charges, 2);
    assert_eq!(find_quota(&rolled, "taixu_labyrinth").used_today, 0);
    assert_eq!(find_quota(&rolled, "taixu_labyrinth").banked_charges, 2);

    c.send_msg(&ClientMsg::EnterMap { map_id: "M01".into() }).await.unwrap();
    assert!(matches!(recv_non_aoi(&mut c).await, ServerMsg::MapEntered { .. }));
    c.send_msg(&ClientMsg::ChallengeTier(ChallengeTierCommand::OpenDialogue {
        kind: DialogueChallengeKind::TaixuLabyrinth,
        map_id: "M01".into(),
        spawn_id: None,
        floor: None,
    }))
    .await
    .unwrap();
    match recv_non_aoi(&mut c).await {
        ServerMsg::ChallengeTier(ChallengeTierServerEvent::DialogueOffer(offer)) => {
            assert_eq!(offer.remaining_daily_quota, 2);
            assert_eq!(offer.daily_limit, 1);
        }
        other => panic!("expected rolled DialogueOffer, got {other:?}"),
    }

    c.close().await;
    gw.shutdown();
}
