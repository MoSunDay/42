//! Verification suite for Pet Realm (`L01` 万灵栖境) World Map entry card,
//! in-map Guofeng top status HUD, and pulsing Tiangan-grade minimap beacons.

use std::path::Path;

use game_client::egui_host::EguiHostState;
use game_client::ui::ui_pet_realm_hud::{
    apply_pet_realm_server_msg, format_countdown_mm_ss, grade_zh_tag, lure_incense_bag_count,
    paint_pet_realm_minimap_beacons, pet_realm_hourly_badge, primary_active_spawn,
    PetRealmHudState,
};
use game_client::ui::ui_skin::UiSkinCache;
use game_client::ui::ui_world_hud::{
    show_world_rust_hud_with_catalog, WorldHudAction, WorldHudContext, WorldHudUiState,
};
use game_client::AssetCatalog;
use game_data::{ClassId, GameData, Grade};
use shared_proto::{
    CharSnapshot, ClientMsg, CombatStats, InventoryView, ItemContainer, ItemStackEntry,
    PetRealmSpawnState, PetRealmSpawnView, ServerMsg,
};

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
}

fn sample_char_snapshot(map_id: &str, lure_bag_qty: u32) -> CharSnapshot {
    let mut stacks = Vec::new();
    if lure_bag_qty > 0 {
        stacks.push(ItemStackEntry {
            item_def_id: "item_pet_lure_incense".to_string(),
            count: lure_bag_qty,
            bound: false,
            container: ItemContainer::Bag,
        });
    }
    // Warehouse stack must NOT be counted as immediately usable bag incense.
    stacks.push(ItemStackEntry {
        item_def_id: "item_pet_lure_incense".to_string(),
        count: 9,
        bound: true,
        container: ItemContainer::Warehouse,
    });
    CharSnapshot {
        char_id: 2026,
        name: "御灵散仙".to_string(),
        class_id: ClassId::Jishi,
        sect_chosen: true,
        appearance: Default::default(),
        hero_asset_id: "hero_jianxiake".to_string(),
        unlocked_skills: vec![],
        skill_points_total: 6,
        talents: vec![],
        stats: CombatStats {
            hp: 4600,
            mp: 2100,
            patk: 710,
            pdef: 780,
            matk: 880,
            mdef: 810,
            spd: 520,
            ..CombatStats::default()
        },
        map_id: map_id.to_string(),
        pos_x: 28,
        pos_y: 36,
        silver: 88_000,
        guild_id: Some(9),
        guild_name: Some("万灵仙宗".to_string()),
        equipment: vec![],
        artifacts: vec![],
        pets: vec![],
        gems: vec![],
        medicines: vec![],
        spirit_anchor_jades: 3,
        burn_renewal_elixirs: 2,
        crafting_materials: vec![],
        pet_upgrade_pills: 5,
        pet_skill_books: vec![],
        inventory: InventoryView {
            stacks,
            ..InventoryView::default()
        },
        daily_quotas: vec![],
        forge_sacrifice: Default::default(),
    }
}

fn sample_spawn(
    spawn_id: u64,
    pet_name: &str,
    grade: Grade,
    pos_x: u16,
    pos_y: u16,
    state: PetRealmSpawnState,
) -> PetRealmSpawnView {
    PetRealmSpawnView {
        spawn_id,
        wave_hour_epoch: 472_222,
        archetype_id: "pet_fenghuang".to_string(),
        pet_name: pet_name.to_string(),
        asset_id: "pet_fenghuang".to_string(),
        grade,
        rating_score: 188,
        pos_x,
        pos_y,
        state,
        engaged_by_name: (state == PetRealmSpawnState::Engaged).then(|| "玄雷道君".to_string()),
        expires_at_ms: 1_800_000_000_000,
    }
}

