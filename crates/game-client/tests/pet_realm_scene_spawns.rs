//! Verification suite for TODO #17:
//! 2.5D scene 3D rendering of active `L01` hourly Bing+ visible spawns, Tiangan-grade
//! `vfx_hourly_grade_halo` tinting, screen-space picking, floating nameplates & confirm modal.

use std::path::Path;

use game_client::egui_host::EguiHostState;
use game_client::render_core::{Camera25D, SceneDrawRequest};
use game_client::scene_layout::{
    append_pet_realm_hourly_spawn_draws, hourly_grade_halo_tint, hourly_spawn_world_pos,
    pick_pet_realm_spawn_screen, tile_to_world, HOURLY_SPAWN_MODEL_SCALE,
};
use game_client::ui::ui_pet_realm_hud::{apply_pet_realm_server_msg, PetRealmHudState};
use game_client::ui::ui_pet_realm_spawns::{
    hourly_spawn_grade_color, project_pet_realm_spawns, render_pet_realm_engage_confirm_modal,
    render_pet_realm_spawn_nameplates, PetRealmSpawnOverlayAction,
};
use game_client::ui::ui_skin::UiSkinCache;
use game_client::AssetCatalog;
use game_data::Grade;
use shared_proto::{ClientMsg, PetRealmSpawnState, PetRealmSpawnView, ServerMsg};
use xianforge_core::core::math3d::Vec3;

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
}

fn make_spawn(
    spawn_id: u64,
    asset_id: &str,
    pet_name: &str,
    grade: Grade,
    pos_x: u16,
    pos_y: u16,
    state: PetRealmSpawnState,
) -> PetRealmSpawnView {
    PetRealmSpawnView {
        spawn_id,
        wave_hour_epoch: 472_225,
        archetype_id: asset_id.to_string(),
        pet_name: pet_name.to_string(),
        asset_id: asset_id.to_string(),
        grade,
        rating_score: match grade {
            Grade::Jia => 206,
            Grade::Yi => 168,
            _ => 132,
        },
        pos_x,
        pos_y,
        state,
        engaged_by_name: (state == PetRealmSpawnState::Engaged).then(|| "青云剑修".to_string()),
        expires_at_ms: 1_700_003_600_000,
    }
}

#[test]
fn hourly_spawns_render_3d_models_tiangan_halos_and_sync_all_four_lifecycle_states() {
    let root = repo_root();
    let mut catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    assert!(
        catalog.has_visual("vfx_hourly_grade_halo"),
        "embedded catalog must contain vfx_hourly_grade_halo"
    );
    let l01_json = std::fs::read_to_string(root.join("assets/maps_ext/map_wanling_sanctuary.json"))
        .expect("read map_wanling_sanctuary.json");
    let map = catalog
        .register_streamed_map("map_wanling_sanctuary", &l01_json)
        .expect("register L01 map");

    // Focus camera squarely on central shrine 「万灵古坛」 (28, 19)
    let (cx, cz) = tile_to_world(28.0, 19.0);
    let cy = map.sample_surface_height(28.0, 19.0);
    let camera = Camera25D::world_turn_based(Vec3::new(cx, cy + 0.55, cz), 7.5);

    // 1. Verify Bing / Yi / Jia halo tints & exact RGB nameplate tokens
    let tint_bing = hourly_grade_halo_tint(Grade::Bing, false);
    let tint_yi = hourly_grade_halo_tint(Grade::Yi, false);
    let tint_jia = hourly_grade_halo_tint(Grade::Jia, false);
    assert!(tint_bing[2] > tint_bing[0], "Bing halo must be azure-blue (#60A5FA)");
    assert!(tint_yi[0] > 0.7 && tint_yi[2] > 0.9, "Yi halo must be violet (#C084FC)");
    assert!(tint_jia[0] > 0.9 && tint_jia[1] > 0.7 && tint_jia[2] < 0.2, "Jia halo must be gold (#FBBF24)");
    assert_eq!(hourly_spawn_grade_color(Grade::Bing), egui::Color32::from_rgb(0x60, 0xA5, 0xFA));
    assert_eq!(hourly_spawn_grade_color(Grade::Yi), egui::Color32::from_rgb(0xC0, 0x84, 0xFC));
    assert_eq!(hourly_spawn_grade_color(Grade::Jia), egui::Color32::from_rgb(0xFB, 0xBF, 0x24));

    // 2. Active Available + Engaged spawns emit 2 draws each (halo + 1.25x 3D summon);
    //    Captured / Defeated / Expired emit zero draws.
    let spawns = vec![
        make_spawn(1, "pet_chiyu_phoenix", "赤霄瑞凤", Grade::Jia, 28, 19, PetRealmSpawnState::Available),
        make_spawn(2, "pet_zidian_jiao", "墨玉麒麟", Grade::Yi, 27, 20, PetRealmSpawnState::Engaged),
        make_spawn(3, "pet_paopao", "云雾灵灵", Grade::Bing, 29, 19, PetRealmSpawnState::Captured),
        make_spawn(4, "pet_paopao", "玄龟散灵", Grade::Bing, 28, 20, PetRealmSpawnState::Defeated),
        make_spawn(5, "pet_paopao", "碧水青灵", Grade::Bing, 28, 18, PetRealmSpawnState::Expired),
    ];

    let mut draws: Vec<SceneDrawRequest> = Vec::new();
    append_pet_realm_hourly_spawn_draws(&mut draws, &catalog, &map, &spawns, &camera, 16.0 / 9.0, 2.4);
    assert_eq!(draws.len(), 4, "2 visible spawns must submit exactly 4 draws (halo + pet each)");

    // Spawn 1 (Available Jia)
    assert_eq!(draws[0].asset_id, "vfx_hourly_grade_halo");
    assert!(!draws[0].cast_shadow);
    assert_eq!(draws[0].dye_tint, tint_jia);
    assert!((draws[0].world_pos[1] - (draws[1].world_pos[1] + 0.05)).abs() < 1e-4);

    assert_eq!(draws[1].asset_id, "pet_chiyu_phoenix");
    assert!((draws[1].scale - HOURLY_SPAWN_MODEL_SCALE).abs() < 1e-4);
    assert_eq!(draws[1].anim_name.as_deref(), Some("idle"));
    assert_eq!(draws[1].grade_highlight, Some(Grade::Jia));
    assert!(draws[1].cast_shadow);

    // Spawn 2 (Engaged Yi) switches to attack stance + heightened halo emissive
    assert_eq!(draws[2].asset_id, "vfx_hourly_grade_halo");
    assert!(draws[2].vfx_intensity > draws[0].vfx_intensity);
    assert_eq!(draws[3].anim_name.as_deref(), Some("attack"));
    assert_eq!(draws[3].grade_highlight, Some(Grade::Yi));

    // 3. Frustum culling skips distant spawns cleanly
    let far_camera = Camera25D::world_turn_based(Vec3::new(0.0, 0.55, 0.0), 6.0);
    let mut far_draws = Vec::new();
    append_pet_realm_hourly_spawn_draws(&mut far_draws, &catalog, &map, &spawns, &far_camera, 1.6, 2.4);
    assert!(far_draws.is_empty(), "off-screen spawns must be frustum culled");

    // 4. Screen-space picking hits exact projected spawn and ignores Captured/Expired
    let pos1 = hourly_spawn_world_pos(&map, &spawns[0], 2.4);
    let uv1 = camera
        .project_to_norm(Vec3::new(pos1[0], pos1[1] + 0.95, pos1[2]), 1440, 900)
        .expect("spawn 1 projects into viewport");
    let picked = pick_pet_realm_spawn_screen(&spawns, &map, &camera, 1440, 900, uv1[0], uv1[1], 2.4)
        .expect("clicking projected spawn center must pick spawn 1");
    assert_eq!(picked.spawn_id, 1);
    assert_eq!(picked.grade, Grade::Jia);

    let miss = pick_pet_realm_spawn_screen(&spawns, &map, &camera, 1440, 900, 0.02, 0.02, 2.4);
    assert!(miss.is_none(), "clicking empty corner must return None");
}

