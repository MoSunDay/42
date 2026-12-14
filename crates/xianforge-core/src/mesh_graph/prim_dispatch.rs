//! Primitive & material spec YAML dispatchers for `mesh_graph`.

use crate::core::data::Value;
use crate::core::ir::{MaterialSpec, ShaderType};
use crate::core::math3d::Vec3;
use crate::core::primitives::{
    make_box, make_capsule, make_crystal, make_cylinder, make_lathe, make_sphere, make_torus,
};

use super::organic_prims::{
    make_flow_ribbon, make_loft, make_profile_2d, make_sweep, LoftRing, RichMesh,
};
use super::sdf::{make_sdf_blend, SdfOp, SdfPrim, SdfShape};
use super::sockets::read_vec3_or_default;

pub(crate) fn parse_material_spec(node: &Value, nid: &str) -> MaterialSpec {
    let mv = node.get("material").cloned().unwrap_or_else(Value::empty_map);
    let slot = mv.get("texture_slot").and_then(Value::as_i64).unwrap_or(0).clamp(0, 65535) as u16;
    let uv_s = mv
        .get("uv_scale")
        .and_then(Value::as_seq)
        .filter(|s| s.len() >= 2)
        .map(|s| [s[0].as_f64().unwrap_or(1.0) as f32, s[1].as_f64().unwrap_or(1.0) as f32])
        .unwrap_or([1.0, 1.0]);
    MaterialSpec {
        name: format!("mg_{nid}"),
        shader: ShaderType::from_str(&mv.get_str("shader", "cloth")),
        metallic: mv.get_f32("metallic", 0.10),
        roughness: mv.get_f32("roughness", 0.50),
        emissive: mv.get_f32("emissive", 0.0),
        opacity: mv.get_f32("opacity", 1.0),
        unlit: mv.get_bool("unlit", false),
        outline: mv.get_bool("outline", true),
        double_sided: mv.get_bool("double_sided", false),
        texture_slot: slot,
        uv_scale: uv_s,
    }
}

