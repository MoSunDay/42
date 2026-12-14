//! End-to-end verification for Dual-Score + 7-Day Reset-and-Publish Cycle:
//! - Permanent Total Score (`lifetime_score`) vs 7-Day Cycle Ranking Score (`season_score`)
//! - 7-day settlement resets `season_score` to `0`, preserves `lifetime_score`, archives to `life_rank_history`,
//!   and publishes Cycle N results to take effect throughout Cycle N+1 (including Master Inscription in Bag & Market)
//! - Cyclical repetition (Cycle 1 -> Cycle 2 -> Cycle 3): active challenger takes #1 while idle incumbent drops to 0 bps.

use std::time::Duration;

use game_data::{ClassId, GameData, Grade};
use game_server::auth::AuthCharService;
use game_server::db::{now_unix_ms, params, Database};
use game_server::guild::GuildManager;
use game_server::guild_war::GuildWarManager;
use game_server::inventory::{tx_grant_items, ItemGrant};
use game_server::life_adapter::craft_tx::execute_forge_equip_tx;
use game_server::life_adapter::leaderboard::{
    query_leaderboard, query_leaderboard_http_json, settle_and_publish_life_cycle,
};
use game_server::life_adapter::profession_tx::choose_profession_tx;
use game_server::life_adapter::profile::build_life_profile_view;
use game_server::market::MarketService;
use game_server::net::session::SessionManager;
use game_server::war_settlement::{settle_war_epoch_atomic, WarAuctionManager};
use game_server::world::WorldManager;
use shared_proto::{MarketItemPayload, WireLifeRankBadge, WireLifeSkillKind};

fn setup_crafter(
    db: &Database,
    data: &GameData,
    user: &str,
    name: &str,
    prof: WireLifeSkillKind,
    score: i64,
    vigor: i64,
) -> u64 {
    let acc = AuthCharService::register(db, user, "pass_ok_123").unwrap();
    let (cid, _) = AuthCharService::create_character(db, data, acc, name, ClassId::Tianjian).unwrap();
    choose_profession_tx(db, data, cid, prof).unwrap();
    db.with_immediate_tx(|tx| {
        tx.execute("UPDATE characters SET silver = 200000 WHERE char_id = ?1", params![cid as i64])?;
        tx.execute(
            "UPDATE character_life_profiles
             SET vigor = ?1, season_score = ?2, lifetime_score = ?2, total_crafts = 10
             WHERE char_id = ?3",
            params![vigor, score, cid as i64],
        )?;
        Ok(())
    })
    .unwrap();
    cid
}

