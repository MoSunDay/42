use std::time::Duration;

use game_data::ClassId;
use game_server::guild::{GUILD_CREATE_COST_SILVER, GUILD_LEAVE_COOLDOWN_MS};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    AgentEventKind, ClientMsg, GameErrorCode, GuildCommand, GuildRank, ServerMsg,
};

async fn create_player(
    addr: std::net::SocketAddr,
    u: &str,
    name: &str,
    cls: ClassId,
) -> (WsBinaryClient, u64) {
    let mut c = WsBinaryClient::connect(addr).await.unwrap();
    c.send_msg(&ClientMsg::Register {
        username: u.into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    assert!(matches!(c.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));
    c.send_msg(&ClientMsg::CreateChar {
        name: name.into(),
        class_id: cls,
    })
    .await
    .unwrap();
    let cid = match c.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => s.char_id,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };
    (c, cid)
}

#[tokio::test]
async fn ws_guild_lifecycle_four_tier_permissions_rally_ping_and_chat_broadcast() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    gw.state.guilds.set_override_now_ms(Some(1_700_000_000_000));

    let (mut leader, cid_leader) =
        create_player(gw.local_addr, "g_lead", "凌霄掌教", ClassId::Tianjian).await;
    let (mut vice, cid_vice) =
        create_player(gw.local_addr, "g_vice", "玉虚副座", ClassId::Jishi).await;
    let (mut captain, cid_cap) =
        create_player(gw.local_addr, "g_cap", "破军堂主", ClassId::Lingxu).await;
    let (mut member, cid_mem) =
        create_player(gw.local_addr, "g_mem", "玄雷弟子", ClassId::Xuanlei).await;
    let (mut outsider, _cid_out) =
        create_player(gw.local_addr, "g_out", "散修路人", ClassId::Tianjian).await;

    // 1. Create guild via WS -> deducts 20,000 silver & returns GuildSnapshot + CharSnapshot
    leader
        .send_msg(&ClientMsg::Guild(GuildCommand::Create {
            name: "凌霄仙盟".into(),
        }))
        .await
        .unwrap();
    let guild_id = match leader.recv_msg().await.unwrap() {
        ServerMsg::GuildSnapshot(v) => {
            assert_eq!(v.name, "凌霄仙盟");
            assert_eq!(v.members.len(), 1);
            assert_eq!(v.members[0].rank, GuildRank::Leader);
            v.guild_id
        }
        other => panic!("expected GuildSnapshot, got {other:?}"),
    };
    match leader.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => {
            assert_eq!(s.guild_id, Some(guild_id));
            assert_eq!(s.silver, 100_000 - GUILD_CREATE_COST_SILVER as u64);
        }
        other => panic!("expected CharSnapshot after create, got {other:?}"),
    }

    // Duplicate guild name rejected cleanly
    outsider
        .send_msg(&ClientMsg::Guild(GuildCommand::Create {
            name: "凌霄仙盟".into(),
        }))
        .await
        .unwrap();
    assert!(matches!(
        outsider.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::GuildNameTaken,
            ..
        }
    ));

    // 2. vice, captain, member apply
    for c in [&mut vice, &mut captain, &mut member] {
        c.send_msg(&ClientMsg::Guild(GuildCommand::Apply { guild_id }))
            .await
            .unwrap();
        assert!(matches!(
            c.recv_msg().await.unwrap(),
            ServerMsg::ActivityFeedback { .. }
        ));
    }

    // Leader approves vice and promotes to ViceLeader
    leader
        .send_msg(&ClientMsg::Guild(GuildCommand::Approve {
            char_id: cid_vice,
        }))
        .await
        .unwrap();
    assert!(matches!(leader.recv_msg().await.unwrap(), ServerMsg::GuildSnapshot(_)));

    leader
        .send_msg(&ClientMsg::Guild(GuildCommand::SetRank {
            char_id: cid_vice,
            rank: GuildRank::ViceLeader,
        }))
        .await
        .unwrap();
    assert!(matches!(leader.recv_msg().await.unwrap(), ServerMsg::GuildSnapshot(_)));

    // ViceLeader approves captain & member, updates notice; Leader promotes captain to WarCaptain
    for target in [cid_cap, cid_mem] {
        vice.send_msg(&ClientMsg::Guild(GuildCommand::Approve {
            char_id: target,
        }))
        .await
        .unwrap();
        assert!(matches!(vice.recv_msg().await.unwrap(), ServerMsg::GuildSnapshot(_)));
    }
    vice.send_msg(&ClientMsg::Guild(GuildCommand::SetNotice {
        notice: "今晚八点集合攻打苍莽剑冢！".into(),
    }))
    .await
    .unwrap();
    match vice.recv_msg().await.unwrap() {
        ServerMsg::GuildSnapshot(v) => assert!(v.notice.contains("苍莽剑冢")),
        other => panic!("expected GuildSnapshot on notice, got {other:?}"),
    }
    leader
        .send_msg(&ClientMsg::Guild(GuildCommand::SetRank {
            char_id: cid_cap,
            rank: GuildRank::WarCaptain,
        }))
        .await
        .unwrap();
    match leader.recv_msg().await.unwrap() {
        ServerMsg::GuildSnapshot(v) => {
            assert_eq!(
                v.members.iter().find(|m| m.char_id == cid_cap).unwrap().rank,
                GuildRank::WarCaptain
            );
        }
        other => panic!("expected GuildSnapshot, got {other:?}"),
    }

    // 3. Strict 4-tier permission enforcement
    // Plain member cannot set notice or kick or rally
    member
        .send_msg(&ClientMsg::Guild(GuildCommand::SetNotice {
            notice: "篡改公告".into(),
        }))
        .await
        .unwrap();
    assert!(matches!(
        member.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::GuildPermissionDenied,
            ..
        }
    ));
    assert_eq!(
        gw.state
            .guilds
            .rally_members(&gw.state.db, &gw.state.sessions, cid_mem, "M06", "集合")
            .unwrap_err()
            .error_code(),
        GameErrorCode::GuildPermissionDenied
    );

    // WarCaptain cannot kick member, CANNOT set notice, BUT CAN trigger rally ping!
    captain
        .send_msg(&ClientMsg::Guild(GuildCommand::Kick { char_id: cid_mem }))
        .await
        .unwrap();
    assert!(matches!(
        captain.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::GuildPermissionDenied,
            ..
        }
    ));

    // ViceLeader cannot kick Leader & cannot appoint ranks
    vice.send_msg(&ClientMsg::Guild(GuildCommand::Kick {
        char_id: cid_leader,
    }))
    .await
    .unwrap();
    assert!(matches!(
        vice.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::GuildPermissionDenied,
            ..
        }
    ));
    vice.send_msg(&ClientMsg::Guild(GuildCommand::SetRank {
        char_id: cid_mem,
        rank: GuildRank::WarCaptain,
    }))
    .await
    .unwrap();
    assert!(matches!(
        vice.recv_msg().await.unwrap(),
        ServerMsg::Error {
            code: GameErrorCode::GuildPermissionDenied,
            ..
        }
    ));

    // 4. Real-time Guild Chat broadcasts to ALL 4 members and ZERO outsiders!
    member
        .send_msg(&ClientMsg::Guild(GuildCommand::Chat {
            message: "兄弟们六十四卦刷在剑冢了！".into(),
        }))
        .await
        .unwrap();
    for c in [&mut leader, &mut vice, &mut captain, &mut member] {
        match c.recv_msg().await.unwrap() {
            ServerMsg::GuildChatBroadcast {
                sender_char_id,
                message,
                ..
            } => {
                assert_eq!(sender_char_id, cid_mem);
                assert!(message.contains("六十四卦"));
            }
            other => panic!("expected GuildChatBroadcast, got {other:?}"),
        }
    }
    let outsider_leak = tokio::time::timeout(Duration::from_millis(50), outsider.recv_msg()).await;
    assert!(outsider_leak.is_err(), "outsider MUST NOT receive guild chat!");

    // 5. WarCaptain triggers one-click squad rally -> broadcasts chat + AgentAlert::GuildPing!
    let delivered = gw
        .state
        .guilds
        .rally_members(
            &gw.state.db,
            &gw.state.sessions,
            cid_cap,
            "M06",
            "5人队清场抢星",
        )
        .unwrap();
    assert_eq!(delivered, 4);
    for c in [&mut leader, &mut vice, &mut captain, &mut member] {
        assert!(matches!(
            c.recv_msg().await.unwrap(),
            ServerMsg::GuildChatBroadcast { .. }
        ));
        assert!(matches!(
            c.recv_msg().await.unwrap(),
            ServerMsg::AgentAlert {
                kind: AgentEventKind::GuildPing,
                ..
            }
        ));
    }

    // 6. Atomic leadership transfer (禅让): leader -> vice
    leader
        .send_msg(&ClientMsg::Guild(GuildCommand::SetRank {
            char_id: cid_vice,
            rank: GuildRank::Leader,
        }))
        .await
        .unwrap();
    match leader.recv_msg().await.unwrap() {
        ServerMsg::GuildSnapshot(v) => {
            assert_eq!(
                v.members.iter().find(|m| m.char_id == cid_vice).unwrap().rank,
                GuildRank::Leader
            );
            assert_eq!(
                v.members.iter().find(|m| m.char_id == cid_leader).unwrap().rank,
                GuildRank::ViceLeader
            );
        }
        other => panic!("expected GuildSnapshot after transfer, got {other:?}"),
    }

    leader.close().await;
    vice.close().await;
    captain.close().await;
    member.close().await;
    outsider.close().await;
    gw.shutdown();
}

