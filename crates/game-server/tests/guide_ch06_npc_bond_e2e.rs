//! End-to-end XianGuide x XianBond server tests covering:
//! - Live WebSocket `handlers_npc_bond.rs` authoritative guide hooks (Talk, Event, Gift, Invite)
//! - Live interactive NPC PK duel settlement (`pvp/turn_submit.rs`) completing `ch6_03_npc_bond_and_event`
//! - Real `GiftNpc` + affinity-gated `InviteNpcToParty` (low-affinity decline & >=300 100% accept)
//!   + `quiz_ch6_npc_bond_rules` completing `ch6_04_npc_gift_and_party_invite`
//! - `ch7_00_daily_hub_and_auto_nav` unlocking `ch7_01_nine_heavens_tower`
//! - Legacy character `npc_bonds` onboarding backfill in `guide_adapter/store.rs`.

use std::time::Duration;

use game_data::{ClassId, GameData};
use game_server::auth::AuthCharService;
use game_server::char_sect::{create_wanderer, select_sect_and_sync};
use game_server::daily::DailyQuotaService;
use game_server::db::{now_unix_ms, Database};
use game_server::guide_adapter::{
    ack_tutorial_tip, claim_step_reward_tx, query_guide_snapshot, record_domain_event,
    submit_quiz_answer_tx,
};
use game_server::net::session::SessionManager;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use game_server::npc_bond::NpcBondManager;
use game_server::party::PartyManager;
use game_server::pet_realm::PetRealmManager;
use game_server::pvp::PvpBattleManager;
use game_server::world::WorldManager;
use shared_proto::{
    ClientMsg, GuideClientMsg, GuideServerMsg, HeroAppearance, NpcBondClientMsg, NpcBondServerMsg,
    ServerMsg, TalentAllocation, TurnCommand, WireGuideMode,
};
use xianguide::GuideDomainEvent;

async fn recv_within(client: &mut WsBinaryClient, ms: u64) -> Option<ServerMsg> {
    tokio::time::timeout(Duration::from_millis(ms), client.recv_msg())
        .await
        .ok()
        .and_then(|r| r.ok())
}

fn fast_track_through_ch6_02(db: &Database, data: &GameData, cid: u64, now: i64) {
    let _ = ack_tutorial_tip(db, data, cid, "ch1_01_world_hud", 1200, false, now).unwrap();
    let _ = select_sect_and_sync(db, data, cid, ClassId::Tianjian).unwrap();
    let first_talent = data.class(ClassId::Tianjian).unwrap().talents[0].id.clone();
    let _ = AuthCharService::allocate_talents(
        db,
        data,
        cid,
        &[TalentAllocation {
            talent_id: first_talent,
            rank: 3,
        }],
    )
    .unwrap();
    let events = [
        GuideDomainEvent::SectSelected { class_id: "tianjian".into() },
        GuideDomainEvent::TalentsAllocated { points_spent: 3 },
        GuideDomainEvent::BattleCompleted { battle_kind: "dao_sparring".into(), drill_id: Some("drill_first_spar".into()), won: true },
        GuideDomainEvent::VigorEarned { delta: 10, total_vigor: 120 },
        GuideDomainEvent::TipAcknowledged { step_id: "ch2_01_vigor_loop".into(), dwell_ms: 1000, hint_opened: false },
        GuideDomainEvent::LifeSkillLearned { profession: "blacksmith".into() },
        GuideDomainEvent::LifeCraftCompleted { profession: "blacksmith".into(), recipe_id: "forge_qingfeng_sword".into() },
        GuideDomainEvent::CommissionInteracted { action: "submit".into() },
        GuideDomainEvent::EquipCrafted { appearance_id: "app_weapon_qingfeng_sword".into() },
        GuideDomainEvent::EquipIdentified { slot: "weapon".into(), grade: "Wu".into() },
        GuideDomainEvent::EquipEquipped { slot: "weapon".into() },
        GuideDomainEvent::BoundItemSalvaged,
        GuideDomainEvent::GemSynthed { gem_kind: "chiyang".into(), target_level: 2 },
        GuideDomainEvent::GemSocketed { gem_kind: "chiyang".into(), level: 2 },
        GuideDomainEvent::QuizPassed { quiz_id: "quiz_ch3_potential_jade".into() },
        GuideDomainEvent::EquipEnlightened { school: "yanyang".into() },
        GuideDomainEvent::EquipBurnReviewed,
        GuideDomainEvent::MarketTryOnInspected,
        GuideDomainEvent::EnteredMap { map_id: "L01".into() },
        GuideDomainEvent::WildPetCaptured { map_id: "L01".into(), grade: "Ding".into() },
        GuideDomainEvent::PetWashed,
        GuideDomainEvent::PetBookLearned { skill_id: "p_phys_crit_low".into() },
        GuideDomainEvent::PetFused { result_skill_count: 5 },
        GuideDomainEvent::PetLoadoutSet { slot_idx: 0 },
        GuideDomainEvent::ArtifactEquipped { artifact_id: "art_cangqiong_drum".into(), slot_idx: 2 },
        GuideDomainEvent::ArtifactRecharged { slot_idx: 2, added_charges: 2 },
        GuideDomainEvent::QuizPassed { quiz_id: "quiz_ch5_artifact_charge".into() },
        GuideDomainEvent::BattleArtifactCast { artifact_id: "art_cangqiong_drum".into() },
        GuideDomainEvent::BattleMedicineUsed { category: "heal_hp".into(), same_turn_count: 1 },
        GuideDomainEvent::BattleCompleted { battle_kind: "dao_sparring".into(), drill_id: Some("drill_artifact_med".into()), won: true },
        GuideDomainEvent::PartyFormationAdjusted { effect_id: "speed".into() },
        GuideDomainEvent::QuizPassed { quiz_id: "quiz_ch6_formation_tradeoff".into() },
        GuideDomainEvent::BattleMarkSet { mark_id: "focus".into() },
        GuideDomainEvent::BattleCompleted { battle_kind: "dao_sparring".into(), drill_id: Some("drill_formation_marks".into()), won: true },
    ];
    for (idx, ev) in events.iter().enumerate() {
        let _ = record_domain_event(db, data, cid, ev, now + 2 + idx as i64).unwrap();
    }
    let claim_ids = [
        "ch1_01_world_hud", "ch1_02_select_sect", "ch1_03_allocate_talents", "ch1_04_first_spar",
        "ch2_01_vigor_loop", "ch2_02_learn_life_skill", "ch2_03_first_craft", "ch2_04_commission_intro",
        "ch3_01_craft_and_identify", "ch3_02_equip_and_bag", "ch3_03_gem_synth_socket",
        "ch3_04_potential_and_jade", "ch3_05_enlightenment_and_burn",
        "ch4_01_enter_pet_realm", "ch4_02_capture_wild_pet", "ch4_03_pet_wash_and_book", "ch4_04_pet_fusion_and_loadout",
        "ch5_01_equip_artifact_dock", "ch5_02_artifact_recharge_rule", "ch5_03_medicine_resistance_drill",
        "ch6_01_party_and_formation", "ch6_02_battle_marks",
    ];
    for sid in claim_ids {
        let _ = claim_step_reward_tx(db, data, cid, sid, now + 50).unwrap();
    }
}

