//! End-to-end WebSocket + Turso acceptance suite for XianTier (`1★ 戊-` .. `7★ 甲+`).
//! 1. Three-anchor live loadouts (`1★ 戊-`, `6★ 甲`, `7★ 甲+`) in StarMansion & HexagramTrial.
//! 2. Full WS flow across ALL 7 `DialogueChallengeKind` entries + persisted `QueryStarRecords`.
//! 3. Reward monotonicity (`1★ < 3★ < 6★ < 7★`), zero equip drops, and `<= 2.20x` rare cap.
//! 4. Anti-tamper security: FivePeaks/Taixu lock, follower guard, invalid star `0`/`8`, legacy compat.

use std::net::SocketAddr;

use game_data::{ChallengeStar, ClassId, DialogueChallengeKind, GameData, Grade, ItemDomainRef};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    ActivityCommand, BattleSide, BattleSnapshot, ChallengeTierCommand, ChallengeTierServerEvent,
    ClientMsg, GameErrorCode, PartyCommand, PartyGoalTag, ServerMsg, TurnCommand,
};
use xiantier::parse_star_token_for_challenge;

async fn recv_non_aoi(c: &mut WsBinaryClient) -> ServerMsg {
    loop {
        let msg = c.recv_msg().await.unwrap();
        if !matches!(msg, ServerMsg::AoiSync { .. }) {
            return msg;
        }
    }
}

async fn recv_direct(c: &mut WsBinaryClient) -> ServerMsg {
    loop {
        let msg = recv_non_aoi(c).await;
        if !matches!(msg, ServerMsg::PartySnapshot(_) | ServerMsg::PartyEventNotice { .. }) {
            return msg;
        }
    }
}

async fn login_create_enter(addr: SocketAddr, user: &str, name: &str) -> (WsBinaryClient, u64, u64) {
    let mut c = WsBinaryClient::connect(addr).await.unwrap();
    c.send_msg(&ClientMsg::Login { username: user.into(), password: "pw".into() }).await.unwrap();
    assert!(matches!(recv_non_aoi(&mut c).await, ServerMsg::LoginOk { .. }));
    c.send_msg(&ClientMsg::CreateChar { name: name.into(), class_id: ClassId::Tianjian }).await.unwrap();
    let (cid, silver) = match recv_non_aoi(&mut c).await {
        ServerMsg::CharSnapshot(s) => (s.char_id, s.silver),
        other => panic!("expected CharSnapshot, got {other:?}"),
    };
    c.send_msg(&ClientMsg::EnterMap { map_id: "M01".into() }).await.unwrap();
    assert!(matches!(recv_non_aoi(&mut c).await, ServerMsg::MapEntered { .. }));
    (c, cid, silver)
}

async fn send_start(
    c: &mut WsBinaryClient,
    kind: DialogueChallengeKind,
    star: Option<ChallengeStar>,
    map_id: &str,
    spawn_id: Option<u64>,
    floor: Option<u8>,
    interactive: bool,
) {
    c.send_msg(&ClientMsg::ChallengeTier(ChallengeTierCommand::StartChallenge {
        kind,
        star,
        map_id: map_id.into(),
        spawn_id,
        floor,
        interactive,
    }))
    .await
    .unwrap();
}

async fn recv_battle_and_tier(c: &mut WsBinaryClient) -> (BattleSnapshot, ChallengeTierServerEvent) {
    let (mut snap, mut tier) = (None, None);
    for _ in 0..10 {
        match recv_non_aoi(c).await {
            ServerMsg::BattleStart(b) => snap = Some(b),
            ServerMsg::ChallengeTier(ev @ ChallengeTierServerEvent::BattleTierAssigned { .. }) => {
                tier = Some(ev);
            }
            ServerMsg::PartySnapshot(_) | ServerMsg::PartyEventNotice { .. } => {}
            other => panic!("unexpected msg waiting for BattleStart+Tier: {other:?}"),
        }
        if let (Some(s), Some(t)) = (snap.as_ref(), tier.as_ref()) {
            return (s.clone(), t.clone());
        }
    }
    panic!("missing BattleStart or BattleTierAssigned");
}

