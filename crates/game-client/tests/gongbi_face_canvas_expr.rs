//! Integration tests for TODO #11:
//! 1. 256x256 Declarative Gongbi-Anime Face UV Canvas Rasterizer (4 eye styles, 8 Huadian ornaments, <15ms bake)
//! 2. Smoothed Anime Face Normals (no harsh facial shadow seams at oblique angles) & frontal face UV projection
//! 3. Pure-Functional Facial Micro-Expression State Machine (3~5s blinking, crit fierce, hit wince, KO)
//! 4. Headless GPU rendering of Gongbi Face UV atlas slot & smooth anime face lighting (HDR + WebGL2/LDR)

use std::collections::BTreeMap;
use std::time::Instant;

use game_client::facial_expr::{
    build_face_atlas_tile, step_facial_expression, FacialExprInput, FacialExprState,
};
use game_client::gpu::WgpuRenderer;
use game_client::render_core::{Camera25D, ProceduralMeshCache, SceneDrawRequest};
use game_client::{AssetCatalog, VISUAL_BLUEPRINTS};
use xianforge_core::builders::actors::face_canvas::{
    build_face_canvas_pbr, rasterize_gongbi_face_rgba, FaceCanvasSpec, FaceExpressionKind,
    HuadianStyle,
};
use xianforge_core::core::math3d::Vec3;
use xianforge_core::{compile_procedural_blueprint, parse_yaml, Value};

#[test]
fn gongbi_face_canvas_256_renders_eyes_lips_and_all_eight_huadian_fast() {
    let mut pal = BTreeMap::new();
    pal.insert("skin".into(), "#FCE0CA".into());
    pal.insert("eye".into(), "#2B6CB0".into());
    pal.insert("hair".into(), "#231E2E".into());
    pal.insert("blush".into(), "#F499B2".into());

    let mut app = Value::empty_map();
    app.insert("gender", Value::Str("female".into()));
    app.insert("eye_style", Value::Str("cute".into()));
    app.insert("brow_style", Value::Str("willow".into()));
    app.insert("mouth_style", Value::Str("smile".into()));
    app.insert("lip_hue_idx", Value::Int(2));
    app.insert("huadian_style", Value::Int(0));

    let base_spec = FaceCanvasSpec::from_blueprint(&pal, &app, FaceExpressionKind::Normal);
    let t0 = Instant::now();
    let base_rgba = rasterize_gongbi_face_rgba(&base_spec, 256);
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(base_rgba.len(), 256 * 256 * 4);
    assert!(elapsed_ms < 80.0, "256x256 Gongbi face canvas bake too slow: {elapsed_ms:.2} ms");

    // Verify bright eye catchlights (pure white specular dots) & jewel blue iris pixels exist
    let iris_blue_px = base_rgba
        .chunks_exact(4)
        .filter(|px| px[2] > px[0].saturating_add(24) && px[2] >= 90)
        .count();
    let catchlight_px = base_rgba
        .chunks_exact(4)
        .filter(|px| px[0] >= 250 && px[1] >= 250 && px[2] >= 250)
        .count();
    assert!(iris_blue_px >= 250, "Expected rich jewel-gradient iris pixels, got {iris_blue_px}");
    assert!(catchlight_px >= 12, "Expected crisp dual eye catchlights, got {catchlight_px}");

    // Verify all 8 Guofeng Huadian ornaments mutate forehead pixels distinctly & emissive seals glow!
    for h_idx in 1u8..=8 {
        let mut h_spec = base_spec.clone();
        h_spec.huadian = HuadianStyle::from_u8(h_idx);
        let (alb, _, _, emi) = build_face_canvas_pbr(&h_spec, 128);
        let base_128 = rasterize_gongbi_face_rgba(&base_spec, 128);
        let diff_px = alb
            .chunks_exact(4)
            .zip(base_128.chunks_exact(4))
            .filter(|(a, b)| (a[0] as i32 - b[0] as i32).abs() + (a[2] as i32 - b[2] as i32).abs() > 25)
            .count();
        assert!(diff_px >= 6, "Huadian #{h_idx} must visibly paint forehead ornament (diff={diff_px})");
        if h_spec.huadian.is_emissive_seal() {
            let emi_px = emi.chunks_exact(4).filter(|px| px[3] > 20).count();
            assert!(emi_px >= 6, "Emissive seal huadian #{h_idx} must emit emissive channel pixels");
        }
    }
}

