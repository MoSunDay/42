use std::time::Duration;

use game_data::{ClassId, FormationPos, PartyEffectKind};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use game_server::pvp::evaluate_wild_pvp_party_challenge;
use shared_proto::{
    ActivityCommand, BattleSide, ClientMsg, GameErrorCode, GuildCommand, PartyCommand,
    PartyGoalTag, ServerMsg, TurnCommand, UnitRef,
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

async fn spawn_on_map(
    addr: std::net::SocketAddr,
    user: &str,
    name: &str,
    class_id: ClassId,
    map_id: &str,
) -> (WsBinaryClient, u64) {
    let mut ws = WsBinaryClient::connect(addr).await.expect("connect");
    ws.send_msg(&ClientMsg::Register { username: user.into(), password: "pw".into() }).await.unwrap();
    let _ = ws.recv_msg().await.unwrap();
    ws.send_msg(&ClientMsg::CreateChar { name: name.into(), class_id }).await.unwrap();
    let cid = match ws.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(c) => c.char_id,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };
    ws.send_msg(&ClientMsg::EnterMap { map_id: map_id.into() }).await.unwrap();
    let _ = recv_until(&mut ws, |m| matches!(m, ServerMsg::MapEntered { .. })).await;
    (ws, cid)
}

#[test]
fn territory_one_way_pvp_party_redline_blocks_every_bypass_attempt() {
    let owner = Some(100u64);
    let rival = Some(200u64);

    // 1. Safe map always blocked
    assert_eq!(
        evaluate_wild_pvp_party_challenge(false, None, &[None], &[rival]),
        Err(GameErrorCode::SafeZoneNoPvp)
    );
    // 2. Guildless leader carrying rival attacker CANNOT bypass territory owner protection
    assert_eq!(
        evaluate_wild_pvp_party_challenge(true, owner, &[None, rival], &[owner]),
        Err(GameErrorCode::TargetIsMapOwnerProtected)
    );
    // 3. Rival squad CANNOT attack mixed defending party containing even 1 owner-guild member
    assert_eq!(
        evaluate_wild_pvp_party_challenge(true, owner, &[rival, rival], &[None, owner]),
        Err(GameErrorCode::TargetIsMapOwnerProtected)
    );
    // 4. Mixed attacker squad containing 1 owner + 1 guildless still CANNOT attack owner defender
    assert_eq!(
        evaluate_wild_pvp_party_challenge(true, owner, &[owner, None], &[owner, rival]),
        Err(GameErrorCode::SameGuildProtected)
    );
    // 5. Same-guild cross-team match strictly blocked
    assert_eq!(
        evaluate_wild_pvp_party_challenge(true, None, &[None, rival], &[rival, None]),
        Err(GameErrorCode::SameGuildProtected)
    );
    // 6. Pure territory owner squad sweeping non-owner rivals on owned PVP map is ALLOWED!
    assert_eq!(
        evaluate_wild_pvp_party_challenge(true, owner, &[owner, owner], &[rival, None]),
        Ok(())
    );
}

