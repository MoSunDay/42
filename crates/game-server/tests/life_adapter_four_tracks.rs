//! End-to-end ACID integration tests for `life_adapter` across all four professions:
//! single-profession lock, 7-day respec, EquipForge, Alchemy, ArtifactCraft, BeastTaming
//! (book + fusion), atomic rollback on error paths, and concurrency/idempotency protection.

use std::sync::Arc;

use game_core::pets::build_rated_pet;
use game_data::{ClassId, GameData};
use game_server::auth::AuthCharService;
use game_server::db::{now_unix_ms, params, Database, EntityDomainTag, ItemUid};
use game_server::inventory::{query_character_stacks, tx_grant_items, ContainerKind, ItemGrant};
use game_server::life_adapter::craft_tx::{
    execute_brew_medicine_tx, execute_craft_artifact_tx, execute_forge_equip_tx,
    execute_refine_essence_tx,
};
use game_server::life_adapter::profession_tx::{
    choose_profession_tx, respec_profession_tx_at,
};
use game_server::life_adapter::read_character_vigor;
use game_server::life_adapter::taming_tx::{
    execute_tame_fuse_pets_tx, execute_tame_learn_book_tx,
};
use game_server::pet_service::insert_pet_in_tx;
use shared_proto::{GameErrorCode, WireLifeSkillKind};

