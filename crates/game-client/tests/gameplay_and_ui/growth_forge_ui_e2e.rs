use game_client::{
    render_growth_egui_frame, GrowthPanelState, GrowthTab, ProceduralAtlas,
    POTENTIAL_RISK_WARNING_TEXT,
};
use game_core::{generate_equipment, DeterministicRng};
use game_data::{ClassId, EnlightenmentSchool, EquipSlot, GameData, GemKind, Grade};
use game_server::auth::AuthCharService;
use game_server::db::{ArtifactRow, EquipmentRow};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{CharSnapshot, ClientMsg, ServerMsg};

async fn recv_char_snapshot(ws: &mut WsBinaryClient) -> CharSnapshot {
    for _ in 0..32 {
        match ws.recv_msg().await.expect("recv server msg") {
            ServerMsg::CharSnapshot(snap) => return *snap,
            ServerMsg::Error { code, message } => {
                panic!("unexpected ServerMsg::Error({code:?}): {message}");
            }
            _ => {}
        }
    }
    panic!("timed out waiting for ServerMsg::CharSnapshot");
}

async fn recv_login_ok(ws: &mut WsBinaryClient) {
    for _ in 0..16 {
        if matches!(ws.recv_msg().await.expect("recv"), ServerMsg::LoginOk { .. }) {
            return;
        }
    }
    panic!("timed out waiting for LoginOk");
}