#[tokio::test]
async fn three_vs_three_party_wild_pvp_enforces_formations_permissions_and_turn_resolution() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("gateway");
    let addr = gw.local_addr;

    // Spawn TeamA (3 players) & TeamB (3 players) on conquerable PVP map M06
    let (mut a1, id_a1) = spawn_on_map(addr, "pvp_a1", "甲队一", ClassId::Lingxu, "M06").await;
    let (mut a2, id_a2) = spawn_on_map(addr, "pvp_a2", "甲队二", ClassId::Tianjian, "M06").await;
    let (mut a3, id_a3) = spawn_on_map(addr, "pvp_a3", "甲队三", ClassId::Jishi, "M06").await;

    let (mut b1, id_b1) = spawn_on_map(addr, "pvp_b1", "乙队一", ClassId::Xuanlei, "M06").await;
    let (mut b2, id_b2) = spawn_on_map(addr, "pvp_b2", "乙队二", ClassId::Tianjian, "M06").await;
    let (mut b3, id_b3) = spawn_on_map(addr, "pvp_b3", "乙队三", ClassId::Jishi, "M06").await;

    // Form Party A (auto_approve = true) with custom positions & distinct effects
    a1.send_msg(&ClientMsg::Party(PartyCommand::Create {
        goal_tag: PartyGoalTag::WildPvp,
        auto_approve: true,
    }))
    .await
    .unwrap();
    let pid_a = match recv_until(&mut a1, |m| matches!(m, ServerMsg::PartySnapshot(Some(_)))).await {
        ServerMsg::PartySnapshot(Some(s)) => s.party_id,
        _ => unreachable!(),
    };
    for (ws, cid) in [(&mut a2, id_a2), (&mut a3, id_a3)] {
        ws.send_msg(&ClientMsg::Party(PartyCommand::Apply { party_id: pid_a }))
            .await
            .unwrap();
        let _ = recv_until(&mut a1, |m| {
            matches!(m, ServerMsg::PartySnapshot(Some(s)) if s.members.iter().any(|x| x.char_id == cid))
        })
        .await;
    }
    a1.send_msg(&ClientMsg::Party(PartyCommand::SetMemberPosition { member_char_id: id_a1, pos: FormationPos::new(2, 0) })).await.unwrap();
    a1.send_msg(&ClientMsg::Party(PartyCommand::SetMemberEffect { member_char_id: id_a1, effect: PartyEffectKind::Speed })).await.unwrap();
    a1.send_msg(&ClientMsg::Party(PartyCommand::SetMemberEffect { member_char_id: id_a2, effect: PartyEffectKind::Offense })).await.unwrap();
    a1.send_msg(&ClientMsg::Party(PartyCommand::SetMemberEffect { member_char_id: id_a3, effect: PartyEffectKind::DamageReduction })).await.unwrap();
    let _ = recv_until(&mut a1, |m| {
        matches!(m, ServerMsg::PartySnapshot(Some(s)) if s.members.iter().any(|x| x.char_id == id_a3 && x.effect == PartyEffectKind::DamageReduction))
    })
    .await;

    // Form Party B (auto_approve = true) with Vitality on leader
    b1.send_msg(&ClientMsg::Party(PartyCommand::Create {
        goal_tag: PartyGoalTag::WildPvp,
        auto_approve: true,
    }))
    .await
    .unwrap();
    let pid_b = match recv_until(&mut b1, |m| matches!(m, ServerMsg::PartySnapshot(Some(_)))).await {
        ServerMsg::PartySnapshot(Some(s)) => s.party_id,
        _ => unreachable!(),
    };
    for (ws, cid) in [(&mut b2, id_b2), (&mut b3, id_b3)] {
        ws.send_msg(&ClientMsg::Party(PartyCommand::Apply { party_id: pid_b }))
            .await
            .unwrap();
        let _ = recv_until(&mut b1, |m| {
            matches!(m, ServerMsg::PartySnapshot(Some(s)) if s.members.iter().any(|x| x.char_id == cid))
        })
        .await;
    }
    b1.send_msg(&ClientMsg::Party(PartyCommand::SetMemberEffect {
        member_char_id: id_b1,
        effect: PartyEffectKind::Vitality,
    }))
    .await
    .unwrap();
    let _ = recv_until(&mut b1, |m| {
        matches!(m, ServerMsg::PartySnapshot(Some(s)) if s.members[0].effect == PartyEffectKind::Vitality)
    })
    .await;

    // Non-leader follower CANNOT initiate party PVP
    a2.send_msg(&ClientMsg::InitiatePvp {
        target_char_id: id_b1,
    })
    .await
    .unwrap();
    let follower_err = recv_until(&mut a2, |m| matches!(m, ServerMsg::Error { .. })).await;
    assert!(matches!(
        follower_err,
        ServerMsg::Error {
            code: GameErrorCode::NotPartyLeader,
            ..
        }
    ));

    // Leader A initiates PVP targeting B2 -> pulls BOTH full 3-man squads into 3v3+pets battle!
    a1.send_msg(&ClientMsg::InitiatePvp {
        target_char_id: id_b2,
    })
    .await
    .unwrap();

    let start_snap = match recv_until(&mut a1, |m| matches!(m, ServerMsg::BattleStart(_))).await {
        ServerMsg::BattleStart(s) => s,
        _ => unreachable!(),
    };
    let battle_id = start_snap.battle_id;

    // All other 5 humans must also receive BattleStart!
    for ws in [&mut a2, &mut a3, &mut b1, &mut b2, &mut b3] {
        let m = recv_until(ws, |m| matches!(m, ServerMsg::BattleStart(_))).await;
        assert!(matches!(m, ServerMsg::BattleStart(s) if s.battle_id == battle_id));
    }

    // Verify all 6 heroes carry their exact custom formation_pos & party_effect, and pets stay Balanced
    let heroes: Vec<_> = start_snap.units.iter().filter(|u| !u.is_pet).collect();
    assert_eq!(heroes.len(), 6, "3v3 wild PVP must hydrate all 6 real heroes");
    let u_a0 = heroes
        .iter()
        .find(|u| u.unit_ref == UnitRef { side: BattleSide::TeamA, slot: 0 })
        .unwrap();
    assert_eq!(u_a0.formation_pos, FormationPos::new(2, 0));
    assert_eq!(u_a0.party_effect, PartyEffectKind::Speed);
    let u_a1 = heroes
        .iter()
        .find(|u| u.unit_ref == UnitRef { side: BattleSide::TeamA, slot: 1 })
        .unwrap();
    assert_eq!(u_a1.party_effect, PartyEffectKind::Offense);
    let u_a2 = heroes
        .iter()
        .find(|u| u.unit_ref == UnitRef { side: BattleSide::TeamA, slot: 2 })
        .unwrap();
    assert_eq!(u_a2.party_effect, PartyEffectKind::DamageReduction);
    let u_b0 = heroes
        .iter()
        .find(|u| u.unit_ref == UnitRef { side: BattleSide::TeamB, slot: 0 })
        .unwrap();
    assert_eq!(u_b0.party_effect, PartyEffectKind::Vitality);
    for pet in start_snap.units.iter().filter(|u| u.is_pet) {
        assert_eq!(pet.party_effect, PartyEffectKind::Balanced);
    }

    // Teammate A2 CANNOT hijack A1's unit command
    a2.send_msg(&ClientMsg::SubmitTeamTurnCommands {
        battle_id,
        turn: 1,
        commands: vec![(
            UnitRef {
                side: BattleSide::TeamA,
                slot: 0,
            },
            TurnCommand::Defend,
        )],
    })
    .await
    .unwrap();
    let hijack_err = recv_until(&mut a2, |m| matches!(m, ServerMsg::Error { .. })).await;
    assert!(matches!(
        hijack_err,
        ServerMsg::Error {
            code: GameErrorCode::InvalidTarget,
            ..
        }
    ));

    // All 6 humans submit their own commands -> Turn 1 resolves and broadcasts to all 6!
    for ws in [&mut a1, &mut a2, &mut a3] {
        ws.send_msg(&ClientMsg::SubmitTurnCommand {
            battle_id,
            turn: 1,
            char_cmd: TurnCommand::BasicAttack {
                target: UnitRef {
                    side: BattleSide::TeamB,
                    slot: 0,
                },
            },
            pet_cmd: None,
        })
        .await
        .unwrap();
    }
    for ws in [&mut b1, &mut b2, &mut b3] {
        ws.send_msg(&ClientMsg::SubmitTurnCommand {
            battle_id,
            turn: 1,
            char_cmd: TurnCommand::Defend,
            pet_cmd: None,
        })
        .await
        .unwrap();
    }
    for ws in [&mut a1, &mut a2, &mut a3, &mut b1, &mut b2, &mut b3] {
        let res = recv_until(ws, |m| matches!(m, ServerMsg::TurnResolution { turn: 1, .. })).await;
        assert!(matches!(res, ServerMsg::TurnResolution { battle_id: bid, turn: 1, .. } if bid == battle_id));
    }

    gw.shutdown();
}

