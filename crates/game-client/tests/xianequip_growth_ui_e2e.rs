//! End-to-end UI & Live-Gateway verification for TODO #14:
//! - Zero-Level · Fixed-Tier · Appearance Identity panel & tooltip data
//! - 36-style regional material crafting -> unidentified blank -> identify -> equip
//! - +10% Burn World Guild War withering confirmation modal -> 九转续燃灵药 renewal
//! - One-click Strip All to Plain White Under-Robe (`素白中衣`) + native egui frame rendering

use game_client::{
    render_growth_egui_frame, GrowthPanelState, GrowthTab, BURN_RISK_WARNING_TEXT,
};
use game_data::{ClassId, EquipSlot, GameData};
use game_server::auth::AuthCharService;
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{CharSnapshot, ClientMsg, ServerMsg};

async fn recv_char_snapshot(ws: &mut WsBinaryClient) -> CharSnapshot {
    for _ in 0..16 {
        match ws.recv_msg().await.expect("recv server msg") {
            ServerMsg::CharSnapshot(snap) => return *snap,
            _ => continue,
        }
    }
    panic!("timed out waiting for CharSnapshot");
}

#[tokio::test]
async fn xianequip_growth_ui_full_craft_identify_burn_elixir_and_strip_to_plain_e2e() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start gateway");
    let data = GameData::load_embedded().expect("game data");

    // 1. Register + CreateChar -> starts in default plain white under-robe (0 equipped outer gear!)
    let mut ws = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    ws.send_msg(&ClientMsg::Register {
        username: "xianequip_ui_hero".into(),
        password: "secret".into(),
    })
    .await
    .unwrap();
    let _ = ws.recv_msg().await.unwrap();
    ws.send_msg(&ClientMsg::CreateChar {
        name: "素衣锻造师".into(),
        class_id: ClassId::Tianjian,
    })
    .await
    .unwrap();
    let snap0 = recv_char_snapshot(&mut ws).await;
    let char_id = snap0.char_id;
    assert!(snap0.equipment.is_empty(), "new hero must start with 0 pre-minted outer gear");

    // Seed crafting materials + 九转续燃灵药 via authoritative DB helpers
    gw.state
        .db
        .tx_grant_crafting_material(char_id as i64, "mat_baicao_cloud_silk", 6)
        .unwrap();
    gw.state
        .db
        .tx_grant_crafting_material(char_id as i64, "mat_qingqiu_spirit_wood", 6)
        .unwrap();
    gw.state
        .db
        .tx_grant_burn_renewal_elixirs(char_id as i64, 2)
        .unwrap();

    let mut panel = GrowthPanelState::new(data.clone());
    panel.sync_char(
        AuthCharService::build_char_snapshot(&gw.state.db, &data, char_id).unwrap(),
    );

    assert_eq!(panel.material_stock_views().len(), 10);
    assert_eq!(panel.craft_recipe_views(None).len(), 36);
    assert_eq!(panel.craft_recipe_views(Some(EquipSlot::Armor)).len(), 6);
    assert_eq!(panel.burn_renewal_elixir_count(), 2);

    // 2. Craft unidentified `app_armor_qingyun_robe` blank over live WS
    let craft_msg = panel
        .request_craft_equipment("app_armor_qingyun_robe")
        .expect("craft recipe must be affordable");
    ws.send_msg(&craft_msg).await.unwrap();
    let snap1 = recv_char_snapshot(&mut ws).await;
    panel.sync_char(snap1);

    assert_eq!(panel.bag_equip_cards().len(), 1);
    let blank_card = &panel.bag_equip_cards()[0];
    assert!(!blank_card.identified);
    assert_eq!(blank_card.appearance_id, "app_armor_qingyun_robe");
    assert_eq!(blank_card.appearance_name, "青云流霜道袍");
    assert!(blank_card.fixed_stat_summary.contains("未鉴定胚子"));
    assert!(panel.open_burn_activation_modal(blank_card.item_id).is_err());

    // 3. Identify blank -> reveals five-tier grade & deterministic fixed stats
    let item_id = blank_card.item_id;
    let id_msg = panel
        .request_identify_equipment(item_id)
        .expect("identify msg");
    ws.send_msg(&id_msg).await.unwrap();
    let snap2 = recv_char_snapshot(&mut ws).await;
    panel.sync_char(snap2);

    let id_card = &panel.bag_equip_cards()[0];
    assert!(id_card.identified);
    assert!(id_card.fixed_stat_summary.contains("无等级"));
    assert!(id_card.fixed_stat_summary.contains("定值"));
    assert!(id_card.fixed_stat_summary.contains("青云流霜道袍"));

    // 4. Equip item -> verify equipped_cards == 1
    let wear_msg = panel.request_equip_item(item_id).expect("equip msg");
    ws.send_msg(&wear_msg).await.unwrap();
    let snap3 = recv_char_snapshot(&mut ws).await;
    panel.sync_char(snap3);
    assert_eq!(panel.equipped_cards().len(), 1);

    // 5. Open Burn (+10%) risk modal -> un-acked confirm blocked -> ack -> ignite over live WS!
    panel
        .open_burn_activation_modal(item_id)
        .expect("open burn modal");
    assert_eq!(
        panel.burn_modal.as_ref().unwrap().warning_text,
        BURN_RISK_WARNING_TEXT
    );
    assert!(panel.confirm_burn_activation().is_err());
    panel.burn_modal.as_mut().unwrap().risk_acknowledged = true;
    let burn_msg = panel.confirm_burn_activation().expect("confirm burn");
    ws.send_msg(&burn_msg).await.unwrap();
    let snap4 = recv_char_snapshot(&mut ws).await;
    panel.sync_char(snap4);
    let burned = panel.selected_equip_card().expect("burned card");
    assert!(burned.burn_active);
    assert!(burned.lifecycle_badge.contains("燃烧+10%"));

    // 6. Renew burn with `九转续燃灵药` -> renewal charges increment & elixir stock decrements!
    let renew_msg = panel
        .request_renew_equipment_burn(item_id)
        .expect("renew burn msg");
    ws.send_msg(&renew_msg).await.unwrap();
    let snap5 = recv_char_snapshot(&mut ws).await;
    panel.sync_char(snap5);
    assert_eq!(panel.burn_renewal_elixir_count(), 1);
    assert_eq!(panel.selected_equip_card().unwrap().burn_renewal_charges, 1);

    // 7. One-click Strip All to Plain White Under-Robe (`素白中衣`)!
    let strip_msgs = panel.request_unequip_all_to_plain_robe();
    assert_eq!(strip_msgs.len(), 1);
    for msg in strip_msgs {
        ws.send_msg(&msg).await.unwrap();
    }
    let snap6 = recv_char_snapshot(&mut ws).await;
    panel.sync_char(snap6);
    assert!(panel.equipped_cards().is_empty(), "strip all must restore 0 equipped slots (plain white under-robe)");

    // 8. Exercise native egui frames on EquipmentAndGems & ForgeWorkshop tabs without panicking!
    let ctx = egui::Context::default();
    let mut out = Vec::new();
    panel.active_tab = GrowthTab::EquipmentAndGems;
    assert!(render_growth_egui_frame(&ctx, &mut panel, &mut out) > 0);
    panel.active_tab = GrowthTab::ForgeWorkshop;
    assert!(render_growth_egui_frame(&ctx, &mut panel, &mut out) > 0);
}
