//! End-to-end 3D/2.5D GPU Visual Quality Gate for all 10 production 《仙盟斩道》 world maps.
//!
//! Renders every map (`M01`–`M10`) through the real headless `wgpu 30` pipeline using
//! continuous 3D terraced terrain, animated water/lava, beveled cliffs, ground decals,
//! atmospheric fog, GPU weather particles, and elevation-grounded 3D landmarks/heroes.

use std::fs;
use std::path::PathBuf;

use game_client::{
    append_real_map_draws, clamp_camera_to_map, map_clear_rgba, map_spawn_tile, tile_to_world,
    AssetCatalog, Camera25D, ProceduralMeshCache, SceneDrawRequest, WgpuRenderer,
};
use game_data::GameData;
use xianforge_core::core::math3d::Vec3;

fn write_ppm(path: &PathBuf, width: u32, height: u32, rgba: &[u8]) {
    let mut out = Vec::with_capacity(32 + (width * height * 3) as usize);
    out.extend_from_slice(format!("P6\n{width} {height}\n255\n").as_bytes());
    for px in rgba.as_chunks::<4>().0 {
        out.push(px[0]);
        out.push(px[1]);
        out.push(px[2]);
    }
    fs::write(path, out).expect("write ppm");
}

#[test]
fn all_ten_production_maps_render_live_3d_terrain_cliffs_water_weather_and_props() {
    let data = GameData::load_embedded().expect("embedded game data");
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu renderer");
    let mut mesh_cache = ProceduralMeshCache::new();

    let dump_dir = std::env::var("XIANMENG_DUMP_MAP_PPM_DIR")
        .ok()
        .map(PathBuf::from);
    if let Some(ref dir) = dump_dir {
        fs::create_dir_all(dir).expect("create dump dir");
    }

    let featured = ["M01", "M02", "M05", "M08", "M09", "M10"];
    let dump_ext_filter = std::env::var("XIANMENG_DUMP_EXT_PREFIX").ok();
    let dump_all_maps = dump_ext_filter.as_deref() == Some("ALL");

    for spec in &data.maps.maps {
        let map = catalog
            .load_map(&spec.map_grid_id)
            .unwrap_or_else(|e| panic!("failed loading map {}: {e}", spec.map_grid_id));
        let (sx, sy) = map_spawn_tile(&map);
        let (wx, wz) = tile_to_world(sx as f32, sy as f32);
        let wy = map.sample_surface_height(sx as f32, sy as f32);

        let is_featured =
            dump_dir.is_some() && (dump_all_maps || featured.contains(&spec.id.as_str()));
        let (width, height) = if is_featured { (960, 540) } else { (320, 200) };

        let zoom = if is_featured { 11.5 } else { 10.0 };
        let target = clamp_camera_to_map(Vec3::new(wx, wy + 0.55, wz), &map);
        let cam = Camera25D::world_turn_based(target, zoom);

        let mut draws: Vec<SceneDrawRequest> = Vec::with_capacity(96);
        append_real_map_draws(
            &mut draws,
            &catalog,
            &map,
            &spec.id,
            &cam,
            width as f32 / height as f32,
            1.25,
            spec.is_pvp,
        );

        // Place an animated hero standing cleanly at the elevated spawn point
        let mut hero = SceneDrawRequest::new("hero_jianxiake", [wx, wy, wz]);
        hero.scale = 1.02;
        hero.yaw_deg = 25.0;
        hero.time_sec = 1.25;
        hero.anim_name = Some("idle".into());
        draws.push(hero);

        let clear = map_clear_rgba(&map);
        let frame = renderer
            .render_scene_offscreen(&catalog, &mut mesh_cache, width, height, &cam, 1.25, clear, &draws)
            .unwrap_or_else(|e| panic!("failed rendering 3D map {} ({}): {e}", spec.id, spec.name));

        let min_coverage = if is_featured { 440_000 } else { 52_000 };
        assert!(
            frame.non_bg_pixels >= min_coverage,
            "Map {} ({}) horizon skirt coverage too low: non_bg_pixels={} < {}",
            spec.id,
            spec.name,
            frame.non_bg_pixels,
            min_coverage
        );
        assert!(
            frame.triangles_submitted >= 2_000,
            "Map {} ({}) submitted too few 3D triangles: {}",
            spec.id,
            spec.name,
            frame.triangles_submitted
        );
        assert!(
            frame.draw_calls >= 3,
            "Map {} ({}) expected terrain + props + hero draw calls, got {}",
            spec.id,
            spec.name,
            frame.draw_calls
        );

        if is_featured {
            if let Some(ref dir) = dump_dir {
                let out_path = dir.join(format!("live3d_{}_{}.ppm", spec.id, spec.map_grid_id));
                write_ppm(&out_path, frame.width, frame.height, &frame.rgba);
            }
        }
    }

    // Also stream and verify every "ready" Tier-2 expansion map from assets/maps_ext/
    let ext_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/maps_ext");
    let mut stream_catalog = catalog.clone();
    for em in &data.maps.expansion_maps {
        if em.status != "ready" {
            continue;
        }
        let map = stream_catalog
            .load_map_or_disk(&em.map_grid_id, &ext_dir)
            .unwrap_or_else(|e| panic!("failed streaming ready expansion map {} ({}): {e}", em.id, em.map_grid_id));
        assert!(
            map.width >= em.min_width as usize && map.height >= em.min_height as usize,
            "Expansion map {} smaller than launch spec: {}x{} < {}x{}",
            em.id,
            map.width,
            map.height,
            em.min_width,
            em.min_height
        );

        // Center showcase camera on the heart of the map so iconic landmarks & multi-elevation terrain shine
        let (cx_t, cy_t) = (map.width as f32 * 0.5, map.height as f32 * 0.52);
        let (wx, wz) = tile_to_world(cx_t, cy_t);
        let wy = map.sample_surface_height(cx_t, cy_t);
        let (sx, sy) = map_spawn_tile(&map);
        let (hx, hz) = tile_to_world(sx as f32, sy as f32);
        let hy = map.sample_surface_height(sx as f32, sy as f32);

        let should_dump = dump_dir.is_some()
            && dump_ext_filter
                .as_deref()
                .map(|p| {
                    p == "ALL"
                        || p.split(',')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .any(|prefix| em.id.starts_with(prefix))
                })
                .unwrap_or(false);
        let (width, height) = if should_dump { (960, 540) } else { (320, 200) };
        let zoom = if should_dump { 12.2 } else { 10.5 };
        let target = clamp_camera_to_map(Vec3::new(wx, wy + 0.55, wz), &map);
        let cam = Camera25D::world_turn_based(target, zoom);

        let mut draws: Vec<SceneDrawRequest> = Vec::with_capacity(96);
        append_real_map_draws(
            &mut draws,
            &stream_catalog,
            &map,
            &em.id,
            &cam,
            width as f32 / height as f32,
            1.25,
            em.is_pvp,
        );
        let mut hero = SceneDrawRequest::new("hero_jianxiake", [hx, hy, hz]);
        hero.scale = 1.02;
        hero.time_sec = 1.25;
        hero.anim_name = Some("idle".into());
        draws.push(hero);

        let clear = map_clear_rgba(&map);
        let frame = renderer
            .render_scene_offscreen(&stream_catalog, &mut mesh_cache, width, height, &cam, 1.25, clear, &draws)
            .unwrap_or_else(|e| panic!("failed rendering expansion map {} ({}): {e}", em.id, em.name));

        let min_cov = if should_dump { 380_000 } else { 46_000 };
        assert!(
            frame.non_bg_pixels >= min_cov,
            "Expansion map {} ({}) coverage too low: {} < {}",
            em.id,
            em.name,
            frame.non_bg_pixels,
            min_cov
        );
        assert!(frame.triangles_submitted >= 2_500);

        if should_dump {
            if let Some(ref dir) = dump_dir {
                let out_path = dir.join(format!("live3d_{}_{}.ppm", em.id, em.map_grid_id));
                write_ppm(&out_path, frame.width, frame.height, &frame.rgba);
            }
        }
    }
}
