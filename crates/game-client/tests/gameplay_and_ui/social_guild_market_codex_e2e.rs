use game_client::{
    render_social_egui_frame, MarketGradeFilter, SocialPanelState, SocialTab,
};
use game_core::{generate_equipment, DeterministicRng};
use game_data::{ClassId, EquipSlot, GameData, Grade};
use game_server::auth::AuthCharService;
use game_server::db::{ArtifactRow, EquipmentRow};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    ClientMsg, GameErrorCode, GuildRank, GuildWarStage, PotentialSettlementItem, ServerMsg,
    WarSettlementReport,
};

async fn drain_until<F>(ws: &mut WsBinaryClient, state: &mut SocialPanelState, mut stop: F) -> ServerMsg
where
    F: FnMut(&ServerMsg) -> bool,
{
    for _ in 0..32 {
        let msg = ws.recv_msg().await.expect("recv server msg");
        let matched = stop(&msg);
        state.apply_server_msg(msg.clone());
        if matched {
            return msg;
        }
    }
    panic!("timed out waiting for expected ServerMsg");
}

#[tokio::test]
async fn social_ui_e2e_guild_hall_war_settlement_ten_map_codex_and_aplus_market() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start live gateway");
    let data = GameData::load_embedded().expect("embedded game data");

    let mut ws_a = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    let mut ws_b = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    let mut ui_a = SocialPanelState::new(data.clone());
    let mut ui_b = SocialPanelState::new(data.clone());

    // 1. Register & create two live players over binary WS
    ws_a.send_msg(&ClientMsg::Register {
        username: "guild_leader_a".into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    drain_until(&mut ws_a, &mut ui_a, |m| matches!(m, ServerMsg::LoginOk { .. })).await;
    ws_a.send_msg(&ClientMsg::CreateChar {
        name: "青龙帮主".into(),
        class_id: ClassId::Tianjian,
    })
    .await
    .unwrap();
    drain_until(&mut ws_a, &mut ui_a, |m| matches!(m, ServerMsg::CharSnapshot(_))).await;
    let char_a = ui_a.self_char_id().unwrap();

    ws_b.send_msg(&ClientMsg::Register {
        username: "guild_member_b".into(),
        password: "pw".into(),
    })
    .await
    .unwrap();
    drain_until(&mut ws_b, &mut ui_b, |m| matches!(m, ServerMsg::LoginOk { .. })).await;
    ws_b.send_msg(&ClientMsg::CreateChar {
        name: "玄雷商人".into(),
        class_id: ClassId::Xuanlei,
    })
    .await
    .unwrap();
    drain_until(&mut ws_b, &mut ui_b, |m| matches!(m, ServerMsg::CharSnapshot(_))).await;
    let char_b = ui_b.self_char_id().unwrap();

    // 2. Guild Hall: Create -> SetNotice -> Apply -> Approve -> SetRank(WarCaptain) -> GuildChat
    let create_msg = ui_a.request_create_guild("青龙仙盟").unwrap();
    ws_a.send_msg(&create_msg).await.unwrap();
    drain_until(&mut ws_a, &mut ui_a, |m| matches!(m, ServerMsg::GuildSnapshot(_))).await;
    let guild_id = ui_a.guild_info.as_ref().unwrap().guild_id;
    assert_eq!(ui_a.self_guild_rank(), Some(GuildRank::Leader));
    assert!(ui_a.can_manage_guild());
    assert!(ui_a.can_signup_war());

    let notice_msg = ui_a.request_set_notice("今晚 20:00 集结宣战苍莽剑冢！").unwrap();
    ws_a.send_msg(&notice_msg).await.unwrap();
    drain_until(&mut ws_a, &mut ui_a, |m| matches!(m, ServerMsg::GuildSnapshot(_))).await;
    assert_eq!(
        ui_a.guild_info.as_ref().unwrap().notice,
        "今晚 20:00 集结宣战苍莽剑冢！"
    );

    ws_b.send_msg(&ui_b.request_apply_guild(guild_id)).await.unwrap();
    drain_until(&mut ws_b, &mut ui_b, |m| {
        matches!(m, ServerMsg::ActivityFeedback { activity_id, .. } if activity_id == "guild")
    })
    .await;
    let approve_msg = ui_a.request_approve_member(char_b).unwrap();
    ws_a.send_msg(&approve_msg).await.unwrap();
    let approved_snap = drain_until(&mut ws_a, &mut ui_a, |m| {
        matches!(m, ServerMsg::GuildSnapshot(g) if g.members.len() == 2)
    })
    .await;
    ui_b.apply_server_msg(approved_snap);
    assert_eq!(ui_b.self_guild_rank(), Some(GuildRank::Member));
    assert!(!ui_b.can_signup_war());

    // Promote B to WarCaptain -> B now gains war-signup privilege!
    let rank_msg = ui_a
        .request_set_member_rank(char_b, GuildRank::WarCaptain)
        .unwrap();
    ws_a.send_msg(&rank_msg).await.unwrap();
    let promoted_snap = drain_until(&mut ws_a, &mut ui_a, |m| {
        matches!(m, ServerMsg::GuildSnapshot(g) if g.members.iter().any(|x| x.char_id == char_b && x.rank == GuildRank::WarCaptain))
    })
    .await;
    ui_b.apply_server_msg(promoted_snap);
    assert!(ui_b.can_signup_war());

    // Guild chat broadcast synced to both A and B
    let chat_msg = ui_b.request_guild_chat("法器充能已备齐，准备抢占 M06！").unwrap();
    ws_b.send_msg(&chat_msg).await.unwrap();
    drain_until(&mut ws_a, &mut ui_a, |m| {
        matches!(m, ServerMsg::GuildChatBroadcast { sender_char_id, .. } if *sender_char_id == char_b)
    })
    .await;
    drain_until(&mut ws_b, &mut ui_b, |m| {
        matches!(m, ServerMsg::GuildChatBroadcast { sender_char_id, .. } if *sender_char_id == char_b)
    })
    .await;
    assert_eq!(ui_a.guild_chat_log.len(), 1);
    assert!(ui_a.guild_chat_log[0].message.contains("M06"));

    // 3. Guild War Standings & Signup + Settlement Report Modal
    // Guard: cannot declare war on Safe Zone M01!
    assert!(ui_a.request_signup_war("M01").is_err());

    gw.state
        .guild_war
        .open_registration(&gw.state.db, &gw.state.guilds, 1)
        .expect("open war epoch 1 registration");
    gw.state
        .world
        .set_map_owner(
            Some(&gw.state.db),
            "M06",
            Some(guild_id),
            Some("青龙仙盟".into()),
            1,
        )
        .unwrap();

    let signup_msg = ui_a.request_signup_war("M06").unwrap();
    ws_a.send_msg(&signup_msg).await.unwrap();
    ws_a.send_msg(&ui_a.request_query_guild_war()).await.unwrap();
    drain_until(&mut ws_a, &mut ui_a, |m| {
        matches!(m, ServerMsg::GuildWarStatus { war_epoch: 1, stage: GuildWarStage::Registration, .. })
    })
    .await;
    assert_eq!(ui_a.war_epoch, 1);
    assert_eq!(ui_a.war_stage, GuildWarStage::Registration);
    assert_eq!(ui_a.war_maps.len(), 5, "all 5 conquerable PVP maps M06..M10 must appear");

    // Verify War Settlement Report Modal rendering & state synchronization
    ui_a.apply_server_msg(ServerMsg::WarSettlement(WarSettlementReport {
        war_epoch: 1,
        map_winners: vec![("M06".into(), guild_id, "青龙仙盟".into())],
        destroyed_count: 3,
        extended_count: 2,
        personal_items: vec![
            PotentialSettlementItem {
                item_id: 700_001,
                owner_char_id: char_a,
                equip_name: "天罡赤阳剑".into(),
                destroyed: false,
                remaining_extensions: 1,
            },
            PotentialSettlementItem {
                item_id: 700_002,
                owner_char_id: char_a,
                equip_name: "玄铁护心甲".into(),
                destroyed: true,
                remaining_extensions: 0,
            },
        ],
        destroyed_pets_count: 0,
        personal_pets: Vec::new(),
        withered_burn_count: 0,
        renewed_burn_count: 0,
        personal_burn_items: Vec::new(),
    }));
    assert!(ui_a.war_settlement_modal.is_some());
    assert!(ui_a.feedback_banner.contains("全服销毁潜能装 3 件"));
    assert!(ui_a.feedback_banner.contains("太虚定灵玉顺延 2 件"));

    // 4. 10-Map World Drop Codex (strictly 5 Safe + 5 PVP = 50%, reverse drop lookup, live travel)
    let codex = ui_a.map_codex_entries();
    assert_eq!(codex.len(), 10);
    assert_eq!(codex.iter().filter(|m| m.is_pvp).count(), 5);
    assert_eq!(codex.iter().filter(|m| !m.is_pvp).count(), 5);
    let m06 = codex.iter().find(|m| m.map_id == "M06").unwrap();
    assert_eq!(m06.owner_guild_name.as_deref(), Some("青龙仙盟"));
    assert!(m06.territory_rule_summary.contains("单向宣战"));
    assert!(m06.featured_drops.iter().any(|d| d.display_name.contains("赤阳石")));
    assert!(m06.activities.iter().any(|a| a.name == "六十四卦" && a.daily_limit == 2));

    // Reverse search for S-grade 太虚定灵玉 -> strictly pinpoints M10 幽冥裂谷!
    let jade_maps = ui_a.search_drop_sources("太虚定灵玉");
    assert_eq!(jade_maps.len(), 1);
    assert_eq!(jade_maps[0].map_id, "M10");
    assert_eq!(jade_maps[0].name, "幽冥裂谷");

    // One-click travel from Drop Codex directly enters M06 over live WS
    let travel_msg = ui_a.request_travel_to_map("M06").unwrap();
    ws_a.send_msg(&travel_msg).await.unwrap();
    let entered = drain_until(&mut ws_a, &mut ui_a, |m| {
        matches!(m, ServerMsg::MapEntered { map_id, .. } if map_id == "M06")
    })
    .await;
    assert!(matches!(
        entered,
        ServerMsg::MapEntered {
            is_pvp: true,
            owner_guild_id: Some(oid),
            ..
        } if oid == guild_id
    ));

    // 5. A+ Only Market UI & Double-Gate Redline (Client + Authoritative Server)
    let mut rng = DeterministicRng::new(99_001);
    let c_weapon_id = 910_001u64;
    let c_weapon = generate_equipment(&data, c_weapon_id, EquipSlot::Weapon, Grade::Ding, &mut rng).unwrap();
    let a_weapon_id = 910_002u64;
    let a_weapon = generate_equipment(&data, a_weapon_id, EquipSlot::Weapon, Grade::Yi, &mut rng).unwrap();

    for (id, eq, gstr, trad) in [
        (c_weapon_id, &c_weapon, "C", false),
        (a_weapon_id, &a_weapon, "A", true),
    ] {
        gw.state
            .db
            .tx_insert_equipment(&EquipmentRow {
                item_id: id as i64,
                owner_char_id: char_a as i64,
                slot: "weapon".into(),
                name: eq.name.clone(),
                grade: gstr.into(),
                appearance_id: "app_weapon_qingfeng_sword".into(),
                identified: true,
                primary_value: eq.primary_value as i64,
                secondary_value: eq.secondary_value as i64,
                affixes_json: serde_json::to_string(&eq.affixes).unwrap(),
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
                tradable: trad,
                location: "bag".into(),
                destroyed_epoch: None,
                version: 1,
                crafter_name: None,
                crafter_badge: None,
                guaranteed_min_grade: None,
            })
            .unwrap();
    }

    let s_art_id = 910_003u64;
    gw.state
        .db
        .tx_insert_artifact(&ArtifactRow {
            item_id: s_art_id as i64,
            owner_char_id: char_a as i64,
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
        .unwrap();

    let fresh_a = AuthCharService::build_char_snapshot(&gw.state.db, &data, char_a).unwrap();
    ui_a.apply_server_msg(ServerMsg::CharSnapshot(Box::new(fresh_a)));

    let bag_items = ui_a.listable_bag_items();
    let c_card = bag_items.iter().find(|x| x.item_id == c_weapon_id).unwrap();
    let a_card = bag_items.iter().find(|x| x.item_id == a_weapon_id).unwrap();
    let s_card = bag_items.iter().find(|x| x.item_id == s_art_id).unwrap();
    assert!(!c_card.can_list);
    assert_eq!(c_card.badge_atlas_key, "ui:badge_bound_cb.png");
    let reason = c_card.blocked_reason.as_deref().unwrap();
    assert!(
        reason.contains("丙") || reason.contains("A/S"),
        "unexpected blocked_reason: {reason}"
    );
    assert!(a_card.can_list);
    assert_eq!(a_card.badge_atlas_key, "ui:badge_tradable_aplus.png");
    assert!(s_card.can_list);
    assert_eq!(s_card.frame_atlas_key, "ui:frame_grade_jia.png");

    // Client-side guard blocks C-grade listing
    assert!(ui_a.request_list_item(c_weapon_id, 1000).is_err());

    // Even bypassing client UI directly to server MUST fail with GradeBelowATradeForbidden!
    ws_a.send_msg(&ClientMsg::MarketListItem {
        item_id: c_weapon_id,
        price_silver: 1000,
    })
    .await
    .unwrap();
    let err_msg = drain_until(&mut ws_a, &mut ui_a, |m| matches!(m, ServerMsg::Error { .. })).await;
    assert!(matches!(
        err_msg,
        ServerMsg::Error {
            code: GameErrorCode::GradeBelowATradeForbidden,
            ..
        }
    ));

    // List A-grade weapon (5000 silver) & S-grade artifact (12000 silver) cleanly
    let list_a_msg = ui_a.request_list_item(a_weapon_id, 5000).unwrap();
    ws_a.send_msg(&list_a_msg).await.unwrap();
    let ok_a = drain_until(&mut ws_a, &mut ui_a, |m| matches!(m, ServerMsg::MarketTradeOk { .. })).await;
    let listing_a_id = match ok_a {
        ServerMsg::MarketTradeOk { listing_id, .. } => listing_id,
        _ => unreachable!(),
    };

    let list_s_msg = ui_a.request_list_item(s_art_id, 12_000).unwrap();
    ws_a.send_msg(&list_s_msg).await.unwrap();
    let ok_s = drain_until(&mut ws_a, &mut ui_a, |m| matches!(m, ServerMsg::MarketTradeOk { .. })).await;
    let listing_s_id = match ok_s {
        ServerMsg::MarketTradeOk { listing_id, .. } => listing_id,
        _ => unreachable!(),
    };

    // Player B filters strictly Grade S -> sees ONLY art_taiqing_vase!
    ui_b.market_grade_filter = MarketGradeFilter::GradeS;
    ws_b.send_msg(&ui_b.request_market_query()).await.unwrap();
    drain_until(&mut ws_b, &mut ui_b, |m| matches!(m, ServerMsg::MarketListings { .. })).await;
    assert_eq!(ui_b.market_listing_cards().len(), 1);
    assert_eq!(ui_b.market_listing_cards()[0].listing_id, listing_s_id);
    assert_eq!(ui_b.market_listing_cards()[0].grade, Grade::Jia);

    // Player B switches to All A+ -> sees BOTH A & S listings, and buys A-grade weapon!
    let b_silver_before = ui_b.self_silver();
    ui_b.market_grade_filter = MarketGradeFilter::AllAPlus;
    ws_b.send_msg(&ui_b.request_market_query()).await.unwrap();
    drain_until(&mut ws_b, &mut ui_b, |m| matches!(m, ServerMsg::MarketListings { .. })).await;
    assert_eq!(ui_b.market_listing_cards().len(), 2);

    let buy_msg = ui_b.request_buy_listing(listing_a_id).unwrap();
    ws_b.send_msg(&buy_msg).await.unwrap();
    drain_until(&mut ws_b, &mut ui_b, |m| matches!(m, ServerMsg::CharSnapshot(_))).await;
    assert_eq!(ui_b.self_silver(), b_silver_before - 5000);
    assert!(ui_b
        .char_snap
        .as_ref()
        .unwrap()
        .equipment
        .iter()
        .any(|e| e.item_id == a_weapon_id));

    // Player A queries & cancels the remaining S-grade artifact listing
    ws_a.send_msg(&ui_a.request_market_query()).await.unwrap();
    drain_until(&mut ws_a, &mut ui_a, |m| matches!(m, ServerMsg::MarketListings { .. })).await;
    let cancel_msg = ui_a.request_cancel_listing(listing_s_id).unwrap();
    ws_a.send_msg(&cancel_msg).await.unwrap();
    drain_until(&mut ws_a, &mut ui_a, |m| matches!(m, ServerMsg::MarketTradeOk { .. })).await;

    // 6. Render ALL 4 SocialTabs + WarSettlementReport modal via native egui 0.36
    let egui_ctx = egui::Context::default();
    let mut out = Vec::new();
    for tab in [
        SocialTab::GuildHall,
        SocialTab::GuildWar,
        SocialTab::WorldDropCodex,
        SocialTab::MarketAPlus,
    ] {
        ui_a.active_tab = tab;
        let shapes = render_social_egui_frame(&egui_ctx, &mut ui_a, &mut out);
        assert!(shapes > 0, "SocialTab::{tab:?} rendered empty egui frame");
    }
}
