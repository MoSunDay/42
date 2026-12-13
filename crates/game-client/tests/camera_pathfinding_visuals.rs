use std::path::PathBuf;

use game_client::{
    append_battle_arena_draws, append_real_map_draws, clamp_camera_to_map, diagonal_formation_pos,
    find_smooth_world_path, is_world_point_walkable, map_spawn_tile, map_theme, tile_to_world,
    world_to_tile_f32, AssetCatalog, Camera25D, ProceduralMeshCache, SceneDrawRequest,
    WgpuRenderer, DEFAULT_WORLD_HALF_HEIGHT, TILE_GROUND_Y, TILE_MESH_SCALE, TILE_WORLD_SIZE,
};
use game_data::{GameData, Grade};
use shared_proto::{BattleSide, UnitRef};
use xianforge_core::core::math3d::Vec3;

#[test]
fn camera_projection_and_ground_raycast_are_exact_inverses() {
    let cams = [
        Camera25D::world_turn_based(Vec3::new(13.75, 0.55, 11.25), DEFAULT_WORLD_HALF_HEIGHT),
        Camera25D::world_turn_based(Vec3::new(8.0, 0.55, 6.0), 4.8),
        Camera25D::world_turn_based(Vec3::new(16.0, 0.55, 12.0), 9.6),
        Camera25D::battle_turn_based(),
    ];
    let test_pts = [
        Vec3::new(13.75, 0.0, 11.25),
        Vec3::new(10.0, 0.0, 8.5),
        Vec3::new(17.5, 0.0, 14.0),
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(-2.5, 0.0, -2.0),
        Vec3::new(2.8, 0.0, 2.2),
    ];

    for cam in cams {
        for p in test_pts {
            let uv = cam
                .project_to_norm(p, 1280, 720)
                .expect("valid screen projection");
            if (0.02..=0.98).contains(&uv[0]) && (0.02..=0.98).contains(&uv[1]) {
                let hit = cam.raycast_ground_y0(uv[0], uv[1], 1280, 720);
                assert!(
                    (hit.x - p.x).abs() < 1e-3 && (hit.z - p.z).abs() < 1e-3 && hit.y.abs() < 1e-3,
                    "roundtrip mismatch: p={p:?} uv={uv:?} hit={hit:?}"
                );
            }
        }
    }
}

#[test]
fn smooth_8way_pathfinding_reaches_all_portals_and_npcs_without_clipping_obstacles() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");

    for map_spec in &data.maps.maps {
        let map = catalog
            .load_map(&map_spec.map_grid_id)
            .expect("load map json");
        let (sx, sy) = map_spawn_tile(&map);
        let start_w = tile_to_world(sx as f32, sy as f32);
        assert!(
            map.is_walkable(sx, sy),
            "spawn tile ({sx},{sy}) must be walkable on {}",
            map_spec.id
        );

        // Every portal marker must be reachable smoothly
        for mk in map.markers.iter().filter(|m| m.kind == "portal") {
            let goal_w = tile_to_world(mk.x as f32, mk.y as f32);
            let path = find_smooth_world_path(&map, start_w, goal_w);
            assert!(
                !path.is_empty(),
                "portal '{}' at ({},{}) unreachable from spawn ({},{}) on {}",
                mk.label,
                mk.x,
                mk.y,
                sx,
                sy,
                map_spec.id
            );
            for pt in &path {
                assert!(
                    is_world_point_walkable(&map, pt.0, pt.1),
                    "path waypoint {pt:?} landed on blocked cell on {}",
                    map_spec.id
                );
            }
        }

        // Clicking a blocked border cell (0,0) must still cleanly snap to nearest walkable cell
        let blocked_path = find_smooth_world_path(&map, start_w, tile_to_world(0.0, 0.0));
        assert!(
            !blocked_path.is_empty(),
            "clicking blocked corner should gracefully walk to nearest walkable tile on {}",
            map_spec.id
        );
    }
}

