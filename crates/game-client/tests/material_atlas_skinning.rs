//! Integration tests for TODO #1: UV/tangent auto-generation, 4-bone smooth LBS skinning,
//! and multi-channel procedural GPU material atlas (HDR + WebGL2/LDR fallback).

use game_client::gpu::{
    GpuMaterialAtlas, MaterialAtlasCpu, MaterialTilePixels, WgpuRenderer,
};
use game_client::render_core::{
    compile_model_to_gpu_mesh, Camera25D, GpuVertex, SceneDrawRequest,
};
use game_client::AssetCatalog;
use xianforge_core::core::ir::{
    AnimationClip, AssetModel, BonePose, MaterialSpec, MeshPart, ShaderType,
};
use xianforge_core::core::math3d::Vec3;
use xianforge_core::core::uv_gen::{
    compute_vertex_tangents, generate_triplanar_uvs, pack_skin_joints, pack_skin_weights_unorm8,
    unpack_skin_joints, unpack_skin_weights_unorm8,
};

fn build_guofeng_brocade_tile(size: u32) -> MaterialTilePixels {
    let s = size.max(16);
    let n = (s * s) as usize;
    let mut albedo = Vec::with_capacity(n * 4);
    let mut normal = Vec::with_capacity(n * 4);
    let mut orm = Vec::with_capacity(n * 4);
    let mut emissive = Vec::with_capacity(n * 4);
    let fs = s as f32;
    for y in 0..s {
        let v = y as f32 / fs;
        for x in 0..s {
            let u = x as f32 / fs;
            let checker = (((u * 6.0).floor() as i32 + (v * 6.0).floor() as i32) & 1) == 0;
            let (r, g, b) = if checker { (240u8, 198u8, 92u8) } else { (42u8, 86u8, 152u8) };
            albedo.extend_from_slice(&[r, g, b, 255]);
            let nx = if checker { 164u8 } else { 92u8 };
            let ny = if checker { 156u8 } else { 100u8 };
            normal.extend_from_slice(&[nx, ny, 232, 255]);
            orm.extend_from_slice(&[if checker { 255 } else { 190 }, 165, if checker { 120 } else { 16 }, 255]);
            emissive.extend_from_slice(&[0, 0, 0, 0]);
        }
    }
    MaterialTilePixels {
        width: s,
        height: s,
        albedo_rgba: albedo,
        normal_rgba: normal,
        orm_rgba: orm,
        emissive_rgba: emissive,
    }
}

