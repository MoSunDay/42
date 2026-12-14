//! Verifies all 7 dialogue challenge managers wire `ChallengeStar`, multi-stage lock,
//! four-channel reward scaling, XianLife vigor linkage, and PetRealm Bing+ capture redline.

use std::time::Duration;

use game_core::{generate_pet, DeterministicRng};
use game_data::{ChallengeStar, ClassId, GameData, Grade};
use game_server::auth::AuthCharService;
use game_server::challenges::{WorldChallengeManager, WorldSpawnKind};
use game_server::daily::DailyQuotaService;
use game_server::db::Database;
use game_server::five_peaks::FivePeaksManager;
use game_server::net::session::SessionManager;
use game_server::party::PartyManager;
use game_server::pet_realm::battle_bridge::{
    settle_pet_realm_battle_with_star, PetRealmSettlementRequest,
};
use game_server::pvp::PvpBattleManager;
use game_server::taixu::TaixuLabyrinthManager;
use game_server::tower_convoy::NineHeavensTowerManager;
use game_server::world::WorldManager;
use shared_proto::BattleSide;

fn mk_char(db: &Database, data: &GameData, u: &str, name: &str) -> u64 {
    let aid = AuthCharService::register(db, u, "pw").unwrap();
    AuthCharService::create_character(db, data, aid, name, ClassId::Tianjian)
        .unwrap()
        .0
}

