//! End-to-end WebSocket + Turso ACID tests for Equipment Forge Sacrifice (`打造祭炼`):
//! - 1 丙 -> guaranteed `>= 丙`
//! - 5 丙 = 1 乙, 2 乙 (10 pts) -> guaranteed `>= 乙`
//! - 4 甲 (100 max) -> guaranteed `甲`, rejects extra sacrifices at full cap
//! - Shared persistent pool across BOTH Growth Workshop (`CraftEquipment -> IdentifyEquipment`)
//!   AND XianLife Master Forge (`LifeCommand::ExecuteForgeEquip`), surviving DB reopen!

use game_core::generate_equipment_with_appearance;
use game_data::{ClassId, EquipSlot, GameData, Grade};
use game_server::auth::equip_slot_to_str;
use game_server::db::{grade_str, Database, EntityDomainTag, EquipmentRow};
use game_server::equip_forge::load_forge_sacrifice_pool_conn;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    CharSnapshot, ClientMsg, LifeCommand, LifeServerEvent, ServerMsg, WireLifeSkillKind,
};

async fn recv_char_snap(ws: &mut WsBinaryClient) -> CharSnapshot {
    for _ in 0..8 {
        match ws.recv_msg().await.unwrap() {
            ServerMsg::CharSnapshot(s) => return *s,
            ServerMsg::ActivityFeedback { .. }
            | ServerMsg::Life(_)
            | ServerMsg::Guide(_) => continue,
            other => panic!("expected CharSnapshot, got {other:?}"),
        }
    }
    panic!("did not receive CharSnapshot");
}

fn seed_bag_equip(
    db: &Database,
    data: &GameData,
    char_id: u64,
    slot: EquipSlot,
    grade: Grade,
    location: &str,
) -> u64 {
    let uid = db.next_item_uid(EntityDomainTag::Equipment).unwrap().raw();
    let eq = generate_equipment_with_appearance(data, uid, slot, grade, None).unwrap();
    db.tx_insert_equipment(&EquipmentRow {
        item_id: uid as i64,
        owner_char_id: char_id as i64,
        slot: equip_slot_to_str(slot).into(),
        name: eq.name,
        grade: grade_str(grade).into(),
        appearance_id: eq.appearance_id,
        identified: true,
        primary_value: eq.primary_value as i64,
        secondary_value: eq.secondary_value as i64,
        affixes_json: "[]".into(),
        gem_kind: None,
        gem_level: 0,
        potential_active: false,
        activated_war_epoch: None,
        extension_charges: 0,
        burn_active: false,
        burn_war_epoch: None,
        burn_renewal_charges: 0,
        burn_withered_epoch: None,
        enlightenment_json: None,
        tradable: eq.tradable,
        location: location.into(),
        destroyed_epoch: None,
        version: 1,
        crafter_name: None,
        crafter_badge: None,
        guaranteed_min_grade: None,
    })
    .unwrap();
    uid
}

fn grant_forge_resources(db: &Database, data: &GameData, char_id: u64) {
    db.with_immediate_tx(|tx| {
        tx.execute(
            "UPDATE characters SET silver = silver + 500000 WHERE char_id = ?1",
            [char_id as i64],
        )?;
        let app = data.equipment_appearance("app_armor_qingyun_robe").unwrap();
        let mats: Vec<(String, u32)> = app
            .required_materials
            .iter()
            .map(|m| (m.material_id.clone(), m.count * 20))
            .collect();
        game_server::db::tx_grant_crafting_materials_in_tx(tx, char_id as i64, &mats)?;
        let grants: Vec<game_server::inventory::ItemGrant> = mats
            .iter()
            .map(|(id, cnt)| game_server::inventory::ItemGrant::new(id.clone(), *cnt))
            .collect();
        game_server::inventory::tx_grant_items(tx, data, char_id, &grants, "test_forge_mats")?;
        Ok(())
    })
    .unwrap();
}