pub(crate) fn build_primitive(op: &str, node: &Value, nid: &str) -> Result<RichMesh, String> {
    let p = node.get("params").unwrap_or(node);
    let mut mesh = match op {
        "box" => {
            let sz = read_vec3_or_default(p, "size", [0.4, 0.4, 0.4]);
            let (verts, faces) = make_box(sz[0], sz[1], sz[2], [0.0; 3], p.get_f32("bevel", 0.0));
            Ok(RichMesh { verts, faces, uvs: Vec::new() })
        }
        "sphere" | "ellipsoid" => {
            let r = if p.get("radii").is_some() {
                read_vec3_or_default(p, "radii", [0.25, 0.25, 0.25])
            } else if let Some(sv) = p.get("radius").and_then(Value::as_f64) {
                let s = sv as f32;
                [s, s, s]
            } else {
                read_vec3_or_default(p, "radius", [0.25, 0.25, 0.25])
            };
            let (verts, faces) = make_sphere(
                r[0], r[1], r[2],
                p.get_f32("rings", 10.0) as usize,
                p.get_f32("sectors", 14.0) as usize,
                [0.0; 3],
            );
            Ok(RichMesh { verts, faces, uvs: Vec::new() })
        }
        "cylinder" | "cone" => {
            let rb = p.get_f32("r_bot", p.get_f32("radius", 0.15));
            let rt = if op == "cone" { p.get_f32("r_top", 0.01) } else { p.get_f32("r_top", rb) };
            let (verts, faces) = make_cylinder(
                rb, rt, p.get_f32("height", 0.6), p.get_f32("sectors", 12.0) as usize,
                1.0, 0.0, true, true,
            );
            Ok(RichMesh { verts, faces, uvs: Vec::new() })
        }
        "capsule" => {
            let (verts, faces) = make_capsule(
                p.get_f32("radius", 0.12), p.get_f32("length", 0.6),
                p.get_f32("sectors", 12.0) as usize, 0.0, None,
            );
            Ok(RichMesh { verts, faces, uvs: Vec::new() })
        }
        "torus" => {
            let (verts, faces) = make_torus(
                p.get_f32("major_r", 0.3), p.get_f32("minor_r", 0.05),
                16, 8, [0.0; 3], p.get_bool("xy_plane", false),
            );
            Ok(RichMesh { verts, faces, uvs: Vec::new() })
        }
        "crystal" => {
            let (verts, faces) = make_crystal(
                p.get_f32("radius", 0.18), p.get_f32("height", 0.5),
                p.get_f32("sides", 6.0) as usize, [0.0; 3],
            );
            Ok(RichMesh { verts, faces, uvs: Vec::new() })
        }
        "lathe" => {
            let mut prof = Vec::new();
            if let Some(seq) = p.get("profile").and_then(Value::as_seq) {
                for item in seq {
                    if let Some(pair) = item.as_seq() {
                        if pair.len() >= 2 {
                            prof.push((
                                pair[0].as_f64().unwrap_or(0.1) as f32,
                                pair[1].as_f64().unwrap_or(0.0) as f32,
                            ));
                        }
                    }
                }
            }
            let (verts, faces) = make_lathe(
                &prof, p.get_f32("sectors", 12.0) as usize, 1.0,
                true, true, [0.0; 3], (0.0, std::f32::consts::TAU),
            );
            Ok(RichMesh { verts, faces, uvs: Vec::new() })
        }
        "loft" => {
            let prof = parse_profile(p);
            let mut rings = Vec::new();
            if let Some(seq) = p.get("rings").and_then(Value::as_seq) {
                for r in seq {
                    let y = r.get_f32("y", 0.0);
                    let rx = r.get_f32("rx", r.get_f32("r", 0.25));
                    let rz = r.get_f32("rz", rx);
                    let c = read_vec3_or_default(r, "center", [0.0, y, 0.0]);
                    rings.push(LoftRing {
                        center: Vec3::new(c[0], c[1], c[2]),
                        rx,
                        rz,
                        twist_deg: r.get_f32("twist_deg", 0.0),
                    });
                }
            }
            Ok(make_loft(&rings, &prof, p.get_bool("cap_bottom", true), p.get_bool("cap_top", true)))
        }
        "sweep" => {
            let path = parse_vec3_list(p, "path");
            let prof = parse_profile(p);
            let scales = parse_f32_list(p, "scales", &[0.08]);
            Ok(make_sweep(
                &path, &prof, &scales, p.get_f32("subdivisions", 4.0) as usize,
                p.get_bool("cap_ends", true),
            ))
        }
        "ribbon" => {
            let path = parse_vec3_list(p, "path");
            let widths = parse_f32_list(p, "widths", &[0.12]);
            Ok(make_flow_ribbon(
                &path, &widths, p.get_f32("subdivisions", 4.0) as usize,
                p.get_f32("thickness", 0.04),
            ))
        }
        "sdf_blend" => {
            let mut prims = Vec::new();
            let def_k = p.get_f32("smooth_k", 0.08);
            if let Some(seq) = p.get("prims").and_then(Value::as_seq) {
                for item in seq {
                    let kind = item.get_str("shape", "sphere").to_ascii_lowercase();
                    let sop = if item.get_str("op", "union").contains("sub") {
                        SdfOp::SmoothSub
                    } else {
                        SdfOp::SmoothUnion
                    };
                    let k = item.get_f32("k", def_k);
                    let shape = match kind.as_str() {
                        "capsule" => {
                            let a = read_vec3_or_default(item, "a", [0.0, 0.0, 0.0]);
                            let b = read_vec3_or_default(item, "b", [0.0, 0.3, 0.0]);
                            SdfShape::Capsule {
                                a: Vec3::new(a[0], a[1], a[2]),
                                b: Vec3::new(b[0], b[1], b[2]),
                                radius: item.get_f32("radius", 0.1),
                            }
                        }
                        "box" => {
                            let c = read_vec3_or_default(item, "center", [0.0; 3]);
                            let h = read_vec3_or_default(item, "half", [0.15, 0.15, 0.15]);
                            SdfShape::Box {
                                center: Vec3::new(c[0], c[1], c[2]),
                                half: Vec3::new(h[0], h[1], h[2]),
                                round: item.get_f32("round", 0.03),
                            }
                        }
                        _ => {
                            let c = read_vec3_or_default(item, "center", [0.0; 3]);
                            SdfShape::Sphere {
                                center: Vec3::new(c[0], c[1], c[2]),
                                radius: item.get_f32("radius", 0.2),
                            }
                        }
                    };
                    prims.push(SdfPrim { shape, op: sop, smooth_k: k });
                }
            }
            Ok(make_sdf_blend(&prims, p.get_f32("grid_res", 14.0) as usize))
        }
        other => Err(format!("Node '{nid}': unsupported mesh_graph op '{other}'")),
    }?;
    if p.get("center").is_some() {
        let c = read_vec3_or_default(p, "center", [0.0; 3]);
        let off = Vec3::new(c[0], c[1], c[2]);
        for v in &mut mesh.verts {
            *v = *v + off;
        }
    }
    Ok(mesh)
}

fn parse_profile(p: &Value) -> Vec<[f32; 2]> {
    if let Some(seq) = p.get("profile_2d").and_then(Value::as_seq) {
        let pts: Vec<[f32; 2]> = seq
            .iter()
            .filter_map(|v| v.as_seq().filter(|s| s.len() >= 2))
            .map(|s| [s[0].as_f64().unwrap_or(0.0) as f32, s[1].as_f64().unwrap_or(0.0) as f32])
            .collect();
        if pts.len() >= 3 {
            return pts;
        }
    }
    make_profile_2d(
        &p.get_str("shape", "circle"),
        p.get_f32("sides", 8.0) as usize,
        p.get_f32("inner_ratio", 0.5),
    )
}

fn parse_vec3_list(p: &Value, key: &str) -> Vec<Vec3> {
    p.get(key)
        .and_then(Value::as_seq)
        .map(|seq| {
            seq.iter()
                .filter_map(|v| v.as_seq().filter(|s| s.len() >= 3))
                .map(|s| {
                    Vec3::new(
                        s[0].as_f64().unwrap_or(0.0) as f32,
                        s[1].as_f64().unwrap_or(0.0) as f32,
                        s[2].as_f64().unwrap_or(0.0) as f32,
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_f32_list(p: &Value, key: &str, def: &[f32]) -> Vec<f32> {
    let out: Vec<f32> = p
        .get(key)
        .and_then(Value::as_seq)
        .map(|seq| seq.iter().filter_map(Value::as_f64).map(|x| x as f32).collect())
        .unwrap_or_default();
    if out.is_empty() { def.to_vec() } else { out }
}
