pub mod actors;
pub mod anims;
pub mod gear;
pub mod scene;
pub mod vfx;

pub use actors::{creature, face, humanoid, mounts};
pub use anims::{animations, creature_anims, poses};
pub use gear::{items, paperdoll, weapon_tiers, weapons};

use std::collections::BTreeMap;

use crate::core::anim_events::parse_anim_events;
use crate::core::data::Value;
use crate::core::ir::{make_mesh_part, AssetModel, MaterialSpec, ShaderType};
use crate::core::math3d::{transform_normal_mat3, Mat4, Vec3};
use crate::core::palette::hex_to_rgb;
use crate::core::primitives::{
    make_box, make_capsule, make_crystal, make_cylinder, make_lathe, make_ribbon, make_sphere,
    make_torus, make_tube, xform_verts,
};

pub fn compile_procedural_blueprint(bp: &Value) -> Result<AssetModel, String> {
    if bp.get("mesh_graph").is_some() {
        let mut model = crate::mesh_graph::compile_mesh_graph_blueprint(bp)?;
        apply_model_edits(&mut model, bp);
        if bp.get_bool("bake_geometry", true) {
            crate::baker::bake_asset_model_in_place(&mut model, &crate::baker::BakeConfig::default());
        }
        return Ok(model);
    }
    let cat = bp.get_str("category", "").to_lowercase();
    let mut model = match cat.as_str() {
        "character" | "npc" => humanoid::build_humanoid(bp),
        "creature" => creature::build_creature(bp),
        "mount" => mounts::build_mount(bp),
        "item" => items::build_item(bp)?,
        "scene" => scene::build_scene(bp)?,
        "vfx" => vfx::build_vfx(bp)?,
        _ => return Err(format!("Unsupported asset category '{cat}'")),
    };
    apply_model_edits(&mut model, bp);
    Ok(model)
}

fn read_vec3_or_scalar(spec: &Value, key: &str, default: [f32; 3]) -> [f32; 3] {
    let Some(v) = spec.get(key) else { return default; };
    if let Some(f) = v.as_f64() {
        let x = f as f32;
        return [x, x, x];
    }
    if let Some(seq) = v.as_seq() {
        if seq.len() >= 3 {
            return [
                seq[0].as_f64().unwrap_or(default[0] as f64) as f32,
                seq[1].as_f64().unwrap_or(default[1] as f64) as f32,
                seq[2].as_f64().unwrap_or(default[2] as f64) as f32,
            ];
        }
    }
    default
}

/// Apply direct declarative `bone_edits` and local-centroid-pivoted `part_edits` (scale/pos/rot/color/hidden).
pub fn apply_model_edits(model: &mut AssetModel, bp: &Value) {
    // 1. Bone-level group transforms (e.g. enlarge/shrink entire head, weapon_r, arm_l, hair_tail!)
    if let Some(bedits) = bp.get("bone_edits").and_then(|v| v.as_map()) {
        for (bname, spec) in bedits {
            if let Some(bone) = model.bones.get_mut(bname) {
                let dpos = read_vec3_or_scalar(spec, "pos", [0.0; 3]);
                let drot = read_vec3_or_scalar(spec, "rot", [0.0; 3]);
                let scl = read_vec3_or_scalar(spec, "scale", [1.0; 3]);
                bone.pivot[0] += dpos[0];
                bone.pivot[1] += dpos[1];
                bone.pivot[2] += dpos[2];
                bone.rest_rot[0] += drot[0];
                bone.rest_rot[1] += drot[1];
                bone.rest_rot[2] += drot[2];
                bone.rest_scale[0] *= scl[0].clamp(0.05, 5.0);
                bone.rest_scale[1] *= scl[1].clamp(0.05, 5.0);
                bone.rest_scale[2] *= scl[2].clamp(0.05, 5.0);
            }
        }
    }

    // 2. Per-part local-centroid-pivoted micro-edits (scale/pos/rot/color/hidden)
    if let Some(pedits) = bp.get("part_edits").and_then(|v| v.as_map()) {
        let mut hidden_names: Vec<(String, String)> = Vec::new();
        let palette = model.palette.clone();

        let mut kept_parts = Vec::with_capacity(model.parts.len());
        for mut part in std::mem::take(&mut model.parts) {
            if let Some((_, spec)) = pedits.iter().rev().find(|(k, _)| k == &part.name) {
                if spec.get_bool("hidden", false) {
                    hidden_names.push((part.name.clone(), part.bone.clone()));
                    continue;
                }
                let pos = read_vec3_or_scalar(spec, "pos", [0.0; 3]);
                let rot = read_vec3_or_scalar(spec, "rot", [0.0; 3]);
                let raw_scl = read_vec3_or_scalar(spec, "scale", [1.0; 3]);
                let scl = [
                    raw_scl[0].clamp(0.05, 5.0),
                    raw_scl[1].clamp(0.05, 5.0),
                    raw_scl[2].clamp(0.05, 5.0),
                ];

                let has_xform = (scl[0] - 1.0).abs() > 1e-4
                    || (scl[1] - 1.0).abs() > 1e-4
                    || (scl[2] - 1.0).abs() > 1e-4
                    || pos[0].abs() > 1e-5
                    || pos[1].abs() > 1e-5
                    || pos[2].abs() > 1e-5
                    || rot[0].abs() > 1e-4
                    || rot[1].abs() > 1e-4
                    || rot[2].abs() > 1e-4;

                if has_xform && !part.vertices.is_empty() {
                    // Pivot around THIS part's own local bounding-box center so scaling grows/shrinks in-place!
                    let mut mn = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
                    let mut mx = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
                    for &v in &part.vertices {
                        mn.x = mn.x.min(v.x); mn.y = mn.y.min(v.y); mn.z = mn.z.min(v.z);
                        mx.x = mx.x.max(v.x); mx.y = mx.y.max(v.y); mx.z = mx.z.max(v.z);
                    }
                    let center = (mn + mx) * 0.5;
                    let rs_mat = Mat4::trs([0.0; 3], rot, scl);
                    let nm = rs_mat.normal_matrix();
                    for v in &mut part.vertices {
                        let local = *v - center;
                        let moved = rs_mat.transform_point(local);
                        *v = center + moved + Vec3::new(pos[0], pos[1], pos[2]);
                    }
                    for n in &mut part.normals {
                        *n = transform_normal_mat3(*n, &nm);
                    }
                }

                if let Some(col_raw) = spec.get("color").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                    let hex_c = palette.get(col_raw).map(|s| s.as_str()).unwrap_or(col_raw);
                    let target_rgb = hex_to_rgb(hex_c);
                    // Preserve subtle vertical AO brightness gradient if vertices exist
                    let mut ymin = f32::INFINITY;
                    let mut ymax = f32::NEG_INFINITY;
                    for v in &part.vertices {
                        ymin = ymin.min(v.y);
                        ymax = ymax.max(v.y);
                    }
                    let span = (ymax - ymin).max(1e-5);
                    for (v, c) in part.vertices.iter().zip(part.colors.iter_mut()) {
                        let t = ((v.y - ymin) / span).clamp(0.0, 1.0);
                        let ao = 0.88 + 0.12 * t;
                        *c = (target_rgb * ao).clamp01();
                    }
                }
            }
            kept_parts.push(part);
        }
        model.parts = kept_parts;
        model.hidden_parts = hidden_names;
    }

    // 3. Declarative animation keyframe & event marker overrides (`anim_overrides.<clip>`)
    apply_anim_overrides(model, bp);
}

