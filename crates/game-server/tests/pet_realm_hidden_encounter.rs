//! Integration & statistical tests for `L01` (万灵栖境) walking hidden encounters,
//! safe-zone exclusion, lure incense (`item_pet_lure_incense`), and 1–5 party encounter sync.

use std::time::Duration;

use game_data::{ClassId, GameData};
use game_server::inventory::{tx_grant_items, ItemGrant};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use game_server::pet_realm::hidden_encounter::{
    build_hidden_encounter_team_b, compute_hidden_step_aura_pct, compute_verified_steps,
    evaluate_step_trigger, is_encounter_tile, MAX_VERIFIED_STEPS_PER_MOVE,
};
use shared_proto::{
    BattleContext, BattleSide, ClientMsg, GameErrorCode, PartyCommand, PartyGoalTag, ServerMsg,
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

async fn drain_briefly(ws: &mut WsBinaryClient, ms: u64) -> Vec<ServerMsg> {
    let mut out = Vec::new();
    while let Ok(Ok(msg)) = timeout(Duration::from_millis(ms), ws.recv_msg()).await {
        out.push(msg);
    }
    out
}

async fn walk_until_battle(ws: &mut WsBinaryClient, route: &[(u16, u16)]) -> shared_proto::BattleSnapshot {
    for step in 0..30usize {
        let (x, y) = route[step % route.len()];
        ws.send_msg(&ClientMsg::MoveTo { x, y }).await.unwrap();
        let mut saw_aoi = false;
        while !saw_aoi {
            match ws.recv_msg().await.expect("ws recv") {
                ServerMsg::AoiSync { .. } => saw_aoi = true,
                ServerMsg::BattleStart(snap) => return snap,
                _ => {}
            }
        }
        for extra in drain_briefly(ws, 15).await {
            if let ServerMsg::BattleStart(snap) = extra {
                return snap;
            }
        }
    }
    panic!("walking in L01 encounter zone did not trigger BattleStart within 30 moves");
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
    if map_id == "L01" {
        let _ = recv_until(&mut ws, |m| matches!(m, ServerMsg::PetRealmStatus { .. })).await;
    }
    (ws, cid)
}

#[test]
fn pure_step_curve_safe_zone_and_lure_wild_rate_match_config() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let cfg = &data.pet_realm.hidden_encounter;

    // 1. Stationary move = 0 steps; huge jump clipped to MAX_VERIFIED_STEPS_PER_MOVE
    assert_eq!(compute_verified_steps((14, 12), (14, 12)), 0);
    assert_eq!(compute_verified_steps((14, 12), (15, 13)), 2);
    assert_eq!(
        compute_verified_steps((10, 10), (50, 40)),
        MAX_VERIFIED_STEPS_PER_MOVE
    );

    // 2. Safe plaza strictly beats encounter zone even if overlapping
    assert!(!is_encounter_tile(&data.pet_realm, &[]));
    assert!(!is_encounter_tile(&data.pet_realm, &["plaza".into()]));
    assert!(!is_encounter_tile(
        &data.pet_realm,
        &["capture".into(), "plaza".into()]
    ));
    assert!(is_encounter_tile(&data.pet_realm, &["capture".into()]));
    assert!(is_encounter_tile(&data.pet_realm, &["shrine".into()]));

    // 3. Zero triggers below grace_steps, guaranteed trigger by pity_steps
    for seed in 1u64..=200 {
        let mut steps = 0u16;
        let mut trigger_at = None;
        for step_idx in 1..=cfg.pity_steps {
            let out = evaluate_step_trigger(&data, steps, 1, seed * 131 + u64::from(step_idx));
            if out.triggered {
                trigger_at = Some(step_idx);
                assert_eq!(out.steps_after, 0);
                assert_eq!(out.aura_pct, 0);
                break;
            }
            steps = out.steps_after;
            assert!(out.aura_pct <= 99);
        }
        let trig = trigger_at.expect("must trigger by pity_steps");
        assert!(
            trig >= cfg.grace_steps && trig <= cfg.pity_steps,
            "trigger {trig} out of [{}, {}]",
            cfg.grace_steps,
            cfg.pity_steps
        );
    }
    assert_eq!(compute_hidden_step_aura_pct(0, cfg.grace_steps, cfg.pity_steps), 0);
    assert_eq!(
        compute_hidden_step_aura_pct(cfg.pity_steps, cfg.grace_steps, cfg.pity_steps),
        100
    );

    // 4. Lure incense statistically lifts wild catchable summon rate from ~35% to ~55%
    let trials = 2_000usize;
    let mut base_hits = 0usize;
    let mut lure_hits = 0usize;
    for i in 0..trials {
        let seed = 0xDEAD_BEEF_0000_0000u64 ^ (i as u64).wrapping_mul(0x9E37_79B9);
        let r_base = build_hidden_encounter_team_b(&data, 1, false, seed).unwrap();
        let r_lure = build_hidden_encounter_team_b(&data, 1, true, seed).unwrap();
        if r_base.wild_pet_count > 0 {
            base_hits += 1;
        }
        if r_lure.wild_pet_count > 0 {
            lure_hits += 1;
            // Verify every wild catchable unit carries proper non-escrowed metadata
            let wild_units: Vec<_> = r_lure
                .units
                .iter()
                .filter(|u| u.wild_capture_meta.as_ref().is_some_and(|m| m.capturable))
                .collect();
            assert_eq!(wild_units.len(), r_lure.wild_pet_count);
            for wu in wild_units {
                let meta = wu.wild_capture_meta.as_ref().unwrap();
                assert!(!meta.is_hourly_boss);
                assert!(!meta.escrow_locked);
                assert!(meta.revealed_grade.is_none());
            }
        }
    }
    let base_rate = base_hits as f64 / trials as f64;
    let lure_rate = lure_hits as f64 / trials as f64;
    assert!(
        (0.30..=0.40).contains(&base_rate),
        "expected ~35% base wild rate, got {base_rate:.4}"
    );
    assert!(
        (0.50..=0.60).contains(&lure_rate),
        "expected ~55% lure wild rate, got {lure_rate:.4}"
    );
    assert!(lure_rate > base_rate + 0.14);
}

