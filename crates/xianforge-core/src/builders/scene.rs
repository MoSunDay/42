//! Parametric 3D 2.5D Scene Architecture, Trees, Props & Isometric Ground Tiles builder.

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use crate::core::data::Value;
use crate::core::ir::{make_mesh_part, AnimationClip, AssetModel, BonePose, MaterialSpec, ShaderType};
use crate::core::math3d::Vec3;
use crate::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};
use crate::core::primitives::{
    make_box, make_crystal, make_cylinder, make_extruded_polygon, make_lathe, make_sphere,
    make_torus, make_tube, xform_verts,
};

use super::append_extra_parts;

fn build_scene_animations(stype: &str, requested: &[String]) -> BTreeMap<String, AnimationClip> {
    let mut clips = BTreeMap::new();
    for name in requested {
        if name == "idle" {
            let n = 6;
            let mut poses = Vec::with_capacity(n);
            for i in 0..n {
                let a = TAU * (i as f32 / n as f32);
                let (s, c) = a.sin_cos();
                let mut m = BTreeMap::new();
                match stype {
                    "portal" => {
                        m.insert("ring_outer".into(), BonePose::rot(0.0, i as f32 * 60.0, 0.0));
                        m.insert("ring_inner".into(), BonePose::rot(0.0, -(i as f32) * 60.0, 0.0));
                        m.insert("core_crystal".into(), BonePose { pos: [0.0, 0.08 * s, 0.0], rot: [0.0, i as f32 * 60.0, 0.0], scale: [1.0; 3] });
                    }
                    "lantern_post" => {
                        m.insert("lantern".into(), BonePose::rot(5.0 * s, 0.0, 7.0 * c));
                    }
                    "peach_tree" | "pine_tree" | "bamboo_grove" => {
                        m.insert("canopy".into(), BonePose::rot(1.8 * s, 1.2 * c, 2.2 * s));
                    }
                    "guild_banner" => {
                        m.insert("banner_cloth".into(), BonePose::rot(3.0 * s, 9.0 * c, 4.0 * s));
                    }
                    "guild_statue" | "thunder_pillar" | "ice_altar" | "lava_altar" | "alchemy_furnace" => {
                        m.insert("prop_top".into(), BonePose { pos: [0.0, 0.03 * s, 0.0], rot: [0.0, i as f32 * 60.0, 0.0], scale: [1.0; 3] });
                    }
                    _ => {
                        m.insert("prop_top".into(), BonePose::pos(0.0, 0.01 * s, 0.0));
                    }
                }
                poses.push(m);
            }
            clips.insert("idle".into(), AnimationClip { name: "idle".into(), frames: n, fps: 6, loop_anim: true, frame_poses: poses });
        }
    }
    clips
}