#[test]
fn pet_realm_hud_state_reducer_countdown_and_badges() {
    let mut state = PetRealmHudState::default();
    let now = 1_700_000_000_000_u64;
    apply_pet_realm_server_msg(&mut state, &ServerMsg::Pong { server_time_ms: now });
    assert_eq!(state.now_ms, now);

    // 1. Countdown mode when no active hourly spawn exists.
    apply_pet_realm_server_msg(
        &mut state,
        &ServerMsg::PetRealmStatus {
            map_id: "L01".to_string(),
            active_spawns: vec![],
            next_hourly_spawn_ms: now + 725_000, // 12m05s
            lure_expires_at_ms: Some(now + 1_200_000),
            hidden_step_aura_pct: 140, // clamped to 100
        },
    );
    assert_eq!(state.hidden_step_aura_pct, 100);
    assert_eq!(format_countdown_mm_ss(now + 725_000, now), "12:05");
    assert_eq!(format_countdown_mm_ss(now, now), "00:00");
    let (badge_cd, _) = pet_realm_hourly_badge(&state);
    assert!(badge_cd.contains("12:05"), "unexpected countdown badge: {badge_cd}");

    // 2. Active spawn transitions: Engaged + Available priority -> Captured removal.
    let engaged = sample_spawn(11, "赤霄瑞凤", Grade::Yi, 28, 19, PetRealmSpawnState::Engaged);
    let avail = sample_spawn(12, "太古灵麒", Grade::Jia, 15, 22, PetRealmSpawnState::Available);
    apply_pet_realm_server_msg(
        &mut state,
        &ServerMsg::PetRealmSpawnUpdate {
            map_id: "L01".to_string(),
            spawn: Some(engaged),
            notice: "整点乙品明雷现身".to_string(),
        },
    );
    assert_eq!(primary_active_spawn(&state).map(|s| s.spawn_id), Some(11));
    let (b_eng, _) = pet_realm_hourly_badge(&state);
    assert!(b_eng.contains("护灵激战中") && b_eng.contains("乙品"));

    apply_pet_realm_server_msg(
        &mut state,
        &ServerMsg::PetRealmSpawnUpdate {
            map_id: "L01".to_string(),
            spawn: Some(avail),
            notice: "整点甲品明雷降临万灵古坛".to_string(),
        },
    );
    // Available must take precedence over Engaged.
    assert_eq!(primary_active_spawn(&state).map(|s| s.spawn_id), Some(12));
    let (b_avail, _) = pet_realm_hourly_badge(&state);
    assert!(b_avail.contains("明雷已现身") && b_avail.contains("甲品"));
    assert_eq!(grade_zh_tag(Grade::Bing), "丙品");

    // Captured spawn must be removed from active_spawns immediately.
    let captured = sample_spawn(12, "太古灵麒", Grade::Jia, 15, 22, PetRealmSpawnState::Captured);
    apply_pet_realm_server_msg(
        &mut state,
        &ServerMsg::PetRealmSpawnUpdate {
            map_id: "L01".to_string(),
            spawn: Some(captured),
            notice: "已被道友收服".to_string(),
        },
    );
    assert_eq!(primary_active_spawn(&state).map(|s| s.spawn_id), Some(11));

    // Bag-only lure count ignores Warehouse stacks.
    let snap = sample_char_snapshot("L01", 4);
    assert_eq!(lure_incense_bag_count(&snap, "item_pet_lure_incense"), 4);
}

