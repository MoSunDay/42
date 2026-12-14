//! TODO #7 verification: Same-IP 5-box built-in multi-tab concurrency E2E + `xian-shield`
//! anti-cheat compatibility (zero false positives for manual 5-boxing while preserving real
//! same-IP millisecond sync-snipe bot detection).

use std::time::Duration;

use game_data::{ClassId, PartyEffectKind};
use game_server::net::gateway::anticheat_hooks::{BusinessAnticheatGuard, PreDispatchVerdict};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    ActivityCommand, ClientMsg, PartyCommand, PartyGoalTag, PartyMemberStatus, PartySnapshot,
    ServerMsg,
};
use xian_shield_wire::{ShieldClientKind, ShieldPolicyMode};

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

#[tokio::test]
async fn same_ip_five_box_remember_login_aoi_party_move_and_tab_close_e2e() {
    let gw = RunningGateway::start(GatewayConfig {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        db_path: None,
        allow_auto_register_on_login: false,
        max_conns_per_ip: 64,
        shield_mode: ShieldPolicyMode::AuditOnly,
        ..GatewayConfig::default()
    })
    .await
    .expect("start gateway");

    let classes = [
        ClassId::Tianjian,
        ClassId::Lingxu,
        ClassId::Xuanlei,
        ClassId::Jishi,
        ClassId::Tianjian,
    ];
    let mut tokens: Vec<(String, String, u64)> = Vec::with_capacity(5);

    // Phase A: 5 concurrent same-IP tabs register, create characters, and issue remember tokens.
    {
        let mut init_clients = Vec::with_capacity(5);
        for (i, &cls) in classes.iter().enumerate() {
            let mut c = WsBinaryClient::connect(gw.local_addr).await.expect("connect tab");
            let uname = format!("fivebox_tab_{}", i + 1);
            c.send_msg(&ClientMsg::Register {
                username: uname.clone(),
                password: "pw_fivebox_123".into(),
            })
            .await
            .unwrap();
            recv_matching(&mut c, |m| matches!(m, ServerMsg::LoginOk { .. }).then_some(())).await;

            c.send_msg(&ClientMsg::CreateChar {
                name: format!("五开仙友{}", i + 1),
                class_id: cls,
            })
            .await
            .unwrap();
            let cid = recv_matching(&mut c, |m| match m {
                ServerMsg::CharSnapshot(s) => Some(s.char_id),
                _ => None,
            })
            .await;

            c.send_msg(&ClientMsg::IssueRememberToken {
                device_label: format!("BuiltInTab#{}", i + 1),
            })
            .await
            .unwrap();
            let rem_tok = recv_matching(&mut c, |m| match m {
                ServerMsg::RememberTokenIssued { remember_token, .. } => Some(remember_token),
                _ => None,
            })
            .await;
            tokens.push((uname, rem_tok, cid));
            init_clients.push(c);
        }
        drop(init_clients);
    }

    // Phase B: Reopen 5 concurrent same-IP tabs using ONLY one-click LoginWithRememberToken!
    let mut tabs: Vec<WsBinaryClient> = Vec::with_capacity(5);
    let mut rotated_tokens: Vec<String> = Vec::with_capacity(5);
    for (uname, tok, expected_cid) in &tokens {
        let mut c = WsBinaryClient::connect(gw.local_addr).await.expect("reconnect tab");
        c.send_msg(&ClientMsg::LoginWithRememberToken {
            username: uname.clone(),
            remember_token: tok.clone(),
            rotate: true,
        })
        .await
        .unwrap();
        recv_matching(&mut c, |m| {
            matches!(m, ServerMsg::LoginOk { has_char: true, .. }).then_some(())
        })
        .await;
        let rot = recv_matching(&mut c, |m| match m {
            ServerMsg::RememberTokenIssued { remember_token, .. } => Some(remember_token),
            _ => None,
        })
        .await;
        let snap_cid = recv_matching(&mut c, |m| match m {
            ServerMsg::CharSnapshot(s) => Some(s.char_id),
            _ => None,
        })
        .await;
        assert_eq!(snap_cid, *expected_cid);
        rotated_tokens.push(rot);
        tabs.push(c);
    }

    // Phase C: All 5 tabs enter M01 and confirm mutual AOI visibility.
    for (idx, tab) in tabs.iter_mut().enumerate() {
        tab.send_msg(&ClientMsg::EnterMap {
            map_id: "M01".into(),
        })
        .await
        .unwrap();
        let ent_count = recv_matching(tab, |m| match m {
            ServerMsg::MapEntered { map_id, entities, .. } if map_id == "M01" => {
                Some(entities.len())
            }
            _ => None,
        })
        .await;
        assert!(
            ent_count > idx,
            "tab #{} should see all previously entered tabs on M01 (saw {ent_count})",
            idx + 1
        );
    }

    // Phase D: Tab 1 creates a 5-player party, invites Tabs 2..5, and configures 5x3 formation.
    tabs[0]
        .send_msg(&ClientMsg::Party(PartyCommand::Create {
            goal_tag: PartyGoalTag::DailyActivities,
            auto_approve: true,
        }))
        .await
        .unwrap();
    let p1: PartySnapshot = recv_matching(&mut tabs[0], |m| match m {
        ServerMsg::PartySnapshot(Some(p)) => Some(p),
        _ => None,
    })
    .await;
    let party_id = p1.party_id;

    for (idx, tab) in tabs.iter_mut().enumerate().skip(1) {
        tab.send_msg(&ClientMsg::Party(PartyCommand::Apply { party_id }))
            .await
            .unwrap();
        let snap: PartySnapshot = recv_matching(tab, |m| match m {
            ServerMsg::PartySnapshot(Some(p)) if p.party_id == party_id => Some(p),
            _ => None,
        })
        .await;
        assert_eq!(snap.members.len(), idx + 1);
    }

    tabs[0]
        .send_msg(&ClientMsg::Party(PartyCommand::ApplyEffectToAll {
            effect: PartyEffectKind::Balanced,
        }))
        .await
        .unwrap();
    let full_party: PartySnapshot = recv_matching(&mut tabs[0], |m| match m {
        ServerMsg::PartySnapshot(Some(p)) if p.members.len() == 5 => Some(p),
        _ => None,
    })
    .await;
    assert_eq!(full_party.members.len(), 5);

    // Phase E: Leader moves + launches safe daily sparring with zero anti-cheat rejections.
    tabs[0]
        .send_msg(&ClientMsg::MoveTo { x: 12, y: 10 })
        .await
        .unwrap();
    tabs[0]
        .send_msg(&ClientMsg::Activity(ActivityCommand::StartDaoSparring))
        .await
        .unwrap();
    recv_matching(&mut tabs[0], |m| {
        matches!(m, ServerMsg::ActivityFeedback { ref activity_id, .. } if activity_id == "dao_sparring")
            .then_some(())
    })
    .await;

    // Phase F: Close Tab 5 cleanly -> Tabs 1..4 stay online & see Tab 5 marked Offline;
    // then Tab 5 reconnects immediately with its rotated remember token!
    let tab5_cid = tokens[4].2;
    let tab5 = tabs.pop().unwrap();
    drop(tab5);

    let after_drop: PartySnapshot = recv_matching(&mut tabs[0], |m| match m {
        ServerMsg::PartySnapshot(Some(p))
            if p.members
                .iter()
                .any(|mb| mb.char_id == tab5_cid && mb.status == PartyMemberStatus::Offline) =>
        {
            Some(p)
        }
        _ => None,
    })
    .await;
    assert_eq!(after_drop.members.len(), 5);

    // Tab 5 reconnects cleanly using rotated remember token
    let mut tab5_re = WsBinaryClient::connect(gw.local_addr).await.expect("reopen tab5");
    tab5_re
        .send_msg(&ClientMsg::LoginWithRememberToken {
            username: tokens[4].0.clone(),
            remember_token: rotated_tokens[4].clone(),
            rotate: true,
        })
        .await
        .unwrap();
    recv_matching(&mut tab5_re, |m| {
        matches!(m, ServerMsg::LoginOk { has_char: true, .. }).then_some(())
    })
    .await;

    drop(tab5_re);
    drop(tabs);
    gw.shutdown();
}