#[tokio::test]
async fn forge_sacrifice_full_lifecycle_growth_and_xianlife_e2e() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let mut ws = WsBinaryClient::connect(gw.local_addr).await.unwrap();

    ws.send_msg(&ClientMsg::Register {
        username: "sacrifice_hero".into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    assert!(matches!(ws.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));

    ws.send_msg(&ClientMsg::CreateChar {
        name: "铸剑祭炼使".into(),
        class_id: ClassId::Tianjian,
    })
    .await
    .unwrap();
    let init_snap = recv_char_snap(&mut ws).await;
    let cid = init_snap.char_id;
    assert_eq!(init_snap.forge_sacrifice.sacrifice_value, 0);
    assert_eq!(init_snap.forge_sacrifice.max_value, 100);
    assert_eq!(init_snap.forge_sacrifice.guaranteed_min_grade, None);

    grant_forge_resources(&gw.state.db, &gw.state.data, cid);

    // 1. Wu / Ding / Equipped items must be rejected from sacrifice
    let wu_id = seed_bag_equip(&gw.state.db, &gw.state.data, cid, EquipSlot::Armor, Grade::Wu, "bag");
    let ding_id = seed_bag_equip(&gw.state.db, &gw.state.data, cid, EquipSlot::Armor, Grade::Ding, "bag");
    let eq_bing_id = seed_bag_equip(&gw.state.db, &gw.state.data, cid, EquipSlot::Helmet, Grade::Bing, "equipped");

    for bad_id in [wu_id, ding_id, eq_bing_id] {
        ws.send_msg(&ClientMsg::SacrificeEquipmentForForge { item_id: bad_id }).await.unwrap();
        assert!(
            matches!(ws.recv_msg().await.unwrap(), ServerMsg::Error { .. }),
            "item {bad_id} must be rejected from sacrifice"
        );
    }

    // 2. Sacrifice 1 丙 -> val=1/100, floor=Bing -> Craft -> blank carries floor -> Identify >= Bing
    let b1 = seed_bag_equip(&gw.state.db, &gw.state.data, cid, EquipSlot::Weapon, Grade::Bing, "bag");
    ws.send_msg(&ClientMsg::SacrificeEquipmentForForge { item_id: b1 }).await.unwrap();
    let s1 = recv_char_snap(&mut ws).await;
    assert_eq!(s1.forge_sacrifice.bing_count, 1);
    assert_eq!(s1.forge_sacrifice.yi_count, 0);
    assert_eq!(s1.forge_sacrifice.jia_count, 0);
    assert_eq!(s1.forge_sacrifice.sacrifice_value, 1);
    assert_eq!(s1.forge_sacrifice.guaranteed_min_grade, Some(Grade::Bing));
    assert!(!s1.equipment.iter().any(|e| e.item_id == b1));

    ws.send_msg(&ClientMsg::CraftEquipment {
        appearance_id: "app_armor_qingyun_robe".into(),
    })
    .await
    .unwrap();
    let s_crafted = recv_char_snap(&mut ws).await;
    assert_eq!(s_crafted.forge_sacrifice.sacrifice_value, 0);
    let blank = s_crafted.equipment.iter().find(|e| !e.identified).unwrap();
    assert_eq!(blank.guaranteed_min_grade, Some(Grade::Bing));
    let blank_id = blank.item_id;

    ws.send_msg(&ClientMsg::IdentifyEquipment { item_id: blank_id }).await.unwrap();
    let s_ident = recv_char_snap(&mut ws).await;
    let ident = s_ident.equipment.iter().find(|e| e.item_id == blank_id).unwrap();
    assert!(ident.identified);
    assert!(ident.grade.rank_index() >= Grade::Bing.rank_index());
    assert_eq!(ident.guaranteed_min_grade, None);

    // 3. 5 丙 (= 1 乙) + 1 乙 = 10 pts -> guaranteed >= 乙
    for _ in 0..5 {
        let bid = seed_bag_equip(&gw.state.db, &gw.state.data, cid, EquipSlot::Boots, Grade::Bing, "bag");
        ws.send_msg(&ClientMsg::SacrificeEquipmentForForge { item_id: bid }).await.unwrap();
        let _ = recv_char_snap(&mut ws).await;
    }
    let y1 = seed_bag_equip(&gw.state.db, &gw.state.data, cid, EquipSlot::Belt, Grade::Yi, "bag");
    ws.send_msg(&ClientMsg::SacrificeEquipmentForForge { item_id: y1 }).await.unwrap();
    let s_yi = recv_char_snap(&mut ws).await;
    assert_eq!(s_yi.forge_sacrifice.bing_count, 5);
    assert_eq!(s_yi.forge_sacrifice.yi_count, 1);
    assert_eq!(s_yi.forge_sacrifice.jia_count, 0);
    assert_eq!(s_yi.forge_sacrifice.sacrifice_value, 10);
    assert_eq!(s_yi.forge_sacrifice.guaranteed_min_grade, Some(Grade::Yi));

    // Verify persistence in DB directly before consuming
    let persisted = gw.state.db.with_conn(|c| load_forge_sacrifice_pool_conn(c, cid)).unwrap();
    assert_eq!((persisted.bing_count, persisted.yi_count, persisted.jia_count), (5, 1, 0));

    ws.send_msg(&ClientMsg::CraftEquipment {
        appearance_id: "app_armor_qingyun_robe".into(),
    })
    .await
    .unwrap();
    let s_yi_blank = recv_char_snap(&mut ws).await;
    let yi_blank = s_yi_blank.equipment.iter().find(|e| !e.identified).unwrap();
    assert_eq!(yi_blank.guaranteed_min_grade, Some(Grade::Yi));
    let yi_blank_id = yi_blank.item_id;

    ws.send_msg(&ClientMsg::IdentifyEquipment { item_id: yi_blank_id }).await.unwrap();
    let s_yi_ident = recv_char_snap(&mut ws).await;
    let yi_ident = s_yi_ident.equipment.iter().find(|e| e.item_id == yi_blank_id).unwrap();
    assert!(yi_ident.grade.rank_index() >= Grade::Yi.rank_index());

    // 4. 4 甲 = 100 (full gauge) -> rejects 5th sacrifice -> Craft + Identify == 甲
    for idx in 1..=4u32 {
        let jid = seed_bag_equip(&gw.state.db, &gw.state.data, cid, EquipSlot::Necklace, Grade::Jia, "bag");
        ws.send_msg(&ClientMsg::SacrificeEquipmentForForge { item_id: jid }).await.unwrap();
        let sj = recv_char_snap(&mut ws).await;
        assert_eq!(sj.forge_sacrifice.jia_count, idx);
        assert_eq!(sj.forge_sacrifice.sacrifice_value, idx * 25);
        if idx < 4 {
            assert_eq!(sj.forge_sacrifice.guaranteed_min_grade, Some(Grade::Yi));
        } else {
            assert_eq!(sj.forge_sacrifice.guaranteed_min_grade, Some(Grade::Jia));
        }
    }
    let extra_b = seed_bag_equip(&gw.state.db, &gw.state.data, cid, EquipSlot::Weapon, Grade::Bing, "bag");
    ws.send_msg(&ClientMsg::SacrificeEquipmentForForge { item_id: extra_b }).await.unwrap();
    assert!(matches!(ws.recv_msg().await.unwrap(), ServerMsg::Error { .. }));

    ws.send_msg(&ClientMsg::CraftEquipment {
        appearance_id: "app_armor_qingyun_robe".into(),
    })
    .await
    .unwrap();
    let s_jia_blank = recv_char_snap(&mut ws).await;
    assert_eq!(s_jia_blank.forge_sacrifice.sacrifice_value, 0);
    let jia_blank = s_jia_blank.equipment.iter().find(|e| !e.identified).unwrap();
    assert_eq!(jia_blank.guaranteed_min_grade, Some(Grade::Jia));
    let jia_blank_id = jia_blank.item_id;

    ws.send_msg(&ClientMsg::IdentifyEquipment { item_id: jia_blank_id }).await.unwrap();
    let s_jia_ident = recv_char_snap(&mut ws).await;
    let jia_ident = s_jia_ident.equipment.iter().find(|e| e.item_id == jia_blank_id).unwrap();
    assert_eq!(jia_ident.grade, Grade::Jia);

    // 5. Shared pool with XianLife 神匠 (`ExecuteForgeEquip`): 4 甲 -> guaranteed 甲 + synced CharSnapshot reset!
    ws.send_msg(&ClientMsg::Life(LifeCommand::ChooseProfession {
        kind: WireLifeSkillKind::EquipForge,
    }))
    .await
    .unwrap();
    assert!(matches!(
        ws.recv_msg().await.unwrap(),
        ServerMsg::Life(LifeServerEvent::ProfileSnapshot(_))
    ));

    for _ in 0..4 {
        let jid = seed_bag_equip(&gw.state.db, &gw.state.data, cid, EquipSlot::Armor, Grade::Jia, "bag");
        ws.send_msg(&ClientMsg::SacrificeEquipmentForForge { item_id: jid }).await.unwrap();
        let _ = recv_char_snap(&mut ws).await;
    }

    ws.send_msg(&ClientMsg::Life(LifeCommand::ExecuteForgeEquip {
        recipe_id: "forge_equip_standard".into(),
        appearance_id: "app_armor_qingyun_robe".into(),
    }))
    .await
    .unwrap();

    let mut saw_jia_life_result = false;
    let mut saw_cleared_snap = false;
    for _ in 0..6 {
        match ws.recv_msg().await.unwrap() {
            ServerMsg::Life(LifeServerEvent::ActionResult {
                result_grade,
                summary,
                ..
            }) => {
                assert_eq!(result_grade, Some(Grade::Jia));
                assert!(summary.contains("祭炼保底"), "summary should note floor: {summary}");
                saw_jia_life_result = true;
            }
            ServerMsg::CharSnapshot(snap) => {
                assert_eq!(snap.forge_sacrifice.sacrifice_value, 0);
                assert_eq!(snap.forge_sacrifice.jia_count, 0);
                saw_cleared_snap = true;
            }
            ServerMsg::Guide(_) | ServerMsg::Life(_) => {}
            other => panic!("unexpected msg after life forge: {other:?}"),
        }
        if saw_jia_life_result && saw_cleared_snap {
            break;
        }
    }
    assert!(saw_jia_life_result && saw_cleared_snap);

    ws.close().await;
    gw.shutdown();
}


#[test]
fn forge_sacrifice_pool_persists_across_turso_db_reopen() {
    let dir = std::env::temp_dir().join(format!(
        "xianmeng_forge_sacrifice_reopen_{}",
        std::process::id()
    ));
    let _ = std::fs::create_dir_all(&dir);
    let db_path = dir.join("forge_sacrifice.sqlite");
    let _ = std::fs::remove_file(&db_path);
    let data = GameData::load_embedded().unwrap();

    let cid = {
        let db = Database::open(&db_path).unwrap();
        let account_id = game_server::auth::AuthCharService::register(&db, "persist_u", "pw").unwrap();
        let (char_id, _snap) = game_server::auth::AuthCharService::create_character(
            &db,
            &data,
            account_id,
            "持久化祭炼使",
            ClassId::Tianjian,
        )
        .unwrap();
        let b1 = seed_bag_equip(&db, &data, char_id, EquipSlot::Armor, Grade::Bing, "bag");
        let y1 = seed_bag_equip(&db, &data, char_id, EquipSlot::Weapon, Grade::Yi, "bag");
        let j1 = seed_bag_equip(&db, &data, char_id, EquipSlot::Helmet, Grade::Jia, "bag");
        game_server::equip_forge::sacrifice_equipment_for_forge_and_sync(&db, &data, char_id, b1).unwrap();
        game_server::equip_forge::sacrifice_equipment_for_forge_and_sync(&db, &data, char_id, y1).unwrap();
        game_server::equip_forge::sacrifice_equipment_for_forge_and_sync(&db, &data, char_id, j1).unwrap();
        char_id
    };

    // Reopen fresh Database handle and verify exact counts & floor persisted
    let db2 = Database::open(&db_path).unwrap();
    let snap2 = game_server::auth::AuthCharService::build_char_snapshot(&db2, &data, cid).unwrap();
    assert_eq!(snap2.forge_sacrifice.bing_count, 1);
    assert_eq!(snap2.forge_sacrifice.yi_count, 1);
    assert_eq!(snap2.forge_sacrifice.jia_count, 1);
    assert_eq!(snap2.forge_sacrifice.sacrifice_value, 31);
    assert_eq!(snap2.forge_sacrifice.max_value, 100);
    assert_eq!(snap2.forge_sacrifice.guaranteed_min_grade, Some(Grade::Yi));

    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_dir(&dir);
}