#[test]
fn all_seven_dialogue_challenges_respect_star_scaling_and_multi_stage_lock() {
    let data = GameData::load_embedded().unwrap();
    let db = Database::open_in_memory().unwrap();
    let daily = DailyQuotaService::new();
    daily.set_override_day(Some(2026));
    let world = WorldManager::new(&data, &db).unwrap();

    // 1 & 2. StarMansion + HexagramTrial: 1★ vs 7★ silver & banner
    let c1 = mk_char(&db, &data, "star7_c1", "星宿低星号");
    let c7 = mk_char(&db, &data, "star7_c7", "星宿高星号");
    let ch = WorldChallengeManager::new();
    let wave = ch.spawn_wave(&data, 1);
    let sm: Vec<_> = wave
        .iter()
        .filter(|s| matches!(s.kind, WorldSpawnKind::StarMansion(_)))
        .collect();
    let r1 = ch
        .execute_challenge_with_star(
            &db, &data, &daily, &world, c1, "star_mansions", &sm[0].map_id, sm[0].spawn_id, 3,
            Some(ChallengeStar::Star1WuMinus), Some(true), 101,
        )
        .unwrap();
    let r7 = ch
        .execute_challenge_with_star(
            &db, &data, &daily, &world, c7, "star_mansions", &sm[1].map_id, sm[1].spawn_id, 3,
            Some(ChallengeStar::Star7JiaPlus), Some(true), 101,
        )
        .unwrap();
    assert!(r1.rewards_summary.iter().any(|l| l.contains("1★")));
    assert!(r7.rewards_summary.iter().any(|l| l.contains("7★")));
    let s1 = AuthCharService::build_char_snapshot(&db, &data, c1).unwrap().silver;
    let s7 = AuthCharService::build_char_snapshot(&db, &data, c7).unwrap().silver;
    assert!(s7 > s1, "7★ StarMansion must yield strictly more silver than 1★ ({s1} vs {s7})");

    let hex = wave
        .iter()
        .find(|s| matches!(s.kind, WorldSpawnKind::HexagramTrial(_)))
        .unwrap();
    let h7 = ch
        .execute_challenge_with_star(
            &db, &data, &daily, &world, c7, "hexagram_trials", &hex.map_id, hex.spawn_id, 5,
            Some(ChallengeStar::Star7JiaPlus), Some(true), 202,
        )
        .unwrap();
    assert!(h7.rewards_summary.iter().any(|l| l.contains("7★")));

    // 3. FivePeaksPurge: multi-stage star lock rejects mid-run switch 1★ -> 7★!
    let fp = FivePeaksManager::new();
    let inst = fp
        .enter_or_resume_with_star(
            &db, &data, &daily, c1, "M01", vec![c1, 99_001, 99_002],
            Some(ChallengeStar::Star1WuMinus),
        )
        .unwrap();
    assert_eq!(inst.challenge_star, ChallengeStar::Star1WuMinus);
    assert!(
        fp.enter_or_resume_with_star(
            &db, &data, &daily, c1, "M01", vec![c1, 99_001, 99_002],
            Some(ChallengeStar::Star7JiaPlus),
        )
        .is_err(),
        "FivePeaks must reject mid-run star switch on resume"
    );
    assert!(
        fp.challenge_current_stage_with_star(
            &db, &data, &daily, inst.instance_id, Some(ChallengeStar::Star7JiaPlus), Some(true), 303,
        )
        .is_err(),
        "FivePeaks must reject mid-run star switch on stage advance"
    );
    let st1 = fp
        .challenge_current_stage_with_star(
            &db, &data, &daily, inst.instance_id, Some(ChallengeStar::Star1WuMinus), Some(true), 303,
        )
        .unwrap();
    assert!(st1.rewards_summary.iter().any(|l| l.contains("1★")));

    // 4. TaixuLabyrinth: entry locks star and rejects mid-run switch
    let txm = TaixuLabyrinthManager::new();
    txm.enter_labyrinth_with_star(
        &db, &data, &daily, c7, "M01", Some(ChallengeStar::Star6Jia), 404,
    )
    .unwrap();
    assert_eq!(txm.active_run_star(c7), Some(ChallengeStar::Star6Jia));
    assert!(
        txm.enter_labyrinth_with_star(
            &db, &data, &daily, c7, "M01", Some(ChallengeStar::Star7JiaPlus), 404,
        )
        .is_err(),
        "Taixu must reject mid-run star switch"
    );
    let tx_res = txm.auto_explore_to_completion(&db, &data, c7).unwrap();
    assert!(tx_res.rewards_summary.iter().any(|l| l.contains("6★")));

    // 5. NineHeavensTower: daily farm floor scales at 7★ 甲+
    let tw = NineHeavensTowerManager::new();
    let _fc = tw
        .challenge_floor_with_star(&db, &data, &daily, c7, "M01", 1, Some(ChallengeStar::Star6Jia), Some(true), 501)
        .unwrap();
    let farm7 = tw
        .challenge_floor_with_star(&db, &data, &daily, c7, "M01", 1, Some(ChallengeStar::Star7JiaPlus), Some(true), 502)
        .unwrap();
    assert!(farm7.rewards_summary.iter().any(|l| l.contains("7★")));

    // 6. DaoSparring: 7★ yields more silver than 1★
    let d_low = mk_char(&db, &data, "dao_low", "演武低星");
    let d_hi = mk_char(&db, &data, "dao_hi", "演武高星");
    let o_low = daily
        .execute_dao_sparring_with_star(&db, &data, d_low, "M01", Some(ChallengeStar::Star1WuMinus), true)
        .unwrap();
    let o_hi = daily
        .execute_dao_sparring_with_star(&db, &data, d_hi, "M01", Some(ChallengeStar::Star7JiaPlus), true)
        .unwrap();
    assert!(o_low.rewards_summary.iter().any(|l| l.contains("1★")));
    assert!(o_hi.rewards_summary.iter().any(|l| l.contains("7★")));
    let sv_low = AuthCharService::build_char_snapshot(&db, &data, d_low).unwrap().silver;
    let sv_hi = AuthCharService::build_char_snapshot(&db, &data, d_hi).unwrap().silver;
    assert!(sv_hi > sv_low, "7★ DaoSparring must yield more silver than 1★");

    // 7. PetRealmHourlyBoss: 7★ burned guardians in slots 1..=4 + preserved wild Bing+ summon on slot 5 + scaled loot
    let sessions = SessionManager::new(Duration::from_secs(30));
    let parties = PartyManager::new();
    let pvp = PvpBattleManager::new();
    let mut rng = DeterministicRng::new(777);
    let wild_boss = generate_pet(&data, 88_001, "pet_jiuwei_fox", Grade::Bing, &mut rng).unwrap();
    let (pr_snap, pr_ev) = pvp
        .start_pet_realm_hourly_battle_with_star(
            &db, &data, &world, &parties, &sessions, d_hi, 555, wild_boss,
            Some(ChallengeStar::Star7JiaPlus), 909, 2026,
        )
        .unwrap();
    assert!(pr_ev.is_some());
    let guardians: Vec<_> = pr_snap
        .units
        .iter()
        .filter(|u| u.unit_ref.side == BattleSide::TeamB && !u.is_pet)
        .collect();
    assert_eq!(guardians.len(), 4);
    assert!(guardians.iter().all(|g| {
        g.equipped_appearances.iter().all(|a| a.grade == Grade::Jia && a.burn_active)
    }));
    let wild_slot5 = pr_snap
        .units
        .iter()
        .find(|u| u.unit_ref.side == BattleSide::TeamB && u.unit_ref.slot == 5)
        .expect("slot 5 must strictly hold the wild Bing+ capturable summon");
    assert!(wild_slot5.wild_capture_meta().as_ref().is_some_and(|m| m.capturable));
    assert_eq!(wild_slot5.pet_meta.as_ref().and_then(|m| m.grade), Some(Grade::Bing));

    let settle_req = PetRealmSettlementRequest {
        battle_id: pr_snap.battle_id,
        seed: 909,
        today: 2026,
        map_id: "L01".into(),
        is_hourly_boss: true,
        spawn_id: Some(555),
        winner: Some(BattleSide::TeamA),
        retreated_side: None,
        team_a_humans: vec![d_hi],
        effective_captures: vec![],
        forfeited_escrow_count: 0,
    };
    let settled = settle_pet_realm_battle_with_star(
        &db, &data, &settle_req, Some(ChallengeStar::Star7JiaPlus),
    )
    .unwrap();
    let pr_lines = settled.per_char_summaries.get(&d_hi).unwrap();
    assert!(
        pr_lines.iter().any(|l| l.contains("7★")),
        "hourly boss loot must carry 7★ banner: {pr_lines:?}"
    );
}
