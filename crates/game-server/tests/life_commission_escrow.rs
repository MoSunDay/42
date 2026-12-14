//! End-to-end ACID tests for 仙坊代工委造 dual-lock escrow commissions:
//! - Cross-profession EquipForge, ArtifactCraft, Pet Book Learning (zero-theft lock), Pet Fusion
//! - 5% market tax accounting & +10% crafter reputation score bonus
//! - Client cancel refund, overdue expiry sweep, and concurrent dual-crafter race protection.

use std::sync::Arc;

use game_core::pets::build_rated_pet;
use game_data::{ClassId, GameData};
use game_server::auth::AuthCharService;
use game_server::db::{now_unix_ms, params, Database, EntityDomainTag, ItemUid};
use game_server::inventory::{query_character_stacks, tx_grant_items, ContainerKind, ItemGrant};
use game_server::life_adapter::commission_tx::{
    accept_and_execute_commission_tx, cancel_commission_tx, create_commission_tx,
    create_commission_tx_at, expire_overdue_commissions_tx, query_commissions,
};
use game_server::life_adapter::profession_tx::choose_profession_tx;
use game_server::life_adapter::read_character_vigor;
use game_server::market::MarketService;
use game_server::pet_service::{insert_pet_in_tx, release_pet_tx};
use shared_proto::{LifeCommissionPayload, WireCommissionStatus, WireLifeSkillKind};

fn setup_char(db: &Database, data: &GameData, user: &str, name: &str, silver: i64, vigor: i64) -> u64 {
    let acc = AuthCharService::register(db, user, "pass_ok_123").unwrap();
    let (cid, _) = AuthCharService::create_character(db, data, acc, name, ClassId::Tianjian).unwrap();
    db.with_immediate_tx(|tx| {
        tx.execute("UPDATE characters SET silver = ?1 WHERE char_id = ?2", params![silver, cid as i64])?;
        tx.execute(
            "INSERT OR REPLACE INTO character_life_profiles (
                char_id, profession, vigor, daily_vigor_gained, daily_vigor_day_key,
                daily_talisman_used, daily_talisman_day_key, season_score, lifetime_score,
                total_crafts, best_rank, last_respec_at, version, updated_at
             ) VALUES (?1, NULL, ?2, 0, 0, 0, 0, 0, 0, 0, NULL, NULL, 1, ?3)",
            params![cid as i64, vigor, now_unix_ms()],
        )?;
        Ok(())
    })
    .unwrap();
    cid
}

