//! Integration tests for TODO #6:
//! 1. Pure-functional 24-slot dynamic local point-light harvesting, distance culling & flicker modulation
//! 2. Real-time GPU warm lantern & cyan portal local pools on stone plazas & heroes (HDR + WebGL2/LDR)
//! 3. Selective Emissive Bloom governance (zero bleed on plain white robes + 10v10 VFX overexposure cap)

use game_client::gpu::WgpuRenderer;
use game_client::lighting::{
    collect_scene_point_lights, modulate_point_light, PointLightKind, ScenePointLight,
    MAX_POINT_LIGHTS,
};
use game_client::render_core::{
    compile_model_to_gpu_mesh, Camera25D, ProceduralMeshCache, SceneDrawRequest,
};
use game_client::AssetCatalog;
use xianforge_core::core::ir::{make_mesh_part, AssetModel, MaterialSpec};
use xianforge_core::core::math3d::Vec3;
use xianforge_core::core::primitives::make_box;

fn build_stone_plaza() -> AssetModel {
    let mut m = AssetModel::new("__dyn_light_plaza", "plaza", "scene");
    m.add_bone("root", None, [0.0; 3], [0.0; 3]);
    let (v, f) = make_box(9.0, 0.14, 7.0, [0.0, -0.07, 0.0], 0.0);
    m.add_part(make_mesh_part(
        "floor",
        "root",
        v,
        f,
        Vec3::new(0.42, 0.44, 0.48),
        MaterialSpec::cloth("stone"),
        0.0,
        None,
        false,
    ));
    m
}

#[test]
fn point_light_collector_prioritizes_top_24_and_modulates_flicker() {
    let mut draws = Vec::new();
    // 30 distant weak lanterns far from camera target
    for i in 0..30 {
        let mut r = SceneDrawRequest::new("scene_lantern_post", [22.0 + i as f32 * 2.0, 0.0, 18.0]);
        r.anim_name = None;
        draws.push(r);
    }
    // 1 nearby portal & 1 ignited hero right at focus
    let mut portal = SceneDrawRequest::new("scene_portal", [1.0, 0.0, 0.5]);
    portal.anim_name = None;
    draws.push(portal);
    let mut hero = SceneDrawRequest::new("hero_jianxiake", [-0.8, 0.0, 0.2]);
    hero.potential_ignited = true;
    draws.push(hero);

    let extra = [ScenePointLight::new(
        [0.0, 1.4, 0.0],
        [1.0, 0.52, 0.18],
        1.6,
        5.5,
        PointLightKind::Lantern,
    )];

    let (uni, count) = collect_scene_point_lights(&draws, &extra, Vec3::ZERO, 0.25);
    assert_eq!(count, MAX_POINT_LIGHTS);
    assert_eq!(uni.params[0] as usize, MAX_POINT_LIGHTS);
    // Top 2 lights must be the nearby explicit lantern & nearby portal (not distant lanterns at x>=22)
    assert!(uni.lights[0].pos_radius[0].abs() < 2.0);
    assert!(uni.lights[1].pos_radius[0].abs() < 2.0);

    let g0 = modulate_point_light(&extra[0], 0.0);
    let g1 = modulate_point_light(&extra[0], 0.45);
    assert!(
        (g0.pos_radius[0] - g1.pos_radius[0]).abs() > 1e-3
            || (g0.color_intensity[3] - g1.color_intensity[3]).abs() > 1e-3,
        "Lantern modulation must sway/flicker smoothly over time"
    );
}

#[test]
fn lantern_and_portal_point_lights_cast_warm_amber_and_cyan_pools_on_hdr_and_ldr() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let plaza = std::sync::Arc::new(compile_model_to_gpu_mesh(&build_stone_plaza()));
    let cam = Camera25D::world_turn_based(Vec3::new(0.0, 0.35, 0.0), 3.6);

    for is_ldr in [false, true] {
        let mut renderer = if is_ldr {
            WgpuRenderer::new_headless_ldr_fallback().expect("headless LDR")
        } else {
            WgpuRenderer::new_headless().expect("headless HDR")
        };
        let mut cache = ProceduralMeshCache::new();

        let mut req_plaza = SceneDrawRequest::new("__dyn_light_plaza", [0.0, 0.0, 0.0]);
        req_plaza.cast_shadow = false;
        req_plaza.dynamic_mesh = Some(plaza.clone());
        let mut req_hero = SceneDrawRequest::new("hero_jianxiake", [0.0, 0.0, 0.0]);
        req_hero.anim_name = Some("idle".into());
        let draws = [req_plaza, req_hero];

        let clear = [0.04, 0.05, 0.10, 1.0];
        let base = renderer
            .render_scene_offscreen(&catalog, &mut cache, 256, 192, &cam, 0.2, clear, &draws)
            .expect("baseline no point lights");
        assert_eq!(renderer.active_point_light_count(), 0);

        renderer.set_extra_point_lights(vec![
            ScenePointLight::new([-2.1, 1.1, 0.2], [1.0, 0.48, 0.14], 2.1, 4.6, PointLightKind::Lantern),
            ScenePointLight::new([2.1, 1.1, 0.2], [0.18, 0.86, 1.0], 2.1, 4.6, PointLightKind::Portal),
        ]);
        let lit = renderer
            .render_scene_offscreen(&catalog, &mut cache, 256, 192, &cam, 0.2, clear, &draws)
            .expect("lit with warm lantern + cyan portal");
        assert_eq!(renderer.active_point_light_count(), 2);

        let mut warm_left_px = 0usize;
        let mut cyan_right_px = 0usize;
        for y in 0..192u32 {
            for x in 0..256u32 {
                let idx = ((y * 256 + x) * 4) as usize;
                let dr = lit.rgba[idx] as i32 - base.rgba[idx] as i32;
                let db = lit.rgba[idx + 2] as i32 - base.rgba[idx + 2] as i32;
                if x < 120 && dr > 18 && dr > db + 8 {
                    warm_left_px += 1;
                }
                if x > 136 && db > 18 && db > dr + 8 {
                    cyan_right_px += 1;
                }
            }
        }
        assert!(
            warm_left_px > 400,
            "Warm red lantern must illuminate >400 left plaza/hero pixels (is_ldr={is_ldr}, got {warm_left_px})"
        );
        assert!(
            cyan_right_px > 400,
            "Cyan spirit portal must illuminate >400 right plaza/hero pixels (is_ldr={is_ldr}, got {cyan_right_px})"
        );
    }
}

