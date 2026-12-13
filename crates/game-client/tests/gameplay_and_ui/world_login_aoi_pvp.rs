use game_client::{
    render_world_egui_frame, AssetCatalog, ClientScreen, ProceduralMeshCache, PvpBlockReason,
    PvpButtonState, WasdDirection, WgpuRenderer, WorldClientState,
};
use game_data::{ClassId, GameData};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{ClientMsg, GameErrorCode, GuildCommand, ServerMsg};

async fn drain_until<F>(ws: &mut WsBinaryClient, client: &mut WorldClientState, mut stop: F)
where
    F: FnMut(&ServerMsg) -> bool,
{
    for _ in 0..32 {
        let msg = ws.recv_msg().await.expect("recv server msg");
        let done = stop(&msg);
        client.apply_server_msg(msg);
        if done {
            return;
        }
    }
    panic!("Timed out waiting for expected ServerMsg");
}

#[test]
fn login_class_select_preview_and_25d_gpu_world_rendering_work_cleanly() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut state = WorldClientState::new(data, catalog);

    // 1. Login & 4-Class Preview verify all 6 Rank-1 core skills + 6 specialization route points
    assert_eq!(state.screen, ClientScreen::Login);
    assert_eq!(state.login.class_previews.len(), 4);
    for card in &state.login.class_previews {
        assert_eq!(card.base_aptitude, 100);
        assert_eq!(card.default_skill_rank, 1);
        assert_eq!(card.bonus_route_points, 6);
        assert_eq!(card.core_skills.len(), 6, "Class {} must unlock 6 core skills at Rank 1", card.name);
        assert!(card.route_branches.len() >= 4);
    }

    // Exercise Login & ClassSelect egui screens
    let egui_ctx = egui::Context::default();
    let mut out = Vec::new();
    assert!(render_world_egui_frame(&egui_ctx, &mut state, &mut out) > 0);

    state.apply_server_msg(ServerMsg::LoginOk {
        session_token: "tok-demo".into(),
        has_char: false,
    });
    assert_eq!(state.screen, ClientScreen::ClassSelect);
    state.select_class(ClassId::Lingxu);
    assert!(render_world_egui_frame(&egui_ctx, &mut state, &mut out) > 0);

    // 2. Render live 2.5D GPU hero showcase on ClassSelect screen strictly from pure-text blueprints
    let mut renderer = WgpuRenderer::new_headless().expect("wgpu renderer");
    let mut mesh_cache = ProceduralMeshCache::new();
    let (cam, draws) = state.build_25d_scene_draws(0.5);
    assert_eq!(draws.len(), 5); // Tianjing Pavilion + 4 class heroes
    let frame = renderer
        .render_scene_offscreen(
            &state.catalog,
            &mut mesh_cache,
            320,
            200,
            &cam,
            0.5,
            [0.06, 0.08, 0.14, 1.0],
            &draws,
        )
        .expect("render class select 2.5D showcase");
    assert!(frame.non_bg_pixels > 5000, "ClassSelect 2.5D GPU frame must not be blank");
}