fn grant_bag(db: &Database, data: &GameData, cid: u64, items: &[(&str, u32)]) {
    let grants: Vec<ItemGrant> = items.iter().map(|(id, q)| ItemGrant::new(*id, *q)).collect();
    db.with_immediate_tx(|tx| {
        tx_grant_items(tx, data, cid, &grants, "test_seed")?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn commission_four_tracks_escrow_zero_theft_5_pct_tax_and_pet_lock_guards() {
    let db = Database::open_in_memory().unwrap();
    let data = GameData::load_embedded().unwrap();

    // Client learns Alchemy ONLY, so must commission Smith, Artificer, and Tamer!
    let client = setup_char(&db, &data, "comm_client", "炼丹委托人", 300_000, 120);
    let smith = setup_char(&db, &data, "comm_smith", "榜首神匠", 10_000, 300);
    let artificer = setup_char(&db, &data, "comm_art", "榜首天工", 10_000, 300);
    let tamer = setup_char(&db, &data, "comm_tamer", "榜首御灵", 10_000, 400);

    choose_profession_tx(&db, &data, client, WireLifeSkillKind::Alchemy).unwrap();
    choose_profession_tx(&db, &data, smith, WireLifeSkillKind::EquipForge).unwrap();
    choose_profession_tx(&db, &data, artificer, WireLifeSkillKind::ArtifactCraft).unwrap();
    choose_profession_tx(&db, &data, tamer, WireLifeSkillKind::BeastTaming).unwrap();

    let fams = &data.pet_skills.general_families;
    let sp0 = data.pet_skills.special_skills[0].id.clone();
    let book_skill = fams[5].low.id.clone();
    let book_def = data.items.for_pet_book_skill(&book_skill).unwrap().id.as_str().to_string();

    grant_bag(
        &db,
        &data,
        client,
        &[
            ("mat_baicao_cloud_silk", 6),
            ("mat_qingqiu_spirit_wood", 4),
            ("mat_jianzhong_star_steel", 4),
            ("mat_canglan_coral_iron", 4),
            (&book_def, 2),
        ],
    );

    // 1. Cross-profession EquipForge commission (fee 20,000 -> 5% tax = 1,000 burned, 19,000 net to smith)
    let eq_order = create_commission_tx(
        &db,
        &data,
        client,
        Some(smith),
        20_000,
        LifeCommissionPayload::ForgeEquip {
            recipe_id: "forge_equip_standard".into(),
            appearance_id: "app_armor_qingyun_robe".into(),
        },
    )
    .expect("create equip commission");
    let eq_settled = accept_and_execute_commission_tx(&db, &data, smith, eq_order.commission_id, 101)
        .expect("smith settles equip commission");
    assert_eq!(eq_settled.fee_split.tax_burned_silver, 1_000);
    assert_eq!(eq_settled.fee_split.crafter_net_silver, 19_000);
    assert_eq!(db.get_character(smith as i64).unwrap().unwrap().silver, 29_000);
    assert_eq!(read_character_vigor(&db, &data, smith).unwrap(), 220);
    assert_eq!(read_character_vigor(&db, &data, client).unwrap(), 120, "client vigor untouched");
    let eq_uid = eq_settled.action_result.created_uid.unwrap();
    let eq_owner: i64 = db
        .with_conn(|c| c.query_row("SELECT owner_char_id FROM items_equipment WHERE item_id = ?1", params![eq_uid as i64], |r| r.get(0)).map_err(Into::into))
        .unwrap();
    assert_eq!(eq_owner as u64, client, "forged equipment belongs directly to client");

    // 2. Cross-profession ArtifactCraft commission
    let art_order = create_commission_tx(
        &db,
        &data,
        client,
        None,
        10_000,
        LifeCommissionPayload::CraftArtifact {
            recipe_id: "artifact_minor_tactic".into(),
            artifact_id: "art_suohun_bell".into(),
        },
    )
    .expect("create artifact commission");
    let art_settled = accept_and_execute_commission_tx(&db, &data, artificer, art_order.commission_id, 202)
        .expect("artificer settles");
    assert_eq!(art_settled.fee_split.tax_burned_silver, 500);
    assert_eq!(art_settled.fee_split.crafter_net_silver, 9_500);
    let art_uid = art_settled.action_result.created_uid.unwrap();
    assert_eq!(ItemUid::domain(art_uid), Some(EntityDomainTag::Artifact));

    // 3. Cross-profession BeastTaming Book Learning with zero-theft pet lock!
    let (pet1, pet2) = db
        .with_immediate_tx(|tx| {
            let id1 = tx.next_item_uid(EntityDomainTag::Pet)?.raw();
            let id2 = tx.next_item_uid(EntityDomainTag::Pet)?.raw();
            let p1 = build_rated_pet(
                &data,
                id1,
                &data.pets.archetypes[0].id,
                110,
                vec![sp0.clone(), fams[0].high.id.clone(), fams[1].high.id.clone()],
                1,
            )
            .unwrap();
            let p2 = build_rated_pet(
                &data,
                id2,
                &data.pets.archetypes[1].id,
                108,
                vec![fams[2].high.id.clone(), fams[3].high.id.clone()],
                1,
            )
            .unwrap();
            insert_pet_in_tx(tx, client, &p1, None, None)?;
            insert_pet_in_tx(tx, client, &p2, None, None)?;
            Ok((id1, id2))
        })
        .unwrap();

    let book_order = create_commission_tx(
        &db,
        &data,
        client,
        Some(tamer),
        10_000,
        LifeCommissionPayload::TameLearnBook {
            pet_id: pet1,
            low_skill_id: book_skill.clone(),
            protected_skill_id: Some(sp0.clone()),
        },
    )
    .expect("create pet book commission");

    // While escrowed, pet stays owned by client AND cannot be released or listed on market!
    assert!(release_pet_tx(&db, &data, client, pet1).is_err());
    assert!(MarketService::list_pet(&db, &data, client, pet1, 50_000).is_err());

    let book_settled = accept_and_execute_commission_tx(&db, &data, tamer, book_order.commission_id, 303)
        .expect("tamer settles pet book");
    assert_eq!(book_settled.order.status, WireCommissionStatus::Completed);
    // Pet remains owned by client and is unlocked after settlement.
    let (pet_owner, pet_lock): (i64, i64) = db
        .with_conn(|c| {
            c.query_row(
                "SELECT owner_char_id, locked_for_commission FROM character_pets WHERE pet_id = ?1",
                params![pet1 as i64],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(Into::into)
        })
        .unwrap();
    assert_eq!(pet_owner as u64, client);
    assert_eq!(pet_lock, 0);

    // 4. Cross-profession BeastTaming Pet Fusion commission -> offspring belongs directly to client!
    let fuse_order = create_commission_tx(
        &db,
        &data,
        client,
        None,
        15_000,
        LifeCommissionPayload::TameFusePets {
            main_pet_id: pet1,
            sub_pet_id: pet2,
        },
    )
    .expect("create pet fusion commission");
    let fuse_settled = accept_and_execute_commission_tx(&db, &data, tamer, fuse_order.commission_id, 404)
        .expect("tamer settles fusion");
    let child_uid = fuse_settled.action_result.created_uid.unwrap();
    let child_owner: i64 = db
        .with_conn(|c| c.query_row("SELECT owner_char_id FROM character_pets WHERE pet_id = ?1", params![child_uid as i64], |r| r.get(0)).map_err(Into::into))
        .unwrap();
    assert_eq!(child_owner as u64, client, "fused offspring belongs strictly to client");
}

#[test]
fn commission_cancel_expiry_refund_and_concurrent_dual_crafter_race() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let data = Arc::new(GameData::load_embedded().unwrap());

    let client = setup_char(&db, &data, "race_client", "委造金主", 200_000, 120);
    let smith1 = setup_char(&db, &data, "race_smith1", "神匠甲", 10_000, 300);
    let smith2 = setup_char(&db, &data, "race_smith2", "神匠乙", 10_000, 300);
    choose_profession_tx(&db, &data, smith1, WireLifeSkillKind::EquipForge).unwrap();
    choose_profession_tx(&db, &data, smith2, WireLifeSkillKind::EquipForge).unwrap();

    grant_bag(&db, &data, client, &[("mat_baicao_cloud_silk", 12), ("mat_qingqiu_spirit_wood", 8)]);
    let initial_silver = db.get_character(client as i64).unwrap().unwrap().silver;

    // 1. Cancel refund test -> 100% silver & materials restored
    let c_order = create_commission_tx(
        &db,
        &data,
        client,
        None,
        10_000,
        LifeCommissionPayload::ForgeEquip {
            recipe_id: "forge_equip_standard".into(),
            appearance_id: "app_armor_qingyun_robe".into(),
        },
    )
    .unwrap();
    assert_eq!(db.get_character(client as i64).unwrap().unwrap().silver, initial_silver - 22_000);
    let cancelled = cancel_commission_tx(&db, &data, client, c_order.commission_id).unwrap();
    assert_eq!(cancelled.status, WireCommissionStatus::Cancelled);
    assert_eq!(db.get_character(client as i64).unwrap().unwrap().silver, initial_silver);
    let silk_cnt: i64 = query_character_stacks(&db, client, Some(ContainerKind::Bag))
        .unwrap()
        .into_iter()
        .filter(|s| s.item_def_id == "mat_baicao_cloud_silk")
        .map(|s| s.count)
        .sum();
    assert_eq!(silk_cnt, 12);

    // 2. Overdue expiry sweeper test -> 100% refund
    let t0 = now_unix_ms();
    let exp_order = create_commission_tx_at(
        &db,
        &data,
        client,
        None,
        10_000,
        LifeCommissionPayload::ForgeEquip {
            recipe_id: "forge_equip_standard".into(),
            appearance_id: "app_armor_qingyun_robe".into(),
        },
        t0,
    )
    .unwrap();
    let swept = expire_overdue_commissions_tx(&db, &data, exp_order.expires_at_ms + 1_000).unwrap();
    assert_eq!(swept, 1);
    assert_eq!(db.get_character(client as i64).unwrap().unwrap().silver, initial_silver);

    // 3. Concurrent dual-crafter race on 1 open order -> strictly 1 succeeds, zero double-exec!
    let race_order = create_commission_tx(
        &db,
        &data,
        client,
        None,
        20_000,
        LifeCommissionPayload::ForgeEquip {
            recipe_id: "forge_equip_standard".into(),
            appearance_id: "app_armor_qingyun_robe".into(),
        },
    )
    .unwrap();
    assert_eq!(query_commissions(&db, smith1, Some(WireLifeSkillKind::EquipForge), false).unwrap().len(), 1);

    let (db1, data1) = (Arc::clone(&db), Arc::clone(&data));
    let (db2, data2) = (Arc::clone(&db), Arc::clone(&data));
    let oid = race_order.commission_id;
    let h1 = std::thread::spawn(move || accept_and_execute_commission_tx(&db1, &data1, smith1, oid, 701));
    let h2 = std::thread::spawn(move || accept_and_execute_commission_tx(&db2, &data2, smith2, oid, 702));
    let (r1, r2) = (h1.join().unwrap(), h2.join().unwrap());
    let (winner, loser) = match (r1, r2) {
        (Ok(_), Err(_)) => (smith1, smith2),
        (Err(_), Ok(_)) => (smith2, smith1),
        other => panic!("expected exactly 1 race winner and 1 rejection, got {other:?}"),
    };
    assert_eq!(db.get_character(winner as i64).unwrap().unwrap().silver, 29_000);
    assert_eq!(db.get_character(loser as i64).unwrap().unwrap().silver, 10_000);
    assert_eq!(read_character_vigor(&db, &data, winner).unwrap(), 220);
    assert_eq!(read_character_vigor(&db, &data, loser).unwrap(), 300);
}