async fn retreat_battle(c: &mut WsBinaryClient, b: &BattleSnapshot) {
    c.send_msg(&ClientMsg::SubmitTurnCommand {
        battle_id: b.battle_id,
        turn: b.turn,
        char_cmd: TurnCommand::Retreat,
        pet_cmd: None,
    })
    .await
    .unwrap();
    for _ in 0..10 {
        match recv_non_aoi(c).await {
            ServerMsg::BattleEnd { .. } => return,
            ServerMsg::TurnResolution { .. } | ServerMsg::CharSnapshot(_) | ServerMsg::Life(_) => {}
            other => panic!("unexpected msg during retreat: {other:?}"),
        }
    }
    panic!("retreat did not finish battle cleanly");
}

async fn form_party_of_three(
    addr: SocketAddr,
    prefix: &str,
) -> (WsBinaryClient, WsBinaryClient, WsBinaryClient) {
    let (mut l, _, _) = login_create_enter(addr, &format!("{prefix}_l"), &format!("{prefix}甲")).await;
    let (mut f1, cid1, _) = login_create_enter(addr, &format!("{prefix}_1"), &format!("{prefix}乙")).await;
    let (mut f2, cid2, _) = login_create_enter(addr, &format!("{prefix}_2"), &format!("{prefix}丙")).await;

    l.send_msg(&ClientMsg::Party(PartyCommand::Create {
        goal_tag: PartyGoalTag::FivePeaks,
        auto_approve: true,
    }))
    .await
    .unwrap();
    let party_id = loop {
        if let ServerMsg::PartySnapshot(Some(p)) = recv_non_aoi(&mut l).await {
            break p.party_id;
        }
    };
    for (fol, fcid, len) in [(&mut f1, cid1, 2usize), (&mut f2, cid2, 3usize)] {
        l.send_msg(&ClientMsg::Party(PartyCommand::Invite { target_char_id: fcid })).await.unwrap();
        while !matches!(recv_non_aoi(fol).await, ServerMsg::PartyInviteReceived(_)) {}
        fol.send_msg(&ClientMsg::Party(PartyCommand::RespondInvite { party_id, accept: true })).await.unwrap();
        while !matches!(recv_non_aoi(fol).await, ServerMsg::PartySnapshot(Some(p)) if p.members.len() == len) {}
        while !matches!(recv_non_aoi(&mut l).await, ServerMsg::PartySnapshot(Some(p)) if p.members.len() == len) {}
    }
    (l, f1, f2)
}

#[tokio::test]
async fn scenario_1_three_anchor_live_loadouts_star_mansion_and_hexagram() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let (mut c, _, _) = login_create_enter(gw.local_addr, "e2e_s1", "三锚验真客").await;

    for kind in [DialogueChallengeKind::StarMansion, DialogueChallengeKind::HexagramTrial] {
        let mut hp_totals = Vec::new();
        for (star, exp_grade, exp_gem, exp_burn) in [
            (ChallengeStar::Star1WuMinus, Grade::Wu, 0u8, false),
            (ChallengeStar::Star6Jia, Grade::Jia, 6u8, false),
            (ChallengeStar::Star7JiaPlus, Grade::Jia, 10u8, true),
        ] {
            send_start(&mut c, kind, Some(star), "M06", Some(1), None, true).await;
            let (snap, ev) = recv_battle_and_tier(&mut c).await;
            assert!(matches!(
                ev,
                ChallengeTierServerEvent::BattleTierAssigned {
                    kind: k, star: s, gem_level, burn_active, ..
                } if (k, s, gem_level, burn_active) == (kind, star, exp_gem, exp_burn)
            ));
            let heroes: Vec<_> = snap.units.iter().filter(|u| u.unit_ref.side == BattleSide::TeamB && !u.is_pet).collect();
            let pets: Vec<_> = snap.units.iter().filter(|u| u.unit_ref.side == BattleSide::TeamB && u.is_pet).collect();
            assert_eq!((heroes.len(), pets.len()), (5, 5));
            for h in &heroes {
                assert_eq!(h.equipped_appearances.len(), 6);
                assert!(h.equipped_appearances.iter().all(|a| a.grade == exp_grade && a.burn_active == exp_burn));
            }
            for p in &pets {
                let meta = p.pet_meta.as_ref().expect("tiered NPC pet_meta");
                assert_eq!((meta.grade, meta.burn_active), (Some(exp_grade), exp_burn));
                if exp_burn {
                    assert_eq!(meta.skills.len(), 9);
                }
            }
            hp_totals.push(heroes.iter().map(|h| u64::from(h.max_hp)).sum::<u64>());
            retreat_battle(&mut c, &snap).await;
        }
        assert!(hp_totals[0] < hp_totals[1] && hp_totals[1] < hp_totals[2], "{kind:?} HP: {hp_totals:?}");
    }
}

