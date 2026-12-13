//! Headless GPU verification gate for XianMotion TODO 2.1:
//! - Offscreen HDR (`Rgba16Float`) + 4-level Dual Kawase Bloom halo scatter
//! - Guofeng-softened ACES tone mapping (crisp cel/ink below 0.78, vivid cyan/violet/jade hues)
//! - True screen-space UV vignette (darkens sky/edges even with zero terrain geometry)
//! - Automatic/forced `Rgba8Unorm` WebGL2 fallback path with threshold Kawase Bloom

use game_client::{
    AssetCatalog, Camera25D, ProceduralMeshCache, SceneDrawRequest, WgpuRenderer, BLOOM_MIP_COUNT,
};
use xianforge_core::core::math3d::Vec3;

fn pixel_rgb(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 3] {
    let idx = ((y * w + x) * 4) as usize;
    [rgba[idx], rgba[idx + 1], rgba[idx + 2]]
}

fn luma_u32(rgb: [u8; 3]) -> u32 {
    rgb[0] as u32 + rgb[1] as u32 + rgb[2] as u32
}

fn battle_test_camera(vignette_strength: f32) -> Camera25D {
    Camera25D {
        target: Vec3::new(0.0, 0.55, 0.0),
        half_height: 2.6,
        yaw_deg: 0.0,
        pitch_deg: 32.0, roll_deg: 0.0,
        distance: 22.0,
        outline_px: 1.1,
        vignette_strength,
    }
}

fn luminous_guofeng_vfx_draws() -> Vec<SceneDrawRequest> {
    let specs = [
        // Tianjian azure-cyan sword slash ribbon (left)
        ("__vfx_fx__:slash:crescent", [-1.5, 0.65, 0.0], 0.44f32, 1.35f32, [0.22, 0.88, 1.0]),
        // Xuanlei violet-gold thunder circle + lightning beam (center)
        ("__vfx_fx__:circle:thunder", [0.0, 0.04, 0.0], 0.36, 1.30, [0.68, 0.34, 1.0]),
        ("__vfx_fx__:beam:lightning", [0.0, 0.65, 0.0], 0.40, 1.25, [0.72, 0.38, 1.0]),
        // Jishi jade lotus glow (right)
        ("__vfx_fx__:circle:lotus", [1.55, 0.04, 0.0], 0.42, 1.25, [0.24, 0.96, 0.68]),
        ("__vfx_fx__:burst:sparks", [0.0, 0.72, 0.0], 0.32, 1.20, [1.0, 0.84, 0.30]),
    ];
    specs
        .into_iter()
        .map(|(id, pos, progress, scale, col)| {
            let mut r = SceneDrawRequest::new(id, pos);
            r.anim_name = None;
            r.time_sec = progress * 0.6;
            r.scale = scale;
            r.cast_shadow = false;
            r.vfx_progress = progress;
            r.vfx_intensity = 1.65;
            r.vfx_param = 0.65;
            r.dye_tint = [col[0], col[1], col[2], 0.90];
            r.vfx_secondary_color = [1.0, 0.96, 0.86, 1.0];
            r
        })
        .collect()
}

