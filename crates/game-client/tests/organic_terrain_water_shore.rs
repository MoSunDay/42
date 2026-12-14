//! Integration tests for TODO #7:
//! - Marching Squares + Chaikin curved Qingstone embankments eliminating 90° staircase pond edges
//! - 4-Channel Height-Blend Splatting vertex weights + district hierarchy + wet shoreline band
//! - Bathymetric Guofeng water with depth gradient, reflections, caustics & shoreline foam (HDR + LDR)

use game_client::gpu::WgpuRenderer;
use game_client::map_renderer::{
    append_curved_stone_embankments_and_flora, build_water_distance_field, compile_map_terrain_mesh,
    extract_smooth_shore_contours,
};
use game_client::render_core::{Camera25D, ProceduralMeshCache, SceneDrawRequest};
use game_client::AssetCatalog;
use xianforge_core::core::math3d::Vec3;

#[test]
fn changan_ponds_generate_smooth_non_90deg_curved_stone_banks_and_lakeside_flora() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let map = catalog.load_map("map_changan_city").expect("load map_changan_city");
    let field = build_water_distance_field(&map);
    let contours = extract_smooth_shore_contours(&map, &field);
    assert!(
        contours.len() >= 3,
        "Changan city (two lotus ponds + central moat) must extract >= 3 shore contours, got {}",
        contours.len()
    );

    // Verify Chaikin smoothing eliminates raw 90-degree right-angle turns along curved pond contours
    let mut oblique_segments = 0usize;
    let mut sharp_90deg_turns = 0usize;
    for poly in &contours {
        let n = poly.points.len();
        if n < 3 { continue; }
        let seg_n = if poly.closed { n } else { n - 1 };
        for i in 0..seg_n {
            let a = poly.points[i];
            let b = poly.points[(i + 1) % n];
            let dx = b[0] - a[0];
            let dz = b[1] - a[1];
            let len = dx.hypot(dz);
            if len < 1e-4 { continue; }
            if dx.abs() > 0.08 * len && dz.abs() > 0.08 * len {
                oblique_segments += 1;
            }
            if poly.closed || i + 2 < n {
                let c = poly.points[(i + 2) % n];
                let dx2 = c[0] - b[0];
                let dz2 = c[1] - b[1];
                let len2 = dx2.hypot(dz2);
                if len2 > 1e-4 {
                    let cos_ang = ((dx * dx2 + dz * dz2) / (len * len2)).clamp(-1.0, 1.0);
                    if cos_ang.abs() < 0.08 {
                        sharp_90deg_turns += 1;
                    }
                }
            }
        }
    }
    assert!(
        oblique_segments >= 20,
        "Smoothed pond banks must contain >= 20 curved oblique segments, got {oblique_segments}"
    );
    assert_eq!(
        sharp_90deg_turns, 0,
        "Chaikin-smoothed pond embankments must have ZERO 90-degree staircase turns, got {sharp_90deg_turns}"
    );

    let mut ov = Vec::new();
    let mut oi = Vec::new();
    let mut tv = Vec::new();
    let mut ti = Vec::new();
    let stats = append_curved_stone_embankments_and_flora(&map, &field, &mut ov, &mut oi, &mut tv, &mut ti);
    assert!(stats.embankment_stones >= 40, "Must emit >= 40 curved stone bank blocks, got {}", stats.embankment_stones);
    assert!(stats.lotus_pads >= 8, "Must emit floating lotus pads in Changan ponds, got {}", stats.lotus_pads);
    assert!(stats.reed_tufts >= 8, "Must emit lakeside reed tufts, got {}", stats.reed_tufts);
}