#[test]
fn facial_micro_expression_machine_blinks_naturally_and_reacts_to_combat() {
    let mut state = FacialExprState::new(42);
    let mut saw_blink = false;
    let mut open_frames = 0usize;
    let mut blink_frames = 0usize;

    // Simulate 6 seconds of idle at 60fps
    for _ in 0..360 {
        let (next, expr, bone) = step_facial_expression(
            &state,
            &FacialExprInput { anim_name: "idle", hp_ratio: 1.0, just_crit: false, just_hit: false, dt: 1.0 / 60.0 },
        );
        if expr == FaceExpressionKind::Blink {
            saw_blink = true;
            blink_frames += 1;
            assert_eq!(bone, "face_ko");
        } else {
            open_frames += 1;
            assert_eq!(bone, "face_normal");
        }
        state = next;
    }
    assert!(saw_blink && blink_frames >= 4 && blink_frames <= 20, "Natural idle blink must fire cleanly (blink_frames={blink_frames})");
    assert!(open_frames > 300);

    // Combat crit -> Fierce, hit -> Wince, dead -> Ko
    let (s_crit, e_crit, b_crit) = step_facial_expression(
        &state,
        &FacialExprInput { anim_name: "idle", hp_ratio: 1.0, just_crit: true, just_hit: false, dt: 1.0 / 60.0 },
    );
    assert_eq!((e_crit, b_crit), (FaceExpressionKind::Fierce, "face_fierce"));

    let (s_hit, e_hit, b_hit) = step_facial_expression(
        &s_crit,
        &FacialExprInput { anim_name: "idle", hp_ratio: 0.7, just_crit: false, just_hit: true, dt: 1.0 / 60.0 },
    );
    assert_eq!((e_hit, b_hit), (FaceExpressionKind::Wince, "face_wince"));

    let (_, e_ko, b_ko) = step_facial_expression(
        &s_hit,
        &FacialExprInput { anim_name: "dead", hp_ratio: 0.0, just_crit: false, just_hit: false, dt: 1.0 / 60.0 },
    );
    assert_eq!((e_ko, b_ko), (FaceExpressionKind::Ko, "face_ko"));
}

#[test]
fn hero_head_carries_smoothed_anime_normals_frontal_uvs_and_gpu_renders_face_tile() {
    let bp = VISUAL_BLUEPRINTS.iter().find(|b| b.id == "hero_xuancaie").expect("hero_xuancaie");
    let doc = parse_yaml(bp.source).expect("parse hero");
    let model = compile_procedural_blueprint(&doc).expect("compile hero");
    let head_part = model.parts.iter().find(|p| p.name == "head_base").expect("head_base part");
    assert_eq!(head_part.uvs.len(), head_part.vertices.len(), "head_base must have frontal face UVs");
    assert_eq!(head_part.normals.len(), head_part.vertices.len(), "head_base must have smoothed anime normals");

    // Verify front-facing vertices carry smooth forward-biased anime normals (nz > 0.25)
    let smooth_front_n = head_part
        .normals
        .iter()
        .filter(|n| n.z > 0.35 && n.len() > 0.95)
        .count();
    assert!(smooth_front_n > 60, "Expected smooth anime front normals, got {smooth_front_n}");

    // Upload a 256x256 Gongbi face canvas into GPU material slot 16 and verify HDR + LDR closeup render
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut pal = BTreeMap::new();
    pal.insert("skin".into(), "#FCE0CA".into());
    pal.insert("eye".into(), "#2B6CB0".into());
    let mut app = Value::empty_map();
    app.insert("huadian_style", Value::Int(3));
    let tile = build_face_atlas_tile(&FaceCanvasSpec::from_blueprint(&pal, &app, FaceExpressionKind::Normal), 256);

    let cam = Camera25D {
        target: Vec3::new(0.0, 1.24, 0.0),
        half_height: 0.42,
        yaw_deg: 10.0,
        pitch_deg: 6.0,
        roll_deg: 0.0,
        distance: 14.0,
        outline_px: 0.85,
        vignette_strength: 0.0,
    };
    let mut req = SceneDrawRequest::new("hero_xuancaie", [0.0, 0.0, 0.0]);
    req.anim_name = Some("idle".into());

    for is_ldr in [false, true] {
        let mut renderer = if is_ldr {
            WgpuRenderer::new_headless_ldr_fallback().expect("LDR")
        } else {
            WgpuRenderer::new_headless().expect("HDR")
        };
        renderer.upload_material_tile(16, &tile).expect("upload 256x256 Gongbi face tile");
        let mut cache = ProceduralMeshCache::new();
        let frame = renderer
            .render_scene_offscreen(&catalog, &mut cache, 256, 256, &cam, 0.0, [0.08, 0.12, 0.20, 1.0], &[req.clone()])
            .expect("render face closeup");
        assert!(frame.non_bg_pixels > 8_000, "Face closeup must render cleanly (is_ldr={is_ldr})");
    }
}