#[test]
fn hdr_rgba16float_kawase_bloom_creates_soft_outer_halo_and_preserves_guofeng_hues() {
    assert_eq!(BLOOM_MIP_COUNT, 4, "Must run 4-level Kawase Bloom pyramid");
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let mut mesh_cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu renderer");
    assert!(
        renderer.is_hdr_enabled(),
        "Native wgpu adapter ({}) should enable Rgba16Float HDR RT",
        renderer.adapter_name()
    );
    assert_eq!(renderer.scene_hdr_format(), wgpu::TextureFormat::Rgba16Float);

    let cam = battle_test_camera(0.0);
    let clear = [0.03, 0.04, 0.08, 1.0];
    let draws = luminous_guofeng_vfx_draws();

    // Render Pass A: Bloom disabled (HDR tone-mapped sharp silhouette only)
    let orig_cfg = renderer.postprocess_config();
    let mut no_bloom_cfg = orig_cfg;
    no_bloom_cfg.bloom_enabled = false;
    renderer.set_postprocess_config(no_bloom_cfg);
    let frame_no_bloom = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 320, 224, &cam, 0.25, clear, &draws)
        .expect("render HDR without bloom");

    // Render Pass B: 4-level Kawase Bloom enabled
    renderer.set_postprocess_config(orig_cfg);
    let frame_bloom = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 320, 224, &cam, 0.25, clear, &draws)
        .expect("render HDR with 4-level Kawase bloom");

    // Count pixels outside VFX silhouette (dark background in Pass A) that gain smooth bloom halo in Pass B
    let mut halo_pixels = 0usize;
    let mut total_energy_lift: i64 = 0;
    let mut cyan_hue_pixels = 0usize;
    let mut jade_hue_pixels = 0usize;
    let mut violet_hue_pixels = 0usize;

    for (pa, pb) in frame_no_bloom
        .rgba
        .as_chunks::<4>().0.iter()
        .zip(frame_bloom.rgba.as_chunks::<4>().0.iter())
    {
        let la = pa[0] as i64 + pa[1] as i64 + pa[2] as i64;
        let lb = pb[0] as i64 + pb[1] as i64 + pb[2] as i64;
        total_energy_lift += (lb - la).max(0);
        if la <= 55 && lb >= la + 14 {
            halo_pixels += 1;
        }
        // Check Guofeng saturated color preservation across cyan / jade / violet glows
        if pb[2] > 140 && pb[1] > 110 && pb[2] > pb[0].saturating_add(35) {
            cyan_hue_pixels += 1;
        }
        if pb[1] > 140 && pb[1] > pb[0].saturating_add(35) {
            jade_hue_pixels += 1;
        }
        if pb[2] > 140 && pb[0] > 90 && pb[2] > pb[1].saturating_add(25) {
            violet_hue_pixels += 1;
        }
    }

    assert!(
        halo_pixels >= 120,
        "4-level Kawase Bloom must scatter luminous halo beyond VFX silhouette (got {halo_pixels} halo px)"
    );
    assert!(
        total_energy_lift > 15_000,
        "HDR Bloom must add measurable luminous energy around emissive VFX (lift={total_energy_lift})"
    );
    assert!(
        cyan_hue_pixels > 20 && jade_hue_pixels > 20 && violet_hue_pixels > 20,
        "Guofeng ACES tone mapper must preserve vivid cyan({cyan_hue_pixels})/jade({jade_hue_pixels})/violet({violet_hue_pixels}) without washing to flat white"
    );

    // Far screen corner must stay clean dark backdrop (no full-screen fog washout)
    let corner = pixel_rgb(&frame_bloom.rgba, 320, 4, 4);
    assert!(
        luma_u32(corner) < 75,
        "Far corner should remain dark backdrop without bloom bleed, got {corner:?}"
    );
}

#[test]
fn true_screen_space_vignette_darkens_empty_sky_corners_and_preserves_sdr_identity() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let mut mesh_cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu renderer");

    let clear = [0.42, 0.50, 0.62, 1.0];
    let empty_draws: Vec<SceneDrawRequest> = Vec::new();

    // Vignette = 0.0 -> SDR colors below 0.78 must pass through Guofeng tone mapper with ~0 distortion
    let cam_off = battle_test_camera(0.0);
    let frame_off = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 256, 192, &cam_off, 0.1, clear, &empty_draws)
        .expect("render empty sky without vignette");

    let c_off = pixel_rgb(&frame_off.rgba, 256, 128, 96);
    let tl_off = pixel_rgb(&frame_off.rgba, 256, 6, 6);
    assert!(
        (c_off[0] as i32 - 107).abs() <= 4
            && (c_off[1] as i32 - 128).abs() <= 4
            && (c_off[2] as i32 - 158).abs() <= 4,
        "SDR clear color must pass through Guofeng ACES below 0.78 faithfully, got {c_off:?}"
    );
    assert_eq!(
        c_off, tl_off,
        "With vignette=0 empty sky must be spatially uniform"
    );

    // Vignette = 0.45 -> true screen-space UV vignette darkens ALL 4 corners even with ZERO geometry
    let cam_vig = battle_test_camera(0.45);
    let frame_vig = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 256, 192, &cam_vig, 0.1, clear, &empty_draws)
        .expect("render empty sky with screen-space vignette");

    let c_vig = pixel_rgb(&frame_vig.rgba, 256, 128, 96);
    for (label, (x, y)) in [
        ("top-left", (6, 6)),
        ("top-right", (250, 6)),
        ("bottom-left", (6, 186)),
        ("bottom-right", (250, 186)),
    ] {
        let corner = pixel_rgb(&frame_vig.rgba, 256, x, y);
        assert!(
            luma_u32(corner) * 100 < luma_u32(tl_off) * 76,
            "Screen-space vignette must darken {label} sky corner (off={tl_off:?}, vig={corner:?})"
        );
    }
    assert!(
        luma_u32(c_vig) >= luma_u32(c_off),
        "Screen-space vignette center should keep or softly lift focal brightness (off={c_off:?}, vig={c_vig:?})"
    );
}