#[test]
fn terrain_mesh_encodes_4ch_height_blend_splats_districts_and_bathymetry() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let map = catalog.load_map("map_changan_city").expect("load map_changan_city");
    let mesh = compile_map_terrain_mesh(&map);

    let blended_splat_verts = mesh
        .opaque_vertices
        .iter()
        .filter(|v| {
            let sid = v.flags_and_bone & 0x0F;
            if sid != 6 { return false; }
            let active_ch = v.tangent.iter().filter(|&&w| w > 0.05).count();
            active_ch >= 2
        })
        .count();
    assert!(
        blended_splat_verts >= 60,
        "Biome borders must emit >= 60 multi-channel splat transition vertices, got {blended_splat_verts}"
    );

    let distinct_districts = mesh
        .opaque_vertices
        .iter()
        .filter(|v| (v.flags_and_bone & 0x0F) == 6 && v.uv[1] > 0.15)
        .count();
    assert!(
        distinct_districts >= 200,
        "Changan city must differentiate royal axis / plaza / mossy alley districts, got {distinct_districts}"
    );

    let shallow_water_verts = mesh
        .translucent_vertices
        .iter()
        .filter(|v| (v.flags_and_bone & 0x0F) == 10 && v.uv[1] < 0.35)
        .count();
    let deep_water_verts = mesh
        .translucent_vertices
        .iter()
        .filter(|v| (v.flags_and_bone & 0x0F) == 10 && v.uv[1] > 0.55)
        .count();
    assert!(
        shallow_water_verts > 20 && deep_water_verts > 20,
        "Water must encode smooth shallow-to-deep bathymetry (shallow={shallow_water_verts}, deep={deep_water_verts})"
    );
}

#[test]
fn headless_gpu_renders_changan_curved_lotus_pond_and_height_blended_plaza_on_hdr_and_ldr() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    // Focus directly on Changan's west lotus pond + flagstone/royal-axis transition (gx ~ 7..16, gy ~ 4..10)
    let pond_focus = Vec3::new(11.0, 0.2, 7.5);
    let cam = Camera25D::world_turn_based(pond_focus, 5.2);
    let mut terrain_req = SceneDrawRequest::new("__terrain__:map_changan_city", [0.0, 0.0, 0.0]);
    terrain_req.anim_name = None;
    terrain_req.cast_shadow = false;
    let draws = [terrain_req];

    for is_ldr in [false, true] {
        let mut renderer = if is_ldr {
            WgpuRenderer::new_headless_ldr_fallback().expect("headless LDR")
        } else {
            WgpuRenderer::new_headless().expect("headless HDR")
        };
        let mut cache = ProceduralMeshCache::new();
        let frame = renderer
            .render_scene_offscreen(&catalog, &mut cache, 320, 224, &cam, 0.65, [0.10, 0.16, 0.26, 1.0], &draws)
            .expect("render Changan curved lotus pond");

        // Verify rich multi-hue scene: azure/teal water + green lotus/moss + warm stone/jade flagstones
        let mut water_teal_px = 0usize;
        let mut stone_warm_px = 0usize;
        let mut green_flora_px = 0usize;
        for px in frame.rgba.chunks_exact(4) {
            let (r, g, b) = (px[0], px[1], px[2]);
            if b > r.saturating_add(16) && g > r.saturating_add(8) && b >= 80 {
                water_teal_px += 1;
            }
            if r >= 90 && g >= 85 && b >= 75 && (r as i32 - b as i32).abs() <= 28 {
                stone_warm_px += 1;
            }
            if g > r.saturating_add(8) && g >= b.saturating_sub(4) && g >= 70 {
                green_flora_px += 1;
            }
        }
        assert!(
            water_teal_px > 1200,
            "Changan pond water must render rich teal/azure pixels (is_ldr={is_ldr}, got {water_teal_px})"
        );
        assert!(
            stone_warm_px > 2000,
            "Height-blended plaza & curved Qingstone banks must render richly (is_ldr={is_ldr}, got {stone_warm_px})"
        );
        assert!(
            green_flora_px > 120,
            "Mossy crevices, lotus pads & reeds must render visible green accents (is_ldr={is_ldr}, got {green_flora_px})"
        );
    }
}
