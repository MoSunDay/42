//! Natural ecology, flora, rocks, waterfalls, ponds, crystals, and volcanic landforms (12 types).

use std::f32::consts::TAU;

use crate::core::ir::{make_mesh_part, AssetModel, MaterialSpec};
use crate::core::math3d::Vec3;
use crate::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};
use crate::core::primitives::{
    make_box, make_crystal, make_cylinder, make_lathe, make_sphere, make_torus, make_tube,
    xform_verts,
};

use super::SceneCtx;

pub(super) fn build_nature(stype: &str, model: &mut AssetModel, ctx: &SceneCtx<'_>) -> bool {
    let SceneCtx { palette, c_pri, c_sec, c_acc, c_stone, c_fol, c_glow, mat_stone, mat_wood, mat_glow, .. } = ctx;
    let (c_pri, c_sec, c_acc, c_stone, c_fol, c_glow) = (*c_pri, *c_sec, *c_acc, *c_stone, *c_fol, *c_glow);

    match stype {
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
            true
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
            true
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
            true
        }

        "willow_tree" => {
            // 河畔垂柳 (Graceful Lakeside Weeping Willow with Cascading Jade Fronds)
            model.add_bone("canopy", Some("root"), [0.0, 1.15, 0.0], [0.0; 3]);
            let bark = hex_to_rgb(palette.get("secondary").map(|s| s.as_str()).unwrap_or("#594132"));
            let (v, f) = make_tube(
                &[Vec3::ZERO, Vec3::new(0.08, 0.42, 0.04), Vec3::new(0.18, 0.86, 0.08), Vec3::new(0.10, 1.22, 0.02)],
                &[0.18, 0.14, 0.10, 0.06],
                10,
                4,
                1.0,
                true,
            );
            model.add_part(make_mesh_part("willow_trunk", "root", v, f, bark, mat_wood.clone(), 0.24, None, false));
            let (v, f) = make_sphere(0.54, 0.26, 0.50, 10, 14, [0.08, 0.22, 0.02]);
            model.add_part(make_mesh_part("willow_crown", "canopy", v, f, c_fol, MaterialSpec::silk("willow_leaf"), 0.20, None, false));
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                let r = if i % 2 == 0 { 0.46 } else { 0.36 };
                let bx = 0.08 + r * a.cos();
                let bz = 0.02 + r * a.sin();
                let (v, f) = make_tube(
                    &[Vec3::new(bx * 0.7, 0.20, bz * 0.7), Vec3::new(bx, -0.22, bz), Vec3::new(bx * 1.06, -0.72, bz * 1.06)],
                    &[0.095, 0.075, 0.025],
                    7,
                    3,
                    1.0,
                    true,
                );
                let col = mix_rgb(c_fol, Vec3::new(0.76, 1.0, 0.78), (i % 3) as f32 * 0.14);
                model.add_part(make_mesh_part(format!("willow_frond_{i}"), "canopy", v, f, col, MaterialSpec::silk("willow_frond"), 0.18, None, false));
            }
            true
        }

        "dead_tree" => {
            // 枯藤古木 (Gnarled Ancient Sword-Valley / Underworld Dead Tree)
            let bark = hex_to_rgb(palette.get("secondary").map(|s| s.as_str()).unwrap_or("#3E3235"));
            let (v, f) = make_tube(
                &[Vec3::ZERO, Vec3::new(-0.10, 0.38, 0.06), Vec3::new(0.06, 0.84, -0.04), Vec3::new(-0.08, 1.38, 0.08)],
                &[0.22, 0.15, 0.10, 0.04],
                9,
                4,
                1.0,
                true,
            );
            model.add_part(make_mesh_part("dead_trunk", "root", v, f, bark, mat_wood.clone(), 0.28, None, false));
            let boughs: [&[Vec3]; 4] = [
                &[Vec3::new(-0.04, 0.62, 0.02), Vec3::new(-0.36, 0.92, 0.22), Vec3::new(-0.56, 1.18, 0.30)],
                &[Vec3::new(0.04, 0.78, -0.02), Vec3::new(0.38, 1.06, -0.18), Vec3::new(0.58, 1.34, -0.10)],
                &[Vec3::new(0.0, 0.96, 0.02), Vec3::new(0.14, 1.32, 0.34), Vec3::new(0.22, 1.56, 0.44)],
                &[Vec3::new(-0.05, 1.06, -0.02), Vec3::new(-0.26, 1.44, -0.26)],
            ];
            for (idx, pts) in boughs.iter().enumerate() {
                let (v, f) = make_tube(pts, &[0.072, 0.042, 0.016], 7, 3, 1.0, true);
                model.add_part(make_mesh_part(format!("dead_branch_{idx}"), "root", v, f, bark, mat_wood.clone(), 0.24, None, false));
            }
            let (v, f) = make_sphere(0.32, 0.16, 0.28, 6, 8, [0.16, 0.10, 0.10]);
            model.add_part(make_mesh_part("dead_root_rock", "root", v, f, c_stone, mat_stone.clone(), 0.22, None, true));
            let (v, f) = make_sphere(0.075, 0.075, 0.075, 8, 10, [-0.46, 1.12, 0.24]);
            model.add_part(make_mesh_part("dead_wisp", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            true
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
            true
        }

        "rock_mountain" => {
            // 青绿山水叠石假山 (Sculptural Guofeng Blue-Green Landscape Rockery)
            let crags = [
                ([0.0f32, 0.68, 0.0], 0.46f32, 0.84f32, 0.38f32, c_stone),
                ([-0.48, 0.40, 0.14], 0.36, 0.48, 0.32, adjust_rgb(c_stone, 0.88)),
                ([0.46, 0.46, -0.10], 0.34, 0.56, 0.30, mix_rgb(c_stone, c_sec, 0.32)),
                ([0.12, 0.28, 0.34], 0.32, 0.32, 0.26, mix_rgb(c_stone, c_fol, 0.28)),
                ([-0.18, 0.92, -0.06], 0.24, 0.46, 0.22, mix_rgb(c_stone, c_sec, 0.42)),
            ];
            for (idx, (pos, rx, ry, rz, col)) in crags.into_iter().enumerate() {
                let (v, f) = make_sphere(rx, ry, rz, 7, 9, pos);
                model.add_part(make_mesh_part(format!("mtn_crag_{idx}"), "root", v, f, col, mat_stone.clone(), 0.28, None, true));
            }
            let (v, f) = make_sphere(0.28, 0.12, 0.24, 8, 10, [0.36, 0.98, 0.0]);
            model.add_part(make_mesh_part("mtn_bonsai_crown", "root", v, f, c_fol, MaterialSpec::silk("mtn_pine"), 0.20, None, false));
            let (v, f) = make_crystal(0.08, 0.30, 6, [-0.14, 0.52, 0.26]);
            model.add_part(make_mesh_part("mtn_jade_vein", "root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            true
        }

        "waterfall_cliff" => {
            // 灵泉飞瀑峭壁 (Layered Cliff Face with Cascading Spirit Waterfall)
            let (v, f) = make_box(1.42, 1.66, 0.78, [0.0, 0.83, -0.14], 0.06);
            model.add_part(make_mesh_part("wf_cliff_main", "root", v, f, c_stone, mat_stone.clone(), 0.30, None, true));
            for (idx, sx) in [-0.62f32, 0.62].into_iter().enumerate() {
                let (v, f) = make_sphere(0.42, 0.72, 0.38, 7, 9, [sx, 0.68, 0.04]);
                model.add_part(make_mesh_part(format!("wf_side_crag_{idx}"), "root", v, f, adjust_rgb(c_stone, 0.85), mat_stone.clone(), 0.25, None, true));
                let (v, f) = make_sphere(0.28, 0.14, 0.26, 8, 10, [sx, 1.54, -0.04]);
                model.add_part(make_mesh_part(format!("wf_shrub_{idx}"), "root", v, f, c_fol, MaterialSpec::silk("cliff_moss"), 0.18, None, false));
            }
            let (v, f) = make_box(0.56, 1.54, 0.12, [0.0, 0.80, 0.28], 0.02);
            model.add_part(make_mesh_part("wf_water_sheet", "root", v, f, c_glow, MaterialSpec::glow("waterfall_flow", 0.55, 0.76, true), 0.0, None, false));
            let (v, f) = make_cylinder(0.56, 0.48, 0.10, 14, 1.0, 0.02, true, true);
            let v = xform_verts(v, [0.0, 0.0, 0.46], [0.0; 3], [1.0; 3]);
            model.add_part(make_mesh_part("wf_foam_pool", "prop_top", v, f, mix_rgb(c_glow, Vec3::ONE, 0.55), MaterialSpec::glow("foam", 0.65, 0.70, true), 0.0, None, false));
            true
        }

        "lotus_pond" => {
            // 碧叶红莲丛 (Floating Emerald Lotus Pads & Blooming Spirit Lotuses)
            let pads = [
                (0.0f32, 0.0f32, 0.30f32),
                (-0.34, 0.22, 0.24),
                (0.32, 0.18, 0.26),
                (-0.18, -0.30, 0.22),
                (0.26, -0.24, 0.20),
            ];
            for (idx, (px, pz, r)) in pads.into_iter().enumerate() {
                let (v, f) = make_cylinder(r, r * 0.96, 0.028, 12, 1.0, 0.02, true, true);
                let v = xform_verts(v, [px, 0.0, pz], [0.0; 3], [1.0; 3]);
                model.add_part(make_mesh_part(format!("lotus_pad_{idx}"), "root", v, f, mix_rgb(c_fol, Vec3::new(0.15, 0.55, 0.35), 0.35), MaterialSpec::jade("lotus_pad", 0.06), 0.14, None, false));
            }
            for (bidx, (bx, bz, sc)) in [(0.0f32, 0.0f32, 1.0f32), (-0.30, 0.20, 0.72), (0.28, 0.15, 0.68)].into_iter().enumerate() {
                for p in 0..6 {
                    let (v, f) = make_sphere(0.075 * sc, 0.12 * sc, 0.05 * sc, 6, 8, [0.0, 0.09 * sc, 0.08 * sc]);
                    let v = xform_verts(v, [bx, 0.04, bz], [28.0, p as f32 * 60.0, 0.0], [1.0; 3]);
                    model.add_part(make_mesh_part(format!("lotus_petal_{bidx}_{p}"), "root", v, f, c_pri, MaterialSpec::silk("lotus_petal"), 0.12, None, false));
                }
                let (v, f) = make_sphere(0.065 * sc, 0.075 * sc, 0.065 * sc, 8, 10, [bx, 0.12 * sc, bz]);
                model.add_part(make_mesh_part(format!("lotus_core_{bidx}"), "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            }
            true
        }

        "flower_bush" => {
            // 灵花灌木丛 (Lush Layered Foliage Shrub with Spirit Blossoms)
            model.add_bone("canopy", Some("root"), [0.0, 0.18, 0.0], [0.0; 3]);
            let clusters = [
                ([0.0f32, 0.22, 0.0], 0.38f32, 0.28f32, 0.36f32, c_fol),
                ([-0.28, 0.16, 0.14], 0.28, 0.22, 0.26, adjust_rgb(c_fol, 0.88)),
                ([0.28, 0.18, -0.10], 0.30, 0.24, 0.28, mix_rgb(c_fol, Vec3::new(0.7, 1.0, 0.8), 0.18)),
                ([0.06, 0.14, 0.26], 0.24, 0.19, 0.24, adjust_rgb(c_fol, 0.94)),
            ];
            for (idx, (pos, rx, ry, rz, col)) in clusters.into_iter().enumerate() {
                let (v, f) = make_sphere(rx, ry, rz, 8, 12, pos);
                model.add_part(make_mesh_part(format!("bush_leaf_{idx}"), "canopy", v, f, col, MaterialSpec::silk("bush_foliage"), 0.20, None, false));
            }
            let blooms = [[-0.18f32, 0.38f32, 0.16f32], [0.20, 0.36, 0.14], [0.0, 0.46, -0.06], [-0.28, 0.28, -0.08], [0.26, 0.26, 0.18]];
            for (idx, pos) in blooms.into_iter().enumerate() {
                let (v, f) = make_sphere(0.075, 0.065, 0.075, 6, 8, pos);
                model.add_part(make_mesh_part(format!("bush_bloom_{idx}"), "canopy", v, f, if idx % 2 == 0 { c_pri } else { c_glow }, mat_glow.clone(), 0.0, None, false));
            }
            true
        }

        "crystal_cluster" => {
            // 太虚灵晶矿簇 (Glowing Hexagonal Spirit Crystal Outcrop)
            let (v, f) = make_cylinder(0.52, 0.44, 0.22, 7, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("crys_base", "root", v, f, c_stone, mat_stone.clone(), 0.26, None, true));
            let spires = [
                ([0.0f32, 0.72, 0.0], 0.17f32, 1.06f32, [4.0f32, 0.0, -5.0]),
                ([-0.24, 0.52, 0.14], 0.12, 0.74, [16.0, 20.0, 22.0]),
                ([0.24, 0.56, -0.10], 0.13, 0.80, [-14.0, -15.0, -24.0]),
                ([0.08, 0.40, 0.26], 0.10, 0.58, [26.0, 0.0, -8.0]),
                ([-0.14, 0.42, -0.24], 0.10, 0.62, [-24.0, 0.0, 14.0]),
            ];
            for (idx, (pos, r, h, rot)) in spires.into_iter().enumerate() {
                let (v, f) = make_crystal(r, h, 6, [0.0; 3]);
                let v = xform_verts(v, pos, rot, [1.0; 3]);
                let col = if idx == 0 { c_glow } else { mix_rgb(c_pri, c_glow, 0.45) };
                model.add_part(make_mesh_part(format!("crys_spire_{idx}"), "root", v, f, col, MaterialSpec::jade("spirit_crystal", 0.35), 0.0, Some(c_glow), true));
            }
            let (v, f) = make_torus(0.38, 0.018, 22, 6, [0.0, 0.92, 0.0], false);
            model.add_part(make_mesh_part("crys_halo", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            true
        }

        "volcanic_vent" => {
            // 赤焰熔岩喷口 (Jagged Obsidian Magma Fissure Cone)
            let cone_prof = [(0.68, 0.0), (0.56, 0.34), (0.38, 0.74), (0.28, 1.04), (0.32, 1.12)];
            let (v, f) = make_lathe(&cone_prof, 8, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("vent_cone", "root", v, f, c_stone, mat_stone.clone(), 0.32, None, true));
            for i in 0..4 {
                let a = (i as f32 * 90.0 + 25.0).to_radians();
                let (v, f) = make_crystal(0.11, 0.64, 5, [0.44 * a.cos(), 0.36, 0.44 * a.sin()]);
                let v = xform_verts(v, [0.0; 3], [14.0 * a.sin(), 0.0, -14.0 * a.cos()], [1.0; 3]);
                model.add_part(make_mesh_part(format!("vent_tooth_{i}"), "root", v, f, adjust_rgb(c_stone, 0.75), mat_stone.clone(), 0.0, None, true));
            }
            let (v, f) = make_sphere(0.24, 0.16, 0.24, 10, 12, [0.0, 1.06, 0.0]);
            model.add_part(make_mesh_part("vent_magma", "root", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_crystal(0.12, 0.42, 6, [0.0, 1.48, 0.0]);
            model.add_part(make_mesh_part("vent_flame_plume", "prop_top", v, f, mix_rgb(c_glow, Vec3::new(1.0, 0.95, 0.4), 0.35), mat_glow.clone(), 0.0, None, true));
            true
        }

        _ => false,
    }
}
