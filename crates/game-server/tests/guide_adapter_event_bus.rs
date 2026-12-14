//! Integration tests for `guide_adapter` thin adapter, real gameplay event-driven progression,
//! anti-bypass reward gating, quiz submission, and live WebSocket gateway pushes.

use std::time::Duration;

use game_data::{ClassId, GameData};
use game_server::auth::AuthCharService;
use game_server::char_sect::create_wanderer;
use game_server::db::{now_unix_ms, params, Database};
use game_server::guide_adapter::{
    ack_tutorial_tip, claim_step_reward_tx, query_guide_snapshot, record_domain_event,
    replay_chapter_tx, skip_guide_tx, submit_quiz_answer_tx,
};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    ClientMsg, GameErrorCode, GuideClientMsg, GuideServerMsg, HeroAppearance, ServerMsg,
    TalentAllocation, WireGuideMode,
};
use xianguide::GuideDomainEvent;

async fn recv_within(client: &mut WsBinaryClient, ms: u64) -> Option<ServerMsg> {
    tokio::time::timeout(Duration::from_millis(ms), client.recv_msg())
        .await
        .ok()
        .and_then(|r| r.ok())
}

#[test]
fn authoritative_event_bus_blocks_bypass_and_advances_on_real_domain_events() {
    let db = Database::open_in_memory().expect("in-memory Turso db");
    let data = GameData::load_embedded().expect("embedded GameData");
    let acc = AuthCharService::register(&db, "guide_bus_u1", "secret_pass_123").unwrap();
    let (cid, _) = create_wanderer(&db, &data, acc, "青莲散修", &HeroAppearance::default())
        .expect("create wanderer");

    let now = now_unix_ms();
    let snap0 = query_guide_snapshot(&db, &data, cid, now).expect("query initial snapshot");
    assert_eq!(snap0.mode, WireGuideMode::Active);
    assert_eq!(snap0.current_step_id.as_deref(), Some("ch1_01_world_hud"));
    assert_eq!(snap0.total_count, 28);

    // 1. Cannot claim reward without completing the real gameplay predicate
    let bypass_err = claim_step_reward_tx(&db, &data, cid, "ch1_01_world_hud", now + 10)
        .expect_err("must reject claiming uncompleted step");
    assert_eq!(bypass_err.error_code(), GameErrorCode::GuideStepNotCompleted);

    // 2. Real WorldHudExplored completes ch1_01_world_hud and unlocks ch1_02_select_sect
    let out1 = record_domain_event(&db, &data, cid, &GuideDomainEvent::WorldHudExplored, now + 20)
        .expect("record hud explored")
        .expect("character exists");
    assert_eq!(out1.newly_completed_steps, vec!["ch1_01_world_hud"]);
    assert_eq!(out1.unlocked_steps, vec!["ch1_02_select_sect"]);

    // 3. Claim reward once -> credits +3000 silver; second claim rejected atomically
    let r1 = claim_step_reward_tx(&db, &data, cid, "ch1_01_world_hud", now + 30).expect("claim 1");
    assert_eq!(r1.granted_silver, 3_000);
    let silver: i64 = db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT silver FROM characters WHERE char_id = ?1",
                params![cid as i64],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(silver, 103_000);

    let r2 = claim_step_reward_tx(&db, &data, cid, "ch1_01_world_hud", now + 40)
        .expect_err("second claim must fail");
    assert_eq!(r2.error_code(), GameErrorCode::GuideRewardAlreadyClaimed);

    // 4. Chain SectSelected -> TalentsAllocated -> First Spar -> VigorEarned + TipAck
    let _ = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::SectSelected {
            class_id: "tianjian".into(),
        },
        now + 50,
    )
    .unwrap();
    let _ = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::TalentsAllocated { points_spent: 2 },
        now + 60,
    )
    .unwrap();
    let _ = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::BattleCompleted {
            battle_kind: "dao_sparring".into(),
            drill_id: Some("drill_first_spar".into()),
            won: true,
        },
        now + 70,
    )
    .unwrap();
    let _ = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::VigorEarned {
            delta: 20,
            total_vigor: 140,
        },
        now + 80,
    )
    .unwrap();
    let ack = ack_tutorial_tip(&db, &data, cid, "ch2_01_vigor_loop", 2400, true, now + 90)
        .expect("ack vigor tip");
    assert_eq!(ack.newly_completed_steps, vec!["ch2_01_vigor_loop"]);
    assert_eq!(ack.unlocked_steps, vec!["ch2_02_learn_life_skill"]);

    // 5. Veteran skip & chapter replay + counterfactual quiz submission in replay chapter ch3
    let skipped = skip_guide_tx(&db, &data, cid, true, now + 100).expect("skip guide");
    assert_eq!(skipped.signal.telemetry_tag, "veteran_skip");

    let replayed = replay_chapter_tx(&db, &data, cid, "ch3", now + 110).expect("replay ch3");
    assert_eq!(replayed.replay_chapter_id.as_deref(), Some("ch3"));

    let wrong = submit_quiz_answer_tx(
        &db,
        &data,
        cid,
        "ch3_04_potential_and_jade",
        "quiz_ch3_potential_jade",
        0,
        1500,
        now + 120,
    )
    .expect("wrong quiz eval");
    assert!(!wrong.correct);

    let right = submit_quiz_answer_tx(
        &db,
        &data,
        cid,
        "ch3_04_potential_and_jade",
        "quiz_ch3_potential_jade",
        1,
        2800,
        now + 130,
    )
    .expect("right quiz eval");
    assert!(right.correct);
}

