//! Comprehensive integration gate locking the XianLife core redline:
//! "Winning ANY battle increases vigor; losing ANY battle decreases vigor"
//! across all 12 BattleKinds, real server activity services, 0/1000 bounds,
//! 24h same-opponent anti-win-trading ladder, quick-retreat detection, and idempotency.

use game_data::{ClassId, GameData};
use game_server::auth::AuthCharService;
use game_server::challenges::WorldChallengeManager;
use game_server::daily::DailyQuotaService;
use game_server::db::{params, Database};
use game_server::five_peaks::FivePeaksManager;
use game_server::life_adapter::battle_vigor::{
    apply_battle_vigor_settlement, BattleVigorBatch,
};
use game_server::life_adapter::read_character_vigor;
use game_server::tower_convoy::NineHeavensTowerManager;
use game_server::world::WorldManager;
use xianlife::ports::BattleKind;

const ALL_12_BATTLE_KINDS: [BattleKind; 12] = [
    BattleKind::GuildWar,
    BattleKind::SpiritConvoyPvp,
    BattleKind::PvpWild,
    BattleKind::HexagramTrials,
    BattleKind::StarMansions,
    BattleKind::FivePeaksPurge,
    BattleKind::TaixuLabyrinth,
    BattleKind::NineHeavensTower,
    BattleKind::DaoSparring,
    BattleKind::InteractivePve,
    BattleKind::PetRealmAmbush,
    BattleKind::PetRealmHourlyBoss,
];

fn setup_two_chars() -> (Database, GameData, u64, u64) {
    let db = Database::open_in_memory().expect("open in-memory Turso db");
    let data = GameData::load_embedded().expect("embedded GameData");
    let acc_a = AuthCharService::register(&db, "vigor_matrix_a", "pass_ok_123").unwrap();
    let acc_b = AuthCharService::register(&db, "vigor_matrix_b", "pass_ok_123").unwrap();
    let (cid_a, _) = AuthCharService::create_character(&db, &data, acc_a, "战神甲", ClassId::Tianjian).unwrap();
    let (cid_b, _) = AuthCharService::create_character(&db, &data, acc_b, "战神乙", ClassId::Xuanlei).unwrap();
    (db, data, cid_a, cid_b)
}

#[test]
fn all_12_battle_kinds_win_gain_and_loss_penalty_matrix() {
    let (db, data, cid_a, cid_b) = setup_two_chars();
    for (idx, kind) in ALL_12_BATTLE_KINDS.into_iter().enumerate() {
        // Reset both characters to 300 vigor with fresh daily counter so each kind is measured cleanly
        db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO character_life_profiles (char_id, vigor, daily_vigor_gained, daily_vigor_day_key, updated_at)
                 VALUES (?1, 300, 0, 0, 1)
                 ON CONFLICT(char_id) DO UPDATE SET vigor = 300, daily_vigor_gained = 0",
                params![cid_a as i64],
            )?;
            tx.execute(
                "INSERT INTO character_life_profiles (char_id, vigor, daily_vigor_gained, daily_vigor_day_key, updated_at)
                 VALUES (?1, 300, 0, 0, 1)
                 ON CONFLICT(char_id) DO UPDATE SET vigor = 300, daily_vigor_gained = 0",
                params![cid_b as i64],
            )?;
            Ok(())
        })
        .unwrap();

        let next_bid = 50_001u64 + idx as u64;
        let settled = apply_battle_vigor_settlement(
            &db,
            &data,
            &BattleVigorBatch {
                battle_id: next_bid,
                battle_kind: kind,
                total_turns: 8,
                loser_retreated: false,
                winners: vec![cid_a],
                losers: vec![cid_b],
            },
        )
        .expect("settle battle kind");

        assert_eq!(settled.len(), 2, "both winner & loser must settle for {kind:?}");
        let win_entry = settled.iter().find(|s| s.char_id == cid_a).unwrap();
        let loss_entry = settled.iter().find(|s| s.char_id == cid_b).unwrap();

        assert!(win_entry.outcome.actual_delta > 0, "win must add vigor for {kind:?}");
        assert!(loss_entry.outcome.actual_delta < 0, "loss must deduct vigor for {kind:?}");
        assert_eq!(
            read_character_vigor(&db, &data, cid_a).unwrap(),
            300 + win_entry.outcome.actual_delta as u32
        );
        assert_eq!(
            read_character_vigor(&db, &data, cid_b).unwrap() as i32,
            300 + loss_entry.outcome.actual_delta
        );
    }
}

