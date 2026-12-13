//! Procedural 3D Guofeng crafting materials & enlightenment orb builders for XianForge.
//!
//! Supported `item.type` values:
//! - `spirit_wood`    — 盘根发光灵木段
//! - `cloud_silk`     — 流光云锦丝卷
//! - `ore_ingot`      — 棱面灵矿 / 星纹钢坯
//! - `amber_shard`    — 雷电 / 寒髓晶核
//! - `spirit_essence` — 太虚先天双环灵魄
//! - `salvage_dust`   — 琉璃瓷碗盛放星辉灵尘
//! - `enlighten_orb`  — 四流派点化符文灵石

use std::f32::consts::TAU;

use crate::core::ir::{make_mesh_part, AssetModel, MaterialSpec, ShaderType};
use crate::core::math3d::Vec3;
use crate::core::palette::mix_rgb;
use crate::core::primitives::{
    make_box, make_crystal, make_cylinder, make_lathe, make_ribbon, make_sphere, make_torus,
    make_tube, xform_verts,
};

/// Resolved RGB palette colors passed from `build_item` to sub-builders.
#[derive(Debug, Clone, Copy)]
pub struct ItemPaletteRgb {
    pub pri: Vec3,
    pub sec: Vec3,
    pub acc: Vec3,
    pub rib: Vec3,
    pub glow: Vec3,
}

