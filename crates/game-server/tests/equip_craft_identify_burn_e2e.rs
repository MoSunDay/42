//! End-to-end integration test for XianEquip Craft -> Identify ONLY pipeline,
//! regional/challenge material & `九转续燃灵药` drops, default plain-robe starter (`素白中衣`),
//! and +10% Equipment Burn World Guild War withering vs elixir renewal.

use game_core::compute_character_stats;
use game_data::{ClassId, EquipSlot, GameData};
use game_server::auth::AuthCharService;
use game_server::challenges::WorldSpawnKind;
use game_server::guild_war::MapWarWinner;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use game_server::war_settlement::settle_war_epoch_atomic;
use shared_proto::{CharSnapshot, ClientMsg, GameErrorCode, ServerMsg};

async fn recv_char_snap(ws: &mut WsBinaryClient) -> CharSnapshot {
    for _ in 0..32 {
        match ws.recv_msg().await.expect("ws recv") {
            ServerMsg::CharSnapshot(s) => return *s,
            ServerMsg::Error { code, message } => {
                panic!("unexpected error({code:?}): {message}")
            }
            _ => {}
        }
    }
    panic!("timed out waiting for CharSnapshot");
}

async fn recv_error(ws: &mut WsBinaryClient) -> GameErrorCode {
    for _ in 0..16 {
        if let ServerMsg::Error { code, .. } = ws.recv_msg().await.expect("ws recv") {
            return code;
        }
    }
    panic!("expected ServerMsg::Error");
}