fn build_skinned_ribbon_model(asset_id: &str, texture_slot: u16) -> AssetModel {
    let mut model = AssetModel::new(asset_id, "Test Skinned Silk", "character");
    model.add_bone("root", None, [0.0, 0.0, 0.0], [0.0; 3]);
    model.add_bone("tip", Some("root"), [0.0, 1.0, 0.0], [0.0; 3]);

    let verts = vec![
        Vec3::new(-0.5, 0.0, 0.0),
        Vec3::new(0.5, 0.0, 0.0),
        Vec3::new(-0.5, 0.5, 0.0),
        Vec3::new(0.5, 0.5, 0.0),
        Vec3::new(-0.5, 1.0, 0.0),
        Vec3::new(0.5, 1.0, 0.0),
    ];
    let norms = vec![Vec3::new(0.0, 0.0, 1.0); 6];
    let uvs = vec![
        [0.0, 0.0], [1.0, 0.0],
        [0.0, 0.5], [1.0, 0.5],
        [0.0, 1.0], [1.0, 1.0],
    ];
    let faces = vec![[0, 1, 3], [0, 3, 2], [2, 3, 5], [2, 5, 4]];
    let tangents = compute_vertex_tangents(&verts, &norms, &uvs, &faces);
    let mat = MaterialSpec {
        name: "silk_brocade".into(),
        shader: ShaderType::Cloth,
        roughness: 0.42,
        texture_slot,
        uv_scale: [1.0, 1.0],
        ..Default::default()
    };
    let part = MeshPart {
        name: "silk_strip".into(),
        bone: "root".into(),
        vertices: verts,
        faces,
        normals: norms,
        colors: vec![Vec3::ONE; 6],
        uvs,
        tangents,
        skin_joints: vec![[0, 1, 0, 0]; 6],
        skin_weights: vec![
            [1.0, 0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0, 0.0],
            [0.5, 0.5, 0.0, 0.0],
            [0.5, 0.5, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
        ],
        baked_ao: Vec::new(),
        ink_weights: Vec::new(),
        material: mat,
        visible_anims: None,
        visible_phase: None,
    };
    model.add_part(part);

    let mut bent_pose = std::collections::BTreeMap::new();
    bent_pose.insert(
        "tip".to_string(),
        BonePose { pos: [0.45, 0.0, 0.0], rot: [0.0, 0.0, -25.0], scale: [1.0; 3] },
    );
    model.animations.insert(
        "wave".to_string(),
        AnimationClip::new("wave", 12, true, vec![bent_pose]),
    );
    model
}

#[test]
fn gpu_vertex_stride_and_4bone_compilation_contract() {
    assert_eq!(GpuVertex::STRIDE, 96);
    let model = build_skinned_ribbon_model("test_skinned_silk", 1);
    let compiled = compile_model_to_gpu_mesh(&model);
    assert_eq!(compiled.opaque_vertices.len(), 6);

    // Mid-strip vertex (idx 2) should pack [0, 1, 0, 0] with ~50/50 weights and slot 1 in high 16 bits
    let mid = compiled.opaque_vertices[2];
    assert_eq!((mid.flags_and_bone >> 16) & 0xFFFF, 1);
    assert_eq!(unpack_skin_joints(mid.skin_joints), [0, 1, 0, 0]);
    let w = unpack_skin_weights_unorm8(mid.skin_weights);
    assert!((w[0] - 0.5).abs() < 0.02 && (w[1] - 0.5).abs() < 0.02);
    assert!((mid.uv[0] - 0.0).abs() < 1e-5 && (mid.uv[1] - 0.5).abs() < 1e-5);

    // Verify CPU 4-bone posed_parts smoothly blends mid vertex halfway between root & tip
    let posed = model.posed_parts(Some("wave"), 0);
    assert_eq!(posed.len(), 1);
    let base_x = posed[0].vertices[0].x;
    let mid_x = posed[0].vertices[2].x;
    let tip_x = posed[0].vertices[4].x;
    assert!(mid_x > base_x + 0.05 && tip_x > mid_x + 0.05);

    // Verify helper roundtrips
    let tri = generate_triplanar_uvs(&model.parts[0].vertices, &model.parts[0].normals, 1.0);
    assert_eq!(tri.len(), 6);
    assert_eq!(unpack_skin_joints(pack_skin_joints([3, 12, 24, 31])), [3, 12, 24, 31]);
    let _ = pack_skin_weights_unorm8([0.6, 0.25, 0.1, 0.05]);
    let _ = std::any::type_name::<GpuMaterialAtlas>();
}

#[test]
fn headless_gpu_renders_material_atlas_and_ldr_fallback_cleanly() {
    let tile = build_guofeng_brocade_tile(64);
    let mut cpu_check = MaterialAtlasCpu::default_guofeng();
    cpu_check.upsert_slot(1, &tile).expect("slot 1 valid");
    assert_eq!(cpu_check.active_slots, 1);

    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let untextured = std::sync::Arc::new(compile_model_to_gpu_mesh(&build_skinned_ribbon_model("__dyn_plain", 0)));
    let textured = std::sync::Arc::new(compile_model_to_gpu_mesh(&build_skinned_ribbon_model("__dyn_tex", 1)));

    let cam = Camera25D {
        target: Vec3::new(0.0, 0.5, 0.0),
        half_height: 1.2,
        yaw_deg: 0.0,
        pitch_deg: 0.0,
        roll_deg: 0.0,
        distance: 6.0,
        outline_px: 1.0,
        vignette_strength: 0.0,
    };

    for is_ldr in [false, true] {
        let mut renderer = if is_ldr {
            WgpuRenderer::new_headless_ldr_fallback().expect("headless LDR renderer")
        } else {
            WgpuRenderer::new_headless().expect("headless HDR renderer")
        };
        renderer.upload_material_tile(1, &tile).expect("upload slot 1");
        assert_eq!(renderer.material_atlas_active_slots(), 1);
        let mut mesh_cache = game_client::render_core::ProceduralMeshCache::new();

        let mut req_plain = SceneDrawRequest::new("__dyn_plain", [0.0, 0.0, 0.0]);
        req_plain.cast_shadow = false;
        req_plain.dynamic_mesh = Some(untextured.clone());
        let f_plain = renderer
            .render_scene_offscreen(&catalog, &mut mesh_cache, 128, 128, &cam, 0.0, [0.05, 0.06, 0.1, 1.0], &[req_plain])
            .expect("render untextured");

        let mut req_tex = SceneDrawRequest::new("__dyn_tex", [0.0, 0.0, 0.0]);
        req_tex.cast_shadow = false;
        req_tex.dynamic_mesh = Some(textured.clone());
        let f_tex = renderer
            .render_scene_offscreen(&catalog, &mut mesh_cache, 128, 128, &cam, 0.0, [0.05, 0.06, 0.1, 1.0], &[req_tex])
            .expect("render textured");

        assert!(f_plain.non_bg_pixels > 400, "plain mesh must be visible");
        assert!(f_tex.non_bg_pixels > 400, "textured mesh must be visible");
        let diff_px = f_plain
            .rgba
            .chunks_exact(4)
            .zip(f_tex.rgba.chunks_exact(4))
            .filter(|(a, b)| {
                (a[0] as i32 - b[0] as i32).abs()
                    + (a[1] as i32 - b[1] as i32).abs()
                    + (a[2] as i32 - b[2] as i32).abs()
                    > 24
            })
            .count();
        assert!(
            diff_px > 200,
            "material atlas sampling (is_ldr={is_ldr}) must visibly modulate surface pixels (got {diff_px})"
        );
    }
}