pub fn build_scene(bp: &Value) -> Result<AssetModel, String> {
    let asset_id = bp.get_str("id", "scene_unknown");
    let name = bp.get_str("name", &asset_id);
    let cfg = bp.get("scene").cloned().unwrap_or_else(Value::empty_map);
    let stype = cfg.get_str("type", "pavilion").to_lowercase();

    let mut palette: BTreeMap<String, String> = [
        ("primary", "#B83A3A"),
        ("secondary", "#2E5B75"),
        ("accent", "#E8B94E"),
        ("stone", "#CBD5E1"),
        ("foliage", "#F59EBD"),
        ("glow", "#FF8C42"),
    ]
    .iter()
    .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
    .collect();
    if let Some(pm) = bp.get("palette").and_then(|v| v.as_map()) {
        for (k, v) in pm {
            if let Some(s) = v.as_str() {
                palette.insert(k.clone(), s.to_string());
            }
        }
    }

    let c_pri = hex_to_rgb(&palette["primary"]);
    let c_sec = hex_to_rgb(&palette["secondary"]);
    let c_acc = hex_to_rgb(&palette["accent"]);
    let c_stone = hex_to_rgb(&palette["stone"]);
    let c_fol = hex_to_rgb(&palette["foliage"]);
    let c_glow = hex_to_rgb(&palette["glow"]);

    let mat_stone = MaterialSpec { name: "stone".into(), shader: ShaderType::Cloth, roughness: 0.76, ..Default::default() };
    let mat_wood = MaterialSpec { name: "wood".into(), shader: ShaderType::Cloth, roughness: 0.64, ..Default::default() };
    let mat_roof = MaterialSpec { name: "roof_tile".into(), shader: ShaderType::Jade, metallic: 0.28, roughness: 0.30, ..Default::default() };
    let mat_gold = MaterialSpec::gold("gold");
    let mat_glow = MaterialSpec::glow("glow", 0.86, 1.0, false);

    let mut model = AssetModel::new(asset_id, name, "scene");
    model.description = bp.get_str("description", "");
    model.scene_type = stype.clone();
    model.palette = palette.clone();
    model.render_meta = bp.get("render").cloned().unwrap_or_else(Value::empty_map);
    model.add_bone("root", None, [0.0; 3], [0.0; 3]);
    model.add_bone("prop_top", Some("root"), [0.0; 3], [0.0; 3]);

    match stype.as_str() {
        "pavilion" => {
            let (v, f) = make_cylinder(0.86, 0.84, 0.14, 6, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("base_step1", "root", v, f, adjust_rgb(c_stone, 0.85), mat_stone.clone(), 0.0, None, true));
            let (v, f) = make_cylinder(0.76, 0.74, 0.12, 6, 1.0, 0.14, true, true);
            model.add_part(make_mesh_part("base_step2", "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));

            for i in 0..6 {
                let ang = (i as f32 * 60.0 + 30.0).to_radians();
                let (px, pz) = (0.56 * ang.cos(), 0.56 * ang.sin());
                let (v, f) = make_cylinder(0.048, 0.044, 0.88, 10, 1.0, 0.26, true, true);
                let v = xform_verts(v, [px, 0.0, pz], [0.0; 3], [1.0; 3]);
                model.add_part(make_mesh_part(format!("pillar_{i}"), "root", v, f, c_pri, mat_wood.clone(), 0.18, None, false));
                let (v, f) = make_cylinder(0.072, 0.060, 0.08, 8, 1.0, 0.26, true, true);
                let v = xform_verts(v, [px, 0.0, pz], [0.0; 3], [1.0; 3]);
                model.add_part(make_mesh_part(format!("plinth_{i}"), "root", v, f, c_stone, mat_stone.clone(), 0.0, None, false));
            }
            let (v, f) = make_cylinder(0.60, 0.62, 0.11, 6, 1.0, 1.06, true, true);
            model.add_part(make_mesh_part("frieze", "root", v, f, c_pri, mat_wood.clone(), 0.0, None, true));

            let roof1_prof = [(1.02, 1.15), (0.94, 1.11), (0.72, 1.24), (0.48, 1.44)];
            let (v, f) = make_lathe(&roof1_prof, 6, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("roof_lower", "root", v, f, c_sec, mat_roof.clone(), 0.22, None, true));

            let roof2_prof = [(0.68, 1.46), (0.62, 1.43), (0.40, 1.56), (0.14, 1.76), (0.02, 1.82)];
            let (v, f) = make_lathe(&roof2_prof, 6, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("roof_upper", "root", v, f, mix_rgb(c_sec, Vec3::ONE, 0.08), mat_roof.clone(), 0.0, None, true));

            let finial_prof = [(0.06, 1.80), (0.085, 1.86), (0.04, 1.94), (0.055, 2.00), (0.008, 2.12)];
            let (v, f) = make_lathe(&finial_prof, 12, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("roof_finial", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));

            let (v, f) = make_sphere(0.11, 0.14, 0.11, 10, 14, [0.0, 0.92, 0.0]);
            model.add_part(make_mesh_part("pavilion_lantern", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
        }

        "peach_tree" => {
            model.add_bone("canopy", Some("root"), [0.0, 0.85, 0.0], [0.0; 3]);
            let bark = hex_to_rgb(palette.get("secondary").map(|s| s.as_str()).unwrap_or("#5A3A2E"));
            let (v, f) = make_tube(
                &[Vec3::ZERO, Vec3::new(-0.05, 0.32, 0.03), Vec3::new(0.04, 0.68, -0.02), Vec3::new(0.12, 0.96, 0.05)],
                &[0.20, 0.14, 0.11, 0.06],
                10,
                4,
                1.0,
                true,
            );
            model.add_part(make_mesh_part("trunk_main", "root", v, f, bark, mat_wood.clone(), 0.25, None, false));

            let branches: [&[Vec3]; 3] = [
                &[Vec3::new(0.0, 0.56, 0.0), Vec3::new(-0.26, 0.82, 0.12), Vec3::new(-0.42, 0.96, 0.18)],
                &[Vec3::new(0.03, 0.66, -0.02), Vec3::new(0.28, 0.90, -0.14), Vec3::new(0.44, 1.05, -0.18)],
                &[Vec3::new(0.02, 0.72, 0.0), Vec3::new(0.04, 1.02, 0.28)],
            ];
            for (bidx, pts) in branches.iter().enumerate() {
                let (v, f) = make_tube(pts, &[0.075, 0.052, 0.025], 8, 3, 1.0, true);
                model.add_part(make_mesh_part(format!("branch_{bidx}"), "root", v, f, bark, mat_wood.clone(), 0.0, None, false));
            }

            let puffs = [
                ([0.0f32, 0.36, 0.0], 0.44f32, 0.30f32, 0.42f32, c_fol),
                ([-0.38, 0.18, 0.16], 0.34, 0.25, 0.32, mix_rgb(c_fol, Vec3::new(1.0, 0.92, 0.96), 0.30)),
                ([0.38, 0.24, -0.14], 0.36, 0.26, 0.34, adjust_rgb(c_fol, 0.94)),
                ([0.08, 0.22, 0.34], 0.32, 0.23, 0.30, mix_rgb(c_fol, Vec3::ONE, 0.38)),
                ([-0.22, 0.30, -0.28], 0.32, 0.24, 0.30, adjust_rgb(c_fol, 0.90)),
                ([0.24, 0.46, 0.10], 0.28, 0.21, 0.26, mix_rgb(c_fol, Vec3::new(1.0, 0.95, 0.98), 0.45)),
            ];
            for (idx, (pos, rx, ry, rz, col)) in puffs.into_iter().enumerate() {
                let (v, f) = make_sphere(rx, ry, rz, 10, 14, pos);
                model.add_part(make_mesh_part(
                    format!("blossom_{idx}"),
                    "canopy",
                    v,
                    f,
                    col,
                    MaterialSpec { name: "blossom".into(), roughness: 0.75, ..Default::default() },
                    0.22,
                    Some(mix_rgb(col, Vec3::ONE, 0.25)),
                    false,
                ));
            }
        }

        "pine_tree" => {
            model.add_bone("canopy", Some("root"), [0.0, 0.65, 0.0], [0.0; 3]);
            let bark = hex_to_rgb(palette.get("secondary").map(|s| s.as_str()).unwrap_or("#5A3C2C"));
            let (v, f) = make_tube(
                &[Vec3::ZERO, Vec3::new(0.06, 0.45, 0.0), Vec3::new(-0.04, 0.95, 0.02), Vec3::new(0.0, 1.35, 0.0)],
                &[0.16, 0.12, 0.08, 0.03],
                10,
                4,
                1.0,
                true,
            );
            model.add_part(make_mesh_part("pine_trunk", "root", v, f, bark, mat_wood.clone(), 0.22, None, false));
            let tiers = [(0.0f32, 0.12f32, 0.0f32, 0.62f32, 0.26f32), (0.05, 0.40, 0.02, 0.50, 0.24), (-0.04, 0.68, 0.0, 0.38, 0.22), (0.0, 0.92, 0.0, 0.24, 0.20)];
            for (idx, (px, py, pz, r, h)) in tiers.into_iter().enumerate() {
                let prof = [(r, py), (r * 0.72, py + h * 0.55), (0.04, py + h)];
                let (v, f) = make_lathe(&prof, 10, 1.0, true, true, [px, 0.0, pz], (0.0, TAU));
                let col = mix_rgb(c_fol, Vec3::new(0.75, 1.0, 0.85), idx as f32 * 0.10);
                model.add_part(make_mesh_part(format!("pine_tier_{idx}"), "canopy", v, f, col, MaterialSpec { name: "pine".into(), roughness: 0.72, ..Default::default() }, 0.25, None, true));
            }
        }

        "lantern_post" => {
            model.add_bone("lantern", Some("root"), [0.28, 1.18, 0.0], [0.0; 3]);
            let (v, f) = make_box(0.36, 0.16, 0.36, [0.0, 0.08, 0.0], 0.025);
            model.add_part(make_mesh_part("post_base", "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));
            let (v, f) = make_cylinder(0.085, 0.068, 1.24, 10, 1.0, 0.16, true, true);
            model.add_part(make_mesh_part("post_shaft", "root", v, f, c_pri, mat_wood.clone(), 0.18, None, false));
            let (v, f) = make_tube(&[Vec3::new(0.0, 1.24, 0.0), Vec3::new(0.16, 1.32, 0.0), Vec3::new(0.30, 1.22, 0.0)], &[0.042, 0.036, 0.022], 8, 3, 1.0, true);
            model.add_part(make_mesh_part("post_arm", "root", v, f, c_pri, mat_wood.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.075, 0.095, 0.075, 8, 12, [0.0, 1.44, 0.0]);
            model.add_part(make_mesh_part("post_cap", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));

            let (v, f) = make_cylinder(0.012, 0.012, 0.10, 6, 1.0, -0.10, true, true);
            model.add_part(make_mesh_part("lantern_cord", "lantern", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.16, 0.19, 0.16, 12, 16, [0.0, -0.27, 0.0]);
            model.add_part(make_mesh_part("lantern_body", "lantern", v, f, c_glow, MaterialSpec { name: "lantern_glow".into(), emissive: 0.72, roughness: 0.40, ..Default::default() }, 0.0, None, false));
            for (i, ly) in [-0.11f32, -0.43f32].iter().enumerate() {
                let (v, f) = make_cylinder(0.09, 0.09, 0.04, 12, 1.0, ly - 0.02, true, true);
                model.add_part(make_mesh_part(format!("lantern_cap_{i}"), "lantern", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            }
            let (v, f) = make_tube(&[Vec3::new(0.0, -0.45, 0.0), Vec3::new(0.0, -0.58, 0.0), Vec3::new(0.02, -0.68, 0.0)], &[0.022, 0.032, 0.012], 8, 3, 1.0, true);
            model.add_part(make_mesh_part("lantern_tassel", "lantern", v, f, c_pri, MaterialSpec::cloth("tassel"), 0.0, None, false));
        }

        "portal" => {
            model.add_bone("ring_outer", Some("root"), [0.0, 0.08, 0.0], [0.0; 3]);
            model.add_bone("ring_inner", Some("root"), [0.0, 0.12, 0.0], [0.0; 3]);
            model.add_bone("core_crystal", Some("root"), [0.0, 0.62, 0.0], [0.0; 3]);

            let (v, f) = make_cylinder(0.76, 0.70, 0.10, 8, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("portal_dais", "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));
            let (v, f) = make_torus(0.64, 0.034, 24, 8, [0.0; 3], false);
            model.add_part(make_mesh_part("portal_ring_out", "ring_outer", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.42, 0.026, 8, 8, [0.0; 3], false);
            model.add_part(make_mesh_part("portal_ring_in", "ring_inner", v, f, c_acc, mat_gold.clone(), 0.0, None, false));

            for i in 0..4 {
                let a = (i as f32 * 90.0 + 45.0).to_radians();
                let (px, pz) = (0.64 * a.cos(), 0.64 * a.sin());
                let (v, f) = make_box(0.11, 0.44, 0.11, [px, 0.28, pz], 0.016);
                model.add_part(make_mesh_part(format!("portal_pillar_{i}"), "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));
                let (v, f) = make_crystal(0.06, 0.16, 6, [px, 0.58, pz]);
                model.add_part(make_mesh_part(format!("portal_gem_{i}"), "root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            }
            let (v, f) = make_crystal(0.14, 0.44, 6, [0.0; 3]);
            model.add_part(make_mesh_part("portal_core", "core_crystal", v, f, mix_rgb(c_glow, Vec3::ONE, 0.35), mat_glow.clone(), 0.0, None, true));
            let (v, f) = make_cylinder(0.32, 0.36, 0.85, 16, 1.0, 0.10, false, false);
            model.add_part(make_mesh_part("portal_beam", "root", v, f, c_glow, MaterialSpec::glow("portal_beam", 0.90, 0.35, true), 0.0, None, false));
        }

        "stall" => {
            let wood = hex_to_rgb("#7C4D34");
            let (v, f) = make_box(0.92, 0.08, 0.52, [0.0, 0.42, 0.0], 0.012);
            model.add_part(make_mesh_part("stall_top", "root", v, f, wood, mat_wood.clone(), 0.0, None, true));
            let (v, f) = make_box(0.84, 0.32, 0.48, [0.0, 0.24, 0.0], 0.015);
            model.add_part(make_mesh_part("stall_cloth", "root", v, f, c_pri, MaterialSpec { name: "stall_cloth".into(), roughness: 0.75, ..Default::default() }, 0.22, None, false));

            let mut pi = 0;
            for sx in [-0.42f32, 0.42] {
                for sz in [-0.22f32, 0.22] {
                    let h = if sz < 0.0 { 1.15 } else { 1.04 };
                    let (v, f) = make_cylinder(0.028, 0.025, h, 8, 1.0, 0.0, true, true);
                    let v = xform_verts(v, [sx, 0.0, sz], [0.0; 3], [1.0; 3]);
                    model.add_part(make_mesh_part(format!("stall_pole_{pi}"), "root", v, f, wood, mat_wood.clone(), 0.0, None, false));
                    pi += 1;
                }
            }
            let (v, f) = make_box(1.06, 0.07, 0.72, [0.0, 1.12, 0.0], 0.014);
            let v = xform_verts(v, [0.0; 3], [14.0, 0.0, 0.0], [1.0; 3]);
            model.add_part(make_mesh_part("stall_awning", "root", v, f, c_sec, MaterialSpec { name: "awning".into(), roughness: 0.65, ..Default::default() }, 0.0, None, true));
            let (v, f) = make_box(0.32, 0.16, 0.03, [0.0, 1.24, 0.28], 0.008);
            model.add_part(make_mesh_part("stall_sign", "prop_top", v, f, c_acc, mat_gold.clone(), 0.0, None, true));

            let (v, f) = make_sphere(0.09, 0.11, 0.09, 8, 10, [-0.24, 0.56, 0.04]);
            model.add_part(make_mesh_part("stall_good_gourd", "root", v, f, hex_to_rgb("#E08E2B"), MaterialSpec::jade("mini_gourd", 0.05), 0.0, None, false));
            let (v, f) = make_crystal(0.07, 0.18, 6, [0.02, 0.55, 0.02]);
            model.add_part(make_mesh_part("stall_good_crystal", "root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            let (v, f) = make_box(0.20, 0.11, 0.14, [0.26, 0.52, 0.02], 0.012);
            model.add_part(make_mesh_part("stall_good_box", "root", v, f, hex_to_rgb("#6C3483"), mat_wood.clone(), 0.0, None, true));
        }

        "rock_cluster" => {
            let rocks = [
                ([0.0f32, 0.30, 0.0], 0.36f32, 0.38f32, 0.30f32, c_stone),
                ([-0.34, 0.18, 0.12], 0.24, 0.22, 0.22, adjust_rgb(c_stone, 0.88)),
                ([0.32, 0.20, -0.10], 0.26, 0.26, 0.22, adjust_rgb(c_stone, 0.92)),
            ];
            for (idx, (pos, rx, ry, rz, col)) in rocks.into_iter().enumerate() {
                let (v, f) = make_sphere(rx, ry, rz, 6, 8, pos);
                model.add_part(make_mesh_part(format!("rock_{idx}"), "root", v, f, col, mat_stone.clone(), 0.25, None, true));
            }
            let (v, f) = make_crystal(0.09, 0.28, 6, [0.14, 0.56, 0.08]);
            let v = xform_verts(v, [0.0; 3], [0.0, 0.0, -18.0], [1.0; 3]);
            model.add_part(make_mesh_part("rock_crystal", "root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
        }

        "tile_ground" => {
            let tile_poly = [(0.0f32, 0.72f32), (0.72, 0.0), (0.0, -0.72), (-0.72, 0.0)];
            let (v, f) = make_extruded_polygon(&tile_poly, 0.14, 0.0);
            let v = xform_verts(v, [0.0, 0.07, 0.0], [90.0, 0.0, 0.0], [1.0; 3]);
            model.add_part(make_mesh_part("tile_base", "root", v, f, c_stone, mat_stone.clone(), 0.28, None, true));

            let inner_poly = [(0.0f32, 0.63f32), (0.63, 0.0), (0.0, -0.63), (-0.63, 0.0)];
            let (v, f) = make_extruded_polygon(&inner_poly, 0.03, 0.0);
            let v = xform_verts(v, [0.0, 0.155, 0.0], [90.0, 0.0, 0.0], [1.0; 3]);
            model.add_part(make_mesh_part("tile_top", "root", v, f, c_pri, MaterialSpec { name: "tile_jade".into(), shader: ShaderType::Jade, roughness: 0.45, ..Default::default() }, 0.0, None, true));

            let mid_poly = [(0.0f32, 0.44f32), (0.44, 0.0), (0.0, -0.44), (-0.44, 0.0)];
            let (v, f) = make_extruded_polygon(&mid_poly, 0.025, 0.0);
            let v = xform_verts(v, [0.0, 0.172, 0.0], [90.0, 0.0, 0.0], [1.0; 3]);
            model.add_part(make_mesh_part("tile_inner_slab", "root", v, f, mix_rgb(c_pri, c_stone, 0.35), mat_stone.clone(), 0.0, None, true));

            let (v, f) = make_torus(0.19, 0.018, 20, 8, [0.0, 0.192, 0.0], false);
            model.add_part(make_mesh_part("tile_inlay_outer", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.09, 0.012, 8, 6, [0.0, 0.195, 0.0], false);
            model.add_part(make_mesh_part("tile_inlay_inner", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));

            for (i, (cx, cz)) in [(0.0f32, 0.50f32), (0.0, -0.50), (0.50, 0.0), (-0.50, 0.0)].into_iter().enumerate() {
                let (v, f) = make_sphere(0.032, 0.018, 0.032, 6, 8, [cx, 0.175, cz]);
                model.add_part(make_mesh_part(format!("tile_stud_{i}"), "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            }
        }

        // === 《仙盟问道》10大地图地标 & 帮战主城占领雕像/战旗 ===
        "alchemy_furnace" => {
            let (v, f) = make_cylinder(0.62, 0.58, 0.14, 8, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("furnace_dais", "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));
            for i in 0..3 {
                let a = (i as f32 * 120.0).to_radians();
                let (v, f) = make_cylinder(0.065, 0.055, 0.34, 8, 1.0, 0.14, true, true);
                let v = xform_verts(v, [0.34 * a.cos(), 0.0, 0.34 * a.sin()], [0.0; 3], [1.0; 3]);
                model.add_part(make_mesh_part(format!("furnace_leg_{i}"), "root", v, f, c_pri, MaterialSpec::metal("bronze"), 0.0, None, false));
            }
            let body_prof = [(0.18, 0.38), (0.42, 0.52), (0.46, 0.72), (0.38, 0.92), (0.42, 1.00)];
            let (v, f) = make_lathe(&body_prof, 20, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("furnace_body", "root", v, f, c_pri, MaterialSpec::metal("bronze_pot"), 0.22, Some(c_acc), false));
            let (v, f) = make_torus(0.45, 0.025, 22, 8, [0.0, 0.72, 0.0], false);
            model.add_part(make_mesh_part("furnace_ring", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.24, 0.16, 0.24, 10, 14, [0.0, 1.04, 0.0]);
            model.add_part(make_mesh_part("furnace_lid", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_crystal(0.11, 0.28, 6, [0.0, 1.36, 0.0]);
            model.add_part(make_mesh_part("furnace_elixir_flame", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
        }

        "bamboo_grove" => {
            model.add_bone("canopy", Some("root"), [0.0, 1.15, 0.0], [0.0; 3]);
            let stalks = [(-0.26f32, -0.10f32, 1.65f32, 0.052f32), (0.0, 0.08, 1.92, 0.058), (0.28, -0.06, 1.55, 0.048), (-0.12, 0.24, 1.45, 0.045)];
            for (idx, (sx, sz, h, r)) in stalks.into_iter().enumerate() {
                let (v, f) = make_cylinder(r, r * 0.85, h, 10, 1.0, 0.0, true, true);
                let v = xform_verts(v, [sx, 0.0, sz], [0.0; 3], [1.0; 3]);
                model.add_part(make_mesh_part(format!("bamboo_stalk_{idx}"), "root", v, f, c_pri, MaterialSpec::jade("bamboo", 0.08), 0.16, None, false));
                for k in 1..4 {
                    let (v, f) = make_torus(r * 1.06, 0.012, 12, 6, [sx, h * (k as f32 * 0.24), sz], false);
                    model.add_part(make_mesh_part(format!("bamboo_node_{idx}_{k}"), "root", v, f, c_acc, mat_wood.clone(), 0.0, None, false));
                }
            }
            for (idx, (lx, ly, lz, rx)) in [(-0.25f32, 0.42f32, 0.0f32, 0.44f32), (0.24, 0.56, 0.08, 0.42), (0.0, 0.72, -0.06, 0.46)].into_iter().enumerate() {
                let (v, f) = make_sphere(rx, 0.16, rx * 0.85, 8, 12, [lx, ly, lz]);
                model.add_part(make_mesh_part(format!("bamboo_leaf_{idx}"), "canopy", v, f, c_fol, MaterialSpec::silk("bamboo_leaf"), 0.18, None, false));
            }
        }

        "coral_pillar" => {
            let (v, f) = make_cylinder(0.46, 0.40, 0.20, 8, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("coral_base", "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));
            let (v, f) = make_cylinder(0.22, 0.18, 1.32, 14, 1.0, 0.20, true, true);
            model.add_part(make_mesh_part("coral_shaft", "root", v, f, c_sec, MaterialSpec::jade("sea_pillar", 0.18), 0.18, None, false));
            let (v, f) = make_sphere(0.22, 0.22, 0.22, 12, 16, [0.0, 1.72, 0.0]);
            model.add_part(make_mesh_part("coral_pearl", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.32, 0.022, 24, 8, [0.0, 1.72, 0.0], false);
            model.add_part(make_mesh_part("coral_halo", "prop_top", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            for i in 0..3 {
                let a = (i as f32 * 120.0).to_radians();
                let (v, f) = make_tube(&[Vec3::new(0.20 * a.cos(), 0.24, 0.20 * a.sin()), Vec3::new(0.42 * a.cos(), 0.62, 0.42 * a.sin()), Vec3::new(0.50 * a.cos(), 0.96, 0.50 * a.sin())], &[0.08, 0.055, 0.025], 8, 3, 1.0, true);
                model.add_part(make_mesh_part(format!("coral_branch_{i}"), "root", v, f, c_pri, MaterialSpec::jade("coral", 0.10), 0.0, None, false));
            }
        }

        "sword_stele" => {
            let (v, f) = make_cylinder(0.68, 0.56, 0.24, 6, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("stele_mound", "root", v, f, c_stone, mat_stone.clone(), 0.22, None, true));
            let (v, f) = make_box(0.46, 1.48, 0.18, [0.0, 0.92, 0.0], 0.024);
            model.add_part(make_mesh_part("stele_slab", "root", v, f, adjust_rgb(c_stone, 0.84), mat_stone.clone(), 0.25, None, true));
            let (v, f) = make_box(0.08, 1.10, 0.20, [0.0, 0.92, 0.0], 0.006);
            model.add_part(make_mesh_part("stele_rune_glow", "root", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            for (idx, (px, pz, rz)) in [(-0.42f32, 0.16f32, 20.0f32), (0.44, -0.10, -24.0), (0.14, 0.34, -10.0)].into_iter().enumerate() {
                let (v, f) = make_box(0.075, 0.92, 0.022, [0.0, 0.46, 0.0], 0.004);
                let v = xform_verts(v, [px, 0.18, pz], [0.0, idx as f32 * 40.0, rz], [1.0; 3]);
                model.add_part(make_mesh_part(format!("stele_sword_{idx}"), "root", v, f, c_sec, MaterialSpec::metal("relic_blade"), 0.0, None, true));
                let (v, f) = make_box(0.24, 0.04, 0.04, [0.0, 0.88, 0.0], 0.006);
                let v = xform_verts(v, [px, 0.18, pz], [0.0, idx as f32 * 40.0, rz], [1.0; 3]);
                model.add_part(make_mesh_part(format!("stele_guard_{idx}"), "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            }
        }

        "thunder_pillar" => {
            let (v, f) = make_cylinder(0.56, 0.48, 0.22, 6, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("thunder_base", "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));
            let (v, f) = make_cylinder(0.26, 0.16, 1.42, 6, 1.0, 0.22, true, true);
            model.add_part(make_mesh_part("thunder_obelisk", "root", v, f, c_pri, mat_stone.clone(), 0.24, None, true));
            let (v, f) = make_crystal(0.16, 0.44, 6, [0.0, 1.84, 0.0]);
            model.add_part(make_mesh_part("thunder_crystal", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            for i in 0..2 {
                let (v, f) = make_torus(0.44, 0.022, 24, 6, [0.0, 0.88 + i as f32 * 0.42, 0.0], false);
                let v = xform_verts(v, [0.0; 3], [if i == 0 { 22.0 } else { -22.0 }, 0.0, 0.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("thunder_ring_{i}"), "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            }
        }

        "ice_altar" => {
            let (v, f) = make_cylinder(0.76, 0.68, 0.18, 8, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("ice_dais", "root", v, f, c_stone, MaterialSpec::jade("frost_stone", 0.16), 0.16, None, true));
            let (v, f) = make_crystal(0.26, 1.35, 6, [0.0, 0.85, 0.0]);
            model.add_part(make_mesh_part("ice_spire_main", "root", v, f, c_pri, MaterialSpec::jade("glacier", 0.34), 0.0, Some(c_glow), true));
            for i in 0..4 {
                let a = (i as f32 * 90.0 + 45.0).to_radians();
                let (v, f) = make_crystal(0.14, 0.78, 6, [0.46 * a.cos(), 0.54, 0.46 * a.sin()]);
                let v = xform_verts(v, [0.0; 3], [16.0 * a.sin(), 0.0, -16.0 * a.cos()], [1.0; 3]);
                model.add_part(make_mesh_part(format!("ice_spire_{i}"), "root", v, f, c_sec, MaterialSpec::jade("frost_shard", 0.25), 0.0, None, true));
            }
            let (v, f) = make_torus(0.48, 0.020, 24, 6, [0.0, 1.15, 0.0], false);
            model.add_part(make_mesh_part("ice_halo", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
        }

        "lava_altar" => {
            let (v, f) = make_cylinder(0.76, 0.64, 0.26, 8, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("lava_base", "root", v, f, c_stone, mat_stone.clone(), 0.28, None, true));
            let (v, f) = make_cylinder(0.44, 0.52, 0.42, 8, 1.0, 0.26, true, true);
            model.add_part(make_mesh_part("lava_bowl", "root", v, f, adjust_rgb(c_stone, 0.72), mat_stone.clone(), 0.0, None, true));
            let (v, f) = make_sphere(0.36, 0.26, 0.36, 12, 16, [0.0, 0.76, 0.0]);
            model.add_part(make_mesh_part("lava_core", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            for i in 0..4 {
                let a = (i as f32 * 90.0).to_radians();
                let (v, f) = make_crystal(0.10, 0.56, 5, [0.56 * a.cos(), 0.56, 0.56 * a.sin()]);
                model.add_part(make_mesh_part(format!("lava_spike_{i}"), "root", v, f, c_pri, mat_stone.clone(), 0.0, None, true));
            }
        }

        "guild_statue" => {
            // 帮战主城占领帮主金身雕像 (Grand Heroic Golden Cultivator Monument on Marble Pedestal + Halo)
            let (v, f) = make_cylinder(0.78, 0.72, 0.18, 8, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("statue_step1", "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));
            let (v, f) = make_cylinder(0.56, 0.50, 0.36, 8, 1.0, 0.18, true, true);
            model.add_part(make_mesh_part("statue_pedestal", "root", v, f, adjust_rgb(c_stone, 0.90), mat_stone.clone(), 0.18, None, true));
            let (v, f) = make_torus(0.54, 0.026, 24, 8, [0.0, 0.54, 0.0], false);
            model.add_part(make_mesh_part("statue_pedestal_rim", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            // Heroic sculpted armored robe + gilded waist sash + broad pauldrons + arms + head + crown + greatsword
            let body_prof = [(0.34, 0.54), (0.29, 0.88), (0.19, 1.12), (0.25, 1.44), (0.12, 1.54)];
            let (v, f) = make_lathe(&body_prof, 16, 0.82, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("statue_body", "root", v, f, c_acc, mat_gold.clone(), 0.22, Some(hex_to_rgb("#FFF0A6")), false));
            let (v, f) = make_torus(0.21, 0.038, 20, 8, [0.0, 1.12, 0.0], false);
            model.add_part(make_mesh_part("statue_belt", "root", v, f, hex_to_rgb("#B8791E"), mat_gold.clone(), 0.0, None, false));
            for side in [-1.0f32, 1.0f32] {
                let (v, f) = make_sphere(0.14, 0.10, 0.13, 8, 12, [side * 0.28, 1.44, 0.0]);
                model.add_part(make_mesh_part(format!("statue_pauldron_{}", if side > 0.0 { "l" } else { "r" }), "root", v, f, hex_to_rgb("#FFE28A"), mat_gold.clone(), 0.0, None, false));
                let (v, f) = make_cylinder(0.068, 0.056, 0.42, 10, 1.0, -0.38, true, true);
                let v = xform_verts(v, [side * 0.30, 1.40, 0.04], [if side > 0.0 { -22.0 } else { -12.0 }, 0.0, side * 18.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("statue_arm_{}", if side > 0.0 { "l" } else { "r" }), "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            }
            let (v, f) = make_box(0.46, 0.82, 0.05, [0.0, 1.02, -0.22], 0.014);
            let v = xform_verts(v, [0.0; 3], [8.0, 0.0, 0.0], [1.0; 3]);
            model.add_part(make_mesh_part("statue_cape", "root", v, f, hex_to_rgb("#A6681B"), mat_gold.clone(), 0.20, None, true));
            let (v, f) = make_sphere(0.14, 0.155, 0.14, 12, 16, [0.0, 1.70, 0.0]);
            model.add_part(make_mesh_part("statue_head", "root", v, f, hex_to_rgb("#F7CC5E"), mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_crystal(0.065, 0.18, 6, [0.0, 1.90, 0.0]);
            model.add_part(make_mesh_part("statue_crown", "root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            // Monumental vertical greatsword planted in front-right hand
            let (v, f) = make_crystal(0.065, 0.96, 4, [0.34, 1.46, 0.14]);
            model.add_part(make_mesh_part("statue_sword_blade", "root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            let (v, f) = make_box(0.24, 0.045, 0.05, [0.34, 1.12, 0.14], 0.008);
            model.add_part(make_mesh_part("statue_sword_guard", "root", v, f, hex_to_rgb("#FFE594"), mat_gold.clone(), 0.0, None, true));
            let (v, f) = make_torus(0.50, 0.026, 28, 8, [0.0, 1.56, -0.20], true);
            model.add_part(make_mesh_part("statue_guild_halo", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
        }

        "guild_banner" => {
            // 帮派领主战旗 / PVP 占领界碑
            model.add_bone("banner_cloth", Some("root"), [0.0, 1.82, 0.0], [0.0; 3]);
            let (v, f) = make_cylinder(0.48, 0.40, 0.22, 6, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("banner_base", "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));
            let (v, f) = make_cylinder(0.045, 0.036, 1.92, 10, 1.0, 0.20, true, true);
            model.add_part(make_mesh_part("banner_pole", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_box(0.76, 0.045, 0.045, [0.0, 1.92, 0.0], 0.008);
            model.add_part(make_mesh_part("banner_crossbar", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            let (v, f) = make_crystal(0.075, 0.24, 6, [0.0, 2.22, 0.0]);
            model.add_part(make_mesh_part("banner_speartip", "root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            let (v, f) = make_box(0.56, 0.96, 0.028, [0.0, -0.46, 0.03], 0.006);
            model.add_part(make_mesh_part("banner_silk", "banner_cloth", v, f, c_pri, MaterialSpec::silk("guild_silk"), 0.18, Some(c_sec), true));
            let (v, f) = make_torus(0.16, 0.022, 20, 6, [0.0, -0.36, 0.05], true);
            model.add_part(make_mesh_part("banner_emblem", "banner_cloth", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
        }

        _ => return Err(format!("Unsupported scene type: '{stype}'")),
    }

    append_extra_parts(&mut model, bp, &palette);
    let anims = bp.get_string_list("animations").filter(|v| !v.is_empty()).unwrap_or_else(|| vec!["idle".to_string()]);
    model.animations = build_scene_animations(&stype, &anims);
    Ok(model)
}