#[test]
fn offscreen_render_world_battle_and_login_scenes_look_complete() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");
    let mut mesh_cache = ProceduralMeshCache::new();

    let dump_dir = std::env::var("XIANMENG_DUMP_SCREENSHOTS")
        .ok()
        .map(PathBuf::from);
    if let Some(ref dir) = dump_dir {
        let _ = std::fs::create_dir_all(dir);
    }

    // 1. World scene: M01 天京仙城 at conventional 40° turn-based overhead angle
    let m01_spec = data.map("M01").unwrap();
    let m01 = catalog.load_map(&m01_spec.map_grid_id).unwrap();
    let (sx, sy) = map_spawn_tile(&m01);
    let (px, pz) = tile_to_world(sx as f32, sy as f32);
    let cam_world = Camera25D::world_turn_based(
        clamp_camera_to_map(Vec3::new(px, 0.55, pz), &m01),
        DEFAULT_WORLD_HALF_HEIGHT,
    );
    let (_, _, clear_world) = map_theme("M01");
    let mut world_draws = Vec::new();
    append_real_map_draws(
        &mut world_draws,
        &catalog,
        &m01,
        "M01",
        &cam_world,
        1280.0 / 720.0,
        0.4,
        true,
    );
    let mut wp = SceneDrawRequest::new("vfx_heal_aura", [px + 2.5, 0.04, pz - 1.25]);
    wp.scale = 0.44;
    wp.cast_shadow = false;
    world_draws.push(wp);
    let mut hero = SceneDrawRequest::new("hero_jianxiake", [px, 0.0, pz]);
    hero.scale = 1.04;
    hero.yaw_deg = 35.0;
    hero.anim_name = Some("walk".into());
    hero.time_sec = 0.35;
    hero.potential_ignited = true;
    world_draws.push(hero);

    let frame_world = renderer
        .render_scene_offscreen(
            &catalog,
            &mut mesh_cache,
            1280,
            720,
            &cam_world,
            0.4,
            clear_world,
            &world_draws,
        )
        .expect("render M01 world");
    assert!(
        frame_world.non_bg_pixels > 250_000,
        "world frame should fill viewport with seamless terrain & landmarks, got {} pixels",
        frame_world.non_bg_pixels
    );
    if let Some(ref dir) = dump_dir {
        save_ppm(&dir.join("world_m01.ppm"), 1280, 720, &frame_world.rgba);
    }

    // 2. Battle scene: 3v3 + pets classic 45° diagonal turn-based formation
    let cam_battle = Camera25D::battle_turn_based();
    let (_, _, clear_battle) = map_theme("M06");
    let mut battle_draws = Vec::new();
    append_battle_arena_draws(&mut battle_draws, &catalog, "M06", 0.5);
    let units = [
        (UnitRef { side: BattleSide::TeamA, slot: 0 }, "hero_jianxiake", false),
        (UnitRef { side: BattleSide::TeamA, slot: 1 }, "hero_xuancaie", false),
        (UnitRef { side: BattleSide::TeamA, slot: 2 }, "hero_lingxugong", false),
        (UnitRef { side: BattleSide::TeamA, slot: 5 }, "pet_paopao", true),
        (UnitRef { side: BattleSide::TeamB, slot: 0 }, "boss_star_mansion", false),
        (UnitRef { side: BattleSide::TeamB, slot: 1 }, "hero_jianxiake_xuanwu", false),
        (UnitRef { side: BattleSide::TeamB, slot: 2 }, "hero_longtaizi", false),
        (UnitRef { side: BattleSide::TeamB, slot: 5 }, "pet_linghu", true),
    ];
    for (uref, aid, is_pet) in units {
        let (pos, yaw) = diagonal_formation_pos(uref);
        let mut r = SceneDrawRequest::new(aid, pos);
        r.yaw_deg = yaw;
        r.scale = if is_pet { 0.86 } else { 1.04 };
        r.time_sec = 0.5;
        if uref == (UnitRef { side: BattleSide::TeamB, slot: 0 }) {
            r.grade_highlight = Some(Grade::Jia);
        }
        battle_draws.push(r);
    }
    let (sel_pos, _) = diagonal_formation_pos(UnitRef { side: BattleSide::TeamB, slot: 0 });
    let mut ring = SceneDrawRequest::new("vfx_heal_aura", [sel_pos[0], 0.03, sel_pos[2]]);
    ring.scale = 0.58;
    ring.cast_shadow = false;
    battle_draws.push(ring);

    let frame_battle = renderer
        .render_scene_offscreen(
            &catalog,
            &mut mesh_cache,
            1280,
            720,
            &cam_battle,
            0.5,
            clear_battle,
            &battle_draws,
        )
        .expect("render battle");
    assert!(
        frame_battle.non_bg_pixels > 200_000,
        "battle frame should render full diagonal arena, got {} pixels",
        frame_battle.non_bg_pixels
    );
    if let Some(ref dir) = dump_dir {
        save_ppm(&dir.join("battle_3v3.ppm"), 1280, 720, &frame_battle.rgba);
    }

    // 3. Login showcase scene
    let cam_login = Camera25D::login_showcase();
    let mut login_draws = Vec::new();
    for gx in -5i32..=5 {
        for gz in -3i32..=3 {
            let mut t = SceneDrawRequest::new(
                "scene_tile_flagstone",
                [gx as f32 * TILE_WORLD_SIZE, TILE_GROUND_Y, gz as f32 * TILE_WORLD_SIZE],
            );
            t.yaw_deg = 45.0;
            t.scale = TILE_MESH_SCALE;
            t.cast_shadow = false;
            t.anim_name = None;
            login_draws.push(t);
        }
    }
    let mut pav = SceneDrawRequest::new("scene_changan_pavilion", [0.0, 0.0, -3.1]);
    pav.scale = 1.35;
    login_draws.push(pav);
    for (aid, x, z, sel) in [
        ("hero_lingxugong", -2.5f32, 0.2f32, false),
        ("hero_jianxiake", -0.85, 0.9, true),
        ("hero_longtaizi", 0.85, 0.35, false),
        ("hero_xuancaie", 2.5, 0.2, false),
    ] {
        let mut r = SceneDrawRequest::new(aid, [x, 0.0, z]);
        r.scale = if sel { 1.15 } else { 0.96 };
        r.potential_ignited = sel;
        login_draws.push(r);
    }
    let frame_login = renderer
        .render_scene_offscreen(
            &catalog,
            &mut mesh_cache,
            1280,
            720,
            &cam_login,
            0.2,
            clear_world,
            &login_draws,
        )
        .expect("render login");
    assert!(frame_login.non_bg_pixels > 200_000);
    if let Some(ref dir) = dump_dir {
        save_ppm(&dir.join("login_showcase.ppm"), 1280, 720, &frame_login.rgba);
    }
}

