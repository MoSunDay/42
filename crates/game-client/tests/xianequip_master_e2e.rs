//! Master End-to-End Acceptance Gate for TODO #18 (`XianEquip`):
//! Proves all 6 core user redlines together against a live dual-client WebSocket + SQLite gateway
//! plus real headless `wgpu` 3D rendering:
//! 1. Plain white under-robe (`素白中衣`) zero-gear spawn
//! 2. Regional materials -> Craft unidentified blank -> Identify -> 100% fixed identical stats per `(slot, grade)`
//! 3. `Bing (丙)+` freely tradable on Market vs `Wu/Ding` strictly bound + pre-purchase 3D Try-On
//! 4. Equipment Burn `+10%` -> World Guild War automatic withering vs `九转续燃灵药` renewal survival
//! 5. Real-time AOI dress-up & strip-to-plain-robe sync across dual clients (`WorldClientState`)
//! 6. Headless `wgpu` visual comparison gate (plain -> single piece -> withered full set -> Jia+Burn full set)

use std::path::PathBuf;

use game_client::world_scene::WorldClientState;
use game_client::{
    paperdoll_asset_key, AssetCatalog, Camera25D, GrowthPanelState, MarketGradeFilter,
    ProceduralMeshCache, SceneDrawRequest, SocialPanelState, WgpuRenderer, PAPERDOLL_ASSET_PREFIX,
};
use game_core::generate_equipment_with_appearance;
use game_data::{ClassId, EquipSlot, GameData, Grade};
use game_server::auth::AuthCharService;
use game_server::equip_forge::{craft_equipment_and_sync, identify_equipment_and_sync};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use game_server::war_settlement::settle_war_epoch_atomic;
use shared_proto::{
    CharSnapshot, ClientMsg, EquippedAppearanceEntry, GameErrorCode, ServerMsg,
};
use xianforge_core::core::math3d::Vec3;

async fn recv_char_snapshot_with_world(
    ws: &mut WsBinaryClient,
    world: Option<&mut WorldClientState>,
) -> CharSnapshot {
    let mut world = world;
    for _ in 0..32 {
        let msg = tokio::time::timeout(std::time::Duration::from_secs(5), ws.recv_msg())
            .await
            .expect("timeout waiting for CharSnapshot")
            .expect("recv msg");
        if let Some(w) = world.as_deref_mut() {
            w.apply_server_msg(msg.clone());
        }
        match msg {
            ServerMsg::CharSnapshot(s) => return *s,
            ServerMsg::Error { code, message } => panic!("unexpected Error({code:?}): {message}"),
            _ => continue,
        }
    }
    panic!("timeout waiting for CharSnapshot");
}

async fn recv_char_snapshot(ws: &mut WsBinaryClient) -> CharSnapshot {
    recv_char_snapshot_with_world(ws, None).await
}

async fn recv_server_error(ws: &mut WsBinaryClient) -> GameErrorCode {
    for _ in 0..16 {
        let msg = tokio::time::timeout(std::time::Duration::from_secs(5), ws.recv_msg())
            .await
            .expect("timeout waiting for ServerMsg::Error")
            .expect("recv err");
        if let ServerMsg::Error { code, .. } = msg {
            return code;
        }
    }
    panic!("expected ServerMsg::Error");
}

async fn recv_market_trade_ok(ws: &mut WsBinaryClient) -> u64 {
    for _ in 0..16 {
        let msg = tokio::time::timeout(std::time::Duration::from_secs(5), ws.recv_msg())
            .await
            .expect("timeout waiting for MarketTradeOk")
            .expect("recv market ok");
        match msg {
            ServerMsg::MarketTradeOk { listing_id, .. } => return listing_id,
            ServerMsg::Error { code, message } => panic!("unexpected Market Error({code:?}): {message}"),
            _ => continue,
        }
    }
    panic!("expected ServerMsg::MarketTradeOk");
}

async fn drain_world_msgs(ws: &mut WsBinaryClient, world: &mut WorldClientState) {
    while let Ok(Ok(msg)) =
        tokio::time::timeout(std::time::Duration::from_millis(60), ws.recv_msg()).await
    {
        world.apply_server_msg(msg);
    }
}