#[tokio::test]
async fn five_peaks_party_payout_and_guild_war_party_squad_formation_inheritance() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("gateway");
    let addr = gw.local_addr;

    let (mut p1, id1) = spawn_on_map(addr, "fp_p1", "五岳队长", ClassId::Tianjian, "M01").await;
    let (mut p2, id2) = spawn_on_map(addr, "fp_p2", "五岳灵虚", ClassId::Lingxu, "M01").await;
    let (mut p3, id3) = spawn_on_map(addr, "fp_p3", "五岳济世", ClassId::Jishi, "M01").await;

    // Same guild for guild-war squad registration test
    p1.send_msg(&ClientMsg::Guild(GuildCommand::Create {
        name: "青云战队".into(),
    }))
    .await
    .unwrap();
    let gid = match recv_until(&mut p1, |m| matches!(m, ServerMsg::GuildSnapshot(_))).await {
        ServerMsg::GuildSnapshot(g) => g.guild_id,
        _ => unreachable!(),
    };
    for (ws, cid) in [(&mut p2, id2), (&mut p3, id3)] {
        ws.send_msg(&ClientMsg::Guild(GuildCommand::Apply { guild_id: gid }))
            .await
            .unwrap();
        p1.send_msg(&ClientMsg::Guild(GuildCommand::Approve { char_id: cid }))
            .await
            .unwrap();
        let _ = recv_until(&mut p1, |m| {
            matches!(m, ServerMsg::GuildSnapshot(g) if g.members.iter().any(|x| x.char_id == cid))
        })
        .await;
    }

    // Form 3-member party with custom formation & mixed effects
    p1.send_msg(&ClientMsg::Party(PartyCommand::Create {
        goal_tag: PartyGoalTag::FivePeaks,
        auto_approve: true,
    }))
    .await
    .unwrap();
    let pid = match recv_until(&mut p1, |m| matches!(m, ServerMsg::PartySnapshot(Some(_)))).await {
        ServerMsg::PartySnapshot(Some(s)) => s.party_id,
        _ => unreachable!(),
    };
    for (ws, cid) in [(&mut p2, id2), (&mut p3, id3)] {
        ws.send_msg(&ClientMsg::Party(PartyCommand::Apply { party_id: pid }))
            .await
            .unwrap();
        let _ = recv_until(&mut p1, |m| {
            matches!(m, ServerMsg::PartySnapshot(Some(s)) if s.members.iter().any(|x| x.char_id == cid))
        })
        .await;
    }
    p1.send_msg(&ClientMsg::Party(PartyCommand::SetMemberPosition { member_char_id: id1, pos: FormationPos::new(2, 0) })).await.unwrap();
    p1.send_msg(&ClientMsg::Party(PartyCommand::SetMemberEffect { member_char_id: id1, effect: PartyEffectKind::Offense })).await.unwrap();
    p1.send_msg(&ClientMsg::Party(PartyCommand::SetMemberEffect { member_char_id: id2, effect: PartyEffectKind::Speed })).await.unwrap();
    p1.send_msg(&ClientMsg::Party(PartyCommand::SetMemberEffect { member_char_id: id3, effect: PartyEffectKind::Vitality })).await.unwrap();
    let _ = recv_until(&mut p1, |m| {
        matches!(m, ServerMsg::PartySnapshot(Some(s)) if s.members.iter().any(|x| x.char_id == id3 && x.effect == PartyEffectKind::Vitality))
    })
    .await;

    // 1. Leader runs Five Peaks -> ALL 3 real members get independent rewards & 1/1 quota!
    p1.send_msg(&ClientMsg::Activity(ActivityCommand::EnterFivePeaks))
        .await
        .unwrap();
    for ws in [&mut p1, &mut p2, &mut p3] {
        let fb = recv_until(ws, |m| {
            matches!(m, ServerMsg::ActivityFeedback { activity_id, .. } if activity_id == "five_peaks_purge")
        })
        .await;
        assert!(matches!(fb, ServerMsg::ActivityFeedback { .. }));
        let snap = recv_until(ws, |m| matches!(m, ServerMsg::CharSnapshot(_))).await;
        match snap {
            ServerMsg::CharSnapshot(c) => {
                assert!(c.silver >= 42_000, "member {} must independently receive Five Peaks silver", c.name);
                let q = c.daily_quotas.iter().find(|d| d.activity_id == "five_peaks_purge").unwrap();
                assert_eq!(q.used_today, 1);
            }
            _ => unreachable!(),
        }
    }

    // 2. Guild War: register active party directly as a WarSquad inheriting formations & 5 effects!
    gw.state.guild_war.open_registration(&gw.state.db, &gw.state.guilds, 1).unwrap();
    gw.state.guild_war.signup_for_map(&gw.state.db, &gw.state.data, id1, "M06").unwrap();
    gw.state.guild_war.begin_preparation(&gw.state.db, &gw.state.sessions).unwrap();

    let squad = gw
        .state
        .guild_war
        .register_party_squad(&gw.state.db, &gw.state.parties, gid, id1)
        .expect("register party directly into guild war squad");
    assert_eq!(squad.member_char_ids, vec![id1, id2, id3]);
    assert_eq!(squad.member_formations[0], (FormationPos::new(2, 0), PartyEffectKind::Offense));
    assert_eq!(squad.member_formations[1].1, PartyEffectKind::Speed);
    assert_eq!(squad.member_formations[2].1, PartyEffectKind::Vitality);

    gw.shutdown();
}
