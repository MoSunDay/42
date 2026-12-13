//! Unified end-to-end verification that ALL 7 daily-capped activities route through
//! validated `loot_tables.toml` -> `loot::tx_dispatch_loot_table` -> `InventoryService::tx_grant_items`,
//! populating both unified `CharSnapshot.inventory` (`character_inventory_stacks`) AND complete
//! `item_ledger_logs` audit entries with exact `activity:<id>` provenance and +15% territory bonus!

use game_data::{ClassId, GameData};
use game_server::auth::AuthCharService;
use game_server::challenges::{WorldChallengeManager, WorldSpawnKind};
use game_server::daily::DailyQuotaService;
use game_server::db::Database;
use game_server::five_peaks::FivePeaksManager;
use game_server::inventory::query_item_ledger;
use game_server::taixu::TaixuLabyrinthManager;
use game_server::tower_convoy::{
    NineHeavensTowerManager, SpiritConvoyManager, CONVOY_DEFAULT_TIMEOUT_MS,
};
use game_server::world::WorldManager;

#[test]
fn all_seven_daily_activities_grant_into_unified_inventory_and_full_item_ledger() {
    let db = Database::open_in_memory().unwrap();
    let data = GameData::load_embedded().unwrap();
    let daily = DailyQuotaService::new();
    daily.set_override_day(Some(1200));
    let world = WorldManager::new(&data, &db).unwrap();

    let acc = AuthCharService::register(&db, "all7_loot_tester", "pw").unwrap();
    let (cid, init_snap) =
        AuthCharService::create_character(&db, &data, acc, "七道掌宝客", ClassId::Tianjian).unwrap();

    // Assign Guild 1 owning M06 (+15% territory silver bonus on Star Mansions / Hexagram / Convoy)
    db.with_immediate_tx(|tx| {
        tx.execute(
            "INSERT INTO guilds (guild_id, name, leader_char_id, created_at) VALUES (1, '玄霄仙盟', ?1, 1000)",
            [cid as i64],
        )?;
        tx.execute("UPDATE characters SET guild_id = 1 WHERE char_id = ?1", [cid as i64])?;
        Ok(())
    })
    .unwrap();
    world
        .set_map_owner(Some(&db), "M06", Some(1), Some("玄霄仙盟".into()), 1)
        .unwrap();

    // 1. 论道演武 (`dao_sparring`)
    let dao = daily.execute_dao_sparring(&db, &data, cid, "M01", true).unwrap();
    assert!(!dao.rewards_summary.is_empty());

    // 2 & 3. 二十八宿 (`star_mansions`) + 六十四卦 (`hexagram_trials`) on M06 (+15% territory bonus!)
    let challenges = WorldChallengeManager::new();
    let wave = challenges.spawn_wave(&data, 1);
    let star = wave
        .iter()
        .find(|s| matches!(s.kind, WorldSpawnKind::StarMansion(_)))
        .unwrap()
        .clone();
    let hex = wave
        .iter()
        .find(|s| matches!(s.kind, WorldSpawnKind::HexagramTrial(_)) && s.map_id == "M06")
        .unwrap()
        .clone();
    let star_res = challenges
        .execute_challenge(&db, &data, &daily, &world, cid, "star_mansions", &star.map_id, star.spawn_id, 5, Some(true), 11)
        .unwrap();
    assert!(star_res.victory && !star_res.rewards_summary.is_empty());

    let silver_pre_hex = db.get_character(cid as i64).unwrap().unwrap().silver as u64;
    let hex_res = challenges
        .execute_challenge(&db, &data, &daily, &world, cid, "hexagram_trials", "M06", hex.spawn_id, 5, Some(true), 22)
        .unwrap();
    assert!(hex_res.victory && !hex_res.rewards_summary.is_empty());
    let silver_post_hex = db.get_character(cid as i64).unwrap().unwrap().silver as u64;
    assert_eq!(silver_post_hex - silver_pre_hex, 35_000 * 115 / 100, "+15% territory bonus");

    // 4. 五岳诛邪 (`five_peaks_purge`) — all 5 stages
    let peaks = FivePeaksManager::new();
    let inst = peaks.enter_or_resume(&db, &data, &daily, cid, "M01", vec![cid, 2, 3]).unwrap();
    for stg in 1..=5u8 {
        let out = peaks
            .challenge_current_stage(&db, &data, &daily, inst.instance_id, Some(true), 300 + stg as u64)
            .unwrap();
        assert!(out.victory && !out.rewards_summary.is_empty());
    }

    // 5. 太虚秘境 (`taixu_labyrinth`)
    let taixu = TaixuLabyrinthManager::new();
    taixu.enter_labyrinth(&db, &data, &daily, cid, "M02", 404).unwrap();
    let tx_out = taixu.auto_explore_to_completion(&db, &data, cid).unwrap();
    assert!(tx_out.settled_and_exited && tx_out.run_view.boss_defeated);

    // 6. 九重问道塔 (`nine_heavens_tower`) — Floor 1 first-clear + Floor 1 daily farm
    let tower = NineHeavensTowerManager::new();
    let fc = tower.challenge_floor(&db, &data, &daily, cid, "M01", 1, Some(true), 501).unwrap();
    assert!(fc.is_first_clear && fc.victory);
    let farm = tower.challenge_floor(&db, &data, &daily, cid, "M01", 1, Some(true), 502).unwrap();
    assert!(!farm.is_first_clear && farm.victory);

    // 7. 灵舟护航 (`spirit_convoy`) on owned PVP map M06 (+15% bonus = 55,200 silver!)
    let convoys = SpiritConvoyManager::new();
    let now = game_server::db::now_unix_ms();
    let (cv, _) = convoys
        .start_convoy(&db, &data, &daily, &world, cid, "M06", now, CONVOY_DEFAULT_TIMEOUT_MS)
        .unwrap();
    let silver_pre_cv = db.get_character(cid as i64).unwrap().unwrap().silver as u64;
    let cv_out = convoys.complete_convoy(&db, &data, &world, cv.convoy_id, now + 5_000, 606).unwrap();
    assert!(!cv_out.escort_rewards.is_empty());
    let silver_post_cv = db.get_character(cid as i64).unwrap().unwrap().silver as u64;
    assert_eq!(silver_post_cv - silver_pre_cv, 48_000 * 115 / 100, "+15% convoy territory bonus");

    // Verify unified InventoryView populated across categories (zero direct equipment drop!)
    let snap = AuthCharService::build_char_snapshot_at_day(&db, &data, cid, 1200).unwrap();
    assert!(snap.silver > init_snap.silver);
    assert!(snap.equipment.is_empty(), "Craft->Identify redline: zero direct equipment drops");
    assert!(!snap.inventory.stacks.is_empty(), "unified InventoryView stacks must be populated");
    assert!(!snap.inventory.artifact_uids.is_empty(), "unified InventoryView artifact_uids populated");
    assert!(snap.inventory.stack_count("elixir_burn_renewal", None) >= 3);
    assert!(snap.inventory.stack_count("elixir_pet_wash", None) >= 1);
    assert!(snap.inventory.stack_count("cur_guild_contrib", None) >= 20);
    assert!(snap.inventory.stack_count("mat_baicao_cloud_silk", None) >= 2);
    assert!(snap.inventory.stack_count("mat_youming_abyss_iron", None) >= 2);
    assert!(snap.inventory.stack_count("mat_mozhu_ink_jade", None) >= 2);
    assert!(snap.inventory.stack_count("mat_huoshan_crimson_gold", None) >= 2);

    // Verify full item_ledger_logs audit coverage across ALL 7 activities!
    let ledger = query_item_ledger(&db, cid, None, None, 500).unwrap();
    for expected_act in [
        "activity:dao_sparring",
        "activity:star_mansions",
        "activity:hexagram_trials",
        "activity:five_peaks_purge",
        "activity:taixu_labyrinth",
        "activity:nine_heavens_tower",
        "activity:spirit_convoy",
    ] {
        assert!(
            ledger.iter().any(|row| row.reason == expected_act),
            "missing item_ledger_logs audit entry for '{expected_act}'"
        );
    }
}