#[tokio::test]
async fn safe_zone_and_non_l01_zero_trigger_while_l01_capture_zone_triggers_battle() {
    let gw = RunningGateway::start(GatewayConfig {
        enforce_map_walkable: true,
        ..GatewayConfig::default()
    })
    .await
    .expect("start gateway");

    // 1. Non-L01 map (M01): 30 steps trigger zero pet realm battles
    let (mut ws, cid) = spawn_on_map(gw.local_addr, "pr_solo_1", "青林行者", ClassId::Tianjian, "M01").await;
    for i in 0..30u16 {
        let x = 20 + (i % 2);
        ws.send_msg(&ClientMsg::MoveTo { x, y: 20 }).await.unwrap();
        let _ = recv_until(&mut ws, |m| matches!(m, ServerMsg::AoiSync { .. })).await;
    }
    assert!(
        !drain_briefly(&mut ws, 30)
            .await
            .iter()
            .any(|m| matches!(m, ServerMsg::BattleStart(_))),
        "M01 must never trigger L01 hidden encounters"
    );
    assert_eq!(gw.state.pet_realm.current_steps(cid), 0);

    // 2. Enter L01 and pace 30 steps strictly inside safe plaza 「御灵驿站」: 0 triggers, 0 steps
    ws.send_msg(&ClientMsg::EnterMap { map_id: "L01".into() }).await.unwrap();
    let _ = recv_until(&mut ws, |m| matches!(m, ServerMsg::MapEntered { .. })).await;
    let _ = recv_until(&mut ws, |m| matches!(m, ServerMsg::PetRealmStatus { .. })).await;
    for i in 0..30u16 {
        let x = if i % 2 == 0 { 25 } else { 26 };
        ws.send_msg(&ClientMsg::MoveTo { x, y: 36 }).await.unwrap();
        let _ = recv_until(&mut ws, |m| matches!(m, ServerMsg::AoiSync { .. })).await;
    }
    assert!(
        !drain_briefly(&mut ws, 30)
            .await
            .iter()
            .any(|m| matches!(m, ServerMsg::BattleStart(_))),
        "Safe plaza 御灵驿站 must never trigger hidden encounters"
    );
    assert_eq!(gw.state.pet_realm.current_steps(cid), 0);

    // 3. Walk inside 青林灵坪 (`capture` zone): must trigger PetRealm hidden battle by pity_steps
    let route = [(13u16, 12u16), (14, 12), (15, 12), (16, 12), (15, 12), (14, 12)];
    let snap = walk_until_battle(&mut ws, &route).await;
    assert_eq!(
        snap.context,
        BattleContext::PetRealm {
            map_id: "L01".into(),
            is_hourly_boss: false,
            spawn_id: None,
        }
    );
    assert!(snap.units.iter().any(|u| u.unit_ref.side == BattleSide::TeamA));
    assert!(snap.units.iter().any(|u| u.unit_ref.side == BattleSide::TeamB));
    assert_eq!(gw.state.pet_realm.current_steps(cid), 0);

    gw.shutdown();
}

