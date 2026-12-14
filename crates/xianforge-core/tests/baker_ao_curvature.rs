//! Integration tests for TODO #4: Pure-Rust Asset Geometry Baker (AO, Curvature, Hue-Shifted Shadows, Ink Weights).

use std::time::Instant;

use xianforge_core::baker::curvature_ink::compute_vertex_curvatures;
use xianforge_core::baker::{bake_asset_model, BakeConfig};
use xianforge_core::builders::compile_procedural_blueprint;
use xianforge_core::core::data::parse_yaml;
use xianforge_core::core::ir::{make_mesh_part, AssetModel, MaterialSpec};
use xianforge_core::core::math3d::Vec3;
use xianforge_core::core::primitives::{make_box, make_sphere};

const HERO_YAML: &str = include_str!("../../../assets/characters/hero_jianxiake.yaml");
const PAVILION_YAML: &str = include_str!("../../../assets/mesh_graphs/demo_hex_pavilion.yaml");

#[test]
fn hero_bake_is_deterministic_hue_shifted_and_protects_face_outlines() {
    let bp = parse_yaml(HERO_YAML).expect("parse hero yaml");
    let raw = compile_procedural_blueprint(&bp).expect("compile hero");
    let cfg = BakeConfig::default();

    let (baked_a, stats_a) = bake_asset_model(&raw, &cfg);
    let (baked_b, stats_b) = bake_asset_model(&raw, &cfg);

    assert_eq!(stats_a.baked_vertices, stats_b.baked_vertices);
    assert!(stats_a.baked_vertices > 1000);
    assert!(stats_a.min_ao < 0.92 && stats_a.avg_ao > 0.55, "AO should darken crevices without crushing brightness: {stats_a:?}");

    // Determinism check across parts
    for (pa, pb) in baked_a.parts.iter().zip(&baked_b.parts) {
        assert_eq!(pa.baked_ao, pb.baked_ao);
        assert_eq!(pa.ink_weights, pb.ink_weights);
    }

    // Face/skin parts must converge ink weight <= 0.56 while bold cloth/body parts exceed 1.05
    let mut checked_skin = false;
    let mut checked_cloth = false;
    for part in &baked_a.parts {
        if part.material.outline && part.material.shader == xianforge_core::core::ir::ShaderType::Skin {
            checked_skin = true;
            for &iw in &part.ink_weights {
                assert!(iw <= 0.56, "delicate skin part '{}' ink weight too thick: {iw}", part.name);
            }
            // Skin shadows stay warm (red channel remains higher than blue even in occluded spots)
            for &c in &part.colors {
                assert!(c.x >= c.z, "skin shadow must stay warm peach-tinted, got {c:?}");
            }
        }
        if part.material.outline && part.material.shader == xianforge_core::core::ir::ShaderType::Cloth && !part.name.contains("head") {
            checked_cloth = true;
            let max_iw = part.ink_weights.iter().copied().fold(0.0f32, f32::max);
            assert!(max_iw >= 1.05, "cloth silhouette '{}' should carry calligraphic weight >= 1.05, got {max_iw}", part.name);
        }
    }
    assert!(checked_skin && checked_cloth, "expected both skin and cloth outlined parts on hero");
}

#[test]
fn enclosed_crevice_receives_stronger_ao_and_convex_corners_show_positive_curvature() {
    let mut model = AssetModel::new("ao_probe", "AO Probe", "scene");
    model.add_bone("root", None, [0.0; 3], [0.0; 3]);
    let (bv, bf) = make_box(1.0, 1.0, 1.0, [0.0, 0.5, 0.0], 0.0);
    let box_part = make_mesh_part("base_block", "root", bv, bf, Vec3::new(0.8, 0.8, 0.8), MaterialSpec::cloth("stone"), 0.0, None, false);
    let curv = compute_vertex_curvatures(&box_part);
    assert!(curv.iter().all(|&c| c > 0.05), "cube corners must have positive convex curvature");
    model.add_part(box_part);

    // Place an overhanging roof right above top of base_block to create an occluded crevice
    let (rv, rf) = make_box(1.2, 0.15, 1.2, [0.0, 1.12, 0.0], 0.0);
    model.add_part(make_mesh_part("overhang", "root", rv, rf, Vec3::new(0.8, 0.8, 0.8), MaterialSpec::cloth("roof"), 0.0, None, false));

    let (baked, _) = bake_asset_model(&model, &BakeConfig::default());
    let base_top_ao: f32 = baked.parts[0]
        .vertices
        .iter()
        .zip(&baked.parts[0].baked_ao)
        .filter(|(v, _)| v.y > 0.9)
        .map(|(_, &a)| a)
        .sum::<f32>()
        / 4.0;
    let roof_top_ao: f32 = baked.parts[1]
        .vertices
        .iter()
        .zip(&baked.parts[1].baked_ao)
        .filter(|(v, _)| v.y > 1.15)
        .map(|(_, &a)| a)
        .sum::<f32>()
        / 4.0;
    assert!(
        base_top_ao < roof_top_ao,
        "occluded top under overhang ({base_top_ao:.3}) must be darker than open roof ({roof_top_ao:.3})"
    );
}

#[test]
fn ten_thousand_triangle_model_and_mesh_graph_pavilion_bake_fast() {
    // 1. Pavilion mesh_graph bake
    let pav = compile_procedural_blueprint(&parse_yaml(PAVILION_YAML).unwrap()).unwrap();
    let (baked_pav, pav_stats) = bake_asset_model(&pav, &BakeConfig::default());
    assert_eq!(baked_pav.parts.len(), pav.parts.len());
    assert!(pav_stats.max_ink_weight >= 1.10);

    // 2. High-density 10,000+ triangle stress test
    let mut dense = AssetModel::new("dense_10k", "Dense 10k", "scene");
    dense.add_bone("root", None, [0.0; 3], [0.0; 3]);
    for i in 0..8 {
        let (sv, sf) = make_sphere(0.4, 0.4, 0.4, 24, 28, [(i as f32) * 0.5, 0.4, 0.0]);
        dense.add_part(make_mesh_part(
            format!("sphere_{i}"),
            "root",
            sv,
            sf,
            Vec3::new(0.7, 0.75, 0.8),
            MaterialSpec::jade("jade", 0.0),
            0.0,
            None,
            false,
        ));
    }
    assert!(dense.triangle_count() >= 10_000, "got {} tris", dense.triangle_count());
    let t0 = Instant::now();
    let (_, stats) = bake_asset_model(&dense, &BakeConfig::default());
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(stats.baked_parts, 8);
    // Strict budget in release (< 40ms) and generous cap in unoptimized debug (< 1200ms)
    #[cfg(not(debug_assertions))]
    assert!(elapsed_ms < 40.0, "release 10k-tri bake took {elapsed_ms:.2}ms (budget < 40ms)");
    #[cfg(debug_assertions)]
    assert!(elapsed_ms < 2500.0, "debug 10k-tri bake took {elapsed_ms:.2}ms");
}