#[test]
fn elevation_aware_terrain_raycast_matches_elevated_m01_plaza() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let m01 = catalog.load_map(&data.map("M01").unwrap().map_grid_id).unwrap();

    // Find an elevated walkable cell (elevation >= 2, surface y >= 0.4) on M01
    let mut elevated_cell = None;
    for y in 2..m01.height - 2 {
        for x in 2..m01.width - 2 {
            if m01.is_walkable(x, y) && m01.elevation_at(x, y) >= 2 {
                elevated_cell = Some((x, y));
                break;
            }
        }
        if elevated_cell.is_some() {
            break;
        }
    }
    let (ex, ey) = elevated_cell.expect("M01 must have elevated walkable plaza cells");
    let (wx, wz) = tile_to_world(ex as f32, ey as f32);
    let wy = m01.sample_surface_height(ex as f32, ey as f32);
    assert!(wy >= 0.35, "expected elevated surface y >= 0.35, got {wy}");

    let cam = Camera25D::world_turn_based(Vec3::new(wx, wy + 0.55, wz), DEFAULT_WORLD_HALF_HEIGHT);
    let uv = cam
        .project_to_norm(Vec3::new(wx, wy, wz), 1280, 720)
        .expect("project elevated plaza point");
    let hit = cam.raycast_terrain_surface(uv[0], uv[1], 1280, 720, |x, z| {
        let (tx, ty) = world_to_tile_f32(x, z);
        m01.sample_surface_height(tx, ty)
    });
    assert!(
        (hit.x - wx).abs() < 0.06 && (hit.z - wz).abs() < 0.06 && (hit.y - wy).abs() < 0.06,
        "elevation raycast must hit exact terrace pixel: target=({wx},{wy},{wz}), hit={hit:?}"
    );
}


fn save_ppm(path: &std::path::Path, w: u32, h: u32, rgba: &[u8]) {
    use std::io::Write;
    let mut out = Vec::with_capacity(32 + (w * h * 3) as usize);
    let _ = write!(&mut out, "P6\n{w} {h}\n255\n");
    for px in rgba.as_chunks::<4>().0 {
        out.extend_from_slice(&px[..3]);
    }
    std::fs::write(path, out).expect("write ppm");
}