/// Apply declarative `anim_overrides.<clip>.{events, keyframes}` onto compiled animation clips.
pub fn apply_anim_overrides(model: &mut AssetModel, bp: &Value) {
    let Some(overrides) = bp.get("anim_overrides").and_then(|v| v.as_map()) else {
        return;
    };
    for (clip_name, spec) in overrides {
        let Some(clip) = model.animations.get_mut(clip_name) else {
            continue;
        };
        if let Some(ev_val) = spec.get("events") {
            if let Ok(events) = parse_anim_events(ev_val) {
                clip.events = events;
            }
        }
        if let Some(kfs) = spec.get("keyframes").and_then(|v| v.as_map()) {
            for (frame_key, bones_val) in kfs {
                let Ok(fi) = frame_key.parse::<usize>() else {
                    continue;
                };
                if fi >= clip.frame_poses.len() {
                    continue;
                }
                let Some(bone_map) = bones_val.as_map() else {
                    continue;
                };
                let frame_pose = &mut clip.frame_poses[fi];
                for (bname, bspec) in bone_map {
                    if !model.bones.contains_key(bname) {
                        continue;
                    }
                    let dpos = read_vec3_or_scalar(bspec, "pos", [0.0; 3]);
                    let drot = read_vec3_or_scalar(bspec, "rot", [0.0; 3]);
                    let dscl = read_vec3_or_scalar(bspec, "scale", [1.0; 3]);
                    let entry = frame_pose.entry(bname.clone()).or_default();
                    entry.pos[0] += dpos[0];
                    entry.pos[1] += dpos[1];
                    entry.pos[2] += dpos[2];
                    entry.rot[0] += drot[0];
                    entry.rot[1] += drot[1];
                    entry.rot[2] += drot[2];
                    entry.scale[0] *= dscl[0].clamp(0.05, 5.0);
                    entry.scale[1] *= dscl[1].clamp(0.05, 5.0);
                    entry.scale[2] *= dscl[2].clamp(0.05, 5.0);
                }
            }
        }
    }
}