/// Dispatch crafting material & enlightenment stone 3D shapes. Returns `true` if handled.
pub fn try_build_material_item(
    itype: &str,
    model: &mut AssetModel,
    p: &ItemPaletteRgb,
) -> bool {
    let mat_gold = MaterialSpec::gold("mat_gold");
    let mat_jade = MaterialSpec::jade("mat_jade", 0.16);
    let mat_wood = MaterialSpec {
        name: "mat_wood".into(),
        shader: ShaderType::Cloth,
        roughness: 0.64,
        ..Default::default()
    };
    let mat_glow = MaterialSpec::glow("mat_glow", 0.82, 1.0, false);

    match itype {
        "spirit_wood" => {
            // Curved gnarled sacred wood log with luminous spirit bark veins & bud leaves
            let trunk = [
                Vec3::new(-0.24, -0.22, -0.02),
                Vec3::new(-0.08, -0.06, 0.04),
                Vec3::new(0.08, 0.08, -0.02),
                Vec3::new(0.24, 0.24, 0.03),
            ];
            let (v, f) = make_tube(&trunk, &[0.10, 0.115, 0.095, 0.075], 14, 6, 1.0, true);
            model.add_part(make_mesh_part(
                "wood_trunk", "item_root", v, f, p.pri, mat_wood.clone(), 0.22, Some(p.sec), false,
            ));
            let branch = [
                Vec3::new(-0.02, -0.02, 0.02),
                Vec3::new(-0.14, 0.12, 0.06),
                Vec3::new(-0.22, 0.24, 0.02),
            ];
            let (v, f) = make_tube(&branch, &[0.055, 0.042, 0.022], 10, 4, 1.0, true);
            model.add_part(make_mesh_part(
                "wood_branch", "item_root", v, f, mix_rgb(p.pri, p.sec, 0.25), mat_wood, 0.15, None, false,
            ));
            let (v, f) = make_torus(0.118, 0.018, 20, 8, [0.0, 0.01, 0.01], false);
            let v = xform_verts(v, [0.0; 3], [0.0, 0.0, -42.0], [1.0; 3]);
            model.add_part(make_mesh_part("wood_gold_band", "item_root", v, f, p.acc, mat_gold, 0.0, None, false));
            for (i, pos, rot) in [
                (0, [-0.22, 0.27, 0.03], [15.0, 20.0, 30.0]),
                (1, [0.25, 0.28, 0.04], [-10.0, -15.0, -25.0]),
                (2, [0.04, 0.12, 0.09], [25.0, 0.0, -10.0]),
            ] {
                let (v, f) = make_crystal(0.052, 0.13, 6, [0.0; 3]);
                let v = xform_verts(v, pos, rot, [1.0; 3]);
                model.add_part(make_mesh_part(
                    format!("wood_spirit_bud_{i}"), "item_root", v, f, p.glow, mat_glow.clone(), 0.0, Some(p.sec), true,
                ));
            }
            let (v, f) = make_torus(0.32, 0.012, 24, 6, [0.0, 0.02, 0.0], false);
            model.add_part(make_mesh_part("wood_aura", "item_root", v, f, p.glow, mat_glow, 0.0, None, false));
            true
        }

        "cloud_silk" => {
            // Rolled lustrous silk bolt with golden ribbon band and draped flowing cloth tail
            let (v, f) = make_cylinder(0.145, 0.145, 0.46, 20, 1.0, -0.23, true, true);
            let v = xform_verts(v, [0.0, 0.04, 0.0], [12.0, 18.0, 68.0], [1.0; 3]);
            model.add_part(make_mesh_part(
                "silk_bolt", "item_root", v, f, p.pri, MaterialSpec::silk("cloud_silk"), 0.18, Some(p.sec), false,
            ));
            let (v, f) = make_cylinder(0.055, 0.055, 0.54, 14, 1.0, -0.27, true, true);
            let v = xform_verts(v, [0.0, 0.04, 0.0], [12.0, 18.0, 68.0], [1.0; 3]);
            model.add_part(make_mesh_part("silk_roller", "item_root", v, f, p.acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.155, 0.022, 22, 8, [0.0; 3], false);
            let v = xform_verts(v, [0.0, 0.04, 0.0], [12.0, 18.0, 68.0], [1.0; 3]);
            model.add_part(make_mesh_part("silk_tie_ring", "item_root", v, f, p.rib, MaterialSpec::silk("silk_tie"), 0.0, None, false));
            let (v, f) = make_ribbon(
                &[
                    Vec3::new(0.04, 0.02, 0.12),
                    Vec3::new(0.14, -0.10, 0.14),
                    Vec3::new(0.06, -0.24, 0.08),
                    Vec3::new(-0.08, -0.32, 0.04),
                ],
                &[0.14, 0.16, 0.13, 0.08],
                0.012,
                5,
            );
            model.add_part(make_mesh_part(
                "silk_tail", "item_root", v, f, mix_rgb(p.pri, p.sec, 0.45), MaterialSpec::silk("silk_tail"), 0.12, Some(p.glow), false,
            ));
            let (v, f) = make_torus(0.31, 0.012, 24, 6, [0.0, -0.02, 0.0], false);
            model.add_part(make_mesh_part("silk_aura", "item_root", v, f, p.glow, mat_glow, 0.0, None, false));
            true
        }

        "ore_ingot" => {
            // Faceted star-steel / deep-sea ore chunk with metallic bevels & glowing mineral veins
            let (v, f) = make_box(0.42, 0.24, 0.30, [0.0, -0.06, 0.0], 0.042);
            let v = xform_verts(v, [0.0; 3], [10.0, 24.0, -8.0], [1.0; 3]);
            model.add_part(make_mesh_part(
                "ore_body", "item_root", v, f, p.pri, MaterialSpec::metal("ore_metal"), 0.24, Some(p.sec), true,
            ));
            let (v, f) = make_box(0.24, 0.08, 0.16, [0.0, 0.07, 0.02], 0.016);
            let v = xform_verts(v, [0.0; 3], [10.0, 24.0, -8.0], [1.0; 3]);
            model.add_part(make_mesh_part("ore_star_plate", "item_root", v, f, p.acc, mat_gold, 0.0, None, true));
            for (i, pos, rot, r, h) in [
                (0, [-0.12, 0.14, 0.04], [12.0, 10.0, 22.0], 0.075, 0.24),
                (1, [0.11, 0.16, -0.03], [-8.0, -18.0, -18.0], 0.082, 0.27),
                (2, [0.02, 0.12, 0.10], [22.0, 5.0, -6.0], 0.055, 0.18),
            ] {
                let (v, f) = make_crystal(r, h, 6, [0.0; 3]);
                let v = xform_verts(v, pos, rot, [1.0; 3]);
                model.add_part(make_mesh_part(
                    format!("ore_vein_{i}"), "item_root", v, f, p.glow, mat_jade.clone(), 0.0, Some(p.sec), true,
                ));
            }
            let (v, f) = make_torus(0.32, 0.013, 24, 6, [0.0, 0.02, 0.0], false);
            model.add_part(make_mesh_part("ore_aura", "item_root", v, f, p.glow, mat_glow, 0.0, None, false));
            true
        }

        "amber_shard" => {
            // Radiant thunder-amber / kunlun-frost crystalline cluster with floating seal ring
            let (v, f) = make_crystal(0.16, 0.54, 6, [0.0, 0.02, 0.0]);
            model.add_part(make_mesh_part(
                "amber_main", "item_root", v, f, p.pri, mat_jade.clone(), 0.10, Some(p.glow), true,
            ));
            let (v, f) = make_sphere(0.085, 0.11, 0.085, 10, 14, [0.0, 0.02, 0.0]);
            model.add_part(make_mesh_part("amber_heart", "item_root", v, f, p.glow, mat_glow.clone(), 0.0, None, false));
            for (i, pos, rot, r, h) in [
                (0, [-0.16, -0.05, 0.05], [10.0, 18.0, 30.0], 0.085, 0.32),
                (1, [0.16, -0.04, -0.04], [-10.0, -22.0, -28.0], 0.090, 0.34),
                (2, [0.02, -0.10, 0.14], [28.0, 0.0, 8.0], 0.068, 0.24),
            ] {
                let (v, f) = make_crystal(r, h, 6, [0.0; 3]);
                let v = xform_verts(v, pos, rot, [1.0; 3]);
                model.add_part(make_mesh_part(
                    format!("amber_shard_{i}"), "item_root", v, f, mix_rgb(p.pri, p.sec, 0.35), mat_jade.clone(), 0.0, Some(p.glow), true,
                ));
            }
            let (v, f) = make_torus(0.28, 0.017, 24, 8, [0.0; 3], false);
            let v = xform_verts(v, [0.0, 0.02, 0.0], [28.0, 0.0, -22.0], [1.0; 3]);
            model.add_part(make_mesh_part("amber_ring", "item_root", v, f, p.acc, mat_gold, 0.0, None, false));
            true
        }

        "spirit_essence" => {
            // Primordial Taixu dual-ring celestial essence orb with 4 orbiting crystal satellites
            let (v, f) = make_sphere(0.145, 0.145, 0.145, 14, 20, [0.0, 0.02, 0.0]);
            model.add_part(make_mesh_part("essence_core", "item_root", v, f, p.glow, mat_glow.clone(), 0.0, Some(p.sec), false));
            for (i, rot) in [(0, [36.0, 0.0, 28.0]), (1, [-36.0, 25.0, -32.0])] {
                let (v, f) = make_torus(0.26 + i as f32 * 0.04, 0.020, 26, 8, [0.0; 3], false);
                let v = xform_verts(v, [0.0, 0.02, 0.0], rot, [1.0; 3]);
                model.add_part(make_mesh_part(
                    format!("essence_ring_{i}"), "item_root", v, f, if i == 0 { p.acc } else { p.pri }, mat_gold.clone(), 0.0, None, false,
                ));
            }
            for i in 0..4 {
                let ang = (i as f32) * (TAU / 4.0) + 0.4;
                let (v, f) = make_crystal(0.042, 0.11, 6, [0.30 * ang.cos(), 0.02 + 0.08 * ang.sin(), 0.24 * ang.sin()]);
                model.add_part(make_mesh_part(
                    format!("essence_sat_{i}"), "item_root", v, f, p.sec, mat_glow.clone(), 0.0, None, true,
                ));
            }
            true
        }

        "salvage_dust" => {
            // Glazed porcelain alchemical bowl brimming with shimmering stardust grains
            let bowl_prof = [
                (0.12, -0.22), (0.16, -0.18), (0.26, -0.08), (0.29, 0.04),
                (0.27, 0.07), (0.23, 0.03), (0.16, -0.06), (0.04, -0.10),
            ];
            let (v, f) = make_lathe(&bowl_prof, 24, 1.0, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part("dust_bowl", "item_root", v, f, p.pri, mat_jade, 0.20, Some(p.sec), false));
            let (v, f) = make_torus(0.275, 0.018, 24, 8, [0.0, 0.055, 0.0], false);
            model.add_part(make_mesh_part("dust_bowl_rim", "item_root", v, f, p.acc, mat_gold, 0.0, None, false));
            let (v, f) = make_sphere(0.21, 0.11, 0.21, 10, 16, [0.0, 0.05, 0.0]);
            model.add_part(make_mesh_part("dust_mound", "item_root", v, f, p.glow, mat_glow.clone(), 0.0, Some(p.sec), false));
            for i in 0..6 {
                let ang = i as f32 * (TAU / 6.0);
                let r = 0.11 + (i % 2) as f32 * 0.05;
                let y = 0.16 + (i % 3) as f32 * 0.06;
                let (v, f) = make_crystal(0.026, 0.065, 6, [r * ang.cos(), y, r * ang.sin()]);
                model.add_part(make_mesh_part(
                    format!("dust_spark_{i}"), "item_root", v, f, p.sec, mat_glow.clone(), 0.0, None, true,
                ));
            }
            true
        }

        "enlighten_orb" => {
            // Octagonal school enlightenment rune stone with floating crystal spire & cardinal beads
            let (v, f) = make_cylinder(0.25, 0.22, 0.12, 8, 1.0, -0.24, true, true);
            model.add_part(make_mesh_part("enl_base", "item_root", v, f, p.pri, MaterialSpec::metal("enl_stone"), 0.22, Some(p.sec), true));
            let (v, f) = make_crystal(0.14, 0.38, 8, [0.0, 0.06, 0.0]);
            model.add_part(make_mesh_part("enl_core", "item_root", v, f, p.glow, mat_jade, 0.0, Some(p.sec), true));
            let (v, f) = make_torus(0.26, 0.018, 24, 8, [0.0; 3], false);
            let v = xform_verts(v, [0.0, 0.06, 0.0], [22.0, 0.0, -18.0], [1.0; 3]);
            model.add_part(make_mesh_part("enl_halo", "item_root", v, f, p.acc, mat_gold, 0.0, None, false));
            for i in 0..4 {
                let ang = i as f32 * (TAU / 4.0);
                let (v, f) = make_sphere(0.036, 0.036, 0.036, 8, 10, [0.24 * ang.cos(), -0.15, 0.24 * ang.sin()]);
                model.add_part(make_mesh_part(format!("enl_bead_{i}"), "item_root", v, f, p.glow, mat_glow.clone(), 0.0, None, false));
            }
            true
        }

        _ => false,
    }
}
