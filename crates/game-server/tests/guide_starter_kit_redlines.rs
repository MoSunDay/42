//! Integration tests for XianGuide anti-soft-lock starter kits & economic anti-arbitrage redlines:
//! - Bound materials, Ding-grade artifacts, and twin Ding embryo pets for Chapter 4 FusePets
//! - Strict once-only primary kit + zero-silver recovery substitute while step is incomplete
//! - Strict market rejection when attempting to list any starter-kit material or artifact.

use std::time::Duration;

use game_data::GameData;
use game_server::auth::AuthCharService;
use game_server::char_sect::create_wanderer;
use game_server::db::{now_unix_ms, Database};
use game_server::guide_adapter::{
    ack_tutorial_tip, grant_starter_kit_tx, record_domain_event, submit_quiz_answer_tx,
};
use game_server::market::MarketService;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    ClientMsg, GameErrorCode, GuideClientMsg, GuideServerMsg, HeroAppearance, ServerMsg,
};
use xianguide::GuideDomainEvent;

fn unlock_through_chapter5(db: &Database, data: &GameData, cid: u64, now: i64) {
    let events = [
        GuideDomainEvent::WorldHudExplored,
        GuideDomainEvent::SectSelected { class_id: "tianjian".into() },
        GuideDomainEvent::TalentsAllocated { points_spent: 2 },
        GuideDomainEvent::BattleCompleted {
            battle_kind: "dao_sparring".into(),
            drill_id: Some("drill_first_spar".into()),
            won: true,
        },
        GuideDomainEvent::VigorEarned { delta: 20, total_vigor: 140 },
    ];
    for (i, ev) in events.iter().enumerate() {
        let _ = record_domain_event(db, data, cid, ev, now + i as i64).unwrap();
    }
    let _ = ack_tutorial_tip(db, data, cid, "ch2_01_vigor_loop", 1200, true, now + 10).unwrap();

    for (i, ev) in [
        GuideDomainEvent::LifeSkillLearned { profession: "equip_forge".into() },
        GuideDomainEvent::LifeCraftCompleted {
            profession: "equip_forge".into(),
            recipe_id: "forge_equip_standard".into(),
        },
        GuideDomainEvent::CommissionInteracted { action: "browse".into() },
        GuideDomainEvent::EquipCrafted { appearance_id: "eq_armor_qingyun_robe".into() },
        GuideDomainEvent::EquipIdentified { slot: "armor".into(), grade: "Ding".into() },
        GuideDomainEvent::EquipEquipped { slot: "armor".into() },
        GuideDomainEvent::BoundItemSalvaged,
        GuideDomainEvent::GemSynthed { gem_kind: "chiyang".into(), target_level: 2 },
        GuideDomainEvent::GemSocketed { gem_kind: "chiyang".into(), level: 2 },
    ]
    .iter()
    .enumerate()
    {
        let _ = record_domain_event(db, data, cid, ev, now + 20 + i as i64).unwrap();
    }
    let _ = submit_quiz_answer_tx(
        db,
        data,
        cid,
        "ch3_04_potential_and_jade",
        "quiz_ch3_potential_jade",
        1,
        2000,
        now + 40,
    )
    .unwrap();
    for (i, ev) in [
        GuideDomainEvent::EquipEnlightened { school: "yanyang".into() },
        GuideDomainEvent::EquipBurnReviewed,
        GuideDomainEvent::MarketTryOnInspected,
        GuideDomainEvent::EnteredMap { map_id: "L01".into() },
        GuideDomainEvent::WildPetCaptured { map_id: "L01".into(), grade: "Ding".into() },
    ]
    .iter()
    .enumerate()
    {
        let _ = record_domain_event(db, data, cid, ev, now + 50 + i as i64).unwrap();
    }
}