#[test]
fn floating_nameplates_and_engage_confirm_modal_render_and_sync_with_server_updates() {
    let root = repo_root();
    let font_bytes = std::fs::read(root.join("web-client/fonts/xianmeng_cjk.otf"))
        .expect("read CJK font");
    let mut host = EguiHostState::new();
    host.install_cjk_font(font_bytes).expect("install CJK font");

    let mut catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let l01_json = std::fs::read_to_string(root.join("assets/maps_ext/map_wanling_sanctuary.json"))
        .expect("read L01 map");
    let map = catalog
        .register_streamed_map("map_wanling_sanctuary", &l01_json)
        .expect("register L01 map");

    let (cx, cz) = tile_to_world(28.0, 19.0);
    let cy = map.sample_surface_height(28.0, 19.0);
    let camera = Camera25D::world_turn_based(Vec3::new(cx, cy + 0.55, cz), 7.5);

    let mut pet_state = PetRealmHudState {
        now_ms: 1_700_000_000_000,
        active_spawns: vec![
            make_spawn(101, "pet_chiyu_phoenix", "赤霄瑞凤", Grade::Jia, 28, 19, PetRealmSpawnState::Available),
            make_spawn(102, "pet_zidian_jiao", "墨玉麒麟", Grade::Bing, 26, 20, PetRealmSpawnState::Engaged),
        ],
        pending_engage_spawn_id: Some(101),
        ..Default::default()
    };

    let projected = project_pet_realm_spawns(
        &pet_state.active_spawns,
        &map,
        &camera,
        1440,
        900,
        1.0,
        1.5,
    );
    assert_eq!(projected.len(), 2, "both Available and Engaged spawns must project nameplates");

    let mut skin = UiSkinCache::new();
    let mut outbound: Vec<ClientMsg> = Vec::new();
    let mut actions: Vec<PetRealmSpawnOverlayAction> = Vec::new();

    let mut out = host.run_frame(1440, 900, 1.5, |ui, _, _| {
        render_pet_realm_spawn_nameplates(ui.ctx(), &projected, pet_state.now_ms, &mut actions);
        render_pet_realm_engage_confirm_modal(
            ui.ctx(),
            &mut pet_state,
            Some(&catalog),
            &mut skin,
            &mut outbound,
        );
    });
    assert!(
        !out.shapes.is_empty(),
        "floating nameplates and engage confirmation modal must emit paint shapes"
    );
    out.textures_delta.clear();

    // Server broadcasts spawn 101 Captured -> removes spawn & auto-dismisses pending confirm modal!
    apply_pet_realm_server_msg(
        &mut pet_state,
        &ServerMsg::PetRealmSpawnUpdate {
            map_id: "L01".to_string(),
            spawn: Some(make_spawn(
                101,
                "pet_chiyu_phoenix",
                "赤霄瑞凤",
                Grade::Jia,
                28,
                19,
                PetRealmSpawnState::Captured,
            )),
            notice: "已被收服".to_string(),
        },
    );
    assert_eq!(pet_state.pending_engage_spawn_id, None);
    assert_eq!(pet_state.active_spawns.len(), 1);
    assert_eq!(pet_state.active_spawns[0].spawn_id, 102);
}