pub fn append_extra_parts(model: &mut AssetModel, bp: &Value, palette: &BTreeMap<String, String>) {
    let Some(list) = bp.get("extra_parts").and_then(|v| v.as_seq()) else { return; };
    for (idx, spec) in list.iter().enumerate() {
        let name = spec.get_str("name", &format!("extra_{idx}"));
        let bone = spec.get_str("bone", "root");
        let prim = spec.get_str("primitive", "sphere").to_lowercase();
        let params = spec.get("params").cloned().unwrap_or_else(Value::empty_map);

        let (raw_v, f) = match prim.as_str() {
            "sphere" => {
                let r = params.get_f32("r", 0.1);
                make_sphere(params.get_f32("rx", r), params.get_f32("ry", r), params.get_f32("rz", r), 12, 16, [0.0; 3])
            }
            "box" => make_box(params.get_f32("sx", 0.15), params.get_f32("sy", 0.15), params.get_f32("sz", 0.15), [0.0; 3], params.get_f32("bevel", 0.01)),
            "cylinder" => make_cylinder(params.get_f32("r_bottom", 0.08), params.get_f32("r_top", 0.08), params.get_f32("height", 0.2), 14, 1.0, 0.0, true, true),
            "capsule" => make_capsule(params.get_f32("radius", 0.06), params.get_f32("length", 0.25), 12, 0.0, None),
            "torus" => make_torus(params.get_f32("major_r", 0.18), params.get_f32("minor_r", 0.03), 22, 8, [0.0; 3], params.get_str("plane", "xz") == "xy"),
            "crystal" => make_crystal(params.get_f32("radius", 0.09), params.get_f32("height", 0.24), params.get_i64("sides", 6) as usize, [0.0; 3]),
            "lathe" => {
                let mut prof = Vec::new();
                if let Some(seq) = params.get("profile").and_then(|v| v.as_seq()) {
                    for pt in seq {
                        if let Some(arr) = pt.as_seq() {
                            if arr.len() >= 2 {
                                prof.push((arr[0].as_f64().unwrap_or(0.08) as f32, arr[1].as_f64().unwrap_or(0.0) as f32));
                            }
                        }
                    }
                }
                if prof.len() < 2 {
                    prof = vec![(0.08, 0.0), (0.10, 0.15), (0.04, 0.25)];
                }
                make_lathe(&prof, 16, 1.0, true, true, [0.0; 3], (0.0, std::f32::consts::TAU))
            }
            "tube" | "ribbon" => {
                let mut pts = Vec::new();
                if let Some(seq) = params.get("points").and_then(|v| v.as_seq()) {
                    for pt in seq {
                        if let Some(arr) = pt.as_seq() {
                            if arr.len() >= 3 {
                                pts.push(Vec3::new(arr[0].as_f64().unwrap_or(0.0) as f32, arr[1].as_f64().unwrap_or(0.0) as f32, arr[2].as_f64().unwrap_or(0.0) as f32));
                            }
                        }
                    }
                }
                if pts.len() < 2 {
                    pts = vec![Vec3::ZERO, Vec3::new(0.0, 0.2, 0.08), Vec3::new(0.0, 0.35, 0.0)];
                }
                if prim == "ribbon" {
                    make_ribbon(&pts, &[params.get_f32("widths", 0.045)], 0.008, 4)
                } else {
                    make_tube(&pts, &[params.get_f32("radii", 0.03)], 8, 4, 1.0, true)
                }
            }
            _ => continue,
        };

        let read_v3 = |k: &str, def: [f32; 3]| -> [f32; 3] {
            if let Some(seq) = spec.get(k).and_then(|v| v.as_seq()) {
                if seq.len() >= 3 {
                    return [
                        seq[0].as_f64().unwrap_or(def[0] as f64) as f32,
                        seq[1].as_f64().unwrap_or(def[1] as f64) as f32,
                        seq[2].as_f64().unwrap_or(def[2] as f64) as f32,
                    ];
                }
            }
            def
        };
        let pos = read_v3("pos", [0.0; 3]);
        let rot = read_v3("rot", [0.0; 3]);
        let scl = read_v3("scale", [1.0; 3]);
        let v = xform_verts(raw_v, pos, rot, scl);

        let raw_col = spec.get_str("color", "accent");
        let hex_c = palette.get(&raw_col).map(|s| s.as_str()).unwrap_or(&raw_col);
        let mat_v = spec.get("material").cloned().unwrap_or_else(Value::empty_map);
        let mat = MaterialSpec {
            name: format!("extra_{name}"),
            shader: ShaderType::from_str(&mat_v.get_str("shader", "cloth")),
            metallic: mat_v.get_f32("metallic", 0.1),
            roughness: mat_v.get_f32("roughness", 0.45),
            emissive: mat_v.get_f32("emissive", 0.0),
            opacity: mat_v.get_f32("opacity", 1.0),
            unlit: mat_v.get_bool("unlit", false),
            outline: mat_v.get_bool("outline", true),
            double_sided: mat_v.get_bool("double_sided", false),
            texture_slot: mat_v.get_f32("texture_slot", 0.0).max(0.0) as u16,
            uv_scale: [
                mat_v.get_f32("uv_scale_u", 1.0),
                mat_v.get_f32("uv_scale_v", 1.0),
            ],
        };
        model.add_part(make_mesh_part(name, bone, v, f, hex_to_rgb(hex_c), mat, 0.12, None, matches!(prim.as_str(), "box" | "crystal")));
    }
}
