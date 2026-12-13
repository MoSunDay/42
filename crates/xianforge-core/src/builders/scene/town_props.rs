//! Town furnishings, stalls, portals, ground tiles, furnaces, braziers & tents (14 types).

use std::f32::consts::TAU;

use crate::core::ir::{make_mesh_part, AssetModel, MaterialSpec, ShaderType};
use crate::core::math3d::Vec3;
use crate::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};
use crate::core::primitives::{
    make_box, make_crystal, make_cylinder, make_extruded_polygon, make_lathe, make_sphere,
    make_torus, make_tube, xform_verts,
};

use super::SceneCtx;

pub(super) fn build_town_props(stype: &str, model: &mut AssetModel, ctx: &SceneCtx<'_>) -> bool {
    let SceneCtx { c_pri, c_sec, c_acc, c_stone, c_fol, c_glow, mat_stone, mat_wood, mat_roof, mat_gold, mat_glow, .. } = ctx;
    let (c_pri, c_sec, c_acc, c_stone, c_fol, c_glow) = (*c_pri, *c_sec, *c_acc, *c_stone, *c_fol, *c_glow);

    match stype {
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
            true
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
            true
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
            let (v, f) = make_box(1.06, 0.07, 0.72, [0.0; 3], 0.014);
            let v = xform_verts(v, [0.0, 1.12, 0.0], [14.0, 0.0, 0.0], [1.0; 3]);
            model.add_part(make_mesh_part("stall_awning", "root", v, f, c_sec, MaterialSpec { name: "awning".into(), roughness: 0.65, ..Default::default() }, 0.0, None, true));
            let (v, f) = make_box(0.32, 0.16, 0.03, [0.0, 1.24, 0.28], 0.008);
            model.add_part(make_mesh_part("stall_sign", "prop_top", v, f, c_acc, mat_gold.clone(), 0.0, None, true));

            let (v, f) = make_sphere(0.09, 0.11, 0.09, 8, 10, [-0.24, 0.56, 0.04]);
            model.add_part(make_mesh_part("stall_good_gourd", "root", v, f, hex_to_rgb("#E08E2B"), MaterialSpec::jade("mini_gourd", 0.05), 0.0, None, false));
            let (v, f) = make_crystal(0.07, 0.18, 6, [0.02, 0.55, 0.02]);
            model.add_part(make_mesh_part("stall_good_crystal", "root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            let (v, f) = make_box(0.20, 0.11, 0.14, [0.26, 0.52, 0.02], 0.012);
            model.add_part(make_mesh_part("stall_good_box", "root", v, f, hex_to_rgb("#6C3483"), mat_wood.clone(), 0.0, None, true));
            true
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
            true
        }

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
            true
        }

        "incense_burner" => {
            // 镇城鎏金宝鼎 (Imperial Three-Legged Bronze & Gold Incense Cauldron)
            let (v, f) = make_cylinder(0.62, 0.56, 0.16, 8, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("burner_base", "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));
            for i in 0..3 {
                let a = (i as f32 * 120.0 + 30.0).to_radians();
                let (v, f) = make_cylinder(0.072, 0.056, 0.36, 10, 1.0, 0.16, true, true);
                let v = xform_verts(v, [0.28 * a.cos(), 0.0, 0.28 * a.sin()], [0.0; 3], [1.0; 3]);
                model.add_part(make_mesh_part(format!("burner_leg_{i}"), "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            }
            let pot_prof = [(0.18, 0.42), (0.42, 0.56), (0.44, 0.78), (0.34, 0.94), (0.40, 1.02)];
            let (v, f) = make_lathe(&pot_prof, 20, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("burner_bowl", "root", v, f, c_pri, MaterialSpec::metal("bronze_ding"), 0.20, Some(c_acc), false));
            for (idx, sx) in [-0.46f32, 0.46].into_iter().enumerate() {
                let (v, f) = make_torus(0.11, 0.028, 16, 8, [sx, 0.88, 0.0], true);
                model.add_part(make_mesh_part(format!("burner_ear_{idx}"), "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            }
            let (v, f) = make_crystal(0.10, 0.38, 6, [0.0, 1.24, 0.0]);
            model.add_part(make_mesh_part("burner_incense_wisp", "prop_top", v, f, c_glow, MaterialSpec::glow("incense_glow", 0.85, 0.72, true), 0.0, None, false));
            true
        }

        "brazier_fire" => {
            // 玄铁战火盆 (Forged Iron PVP War Brazier with Flickering Flame)
            let (v, f) = make_cylinder(0.38, 0.32, 0.14, 6, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("brazier_base", "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));
            let (v, f) = make_cylinder(0.12, 0.16, 0.56, 8, 1.0, 0.14, true, true);
            model.add_part(make_mesh_part("brazier_stem", "root", v, f, c_sec, MaterialSpec::metal("war_iron"), 0.20, None, true));
            let bowl_prof = [(0.16, 0.66), (0.42, 0.78), (0.46, 0.96), (0.38, 0.98)];
            let (v, f) = make_lathe(&bowl_prof, 14, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("brazier_bowl", "root", v, f, c_sec, MaterialSpec::metal("war_iron"), 0.22, None, false));
            let (v, f) = make_torus(0.44, 0.026, 18, 6, [0.0, 0.96, 0.0], false);
            model.add_part(make_mesh_part("brazier_rim", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.28, 0.14, 0.28, 8, 10, [0.0, 0.98, 0.0]);
            model.add_part(make_mesh_part("brazier_coals", "root", v, f, c_pri, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_crystal(0.20, 0.58, 6, [0.0, 1.26, 0.0]);
            model.add_part(make_mesh_part("brazier_flame", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            true
        }

        "sword_rack" => {
            // 残剑古剑丛 (Cluster of Ancient Relics Planted in Cracked Mound)
            let (v, f) = make_sphere(0.56, 0.28, 0.48, 7, 9, [0.0, 0.18, 0.0]);
            model.add_part(make_mesh_part("swr_mound", "root", v, f, c_stone, mat_stone.clone(), 0.28, None, true));
            let blades = [
                (0.0f32, 0.0f32, 1.38f32, 4.0f32, 0.0f32),
                (-0.28, 0.14, 1.02, -18.0, 22.0),
                (0.30, 0.12, 1.12, 16.0, -20.0),
                (-0.18, -0.22, 0.92, 24.0, 14.0),
                (0.22, -0.20, 0.96, -20.0, -18.0),
                (0.04, 0.26, 0.84, 14.0, 10.0),
            ];
            for (idx, (bx, bz, bh, rx, rz)) in blades.into_iter().enumerate() {
                let (v, f) = make_box(0.068, bh, 0.022, [0.0, bh * 0.5, 0.0], 0.004);
                let v = xform_verts(v, [bx, 0.16, bz], [rx, idx as f32 * 35.0, rz], [1.0; 3]);
                let col = if idx == 0 { c_glow } else { c_sec };
                let mat = if idx == 0 { MaterialSpec::jade("spirit_blade", 0.25) } else { MaterialSpec::metal("relic_steel") };
                model.add_part(make_mesh_part(format!("swr_blade_{idx}"), "root", v, f, col, mat, 0.0, None, true));
                let (v, f) = make_box(0.24, 0.042, 0.042, [0.0, bh * 0.84, 0.0], 0.006);
                let v = xform_verts(v, [bx, 0.16, bz], [rx, idx as f32 * 35.0, rz], [1.0; 3]);
                model.add_part(make_mesh_part(format!("swr_guard_{idx}"), "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            }
            true
        }

        "stone_torii" => {
            // 古道青石牌坊 (Weathered Mountain-Trail Stone Archway)
            for (idx, side) in [-1.0f32, 1.0].into_iter().enumerate() {
                let (v, f) = make_box(0.28, 0.22, 0.28, [side * 0.68, 0.11, 0.0], 0.02);
                model.add_part(make_mesh_part(format!("torii_base_{idx}"), "root", v, f, adjust_rgb(c_stone, 0.82), mat_stone.clone(), 0.0, None, true));
                let (v, f) = make_cylinder(0.088, 0.072, 1.48, 10, 1.0, 0.22, true, true);
                let v = xform_verts(v, [side * 0.68, 0.0, 0.0], [0.0; 3], [1.0; 3]);
                model.add_part(make_mesh_part(format!("torii_col_{idx}"), "root", v, f, c_stone, mat_stone.clone(), 0.24, None, false));
                let (v, f) = make_sphere(0.085, 0.10, 0.085, 8, 10, [side * 0.44, 1.24, 0.08]);
                model.add_part(make_mesh_part(format!("torii_lamp_{idx}"), "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            }
            let (v, f) = make_box(1.66, 0.12, 0.18, [0.0, 1.40, 0.0], 0.014);
            model.add_part(make_mesh_part("torii_tie", "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));
            let (v, f) = make_box(1.94, 0.18, 0.34, [0.0, 1.72, 0.0], 0.024);
            model.add_part(make_mesh_part("torii_lintel", "root", v, f, mix_rgb(c_stone, c_sec, 0.25), mat_roof.clone(), 0.22, None, true));
            let (v, f) = make_box(0.32, 0.24, 0.06, [0.0, 1.54, 0.12], 0.01);
            model.add_part(make_mesh_part("torii_tablet", "root", v, f, c_pri, mat_wood.clone(), 0.0, None, true));
            true
        }

        "waystone" => {
            // 仙途指路灵碑 (Carved Daoist Waystone Stele)
            let (v, f) = make_cylinder(0.38, 0.32, 0.18, 6, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("way_base", "root", v, f, adjust_rgb(c_stone, 0.84), mat_stone.clone(), 0.0, None, true));
            let (v, f) = make_box(0.34, 0.96, 0.16, [0.0, 0.64, 0.0], 0.02);
            model.add_part(make_mesh_part("way_slab", "root", v, f, c_stone, mat_stone.clone(), 0.22, None, true));
            let (v, f) = make_box(0.08, 0.62, 0.18, [0.0, 0.66, 0.0], 0.006);
            model.add_part(make_mesh_part("way_glyph", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            let cap_prof = [(0.34, 1.12), (0.30, 1.16), (0.14, 1.28), (0.04, 1.34)];
            let (v, f) = make_lathe(&cap_prof, 6, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("way_cap", "root", v, f, c_sec, mat_roof.clone(), 0.0, None, true));
            true
        }

        "herb_pavilion" => {
            // 济世悬壶药阁 (Emerald-Roofed Apothecary Hall with Floating Jade Gourd Crest)
            let (v, f) = make_cylinder(1.06, 0.98, 0.22, 8, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("hbp_base", "root", v, f, c_stone, mat_stone.clone(), 0.18, None, true));
            for i in 0..6 {
                let a = (i as f32 * 60.0).to_radians();
                let (v, f) = make_cylinder(0.068, 0.062, 1.18, 8, 1.0, 0.22, true, true);
                let v = xform_verts(v, [0.76 * a.cos(), 0.0, 0.76 * a.sin()], [0.0; 3], [1.0; 3]);
                model.add_part(make_mesh_part(format!("hbp_col_{i}"), "root", v, f, c_pri, mat_wood.clone(), 0.0, None, true));
            }
            let roof1 = [(1.22, 1.36), (1.10, 1.48), (0.64, 1.72), (0.56, 1.76)];
            let (v, f) = make_lathe(&roof1, 8, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("hbp_roof1", "root", v, f, c_fol, mat_roof.clone(), 0.18, None, true));
            let roof2 = [(0.74, 1.92), (0.52, 2.08), (0.14, 2.28), (0.04, 2.34)];
            let (v, f) = make_lathe(&roof2, 8, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("hbp_roof2", "root", v, f, c_fol, mat_roof.clone(), 0.16, None, true));
            let gourd = [(0.0, 0.76), (0.24, 0.90), (0.10, 1.10), (0.18, 1.24), (0.05, 1.38)];
            let (v, f) = make_lathe(&gourd, 12, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("hbp_gourd", "prop_top", v, f, c_glow, MaterialSpec::jade("spirit_gourd", 0.32), 0.0, Some(c_glow), true));
            true
        }

        "herb_rack" => {
            // 百草琉璃药架 (Apothecary Medicine Cabinet with Glowing Elixir Jars)
            let (v, f) = make_box(1.18, 1.12, 0.42, [0.0, 0.56, 0.0], 0.02);
            model.add_part(make_mesh_part("hbr_frame", "root", v, f, c_pri, mat_wood.clone(), 0.18, None, true));
            for (idx, (sx, sy)) in [(-0.34f32, 0.34f32), (0.0, 0.34), (0.34, 0.34), (-0.34, 0.78), (0.0, 0.78), (0.34, 0.78)].into_iter().enumerate() {
                let (v, f) = make_cylinder(0.095, 0.075, 0.24, 10, 1.0, sy, true, true);
                let v = xform_verts(v, [sx, 0.0, 0.16], [0.0; 3], [1.0; 3]);
                let col = if idx % 2 == 0 { c_glow } else { c_fol };
                model.add_part(make_mesh_part(format!("hbr_jar_{idx}"), "root", v, f, col, MaterialSpec::jade("elixir_jar", 0.36), 0.0, None, false));
            }
            let (v, f) = make_box(1.34, 0.14, 0.54, [0.0, 1.18, 0.0], 0.02);
            model.add_part(make_mesh_part("hbr_top", "root", v, f, c_sec, mat_roof.clone(), 0.0, None, true));
            true
        }

        "merchant_tent" => {
            // 太虚神秘商帐 (Mystic Silk Pavilion Tent with Lanterns & Treasure Chests)
            for i in 0..4 {
                let a = (i as f32 * 90.0 + 45.0).to_radians();
                let (v, f) = make_cylinder(0.055, 0.050, 1.32, 8, 1.0, 0.0, true, true);
                let v = xform_verts(v, [0.84 * a.cos(), 0.0, 0.84 * a.sin()], [0.0; 3], [1.0; 3]);
                model.add_part(make_mesh_part(format!("mtn_pole_{i}"), "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            }
            let canopy = [(1.34, 1.18), (1.06, 1.48), (0.48, 1.88), (0.06, 2.08)];
            let (v, f) = make_lathe(&canopy, 8, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("mtn_canopy", "root", v, f, c_pri, MaterialSpec::silk("mystic_tent"), 0.16, None, true));
            let (v, f) = make_box(0.58, 0.36, 0.36, [-0.28, 0.18, 0.12], 0.02);
            model.add_part(make_mesh_part("mtn_chest", "root", v, f, c_sec, mat_wood.clone(), 0.12, None, true));
            let (v, f) = make_sphere(0.14, 0.16, 0.14, 8, 10, [0.46, 0.94, 0.46]);
            model.add_part(make_mesh_part("mtn_lamp", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            true
        }

        "war_drum_stage" => {
            // 攻城战鼓台 (Guild-War Timber Command Platform with Giant Vermilion War Drum)
            let (v, f) = make_box(1.56, 0.42, 1.32, [0.0, 0.21, 0.0], 0.02);
            model.add_part(make_mesh_part("wds_stage", "root", v, f, c_sec, mat_wood.clone(), 0.20, None, true));
            let (v, f) = make_cylinder(0.54, 0.54, 0.68, 14, 1.0, 0.0, true, true);
            let v = xform_verts(v, [0.0, 1.06, 0.0], [90.0, 0.0, 0.0], [1.0; 3]);
            model.add_part(make_mesh_part("wds_drum", "root", v, f, c_pri, mat_wood.clone(), 0.14, None, true));
            let (v, f) = make_torus(0.55, 0.032, 18, 6, [0.0, 1.06, 0.32], true);
            model.add_part(make_mesh_part("wds_rim", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            for (idx, side) in [-1.0f32, 1.0].into_iter().enumerate() {
                let (v, f) = make_box(0.14, 0.72, 0.14, [side * 0.56, 0.74, 0.0], 0.01);
                model.add_part(make_mesh_part(format!("wds_stand_{idx}"), "root", v, f, c_sec, mat_wood.clone(), 0.0, None, true));
            }
            true
        }

        _ => false,
    }
}