#[test]
fn leaderboard_7day_reset_publish_next_cycle_activation_and_master_inscription() {
    let db = Database::open_in_memory().unwrap();
    let data = GameData::load_embedded().unwrap();

    // Cycle 1: 2 EquipForge crafters (1000 vs 500) + 1 Alchemy crafter (9000)
    let smith_top = setup_crafter(&db, &data, "lb_s1", "天锻魁首", WireLifeSkillKind::EquipForge, 1_000, 900);
    let smith_mid = setup_crafter(&db, &data, "lb_s2", "后起匠星", WireLifeSkillKind::EquipForge, 500, 900);
    let alch_top = setup_crafter(&db, &data, "lb_a1", "丹圣尊者", WireLifeSkillKind::Alchemy, 9_000, 900);

    // During Cycle 1 before first 7-day settlement: live board shows ongoing race, published_epoch is None, active bonus is 0!
    let page1 = query_leaderboard(&db, &data, WireLifeSkillKind::EquipForge, 1, 1, Some(smith_mid), 1).unwrap();
    assert_eq!(page1.cycle_days, 7);
    assert_eq!(page1.published_epoch, None);
    assert!(page1.published_entries.is_empty());
    assert_eq!(page1.total_ranked, 2);
    assert_eq!(page1.entries[0].char_id, smith_top);
    assert_eq!(page1.entries[0].rank, 1);
    assert_eq!(page1.self_entry.as_ref().unwrap().rank, 2);

    let prof_before = build_life_profile_view(&db, &data, smith_top).unwrap();
    assert_eq!(prof_before.season_score, 1_000);
    assert_eq!(prof_before.lifetime_score, 1_000);
    assert_eq!(prof_before.live_cycle_rank, Some(1));
    assert_eq!(prof_before.current_rank, None);
    assert_eq!(prof_before.bonus_bps, 0);

    // End of Cycle 1 (Day 7) via war_settlement.rs: clears season_score -> 0, preserves lifetime_score, publishes Cycle 1 for Cycle 2!
    let world = WorldManager::new(&data, &db).unwrap();
    let guilds = GuildManager::new();
    let guild_war = GuildWarManager::new();
    let auctions = WarAuctionManager::new();
    let sessions = SessionManager::new(Duration::from_secs(30));

    let settled = settle_war_epoch_atomic(
        &db, &data, &world, &guilds, &guild_war, &auctions, &sessions,
        1, &[], 1, now_unix_ms() as u64,
    )
    .expect("war settlement cycle 1");
    assert!(!settled.already_settled);

    // Cycle 2 starts: ranking score strictly cleared to 0, total score preserved, Cycle 1 results PUBLISHED & ACTIVE!
    let prof_c2 = build_life_profile_view(&db, &data, smith_top).unwrap();
    assert_eq!(prof_c2.season_score, 0, "7-day cycle ranking score must clear to 0");
    assert_eq!(prof_c2.lifetime_score, 1_000, "total score must be permanently preserved");
    assert_eq!(prof_c2.active_rank_epoch, Some(1));
    assert_eq!(prof_c2.current_rank, Some(1));
    assert_eq!(prof_c2.active_rank_score, 1_000);
    assert_eq!(prof_c2.bonus_bps, 1_500);
    assert_eq!(prof_c2.badge, WireLifeRankBadge::GoldSovereign);
    assert_eq!(prof_c2.best_rank, Some(1));

    // Published leaderboard + HTTP JSON endpoint expose Cycle 1 published results cleanly!
    let lb_c2 = query_leaderboard(&db, &data, WireLifeSkillKind::EquipForge, 1, 10, Some(smith_mid), 2).unwrap();
    assert_eq!(lb_c2.published_epoch, Some(1));
    assert_eq!(lb_c2.published_entries.len(), 2);
    assert_eq!(lb_c2.published_entries[0].char_id, smith_top);
    assert_eq!(lb_c2.published_entries[0].bonus_bps, 1_500);
    assert_eq!(lb_c2.published_self_entry.as_ref().unwrap().rank, 2);
    assert!(lb_c2.entries.is_empty(), "Cycle 2 live board starts clean at 0 after 7-day reset");

    let http_alch = query_leaderboard_http_json(&db, &data, "/life/leaderboard?kind=alchemy&page=1&page_size=10", 2).unwrap();
    let v_alch: serde_json::Value = serde_json::from_slice(&http_alch).unwrap();
    assert_eq!(v_alch["published_epoch"].as_u64(), Some(1));
    assert_eq!(v_alch["published_entries"][0]["char_id"].as_u64(), Some(alch_top));

    // During Cycle 2: smith_top forges using published Cycle 1 #1 GoldSovereign (+1500 bps) & stamps Master Inscription!
    db.with_immediate_tx(|tx| {
        tx_grant_items(
            tx, &data, smith_top,
            &[ItemGrant::new("mat_baicao_cloud_silk", 300), ItemGrant::new("mat_qingqiu_spirit_wood", 200)],
            "seed_forge",
        )?;
        Ok(())
    }).unwrap();
    let mut inscribed_uid = None;
    for attempt in 0..80_u64 {
        db.with_immediate_tx(|tx| {
            tx.execute("UPDATE character_life_profiles SET vigor = 900 WHERE char_id = ?1", params![smith_top as i64])?;
            tx.execute("UPDATE characters SET silver = 500000 WHERE char_id = ?1", params![smith_top as i64])?;
            Ok(())
        }).unwrap();
        let res = execute_forge_equip_tx(
            &db, &data, smith_top, "forge_equip_standard", "app_armor_qingyun_robe", 10_000 + attempt,
        ).unwrap();
        assert_eq!(res.bonus_bps_applied, 1_500, "Cycle 1 published #1 bonus must apply throughout Cycle 2");
        if matches!(res.result_grade, Some(Grade::Yi | Grade::Jia)) {
            inscribed_uid = res.created_uid;
            break;
        }
    }
    let eq_uid = inscribed_uid.expect("smith should forge at least 1 Yi/Jia item within 80 tries");
    let snap = AuthCharService::build_char_snapshot(&db, &data, smith_top).unwrap();
    let bag_eq = snap.equipment.iter().find(|e| e.item_id == eq_uid).expect("forged eq in bag");
    assert_eq!(bag_eq.crafter_name.as_deref(), Some("天锻魁首"));
    assert_eq!(bag_eq.crafter_badge.as_deref(), Some("金印·魁首"));

    let listing_id = MarketService::list_equipment(&db, &data, smith_top, eq_uid, 88_888).unwrap();
    let listings = MarketService::query_listings(&db, &data, None, None, Some("天锻魁首")).unwrap();
    let found = listings.iter().find(|l| l.listing_id == listing_id).expect("market listing found");
    match &found.item {
        MarketItemPayload::Equipment(eq) => {
            assert_eq!(eq.crafter_name.as_deref(), Some("天锻魁首"));
            assert_eq!(eq.crafter_badge.as_deref(), Some("金印·魁首"));
        }
        other => panic!("expected equipment listing payload, got {other:?}"),
    }

    // Cycle 2 competition -> Cycle 3 publication (周而复始):
    // smith_mid earns 2,500 in Cycle 2; alch_top stays completely idle (0 in Cycle 2).
    db.with_immediate_tx(|tx| {
        tx.execute(
            "UPDATE character_life_profiles SET season_score = 2500, lifetime_score = lifetime_score + 2500 WHERE char_id = ?1",
            params![smith_mid as i64],
        )?;
        Ok(())
    }).unwrap();
    let s2 = settle_and_publish_life_cycle(&db, &data, 2, now_unix_ms()).unwrap();
    assert!(!s2.already_rolled_over);

    // Cycle 3: smith_mid takes published #1 (+1500 bps); idle alch_top immediately drops to 0 bps while keeping total score 9000!
    let mid_c3 = build_life_profile_view(&db, &data, smith_mid).unwrap();
    assert_eq!(mid_c3.active_rank_epoch, Some(2));
    assert_eq!(mid_c3.current_rank, Some(1));
    assert_eq!(mid_c3.bonus_bps, 1_500);
    assert_eq!(mid_c3.season_score, 0);
    assert_eq!(mid_c3.lifetime_score, 3_000);

    let alch_c3 = build_life_profile_view(&db, &data, alch_top).unwrap();
    assert_eq!(alch_c3.active_rank_epoch, Some(2));
    assert_eq!(alch_c3.current_rank, None, "idle former #1 loses active rank in next cycle");
    assert_eq!(alch_c3.bonus_bps, 0);
    assert_eq!(alch_c3.season_score, 0);
    assert_eq!(alch_c3.lifetime_score, 9_000, "permanent total score never clears");
    assert_eq!(alch_c3.best_rank, Some(1));
}