#[tokio::test]
async fn growth_ui_full_e2e_equipment_potential_modal_taixu_jade_enlightenment_artifact_and_talents() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start live gateway");
    let data = GameData::load_embedded().expect("embedded data");

    // 0. Verify all procedural 9-Slice frames & trade badges used by GrowthPanelState mount cleanly
    let mut atlas = ProceduralAtlas::new(2048, 2048);
    atlas.mount_ui_kit().expect("mount UI kit");
    for key in [
        "ui:frame_grade_wu.png",
        "ui:frame_grade_ding.png",
        "ui:frame_grade_bing.png",
        "ui:frame_grade_yi.png",
        "ui:frame_grade_jia.png",
        "ui:frame_grade_c.png",
        "ui:frame_grade_b.png",
        "ui:frame_grade_a.png",
        "ui:frame_grade_s.png",
        "ui:frame_potential_ignited.png",
        "ui:badge_tradable_bingplus.png",
        "ui:badge_bound_wuding.png",
        "ui:badge_tradable_aplus.png",
        "ui:badge_bound_cb.png",
        "ui:artifact_dock_10.png",
    ] {
        assert!(atlas.get(key).is_some(), "missing procedural UI key {key}");
    }

    // 1. Register & create a Jishi character over real WS binary protocol
    let mut ws = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    ws.send_msg(&ClientMsg::Register {
        username: "forge_master".into(),
        password: "pw123".into(),
    })
    .await
    .unwrap();
    recv_login_ok(&mut ws).await;

    ws.send_msg(&ClientMsg::CreateChar {
        name: "济世锻器师".into(),
        class_id: ClassId::Jishi,
    })
    .await
    .unwrap();
    let initial_snap = recv_char_snapshot(&mut ws).await;
    let char_id = initial_snap.char_id;

    let mut panel = GrowthPanelState::new(data.clone());
    panel.sync_char(initial_snap);
    assert_eq!(panel.equipped_cards().len(), 0);
    assert_eq!(panel.spirit_anchor_jade_count(), 0);

    // 2. Grant an S-grade Weapon in bag + Lv1..7 Chiyang gems + 2 A-grade Yanyang stones
    //    + matching Grade-A art_chengfeng_seal + non-matching Grade-S art_taiqing_vase
    let mut rng = DeterministicRng::new(42_042);
    let s_weapon_id = 880_001u64;
    let s_weapon = generate_equipment(&data, s_weapon_id, EquipSlot::Weapon, Grade::Jia, &mut rng)
        .expect("generate S weapon");
    gw.state
        .db
        .tx_insert_equipment(&EquipmentRow {
            item_id: s_weapon_id as i64,
            owner_char_id: char_id as i64,
            slot: "weapon".into(),
            name: s_weapon.name.clone(),
            grade: "S".into(),
            appearance_id: "app_weapon_qingfeng_sword".into(),
            identified: true,
            primary_value: s_weapon.primary_value as i64,
            secondary_value: s_weapon.secondary_value as i64,
            affixes_json: serde_json::to_string(&s_weapon.affixes).unwrap(),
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
            tradable: true,
            location: "bag".into(),
            destroyed_epoch: None,
            version: 1,
            crafter_name: None,
            crafter_badge: None,
            guaranteed_min_grade: None,
        })
        .expect("insert S weapon");

    for lv in 1..=7u8 {
        AuthCharService::grant_gems(&gw.state.db, &data, char_id, GemKind::Chiyang, lv, 1)
            .expect("grant chiyang gem");
    }
    AuthCharService::grant_enlightenment_stones(
        &gw.state.db,
        char_id,
        EnlightenmentSchool::Yanyang,
        Grade::Yi,
        2,
    )
    .expect("grant Yanyang A stones");

    let matching_sacrifice_id = 990_001u64;
    gw.state
        .db
        .tx_insert_artifact(&ArtifactRow {
            item_id: matching_sacrifice_id as i64,
            owner_char_id: char_id as i64,
            artifact_id: "art_chengfeng_seal".into(),
            grade: "A".into(),
            charges: 4,
            max_charges: 30,
            equipped_slot: None,
            locked_for_listing: false,
            consumed: false,
            tradable: true,
            version: 1,
        })
        .expect("insert matching Grade-A artifact");

    let other_artifact_id = 990_002u64;
    gw.state
        .db
        .tx_insert_artifact(&ArtifactRow {
            item_id: other_artifact_id as i64,
            owner_char_id: char_id as i64,
            artifact_id: "art_taiqing_vase".into(),
            grade: "S".into(),
            charges: 8,
            max_charges: 30,
            equipped_slot: None,
            locked_for_listing: false,
            consumed: false,
            tradable: true,
            version: 1,
        })
        .expect("insert non-matching Grade-S artifact");

    // Refresh snapshot after DB grants
    let fresh = AuthCharService::build_char_snapshot(&gw.state.db, &data, char_id).unwrap();
    panel.sync_char(fresh);
    assert_eq!(panel.bag_equip_cards().len(), 1);
    let bag_card = &panel.bag_equip_cards()[0];
    assert_eq!(bag_card.item_id, s_weapon_id);
    assert_eq!(bag_card.grade, Grade::Jia);
    assert!(bag_card.tradable);
    assert_eq!(bag_card.frame_atlas_key, "ui:frame_grade_jia.png");
    assert_eq!(bag_card.trade_badge_key, "ui:badge_tradable_aplus.png");
    assert!(bag_card.primary_percentile <= 100);
    assert!(bag_card.secondary_percentile <= 100);

    // 3. Equip S-grade weapon over live WS & verify stat boost + safe badge
    let eq_msg = panel.request_equip_item(s_weapon_id).expect("equip msg");
    ws.send_msg(&eq_msg).await.unwrap();
    let snap = recv_char_snapshot(&mut ws).await;
    panel.sync_char(snap);
    let card = panel.selected_equip_card().expect("selected S weapon");
    assert!(card.equipped);
    assert_eq!(card.item_id, s_weapon_id);
    assert!(card.lifecycle_badge.contains("安全态"));

    // 4. Socket Lv1 -> Lv6 Chiyang gems safely over live WS
    for lv in 1..=6u8 {
        let msg = panel
            .request_socket_gem(s_weapon_id, GemKind::Chiyang, lv)
            .expect("safe lv1..6 gem socket");
        ws.send_msg(&msg).await.unwrap();
        let snap = recv_char_snapshot(&mut ws).await;
        panel.sync_char(snap);
    }
    let patk_lv6 = panel.char_snap.as_ref().unwrap().stats.patk;
    assert_eq!(panel.selected_equip_card().unwrap().gem_level, 6);
    assert!(!panel.selected_equip_card().unwrap().potential_active);

    // 5. Strict 6->7 Gem Safe Gate: attempting Lv7 BEFORE potential MUST fail & open mandatory risk modal!
    let lv7_blocked = panel.request_socket_gem(s_weapon_id, GemKind::Chiyang, 7);
    assert!(lv7_blocked.is_err(), "Lv7 gem MUST be blocked before activating potential");
    let modal = panel
        .potential_modal
        .as_ref()
        .expect("PotentialWarningModal MUST open automatically on Lv7 attempt");
    assert!(modal.triggered_by_lv7_attempt);
    assert_eq!(modal.equip_id, s_weapon_id);
    assert_eq!(modal.warning_text, POTENTIAL_RISK_WARNING_TEXT);
    assert!(!modal.risk_acknowledged);

    // Confirming without ticking the risk acknowledgement checkbox MUST be rejected
    assert!(panel.confirm_potential_activation_modal().is_err());

    // Render live egui frame while high-risk modal is visible
    let egui_ctx = egui::Context::default();
    let mut ui_out = Vec::new();
    assert!(render_growth_egui_frame(&egui_ctx, &mut panel, &mut ui_out) > 0);

    // Tick checkbox -> confirm -> send ActivatePotential over live WS
    panel.potential_modal.as_mut().unwrap().risk_acknowledged = true;
    let activate_msg = panel
        .confirm_potential_activation_modal()
        .expect("confirm potential modal");
    assert!(panel.potential_modal.is_none());
    ws.send_msg(&activate_msg).await.unwrap();
    let snap = recv_char_snapshot(&mut ws).await;
    panel.sync_char(snap);

    let ignited_card = panel.selected_equip_card().unwrap();
    assert!(ignited_card.potential_active);
    assert_eq!(ignited_card.frame_atlas_key, "ui:frame_potential_ignited.png");
    assert!(ignited_card.lifecycle_badge.contains("本次帮战结束将销毁"));

    // 6. Now socket Lv7 gem over live WS -> succeeds and triggers BOTH +28 Lv7 gem AND +12% potential bonus!
    let lv7_msg = panel
        .request_socket_gem(s_weapon_id, GemKind::Chiyang, 7)
        .expect("Lv7 gem allowed after potential activation");
    ws.send_msg(&lv7_msg).await.unwrap();
    let snap = recv_char_snapshot(&mut ws).await;
    panel.sync_char(snap);
    assert_eq!(panel.selected_equip_card().unwrap().gem_level, 7);
    let patk_lv7 = panel.char_snap.as_ref().unwrap().stats.patk;
    assert!(
        patk_lv7 > patk_lv6 + 28,
        "Lv7 potential gem must grant +28 flat gem patk PLUS +12% potential main-stat bonus ({patk_lv7} > {} + 28)",
        patk_lv6
    );

    // 7. S-grade 「太虚定灵玉」 unlimited stacking renewal (0 -> 1 -> 2 epochs)
    assert!(
        panel.request_apply_spirit_anchor_jade(s_weapon_id).is_err(),
        "cannot apply jade when bag count is 0"
    );
    gw.state
        .db
        .tx_grant_spirit_anchor_jades(char_id as i64, 2)
        .expect("grant 2 jades");
    let fresh = AuthCharService::build_char_snapshot(&gw.state.db, &data, char_id).unwrap();
    panel.sync_char(fresh);
    assert_eq!(panel.spirit_anchor_jade_count(), 2);

    for expected_ext in [1u32, 2u32] {
        let jade_msg = panel
            .request_apply_spirit_anchor_jade(s_weapon_id)
            .expect("apply Taixu Spirit Anchor Jade");
        ws.send_msg(&jade_msg).await.unwrap();
        let snap = recv_char_snapshot(&mut ws).await;
        panel.sync_char(snap);
        let c = panel.selected_equip_card().unwrap();
        assert_eq!(c.extension_charges, expected_ext);
        assert!(c.lifecycle_badge.contains(&format!("已顺延 {expected_ext} 次帮战")));
    }
    assert_eq!(panel.spirit_anchor_jade_count(), 0);

    // 8. Equipment Enlightenment (2 pieces of Yanyang A -> triggers 2-piece resonance!)
    let (second_equipped_id, fresh_snap) = game_server::equip_forge::craft_identify_and_equip(
        &gw.state.db,
        &data,
        char_id,
        "app_armor_qingyun_robe",
        20_26_88,
    )
    .expect("craft, identify & equip second armor piece");
    panel.sync_char(fresh_snap);
    for eid in [s_weapon_id, second_equipped_id] {
        let enl_msg = panel
            .request_enlighten(eid, EnlightenmentSchool::Yanyang, Grade::Yi)
            .expect("request enlighten");
        ws.send_msg(&enl_msg).await.unwrap();
        let snap = recv_char_snapshot(&mut ws).await;
        panel.sync_char(snap);
    }
    let yanyang_res = panel
        .enlightenment_resonances()
        .into_iter()
        .find(|r| r.school == EnlightenmentSchool::Yanyang)
        .expect("Yanyang resonance view");
    assert_eq!(yanyang_res.equipped_pieces, 2);
    assert_eq!(yanyang_res.active_tiers.len(), 1);
    assert_eq!(yanyang_res.active_tiers[0].0, 2);
    let enl_lbl = panel
        .selected_equip_card()
        .unwrap()
        .enlightenment_label
        .clone()
        .unwrap_or_default();
    assert!(
        enl_lbl.contains("炎阳点化[乙") || enl_lbl.contains("炎阳点化[Yi]"),
        "unexpected enlightenment_label: {enl_lbl}"
    );
    let patk_after_enlighten = panel.char_snap.as_ref().unwrap().stats.patk;
    assert!(patk_after_enlighten > patk_lv7);

    // 9. 10-Slot Artifact Dock & Exact Same-Template Recharge Workbench
    let slots_before = panel.artifact_ten_slots();
    let slot0_charges_before = slots_before[0].expect("starter slot 0").charges;
    assert_eq!(slots_before[0].unwrap().artifact_id, "art_chengfeng_seal");

    // Filter must return ONLY the matching unequipped art_chengfeng_seal (ignoring art_taiqing_vase!)
    let sacrifices = panel.matching_recharge_sacrifices(0);
    assert_eq!(sacrifices.len(), 1);
    assert_eq!(sacrifices[0].sacrifice_item_id, matching_sacrifice_id);
    assert_eq!(sacrifices[0].grade, Grade::Yi);
    assert_eq!(sacrifices[0].charge_gain, 5);
    assert!(
        panel.request_recharge_artifact(0, other_artifact_id).is_err(),
        "different-template artifact must be rejected on client workbench"
    );

    // Execute same-template recharge over live WS -> charges +5, sacrifice consumed
    let recharge_msg = panel
        .request_recharge_artifact(0, matching_sacrifice_id)
        .expect("recharge msg");
    ws.send_msg(&recharge_msg).await.unwrap();
    let snap = recv_char_snapshot(&mut ws).await;
    panel.sync_char(snap);
    assert_eq!(
        panel.artifact_ten_slots()[0].unwrap().charges,
        slot0_charges_before + 5
    );
    assert!(panel.matching_recharge_sacrifices(0).is_empty());

    // Equip the Grade-S art_taiqing_vase into slot 2 over live WS
    let equip_art_msg = panel
        .request_equip_artifact(other_artifact_id, 2)
        .expect("equip slot 2");
    ws.send_msg(&equip_art_msg).await.unwrap();
    let snap = recv_char_snapshot(&mut ws).await;
    panel.sync_char(snap);
    assert_eq!(
        panel.artifact_ten_slots()[2].expect("slot 2").artifact_id,
        "art_taiqing_vase"
    );

    // 10. Fixed 6-Point Tactical Route Specialization Builder (mutually exclusive fork!)
    panel.increment_talent("js_phys_immune_ward").expect("rank 1 phys ward");
    panel.increment_talent("js_phys_immune_ward").expect("rank 2 phys ward");
    // Exclusive branch `js_magic_aoe_wrath` MUST now be blocked!
    let wrath_node = panel
        .talent_nodes()
        .into_iter()
        .find(|n| n.talent_id == "js_magic_aoe_wrath")
        .expect("wrath node");
    assert!(wrath_node.blocked_by_exclusive.is_some());
    assert!(panel.increment_talent("js_magic_aoe_wrath").is_err());

    // Spend remaining 4 points across heal routes (total 6/6)
    panel.increment_talent("js_single_heal").unwrap();
    panel.increment_talent("js_single_heal").unwrap();
    panel.increment_talent("js_group_heal").unwrap();
    panel.increment_talent("js_group_heal").unwrap();
    assert_eq!(panel.draft_points_used(), 6);
    assert!(
        panel.increment_talent("js_single_heal").is_err(),
        "7th specialization point must be rejected"
    );

    ws.send_msg(&panel.build_allocate_talents_msg()).await.unwrap();
    let snap = recv_char_snapshot(&mut ws).await;
    panel.sync_char(snap);
    assert!(
        panel
            .char_snap
            .as_ref()
            .unwrap()
            .unlocked_skills
            .iter()
            .any(|s| s == "jishi_phys_ward"),
        "allocating js_phys_immune_ward must unlock branch skill jishi_phys_ward"
    );
    assert!(
        !panel
            .char_snap
            .as_ref()
            .unwrap()
            .unlocked_skills
            .iter()
            .any(|s| s == "jishi_lotus_wrath"),
        "mutually exclusive skill jishi_lotus_wrath must remain locked"
    );

    // 11. Render all 4 GrowthTabs cleanly through native egui 0.36
    for tab in [
        GrowthTab::EquipmentAndGems,
        GrowthTab::Enlightenment,
        GrowthTab::ArtifactRecharge,
        GrowthTab::TalentRoutes,
    ] {
        panel.active_tab = tab;
        let shapes = render_growth_egui_frame(&egui_ctx, &mut panel, &mut ui_out);
        assert!(shapes > 0, "GrowthTab::{tab:?} rendered empty egui frame");
    }
}
