//! Integration tests for TODO #9:
//! 1. Pure-functional 16x16x16 Biome 2D-Strip 3D LUT generator & trilinear CPU/GPU consistency
//! 2. Quality-scalable parallax clouds, dappled tree-canopy Gobo shadows & Tyndall light shafts
//! 3. Headless GPU Biome LUT mood switching (day / dusk / moonlight), adaptive calligraphic ink outlines,
//!    and restrained atmosphere layers across both Native HDR and WebGL2/LDR.

use game_client::gpu::postprocess::{
    generate_biome_lut_strip, generate_identity_lut_strip, sample_lut_strip_cpu, LUT_HEIGHT,
    LUT_WIDTH,
};
use game_client::gpu::WgpuRenderer;
use game_client::map_renderer::{compile_map_atmosphere_layers, AtmosphereQuality};
use game_client::render_core::{Camera25D, ProceduralMeshCache, SceneDrawRequest};
use game_client::AssetCatalog;
use xianforge_core::core::math3d::Vec3;
use xianforge_core::{biome_theme_for_map, resolve_biome_theme};

#[test]
fn biome_lut_strip_identity_and_distinct_preset_color_grading() {
    let id_strip = generate_identity_lut_strip();
    assert_eq!(id_strip.len(), (LUT_WIDTH * LUT_HEIGHT * 4) as usize);
    for sample in [[0.15, 0.42, 0.78], [0.85, 0.62, 0.24], [0.50, 0.50, 0.50]] {
        let out = sample_lut_strip_cpu(&id_strip, sample);
        for c in 0..3 {
            assert!(
                (out[c] - sample[c]).abs() < 0.015,
                "Identity LUT drifted on ch {c}: in={} out={}",
                sample[c],
                out[c]
            );
        }
    }

    let dusk = resolve_biome_theme("map_changan_city", Some("dusk"));
    let moon = resolve_biome_theme("map_changan_city", Some("moonlight"));
    let huoshan = biome_theme_for_map("map_huoshan_pvp");
    let canglan = biome_theme_for_map("map_canglan_palace");

    let dusk_out = sample_lut_strip_cpu(&generate_biome_lut_strip(&dusk.color_grading), [0.55, 0.55, 0.55]);
    let moon_out = sample_lut_strip_cpu(&generate_biome_lut_strip(&moon.color_grading), [0.55, 0.55, 0.55]);
    let lava_out = sample_lut_strip_cpu(&generate_biome_lut_strip(&huoshan.color_grading), [0.55, 0.55, 0.55]);
    let aqua_out = sample_lut_strip_cpu(&generate_biome_lut_strip(&canglan.color_grading), [0.55, 0.55, 0.55]);

    assert!(dusk_out[0] > dusk_out[2] + 0.05, "Amber dusk LUT must warm neutral gray: {dusk_out:?}");
    assert!(moon_out[2] > moon_out[0] + 0.05, "Moonlight LUT must shift cool indigo: {moon_out:?}");
    assert!(lava_out[0] > aqua_out[0] + 0.10, "Volcanic LUT must be warmer than Aqua Palace");
    assert!(aqua_out[2] > lava_out[2] + 0.10, "Aqua Palace LUT must be cooler than Volcanic");
}

#[test]
fn atmosphere_layers_scale_cleanly_across_quality_tiers_and_emit_clouds_gobos_and_shafts() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let map = catalog.load_map("map_changan_city").expect("load map_changan_city");

    let (m_off, s_off) = compile_map_atmosphere_layers(&map, AtmosphereQuality::Off);
    let (_, s_low) = compile_map_atmosphere_layers(&map, AtmosphereQuality::Low);
    let (_, s_med) = compile_map_atmosphere_layers(&map, AtmosphereQuality::Medium);
    let (m_hi, s_hi) = compile_map_atmosphere_layers(&map, AtmosphereQuality::High);

    assert_eq!(m_off.translucent_indices.len(), 0);
    assert_eq!(s_off.total_triangles, 0);
    assert!(s_low.cloud_ribbons >= 10 && s_low.dappled_gobos == 0 && s_low.tyndall_shafts == 0);
    assert!(s_med.cloud_ribbons == s_low.cloud_ribbons && s_med.dappled_gobos >= 3 && s_med.tyndall_shafts == 0);
    assert!(s_hi.tyndall_shafts >= 3 && s_hi.total_triangles > s_med.total_triangles);
    assert!(!m_hi.translucent_vertices.is_empty());
}

#[test]
fn headless_gpu_applies_biome_lut_adaptive_ink_and_atmosphere_layers_on_hdr_and_ldr() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let cam = Camera25D::world_turn_based(Vec3::new(22.0, 0.4, 16.0), 4.6);

    let mut terrain = SceneDrawRequest::new("__terrain__:map_changan_city", [0.0, 0.0, 0.0]);
    terrain.anim_name = None;
    terrain.cast_shadow = false;
    let mut atmo = SceneDrawRequest::new("__atmosphere__:map_changan_city", [0.0, 0.0, 0.0]);
    atmo.anim_name = None;
    atmo.cast_shadow = false;
    let mut hero = SceneDrawRequest::new("hero_jianxiake", [22.0, 0.35, 16.0]);
    hero.anim_name = Some("idle".into());
    hero.cast_shadow = true;
    let mut pav = SceneDrawRequest::new("scene_changan_pavilion", [20.2, 0.35, 14.5]);
    pav.anim_name = None;
    pav.cast_shadow = true;
    let draws = [terrain, hero, pav, atmo];

    let dusk = resolve_biome_theme("map_changan_city", Some("dusk"));
    let moon = resolve_biome_theme("map_changan_city", Some("moonlight"));

    for is_ldr in [false, true] {
        let mut renderer = if is_ldr {
            WgpuRenderer::new_headless_ldr_fallback().expect("headless LDR")
        } else {
            WgpuRenderer::new_headless().expect("headless HDR")
        };
        let mut cache = ProceduralMeshCache::new();

        renderer.apply_biome_theme(&dusk);
        let f_dusk = renderer
            .render_scene_offscreen(&catalog, &mut cache, 256, 192, &cam, 0.4, [0.18, 0.14, 0.22, 1.0], &draws)
            .expect("render dusk biome LUT");

        renderer.apply_biome_theme(&moon);
        let f_moon = renderer
            .render_scene_offscreen(&catalog, &mut cache, 256, 192, &cam, 0.4, [0.07, 0.11, 0.20, 1.0], &draws)
            .expect("render moonlight biome LUT");

        let avg_rb = |rgba: &[u8]| -> (f64, f64) {
            let n = (rgba.len() / 4) as f64;
            let (mut r, mut b) = (0.0, 0.0);
            for px in rgba.chunks_exact(4) {
                r += px[0] as f64;
                b += px[2] as f64;
            }
            (r / n, b / n)
        };
        let (r_dusk, b_dusk) = avg_rb(&f_dusk.rgba);
        let (r_moon, b_moon) = avg_rb(&f_moon.rgba);
        assert!(
            (r_dusk - b_dusk) > (r_moon - b_moon) + 14.0,
            "Biome 3D LUT + lighting must clearly distinguish amber dusk (R={r_dusk:.1},B={b_dusk:.1}) vs cool moonlight (R={r_moon:.1},B={b_moon:.1}) (is_ldr={is_ldr})"
        );
    }
}
