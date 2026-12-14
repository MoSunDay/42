//! Full end-to-end integration test for 凝精灵符 (`item_vigor_talisman`):
//! Fighter wins battles -> converts surplus vigor into unbound Bing talismans (0 life score) ->
//! lists them on real `MarketService` -> Crafter buys them (5% market tax) -> uses via both
//! backpack `inventory::use_item` & `use_vigor_talisman_tx` -> hits daily 5-use & full-vigor caps!

use game_data::{ClassId, GameData};
use game_server::auth::AuthCharService;
use game_server::db::{params, Database};
use game_server::inventory::{query_character_stacks, use_item, ContainerKind, UseTarget};
use game_server::life_adapter::battle_vigor::{
    apply_battle_vigor_settlement, BattleVigorBatch,
};
use game_server::life_adapter::profile::build_life_profile_view;
use game_server::life_adapter::read_character_vigor;
use game_server::life_adapter::talisman::{craft_vigor_talisman_tx, use_vigor_talisman_tx};
use game_server::market::MarketService;
use shared_proto::GameErrorCode;
use xianlife::ports::BattleKind;

fn count_bag_talismans(db: &Database, char_id: u64) -> u32 {
    query_character_stacks(db, char_id, Some(ContainerKind::Bag))
        .unwrap()
        .into_iter()
        .filter(|s| s.item_def_id == "item_vigor_talisman" && !s.bound)
        .map(|s| s.count.max(0) as u32)
        .sum()
}