#[tokio::test]
async fn craft_only_identify_unequip_burn_world_war_wither_and_elixir_renewal_e2e() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();
    let data = GameData::load_embedded().unwrap();

    // 1. Register & create character -> MUST start in default plain-robe (0 outer equipment!) + starter materials!
    let mut ws = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    ws.send_msg(&ClientMsg::Register {
        username: "forge_e2e".into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    assert!(matches!(ws.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));

    ws.send_msg(&ClientMsg::CreateChar {
        name: "素衣铸剑师".into(),
        class_id: ClassId::Tianjian,
    })
    .await
    .unwrap();
    let init = recv_char_snap(&mut ws).await;
    let cid = init.char_id;
    assert!(
        init.equipment.is_empty(),
        "new hero must start in default plain white under-robe (素白中衣, 0 outer gear!)"
    );
    assert!(
        !init.crafting_materials.is_empty(),
        "new hero must receive starter regional crafting materials"
    );

    // 2. Verify challenge activities drop materials + 九转续燃灵药 and NEVER directly mint equipment!
    gw.state.daily.set_override_day(Some(900));
    let _ = gw
        .state
        .daily
        .execute_dao_sparring(&gw.state.db, &data, cid, "M01", true)
        .unwrap();
    let wave = gw.state.challenges.spawn_wave(&data, 77);
    let hex = wave
        .into_iter()
        .find(|s| matches!(s.kind, WorldSpawnKind::HexagramTrial(_)))
        .expect("hexagram spawn");
    let _ = gw
        .state
        .challenges
        .execute_challenge(
            &gw.state.db,
            &data,
            &gw.state.daily,
            &gw.state.world,
            cid,
            "hexagram_trials",
            &hex.map_id,
            hex.spawn_id,
            5,
            Some(true),
            777,
        )
        .unwrap();
    let after_activities = AuthCharService::build_char_snapshot_at_day(&gw.state.db, &data, cid, 900).unwrap();
    assert!(
        after_activities.equipment.is_empty(),
        "activities MUST NOT directly drop equipment (Craft -> Identify ONLY!)"
    );
    assert!(
        after_activities.burn_renewal_elixirs >= 1,
        "hexagram trial must drop 九转续燃灵药 (burn_renewal_elixirs)"
    );

    // 3. Craft Weapon & Armor via WS -> both start UNIDENTIFIED (cannot equip, burn, or trade!)
    ws.send_msg(&ClientMsg::CraftEquipment {
        appearance_id: "app_weapon_qingfeng_sword".into(),
    })
    .await
    .unwrap();
    let snap_w = recv_char_snap(&mut ws).await;
    assert_eq!(snap_w.equipment.len(), 1);
    let weapon_blank = &snap_w.equipment[0];
    assert_eq!(weapon_blank.appearance_id, "app_weapon_qingfeng_sword");
    assert!(!weapon_blank.identified);
    assert_eq!(weapon_blank.primary_value, 0);
    assert!(!weapon_blank.tradable);
    let w_id = weapon_blank.item_id;

    // Equipping & burning unidentified blank MUST be rejected!
    ws.send_msg(&ClientMsg::EquipItem { item_id: w_id }).await.unwrap();
    assert_eq!(recv_error(&mut ws).await, GameErrorCode::BadRequest);
    ws.send_msg(&ClientMsg::BurnEquipment {
        item_id: w_id,
        confirmed: true,
    })
    .await
    .unwrap();
    assert_eq!(recv_error(&mut ws).await, GameErrorCode::BadRequest);

    // Craft Armor blank too
    ws.send_msg(&ClientMsg::CraftEquipment {
        appearance_id: "app_armor_qingyun_robe".into(),
    })
    .await
    .unwrap();
    let snap_a = recv_char_snap(&mut ws).await;
    let a_id = snap_a
        .equipment
        .iter()
        .find(|e| e.appearance_id == "app_armor_qingyun_robe")
        .unwrap()
        .item_id;

    // 4. Identify both blanks -> fixed deterministic stats locked by (slot, grade), zero random affixes!
    for id in [w_id, a_id] {
        ws.send_msg(&ClientMsg::IdentifyEquipment { item_id: id }).await.unwrap();
        let snap = recv_char_snap(&mut ws).await;
        let eq = snap.equipment.iter().find(|e| e.item_id == id).unwrap();
        assert!(eq.identified);
        assert!(eq.affixes.is_empty());
        let spec = data.equip_slot_spec(eq.slot).unwrap();
        assert_eq!(eq.primary_value, spec.fixed_primary(eq.grade));
        assert_eq!(eq.secondary_value, spec.fixed_secondary(eq.grade));
        assert_eq!(eq.tradable, eq.grade.is_tradable());
    }

    // 5. Equip both -> Unequip Armor -> back to plain-robe chest -> re-equip Armor!
    ws.send_msg(&ClientMsg::EquipItem { item_id: w_id }).await.unwrap();
    let _ = recv_char_snap(&mut ws).await;
    ws.send_msg(&ClientMsg::EquipItem { item_id: a_id }).await.unwrap();
    let dressed = recv_char_snap(&mut ws).await;
    assert_eq!(dressed.equipment.iter().filter(|e| e.equipped).count(), 2);
    let base_patk = dressed.stats.patk;
    let base_pdef = dressed.stats.pdef;

    ws.send_msg(&ClientMsg::UnequipItem { slot: EquipSlot::Armor }).await.unwrap();
    let stripped = recv_char_snap(&mut ws).await;
    assert!(stripped.stats.pdef < base_pdef, "unequipping armor must revert to plain-robe base defense");
    ws.send_msg(&ClientMsg::EquipItem { item_id: a_id }).await.unwrap();
    let _ = recv_char_snap(&mut ws).await;

    // 6. Ignite Burn (+10%) on Weapon & Armor; confirm unconfirmed burn is rejected!
    ws.send_msg(&ClientMsg::BurnEquipment {
        item_id: w_id,
        confirmed: false,
    })
    .await
    .unwrap();
    assert_eq!(recv_error(&mut ws).await, GameErrorCode::BadRequest);

    ws.send_msg(&ClientMsg::BurnEquipment {
        item_id: w_id,
        confirmed: true,
    })
    .await
    .unwrap();
    let _ = recv_char_snap(&mut ws).await;
    ws.send_msg(&ClientMsg::BurnEquipment {
        item_id: a_id,
        confirmed: true,
    })
    .await
    .unwrap();
    let burned = recv_char_snap(&mut ws).await;
    assert!(burned.stats.patk > base_patk, "burning weapon must boost PATK by +10%");
    assert!(burned.stats.pdef > base_pdef, "burning armor must boost PDEF by +10%");
    assert_eq!(
        burned.stats,
        compute_character_stats(&data, ClassId::Tianjian, &burned.equipment).unwrap()
    );

    // 7. Renew ONLY Weapon with 九转续燃灵药 (Armor left unrenewed!)
    ws.send_msg(&ClientMsg::RenewEquipmentBurn { item_id: w_id }).await.unwrap();
    let renewed = recv_char_snap(&mut ws).await;
    assert_eq!(renewed.burn_renewal_elixirs, burned.burn_renewal_elixirs - 1);
    assert_eq!(
        renewed.equipment.iter().find(|e| e.item_id == w_id).unwrap().burn_renewal_charges,
        1
    );

    // 8. Settle World Guild War Epoch 1: Armor burn MUST wither, Weapon burn MUST survive into Epoch 2!
    let guild = gw
        .state
        .guilds
        .create_guild(&gw.state.db, &gw.state.world, &gw.state.sessions, cid, "太虚锻造盟")
        .unwrap();
    let out1 = settle_war_epoch_atomic(
        &gw.state.db,
        &data,
        &gw.state.world,
        &gw.state.guilds,
        &gw.state.guild_war,
        &gw.state.war_auctions,
        &gw.state.sessions,
        1,
        &[MapWarWinner {
            map_id: "M06".into(),
            winner_guild_id: guild.guild_id,
            winner_guild_name: "太虚锻造盟".into(),
            points: 300,
        }],
        900,
        1234,
    )
    .unwrap();
    assert!(!out1.already_settled);
    assert_eq!(out1.withered_burn_count, 1);
    assert_eq!(out1.renewed_burn_count, 1);

    let after_w1 = AuthCharService::build_char_snapshot_at_day(&gw.state.db, &data, cid, 900).unwrap();
    let w_after = after_w1.equipment.iter().find(|e| e.item_id == w_id).unwrap();
    let a_after = after_w1.equipment.iter().find(|e| e.item_id == a_id).unwrap();
    assert!(w_after.burn_active, "elixir-renewed weapon burn must survive into war epoch 2");
    assert_eq!(w_after.burn_war_epoch, Some(2));
    assert_eq!(w_after.burn_renewal_charges, 0);
    assert!(!a_after.burn_active, "unrenewed armor burn must wither after World Guild War!");
    assert_eq!(a_after.burn_withered_epoch, Some(1));
    assert_eq!(after_w1.stats.pdef, base_pdef, "withered armor must drop cleanly back to base PDEF");
    assert!(after_w1.stats.patk > base_patk, "renewed weapon must keep +10% PATK");

    // Epoch 2 settlement without a second elixir withers the weapon too!
    let out2 = settle_war_epoch_atomic(
        &gw.state.db,
        &data,
        &gw.state.world,
        &gw.state.guilds,
        &gw.state.guild_war,
        &gw.state.war_auctions,
        &gw.state.sessions,
        2,
        &[],
        901,
        5678,
    )
    .unwrap();
    assert_eq!(out2.withered_burn_count, 1);
    let after_w2 = AuthCharService::build_char_snapshot_at_day(&gw.state.db, &data, cid, 901).unwrap();
    assert!(!after_w2.equipment.iter().find(|e| e.item_id == w_id).unwrap().burn_active);
    assert_eq!(after_w2.stats.patk, base_patk);
}