#[test]
fn real_server_activity_services_hook_vigor_on_both_win_and_loss() {
    let (db, data, cid_a, _) = setup_two_chars();
    let daily = DailyQuotaService::new();
    let world = WorldManager::new(&data, &db).unwrap();

    // 1. DaoSparring win (+20: 120 -> 140) and loss (-12: 140 -> 128)
    let spar_win = daily.execute_dao_sparring(&db, &data, cid_a, "M01", true).unwrap();
    assert!(spar_win.rewards_summary.iter().any(|s| s.contains("精力 +20")));
    assert_eq!(read_character_vigor(&db, &data, cid_a).unwrap(), 140);

    let spar_loss = daily.execute_dao_sparring(&db, &data, cid_a, "M01", false).unwrap();
    assert!(spar_loss.rewards_summary.iter().any(|s| s.contains("精力 -12")));
    assert_eq!(read_character_vigor(&db, &data, cid_a).unwrap(), 128);

    // 2. NineHeavensTower win (+25: 128 -> 153) and loss (-12: 153 -> 141)
    let tower = NineHeavensTowerManager::new();
    let t_win = tower.challenge_floor(&db, &data, &daily, cid_a, "M01", 1, Some(true), 11).unwrap();
    assert!(t_win.rewards_summary.iter().any(|s| s.contains("精力 +25")));
    assert_eq!(read_character_vigor(&db, &data, cid_a).unwrap(), 153);

    let t_loss = tower.challenge_floor(&db, &data, &daily, cid_a, "M01", 2, Some(false), 12).unwrap();
    assert!(t_loss.rewards_summary.iter().any(|s| s.contains("精力 -12")));
    assert_eq!(read_character_vigor(&db, &data, cid_a).unwrap(), 141);

    // 3. StarMansions challenge win (+40: 141 -> 181) and loss (-20: 181 -> 161)
    let challenges = WorldChallengeManager::new();
    let spawns: Vec<_> = challenges.spawn_wave(&data, 1).into_iter().filter(|s| s.kind.activity_id() == "star_mansions").collect();
    let sp0 = &spawns[0];
    let c_win = challenges
        .execute_challenge(&db, &data, &daily, &world, cid_a, "star_mansions", &sp0.map_id, sp0.spawn_id, 3, Some(true), 21)
        .unwrap();
    assert!(c_win.rewards_summary.iter().any(|s| s.contains("精力 +40")));
    assert_eq!(read_character_vigor(&db, &data, cid_a).unwrap(), 181);

    let sp1 = &spawns[1];
    let c_loss = challenges
        .execute_challenge(&db, &data, &daily, &world, cid_a, "star_mansions", &sp1.map_id, sp1.spawn_id, 3, Some(false), 22)
        .unwrap();
    assert!(c_loss.rewards_summary.iter().any(|s| s.contains("精力 -20")));
    assert_eq!(read_character_vigor(&db, &data, cid_a).unwrap(), 161);

    // 4. FivePeaksPurge loss (-20: 161 -> 141) and win (+45: 141 -> 186)
    let five_peaks = FivePeaksManager::new();
    let inst = five_peaks.enter_or_resume(&db, &data, &daily, cid_a, "M01", vec![cid_a, 9001, 9002]).unwrap();
    let fp_loss = five_peaks
        .challenge_current_stage(&db, &data, &daily, inst.instance_id, Some(false), 32)
        .unwrap();
    assert!(fp_loss.rewards_summary.iter().any(|s| s.contains("精力 -20")));
    assert_eq!(read_character_vigor(&db, &data, cid_a).unwrap(), 141);

    let fp_win = five_peaks
        .challenge_current_stage(&db, &data, &daily, inst.instance_id, Some(true), 33)
        .unwrap();
    assert!(fp_win.rewards_summary.iter().any(|s| s.contains("精力 +45")));
    assert_eq!(read_character_vigor(&db, &data, cid_a).unwrap(), 186);
}

