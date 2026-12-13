use std::time::Duration;

use game_data::{ClassId, FormationPos, PartyEffectKind};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    ClientMsg, GameErrorCode, PartyCommand, PartyGoalTag, PartyMemberStatus, PartySnapshot,
    ServerMsg,
};
use tokio::time::timeout;

async fn spawn_user(
    addr: std::net::SocketAddr,
    user: &str,
    name: &str,
    class_id: ClassId,
) -> (WsBinaryClient, u64) {
    let mut ws = WsBinaryClient::connect(addr).await.expect("ws connect");
    ws.send_msg(&ClientMsg::Register {
        username: user.into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    let _ = ws.recv_msg().await.unwrap();
    ws.send_msg(&ClientMsg::CreateChar {
        name: name.into(),
        class_id,
    })
    .await
    .unwrap();
    let char_id = match ws.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(c) => c.char_id,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };
    ws.send_msg(&ClientMsg::EnterMap {
        map_id: "M01".into(),
    })
    .await
    .unwrap();
    let _ = recv_until(&mut ws, |m| matches!(m, ServerMsg::MapEntered { .. })).await;
    (ws, char_id)
}

async fn recv_until<F>(ws: &mut WsBinaryClient, pred: F) -> ServerMsg
where
    F: Fn(&ServerMsg) -> bool,
{
    timeout(Duration::from_secs(3), async {
        loop {
            let msg = ws.recv_msg().await.expect("ws recv");
            if pred(&msg) {
                return msg;
            }
        }
    })
    .await
    .expect("timed out waiting for expected ServerMsg")
}

async fn recv_party_snap(ws: &mut WsBinaryClient) -> Option<PartySnapshot> {
    match recv_until(ws, |m| matches!(m, ServerMsg::PartySnapshot(_))).await {
        ServerMsg::PartySnapshot(s) => s,
        _ => unreachable!(),
    }
}

#[tokio::test]
async fn five_member_party_snake_follow_cross_map_away_return_lock_and_preset_persistence() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start gateway");
    let addr = gw.local_addr;

    let (mut c1, id1) = spawn_user(addr, "p_u1", "队长剑仙", ClassId::Tianjian).await;
    let (mut c2, id2) = spawn_user(addr, "p_u2", "封系二号", ClassId::Lingxu).await;
    let (mut c3, id3) = spawn_user(addr, "p_u3", "法系三号", ClassId::Xuanlei).await;
    let (mut c4, id4) = spawn_user(addr, "p_u4", "济世四号", ClassId::Jishi).await;
    let (mut c5, id5) = spawn_user(addr, "p_u5", "天剑五号", ClassId::Tianjian).await;
    let (mut c6, _id6) = spawn_user(addr, "p_u6", "第六路人", ClassId::Xuanlei).await;

    // 1. Leader creates party (auto_approve = false); default slot is Balanced
    c1.send_msg(&ClientMsg::Party(PartyCommand::Create {
        goal_tag: PartyGoalTag::FivePeaks,
        auto_approve: false,
    }))
    .await
    .unwrap();
    let snap = recv_party_snap(&mut c1).await.expect("party created");
    let party_id = snap.party_id;
    assert_eq!(snap.leader_char_id, id1);
    assert_eq!(snap.members.len(), 1);
    assert_eq!(snap.members[0].effect, PartyEffectKind::Balanced);

    // Invite member 2 & accept
    c1.send_msg(&ClientMsg::Party(PartyCommand::Invite {
        target_char_id: id2,
    }))
    .await
    .unwrap();
    let inv = recv_until(&mut c2, |m| matches!(m, ServerMsg::PartyInviteReceived(_))).await;
    assert!(matches!(inv, ServerMsg::PartyInviteReceived(v) if v.party_id == party_id));
    c2.send_msg(&ClientMsg::Party(PartyCommand::RespondInvite {
        party_id,
        accept: true,
    }))
    .await
    .unwrap();
    let snap2 = recv_party_snap(&mut c2).await.unwrap();
    assert_eq!(snap2.members.len(), 2);

    // Members 3, 4, 5 apply and leader approves -> 5/5 full party
    for (client, cid) in [(&mut c3, id3), (&mut c4, id4), (&mut c5, id5)] {
        client
            .send_msg(&ClientMsg::Party(PartyCommand::Apply { party_id }))
            .await
            .unwrap();
        let _ = recv_until(&mut c1, |m| {
            matches!(m, ServerMsg::PartySnapshot(Some(s)) if s.pending_applications.iter().any(|a| a.char_id == cid))
        })
        .await;
        c1.send_msg(&ClientMsg::Party(PartyCommand::ApproveApplication {
            char_id: cid,
            accept: true,
        }))
        .await
        .unwrap();
        let _ = recv_until(&mut c1, |m| {
            matches!(m, ServerMsg::PartySnapshot(Some(s)) if s.members.iter().any(|x| x.char_id == cid))
        })
        .await;
    }

    // 6th player application MUST be rejected with PartyFull
    c6.send_msg(&ClientMsg::Party(PartyCommand::Apply { party_id }))
        .await
        .unwrap();
    let err6 = recv_until(&mut c6, |m| matches!(m, ServerMsg::Error { .. })).await;
    assert!(matches!(
        err6,
        ServerMsg::Error {
            code: GameErrorCode::PartyFull,
            ..
        }
    ));

    // All 5 members start Balanced
    c1.send_msg(&ClientMsg::Party(PartyCommand::Query))
        .await
        .unwrap();
    let full_snap = recv_party_snap(&mut c1).await.unwrap();
    assert_eq!(full_snap.members.len(), 5);
    assert!(full_snap
        .members
        .iter()
        .all(|m| m.effect == PartyEffectKind::Balanced));

    // 2. Active follower CANNOT MoveTo or EnterMap independently
    c2.send_msg(&ClientMsg::MoveTo { x: 15, y: 15 })
        .await
        .unwrap();
    let move_err = recv_until(&mut c2, |m| matches!(m, ServerMsg::Error { .. })).await;
    assert!(matches!(
        move_err,
        ServerMsg::Error {
            code: GameErrorCode::PartyFollowerCannotMove,
            ..
        }
    ));
    c2.send_msg(&ClientMsg::EnterMap {
        map_id: "M02".into(),
    })
    .await
    .unwrap();
    let map_err = recv_until(&mut c2, |m| matches!(m, ServerMsg::Error { .. })).await;
    assert!(matches!(
        map_err,
        ServerMsg::Error {
            code: GameErrorCode::PartyFollowerCannotMove,
            ..
        }
    ));

    // 3. Leader walks 10 steps -> 4 followers form exact non-overlapping snake trail!
    for step in 1..=10u16 {
        c1.send_msg(&ClientMsg::MoveTo {
            x: 10 + step,
            y: 10,
        })
        .await
        .unwrap();
        let _ = recv_until(&mut c1, |m| {
            matches!(m, ServerMsg::AoiSync { moved, .. } if moved.iter().any(|&(cid, x, _)| cid == id1 && x == 10 + step))
        })
        .await;
    }
    let coords: Vec<(u16, u16)> = [id1, id2, id3, id4, id5]
        .iter()
        .map(|&cid| {
            let (_, e) = gw.state.world.get_entity(cid).unwrap();
            (e.pos_x, e.pos_y)
        })
        .collect();
    assert_eq!(
        coords,
        vec![(20, 10), (19, 10), (18, 10), (17, 10), (16, 10)],
        "5-member party must form strict non-overlapping snake trail behind leader"
    );

    // 4. Member 5 sets Away ("暂离") -> can roam freely; leader switches map M01 -> M06
    c5.send_msg(&ClientMsg::Party(PartyCommand::SetAway))
        .await
        .unwrap();
    let _ = recv_until(&mut c5, |m| {
        matches!(m, ServerMsg::PartySnapshot(Some(s)) if s.members.iter().any(|x| x.char_id == id5 && x.status == PartyMemberStatus::Away))
    })
    .await;
    c5.send_msg(&ClientMsg::MoveTo { x: 25, y: 25 })
        .await
        .unwrap();
    let _ = recv_until(&mut c5, |m| {
        matches!(m, ServerMsg::AoiSync { moved, .. } if moved.iter().any(|&(cid, x, y)| cid == id5 && x == 25 && y == 25))
    })
    .await;

    c1.send_msg(&ClientMsg::EnterMap {
        map_id: "M06".into(),
    })
    .await
    .unwrap();
    let _ = recv_until(&mut c1, |m| matches!(m, ServerMsg::MapEntered { map_id, .. } if map_id == "M06")).await;
    let _ = recv_until(&mut c2, |m| matches!(m, ServerMsg::MapEntered { map_id, .. } if map_id == "M06")).await;
    let _ = recv_until(&mut c3, |m| matches!(m, ServerMsg::MapEntered { map_id, .. } if map_id == "M06")).await;
    let _ = recv_until(&mut c4, |m| matches!(m, ServerMsg::MapEntered { map_id, .. } if map_id == "M06")).await;

    // Leader + followers 2/3/4 are on M06 while Away member 5 remains on M01
    for cid in [id1, id2, id3, id4] {
        assert_eq!(gw.state.world.get_entity(cid).unwrap().0, "M06");
    }
    assert_eq!(gw.state.world.get_entity(id5).unwrap().0, "M01");

    // Member 5 clicks ReturnToParty ("归队") -> auto-transfers cross-map to M06 & resumes Following!
    c5.send_msg(&ClientMsg::Party(PartyCommand::ReturnToParty))
        .await
        .unwrap();
    let _ = recv_until(&mut c5, |m| matches!(m, ServerMsg::MapEntered { map_id, .. } if map_id == "M06")).await;
    let _ = recv_until(&mut c5, |m| {
        matches!(m, ServerMsg::PartySnapshot(Some(s)) if s.members.iter().any(|x| x.char_id == id5 && x.status == PartyMemberStatus::Following))
    })
    .await;
    assert_eq!(gw.state.world.get_entity(id5).unwrap().0, "M06");

    // 5. Free formation placement, 5-effect editing & battle lock guard
    c1.send_msg(&ClientMsg::Party(PartyCommand::SetMemberPosition {
        member_char_id: id1,
        pos: FormationPos::new(2, 0),
    }))
    .await
    .unwrap();
    let _ = recv_until(&mut c1, |m| {
        matches!(m, ServerMsg::PartySnapshot(Some(s)) if s.members[0].formation_pos == FormationPos::new(2, 0))
    })
    .await;
    c1.send_msg(&ClientMsg::Party(PartyCommand::ApplyEffectToAll {
        effect: PartyEffectKind::Offense,
    }))
    .await
    .unwrap();
    let _ = recv_until(&mut c1, |m| {
        matches!(m, ServerMsg::PartySnapshot(Some(s)) if s.members.iter().all(|x| x.effect == PartyEffectKind::Offense))
    })
    .await;

    // Lock party in battle -> formation edit & disband MUST be rejected!
    gw.state.world.update_entity_flags(id1, None, Some(true), None);
    c1.send_msg(&ClientMsg::Party(PartyCommand::SetMemberEffect {
        member_char_id: id2,
        effect: PartyEffectKind::Speed,
    }))
    .await
    .unwrap();
    let lock_err = recv_until(&mut c1, |m| matches!(m, ServerMsg::Error { .. })).await;
    assert!(matches!(
        lock_err,
        ServerMsg::Error {
            code: GameErrorCode::PartyLockedInBattle,
            ..
        }
    ));
    c1.send_msg(&ClientMsg::Party(PartyCommand::Disband))
        .await
        .unwrap();
    let disband_err = recv_until(&mut c1, |m| matches!(m, ServerMsg::Error { .. })).await;
    assert!(matches!(
        disband_err,
        ServerMsg::Error {
            code: GameErrorCode::PartyLockedInBattle,
            ..
        }
    ));
    gw.state.world.update_entity_flags(id1, None, Some(false), None);

    // 6. Leader disconnects -> leadership automatically transfers to next online Following member (id2)
    drop(c1);
    let failover_snap = recv_until(&mut c2, |m| {
        matches!(m, ServerMsg::PartySnapshot(Some(s)) if s.leader_char_id == id2)
    })
    .await;
    assert!(matches!(
        failover_snap,
        ServerMsg::PartySnapshot(Some(s)) if s.leader_char_id == id2
    ));

    // New leader disbands; original leader reconnects and recreates party -> saved preset restored!
    c2.send_msg(&ClientMsg::Party(PartyCommand::Disband))
        .await
        .unwrap();
    let _ = recv_until(&mut c2, |m| matches!(m, ServerMsg::PartySnapshot(None))).await;

    let mut c1_re = WsBinaryClient::connect(addr).await.unwrap();
    c1_re
        .send_msg(&ClientMsg::Login {
            username: "p_u1".into(),
            password: "pw".into(),
        })
        .await
        .unwrap();
    let _ = recv_until(&mut c1_re, |m| matches!(m, ServerMsg::CharSnapshot(_))).await;
    c1_re
        .send_msg(&ClientMsg::EnterMap {
            map_id: "M01".into(),
        })
        .await
        .unwrap();
    let _ = recv_until(&mut c1_re, |m| matches!(m, ServerMsg::MapEntered { .. })).await;
    c1_re
        .send_msg(&ClientMsg::Party(PartyCommand::Create {
            goal_tag: PartyGoalTag::FreeRoam,
            auto_approve: true,
        }))
        .await
        .unwrap();
    let restored = recv_party_snap(&mut c1_re).await.unwrap();
    assert_eq!(restored.members[0].formation_pos, FormationPos::new(2, 0));
    assert_eq!(restored.members[0].effect, PartyEffectKind::Offense);

    gw.shutdown();
}