#[tokio::test]
async fn guild_leave_cooldown_war_lock_and_territory_disband_protection() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let t0 = 1_700_000_000_000i64;
    gw.state.guilds.set_override_now_ms(Some(t0));

    let (lead_a, cid_a) =
        create_player(gw.local_addr, "cd_a", "盟主甲", ClassId::Tianjian).await;
    let (mut mem_b, cid_b) =
        create_player(gw.local_addr, "cd_b", "跳槽乙", ClassId::Lingxu).await;
    let (lead_c, cid_c) =
        create_player(gw.local_addr, "cd_c", "盟主丙", ClassId::Xuanlei).await;

    let g1 = gw
        .state
        .guilds
        .create_guild(&gw.state.db, &gw.state.world, &gw.state.sessions, cid_a, "青云盟")
        .unwrap();
    let g2 = gw
        .state
        .guilds
        .create_guild(&gw.state.db, &gw.state.world, &gw.state.sessions, cid_c, "赤霞盟")
        .unwrap();

    gw.state.guilds.apply_to_guild(&gw.state.db, cid_b, g1.guild_id).unwrap();
    gw.state
        .guilds
        .approve_application(&gw.state.db, &gw.state.world, &gw.state.sessions, cid_a, cid_b)
        .unwrap();

    // 1. War lock blocks leaving, kicking, applying, and disbanding!
    gw.state.guilds.set_war_lock(true);
    assert_eq!(
        gw.state
            .guilds
            .leave_guild(&gw.state.db, &gw.state.world, cid_b)
            .unwrap_err()
            .error_code(),
        GameErrorCode::GuildActionBlockedDuringWar
    );
    assert_eq!(
        gw.state
            .guilds
            .kick_member(&gw.state.db, &gw.state.world, &gw.state.sessions, cid_a, cid_b)
            .unwrap_err()
            .error_code(),
        GameErrorCode::GuildActionBlockedDuringWar
    );
    assert_eq!(
        gw.state
            .guilds
            .disband_guild(&gw.state.db, &gw.state.world, cid_a)
            .unwrap_err()
            .error_code(),
        GameErrorCode::GuildActionBlockedDuringWar
    );
    gw.state.guilds.set_war_lock(false);

    // 2. Member leaves g1 -> 24h anti-hopping cooldown blocks immediate join of g2!
    mem_b
        .send_msg(&ClientMsg::Guild(GuildCommand::Leave))
        .await
        .unwrap();
    match mem_b.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => assert_eq!(s.guild_id, None),
        other => panic!("expected CharSnapshot after leave, got {other:?}"),
    }
    assert_eq!(
        gw.state
            .guilds
            .apply_to_guild(&gw.state.db, cid_b, g2.guild_id)
            .unwrap_err()
            .error_code(),
        GameErrorCode::GuildActionBlockedDuringWar
    );

    // Advance clock +24h + 1s -> cooldown expires cleanly, can apply & join g2!
    gw.state
        .guilds
        .set_override_now_ms(Some(t0 + GUILD_LEAVE_COOLDOWN_MS + 1000));
    gw.state.guilds.apply_to_guild(&gw.state.db, cid_b, g2.guild_id).unwrap();
    gw.state
        .guilds
        .approve_application(&gw.state.db, &gw.state.world, &gw.state.sessions, cid_c, cid_b)
        .unwrap();

    // 3. Territory-owning guild CANNOT be disbanded until territory is relinquished!
    gw.state
        .world
        .set_map_owner(
            Some(&gw.state.db),
            "M06",
            Some(g1.guild_id),
            Some("青云盟".into()),
            1,
        )
        .unwrap();
    assert_eq!(
        gw.state
            .guilds
            .disband_guild(&gw.state.db, &gw.state.world, cid_a)
            .unwrap_err()
            .error_code(),
        GameErrorCode::GuildActionBlockedDuringWar
    );
    gw.state
        .world
        .set_map_owner(Some(&gw.state.db), "M06", None, None, 2)
        .unwrap();
    gw.state
        .guilds
        .disband_guild(&gw.state.db, &gw.state.world, cid_a)
        .unwrap();
    assert_eq!(
        gw.state.db.get_character(cid_a as i64).unwrap().unwrap().guild_id,
        None
    );

    lead_a.close().await;
    mem_b.close().await;
    lead_c.close().await;
    gw.shutdown();
}