#[test]
fn anticheat_allows_manual_five_box_and_still_catches_sync_snipe_bots() {
    let guard = BusinessAnticheatGuard::new();
    let same_ip_hash = [0x42u8; 16];
    let base_ms = 1_800_000_000_000u64;

    // 1. Legitimate manual 5-box gameplay across 5 accounts on the exact same IP in EnforceAll:
    // zero false positives!
    for round in 0..4 {
        for acc in 1..=5u64 {
            let ts = base_ms + (round as u64 * 5 + acc) * 420;
            let msgs = [
                ClientMsg::LoginWithRememberToken {
                    username: format!("u{acc}"),
                    remember_token: "rem_x".into(),
                    rotate: true,
                },
                ClientMsg::EnterMap {
                    map_id: "M01".into(),
                },
                ClientMsg::Party(PartyCommand::Query),
                ClientMsg::MoveTo {
                    x: (10 + round as u16),
                    y: 10,
                },
            ];
            for (step, msg) in msgs.iter().enumerate() {
                let verdict = guard.check_pre_dispatch(
                    acc,
                    Some(100 + acc),
                    same_ip_hash,
                    msg,
                    false,
                    false,
                    ts + (step as u64) * 90,
                    ShieldPolicyMode::EnforceAll,
                    ShieldClientKind::WebWasm,
                );
                assert!(
                    matches!(verdict, PreDispatchVerdict::Allow),
                    "legitimate 5-box msg {msg:?} on acc {acc} must NOT be penalized: {verdict:?}"
                );
            }
        }
    }

    // 2. Malicious 5-account millisecond sync-snipe bot hitting the exact same market listing
    // from the same IP within 4ms MUST still be detected & scored!
    let snipe_ts = base_ms + 90_000;
    let snipe_msg = ClientMsg::MarketBuy { listing_id: 99_999 };
    for acc in 101..=105u64 {
        let _ = guard.check_pre_dispatch(
            acc,
            Some(200 + acc),
            same_ip_hash,
            &snipe_msg,
            false,
            false,
            snipe_ts + (acc - 101),
            ShieldPolicyMode::EnforceAll,
            ShieldClientKind::WebWasm,
        );
    }
    let audited = guard.recent_audit_events(64);
    assert!(
        !audited.is_empty(),
        "millisecond same-IP sync-snipe bot cluster must still emit anti-cheat audit events"
    );
}
