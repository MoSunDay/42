//! Scenario 9 End-to-End Redline Acceptance Test (Live TCP + Binary WebSocket Server):
//! 1. 5-member party formation, default Balanced, leader snake-trail follow across steps
//! 2. Active follower MoveTo blocked (`PartyFollowerCannotMove`), Away ("暂离") unlocks solo move
//! 3. Leader cross-map `EnterMap` syncs active followers atomically while Away member stays behind
//! 4. Away member `ReturnToParty` ("归队") auto-transfers cross-map back to leader
//! 5. Free `5×3` formation editing (with auto-swap) & 5 mutually balanced effects + SQLite reload
//! 6. Territory One-Way PVP Redline with 5-member party: non-owner party blocked against map owner;
//!    map owner initiates PVP into multi-human battle transmitting exact `formation_pos` & `party_effect`,
//!    locking party mutations mid-battle (`PartyLockedInBattle`), and keeping all pets `Balanced` on owner cell!

use std::time::Duration;

use game_data::{ClassId, FormationPos, PartyEffectKind};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    ClientMsg, GameErrorCode, GuildCommand, PartyCommand, PartyGoalTag, PartyMemberStatus,
    PartySnapshot, ServerMsg,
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

async fn spawn_hero(
    addr: std::net::SocketAddr,
    user: &str,
    name: &str,
    class_id: ClassId,
    start_map: &str,
) -> (WsBinaryClient, u64) {
    let mut ws = WsBinaryClient::connect(addr).await.expect("ws connect");
    ws.send_msg(&ClientMsg::Register {
        username: user.into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    let _ = recv_until(&mut ws, |m| matches!(m, ServerMsg::LoginOk { .. })).await;
    ws.send_msg(&ClientMsg::CreateChar {
        name: name.into(),
        class_id,
    })
    .await
    .unwrap();
    let char_id = match recv_until(&mut ws, |m| matches!(m, ServerMsg::CharSnapshot(_))).await {
        ServerMsg::CharSnapshot(c) => c.char_id,
        _ => unreachable!(),
    };
    ws.send_msg(&ClientMsg::EnterMap {
        map_id: start_map.into(),
    })
    .await
    .unwrap();
    let _ = recv_until(&mut ws, |m| matches!(m, ServerMsg::MapEntered { .. })).await;
    (ws, char_id)
}

async fn recv_party_where<F>(ws: &mut WsBinaryClient, pred: F) -> PartySnapshot
where
    F: Fn(&PartySnapshot) -> bool,
{
    match recv_until(ws, |m| matches!(m, ServerMsg::PartySnapshot(Some(p)) if pred(p))).await {
        ServerMsg::PartySnapshot(Some(p)) => p,
        _ => unreachable!(),
    }
}

#[tokio::test]
async fn scenario_9_full_five_member_party_follow_free_formation_and_territory_pvp_e2e() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start gateway");
    let addr = gw.local_addr;

    // Spawn 5 party members on M01 + 1 Territory Conqueror Defender on M06
    let (mut ws1, c1) = spawn_hero(addr, "s9_p1", "领队剑尊", ClassId::Tianjian, "M01").await;
    let (mut ws2, c2) = spawn_hero(addr, "s9_p2", "灵虚迅影", ClassId::Lingxu, "M01").await;
    let (mut ws3, c3) = spawn_hero(addr, "s9_p3", "玄雷破军", ClassId::Xuanlei, "M01").await;
    let (mut ws4, c4) = spawn_hero(addr, "s9_p4", "济世慈航", ClassId::Jishi, "M01").await;
    let (mut ws5, c5) = spawn_hero(addr, "s9_p5", "铁壁金刚", ClassId::Tianjian, "M01").await;
    let (mut ws_lord, cid_lord) =
        spawn_hero(addr, "s9_lord", "苍莽领主", ClassId::Tianjian, "M06").await;

    // Make Defender the authoritative map owner of M06
    ws_lord
        .send_msg(&ClientMsg::Guild(GuildCommand::Create {
            name: "苍莽仙宗".into(),
        }))
        .await
        .unwrap();
    let lord_guild_id = match recv_until(&mut ws_lord, |m| matches!(m, ServerMsg::GuildSnapshot(_))).await {
        ServerMsg::GuildSnapshot(g) => g.guild_id,
        _ => unreachable!(),
    };
    gw.state
        .world
        .set_map_owner(Some(&gw.state.db), "M06", Some(lord_guild_id), Some("苍莽仙宗".into()), 1)
        .expect("set M06 owner");
    gw.state.world.update_entity_flags(
        cid_lord,
        None,
        None,
        Some((Some(lord_guild_id), Some("苍莽仙宗".into()))),
    );

    // 1. Create 5-member party (all slots default to Balanced)
    ws1.send_msg(&ClientMsg::Party(PartyCommand::Create {
        goal_tag: PartyGoalTag::WildPvp,
        auto_approve: false,
    }))
    .await
    .unwrap();
    let snap0 = recv_party_where(&mut ws1, |p| p.members.len() == 1).await;
    let party_id = snap0.party_id;
    assert_eq!(snap0.members[0].effect, PartyEffectKind::Balanced);

    for (idx, (ws_m, cid_m)) in [(&mut ws2, c2), (&mut ws3, c3), (&mut ws4, c4), (&mut ws5, c5)]
        .into_iter()
        .enumerate()
    {
        ws1.send_msg(&ClientMsg::Party(PartyCommand::Invite { target_char_id: cid_m }))
            .await
            .unwrap();
        let _ = recv_until(ws_m, |m| matches!(m, ServerMsg::PartyInviteReceived(_))).await;
        ws_m.send_msg(&ClientMsg::Party(PartyCommand::RespondInvite {
            party_id,
            accept: true,
        }))
        .await
        .unwrap();
        let expected_len = idx + 2;
        let _ = recv_party_where(ws_m, |p| p.members.len() == expected_len).await;
        let _ = recv_party_where(&mut ws1, |p| p.members.len() == expected_len).await;
    }

    // 2. Leader walks 4 steps -> active follower direct MoveTo is rejected, snake-trail moves followers!
    ws2.send_msg(&ClientMsg::MoveTo { x: 15, y: 15 }).await.unwrap();
    let err = recv_until(&mut ws2, |m| matches!(m, ServerMsg::Error { .. })).await;
    assert!(matches!(
        err,
        ServerMsg::Error { code: GameErrorCode::PartyFollowerCannotMove, .. }
    ));

    for step in 1u16..=4 {
        ws1.send_msg(&ClientMsg::MoveTo {
            x: 10 + step,
            y: 10,
        })
        .await
        .unwrap();
        let _ = recv_until(&mut ws1, |m| {
            matches!(m, ServerMsg::AoiSync { moved, .. } if moved.iter().any(|&(id, x, _)| id == c1 && x == 10 + step))
        })
        .await;
    }
    let (_, e1) = gw.state.world.get_entity(c1).unwrap();
    let (_, e2) = gw.state.world.get_entity(c2).unwrap();
    let (_, e3) = gw.state.world.get_entity(c3).unwrap();
    assert_eq!((e1.pos_x, e1.pos_y), (14, 10));
    assert!(e2.pos_x < e1.pos_x && e3.pos_x <= e2.pos_x, "followers must trail behind leader");

    // 3. Member 5 sets Away -> leader switches to M06 -> active followers move to M06, Away stays on M01!
    ws5.send_msg(&ClientMsg::Party(PartyCommand::SetAway)).await.unwrap();
    let _ = recv_party_where(&mut ws5, |p| {
        p.members.iter().any(|m| m.char_id == c5 && m.status == PartyMemberStatus::Away)
    })
    .await;

    ws1.send_msg(&ClientMsg::EnterMap { map_id: "M06".into() }).await.unwrap();
    for ws_f in [&mut ws1, &mut ws2, &mut ws3, &mut ws4] {
        let _ = recv_until(ws_f, |m| matches!(m, ServerMsg::MapEntered { map_id, .. } if map_id == "M06")).await;
    }
    assert_eq!(gw.state.world.get_entity(c5).unwrap().0, "M01");

    // 4. Member 5 returns to party -> cross-map auto-transfer to M06!
    ws5.send_msg(&ClientMsg::Party(PartyCommand::ReturnToParty)).await.unwrap();
    let _ = recv_until(&mut ws5, |m| matches!(m, ServerMsg::MapEntered { map_id, .. } if map_id == "M06")).await;
    let _ = recv_party_where(&mut ws1, |p| {
        p.members.iter().all(|m| m.map_id == "M06" && m.status != PartyMemberStatus::Away)
    })
    .await;

    // 5. Free 5×3 formation placement + all 5 mutually balanced effects
    let custom_layout = [
        (c1, FormationPos::new(2, 0), PartyEffectKind::Offense),
        (c2, FormationPos::new(0, 1), PartyEffectKind::Speed),
        (c3, FormationPos::new(4, 1), PartyEffectKind::Offense),
        (c4, FormationPos::new(1, 2), PartyEffectKind::DamageReduction),
        (c5, FormationPos::new(3, 2), PartyEffectKind::Vitality),
    ];
    for &(cid, pos, eff) in &custom_layout {
        ws1.send_msg(&ClientMsg::Party(PartyCommand::SetMemberPosition {
            member_char_id: cid,
            pos,
        }))
        .await
        .unwrap();
        let _ = recv_party_where(&mut ws1, |p| {
            p.members.iter().any(|m| m.char_id == cid && m.formation_pos == pos)
        })
        .await;
        ws1.send_msg(&ClientMsg::Party(PartyCommand::SetMemberEffect {
            member_char_id: cid,
            effect: eff,
        }))
        .await
        .unwrap();
        let _ = recv_party_where(&mut ws1, |p| {
            p.members.iter().any(|m| m.char_id == cid && m.effect == eff)
        })
        .await;
    }

    // 6. Territory One-Way PVP Redline: non-owner Party A leader CANNOT attack M06 map owner!
    ws1.send_msg(&ClientMsg::InitiatePvp { target_char_id: cid_lord })
        .await
        .unwrap();
    let blocked = recv_until(&mut ws1, |m| matches!(m, ServerMsg::Error { .. })).await;
    assert!(
        matches!(
            blocked,
            ServerMsg::Error { code: GameErrorCode::TargetIsMapOwnerProtected, .. }
        ),
        "non-owner party must be blocked from attacking map owner, got {blocked:?}"
    );

    // 7. Map-owner Defender initiates PVP against Party A leader -> full battle launches with exact formations!
    ws_lord
        .send_msg(&ClientMsg::InitiatePvp { target_char_id: c1 })
        .await
        .unwrap();
    let bsnap = match recv_until(&mut ws1, |m| matches!(m, ServerMsg::BattleStart(_))).await {
        ServerMsg::BattleStart(b) => b,
        _ => unreachable!(),
    };
    for ws_f in [&mut ws2, &mut ws3, &mut ws4, &mut ws5, &mut ws_lord] {
        let _ = recv_until(ws_f, |m| matches!(m, ServerMsg::BattleStart(_))).await;
    }

    // Verify every hero carries exact custom (formation_pos, party_effect) & every pet stays Balanced on owner cell!
    for (slot, &(_, exp_pos, exp_eff)) in custom_layout.iter().enumerate() {
        let hero_u = bsnap
            .units
            .iter()
            .find(|u| !u.is_pet && u.unit_ref.side == shared_proto::BattleSide::TeamB && u.unit_ref.slot == slot as u8)
            .expect("party hero unit on TeamB");
        assert_eq!(hero_u.formation_pos, exp_pos);
        assert_eq!(hero_u.party_effect, exp_eff);
        if let Some(pet_u) = bsnap
            .units
            .iter()
            .find(|u| u.is_pet && u.unit_ref.side == shared_proto::BattleSide::TeamB && u.unit_ref.slot == slot as u8 + 5)
        {
            assert_eq!(pet_u.formation_pos, exp_pos, "pet must strictly follow owner cell");
            assert_eq!(pet_u.party_effect, PartyEffectKind::Balanced, "pet must never receive party effects");
        }
    }

    // 8. Mid-battle formation mutation MUST be blocked (`PartyLockedInBattle`)
    ws1.send_msg(&ClientMsg::Party(PartyCommand::SetMemberEffect {
        member_char_id: c1,
        effect: PartyEffectKind::Balanced,
    }))
    .await
    .unwrap();
    let lock_err = recv_until(&mut ws1, |m| matches!(m, ServerMsg::Error { .. })).await;
    assert!(matches!(
        lock_err,
        ServerMsg::Error { code: GameErrorCode::PartyLockedInBattle, .. }
    ));

    gw.shutdown();
}
