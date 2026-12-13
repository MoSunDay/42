//! Live dual-client WebSocket E2E test verifying 6-slot equipped 3D appearance synchronization
//! across `EntitySummary` (MapEntered + real-time AoiSync on Equip/Burn/Unequip) and
//! `BattleUnitSnapshot` (BattleStart).

use game_data::{ClassId, EquipSlot};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    ActivityCommand, BattleSide, CharSnapshot, ClientMsg, EntitySummary, ServerMsg,
};

async fn spawn_in_m01(
    addr: std::net::SocketAddr,
    user: &str,
    name: &str,
    class_id: ClassId,
) -> (WsBinaryClient, CharSnapshot, Vec<EntitySummary>) {
    let mut ws = WsBinaryClient::connect(addr).await.unwrap();
    ws.send_msg(&ClientMsg::Register {
        username: user.into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    assert!(matches!(ws.recv_msg().await.unwrap(), ServerMsg::LoginOk { .. }));
    ws.send_msg(&ClientMsg::CreateChar {
        name: name.into(),
        class_id,
    })
    .await
    .unwrap();
    let snap = loop {
        if let ServerMsg::CharSnapshot(s) = ws.recv_msg().await.unwrap() {
            break *s;
        }
    };
    ws.send_msg(&ClientMsg::EnterMap {
        map_id: "M01".into(),
    })
    .await
    .unwrap();
    let entities = loop {
        if let ServerMsg::MapEntered { entities, .. } = ws.recv_msg().await.unwrap() {
            break entities;
        }
    };
    (ws, snap, entities)
}

async fn recv_char_snap(ws: &mut WsBinaryClient) -> CharSnapshot {
    for _ in 0..32 {
        match ws.recv_msg().await.expect("ws recv") {
            ServerMsg::CharSnapshot(s) => return *s,
            ServerMsg::Error { code, message } => panic!("unexpected error({code:?}): {message}"),
            _ => {}
        }
    }
    panic!("timed out waiting for CharSnapshot");
}

async fn recv_aoi_entity(ws: &mut WsBinaryClient, target_cid: u64) -> EntitySummary {
    for _ in 0..32 {
        if let ServerMsg::AoiSync { entered, .. } = ws.recv_msg().await.expect("ws recv") {
            if let Some(ent) = entered.into_iter().find(|e| e.char_id == target_cid) {
                return ent;
            }
        }
    }
    panic!("timed out waiting for AoiSync refresh of char {target_cid}");
}

#[tokio::test]
async fn live_aoi_and_battle_sync_six_slot_equipped_appearances_and_plain_robe_strip() {
    let gw = RunningGateway::start(GatewayConfig::default()).await.unwrap();

    // 1. Both Player A and Player B enter M01 -> B sees A in default plain white under-robe (empty appearances!)
    let (mut ws_a, snap_a, _) =
        spawn_in_m01(gw.local_addr, "aoi_app_a", "素衣剑尊", ClassId::Tianjian).await;
    let cid_a = snap_a.char_id;
    let (mut ws_b, _, entities_b) =
        spawn_in_m01(gw.local_addr, "aoi_app_b", "观衣道友", ClassId::Jishi).await;
    let peer_a_initial = entities_b
        .iter()
        .find(|e| e.char_id == cid_a)
        .expect("Player B must see Player A on MapEntered");
    assert!(
        peer_a_initial.equipped_appearances.is_empty(),
        "newly created hero must appear in default plain-robe (0 equipped appearances)"
    );

    // 2. Player A crafts, identifies & equips Armor + Weapon -> Player B immediately sees both via AoiSync!
    ws_a.send_msg(&ClientMsg::CraftEquipment {
        appearance_id: "app_armor_qingyun_robe".into(),
    })
    .await
    .unwrap();
    let s1 = recv_char_snap(&mut ws_a).await;
    let armor_id = s1.equipment[0].item_id;
    ws_a.send_msg(&ClientMsg::IdentifyEquipment { item_id: armor_id })
        .await
        .unwrap();
    let _ = recv_char_snap(&mut ws_a).await;
    ws_a.send_msg(&ClientMsg::EquipItem { item_id: armor_id })
        .await
        .unwrap();
    let _ = recv_char_snap(&mut ws_a).await;

    let peer_a_armor = recv_aoi_entity(&mut ws_b, cid_a).await;
    assert_eq!(peer_a_armor.equipped_appearances.len(), 1);
    assert_eq!(peer_a_armor.equipped_appearances[0].slot, EquipSlot::Armor);
    assert_eq!(
        peer_a_armor.equipped_appearances[0].appearance_id,
        "app_armor_qingyun_robe"
    );
    assert!(!peer_a_armor.equipped_appearances[0].burn_active);

    // Equip a Weapon too
    ws_a.send_msg(&ClientMsg::CraftEquipment {
        appearance_id: "app_weapon_qingfeng_sword".into(),
    })
    .await
    .unwrap();
    let s2 = recv_char_snap(&mut ws_a).await;
    let weapon_id = s2
        .equipment
        .iter()
        .find(|e| e.appearance_id == "app_weapon_qingfeng_sword")
        .unwrap()
        .item_id;
    ws_a.send_msg(&ClientMsg::IdentifyEquipment { item_id: weapon_id })
        .await
        .unwrap();
    let _ = recv_char_snap(&mut ws_a).await;
    ws_a.send_msg(&ClientMsg::EquipItem { item_id: weapon_id })
        .await
        .unwrap();
    let _ = recv_char_snap(&mut ws_a).await;

    let peer_a_both = recv_aoi_entity(&mut ws_b, cid_a).await;
    assert_eq!(peer_a_both.equipped_appearances.len(), 2);
    assert!(peer_a_both
        .equipped_appearances
        .iter()
        .any(|a| a.appearance_id == "app_weapon_qingfeng_sword"));

    // 3. Player A ignites Burn (+10%) on Armor -> Player B sees burn_active == true in AOI!
    ws_a.send_msg(&ClientMsg::BurnEquipment {
        item_id: armor_id,
        confirmed: true,
    })
    .await
    .unwrap();
    let _ = recv_char_snap(&mut ws_a).await;
    let peer_a_burned = recv_aoi_entity(&mut ws_b, cid_a).await;
    let burned_armor = peer_a_burned
        .equipped_appearances
        .iter()
        .find(|a| a.slot == EquipSlot::Armor)
        .unwrap();
    assert!(burned_armor.burn_active, "AOI peer must see live burn_active aura");

    // 4. Player A unequips Armor & Weapon -> Player B sees A return to default plain-robe (empty)!
    ws_a.send_msg(&ClientMsg::UnequipItem {
        slot: EquipSlot::Armor,
    })
    .await
    .unwrap();
    let _ = recv_char_snap(&mut ws_a).await;
    let peer_a_one = recv_aoi_entity(&mut ws_b, cid_a).await;
    assert_eq!(peer_a_one.equipped_appearances.len(), 1);
    assert_eq!(peer_a_one.equipped_appearances[0].slot, EquipSlot::Weapon);

    ws_a.send_msg(&ClientMsg::UnequipItem {
        slot: EquipSlot::Weapon,
    })
    .await
    .unwrap();
    let _ = recv_char_snap(&mut ws_a).await;
    let peer_a_plain = recv_aoi_entity(&mut ws_b, cid_a).await;
    assert!(
        peer_a_plain.equipped_appearances.is_empty(),
        "unequipping all slots must sync plain-robe back to AOI peers"
    );

    // 5. Re-equip Armor + Weapon and launch interactive battle -> BattleUnitSnapshot carries exact 3D outfit!
    ws_a.send_msg(&ClientMsg::EquipItem { item_id: armor_id })
        .await
        .unwrap();
    let _ = recv_char_snap(&mut ws_a).await;
    ws_a.send_msg(&ClientMsg::EquipItem { item_id: weapon_id })
        .await
        .unwrap();
    let _ = recv_char_snap(&mut ws_a).await;

    ws_a.send_msg(&ClientMsg::Activity(
        ActivityCommand::StartInteractiveBattle {
            encounter: "dao_sparring".into(),
        },
    ))
    .await
    .unwrap();
    let battle_snap = loop {
        match ws_a.recv_msg().await.expect("battle start") {
            ServerMsg::BattleStart(b) => break b,
            ServerMsg::Error { code, message } => panic!("battle error({code:?}): {message}"),
            _ => {}
        }
    };
    let hero_unit = battle_snap
        .units
        .iter()
        .find(|u| u.unit_ref.side == BattleSide::TeamA && u.unit_ref.slot == 0)
        .expect("TeamA slot 0 hero");
    assert_eq!(hero_unit.equipped_appearances.len(), 2);
    assert!(hero_unit
        .equipped_appearances
        .iter()
        .any(|a| a.appearance_id == "app_armor_qingyun_robe" && a.burn_active));
    assert!(hero_unit
        .equipped_appearances
        .iter()
        .any(|a| a.appearance_id == "app_weapon_qingfeng_sword"));
}
