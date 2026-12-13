use std::time::Duration;

use game_data::ClassId;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    BattleSide, ClientMsg, GameErrorCode, PartyCommand, PartyGoalTag, ServerMsg, UnitRef,
};
use tokio::time::timeout;

async fn recv_until<F>(ws: &mut WsBinaryClient, pred: F) -> ServerMsg
where
    F: Fn(&ServerMsg) -> bool,
{
    timeout(Duration::from_secs(4), async {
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

async fn assert_no_mark_leak(ws: &mut WsBinaryClient) {
    let probe = timeout(Duration::from_millis(220), async {
        loop {
            let msg = ws.recv_msg().await.expect("ws recv");
            if matches!(msg, ServerMsg::BattleCommandMarkUpdated { .. }) {
                return Some(msg);
            }
        }
    })
    .await;
    if let Ok(Some(leaked)) = probe {
        panic!("CROSS-SIDE LEAK DETECTED: opponent received {leaked:?}");
    }
}

async fn spawn_on_map(
    addr: std::net::SocketAddr,
    user: &str,
    name: &str,
    class_id: ClassId,
    map_id: &str,
) -> (WsBinaryClient, u64) {
    let mut ws = WsBinaryClient::connect(addr).await.expect("connect");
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
    let cid = match ws.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(c) => c.char_id,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };
    ws.send_msg(&ClientMsg::EnterMap {
        map_id: map_id.into(),
    })
    .await
    .unwrap();
    let _ = recv_until(&mut ws, |m| matches!(m, ServerMsg::MapEntered { .. })).await;
    (ws, cid)
}

#[tokio::test]
async fn team_command_marks_broadcast_strictly_within_side_and_enforce_deputy_auth() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("gateway");
    let addr = gw.local_addr;

    // TeamA: a1 (leader) + a2 (teammate); TeamB: b1 (opponent) on PVP map M06
    let (mut a1, _a1_id) = spawn_on_map(addr, "cmd_a1", "青云队长", ClassId::Tianjian, "M06").await;
    let (mut a2, a2_id) = spawn_on_map(addr, "cmd_a2", "灵虚队员", ClassId::Lingxu, "M06").await;
    let (mut b1, b1_id) = spawn_on_map(addr, "cmd_b1", "玄雷敌手", ClassId::Xuanlei, "M06").await;

    // Form a 2-person party for TeamA so a1 & a2 enter PVP battle together
    a1.send_msg(&ClientMsg::Party(PartyCommand::Create {
        goal_tag: PartyGoalTag::WildPvp,
        auto_approve: true,
    }))
    .await
    .unwrap();
    let party_id = match recv_until(&mut a1, |m| matches!(m, ServerMsg::PartySnapshot(Some(_)))).await {
        ServerMsg::PartySnapshot(Some(p)) => p.party_id,
        _ => unreachable!(),
    };
    a2.send_msg(&ClientMsg::Party(PartyCommand::Apply { party_id }))
        .await
        .unwrap();
    let _ = recv_until(&mut a2, |m| matches!(m, ServerMsg::PartySnapshot(Some(_)))).await;

    // Initiate Wild PVP against b1
    a1.send_msg(&ClientMsg::InitiatePvp {
        target_char_id: b1_id,
    })
    .await
    .unwrap();
    let battle_id = match recv_until(&mut a1, |m| matches!(m, ServerMsg::BattleStart(_))).await {
        ServerMsg::BattleStart(snap) => snap.battle_id,
        _ => unreachable!(),
    };
    let _ = recv_until(&mut a2, |m| matches!(m, ServerMsg::BattleStart(_))).await;
    let _ = recv_until(&mut b1, |m| matches!(m, ServerMsg::BattleStart(_))).await;

    let enemy_b1_ref = UnitRef {
        side: BattleSide::TeamB,
        slot: 0,
    };

    // 1. Non-deputy teammate a2 CANNOT mark before leader authorization
    a2.send_msg(&ClientMsg::SetBattleCommandMark {
        battle_id,
        target: Some(enemy_b1_ref),
        mark_id: Some("focus".into()),
        custom_label: None,
    })
    .await
    .unwrap();
    let err = recv_until(&mut a2, |m| matches!(m, ServerMsg::Error { .. })).await;
    assert!(matches!(
        err,
        ServerMsg::Error {
            code: GameErrorCode::NotPartyLeader,
            ..
        }
    ));

    // 2. Leader a1 marks enemy B1 with "focus" -> BOTH a1 & a2 receive it, b1 NEVER receives it!
    a1.send_msg(&ClientMsg::SetBattleCommandMark {
        battle_id,
        target: Some(enemy_b1_ref),
        mark_id: Some("focus".into()),
        custom_label: None,
    })
    .await
    .unwrap();
    for ws in [&mut a1, &mut a2] {
        let m = recv_until(ws, |m| matches!(m, ServerMsg::BattleCommandMarkUpdated { .. })).await;
        match m {
            ServerMsg::BattleCommandMarkUpdated {
                battle_id: bid,
                side,
                marks,
                ..
            } => {
                assert_eq!(bid, battle_id);
                assert_eq!(side, BattleSide::TeamA);
                assert_eq!(marks.len(), 1);
                assert_eq!(marks[0].target, enemy_b1_ref);
                assert_eq!(marks[0].mark_id, "focus");
                assert!(!marks[0].persist_on_down);
            }
            _ => unreachable!(),
        }
    }
    assert_no_mark_leak(&mut b1).await;

    // 3. Leader a1 authorizes a2 as deputy commander -> a2 sets persistent "camp" (守尸) & custom 4-char tag
    a1.send_msg(&ClientMsg::SetBattleDeputyCommander {
        battle_id,
        deputy_char_id: a2_id,
        authorized: true,
    })
    .await
    .unwrap();
    let _ = recv_until(&mut a1, |m| matches!(m, ServerMsg::BattleCommandMarkUpdated { .. })).await;
    let _ = recv_until(&mut a2, |m| matches!(m, ServerMsg::BattleCommandMarkUpdated { .. })).await;

    a2.send_msg(&ClientMsg::SetBattleCommandMark {
        battle_id,
        target: Some(enemy_b1_ref),
        mark_id: Some("camp".into()),
        custom_label: Some("守尸别放过他".into()),
    })
    .await
    .unwrap();
    for ws in [&mut a1, &mut a2] {
        let m = recv_until(ws, |m| matches!(m, ServerMsg::BattleCommandMarkUpdated { .. })).await;
        match m {
            ServerMsg::BattleCommandMarkUpdated { marks, deputy_char_ids, .. } => {
                assert_eq!(deputy_char_ids, vec![a2_id]);
                assert_eq!(marks.len(), 1);
                assert_eq!(marks[0].mark_id, "camp");
                assert!(marks[0].persist_on_down, "camp mark must persist on downed unit");
                assert_eq!(marks[0].custom_label, "守尸别放", "custom label must truncate cleanly to 4 chars");
            }
            _ => unreachable!(),
        }
    }
    assert_no_mark_leak(&mut b1).await;

    // 4. Clear all TeamA marks -> TeamA sees empty list, TeamB still sees zero messages
    a1.send_msg(&ClientMsg::SetBattleCommandMark {
        battle_id,
        target: None,
        mark_id: None,
        custom_label: None,
    })
    .await
    .unwrap();
    for ws in [&mut a1, &mut a2] {
        let m = recv_until(ws, |m| matches!(m, ServerMsg::BattleCommandMarkUpdated { .. })).await;
        match m {
            ServerMsg::BattleCommandMarkUpdated { marks, .. } => assert!(marks.is_empty()),
            _ => unreachable!(),
        }
    }
    assert_no_mark_leak(&mut b1).await;
}