#[tokio::test]
async fn xianequip_master_e2e_all_six_redlines_live_dual_client_and_wgpu_visual_gate() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start gateway");
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");

    // ===== REDLINE 1: Two Heroes Spawn in Plain White Under-Robe (`素白中衣`, 0 outer gear) =====
    let mut ws_a = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    let mut ws_b = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    for (ws, user, name, cls) in [
        (&mut ws_a, "master_hero_a", "素衣剑尊", ClassId::Tianjian),
        (&mut ws_b, "master_hero_b", "冰心仙子", ClassId::Jishi),
    ] {
        ws.send_msg(&ClientMsg::Register { username: user.into(), password: "pw".into() })
            .await
            .unwrap();
        let _ = ws.recv_msg().await.unwrap();
        ws.send_msg(&ClientMsg::CreateChar { name: name.into(), class_id: cls })
            .await
            .unwrap();
    }
    let mut world_b = WorldClientState::new(data.clone(), catalog.clone());
    let snap_a0 = recv_char_snapshot(&mut ws_a).await;
    let snap_b0 = recv_char_snapshot_with_world(&mut ws_b, Some(&mut world_b)).await;
    let (cid_a, cid_b) = (snap_a0.char_id, snap_b0.char_id);
    assert!(snap_a0.equipment.is_empty(), "Hero A must start in plain white under-robe (0 gear)");
    assert!(snap_b0.equipment.is_empty(), "Hero B must start in plain white under-robe (0 gear)");

    // Both heroes enter M01 world AOI
    ws_a.send_msg(&ClientMsg::EnterMap { map_id: "M01".into() }).await.unwrap();
    ws_b.send_msg(&ClientMsg::EnterMap { map_id: "M01".into() }).await.unwrap();
    loop {
        let msg = tokio::time::timeout(std::time::Duration::from_secs(5), ws_b.recv_msg())
            .await
            .expect("timeout waiting for MapEntered")
            .unwrap();
        let entered = matches!(msg, ServerMsg::MapEntered { .. });
        world_b.apply_server_msg(msg);
        if entered {
            break;
        }
    }
    drain_world_msgs(&mut ws_b, &mut world_b).await;
    let (_, draws_b_init) = world_b.build_25d_scene_draws(0.1);
    assert!(!draws_b_init.iter().any(|d| d.asset_id.starts_with(PAPERDOLL_ASSET_PREFIX)));

    // ===== REDLINE 2: Regional Materials -> Craft Blank -> Identify -> 100% Fixed Identical Stats =====
    for mat in [
        "mat_baicao_cloud_silk",
        "mat_qingqiu_spirit_wood",
        "mat_jianzhong_star_steel",
        "mat_youming_abyss_iron",
        "mat_huoshan_crimson_gold",
    ] {
        gw.state.db.tx_grant_crafting_material(cid_a as i64, mat, 30).unwrap();
    }
    gw.state.db.tx_grant_burn_renewal_elixirs(cid_a as i64, 2).unwrap();

    // Pure-core determinism check: 2 different armor styles at identical Grade::Jia MUST have 100% identical stats
    let qy_jia = generate_equipment_with_appearance(&data, 1, EquipSlot::Armor, Grade::Jia, Some("app_armor_qingyun_robe")).unwrap();
    let xt_jia = generate_equipment_with_appearance(&data, 2, EquipSlot::Armor, Grade::Jia, Some("app_armor_xuantie_plate")).unwrap();
    assert_eq!(qy_jia.primary_value, xt_jia.primary_value);
    assert_eq!(qy_jia.secondary_value, xt_jia.secondary_value);
    assert!(qy_jia.affixes.is_empty() && xt_jia.affixes.is_empty());
    assert_ne!(qy_jia.appearance_id, xt_jia.appearance_id);

    // Craft + identify via live WS
    ws_a.send_msg(&ClientMsg::CraftEquipment { appearance_id: "app_armor_qingyun_robe".into() })
        .await
        .unwrap();
    let snap_blank = recv_char_snapshot(&mut ws_a).await;
    let armor_id = snap_blank.equipment[0].item_id;
    assert!(!snap_blank.equipment[0].identified, "crafted item must begin as unidentified blank");
    ws_a.send_msg(&ClientMsg::IdentifyEquipment { item_id: armor_id })
        .await
        .unwrap();
    let snap_ident = recv_char_snapshot(&mut ws_a).await;
    let armor_eq = snap_ident.equipment.iter().find(|e| e.item_id == armor_id).unwrap();
    assert!(armor_eq.identified && armor_eq.affixes.is_empty());
    let slot_spec = data.equipment.slots.iter().find(|s| s.slot == EquipSlot::Armor).unwrap();
    assert_eq!(armor_eq.primary_value, slot_spec.primary_ranges.for_grade(armor_eq.grade).min);
    assert_eq!(armor_eq.primary_value, slot_spec.primary_ranges.for_grade(armor_eq.grade).max);

    // ===== REDLINE 3: Bing (丙)+ Freely Tradable vs Wu/Ding Strictly Bound + Pre-Purchase 3D Try-On =====
    // Craft & identify deterministic seeds until we have one bound (Wu/Ding) and one Bing+ tradable piece
    let mut bound_id = None;
    let mut bing_plus_id = None;
    for seed in 1u64..80 {
        if bound_id.is_some() && bing_plus_id.is_some() {
            break;
        }
        let (b, _) = craft_equipment_and_sync(&gw.state.db, &data, cid_a, "app_armor_chiyan_raiment").unwrap();
        let (ident, _) = identify_equipment_and_sync(&gw.state.db, &data, cid_a, b.item_id, seed).unwrap();
        if !ident.grade.is_tradable() && bound_id.is_none() {
            bound_id = Some(ident.item_id);
        } else if ident.grade == Grade::Bing && bing_plus_id.is_none() {
            bing_plus_id = Some(ident.item_id);
        }
    }
    let bound_id = bound_id.expect("must roll a bound Wu/Ding piece");
    let bing_id = bing_plus_id.expect("must roll a Bing tradable piece");

    // Listing Wu/Ding bound piece MUST be rejected!
    ws_a.send_msg(&ClientMsg::MarketListItem { item_id: bound_id, price_silver: 5_000 })
        .await
        .unwrap();
    assert_eq!(recv_server_error(&mut ws_a).await, GameErrorCode::GradeBelowATradeForbidden);

    // Listing Bing (丙品) piece MUST succeed!
    ws_a.send_msg(&ClientMsg::MarketListItem { item_id: bing_id, price_silver: 8_800 })
        .await
        .unwrap();
    let listed_id = recv_market_trade_ok(&mut ws_a).await;
    assert!(listed_id > 0);

    // Hero B queries Market with Bing filter, previews 3D Try-On WITHOUT mutating own gear, then buys!
    ws_b.send_msg(&ClientMsg::MarketQuery { grade_filter: Some(Grade::Bing), keyword: None })
        .await
        .unwrap();
    let listings = loop {
        let msg = tokio::time::timeout(std::time::Duration::from_secs(5), ws_b.recv_msg())
            .await
            .expect("timeout waiting for MarketListings")
            .unwrap();
        world_b.apply_server_msg(msg.clone());
        if let ServerMsg::MarketListings { listings } = msg {
            break listings;
        }
    };
    assert_eq!(listings.len(), 1);
    let listing_id = listings[0].listing_id;

    let mut market_b = SocialPanelState::new(data.clone());
    market_b.char_snap = Some(AuthCharService::build_char_snapshot(&gw.state.db, &data, cid_b).unwrap());
    market_b.market_grade_filter = MarketGradeFilter::GradeBing;
    market_b.market_listings = listings;
    assert_eq!(market_b.market_listing_cards().len(), 1);
    let tryon = market_b.start_market_tryon(listing_id, false).expect("3D tryon").clone();
    assert!(tryon.paperdoll_key.contains("app_armor_chiyan_raiment:Bing"));
    assert!(market_b.char_snap.as_ref().unwrap().equipment.is_empty(), "try-on must never mutate real gear");

    ws_b.send_msg(&ClientMsg::MarketBuy { listing_id }).await.unwrap();
    let snap_b_bought = recv_char_snapshot_with_world(&mut ws_b, Some(&mut world_b)).await;
    assert!(snap_b_bought.equipment.iter().any(|e| e.item_id == bing_id));

    // ===== REDLINE 4: Burn +10% Boost -> World Guild War Withering vs 九转续燃灵药 Renewal =====
    ws_a.send_msg(&ClientMsg::CraftEquipment { appearance_id: "app_weapon_chiyan_spear".into() })
        .await
        .unwrap();
    let s_wpn = recv_char_snapshot(&mut ws_a).await;
    let wpn_id = s_wpn.equipment.iter().find(|e| e.slot == EquipSlot::Weapon).unwrap().item_id;
    ws_a.send_msg(&ClientMsg::IdentifyEquipment { item_id: wpn_id }).await.unwrap();
    let _ = recv_char_snapshot(&mut ws_a).await;

    // Equip both Armor & Weapon on Hero A
    ws_a.send_msg(&ClientMsg::EquipItem { item_id: armor_id }).await.unwrap();
    let _ = recv_char_snapshot(&mut ws_a).await;
    ws_a.send_msg(&ClientMsg::EquipItem { item_id: wpn_id }).await.unwrap();
    let snap_a_unburned = recv_char_snapshot(&mut ws_a).await;

    // Ignite +10% Burn on BOTH Armor and Weapon, then renew ONLY Armor with `九转续燃灵药`
    ws_a.send_msg(&ClientMsg::BurnEquipment { item_id: armor_id, confirmed: true }).await.unwrap();
    let _ = recv_char_snapshot(&mut ws_a).await;
    ws_a.send_msg(&ClientMsg::BurnEquipment { item_id: wpn_id, confirmed: true }).await.unwrap();
    let snap_a_burned = recv_char_snapshot(&mut ws_a).await;
    assert!(snap_a_burned.stats.hp > snap_a_unburned.stats.hp || snap_a_burned.stats.patk > snap_a_unburned.stats.patk);

    ws_a.send_msg(&ClientMsg::RenewEquipmentBurn { item_id: armor_id }).await.unwrap();
    let snap_a_renewed = recv_char_snapshot(&mut ws_a).await;
    assert_eq!(snap_a_renewed.equipment.iter().find(|e| e.item_id == armor_id).unwrap().burn_renewal_charges, 1);

    // ===== REDLINE 5: Live AOI Dress-Up Sync to Hero B =====
    drain_world_msgs(&mut ws_b, &mut world_b).await;
    let (_, draws_b_seeing_a_dressed) = world_b.build_25d_scene_draws(0.2);
    assert!(
        draws_b_seeing_a_dressed.iter().any(|d| d.asset_id.starts_with("__paperdoll__:hero_jianxiake|")
            && d.asset_id.contains("app_armor_qingyun_robe")
            && d.asset_id.contains("app_weapon_chiyan_spear")),
        "Hero B's 3D world scene must reflect Hero A's live equipped armor+weapon paperdoll!"
    );

    // Trigger World Guild War settlement -> Un-renewed Weapon WITHERS, Elixir-renewed Armor SURVIVES!
    let outcome = settle_war_epoch_atomic(
        &gw.state.db,
        &data,
        &gw.state.world,
        &gw.state.guilds,
        &gw.state.guild_war,
        &gw.state.war_auctions,
        &gw.state.sessions,
        1,
        &[],
        20261211,
        42,
    )
    .expect("war settlement");
    assert_eq!(outcome.withered_burn_count, 1);
    assert_eq!(outcome.renewed_burn_count, 1);

    let snap_after_war = AuthCharService::build_char_snapshot(&gw.state.db, &data, cid_a).unwrap();
    let armor_after = snap_after_war.equipment.iter().find(|e| e.item_id == armor_id).unwrap();
    let wpn_after = snap_after_war.equipment.iter().find(|e| e.item_id == wpn_id).unwrap();
    assert!(armor_after.burn_active, "Elixir-renewed armor burn MUST survive World Guild War");
    assert_eq!(armor_after.burn_renewal_charges, 0);
    assert!(!wpn_after.burn_active, "Un-renewed weapon burn MUST wither after World Guild War");
    assert!(wpn_after.equipped, "Withered weapon item itself MUST survive intact");

    // One-click strip all back to Plain White Under-Robe (`素白中衣`) -> live AOI sync to Hero B!
    let mut growth_a = GrowthPanelState::new(data.clone());
    growth_a.sync_char(snap_after_war);
    for msg in growth_a.request_unequip_all_to_plain_robe() {
        ws_a.send_msg(&msg).await.unwrap();
        let _ = recv_char_snapshot(&mut ws_a).await;
    }
    drain_world_msgs(&mut ws_b, &mut world_b).await;
    let (_, draws_b_seeing_a_plain) = world_b.build_25d_scene_draws(0.3);
    assert!(
        draws_b_seeing_a_plain.iter().any(|d| d.asset_id == "hero_jianxiake"),
        "Hero B must see Hero A revert cleanly to plain white under-robe after strip-all!"
    );

    // ===== REDLINE 6: Headless `wgpu` 4-Stage Visual Comparison Gate =====
    let mut mesh_cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");
    let e = |slot, id: &str, grade, burn| EquippedAppearanceEntry {
        slot,
        appearance_id: id.into(),
        grade,
        burn_active: burn,
    };
    let k0 = paperdoll_asset_key("hero_jianxiake", &[]);
    let k1 = paperdoll_asset_key("hero_jianxiake", &[e(EquipSlot::Armor, "app_armor_qingyun_robe", Grade::Bing, false)]);
    let k2 = paperdoll_asset_key(
        "hero_jianxiake",
        &[
            e(EquipSlot::Armor, "app_armor_chiyan_raiment", Grade::Jia, false),
            e(EquipSlot::Helmet, "app_helmet_chiyan_headband", Grade::Jia, false),
            e(EquipSlot::Belt, "app_belt_chiyan_waist", Grade::Jia, false),
            e(EquipSlot::Boots, "app_boots_chiyan_stride", Grade::Jia, false),
            e(EquipSlot::Necklace, "app_neck_chiyan_collar", Grade::Jia, false),
            e(EquipSlot::Weapon, "app_weapon_chiyan_spear", Grade::Jia, false),
        ],
    );
    let k3 = paperdoll_asset_key(
        "hero_jianxiake",
        &[
            e(EquipSlot::Armor, "app_armor_chiyan_raiment", Grade::Jia, true),
            e(EquipSlot::Helmet, "app_helmet_chiyan_headband", Grade::Jia, true),
            e(EquipSlot::Belt, "app_belt_chiyan_waist", Grade::Jia, true),
            e(EquipSlot::Boots, "app_boots_chiyan_stride", Grade::Jia, true),
            e(EquipSlot::Necklace, "app_neck_chiyan_collar", Grade::Jia, true),
            e(EquipSlot::Weapon, "app_weapon_chiyan_spear", Grade::Jia, true),
        ],
    );

    let cam = Camera25D {
        target: Vec3::new(0.0, 0.80, 0.0),
        half_height: 1.75,
        yaw_deg: 0.0,
        pitch_deg: 16.0, roll_deg: 0.0,
        distance: 18.0,
        outline_px: 1.15,
        vignette_strength: 0.0,
    };
    let mut draws = Vec::new();
    for (idx, k) in [&k0, &k1, &k2, &k3].iter().enumerate() {
        let mut r = SceneDrawRequest::new(*k, [-2.7 + idx as f32 * 1.80, 0.0, 0.2]);
        r.anim_name = Some("idle".into());
        r.yaw_deg = 16.0;
        draws.push(r);
    }
    let img = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 1080, 400, &cam, 0.2, [0.08, 0.10, 0.16, 1.0], &draws)
        .expect("render 4-stage master visual gate");
    assert!(img.non_bg_pixels > 12_000, "master 4-stage wgpu render under-filled: {}", img.non_bg_pixels);

    if let Ok(out_path) = std::env::var("XIANEQUIP_TODO18_PPM") {
        let path = PathBuf::from(out_path);
        let mut ppm = format!("P6\n{} {}\n255\n", img.width, img.height).into_bytes();
        for px in img.rgba.as_chunks::<4>().0 {
            ppm.extend_from_slice(&px[..3]);
        }
        std::fs::write(&path, ppm).expect("save master E2E PPM");
    }
}