#[test]
fn battle_vigor_to_talisman_market_sale_and_daily_anti_monopoly_cap() {
    let db = Database::open_in_memory().expect("open in-memory Turso db");
    let data = GameData::load_embedded().expect("embedded GameData");

    let acc_fighter = AuthCharService::register(&db, "pvp_seller_hero", "pass_ok_123").unwrap();
    let acc_crafter = AuthCharService::register(&db, "master_buyer_hero", "pass_ok_123").unwrap();
    let (fighter_cid, _) =
        AuthCharService::create_character(&db, &data, acc_fighter, "沙场散修", ClassId::Tianjian)
            .unwrap();
    let (crafter_cid, _) =
        AuthCharService::create_character(&db, &data, acc_crafter, "百艺神匠", ClassId::Xuanlei)
            .unwrap();

    // 1. Fighter (with ZERO life-skill profession!) wins 3 Guild War battles (+80 each: 120 -> 360)
    for i in 0..3u64 {
        apply_battle_vigor_settlement(
            &db,
            &data,
            &BattleVigorBatch {
                battle_id: 91_000 + i,
                battle_kind: BattleKind::GuildWar,
                total_turns: 12,
                loser_retreated: false,
                winners: vec![fighter_cid],
                losers: vec![],
            },
        )
        .unwrap();
    }
    assert_eq!(read_character_vigor(&db, &data, fighter_cid).unwrap(), 360);

    // 2. Fighter converts 300 vigor (+ 6,000 silver) into 3 unbound Bing-grade 凝精灵符
    let seller_silver_before = db.get_character(fighter_cid as i64).unwrap().unwrap().silver;
    let crafted = craft_vigor_talisman_tx(&db, &data, fighter_cid, 3).expect("craft 3 talismans");
    assert_eq!(crafted.talismans_crafted, 3);
    assert_eq!(crafted.vigor_spent, 300);
    assert_eq!(crafted.silver_spent, 6_000);
    assert_eq!(read_character_vigor(&db, &data, fighter_cid).unwrap(), 60);
    assert_eq!(count_bag_talismans(&db, fighter_cid), 3);

    // Crafting talismans MUST grant strictly 0 life-skill score
    let fighter_profile = build_life_profile_view(&db, &data, fighter_cid).unwrap();
    assert_eq!(fighter_profile.profession, None);
    assert_eq!(fighter_profile.season_score, 0);
    assert_eq!(fighter_profile.lifetime_score, 0);

    // 3. Fighter lists all 3 凝精灵符 on MarketService for 30,000 silver
    let listing_id = MarketService::list_stack_item(
        &db,
        &data,
        fighter_cid,
        "item_vigor_talisman",
        3,
        30_000,
    )
    .expect("Bing-grade unbound 凝精灵符 must be listable on Market");
    assert_eq!(count_bag_talismans(&db, fighter_cid), 0);

    // 4. Crafter buys the listing -> 5% tax (1,500 silver burned; seller receives 28,500)
    let buyer_silver_before = db.get_character(crafter_cid as i64).unwrap().unwrap().silver;
    let (buyer_new_bal, net_to_seller, tax_burned) =
        MarketService::buy_listing(&db, &data, crafter_cid, listing_id)
            .expect("crafter buys talisman stack");
    assert_eq!(buyer_new_bal, buyer_silver_before as u64 - 30_000);
    assert_eq!(tax_burned, 1_500);
    assert_eq!(net_to_seller, 28_500);
    assert_eq!(count_bag_talismans(&db, crafter_cid), 3);
    assert_eq!(
        db.get_character(fighter_cid as i64).unwrap().unwrap().silver,
        seller_silver_before - 6_000 + 28_500
    );
    assert_eq!(
        db.get_character(crafter_cid as i64).unwrap().unwrap().silver,
        buyer_silver_before - 30_000
    );

    // 5. Crafter consumes 1 talisman via generic backpack `inventory::use_item` (+80: 120 -> 200)
    let bag_use = use_item(
        &db,
        &data,
        crafter_cid,
        "item_vigor_talisman",
        1,
        UseTarget::SelfCharacter,
        777,
    )
    .expect("backpack use_item works for VigorTalisman");
    assert_eq!(bag_use.qty_consumed, 1);
    assert!(bag_use.effect_summary.contains("精力 +80"));
    assert_eq!(read_character_vigor(&db, &data, crafter_cid).unwrap(), 200);
    assert_eq!(count_bag_talismans(&db, crafter_cid), 2);

    // 6. Crafter consumes remaining 2 talismans via LifeCommand adapter (+160: 200 -> 360)
    let life_use = use_vigor_talisman_tx(&db, &data, crafter_cid, 2).expect("use 2 via life_adapter");
    assert_eq!(life_use.vigor_restored, 160);
    assert_eq!(life_use.daily_remaining_uses, 2);
    assert_eq!(read_character_vigor(&db, &data, crafter_cid).unwrap(), 360);
    assert_eq!(count_bag_talismans(&db, crafter_cid), 0);

    // 7. Grant 4 extra talismans to verify strict daily cap = 5 (can use 2 more, 6th rejected without burning item!)
    db.with_immediate_tx(|tx| {
        game_server::inventory::tx_grant_items(
            tx,
            &data,
            crafter_cid,
            &[game_server::inventory::ItemGrant::new("item_vigor_talisman", 4)],
            "test_extra_talisman",
        )?;
        Ok(())
    })
    .unwrap();

    let u_cap = use_vigor_talisman_tx(&db, &data, crafter_cid, 2).expect("hit 5/5 daily uses");
    assert_eq!(u_cap.daily_remaining_uses, 0);
    assert_eq!(read_character_vigor(&db, &data, crafter_cid).unwrap(), 520);
    assert_eq!(count_bag_talismans(&db, crafter_cid), 2);

    let err_over = use_vigor_talisman_tx(&db, &data, crafter_cid, 1).expect_err("6th use must fail");
    assert_eq!(err_over.error_code(), GameErrorCode::DailyTalismanLimitReached);
    assert_eq!(count_bag_talismans(&db, crafter_cid), 2, "failed use must NOT consume talisman");

    // 8. Reset daily counter & set vigor = 1000 -> VigorAlreadyFull rejected without burning item
    db.with_immediate_tx(|tx| {
        tx.execute(
            "UPDATE character_life_profiles SET vigor = 1000, daily_talisman_used = 0 WHERE char_id = ?1",
            params![crafter_cid as i64],
        )?;
        Ok(())
    })
    .unwrap();
    let err_full = use_vigor_talisman_tx(&db, &data, crafter_cid, 1).expect_err("full vigor must reject");
    assert_eq!(err_full.error_code(), GameErrorCode::VigorAlreadyFull);
    assert_eq!(count_bag_talismans(&db, crafter_cid), 2, "full-vigor rejection must NOT consume talisman");
}