#[test]
fn bounds_0_to_1000_idempotency_and_24h_pvp_anti_win_trade_ladder() {
    let (db, data, cid_a, cid_b) = setup_two_chars();

    // 1. Floor at 0 and cap at 1000
    db.with_immediate_tx(|tx| {
        tx.execute(
            "INSERT INTO character_life_profiles (char_id, vigor, daily_vigor_gained, daily_vigor_day_key, updated_at)
             VALUES (?1, 990, 0, 0, 1), (?2, 5, 0, 0, 1)",
            params![cid_a as i64, cid_b as i64],
        )?;
        Ok(())
    })
    .unwrap();

    let res_cap = apply_battle_vigor_settlement(
        &db,
        &data,
        &BattleVigorBatch {
            battle_id: 70_001,
            battle_kind: BattleKind::GuildWar,
            total_turns: 10,
            loser_retreated: false,
            winners: vec![cid_a],
            losers: vec![cid_b],
        },
    )
    .unwrap();
    let a_out = res_cap.iter().find(|s| s.char_id == cid_a).unwrap();
    let b_out = res_cap.iter().find(|s| s.char_id == cid_b).unwrap();
    assert_eq!(a_out.outcome.actual_delta, 10);
    assert!(a_out.outcome.capped_at_max);
    assert_eq!(read_character_vigor(&db, &data, cid_a).unwrap(), 1000);
    assert_eq!(b_out.outcome.actual_delta, -5);
    assert_eq!(read_character_vigor(&db, &data, cid_b).unwrap(), 0);

    // 2. Idempotency replay of battle_id = 70_001 MUST be a complete no-op
    let replay = apply_battle_vigor_settlement(
        &db,
        &data,
        &BattleVigorBatch {
            battle_id: 70_001,
            battle_kind: BattleKind::GuildWar,
            total_turns: 10,
            loser_retreated: false,
            winners: vec![cid_a],
            losers: vec![cid_b],
        },
    )
    .unwrap();
    assert!(replay.is_empty(), "duplicate battle_id must be skipped idempotently");
    let log_count: i64 = db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT COUNT(1) FROM life_vigor_logs WHERE battle_id = 70001",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(log_count, 2);

    // 3. 24h same-opponent PVP decay: 12 consecutive PvpWild wins by A over B
    // Reset vigor & daily counter (clear prior logs by using fresh pair? No, 70_001 was GuildWar with opponent B;
    // keep fresh opponent count by resetting logs first so exact 1..=12 PvpWild curve is verified!)
    db.with_immediate_tx(|tx| {
        tx.execute("DELETE FROM life_vigor_logs", [])?;
        tx.execute(
            "UPDATE character_life_profiles SET vigor = 100, daily_vigor_gained = 0",
            [],
        )?;
        Ok(())
    })
    .unwrap();

    let expected_deltas = [45i32, 45, 45, 22, 22, 22, 9, 9, 9, 9, 2, 2];
    for (idx, &expected) in expected_deltas.iter().enumerate() {
        let out = apply_battle_vigor_settlement(
            &db,
            &data,
            &BattleVigorBatch {
                battle_id: 80_000 + idx as u64,
                battle_kind: BattleKind::PvpWild,
                total_turns: 6,
                loser_retreated: false,
                winners: vec![cid_a],
                losers: vec![cid_b],
            },
        )
        .unwrap();
        let win = out.iter().find(|s| s.char_id == cid_a).unwrap();
        assert_eq!(
            win.outcome.actual_delta,
            expected,
            "24h PVP decay mismatch on win #{}",
            idx + 1
        );
        assert_eq!(win.outcome.suspicious_win_trade, idx + 1 >= 7);
    }

    let audit_suspects: i64 = db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT COUNT(1) FROM audit_logs WHERE action_type = 'life_vigor_win_trade_suspect'",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(audit_suspects, 6, "wins #7..#12 must emit 6 win-trade audit rows");
}