fn setup_char(
    db: &Database,
    data: &GameData,
    user: &str,
    name: &str,
    silver: i64,
    vigor: i64,
) -> u64 {
    let acc = AuthCharService::register(db, user, "pass_ok_123").unwrap();
    let (cid, _) = AuthCharService::create_character(db, data, acc, name, ClassId::Tianjian).unwrap();
    db.with_immediate_tx(|tx| {
        tx.execute(
            "UPDATE characters SET silver = ?1 WHERE char_id = ?2",
            params![silver, cid as i64],
        )?;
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
    let grants: Vec<ItemGrant> = items
        .iter()
        .map(|(id, qty)| ItemGrant::new(*id, *qty))
        .collect();
    db.with_immediate_tx(|tx| {
        tx_grant_items(tx, data, cid, &grants, "test_seed")?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn life_adapter_single_profession_lock_and_7_day_respec_with_score_wipe() {
    let db = Database::open_in_memory().unwrap();
    let data = GameData::load_embedded().unwrap();
    let cid = setup_char(&db, &data, "life_prof_u1", "专精铁匠", 200_000, 300);

    let p1 = choose_profession_tx(&db, &data, cid, WireLifeSkillKind::EquipForge).unwrap();
    assert_eq!(p1.profession, Some(WireLifeSkillKind::EquipForge));

    // Learning a second skill is strictly rejected.
    let err2 = choose_profession_tx(&db, &data, cid, WireLifeSkillKind::Alchemy).unwrap_err();
    assert_eq!(err2.error_code(), GameErrorCode::LifeProfessionAlreadyLearned);

    // Give some seasonal score, then verify unconfirmed & early respec fail cleanly.
    db.with_immediate_tx(|tx| {
        tx.execute(
            "UPDATE character_life_profiles SET season_score = 900, lifetime_score = 900 WHERE char_id = ?1",
            params![cid as i64],
        )?;
        Ok(())
    })
    .unwrap();
    let now = now_unix_ms();
    assert!(respec_profession_tx_at(&db, &data, cid, WireLifeSkillKind::Alchemy, false, now).is_err());
    let early = respec_profession_tx_at(&db, &data, cid, WireLifeSkillKind::Alchemy, true, now + 86_400_000)
        .unwrap_err();
    assert_eq!(early.error_code(), GameErrorCode::LifeRespecOnCooldown);

    // After 7 days + confirmed + 100k silver -> succeeds, wipes season_score, preserves lifetime & vigor.
    let after_8d = now + 8 * 86_400_000;
    let respeced = respec_profession_tx_at(&db, &data, cid, WireLifeSkillKind::Alchemy, true, after_8d)
        .expect("respec after 7d");
    assert_eq!(respeced.profession, Some(WireLifeSkillKind::Alchemy));
    assert_eq!(respeced.season_score, 0);
    assert_eq!(respeced.lifetime_score, 900); // 总积分永久保留
    assert_eq!(respeced.current_rank, None);
    assert_eq!(respeced.bonus_bps, 0);
    assert_eq!(respeced.current_vigor, 300);
    assert_eq!(db.get_character(cid as i64).unwrap().unwrap().silver, 100_000);
}

#[test]
fn life_adapter_equip_forge_alchemy_and_artifact_craft_full_persistence_and_rollback() {
    let db = Database::open_in_memory().unwrap();
    let data = GameData::load_embedded().unwrap();

    // 1. EquipForge track
    let smith = setup_char(&db, &data, "smith_u1", "天锻宗师", 100_000, 400);
    choose_profession_tx(&db, &data, smith, WireLifeSkillKind::EquipForge).unwrap();
    // Missing materials rolls back cleanly with zero vigor/silver loss.
    let no_mat = execute_forge_equip_tx(&db, &data, smith, "forge_equip_standard", "app_armor_qingyun_robe", 101)
        .unwrap_err();
    assert_eq!(no_mat.error_code(), GameErrorCode::InsufficientCurrency);
    assert_eq!(read_character_vigor(&db, &data, smith).unwrap(), 400);

    grant_bag(&db, &data, smith, &[("mat_baicao_cloud_silk", 6), ("mat_qingqiu_spirit_wood", 4)]);
    let forged = execute_forge_equip_tx(&db, &data, smith, "forge_equip_standard", "app_armor_qingyun_robe", 101)
        .expect("forge equip");
    let equip_uid = forged.created_uid.expect("equip uid");
    assert_eq!(ItemUid::domain(equip_uid), Some(EntityDomainTag::Equipment));
    assert_eq!(forged.vigor_spent, 80);
    assert_eq!(forged.profile.current_vigor, 320);
    assert_eq!(forged.profile.live_cycle_rank, Some(1));
    assert_eq!(forged.profile.current_rank, None); // 首期未公示前暂不生效
    assert!(forged.score_gained >= 80);

    // Cross-profession rejection: smith cannot brew alchemy!
    let wrong_prof = execute_brew_medicine_tx(&db, &data, smith, "alchemy_heal_bing", 22).unwrap_err();
    assert_eq!(wrong_prof.error_code(), GameErrorCode::LifeProfessionMismatch);

    // 2. Alchemy track (combat medicine + growth elixir)
    let alch = setup_char(&db, &data, "alch_u1", "丹圣真人", 100_000, 400);
    choose_profession_tx(&db, &data, alch, WireLifeSkillKind::Alchemy).unwrap();
    grant_bag(
        &db,
        &data,
        alch,
        &[
            ("mat_spirit_herb_dew", 4),
            ("mat_baicao_cloud_silk", 4),
            ("mat_qingqiu_spirit_wood", 4),
        ],
    );
    let brew = execute_brew_medicine_tx(&db, &data, alch, "alchemy_heal_bing", 202).expect("brew med");
    assert!(brew.output_quantity == 1 || brew.output_quantity == 2);
    let elixir = execute_brew_medicine_tx(&db, &data, alch, "alchemy_elixir_pet_wash", 203).expect("brew elixir");
    assert_eq!(elixir.output_quantity, 1, "growth elixir must NEVER double yield");
    assert!(!elixir.double_yield_triggered);
    let bag_wash: i64 = query_character_stacks(&db, alch, Some(ContainerKind::Bag))
        .unwrap()
        .into_iter()
        .filter(|s| s.item_def_id == "elixir_pet_wash")
        .map(|s| s.count)
        .sum();
    assert!(bag_wash >= 1);

    // 3. ArtifactCraft track (cast artifact + refine spirit essence)
    let art = setup_char(&db, &data, "art_u1", "天工器宗", 100_000, 400);
    choose_profession_tx(&db, &data, art, WireLifeSkillKind::ArtifactCraft).unwrap();
    grant_bag(
        &db,
        &data,
        art,
        &[
            ("mat_jianzhong_star_steel", 4),
            ("mat_canglan_coral_iron", 4),
            ("mat_salvage_dust", 60),
        ],
    );
    let cast = execute_craft_artifact_tx(&db, &data, art, "artifact_minor_tactic", "art_suohun_bell", 303)
        .expect("cast artifact");
    let art_uid = cast.created_uid.expect("artifact uid");
    assert_eq!(ItemUid::domain(art_uid), Some(EntityDomainTag::Artifact));
    let charges: i64 = db
        .with_conn(|c| {
            c.query_row(
                "SELECT charges FROM character_artifacts WHERE item_id = ?1",
                params![art_uid as i64],
                |r| r.get(0),
            )
            .map_err(Into::into)
        })
        .unwrap();
    assert!((6..=9).contains(&charges), "initial charges={charges}");

    let refined = execute_refine_essence_tx(&db, &data, art, "artifact_refine_essence_minor", 304)
        .expect("refine essence");
    assert_eq!(refined.output_item_def_id.as_deref(), Some("item_artifact_essence_minor"));
    assert!(refined.output_quantity >= 1);
}

#[test]
fn life_adapter_beast_taming_book_fusion_burn_reject_and_concurrency_safety() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let data = Arc::new(GameData::load_embedded().unwrap());
    let tamer = setup_char(&db, &data, "tamer_u1", "御灵尊者", 200_000, 300);
    choose_profession_tx(&db, &data, tamer, WireLifeSkillKind::BeastTaming).unwrap();

    let fams = &data.pet_skills.general_families;
    let sp0 = data.pet_skills.special_skills[0].id.clone();
    let book_skill = fams[4].low.id.clone();
    let book_def = data.items.for_pet_book_skill(&book_skill).expect("book def").id.as_str().to_string();
    grant_bag(&db, &data, tamer, &[(&book_def, 3)]);

    // Mint 2 live pets (plus 1 burned pet for guardrail check).
    let (pet_a_id, pet_b_id, pet_burn_id) = db
        .with_immediate_tx(|tx| {
            let id_a = tx.next_item_uid(EntityDomainTag::Pet)?.raw();
            let id_b = tx.next_item_uid(EntityDomainTag::Pet)?.raw();
            let id_burn = tx.next_item_uid(EntityDomainTag::Pet)?.raw();
            let pa = build_rated_pet(
                &data,
                id_a,
                &data.pets.archetypes[0].id,
                108,
                vec![sp0.clone(), fams[0].low.id.clone(), fams[1].low.id.clone()],
                1,
            )
            .unwrap();
            let pb = build_rated_pet(
                &data,
                id_b,
                &data.pets.archetypes[1].id,
                106,
                vec![fams[2].high.id.clone(), fams[3].high.id.clone()],
                1,
            )
            .unwrap();
            let mut pburn = build_rated_pet(
                &data,
                id_burn,
                &data.pets.archetypes[0].id,
                100,
                vec![fams[0].low.id.clone()],
                1,
            )
            .unwrap();
            pburn.burn_active = true;
            insert_pet_in_tx(tx, tamer, &pa, None, None)?;
            insert_pet_in_tx(tx, tamer, &pb, None, None)?;
            insert_pet_in_tx(tx, tamer, &pburn, None, None)?;
            Ok((id_a, id_b, id_burn))
        })
        .unwrap();

    // Burned pet strictly rejected from both book learning and fusion.
    assert!(execute_tame_learn_book_tx(&db, &data, tamer, pet_burn_id, &book_skill, None, 11).is_err());
    assert!(execute_tame_fuse_pets_tx(&db, &data, tamer, pet_a_id, pet_burn_id, 12).is_err());
    assert_eq!(read_character_vigor(&db, &data, tamer).unwrap(), 300);

    // Book learning with heart-guard succeeds and persists updated skills.
    let book_res = execute_tame_learn_book_tx(
        &db,
        &data,
        tamer,
        pet_a_id,
        &book_skill,
        Some(&sp0),
        404,
    )
    .expect("learn book");
    assert_eq!(book_res.vigor_spent, 55);
    assert_eq!(book_res.profile.current_vigor, 245);

    // Concurrent fusion double-submit: only ONE thread may succeed; parents cannot be fused twice!
    let db1 = Arc::clone(&db);
    let data1 = Arc::clone(&data);
    let db2 = Arc::clone(&db);
    let data2 = Arc::clone(&data);
    let h1 = std::thread::spawn(move || {
        execute_tame_fuse_pets_tx(&db1, &data1, tamer, pet_a_id, pet_b_id, 505)
    });
    let h2 = std::thread::spawn(move || {
        execute_tame_fuse_pets_tx(&db2, &data2, tamer, pet_a_id, pet_b_id, 506)
    });
    let (r1, r2) = (h1.join().unwrap(), h2.join().unwrap());
    let ok_res = match (r1, r2) {
        (Ok(o), Err(_)) | (Err(_), Ok(o)) => o,
        other => panic!("expected exactly 1 fusion success and 1 rejection, got {other:?}"),
    };
    let child_id = ok_res.created_uid.expect("offspring pet uid");
    assert_eq!(ItemUid::domain(child_id), Some(EntityDomainTag::Pet));
    // Vigor deducted strictly once: 245 - 110 = 135.
    assert_eq!(read_character_vigor(&db, &data, tamer).unwrap(), 135);

    // Audit log recorded all life-skill actions.
    let audit_cnt: i64 = db
        .with_conn(|c| {
            c.query_row(
                "SELECT COUNT(1) FROM audit_logs WHERE actor_char_id = ?1 AND action_type LIKE 'life_%'",
                params![tamer as i64],
                |r| r.get(0),
            )
            .map_err(Into::into)
        })
        .unwrap();
    assert!(audit_cnt >= 3, "expected >= 3 life audit logs, got {audit_cnt}");
}