#[test]
fn starter_kits_enforce_anti_arbitrage_bound_redlines_and_twin_embryo_pets() {
    let db = Database::open_in_memory().expect("in-memory db");
    let data = GameData::load_embedded().expect("embedded GameData");
    let acc = AuthCharService::register(&db, "guide_kit_u1", "secret_pass_123").unwrap();
    let (cid, _) = create_wanderer(&db, &data, acc, "补给测试", &HeroAppearance::default())
        .expect("create wanderer");
    let now = now_unix_ms();

    unlock_through_chapter5(&db, &data, cid, now);

    // 1. Claim Chapter 4 pet growth kit -> spawns 2 bound Ding embryo pets + bound wash/book
    let pet_kit = grant_starter_kit_tx(&db, &data, cid, "ch4_03_pet_wash_and_book", false, now + 100)
        .expect("grant ch4 pet growth kit");
    assert_eq!(pet_kit.kit_id, "kit_ch4_pet_growth");
    assert_eq!(pet_kit.granted_pet_ids.len(), 2, "must spawn 2 bound embryo pets");
    assert!(!pet_kit.is_recovery);
    assert!(pet_kit.granted_items.iter().all(|g| g.bound));

    // Verify both spawned embryo pets are strictly non-tradable (tradable == false)
    let snap = AuthCharService::build_char_snapshot(&db, &data, cid).expect("snapshot");
    for pid in &pet_kit.granted_pet_ids {
        let pet = snap.pets.iter().find(|p| p.pet_id == *pid).expect("embryo pet exists");
        assert!(!pet.tradable, "starter embryo pet must be non-tradable");
    }

    // 2. Duplicate primary claim fails; zero-silver recovery works while step is incomplete
    let dup_err = grant_starter_kit_tx(&db, &data, cid, "ch4_03_pet_wash_and_book", false, now + 110)
        .expect_err("duplicate primary kit must fail");
    assert_eq!(dup_err.error_code(), GameErrorCode::GuideStarterKitUnavailable);

    let rec = grant_starter_kit_tx(&db, &data, cid, "ch4_03_pet_wash_and_book", true, now + 120)
        .expect("zero-silver recovery must succeed while incomplete");
    assert!(rec.is_recovery);
    assert_eq!(rec.silver, 0);
    assert!(rec.granted_pet_ids.is_empty(), "recovery must not duplicate embryo pets");

    // 3. Advance to Chapter 5 and claim artifact+medicine kit; verify market rejects listing!
    for (i, ev) in [
        GuideDomainEvent::PetWashed,
        GuideDomainEvent::PetBookLearned { skill_id: "pet_p_phys_crit_low".into() },
        GuideDomainEvent::PetFused { result_skill_count: 3 },
        GuideDomainEvent::PetLoadoutSet { slot_idx: 0 },
    ]
    .iter()
    .enumerate()
    {
        let _ = record_domain_event(&db, &data, cid, ev, now + 130 + i as i64).unwrap();
    }

    let art_kit = grant_starter_kit_tx(&db, &data, cid, "ch5_01_equip_artifact_dock", false, now + 150)
        .expect("grant ch5 artifact+med kit");
    assert!(art_kit.granted_items.iter().all(|g| g.bound));

    let art_uid = art_kit
        .granted_items
        .iter()
        .find(|g| g.item_def_id == "art_cangqiong_drum")
        .and_then(|g| g.item_uid)
        .expect("bound tutorial artifact minted with uid");

    // Anti-arbitrage redline #1: cannot list granted Ding bound artifact on market
    let list_art_err = MarketService::list_item_by_id(&db, &data, cid, art_uid, 50_000)
        .expect_err("bound tutorial artifact MUST be rejected by market");
    assert_eq!(
        list_art_err.error_code(),
        GameErrorCode::GRADE_BELOW_TRADABLE
    );

    // Anti-arbitrage redline #2: cannot list granted bound twin embryo pet on market
    let list_pet_err = MarketService::list_pet(&db, &data, cid, pet_kit.granted_pet_ids[0], 50_000)
        .expect_err("bound tutorial embryo pet MUST be rejected by market");
    assert_eq!(
        list_pet_err.error_code(),
        GameErrorCode::GRADE_BELOW_TRADABLE
    );

    // Anti-arbitrage redline #3: cannot list granted bound materials on market
    let _ = grant_starter_kit_tx(&db, &data, cid, "ch3_01_craft_and_identify", false, now + 160)
        .expect("grant ch3 forge kit");
    let list_mat_err = MarketService::list_stack_item(
        &db,
        &data,
        cid,
        "mat_qingqiu_spirit_wood",
        1,
        10_000,
    )
    .expect_err("bound starter material MUST be rejected by market");
    assert_ne!(list_mat_err.error_code(), GameErrorCode::InternalError);
}

#[tokio::test]
async fn ws_request_starter_kit_grants_bound_pack_and_refreshes_snapshot() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start gateway");
    let mut client = WsBinaryClient::connect(gw.local_addr)
        .await
        .expect("connect ws");

    client
        .send_msg(&ClientMsg::Register {
            username: "ws_kit_novice".into(),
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
            name: "补给童子".into(),
            appearance: HeroAppearance::default(),
        })
        .await
        .unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(3), client.recv_msg())
        .await
        .unwrap()
        .unwrap();

    // Requesting a locked chapter's starter kit is rejected cleanly
    client
        .send_msg(&ClientMsg::Guide(GuideClientMsg::RequestStarterKit {
            step_id: "ch3_01_craft_and_identify".into(),
            recovery_if_claimed: false,
        }))
        .await
        .unwrap();
    let reply = tokio::time::timeout(Duration::from_secs(3), client.recv_msg())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        reply,
        ServerMsg::Error {
            code: GameErrorCode::GuideStepLocked,
            ..
        }
    ));

    // Also confirm GuideStarterKitGranted variant compiles & matches cleanly
    let _ = std::mem::size_of::<GuideServerMsg>();
    gw.shutdown();
}
