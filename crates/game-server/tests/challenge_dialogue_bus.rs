//! End-to-end WebSocket gateway tests for the unified XianTier NPC dialogue offer & guard bus.
//!
//! Covers:
//! 1. All 7 `DialogueChallengeKind` offers (`1★ 戊-` .. `7★ 甲+`), preview cards, and expansion domains (`B01`/`B02`/`L01`).
//! 2. `QueryStarRecords` across all 7 challenge kinds.
//! 3. Authoritative map/PVP/floor entry guards (`ActivityRequiresPvpMap`, `MapNotFound`, `BadRequest`).
//! 4. Party follower anti-bypass guard (`NotPartyLeader`).
//! 5. Live interactive `StartChallenge` with explicit `7★ 甲+` emitting `BattleStart` + `BattleTierAssigned`.

use game_data::{ChallengeStar, ClassId, DialogueChallengeKind, Grade};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    BattleSide, ChallengeTierCommand, ChallengeTierServerEvent, ClientMsg, GameErrorCode,
    PartyCommand, PartyGoalTag, ServerMsg,
};

async fn login_and_create(
    addr: std::net::SocketAddr,
    user: &str,
    name: &str,
) -> (WsBinaryClient, u64) {
    let mut c = WsBinaryClient::connect(addr).await.unwrap();
    c.send_msg(&ClientMsg::Login {
        username: user.into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    assert!(matches!(c.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));
    c.send_msg(&ClientMsg::CreateChar {
        name: name.into(),
        class_id: ClassId::Tianjian,
    })
    .await
    .unwrap();
    let cid = match c.recv_msg().await.unwrap() {
        ServerMsg::CharSnapshot(s) => s.char_id,
        other => panic!("expected CharSnapshot, got {other:?}"),
    };
    c.send_msg(&ClientMsg::EnterMap {
        map_id: "M01".into(),
    })
    .await
    .unwrap();
    assert!(matches!(c.recv_msg().await.unwrap(), ServerMsg::MapEntered { .. }));
    (c, cid)
}

async fn recv_non_aoi(c: &mut WsBinaryClient) -> ServerMsg {
    loop {
        let msg = c.recv_msg().await.unwrap();
        if !matches!(msg, ServerMsg::AoiSync { .. }) {
            return msg;
        }
    }
}

#[tokio::test]
async fn open_dialogue_returns_seven_star_offers_for_all_seven_challenge_kinds() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let (mut c, _cid) = login_and_create(gw.local_addr, "offer_all7", "七道问星客").await;

    let cases = [
        (DialogueChallengeKind::StarMansion, "M06", Some(101u64), None, false),
        (DialogueChallengeKind::StarMansion, "B01", Some(102u64), None, false),
        (DialogueChallengeKind::HexagramTrial, "M06", Some(201u64), None, false),
        (DialogueChallengeKind::HexagramTrial, "B02", Some(202u64), None, false),
        (DialogueChallengeKind::FivePeaksPurge, "M01", None, None, true),
        (DialogueChallengeKind::TaixuLabyrinth, "M01", None, None, true),
        (DialogueChallengeKind::NineHeavensTower, "M01", None, Some(15u8), false),
        (DialogueChallengeKind::DaoSparring, "M01", None, None, false),
        (DialogueChallengeKind::PetRealmHourlyBoss, "L01", Some(701u64), None, false),
    ];

    for (kind, map_id, spawn_id, floor, expected_lock) in cases {
        c.send_msg(&ClientMsg::ChallengeTier(ChallengeTierCommand::OpenDialogue {
            kind,
            map_id: map_id.into(),
            spawn_id,
            floor,
        }))
        .await
        .unwrap();

        let offer = match c.recv_msg().await.unwrap() {
            ServerMsg::ChallengeTier(ChallengeTierServerEvent::DialogueOffer(o)) => o,
            other => panic!("expected DialogueOffer for {kind:?}@{map_id}, got {other:?}"),
        };

        assert_eq!(offer.kind, kind);
        assert_eq!(offer.map_id, map_id);
        assert_eq!(offer.spawn_id, spawn_id);
        assert_eq!(offer.floor, floor);
        assert_eq!(offer.multi_stage_lock, expected_lock);
        assert!(!offer.npc_name.is_empty());
        assert!(!offer.dialogue_greeting.is_empty());
        assert!(offer.daily_limit > 0);
        assert_eq!(offer.options.len(), 7, "must return all 7 star options for {kind:?}");

        if kind == DialogueChallengeKind::NineHeavensTower {
            assert!(offer.dialogue_greeting.contains("第15层"));
            assert!(offer.npc_name.contains("第15层"));
        }

        let opt_1 = &offer.options[0];
        assert_eq!(opt_1.star, ChallengeStar::Star1WuMinus);
        assert_eq!(opt_1.gem_level, 0);
        assert!(!opt_1.burn_active);
        assert!(!opt_1.potential_active);

        let opt_6 = &offer.options[5];
        assert_eq!(opt_6.star, ChallengeStar::Star6Jia);
        assert_eq!(opt_6.gem_level, 6);
        assert!(!opt_6.burn_active);

        let opt_7 = &offer.options[6];
        assert_eq!(opt_7.star, ChallengeStar::Star7JiaPlus);
        assert_eq!(opt_7.gem_level, 10);
        assert!(opt_7.burn_active);
        assert!(opt_7.potential_active);
        assert!(opt_7.rare_treasure_mult_bps <= 22_000);

        let mut prev_silver = 0u32;
        for opt in &offer.options {
            assert!(opt.unlocked);
            assert!(opt.silver_mult_bps > prev_silver);
            prev_silver = opt.silver_mult_bps;
        }
    }

    // QueryStarRecords returns all 7 challenge kinds cleanly
    c.send_msg(&ClientMsg::ChallengeTier(ChallengeTierCommand::QueryStarRecords))
        .await
        .unwrap();
    match c.recv_msg().await.unwrap() {
        ServerMsg::ChallengeTier(ChallengeTierServerEvent::StarRecords { records }) => {
            assert_eq!(records.len(), 7);
            for (rec, expected_kind) in records.iter().zip(DialogueChallengeKind::all()) {
                assert_eq!(rec.kind, expected_kind);
                assert_eq!(rec.first_clear_stars_mask, 0);
            }
        }
        other => panic!("expected StarRecords, got {other:?}"),
    }
}

#[tokio::test]
async fn dialogue_guards_reject_illegal_maps_floors_and_party_followers() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let (mut leader, _leader_cid) = login_and_create(gw.local_addr, "guard_lead", "守关队长").await;
    let (mut follower, follower_cid) = login_and_create(gw.local_addr, "guard_fol", "随行队员").await;

    // 1. HexagramTrial on safe zone M01 -> ActivityRequiresPvpMap
    leader
        .send_msg(&ClientMsg::ChallengeTier(ChallengeTierCommand::OpenDialogue {
            kind: DialogueChallengeKind::HexagramTrial,
            map_id: "M01".into(),
            spawn_id: None,
            floor: None,
        }))
        .await
        .unwrap();
    assert!(matches!(
        recv_non_aoi(&mut leader).await,
        ServerMsg::Error { code: GameErrorCode::ActivityRequiresPvpMap, .. }
    ));

    // 2. PetRealmHourlyBoss outside L01 -> BadRequest
    leader
        .send_msg(&ClientMsg::ChallengeTier(ChallengeTierCommand::OpenDialogue {
            kind: DialogueChallengeKind::PetRealmHourlyBoss,
            map_id: "M01".into(),
            spawn_id: Some(1),
            floor: None,
        }))
        .await
        .unwrap();
    assert!(matches!(
        recv_non_aoi(&mut leader).await,
        ServerMsg::Error { code: GameErrorCode::BadRequest, .. }
    ));

    // 3. Unknown map M99 -> MapNotFound
    leader
        .send_msg(&ClientMsg::ChallengeTier(ChallengeTierCommand::OpenDialogue {
            kind: DialogueChallengeKind::DaoSparring,
            map_id: "M99".into(),
            spawn_id: None,
            floor: None,
        }))
        .await
        .unwrap();
    assert!(matches!(
        recv_non_aoi(&mut leader).await,
        ServerMsg::Error { code: GameErrorCode::MapNotFound, .. }
    ));

    // 4. NineHeavensTower invalid floor 99 -> BadRequest
    leader
        .send_msg(&ClientMsg::ChallengeTier(ChallengeTierCommand::OpenDialogue {
            kind: DialogueChallengeKind::NineHeavensTower,
            map_id: "M01".into(),
            spawn_id: None,
            floor: Some(99),
        }))
        .await
        .unwrap();
    assert!(matches!(
        recv_non_aoi(&mut leader).await,
        ServerMsg::Error { code: GameErrorCode::BadRequest, .. }
    ));

    // 5. Form party: follower must be blocked with NotPartyLeader
    leader
        .send_msg(&ClientMsg::Party(PartyCommand::Create {
            goal_tag: PartyGoalTag::StarMansion,
            auto_approve: true,
        }))
        .await
        .unwrap();
    let mut party_id = None;
    for _ in 0..6 {
        match recv_non_aoi(&mut leader).await {
            ServerMsg::PartySnapshot(Some(p)) => {
                party_id = Some(p.party_id);
                break;
            }
            ServerMsg::AoiSync { .. } | ServerMsg::PartyEventNotice { .. } => {}
            other => panic!("expected PartySnapshot, got {other:?}"),
        }
    }
    let party_id = party_id.expect("leader must receive PartySnapshot");

    leader
        .send_msg(&ClientMsg::Party(PartyCommand::Invite {
            target_char_id: follower_cid,
        }))
        .await
        .unwrap();
    // Wait until follower receives PartyInviteReceived
    for _ in 0..6 {
        match recv_non_aoi(&mut follower).await {
            ServerMsg::PartyInviteReceived(_) => break,
            ServerMsg::AoiSync { .. } | ServerMsg::PartyEventNotice { .. } => {}
            other => panic!("expected PartyInviteReceived, got {other:?}"),
        }
    }
    follower
        .send_msg(&ClientMsg::Party(PartyCommand::RespondInvite {
            party_id,
            accept: true,
        }))
        .await
        .unwrap();
    // Wait until follower receives updated PartySnapshot with 2 members
    for _ in 0..8 {
        match recv_non_aoi(&mut follower).await {
            ServerMsg::PartySnapshot(Some(p)) if p.members.len() == 2 => break,
            ServerMsg::AoiSync { .. } | ServerMsg::PartyEventNotice { .. } => {}
            other => panic!("expected joined PartySnapshot, got {other:?}"),
        }
    }

    follower
        .send_msg(&ClientMsg::ChallengeTier(ChallengeTierCommand::OpenDialogue {
            kind: DialogueChallengeKind::DaoSparring,
            map_id: "M01".into(),
            spawn_id: None,
            floor: None,
        }))
        .await
        .unwrap();
    let mut saw_not_leader = false;
    for _ in 0..8 {
        match recv_non_aoi(&mut follower).await {
            ServerMsg::Error { code: GameErrorCode::NotPartyLeader, .. } => {
                saw_not_leader = true;
                break;
            }
            ServerMsg::PartySnapshot(_)
            | ServerMsg::PartyEventNotice { .. }
            | ServerMsg::AoiSync { .. } => {}
            other => panic!("unexpected msg for follower: {other:?}"),
        }
    }
    assert!(saw_not_leader, "following party member must be rejected with NotPartyLeader");

    // 6. Leader can launch interactive 7★ 甲+ StarMansion directly via StartChallenge
    leader
        .send_msg(&ClientMsg::ChallengeTier(ChallengeTierCommand::StartChallenge {
            kind: DialogueChallengeKind::StarMansion,
            star: Some(ChallengeStar::Star7JiaPlus),
            map_id: "M06".into(),
            spawn_id: Some(77),
            floor: None,
            interactive: true,
        }))
        .await
        .unwrap();

    let mut saw_battle_start = false;
    let mut saw_tier_assigned = false;
    for _ in 0..12 {
        match recv_non_aoi(&mut leader).await {
            ServerMsg::BattleStart(snap) => {
                let b_heroes: Vec<_> = snap
                    .units
                    .iter()
                    .filter(|u| u.unit_ref.side == BattleSide::TeamB && !u.is_pet)
                    .collect();
                assert_eq!(b_heroes.len(), 5);
                assert!(b_heroes.iter().all(|h| {
                    h.equipped_appearances
                        .iter()
                        .all(|a| a.grade == Grade::Jia && a.burn_active)
                }));
                saw_battle_start = true;
            }
            ServerMsg::ChallengeTier(ChallengeTierServerEvent::BattleTierAssigned {
                kind,
                star,
                gem_level,
                burn_active,
                ..
            }) => {
                assert_eq!(kind, DialogueChallengeKind::StarMansion);
                assert_eq!(star, ChallengeStar::Star7JiaPlus);
                assert_eq!(gem_level, 10);
                assert!(burn_active);
                saw_tier_assigned = true;
            }
            ServerMsg::PartySnapshot(_)
            | ServerMsg::PartyEventNotice { .. }
            | ServerMsg::AoiSync { .. } => {}
            other => panic!("unexpected msg after StartChallenge: {other:?}"),
        }
        if saw_battle_start && saw_tier_assigned {
            break;
        }
    }
    assert!(saw_battle_start && saw_tier_assigned);
}
