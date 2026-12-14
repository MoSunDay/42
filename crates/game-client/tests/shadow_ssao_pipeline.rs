//! Integration tests for TODO #5: 2.5D Orthographic PCF Soft Shadow Map & Lightweight Depth SSAO
//! across both Native HDR (`Rgba16Float`) and WebGL2/LDR (`Rgba8Unorm`) fallback paths.

use game_client::gpu::{
    compute_snapped_ortho_shadow_matrix, ShadowLightConfig, WgpuRenderer,
};
use game_client::render_core::{
    compile_model_to_gpu_mesh, Camera25D, ProceduralMeshCache, SceneDrawRequest,
};
use game_client::AssetCatalog;
use xianforge_core::core::ir::{make_mesh_part, AssetModel, MaterialSpec};
use xianforge_core::core::math3d::Vec3;
use xianforge_core::core::primitives::make_box;

fn build_box_model(id: &str, sx: f32, sy: f32, sz: f32, cy: f32, col: Vec3) -> AssetModel {
    let mut m = AssetModel::new(id, id, "scene");
    m.add_bone("root", None, [0.0; 3], [0.0; 3]);
    let (v, f) = make_box(sx, sy, sz, [0.0, cy, 0.0], 0.0);
    m.add_part(make_mesh_part("blk", "root", v, f, col, MaterialSpec::cloth("stone"), 0.0, None, true));
    m
}

#[test]
fn ortho_shadow_matrix_texel_snapping_eliminates_subtexel_shimmer() {
    let ldir = Vec3::new(0.46, 0.78, 0.42);
    let m0 = compute_snapped_ortho_shadow_matrix(Vec3::new(0.0, 0.0, 0.0), 6.0, ldir, 1024);
    let m1 = compute_snapped_ortho_shadow_matrix(Vec3::new(0.002, 0.0, 0.001), 6.0, ldir, 1024);
    let p = Vec3::new(1.2, 0.5, -0.8);
    let c0 = m0.transform_point(p);
    let c1 = m1.transform_point(p);
    // Tiny sub-texel camera pan must shift projected shadow coords by an integer multiple of 1 texel (2/1024 in NDC)
    let texel_ndc = 2.0 / 1024.0;
    let dx_texels = (c1.x - c0.x).abs() / texel_ndc;
    let dy_texels = (c1.y - c0.y).abs() / texel_ndc;
    assert!((dx_texels - dx_texels.round()).abs() < 0.02, "x shimmer drift: {dx_texels}");
    assert!((dy_texels - dy_texels.round()).abs() < 0.02, "y shimmer drift: {dy_texels}");
}

#[test]
fn headless_gpu_casts_cool_indigo_oblique_pcf_shadow_and_contact_ssao_on_hdr_and_ldr() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let plaza = std::sync::Arc::new(compile_model_to_gpu_mesh(&build_box_model(
        "__dyn_plaza", 8.0, 0.12, 8.0, -0.06, Vec3::new(0.86, 0.85, 0.82),
    )));
    let pillar = std::sync::Arc::new(compile_model_to_gpu_mesh(&build_box_model(
        "__dyn_pillar", 0.9, 3.0, 0.9, 1.5, Vec3::new(0.76, 0.30, 0.24),
    )));

    let cam = Camera25D::world_turn_based(Vec3::new(0.0, 0.5, 0.0), 4.2);

    for is_ldr in [false, true] {
        let mut renderer = if is_ldr {
            WgpuRenderer::new_headless_ldr_fallback().expect("headless LDR")
        } else {
            WgpuRenderer::new_headless().expect("headless HDR")
        };
        let mut cache = ProceduralMeshCache::new();

        let mut req_plaza = SceneDrawRequest::new("__dyn_plaza", [0.0, 0.0, 0.0]);
        req_plaza.cast_shadow = false;
        req_plaza.dynamic_mesh = Some(plaza.clone());

        let mut req_pillar = SceneDrawRequest::new("__dyn_pillar", [0.6, 0.0, 0.6]);
        req_pillar.cast_shadow = true;
        req_pillar.dynamic_mesh = Some(pillar.clone());
        let draws = [req_plaza, req_pillar];

        // 1. Baseline: shadow map & SSAO disabled
        renderer.set_shadow_light_config(ShadowLightConfig {
            shadow_enabled: false,
            ssao_enabled: false,
            ..Default::default()
        });
        let f_off = renderer
            .render_scene_offscreen(&catalog, &mut cache, 256, 256, &cam, 0.0, [0.06, 0.09, 0.16, 1.0], &draws)
            .expect("render baseline");

        // 2. Real-time PCF directional shadow enabled
        renderer.set_shadow_light_config(ShadowLightConfig {
            shadow_enabled: true,
            shadow_strength: 0.55,
            ssao_enabled: false,
            ..Default::default()
        });
        let f_shadow = renderer
            .render_scene_offscreen(&catalog, &mut cache, 256, 256, &cam, 0.0, [0.06, 0.09, 0.16, 1.0], &draws)
            .expect("render pcf shadow");

        // 3. Both PCF shadow + Contact SSAO enabled
        renderer.set_shadow_light_config(ShadowLightConfig {
            shadow_enabled: true,
            shadow_strength: 0.55,
            ssao_enabled: true,
            ssao_strength: 0.45,
            ..Default::default()
        });
        let f_both = renderer
            .render_scene_offscreen(&catalog, &mut cache, 256, 256, &cam, 0.0, [0.06, 0.09, 0.16, 1.0], &draws)
            .expect("render shadow + ssao");

        // Verify oblique shadow visibly darkens plaza pixels & adds cool indigo bias (B drops less than R)
        let mut shadowed_px = 0usize;
        let mut cool_shifted_px = 0usize;
        for (a, b) in f_off.rgba.chunks_exact(4).zip(f_shadow.rgba.chunks_exact(4)) {
            let dr = a[0] as i32 - b[0] as i32;
            let dg = a[1] as i32 - b[1] as i32;
            let db = a[2] as i32 - b[2] as i32;
            if dr > 14 && dg > 10 {
                shadowed_px += 1;
                if dr > db {
                    cool_shifted_px += 1;
                }
            }
        }
        assert!(
            shadowed_px > 250,
            "oblique PCF shadow (is_ldr={is_ldr}) must darken >250 plaza pixels, got {shadowed_px}"
        );
        assert!(
            cool_shifted_px * 2 >= shadowed_px,
            "Guofeng shadow must carry cool indigo tint (cool={cool_shifted_px}/{shadowed_px})"
        );

        // Verify SSAO further deepens contact seams without darkening sky corner (0,0)
        let ssao_diff: usize = f_shadow
            .rgba
            .chunks_exact(4)
            .zip(f_both.rgba.chunks_exact(4))
            .filter(|(a, b)| (a[0] as i32 - b[0] as i32) > 4)
            .count();
        assert!(
            ssao_diff > 100,
            "contact SSAO (is_ldr={is_ldr}) must deepen geometry seams, got {ssao_diff} px"
        );
        // Sky pixel at top-left (0, 0) must stay identical under SSAO
        assert_eq!(&f_shadow.rgba[0..3], &f_both.rgba[0..3], "SSAO must skip sky pixels");
    }
}