#[test]
fn selective_bloom_spares_white_robes_and_caps_high_density_vfx_overexposure() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let mut cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("headless HDR");
    let clear = [0.02, 0.03, 0.06, 1.0];

    // Part A: Plain white-robe hero must NOT bleed halo into surrounding dark pixels under Selective Bloom
    let cam_hero = Camera25D {
        target: Vec3::new(0.0, 0.80, 0.0),
        half_height: 1.85,
        yaw_deg: 0.0,
        pitch_deg: 16.0,
        roll_deg: 0.0,
        distance: 18.0,
        outline_px: 1.1,
        vignette_strength: 0.0,
    };
    let mut hero = SceneDrawRequest::new("hero_jianxiake", [0.0, 0.0, 0.0]);
    hero.anim_name = Some("idle".into());
    hero.cast_shadow = false;

    let orig_pp = renderer.postprocess_config();
    let mut off_pp = orig_pp;
    off_pp.bloom_enabled = false;
    renderer.set_postprocess_config(off_pp);
    let robe_no_bloom = renderer
        .render_scene_offscreen(&catalog, &mut cache, 256, 256, &cam_hero, 0.1, clear, &[hero.clone()])
        .expect("plain robe no bloom");
    renderer.set_postprocess_config(orig_pp);
    let robe_with_bloom = renderer
        .render_scene_offscreen(&catalog, &mut cache, 256, 256, &cam_hero, 0.1, clear, &[hero])
        .expect("plain robe selective bloom");

    let robe_bleed_px: usize = robe_no_bloom
        .rgba
        .chunks_exact(4)
        .zip(robe_with_bloom.rgba.chunks_exact(4))
        .filter(|(a, b)| {
            let la = a[0] as i32 + a[1] as i32 + a[2] as i32;
            let lb = b[0] as i32 + b[1] as i32 + b[2] as i32;
            la <= 40 && lb >= la + 10
        })
        .count();
    assert_eq!(
        robe_bleed_px, 0,
        "Selective Bloom must produce ZERO halo bleed around non-emissive white robes, got {robe_bleed_px} px"
    );

    // Part B: 10 stacked high-intensity VFX in battle center must keep rich color & prevent chalky white-out
    let cam_battle = Camera25D::world_turn_based(Vec3::new(0.0, 0.55, 0.0), 2.8);
    let colors = [
        [0.18, 0.88, 1.0],
        [0.68, 0.34, 1.0],
        [0.24, 0.96, 0.66],
        [1.0, 0.78, 0.24],
    ];
    let mut vfx_draws = Vec::new();
    for i in 0..10 {
        let ang = (i as f32) * 0.628;
        let mut r = SceneDrawRequest::new(
            if i % 2 == 0 { "__vfx_fx__:circle:lotus" } else { "__vfx_fx__:burst:sparks" },
            [ang.cos() * 0.45, 0.45, ang.sin() * 0.45],
        );
        r.anim_name = None;
        r.cast_shadow = false;
        r.vfx_progress = 0.35;
        r.vfx_intensity = 1.9;
        r.scale = 1.35;
        let c = colors[i % colors.len()];
        r.dye_tint = [c[0], c[1], c[2], 0.92];
        vfx_draws.push(r);
    }

    let dense_frame = renderer
        .render_scene_offscreen(&catalog, &mut cache, 320, 224, &cam_battle, 0.25, clear, &vfx_draws)
        .expect("dense 10-VFX frame");
    let total_px = (320 * 224) as usize;
    let blown_white_px = dense_frame
        .rgba
        .chunks_exact(4)
        .filter(|px| px[0] >= 250 && px[1] >= 250 && px[2] >= 250)
        .count();
    let rich_color_px = dense_frame
        .rgba
        .chunks_exact(4)
        .filter(|px| {
            let mx = px[0].max(px[1]).max(px[2]);
            let mn = px[0].min(px[1]).min(px[2]);
            mx >= 120 && (mx - mn) >= 40
        })
        .count();
    let blown_pct = (blown_white_px as f64 / total_px as f64) * 100.0;
    assert!(
        blown_pct < 6.5,
        "Energy-conserving Selective Bloom must prevent white-out explosion (blown_white={blown_pct:.2}%)"
    );
    assert!(
        rich_color_px > 1200,
        "Hue-preserving Guofeng ACES must keep vivid chromatic highlights (got {rich_color_px} px)"
    );
}