#[tokio::test]
async fn party_following_syncs_hidden_encounter_and_lure_incense_persists() {
    let gw = RunningGateway::start(GatewayConfig {
        enforce_map_walkable: true,
        ..GatewayConfig::default()
    })
    .await
    .expect("start gateway");

    let (mut leader_ws, leader_cid) =
        spawn_on_map(gw.local_addr, "pr_lead", "御灵队长", ClassId::Lingxu, "L01").await;
    let (mut f1_ws, f1_cid) =
        spawn_on_map(gw.local_addr, "pr_f1", "随行剑修", ClassId::Tianjian, "L01").await;
    let (mut f2_ws, f2_cid) =
        spawn_on_map(gw.local_addr, "pr_f2", "随行济世", ClassId::Jishi, "L01").await;

    // 1. UsePetLureIncense fails without item, succeeds after grant, persists in QueryPetRealmStatus
    leader_ws.send_msg(&ClientMsg::UsePetLureIncense).await.unwrap();
    let err_msg = recv_until(&mut leader_ws, |m| matches!(m, ServerMsg::Error { .. })).await;
    assert!(matches!(err_msg, ServerMsg::Error { .. }));

    gw.state
        .db
        .with_immediate_tx(|tx| {
            tx_grant_items(
                tx,
                &gw.state.data,
                leader_cid,
                &[ItemGrant::bound("item_pet_lure_incense", 2)],
                "test_grant_lure",
            )
        })
        .expect("grant lure incense");

    leader_ws.send_msg(&ClientMsg::UsePetLureIncense).await.unwrap();
    let status_after_lure =
        recv_until(&mut leader_ws, |m| matches!(m, ServerMsg::PetRealmStatus { .. })).await;
    let lure_exp = match status_after_lure {
        ServerMsg::PetRealmStatus {
            lure_expires_at_ms, ..
        } => lure_expires_at_ms.expect("lure must be active"),
        _ => unreachable!(),
    };
    leader_ws
        .send_msg(&ClientMsg::QueryPetRealmStatus {
            map_id: "L01".into(),
        })
        .await
        .unwrap();
    let queried =
        recv_until(&mut leader_ws, |m| matches!(m, ServerMsg::PetRealmStatus { .. })).await;
    match queried {
        ServerMsg::PetRealmStatus {
            map_id,
            lure_expires_at_ms,
            ..
        } => {
            assert_eq!(map_id, "L01");
            assert_eq!(lure_expires_at_ms, Some(lure_exp));
        }
        _ => unreachable!(),
    }

    // 2. Form 3-member Following party
    leader_ws
        .send_msg(&ClientMsg::Party(PartyCommand::Create {
            goal_tag: PartyGoalTag::FreeRoam,
            auto_approve: true,
        }))
        .await
        .unwrap();
    let party_id = match recv_until(&mut leader_ws, |m| {
        matches!(m, ServerMsg::PartySnapshot(Some(_)))
    })
    .await
    {
        ServerMsg::PartySnapshot(Some(p)) => p.party_id,
        _ => unreachable!(),
    };
    for (f_ws, f_cid) in [(&mut f1_ws, f1_cid), (&mut f2_ws, f2_cid)] {
        leader_ws
            .send_msg(&ClientMsg::Party(PartyCommand::Invite {
                target_char_id: f_cid,
            }))
            .await
            .unwrap();
        let _ = recv_until(f_ws, |m| matches!(m, ServerMsg::PartyInviteReceived { .. })).await;
        f_ws.send_msg(&ClientMsg::Party(PartyCommand::RespondInvite {
            party_id,
            accept: true,
        }))
        .await
        .unwrap();
        let _ = recv_until(f_ws, |m| matches!(m, ServerMsg::PartySnapshot(Some(_)))).await;
    }

    // 3. Follower cannot MoveTo independently
    f1_ws
        .send_msg(&ClientMsg::MoveTo { x: 28, y: 21 })
        .await
        .unwrap();
    let f1_err = recv_until(&mut f1_ws, |m| matches!(m, ServerMsg::Error { .. })).await;
    assert!(matches!(
        f1_err,
        ServerMsg::Error {
            code: GameErrorCode::PartyFollowerCannotMove,
            ..
        }
    ));

    // 4. Leader walks inside 万灵古坛 (`shrine` zone) until battle starts -> all 3 receive same BattleStart
    let shrine_route = [(27u16, 21u16), (28, 21), (29, 21), (30, 21), (29, 21), (28, 21)];
    let lead_snap = walk_until_battle(&mut leader_ws, &shrine_route).await;
    let f1_snap = match recv_until(&mut f1_ws, |m| matches!(m, ServerMsg::BattleStart(_))).await {
        ServerMsg::BattleStart(s) => s,
        _ => unreachable!(),
    };
    let f2_snap = match recv_until(&mut f2_ws, |m| matches!(m, ServerMsg::BattleStart(_))).await {
        ServerMsg::BattleStart(s) => s,
        _ => unreachable!(),
    };
    assert_eq!(lead_snap.battle_id, f1_snap.battle_id);
    assert_eq!(lead_snap.battle_id, f2_snap.battle_id);
    let human_team_a = lead_snap
        .units
        .iter()
        .filter(|u| u.unit_ref.side == BattleSide::TeamA && !u.is_pet)
        .count();
    assert_eq!(human_team_a, 3, "all 3 Following party members must enter TeamA");

    gw.shutdown();
}