#[tokio::test]
async fn ws_gateway_guide_hooks_push_live_completions_on_real_gameplay_actions() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start gateway");
    let mut client = WsBinaryClient::connect(gw.local_addr)
        .await
        .expect("connect ws");

    client
        .send_msg(&ClientMsg::Register {
            username: "ws_guide_novice".into(),
            password: "strong_password_123".into(),
        })
        .await
        .unwrap();
    let _ = recv_within(&mut client, 3000).await.expect("LoginOk");

    client
        .send_msg(&ClientMsg::CreateWanderer {
            name: "问道童子".into(),
            appearance: HeroAppearance::default(),
        })
        .await
        .unwrap();
    let _ = recv_within(&mut client, 3000).await.expect("CharSnapshot");

    // Opt into XianGuide via QueryGuideState
    client
        .send_msg(&ClientMsg::Guide(GuideClientMsg::QueryGuideState))
        .await
        .unwrap();
    let msg = recv_within(&mut client, 3000).await.expect("GuideStateSync");
    match msg {
        ServerMsg::Guide(GuideServerMsg::GuideStateSync(snap)) => {
            assert_eq!(snap.mode, WireGuideMode::Active);
            assert_eq!(snap.current_step_id.as_deref(), Some("ch1_01_world_hud"));
        }
        other => panic!("expected GuideStateSync, got {other:?}"),
    }

    // EnterMap + MoveTo triggers WorldHudExplored -> auto-completes ch1_01_world_hud!
    client
        .send_msg(&ClientMsg::EnterMap {
            map_id: "M01".into(),
        })
        .await
        .unwrap();
    let _ = recv_within(&mut client, 3000).await.expect("MapEntered");

    client
        .send_msg(&ClientMsg::MoveTo { x: 12, y: 12 })
        .await
        .unwrap();

    let mut saw_step1 = false;
    for _ in 0..6 {
        if let Some(ServerMsg::Guide(GuideServerMsg::GuideStepCompleted { step_id, .. })) =
            recv_within(&mut client, 500).await
        {
            if step_id == "ch1_01_world_hud" {
                saw_step1 = true;
                break;
            }
        }
    }
    assert!(saw_step1, "MoveTo must trigger live ch1_01_world_hud completion");

    // Real SelectSect triggers live completion of ch1_02_select_sect
    client
        .send_msg(&ClientMsg::SelectSect {
            class_id: ClassId::Tianjian,
        })
        .await
        .unwrap();
    let mut saw_step2 = false;
    for _ in 0..6 {
        if let Some(ServerMsg::Guide(GuideServerMsg::GuideStepCompleted { step_id, .. })) =
            recv_within(&mut client, 500).await
        {
            if step_id == "ch1_02_select_sect" {
                saw_step2 = true;
                break;
            }
        }
    }
    assert!(saw_step2, "SelectSect must trigger live ch1_02_select_sect completion");

    // Real AllocateTalents triggers live completion of ch1_03_allocate_talents
    client
        .send_msg(&ClientMsg::AllocateTalents {
            allocations: vec![TalentAllocation {
                talent_id: "tj_single_focus".into(),
                rank: 1,
            }],
        })
        .await
        .unwrap();
    let mut saw_step3 = false;
    for _ in 0..6 {
        if let Some(ServerMsg::Guide(GuideServerMsg::GuideStepCompleted { step_id, .. })) =
            recv_within(&mut client, 500).await
        {
            if step_id == "ch1_03_allocate_talents" {
                saw_step3 = true;
                break;
            }
        }
    }
    assert!(
        saw_step3,
        "AllocateTalents must trigger live ch1_03_allocate_talents completion"
    );

    gw.shutdown();
}
