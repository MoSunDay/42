//! Integration tests for TODO #3: Pure-Rust Declarative 3D Modeling Graph Engine (`mesh_graph`).

use xianforge_core::builders::compile_procedural_blueprint;
use xianforge_core::core::data::parse_yaml;
use xianforge_core::mesh_graph::{
    compile_mesh_graph_with_variant, compile_mesh_graph_yaml,
    modifiers::{
        apply_bend, apply_bevel, apply_ffd, apply_linear_array, apply_mirror, apply_radial_array,
        apply_subdiv, apply_taper, apply_twist,
    },
    organic_prims::{
        make_flow_ribbon, make_loft, make_profile_2d, make_sdf_blend, make_sweep, LoftRing, SdfOp,
        SdfPrim, SdfShape,
    },
};
use xianforge_core::core::math3d::Vec3;

const PAVILION_YAML: &str = include_str!("../../../assets/mesh_graphs/demo_hex_pavilion.yaml");
const SWORD_YAML: &str = include_str!("../../../assets/mesh_graphs/demo_qingfeng_sword.yaml");
const LANTERN_YAML: &str = include_str!("../../../assets/mesh_graphs/demo_palace_lantern.yaml");

fn assert_mesh_quality(label: &str, model: &xianforge_core::AssetModel) {
    assert!(!model.parts.is_empty(), "{label}: must produce at least 1 mesh part");
    let mut total_tris = 0usize;
    for part in &model.parts {
        assert!(!part.vertices.is_empty(), "{label}/{}: empty vertices", part.name);
        assert!(!part.faces.is_empty(), "{label}/{}: empty faces", part.name);
        assert_eq!(part.uvs.len(), part.vertices.len(), "{label}/{}: UV count mismatch", part.name);
        assert_eq!(part.tangents.len(), part.vertices.len(), "{label}/{}: tangent count mismatch", part.name);
        assert_eq!(part.normals.len(), part.vertices.len(), "{label}/{}: normal count mismatch", part.name);
        for (&v, (&n, &t)) in part.vertices.iter().zip(part.normals.iter().zip(&part.tangents)) {
            assert!(v.x.is_finite() && v.y.is_finite() && v.z.is_finite());
            assert!(n.x.is_finite() && n.len() > 0.5, "{label}/{}: invalid normal", part.name);
            let tv = Vec3::new(t[0], t[1], t[2]);
            assert!(tv.x.is_finite() && tv.len() > 0.5, "{label}/{}: invalid tangent", part.name);
        }
        let mut valid_tris = 0usize;
        for &[a, b, c] in &part.faces {
            assert!((a as usize) < part.vertices.len());
            assert!((b as usize) < part.vertices.len());
            assert!((c as usize) < part.vertices.len());
            let area2 = (part.vertices[b as usize] - part.vertices[a as usize])
                .cross(part.vertices[c as usize] - part.vertices[a as usize])
                .len();
            if area2 > 1e-8 {
                valid_tris += 1;
            }
        }
        assert!(valid_tris > 0, "{label}/{}: all triangles degenerate", part.name);
        total_tris += part.faces.len();
    }
    assert!(total_tris >= 40, "{label}: expected rich geometry (>=40 tris), got {total_tris}");
}

#[test]
fn three_pure_yaml_showcase_assets_compile_with_zero_rust_hardcoding() {
    for (label, yaml) in [
        ("pavilion", PAVILION_YAML),
        ("sword", SWORD_YAML),
        ("lantern", LANTERN_YAML),
    ] {
        let bp = parse_yaml(yaml).expect("parse showcase yaml");
        let model = compile_procedural_blueprint(&bp).expect("compile via unified entry");
        assert_mesh_quality(label, &model);
    }

    // Verify pavilion socket + mixin + variant override worked cleanly
    let pav_bp = parse_yaml(PAVILION_YAML).unwrap();
    let pav_default = compile_mesh_graph_with_variant(&pav_bp, None).unwrap();
    let pav_crimson = compile_mesh_graph_with_variant(&pav_bp, Some("crimson_dawn")).unwrap();
    assert!(pav_default.parts.iter().any(|p| p.name == "eave_lantern_drop"));
    let roof_def = pav_default.parts.iter().find(|p| p.name == "roof_canopy").unwrap();
    let roof_red = pav_crimson.parts.iter().find(|p| p.name == "roof_canopy").unwrap();
    assert_eq!(roof_def.material.texture_slot, 1);
    assert!(roof_red.colors[0].x > roof_def.colors[0].x + 0.15, "variant palette must override roof color");
}

