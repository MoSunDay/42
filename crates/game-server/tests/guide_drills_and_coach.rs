//! Integration tests for all 4 XianGuide deterministic tutorial drills, 5v5 Graduation Trial,
//! Oracle Chinese coaching replay report, latency budget (<800ms), and Modality-B telemetry rows.

use std::time::{Duration, Instant};

use game_data::{ClassId, GameData};
use game_server::auth::AuthCharService;
use game_server::db::{now_unix_ms, Database};
use game_server::guide_adapter::run_guide_drill;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    ClientMsg, GuideClientMsg, GuideServerMsg, HeroAppearance, ServerMsg, TalentAllocation,
};

#[test]
fn all_four_tutorial_drills_and_graduation_produce_coach_reports_and_telemetry_under_800ms() {
    let db = Database::open_in_memory().expect("in-memory Turso db");
    let data = GameData::load_embedded().expect("embedded GameData");
    let acc = AuthCharService::register(&db, "guide_drill_u1", "secret_pass_123").unwrap();
    let (cid, _) = AuthCharService::create_character(&db, &data, acc, "演武宗师", ClassId::Tianjian)
        .expect("create character");
    let now = now_unix_ms();

    for (idx, drill_id) in [
        "drill_first_spar",
        "drill_artifact_med",
        "drill_formation_marks",
        "drill_graduation_5v5",
    ]
    .iter()
    .enumerate()
    {
        let t0 = Instant::now();
        let receipt = run_guide_drill(&db, &data, cid, drill_id, now + (idx as i64) * 1000)
            .expect("drill execution must succeed");
        let elapsed_ms = t0.elapsed().as_millis();

        assert_eq!(receipt.drill_id, *drill_id);
        assert!(receipt.turns_played >= 1, "{drill_id} must run >= 1 turn");
        assert!(
            !receipt.coach_summary.turns.is_empty(),
            "{drill_id} must produce per-turn coach summary"
        );
        assert!(
            !receipt.coach_summary.summary_zh.is_empty(),
            "{drill_id} must produce Chinese summary"
        );
        assert!(
            elapsed_ms < 800,
            "{drill_id} coach latency {elapsed_ms}ms exceeded 800ms P95 budget"
        );
    }

    // Verify anonymized Modality-B combat pairs were persisted into ai_guide_combat_pairs
    let pair_count: i64 = db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT COUNT(1) FROM ai_guide_combat_pairs WHERE length(anon_player_id) = 64",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert!(
        pair_count >= 4,
        "4 drills must persist >= 4 anonymized combat telemetry rows, got {pair_count}"
    );
}

#[tokio::test]
async fn ws_start_guide_drill_returns_coach_report_and_completes_ch1_04_first_spar() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start gateway");
    let mut client = WsBinaryClient::connect(gw.local_addr)
        .await
        .expect("connect ws");

    client
        .send_msg(&ClientMsg::Register {
            username: "ws_drill_novice".into(),
            password: "strong_password_123".into(),
        })
        .await
        .unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(3), client.recv_msg())
        .await
        .unwrap()
        .unwrap();

    client
        .send_msg(&ClientMsg::CreateWanderer {
            name: "演武童子".into(),
            appearance: HeroAppearance::default(),
        })
        .await
        .unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(3), client.recv_msg())
        .await
        .unwrap()
        .unwrap();

    // Opt into guide, complete steps 1..3 via real actions
    client
        .send_msg(&ClientMsg::Guide(GuideClientMsg::QueryGuideState))
        .await
        .unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(3), client.recv_msg())
        .await
        .unwrap()
        .unwrap();

    client
        .send_msg(&ClientMsg::EnterMap { map_id: "M01".into() })
        .await
        .unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(2), client.recv_msg()).await;
    client.send_msg(&ClientMsg::MoveTo { x: 11, y: 11 }).await.unwrap();
    client
        .send_msg(&ClientMsg::SelectSect { class_id: ClassId::Tianjian })
        .await
        .unwrap();
    client
        .send_msg(&ClientMsg::AllocateTalents {
            allocations: vec![TalentAllocation {
                talent_id: "tj_single_focus".into(),
                rank: 1,
            }],
        })
        .await
        .unwrap();
    // Drain prior messages briefly
    for _ in 0..10 {
        if tokio::time::timeout(Duration::from_millis(80), client.recv_msg())
            .await
            .is_err()
        {
            break;
        }
    }

    // Launch drill_first_spar via WS StartGuideDrill!
    client
        .send_msg(&ClientMsg::Guide(GuideClientMsg::StartGuideDrill {
            drill_id: "drill_first_spar".into(),
        }))
        .await
        .unwrap();

    let mut saw_coach = false;
    let mut saw_step4_done = false;
    for _ in 0..8 {
        let Ok(Ok(msg)) = tokio::time::timeout(Duration::from_secs(2), client.recv_msg()).await
        else {
            break;
        };
        match msg {
            ServerMsg::Guide(GuideServerMsg::GuideCoachReport(rep)) => {
                assert_eq!(rep.drill_id, "drill_first_spar");
                assert!(!rep.turns.is_empty());
                saw_coach = true;
            }
            ServerMsg::Guide(GuideServerMsg::GuideStepCompleted { step_id, .. })
                if step_id == "ch1_04_first_spar" =>
            {
                saw_step4_done = true;
            }
            _ => {}
        }
        if saw_coach && saw_step4_done {
            break;
        }
    }
    assert!(saw_coach, "StartGuideDrill must return GuideCoachReport");
    assert!(
        saw_step4_done,
        "Winning drill_first_spar must complete ch1_04_first_spar"
    );

    gw.shutdown();
}