#[tokio::test]
async fn scenario_2_all_seven_dialogue_challenges_full_ws_flow_and_records() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let (mut solo, _, _) = login_create_enter(gw.local_addr, "e2e_s2_solo", "单挑问星").await;

    // 1. StarMansion, 2. HexagramTrial, 7. PetRealmHourlyBoss (interactive via WS)
    for (kind, map_id, star, exp_heroes) in [
        (DialogueChallengeKind::StarMansion, "B01", ChallengeStar::Star6Jia, 5usize),
        (DialogueChallengeKind::HexagramTrial, "B02", ChallengeStar::Star7JiaPlus, 5usize),
        (DialogueChallengeKind::PetRealmHourlyBoss, "L01", ChallengeStar::Star7JiaPlus, 4usize),
    ] {
        solo.send_msg(&ClientMsg::ChallengeTier(ChallengeTierCommand::OpenDialogue {
            kind, map_id: map_id.into(), spawn_id: Some(9), floor: None,
        }))
        .await
        .unwrap();
        assert!(matches!(
            recv_direct(&mut solo).await,
            ServerMsg::ChallengeTier(ChallengeTierServerEvent::DialogueOffer(o)) if o.options.len() == 7
        ));
        send_start(&mut solo, kind, Some(star), map_id, Some(9), None, true).await;
        let (snap, _) = recv_battle_and_tier(&mut solo).await;
        let cnt = snap.units.iter().filter(|u| u.unit_ref.side == BattleSide::TeamB && !u.is_pet).count();
        assert_eq!(cnt, exp_heroes);
        retreat_battle(&mut solo, &snap).await;
    }

    let (mut l, _f1, _f2) = form_party_of_three(gw.local_addr, "e2e_s2").await;

    // 3. FivePeaks (locks 4★), 4. Taixu (locks 6★), 5. Tower (1★), 6. DaoSparring (7★ + milestone)
    send_start(&mut l, DialogueChallengeKind::FivePeaksPurge, Some(ChallengeStar::Star4Bing), "M01", None, None, false).await;
    assert!(matches!(
        recv_direct(&mut l).await,
        ServerMsg::ActivityFeedback { activity_id, summary, .. } if activity_id == "five_peaks_purge" && summary.contains("4★ 丙")
    ));

    for (kind, star, floor, expected_act) in [
        (DialogueChallengeKind::TaixuLabyrinth, ChallengeStar::Star6Jia, None, "taixu_labyrinth"),
        (DialogueChallengeKind::NineHeavensTower, ChallengeStar::Star1WuMinus, Some(1), "nine_heavens_tower"),
        (DialogueChallengeKind::DaoSparring, ChallengeStar::Star7JiaPlus, None, "dao_sparring"),
    ] {
        send_start(&mut l, kind, Some(star), "M01", None, floor, false).await;
        let mut saw_fb = false;
        for _ in 0..4 {
            match recv_direct(&mut l).await {
                ServerMsg::ActivityFeedback { activity_id, rewards_summary, .. } => {
                    assert_eq!(activity_id, expected_act);
                    if kind == DialogueChallengeKind::DaoSparring {
                        assert!(rewards_summary.iter().any(|s| s.contains("7★")));
                        assert!(rewards_summary.iter().any(|s| s.contains("首通荣誉")));
                    }
                    saw_fb = true;
                }
                ServerMsg::CharSnapshot(snap) if saw_fb => {
                    if kind == DialogueChallengeKind::TaixuLabyrinth {
                        let q = snap
                            .daily_quotas
                            .iter()
                            .find(|q| q.activity_id == "taixu_labyrinth")
                            .expect("taixu quota must exist in CharSnapshot");
                        assert_eq!(q.used_today, 1);
                        assert_eq!(q.banked_charges, 0);
                    }
                    break;
                }
                ServerMsg::CharSnapshot(_) => {}
                other => panic!("unexpected msg for {kind:?}: {other:?}"),
            }
        }
        assert!(saw_fb);
    }

    l.send_msg(&ClientMsg::ChallengeTier(ChallengeTierCommand::QueryStarRecords)).await.unwrap();
    match recv_direct(&mut l).await {
        ServerMsg::ChallengeTier(ChallengeTierServerEvent::StarRecords { records }) => {
            let dao = records.iter().find(|r| r.kind == DialogueChallengeKind::DaoSparring).unwrap();
            assert_eq!(dao.highest_cleared_star, Some(ChallengeStar::Star7JiaPlus));
            assert_ne!(dao.first_clear_stars_mask & ChallengeStar::Star7JiaPlus.bit_mask(), 0);
        }
        other => panic!("expected StarRecords, got {other:?}"),
    }
}