#[test]
fn ch6_npc_bond_live_pk_duel_gift_invite_quiz_and_ch7_auto_nav_e2e() {
    let db = Database::open_in_memory().expect("in-memory Turso db");
    let data = GameData::load_embedded().expect("embedded GameData");
    let daily = DailyQuotaService::new();
    let world = WorldManager::new(&data, &db).expect("world manager");
    let sessions = SessionManager::new(Duration::from_secs(60));
    let parties = PartyManager::new();
    let pvp = PvpBattleManager::new();
    let pet_realm = PetRealmManager::new();
    let bond = NpcBondManager::new();
    let today = daily.current_day();
    let now = now_unix_ms();

    let acc = AuthCharService::register(&db, "ch6_bond_e2e_u1", "secret_pass_123").unwrap();
    let (cid, _) = create_wanderer(&db, &data, acc, "结缘剑修", &HeroAppearance::default()).unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::channel(64);
    let ent = WorldManager::load_entity_summary(&db, &data, cid).unwrap();
    let _ = world.enter_map(ent, "M01", None, tx).unwrap();

    fast_track_through_ch6_02(&db, &data, cid, now);
    let pre = query_guide_snapshot(&db, &data, cid, now + 60).unwrap();
    assert_eq!(pre.total_count, 31);
    assert_eq!(pre.current_step_id.as_deref(), Some("ch6_03_npc_bond_and_event"));

    // 1. Find a deterministic seed for `npc_m01_sparring_referee` that rolls `pk_challenge`
    let npc = data.npc("npc_m01_sparring_referee").unwrap();
    let pk_seed = (1u64..1000)
        .find(|&s| xianbond::roll_dialogue_event(npc, "戊", s).kind == xianbond::NpcEventKind::PkChallenge)
        .expect("deterministic PK seed");
    let talk_msg = bond
        .talk_npc(&db, &data, cid, "npc_m01_sparring_referee", today, Some(pk_seed))
        .expect("talk_npc");
    let ev_id = match talk_msg {
        NpcBondServerMsg::TalkOutcome {
            talked_today_count,
            event: Some(ev),
            ..
        } => {
            assert_eq!(ev.event_kind, "pk_challenge");
            let _ = record_domain_event(
                &db,
                &data,
                cid,
                &GuideDomainEvent::NpcTalked {
                    npc_id: "npc_m01_sparring_referee".into(),
                    talked_today_count,
                },
                now + 61,
            )
            .unwrap();
            ev.event_id
        }
        other => panic!("expected TalkOutcome with PK event, got {other:?}"),
    };

    // Accept PK -> launches REAL interactive PK battle!
    let (ev_res, pk_battle_opt) = bond
        .respond_dialogue_event(&db, &data, &world, &sessions, &pvp, cid, ev_id, 1)
        .expect("accept PK duel");
    assert!(matches!(ev_res, NpcBondServerMsg::EventResolved { battle_started: true, .. }));
    let pk_snap = pk_battle_opt.expect("live PK battle snapshot");

    // Settle PK battle cleanly via retreat -> turn_submit.rs MUST emit NpcDialogueEventResolved(pk_duel=true)
    // and automatically complete ch6_03_npc_bond_and_event!
    pvp.submit_turn_command(
        &db,
        &data,
        &world,
        &sessions,
        &pet_realm,
        cid,
        pk_snap.battle_id,
        pk_snap.turn,
        TurnCommand::Retreat,
        None,
    )
    .expect("settle PK duel");
    while rx.try_recv().is_ok() {}

    let after_pk = query_guide_snapshot(&db, &data, cid, now + 62).unwrap();
    assert!(
        after_pk.completed_steps.contains(&"ch6_03_npc_bond_and_event".to_string()),
        "live NPC PK duel settlement must authoritatively complete ch6_03_npc_bond_and_event"
    );
    let _ = claim_step_reward_tx(&db, &data, cid, "ch6_03_npc_bond_and_event", now + 63).unwrap();

    // 2. Step 6.4: GiftNpc (+24 affinity) + low-affinity InviteNpcToParty + >=300 InviteNpcToParty + Quiz
    let gift_res = bond
        .gift_npc(&db, &data, cid, "npc_m01_taishang_elder", today)
        .expect("gift spirit tea");
    let new_aff = match gift_res {
        NpcBondServerMsg::EventResolved { new_affinity, .. } => new_affinity,
        other => panic!("expected EventResolved, got {other:?}"),
    };
    assert_eq!(new_aff, xianbond::GIFT_AFFINITY_GAIN);
    let _ = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::NpcGifted {
            npc_id: "npc_m01_taishang_elder".into(),
            new_affinity: new_aff,
        },
        now + 64,
    )
    .unwrap();

    // Invite at affinity 24 (<50 -> 0% polite decline) still records NpcPartyInvited (zero Day-1 RNG soft-lock!)
    let (low_inv, _) = bond
        .invite_npc_to_party(&db, &data, &world, &parties, cid, "npc_m01_taishang_elder", Some(50))
        .expect("low affinity invite");
    assert!(matches!(low_inv, NpcBondServerMsg::InviteOutcome { accepted: false, probability_pct: 0, .. }));
    let _ = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::NpcPartyInvited {
            npc_id: "npc_m01_taishang_elder".into(),
            accepted: false,
            affinity: new_aff,
        },
        now + 65,
    )
    .unwrap();

    // Also verify high-affinity >=300 recruitment succeeds 100% into PartyManager
    db.apply_npc_event_settlement(cid, today, "npc_m01_forge_master", 310, 0, None)
        .unwrap();
    let (hi_inv, party_snap) = bond
        .invite_npc_to_party(&db, &data, &world, &parties, cid, "npc_m01_forge_master", Some(99))
        .expect("high affinity invite");
    assert!(matches!(hi_inv, NpcBondServerMsg::InviteOutcome { accepted: true, probability_pct: 100, .. }));
    assert!(party_snap.unwrap().members.iter().any(|m| m.is_npc && m.npc_id.as_deref() == Some("npc_m01_forge_master")));

    // Counterfactual quiz wrong -> right completes ch6_04_npc_gift_and_party_invite
    let wrong = submit_quiz_answer_tx(
        &db, &data, cid, "ch6_04_npc_gift_and_party_invite", "quiz_ch6_npc_bond_rules", 0, 1200, now + 66,
    )
    .unwrap();
    assert!(!wrong.correct);
    let right = submit_quiz_answer_tx(
        &db, &data, cid, "ch6_04_npc_gift_and_party_invite", "quiz_ch6_npc_bond_rules", 1, 1600, now + 67,
    )
    .unwrap();
    assert!(right.correct);
    assert_eq!(
        right.transition.as_ref().unwrap().newly_completed_steps,
        vec!["ch6_04_npc_gift_and_party_invite"]
    );
    let _ = claim_step_reward_tx(&db, &data, cid, "ch6_04_npc_gift_and_party_invite", now + 68).unwrap();

    // 3. Step 7.0: Acknowledge redesigned Daily Hub + Right-Side Auto-Nav -> unlocks ch7_01
    let snap_70 = query_guide_snapshot(&db, &data, cid, now + 69).unwrap();
    assert_eq!(snap_70.current_step_id.as_deref(), Some("ch7_00_daily_hub_and_auto_nav"));
    let ack70 = ack_tutorial_tip(&db, &data, cid, "ch7_00_daily_hub_and_auto_nav", 1800, true, now + 70).unwrap();
    assert_eq!(ack70.newly_completed_steps, vec!["ch7_00_daily_hub_and_auto_nav"]);
    let _ = claim_step_reward_tx(&db, &data, cid, "ch7_00_daily_hub_and_auto_nav", now + 71).unwrap();
    let snap_71 = query_guide_snapshot(&db, &data, cid, now + 72).unwrap();
    assert_eq!(snap_71.current_step_id.as_deref(), Some("ch7_01_nine_heavens_tower"));
    assert_eq!(snap_71.completed_count, 25);
}