#[test]
fn world_map_modal_pet_realm_card_and_l01_hud_minimap_beacons_render_in_egui() {
    let root = repo_root();
    let font_bytes = std::fs::read(root.join("web-client/fonts/xianmeng_cjk.otf"))
        .expect("CJK subset font");
    let mut host = EguiHostState::new();
    host.install_cjk_font(font_bytes).expect("install CJK font");

    let data = GameData::load_embedded().expect("embedded GameData");
    assert_eq!(
        data.find_any_map_grid_id("L01"),
        Some("map_wanling_sanctuary"),
        "L01 expansion map must resolve to map_wanling_sanctuary"
    );

    let mut catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let m01_map = data
        .map("M01")
        .and_then(|s| catalog.load_map(&s.map_grid_id).ok())
        .expect("M01 map");
    let l01_json = std::fs::read_to_string(root.join("assets/maps_ext/map_wanling_sanctuary.json"))
        .expect("read L01 map_wanling_sanctuary.json");
    let l01_map = catalog
        .register_streamed_map("map_wanling_sanctuary", &l01_json)
        .expect("register L01 streamed map");
    assert_eq!((l01_map.width, l01_map.height), (56, 42));

    let mut skin = UiSkinCache::new();
    let mut hud_ui = WorldHudUiState {
        world_map_open: true,
        ..Default::default()
    };
    let snap_m01 = sample_char_snapshot("M01", 3);
    let mut outbound: Vec<ClientMsg> = Vec::new();
    let mut actions: Vec<WorldHudAction> = Vec::new();

    // Frame 1 on M01 with World Map Modal open -> auto-sends QueryPetRealmStatus { map_id: "L01" } once.
    let wctx_m01 = WorldHudContext {
        char_snap: &snap_m01,
        game_data: &data,
        active_map_id: "M01",
        active_map: Some(&m01_map),
        player_tile: (11.0, 9.0),
        walk_dest_tile: None,
        peer_tiles: &[],
        party_member_count: 1,
        has_party_invite: false,
    };
    let mut out1 = host.run_frame(1440, 900, 1.0, |ui, _, _| {
        show_world_rust_hud_with_catalog(
            ui.ctx(),
            &mut hud_ui,
            &wctx_m01,
            Some(&catalog),
            &mut skin,
            &mut outbound,
            &mut actions,
        );
    });
    assert!(!out1.shapes.is_empty());
    out1.textures_delta.clear();
    assert_eq!(
        outbound
            .iter()
            .filter(|m| matches!(m, ClientMsg::QueryPetRealmStatus { map_id } if map_id == "L01"))
            .count(),
        1,
        "opening World Map Modal must emit exactly one QueryPetRealmStatus for L01"
    );

    // Frame 2 with modal still open -> must NOT spam QueryPetRealmStatus again.
    outbound.clear();
    let mut out2 = host.run_frame(1440, 900, 1.1, |ui, _, _| {
        show_world_rust_hud_with_catalog(
            ui.ctx(),
            &mut hud_ui,
            &wctx_m01,
            Some(&catalog),
            &mut skin,
            &mut outbound,
            &mut actions,
        );
    });
    out2.textures_delta.clear();
    assert!(outbound.is_empty(), "modal must not re-query on subsequent frames");

    // Closing modal resets modal_status_queried so next open refreshes live status.
    hud_ui.world_map_open = false;
    let mut out3 = host.run_frame(1440, 900, 1.2, |ui, _, _| {
        show_world_rust_hud_with_catalog(
            ui.ctx(),
            &mut hud_ui,
            &wctx_m01,
            Some(&catalog),
            &mut skin,
            &mut outbound,
            &mut actions,
        );
    });
    out3.textures_delta.clear();
    assert!(!hud_ui.pet_realm.modal_status_queried);

    // Frame 4 inside L01 without active spawns vs Frame 5 with active Jia + Yi spawns:
    // verifies top-center L01 HUD strip AND pulsing minimap beacons emit additional geometry.
    let snap_l01 = sample_char_snapshot("L01", 3);
    let wctx_l01 = WorldHudContext {
        char_snap: &snap_l01,
        game_data: &data,
        active_map_id: "L01",
        active_map: Some(&l01_map),
        player_tile: (28.0, 36.0),
        walk_dest_tile: Some((28, 33)),
        peer_tiles: &[(30.0, 35.0)],
        party_member_count: 3,
        has_party_invite: false,
    };
    hud_ui.pet_realm.now_ms = 1_700_000_000_000;
    hud_ui.pet_realm.hidden_step_aura_pct = 65;
    hud_ui.pet_realm.next_hourly_spawn_ms = 1_700_000_900_000;
    hud_ui.pet_realm.lure_expires_at_ms = Some(1_700_001_200_000);

    let mut out_l01_idle = host.run_frame(1440, 900, 2.0, |ui, _, _| {
        show_world_rust_hud_with_catalog(
            ui.ctx(),
            &mut hud_ui,
            &wctx_l01,
            Some(&catalog),
            &mut skin,
            &mut outbound,
            &mut actions,
        );
    });
    let idle_shapes = out_l01_idle.shapes.len();
    out_l01_idle.textures_delta.clear();
    assert!(idle_shapes > 0, "L01 top HUD and minimap must emit shapes");

    hud_ui.pet_realm.active_spawns = vec![
        sample_spawn(21, "太古灵麒", Grade::Jia, 28, 19, PetRealmSpawnState::Available),
        sample_spawn(22, "赤霄瑞凤", Grade::Yi, 14, 24, PetRealmSpawnState::Engaged),
    ];
    let mut out_l01_active = host.run_frame(1440, 900, 2.5, |ui, _, _| {
        show_world_rust_hud_with_catalog(
            ui.ctx(),
            &mut hud_ui,
            &wctx_l01,
            Some(&catalog),
            &mut skin,
            &mut outbound,
            &mut actions,
        );
    });
    let active_shapes = out_l01_active.shapes.len();
    out_l01_active.textures_delta.clear();
    assert!(
        active_shapes > idle_shapes,
        "active hourly spawns must add pulsing minimap beacon + CTA button shapes ({active_shapes} <= {idle_shapes})"
    );

    // Direct standalone verification of paint_pet_realm_minimap_beacons across two pulse phases.
    let ctx = egui::Context::default();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(240.0, 140.0))),
        ..Default::default()
    };
    let mut beacon_out = ctx.run_ui(input, |ui| {
        let rect = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(196.0, 106.0));
        paint_pet_realm_minimap_beacons(
            ui.painter(),
            rect,
            l01_map.width as f32,
            l01_map.height as f32,
            &hud_ui.pet_realm,
            1.75,
        );
    });
    beacon_out.textures_delta.clear();
    assert!(
        !beacon_out.shapes.is_empty(),
        "minimap beacons must paint pulsing rings for Available/Engaged spawns"
    );
}