#[test]
fn ldr_rgba8unorm_webgl2_fallback_and_hd_1280x720_resize_render_cleanly() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let mut mesh_cache = ProceduralMeshCache::new();
    let mut renderer =
        WgpuRenderer::new_headless_ldr_fallback().expect("headless LDR fallback wgpu renderer");
    assert!(!renderer.is_hdr_enabled());
    assert_eq!(renderer.scene_hdr_format(), wgpu::TextureFormat::Rgba8Unorm);
    assert!(
        renderer.postprocess_config().bloom_threshold < 0.80,
        "LDR fallback must lower bloom extraction threshold cleanly"
    );

    let cam = battle_test_camera(0.22);
    let clear = [0.04, 0.05, 0.10, 1.0];
    let mut draws = vec![
        {
            let mut r = SceneDrawRequest::new("__arena__:M06", [0.0, 0.0, 0.0]);
            r.anim_name = None;
            r.cast_shadow = false;
            r
        },
        SceneDrawRequest::new("hero_jianxiake", [0.0, 0.0, 0.0]),
    ];
    draws.extend(luminous_guofeng_vfx_draws());

    // 1. Verify LDR fallback produces genuine bloom halo on 320x224
    let orig = renderer.postprocess_config();
    let mut off = orig;
    off.bloom_enabled = false;
    renderer.set_postprocess_config(off);
    let ldr_off = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 320, 224, &cam, 0.30, clear, &draws)
        .expect("LDR fallback without bloom");
    renderer.set_postprocess_config(orig);
    let ldr_on = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 320, 224, &cam, 0.30, clear, &draws)
        .expect("LDR fallback with bloom");

    let lifted: usize = ldr_off
        .rgba
        .as_chunks::<4>().0.iter()
        .zip(ldr_on.rgba.as_chunks::<4>().0.iter())
        .filter(|(a, b)| {
            let la = a[0] as i32 + a[1] as i32 + a[2] as i32;
            let lb = b[0] as i32 + b[1] as i32 + b[2] as i32;
            lb >= la + 12
        })
        .count();
    assert!(
        lifted >= 150,
        "LDR Rgba8Unorm WebGL2 fallback must still produce Kawase Bloom halo (lifted={lifted} px)"
    );

    // 2. Verify dynamic resize to HD 1280x720 on HDR renderer completes cleanly with crisp pixels
    let mut hdr_renderer = WgpuRenderer::new_headless().expect("headless HDR renderer");
    let _warm = hdr_renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 320, 224, &cam, 0.30, clear, &draws)
        .expect("warmup 320x224");
    let hd_frame = hdr_renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 1280, 720, &cam, 0.32, clear, &draws)
        .expect("HD 1280x720 HDR+Kawase Bloom render");
    assert_eq!(hd_frame.width, 1280);
    assert_eq!(hd_frame.height, 720);
    assert!(
        hd_frame.non_bg_pixels > 50_000,
        "1280x720 HDR battle frame must render rich scene pixels (got {})",
        hd_frame.non_bg_pixels
    );
}