#[tokio::test]
async fn scenario_3_reward_monotonicity_zero_equip_drop_and_rare_cap() {
    let data = GameData::load_embedded().unwrap();
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let mut silver_deltas = Vec::new();

    for (idx, star) in [
        ChallengeStar::Star1WuMinus,
        ChallengeStar::Star3Ding,
        ChallengeStar::Star6Jia,
        ChallengeStar::Star7JiaPlus,
    ]
    .into_iter()
    .enumerate()
    {
        let (mut c, _, init_silver) =
            login_create_enter(gw.local_addr, &format!("e2e_s3_{idx}"), &format!("倍率号{idx}")).await;
        send_start(&mut c, DialogueChallengeKind::DaoSparring, Some(star), "M01", None, None, false).await;
        let mut after = init_silver;
        for _ in 0..4 {
            match recv_non_aoi(&mut c).await {
                ServerMsg::ActivityFeedback { rewards_summary, .. } => {
                    assert!(rewards_summary.iter().any(|s| s.contains(&format!("{}★", star.as_u8()))));
                }
                ServerMsg::CharSnapshot(snap) => {
                    after = snap.silver;
                    for st in &snap.inventory.stacks {
                        if let Some(def) = data.items.get(&st.item_def_id) {
                            assert!(!matches!(def.domain_ref, ItemDomainRef::Equipment { .. }));
                        }
                    }
                    break;
                }
                other => panic!("unexpected msg in scenario 3: {other:?}"),
            }
        }
        silver_deltas.push(after - init_silver);
    }

    assert!(
        silver_deltas[0] < silver_deltas[1]
            && silver_deltas[1] < silver_deltas[2]
            && silver_deltas[2] < silver_deltas[3],
        "silver deltas must strictly ascend: {silver_deltas:?}"
    );
    for star in ChallengeStar::all() {
        assert!(data.challenge_tier(star).unwrap().rare_treasure_mult_bps <= 22_000);
    }
}

#[tokio::test]
async fn scenario_4_anti_tamper_locks_follower_guard_invalid_star_and_legacy_compat() {
    let data = GameData::load_embedded().unwrap();
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let (mut leader, mut follower, _f2) = form_party_of_three(gw.local_addr, "e2e_s4").await;

    // 1 & 2. FivePeaks & Taixu lock 1★ on entry and reject mid-run switch to 7★
    for kind in [DialogueChallengeKind::FivePeaksPurge, DialogueChallengeKind::TaixuLabyrinth] {
        send_start(&mut leader, kind, Some(ChallengeStar::Star1WuMinus), "M01", None, None, false).await;
        assert!(matches!(recv_direct(&mut leader).await, ServerMsg::ActivityFeedback { .. }));
        if kind == DialogueChallengeKind::TaixuLabyrinth {
            assert!(matches!(recv_direct(&mut leader).await, ServerMsg::CharSnapshot(_)));
        }
        send_start(&mut leader, kind, Some(ChallengeStar::Star7JiaPlus), "M01", None, None, false).await;
        assert!(matches!(
            recv_direct(&mut leader).await,
            ServerMsg::Error { code: GameErrorCode::BadRequest, .. }
        ));
    }

    // 3. Party follower rejected on StartChallenge
    send_start(&mut follower, DialogueChallengeKind::DaoSparring, Some(ChallengeStar::Star7JiaPlus), "M01", None, None, false).await;
    assert!(matches!(
        recv_direct(&mut follower).await,
        ServerMsg::Error { code: GameErrorCode::NotPartyLeader, .. }
    ));

    // 4. Out-of-bounds stars (`0` / `8`) rejected
    assert!(ChallengeStar::from_u8(0).is_none() && ChallengeStar::from_u8(8).is_none());
    assert!(parse_star_token_for_challenge(&data, DialogueChallengeKind::StarMansion, "0").is_err());
    assert!(parse_star_token_for_challenge(&data, DialogueChallengeKind::StarMansion, "8").is_err());

    // 5. Legacy `ActivityCommand::StartDaoSparring` (no star) works seamlessly
    leader.send_msg(&ClientMsg::Activity(ActivityCommand::StartDaoSparring)).await.unwrap();
    assert!(matches!(
        recv_direct(&mut leader).await,
        ServerMsg::ActivityFeedback { activity_id, .. } if activity_id == "dao_sparring"
    ));
}
