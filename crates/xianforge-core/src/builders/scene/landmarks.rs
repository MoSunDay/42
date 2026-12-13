//! Biome & dungeon landmarks: elemental pillars, altars, arches, pagodas, forges & gates (17 types).

use std::f32::consts::TAU;

use crate::core::ir::{make_mesh_part, AssetModel, MaterialSpec};
use crate::core::math3d::Vec3;
use crate::core::palette::{adjust_rgb, mix_rgb};
use crate::core::primitives::{
    make_box, make_crystal, make_cylinder, make_lathe, make_sphere, make_torus, make_tube,
    xform_verts,
};

use super::SceneCtx;

pub(super) fn build_landmarks(stype: &str, model: &mut AssetModel, ctx: &SceneCtx<'_>) -> bool {
    let SceneCtx { c_pri, c_sec, c_acc, c_stone, c_glow, mat_stone, mat_wood, mat_roof, mat_gold, mat_glow, .. } = ctx;
    let (c_pri, c_sec, c_acc, c_stone, c_glow) = (*c_pri, *c_sec, *c_acc, *c_stone, *c_glow);

    match stype {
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
            true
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
            true
        }

        "thunder_pillar" => {
            let (v, f) = make_cylinder(0.56, 0.48, 0.22, 6, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("thunder_base", "root", v, f, c_stone, mat_stone.clone(), 0.0, None, true));
            let (v, f) = make_cylinder(0.26, 0.16, 1.42, 6, 1.0, 0.22, true, true);
            model.add_part(make_mesh_part("thunder_obelisk", "root", v, f, c_pri, mat_stone.clone(), 0.24, None, true));
            let (v, f) = make_crystal(0.16, 0.44, 6, [0.0, 1.84, 0.0]);
            model.add_part(make_mesh_part("thunder_crystal", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            for i in 0..2 {
                let (v, f) = make_torus(0.44, 0.022, 24, 6, [0.0; 3], false);
                let v = xform_verts(v, [0.0, 0.88 + i as f32 * 0.42, 0.0], [if i == 0 { 22.0 } else { -22.0 }, 0.0, 0.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("thunder_ring_{i}"), "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            }
            true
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
            true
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
            true
        }

        "ice_arch" => {
            // 昆仑玄冰拱门 (Monumental Twin Glacial Crystal Archway)
            for (idx, side) in [-1.0f32, 1.0].into_iter().enumerate() {
                let (v, f) = make_crystal(0.26, 1.32, 6, [side * 0.72, 0.66, 0.0]);
                let v = xform_verts(v, [0.0; 3], [0.0, 0.0, -side * 12.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("ice_arch_pillar_{idx}"), "root", v, f, c_pri, MaterialSpec::jade("glacier_arch", 0.32), 0.0, Some(c_glow), true));
                let (v, f) = make_crystal(0.16, 0.78, 6, [side * 0.92, 0.38, 0.12]);
                model.add_part(make_mesh_part(format!("ice_arch_buttress_{idx}"), "root", v, f, c_sec, MaterialSpec::jade("glacier_sub", 0.24), 0.0, None, true));
            }
            let (v, f) = make_tube(
                &[Vec3::new(-0.74, 1.24, 0.0), Vec3::new(-0.38, 1.66, 0.0), Vec3::new(0.0, 1.82, 0.0), Vec3::new(0.38, 1.66, 0.0), Vec3::new(0.74, 1.24, 0.0)],
                &[0.18, 0.16, 0.20, 0.16, 0.18],
                8,
                3,
                1.0,
                true,
            );
            model.add_part(make_mesh_part("ice_arch_span", "root", v, f, mix_rgb(c_pri, Vec3::ONE, 0.25), MaterialSpec::jade("ice_span", 0.30), 0.0, None, true));
            let (v, f) = make_crystal(0.14, 0.44, 6, [0.0, 1.56, 0.0]);
            model.add_part(make_mesh_part("ice_arch_keystone", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            true
        }

        "bone_gate" => {
            // 幽冥鬼火石门 (Abyssal Monolith Archway with Hovering Soul Lanterns)
            for (idx, side) in [-1.0f32, 1.0].into_iter().enumerate() {
                let (v, f) = make_box(0.32, 1.58, 0.30, [side * 0.72, 0.79, 0.0], 0.03);
                model.add_part(make_mesh_part(format!("bgate_col_{idx}"), "root", v, f, c_stone, mat_stone.clone(), 0.28, None, true));
                let (v, f) = make_crystal(0.11, 0.42, 5, [side * 0.72, 1.78, 0.0]);
                model.add_part(make_mesh_part(format!("bgate_horn_{idx}"), "root", v, f, c_pri, mat_stone.clone(), 0.0, None, true));
                let (v, f) = make_sphere(0.12, 0.15, 0.12, 10, 12, [side * 0.44, 1.18, 0.16]);
                model.add_part(make_mesh_part(format!("bgate_wisp_{idx}"), "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            }
            let (v, f) = make_box(1.94, 0.24, 0.36, [0.0, 1.62, 0.0], 0.03);
            model.add_part(make_mesh_part("bgate_lintel", "root", v, f, adjust_rgb(c_stone, 0.80), mat_stone.clone(), 0.25, None, true));
            let (v, f) = make_torus(0.24, 0.028, 18, 6, [0.0, 1.64, 0.20], true);
            model.add_part(make_mesh_part("bgate_sigil", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            true
        }

        "armillary_sphere" => {
            // 灵虚浑天仪 (3-Axis Celestial Armillary Sphere + Floating Jade Taiji Core)
            let (v, f) = make_cylinder(0.86, 0.78, 0.24, 8, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("arm_base", "root", v, f, c_stone, mat_stone.clone(), 0.18, None, true));
            for i in 0..4 {
                let a = (i as f32 * 90.0 + 45.0).to_radians();
                let (v, f) = make_cylinder(0.08, 0.06, 0.72, 8, 1.0, 0.22, true, true);
                let v = xform_verts(v, [0.46 * a.cos(), 0.0, 0.46 * a.sin()], [0.0; 3], [1.0; 3]);
                model.add_part(make_mesh_part(format!("arm_leg_{i}"), "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            }
            for (idx, (r, rot)) in [(0.74f32, [0.0f32, 0.0, 0.0]), (0.64, [58.0, 20.0, 0.0]), (0.54, [-42.0, 35.0, 48.0])].into_iter().enumerate() {
                let (v, f) = make_torus(r, 0.036, 24, 8, [0.0; 3], false);
                let v = xform_verts(v, [0.0, 1.32, 0.0], rot, [1.0; 3]);
                model.add_part(make_mesh_part(format!("arm_ring_{idx}"), "prop_top", v, f, if idx == 0 { c_acc } else { c_pri }, mat_gold.clone(), 0.0, None, true));
            }
            let (v, f) = make_sphere(0.22, 0.22, 0.22, 12, 14, [0.0, 1.32, 0.0]);
            model.add_part(make_mesh_part("arm_core", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            true
        }

        "seal_pagoda" => {
            // 镇妖紫金塔 (3-Tier Hexagonal Spirit-Sealing Pagoda)
            let (v, f) = make_cylinder(0.92, 0.84, 0.24, 6, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("pag_base", "root", v, f, c_stone, mat_stone.clone(), 0.20, None, true));
            for tier in 0..3 {
                let y = 0.24 + tier as f32 * 0.64;
                let r = 0.66 - tier as f32 * 0.14;
                let (v, f) = make_cylinder(r, r * 0.94, 0.44, 6, 1.0, y, true, true);
                model.add_part(make_mesh_part(format!("pag_body_{tier}"), "root", v, f, c_pri, mat_wood.clone(), 0.14, None, true));
                let roof_prof = [(r + 0.30, y + 0.40), (r + 0.22, y + 0.48), (r * 0.85, y + 0.64), (r * 0.72, y + 0.66)];
                let (v, f) = make_lathe(&roof_prof, 6, 1.0, true, true, [0.0; 3], (0.0, TAU));
                model.add_part(make_mesh_part(format!("pag_roof_{tier}"), "root", v, f, c_sec, mat_roof.clone(), 0.16, None, true));
            }
            let (v, f) = make_crystal(0.14, 0.56, 6, [0.0, 2.46, 0.0]);
            model.add_part(make_mesh_part("pag_spire", "prop_top", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            let (v, f) = make_torus(0.46, 0.025, 20, 6, [0.0, 2.38, 0.0], false);
            model.add_part(make_mesh_part("pag_halo", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            true
        }

        "giant_sword_monolith" => {
            // 天剑巨型断剑碑 (Colossal Ancient Immortal Sword Driven Into Mountain Crag)
            let (v, f) = make_sphere(0.95, 0.42, 0.82, 8, 10, [0.0, 0.24, 0.0]);
            model.add_part(make_mesh_part("gsm_rock", "root", v, f, c_stone, mat_stone.clone(), 0.28, None, true));
            let (v, f) = make_box(0.38, 2.25, 0.12, [0.0, 1.38, 0.0], 0.02);
            let v = xform_verts(v, [0.0; 3], [0.0, 0.0, -7.0], [1.0; 3]);
            model.add_part(make_mesh_part("gsm_blade", "root", v, f, c_sec, MaterialSpec::metal("immortal_steel"), 0.18, None, true));
            let (v, f) = make_box(0.08, 1.95, 0.14, [0.0, 1.38, 0.0], 0.008);
            let v = xform_verts(v, [0.0; 3], [0.0, 0.0, -7.0], [1.0; 3]);
            model.add_part(make_mesh_part("gsm_rune", "root", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_box(1.12, 0.18, 0.24, [0.16, 2.36, 0.0], 0.024);
            let v = xform_verts(v, [0.0; 3], [0.0, 0.0, -7.0], [1.0; 3]);
            model.add_part(make_mesh_part("gsm_guard", "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            let (v, f) = make_cylinder(0.09, 0.08, 0.56, 10, 1.0, 2.42, true, true);
            let v = xform_verts(v, [0.18, 0.0, 0.0], [0.0, 0.0, -7.0], [1.0; 3]);
            model.add_part(make_mesh_part("gsm_hilt", "root", v, f, c_pri, mat_wood.clone(), 0.0, None, true));
            let (v, f) = make_torus(0.76, 0.024, 24, 6, [0.0, 1.65, 0.0], false);
            model.add_part(make_mesh_part("gsm_aura", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            true
        }

        "sword_forge" => {
            // 铸剑火炉 (Sect Blacksmith Quenching Furnace & Anvil)
            let (v, f) = make_cylinder(0.84, 0.72, 0.52, 8, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("sfg_hearth", "root", v, f, c_stone, mat_stone.clone(), 0.24, None, true));
            let (v, f) = make_cylinder(0.58, 0.34, 0.96, 8, 1.0, 0.50, true, true);
            model.add_part(make_mesh_part("sfg_chimney", "root", v, f, adjust_rgb(c_stone, 0.78), mat_stone.clone(), 0.24, None, true));
            let (v, f) = make_sphere(0.36, 0.24, 0.36, 10, 12, [0.0, 0.58, 0.34]);
            model.add_part(make_mesh_part("sfg_fire", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_box(0.56, 0.32, 0.30, [0.84, 0.16, 0.42], 0.02);
            model.add_part(make_mesh_part("sfg_anvil_base", "root", v, f, c_sec, MaterialSpec::metal("forge_iron"), 0.18, None, true));
            let (v, f) = make_box(0.72, 0.16, 0.32, [0.84, 0.38, 0.42], 0.02);
            model.add_part(make_mesh_part("sfg_anvil_top", "root", v, f, c_acc, MaterialSpec::metal("forge_iron"), 0.0, None, true));
            true
        }

        "lightning_tower" => {
            // 玄雷引雷铜塔 (Bronze Lightning-Conductor Spire with Twin Violet Arc Rings)
            let (v, f) = make_cylinder(0.84, 0.72, 0.28, 8, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("lgt_base", "root", v, f, c_stone, mat_stone.clone(), 0.20, None, true));
            let spire_prof = [(0.52, 0.28), (0.36, 1.10), (0.20, 1.92), (0.06, 2.52)];
            let (v, f) = make_lathe(&spire_prof, 8, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("lgt_spire", "root", v, f, c_sec, MaterialSpec::metal("thunder_bronze"), 0.18, None, true));
            for (idx, (y, r)) in [(1.12f32, 0.62f32), (1.76, 0.46)].into_iter().enumerate() {
                let (v, f) = make_torus(r, 0.036, 22, 8, [0.0, y, 0.0], false);
                model.add_part(make_mesh_part(format!("lgt_coil_{idx}"), "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            }
            let (v, f) = make_sphere(0.20, 0.20, 0.20, 10, 12, [0.0, 2.64, 0.0]);
            model.add_part(make_mesh_part("lgt_orb", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            true
        }

        "thunder_conduit" => {
            // 雷池导电柱 (Runic Bronze Conduit Pillar with Crackling Arc Orb)
            let (v, f) = make_box(0.56, 0.24, 0.56, [0.0, 0.12, 0.0], 0.02);
            model.add_part(make_mesh_part("thc_base", "root", v, f, c_stone, mat_stone.clone(), 0.18, None, true));
            let (v, f) = make_cylinder(0.18, 0.15, 1.38, 8, 1.0, 0.24, true, true);
            model.add_part(make_mesh_part("thc_shaft", "root", v, f, c_sec, MaterialSpec::metal("thunder_bronze"), 0.16, None, true));
            for i in 0..3 {
                let (v, f) = make_torus(0.24, 0.026, 16, 6, [0.0, 0.52 + i as f32 * 0.36, 0.0], false);
                model.add_part(make_mesh_part(format!("thc_band_{i}"), "root", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            }
            let (v, f) = make_crystal(0.18, 0.44, 6, [0.0, 1.86, 0.0]);
            model.add_part(make_mesh_part("thc_arc", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            true
        }

        "frostfire_pillar" => {
            // 冰火双龙石柱 (Twin Intertwined Frost-Blue & Flame-Red Elemental Monolith)
            let (v, f) = make_cylinder(0.68, 0.58, 0.26, 8, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("ffp_base", "root", v, f, c_stone, mat_stone.clone(), 0.22, None, true));
            let (v, f) = make_cylinder(0.24, 0.20, 1.72, 8, 1.0, 0.26, true, true);
            model.add_part(make_mesh_part("ffp_core", "root", v, f, adjust_rgb(c_stone, 0.85), mat_stone.clone(), 0.22, None, true));
            let (v, f) = make_crystal(0.22, 1.12, 6, [-0.34, 1.02, 0.08]);
            model.add_part(make_mesh_part("ffp_frost", "root", v, f, c_pri, MaterialSpec::jade("frost_crystal", 0.36), 0.0, Some(c_pri), true));
            let (v, f) = make_crystal(0.22, 1.12, 6, [0.34, 1.02, -0.08]);
            model.add_part(make_mesh_part("ffp_fire", "root", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            let (v, f) = make_torus(0.52, 0.028, 20, 6, [0.0, 1.88, 0.0], false);
            model.add_part(make_mesh_part("ffp_ring", "prop_top", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            true
        }

        "vermilion_brazier" => {
            // 朱雀火炬台 (Winged Vermilion Phoenix Altar Torch)
            let (v, f) = make_cylinder(0.66, 0.52, 0.32, 8, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("vbr_base", "root", v, f, c_stone, mat_stone.clone(), 0.20, None, true));
            let (v, f) = make_cylinder(0.24, 0.36, 0.72, 8, 1.0, 0.32, true, true);
            model.add_part(make_mesh_part("vbr_body", "root", v, f, c_pri, MaterialSpec::metal("vermilion_bronze"), 0.16, None, true));
            for (idx, side) in [-1.0f32, 1.0].into_iter().enumerate() {
                let (v, f) = make_box(0.56, 0.16, 0.12, [side * 0.54, 0.96, 0.0], 0.02);
                let v = xform_verts(v, [0.0; 3], [0.0, 0.0, side * 24.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("vbr_wing_{idx}"), "root", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            }
            let (v, f) = make_crystal(0.32, 0.88, 6, [0.0, 1.48, 0.0]);
            model.add_part(make_mesh_part("vbr_flame", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            true
        }

        "ice_chain_pillar" => {
            // 玄冥冰链柱 (Glacial Sealing Pillar Bound in Frosted Spirit Chains)
            let (v, f) = make_cylinder(0.56, 0.48, 0.24, 6, 1.0, 0.0, true, true);
            model.add_part(make_mesh_part("icp_base", "root", v, f, c_stone, mat_stone.clone(), 0.22, None, true));
            let (v, f) = make_crystal(0.30, 1.88, 6, [0.0, 1.14, 0.0]);
            model.add_part(make_mesh_part("icp_spire", "root", v, f, c_pri, MaterialSpec::jade("glacial_seal", 0.32), 0.0, Some(c_glow), true));
            for i in 0..3 {
                let (v, f) = make_torus(0.38, 0.036, 18, 6, [0.0; 3], false);
                let v = xform_verts(v, [0.0, 0.62 + i as f32 * 0.42, 0.0], [14.0 * if i % 2 == 0 { 1.0 } else { -1.0 }, 0.0, 10.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("icp_chain_{i}"), "root", v, f, c_sec, MaterialSpec::metal("frost_chain"), 0.0, None, true));
            }
            true
        }

        "bronze_mech_door" => {
            // 古墓青铜机关门 (Ancient Taotie Bronze Double Gate with Rotating Bagua Lock)
            for (idx, side) in [-1.0f32, 1.0].into_iter().enumerate() {
                let (v, f) = make_box(0.74, 1.82, 0.22, [side * 0.42, 0.91, 0.0], 0.02);
                model.add_part(make_mesh_part(format!("bmd_leaf_{idx}"), "root", v, f, c_sec, MaterialSpec::metal("ancient_bronze"), 0.22, None, true));
                let (v, f) = make_box(0.28, 2.02, 0.36, [side * 0.94, 1.01, 0.0], 0.02);
                model.add_part(make_mesh_part(format!("bmd_jamb_{idx}"), "root", v, f, c_stone, mat_stone.clone(), 0.22, None, true));
            }
            let (v, f) = make_box(2.26, 0.32, 0.44, [0.0, 1.98, 0.0], 0.03);
            model.add_part(make_mesh_part("bmd_lintel", "root", v, f, c_stone, mat_stone.clone(), 0.20, None, true));
            let (v, f) = make_torus(0.34, 0.044, 18, 6, [0.0, 1.04, 0.16], true);
            model.add_part(make_mesh_part("bmd_lock", "prop_top", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            true
        }

        _ => false,
    }
}