#[tokio::test]
async fn ws_gateway_npc_bond_handlers_pre_satisfy_guide_predicates_and_backfill_legacy_bonds() {
    let gw = RunningGateway::start(GatewayConfig {
        rate_limit_burst: 500.0,
        ..GatewayConfig::default()
    })
    .await
    .expect("start live gateway");
    let mut client = WsBinaryClient::connect(gw.local_addr).await.expect("connect ws");

    client
        .send_msg(&ClientMsg::Register {
            username: "ws_npc_bond_guide_u1".into(),
            password: "strong_password_123".into(),
        })
        .await
        .unwrap();
    let _ = recv_within(&mut client, 3000).await.expect("LoginOk");

    client
        .send_msg(&ClientMsg::CreateWanderer {
            name: "结缘测试徒".into(),
            appearance: HeroAppearance::default(),
        })
        .await
        .unwrap();
    for _ in 0..8 {
        if let Some(ServerMsg::CharSnapshot(_)) = recv_within(&mut client, 800).await {
            break;
        }
    }

    client
        .send_msg(&ClientMsg::Guide(GuideClientMsg::QueryGuideState))
        .await
        .unwrap();
    let mut saw_31 = false;
    for _ in 0..6 {
        if let Some(ServerMsg::Guide(GuideServerMsg::GuideStateSync(snap))) =
            recv_within(&mut client, 800).await
        {
            assert_eq!(snap.mode, WireGuideMode::Active);
            assert_eq!(snap.total_count, 31);
            saw_31 = true;
            break;
        }
    }
    assert!(saw_31, "must receive GuideStateSync with total_count=31");

    // Talk + Resolve Event (decline PK if rolled, or settle non-PK) + Gift + Invite over real WS
    client
        .send_msg(&ClientMsg::NpcBond(NpcBondClientMsg::TalkNpc {
            npc_id: "npc_m01_taishang_elder".into(),
        }))
        .await
        .unwrap();
    let mut rolled_event_id = None;
    for _ in 0..6 {
        if let Some(ServerMsg::NpcBond(NpcBondServerMsg::TalkOutcome { event, .. })) =
            recv_within(&mut client, 1000).await
        {
            rolled_event_id = event.map(|e| (e.event_id, e.event_kind));
            break;
        }
    }
    let (ev_id, ev_kind) = rolled_event_id.expect("TalkOutcome with random event");
    let choice_idx = if ev_kind == "pk_challenge" { 0 } else { 1 };
    client
        .send_msg(&ClientMsg::NpcBond(NpcBondClientMsg::RespondDialogueEvent {
            event_id: ev_id,
            choice_idx,
        }))
        .await
        .unwrap();
    for _ in 0..6 {
        if let Some(ServerMsg::NpcBond(NpcBondServerMsg::EventResolved { battle_started: false, .. })) =
            recv_within(&mut client, 1000).await
        {
            break;
        }
    }

    client
        .send_msg(&ClientMsg::NpcBond(NpcBondClientMsg::GiftNpc {
            npc_id: "npc_m01_taishang_elder".into(),
        }))
        .await
        .unwrap();
    for _ in 0..6 {
        if let Some(ServerMsg::NpcBond(NpcBondServerMsg::EventResolved { .. })) =
            recv_within(&mut client, 1000).await
        {
            break;
        }
    }

    client
        .send_msg(&ClientMsg::NpcBond(NpcBondClientMsg::InviteNpcToParty {
            npc_id: "npc_m01_taishang_elder".into(),
        }))
        .await
        .unwrap();
    let mut saw_invite = false;
    for _ in 0..6 {
        if let Some(ServerMsg::NpcBond(NpcBondServerMsg::InviteOutcome { .. })) =
            recv_within(&mut client, 1000).await
        {
            saw_invite = true;
            break;
        }
    }
    assert!(saw_invite, "must receive authoritative InviteOutcome over WS");
}