#[tokio::test]
async fn dual_clients_sync_aoi_movement_map_switch_badges_and_one_way_pvp_parity() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start live game-server gateway");

    let mut ws_a = WsBinaryClient::connect(gw.local_addr).await.unwrap();
    let mut ws_b = WsBinaryClient::connect(gw.local_addr).await.unwrap();

    let mut client_a = WorldClientState::new(
        GameData::load_embedded().unwrap(),
        AssetCatalog::load_embedded().unwrap(),
    );
    let mut client_b = WorldClientState::new(
        GameData::load_embedded().unwrap(),
        AssetCatalog::load_embedded().unwrap(),
    );

    // 1. Both clients register, transition Login -> ClassSelect -> CreateChar -> WorldRoaming
    client_a.login.username = "lord_user".into();
    client_a.login.password = "pw123".into();
    client_a.login.char_name = "青龙剑主".into();
    client_a.select_class(ClassId::Tianjian);
    ws_a.send_msg(&client_a.build_register_msg()).await.unwrap();
    drain_until(&mut ws_a, &mut client_a, |m| matches!(m, ServerMsg::LoginOk { .. })).await;
    assert_eq!(client_a.screen, ClientScreen::ClassSelect);
    ws_a.send_msg(&client_a.build_create_char_msg()).await.unwrap();
    drain_until(&mut ws_a, &mut client_a, |m| matches!(m, ServerMsg::CharSnapshot(_))).await;
    assert_eq!(client_a.screen, ClientScreen::WorldRoaming);
    let char_a = client_a.self_char_id().unwrap();

    client_b.login.username = "rival_user".into();
    client_b.login.password = "pw123".into();
    client_b.login.char_name = "玄雷行者".into();
    client_b.select_class(ClassId::Xuanlei);
    ws_b.send_msg(&client_b.build_register_msg()).await.unwrap();
    drain_until(&mut ws_b, &mut client_b, |m| matches!(m, ServerMsg::LoginOk { .. })).await;
    ws_b.send_msg(&client_b.build_create_char_msg()).await.unwrap();
    drain_until(&mut ws_b, &mut client_b, |m| matches!(m, ServerMsg::CharSnapshot(_))).await;
    let char_b = client_b.self_char_id().unwrap();

    // 2. Create two rival guilds over real WS & assign Guild A as conqueror of M06 苍莽剑冢
    ws_a.send_msg(&ClientMsg::Guild(GuildCommand::Create { name: "青龙盟".into() }))
        .await
        .unwrap();
    drain_until(&mut ws_a, &mut client_a, |m| matches!(m, ServerMsg::GuildSnapshot(_))).await;
    let guild_a = client_a.self_char.as_ref().unwrap().guild_id.unwrap();

    ws_b.send_msg(&ClientMsg::Guild(GuildCommand::Create { name: "白虎堂".into() }))
        .await
        .unwrap();
    drain_until(&mut ws_b, &mut client_b, |m| matches!(m, ServerMsg::GuildSnapshot(_))).await;

    gw.state
        .world
        .set_map_owner(
            Some(&gw.state.db),
            "M06",
            Some(guild_a),
            Some("青龙盟".into()),
            1,
        )
        .unwrap();

    // 3. Both enter M01 天京仙城 (Safe Zone) -> verify Safe banner, click-to-pathfind & WASD movement, AOI visibility
    ws_a.send_msg(&client_a.request_enter_map("M01").unwrap()).await.unwrap();
    drain_until(&mut ws_a, &mut client_a, |m| matches!(m, ServerMsg::MapEntered { .. })).await;
    ws_b.send_msg(&client_b.request_enter_map("M01").unwrap()).await.unwrap();
    drain_until(&mut ws_b, &mut client_b, |m| matches!(m, ServerMsg::MapEntered { .. })).await;
    // Drain A's AoiSync for B entering M01
    drain_until(&mut ws_a, &mut client_a, |m| {
        matches!(m, ServerMsg::AoiSync { entered, .. } if entered.iter().any(|e| e.char_id == char_b))
    })
    .await;

    let banner_m01 = client_a.zone_banner();
    assert!(!banner_m01.is_pvp);
    assert!(banner_m01.banner_text.contains("安全区"));
    assert!(banner_m01.banner_text.contains("天京仙城"));
    assert_eq!(banner_m01.badge_atlas_key, "ui:badge_safe_zone.png");
    assert!(client_a.aoi_entities.contains_key(&char_b));
    assert!(client_b.aoi_entities.contains_key(&char_a));

    // Safe Zone PVP button must be disabled with SafeZoneNoPvp
    let safe_menu = client_a.click_player(char_b).expect("click B in M01");
    assert!(matches!(
        safe_menu.pvp_button,
        PvpButtonState::Disabled {
            reason: PvpBlockReason::SafeZoneNoPvp,
            ..
        }
    ));

    // Click-to-pathfind + WASD step in M01 -> verify live AOI movement sync on peer client!
    let move_cmd = client_a
        .click_tile_to_move(11, 13)
        .or_else(|| client_a.step_wasd(WasdDirection::Right))
        .expect("valid walkable move in M01");
    let expected_pos = match move_cmd {
        ClientMsg::MoveTo { x, y } => (x, y),
        _ => unreachable!(),
    };
    ws_a.send_msg(&move_cmd).await.unwrap();
    drain_until(&mut ws_b, &mut client_b, |m| {
        matches!(m, ServerMsg::AoiSync { moved, .. } if moved.iter().any(|&(id, x, y)| id == char_a && (x, y) == expected_pos))
    })
    .await;
    let seen_a_on_b = &client_b.aoi_entities[&char_a];
    assert_eq!((seen_a_on_b.pos_x, seen_a_on_b.pos_y), expected_pos);

    // 4. Both switch map into conquered PVP zone M06 苍莽剑冢 -> verify Conqueror Banner, BGM, Lord Crown Badge & 2.5D GPU Render!
    ws_a.send_msg(&client_a.request_enter_map("M06").unwrap()).await.unwrap();
    drain_until(&mut ws_a, &mut client_a, |m| matches!(m, ServerMsg::MapEntered { .. })).await;
    ws_b.send_msg(&client_b.request_enter_map("M06").unwrap()).await.unwrap();
    drain_until(&mut ws_b, &mut client_b, |m| matches!(m, ServerMsg::MapEntered { .. })).await;
    drain_until(&mut ws_a, &mut client_a, |m| {
        matches!(m, ServerMsg::AoiSync { entered, .. } if entered.iter().any(|e| e.char_id == char_b))
    })
    .await;

    let banner_a_m06 = client_a.zone_banner();
    assert!(banner_a_m06.is_pvp);
    assert!(banner_a_m06.self_is_owner);
    assert!(banner_a_m06.banner_text.contains("开放 PVP"));
    assert!(banner_a_m06.banner_text.contains("占领帮派：青龙盟"));
    assert_eq!(banner_a_m06.badge_atlas_key, "ui:badge_guild_lord.png");
    assert_eq!(client_a.active_bgm_id.as_deref(), Some("bgm_jianzhong_leize"));

    let banner_b_m06 = client_b.zone_banner();
    assert!(banner_b_m06.is_pvp);
    assert!(!banner_b_m06.self_is_owner);
    assert_eq!(banner_b_m06.badge_atlas_key, "ui:badge_pvp_zone.png");

    // Verify overhead guild & conqueror lord badge on Client B's view of Client A!
    let tags_on_b = client_b.overhead_tags();
    let lord_tag = tags_on_b
        .iter()
        .find(|t| t.char_id == char_a)
        .expect("Client B must see Client A overhead tag");
    assert!(lord_tag.is_map_owner_lord);
    assert_eq!(lord_tag.guild_badge.as_deref(), Some("👑 [青龙盟·领主]"));

    // 5. ONE-WAY PVP PRIVILEGE: Client B (non-owner) clicks Client A (map owner) -> UI greyed out + Server blocks with EXACT same error!
    let menu_b_on_a = client_b.click_player(char_a).expect("B clicks A in M06");
    match &menu_b_on_a.pvp_button {
        PvpButtonState::Disabled { reason, tooltip, .. } => {
            assert_eq!(*reason, PvpBlockReason::TargetIsMapOwnerProtected);
            assert!(tooltip.contains("对方为本地图所属帮派，不可主动发起 PVP"));
        }
        other => panic!("Expected TargetIsMapOwnerProtected disabled button, got {other:?}"),
    }
    let ui_err = client_b.try_initiate_pvp(char_a).unwrap_err();
    assert_eq!(ui_err.0, PvpBlockReason::TargetIsMapOwnerProtected);

    // Send raw packet anyway to verify 100% UI-to-Server parity!
    ws_b.send_msg(&ClientMsg::InitiatePvp {
        target_char_id: char_a,
    })
    .await
    .unwrap();
    drain_until(&mut ws_b, &mut client_b, |m| matches!(m, ServerMsg::Error { .. })).await;
    assert_eq!(
        client_b.last_error.as_ref().map(|(c, _)| *c),
        Some(GameErrorCode::TargetIsMapOwnerProtected)
    );
    assert_eq!(
        ui_err.0.to_error_code(),
        client_b.last_error.as_ref().unwrap().0
    );

    // Render live egui HUD + 2.5D GPU scene on M06 with both players & guild banner!
    let egui_ctx = egui::Context::default();
    let mut out = Vec::new();
    assert!(render_world_egui_frame(&egui_ctx, &mut client_b, &mut out) > 0);
    let mut renderer = WgpuRenderer::new_headless().expect("wgpu");
    let mut mesh_cache = ProceduralMeshCache::new();
    let (cam, draws) = client_b.build_25d_scene_draws(0.2);
    assert!(draws.len() >= 4); // props + self + AOI lord hero
    let frame = renderer
        .render_scene_offscreen(
            &client_b.catalog,
            &mut mesh_cache,
            320,
            200,
            &cam,
            0.2,
            [0.06, 0.08, 0.14, 1.0],
            &draws,
        )
        .expect("render M06 PVP world scene on GPU");
    assert!(frame.non_bg_pixels > 4000);

    // 6. ONE-WAY PVP PRIVILEGE: Client A (map owner) clicks Client B -> Highlighted Conqueror Button -> Starts REAL Battle!
    let menu_a_on_b = client_a.click_player(char_b).expect("A clicks B in M06");
    assert!(menu_a_on_b.pvp_button.is_highlighted_conqueror());
    let pvp_cmd = client_a
        .try_initiate_pvp(char_b)
        .expect("Conqueror guild owner MUST be allowed to initiate PVP");
    ws_a.send_msg(&pvp_cmd).await.unwrap();

    drain_until(&mut ws_a, &mut client_a, |m| matches!(m, ServerMsg::BattleStart(_))).await;
    drain_until(&mut ws_b, &mut client_b, |m| matches!(m, ServerMsg::BattleStart(_))).await;
    assert_eq!(client_a.screen, ClientScreen::InBattle);
    assert_eq!(client_b.screen, ClientScreen::InBattle);
    assert_eq!(client_a.active_bgm_id.as_deref(), Some("bgm_guild_war_battle"));

    gw.shutdown();
}