#[test]
fn all_organic_primitives_and_modifiers_preserve_valid_geometry() {
    let prof = make_profile_2d("star", 5, 0.5);
    let lofted = make_loft(
        &[
            LoftRing { center: Vec3::new(0.0, 0.0, 0.0), rx: 0.3, rz: 0.3, twist_deg: 0.0 },
            LoftRing { center: Vec3::new(0.0, 0.5, 0.0), rx: 0.4, rz: 0.4, twist_deg: 20.0 },
            LoftRing { center: Vec3::new(0.0, 1.0, 0.0), rx: 0.15, rz: 0.15, twist_deg: 40.0 },
        ],
        &prof,
        true,
        true,
    );
    assert!(!lofted.faces.is_empty() && lofted.uvs.len() == lofted.verts.len());

    let swept = make_sweep(
        &[Vec3::ZERO, Vec3::new(0.0, 0.4, 0.2), Vec3::new(0.3, 0.8, 0.0)],
        &make_profile_2d("diamond", 4, 0.5),
        &[0.12, 0.08, 0.03],
        4,
        true,
    );
    assert!(!swept.faces.is_empty());

    let rib = make_flow_ribbon(
        &[Vec3::ZERO, Vec3::new(0.1, -0.3, 0.1), Vec3::new(-0.1, -0.6, 0.0)],
        &[0.05, 0.12, 0.03],
        4,
        0.02,
    );
    assert!(!rib.faces.is_empty());

    let sdf = make_sdf_blend(
        &[
            SdfPrim { shape: SdfShape::Sphere { center: Vec3::ZERO, radius: 0.25 }, op: SdfOp::SmoothUnion, smooth_k: 0.06 },
            SdfPrim { shape: SdfShape::Sphere { center: Vec3::new(0.22, 0.0, 0.0), radius: 0.20 }, op: SdfOp::SmoothUnion, smooth_k: 0.06 },
            SdfPrim { shape: SdfShape::Sphere { center: Vec3::new(0.0, 0.22, 0.0), radius: 0.10 }, op: SdfOp::SmoothSub, smooth_k: 0.03 },
        ],
        12,
    );
    assert!(sdf.faces.len() > 20, "SDF smooth blend must extract manifold triangles");

    // Exercise all 9 modifiers sequentially/independently
    let m_sub = apply_subdiv(lofted.clone(), 1, 0.25);
    assert_eq!(m_sub.faces.len(), lofted.faces.len() * 4);
    let m_bev = apply_bevel(lofted.clone(), 0.15);
    assert_eq!(m_bev.faces.len(), lofted.faces.len() * 4);
    let m_mir = apply_mirror(apply_taper(lofted.clone(), "y", 1.0, 0.4), "x");
    assert_eq!(m_mir.faces.len(), lofted.faces.len() * 2);
    let m_rad = apply_radial_array(apply_bend(lofted.clone(), "x", 25.0), 6, 0.5, 360.0);
    assert_eq!(m_rad.faces.len(), lofted.faces.len() * 6);
    let m_lin = apply_linear_array(apply_ffd(apply_twist(lofted.clone(), "y", 45.0), 0.9, 1.2, 0.8, [0.05, 0.0]), 3, [0.5, 0.0, 0.0]);
    assert_eq!(m_lin.faces.len(), lofted.faces.len() * 3);
}

#[test]
fn invalid_mesh_graph_references_are_rejected_cleanly() {
    let bad_socket = r#"
id: bad_s
category: scene
mesh_graph:
  nodes:
    - { id: a, attach_to: missing_socket, op: box }
"#;
    assert!(compile_mesh_graph_yaml(bad_socket).unwrap_err().contains("unknown socket"));

    let bad_mixin = r#"
id: bad_m
category: scene
mesh_graph:
  nodes:
    - { id: a, use_mixin: missing_mixin }
"#;
    assert!(compile_mesh_graph_yaml(bad_mixin).unwrap_err().contains("unknown mixin"));

    let bad_op = r#"
id: bad_o
category: scene
mesh_graph:
  nodes:
    - { id: a, op: hyper_fractal_tesseract }
"#;
    assert!(compile_mesh_graph_yaml(bad_op).unwrap_err().contains("unsupported mesh_graph op"));

    let pav_bp = parse_yaml(PAVILION_YAML).unwrap();
    assert!(compile_mesh_graph_with_variant(&pav_bp, Some("nonexistent")).unwrap_err().contains("Unknown mesh_graph variant"));
}
