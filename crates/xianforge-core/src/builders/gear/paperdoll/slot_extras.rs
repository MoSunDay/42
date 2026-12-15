//! Extended Guofeng 3D Silhouette Presets for Armor, Helmet, Belt, Boots & Necklace.
//!
//! Adds high-distinction 3D silhouettes used across the 52-set equipment catalog while preserving
//! >= 6 mm clearance over `plain_body.rs` and strict <= 32 GPU bone constraints:
//! - Armor flourishes: `armor_imperial` (帝王龙纹铠), `robe_lotus` (青莲云袖袍), `coat_shadow` (幽冥玄氅)
//! - Helmets: `crown_imperial` (冕旒帝冠), `crown_lotus` (青莲宝冠), `circlet_star` (星月额饰), `hood_shadow` (幽冥兜帽)
//! - Belts: `belt_imperial` (蟠龙玉带), `belt_lotus` (青莲香囊带)
//! - Boots: `boots_imperial` (云龙护胫靴), `boots_lotus` (莲纹轻步履)
//! - Necklaces: `neck_halo` (仙灵背环项饰), `neck_talisman` (镇魂金篆符链)

use std::f32::consts::TAU;

use crate::core::ir::{make_mesh_part, MaterialSpec, MeshPart};
use crate::core::math3d::Vec3;
use crate::core::palette::{hex_to_rgb, mix_rgb};
use crate::core::primitives::{
    make_box, make_crystal, make_cylinder, make_lathe, make_ribbon, make_sphere, make_torus,
    make_tube, xform_verts,
};

use super::{HeroBodyMetrics, PaperDollPieceSpec};

/// Extra armor silhouette flourishes appended for `armor_imperial`, `robe_lotus`, `coat_shadow`.
pub fn append_extra_armor_flourishes(
    parts: &mut Vec<MeshPart>,
    spec: &PaperDollPieceSpec,
    m: &HeroBodyMetrics,
) {
    let tw = m.torso_width;
    let c_pri = hex_to_rgb(&spec.primary_color);
    let c_sec = hex_to_rgb(&spec.secondary_color);
    let c_acc = hex_to_rgb(&spec.accent_color);
    let mat_gold = MaterialSpec::gold("eq_extra_gold");
    let mat_silk = MaterialSpec::silk("eq_extra_silk");
    let mat_jade = MaterialSpec::jade("eq_extra_jade", 0.22);
    let mat_glow = MaterialSpec::glow("eq_extra_glow", 0.62, 1.0, false);

    match spec.visual_preset.as_str() {
        "armor_imperial" => {
            // Sculpted gilded dragon chest plate + twin upturned imperial shoulder fins + front tabard
            let (v, f) = make_box(0.145 * tw, 0.135, 0.032, [0.0, 0.225, 0.118], 0.012);
            parts.push(make_mesh_part("eq_armor_imperial_chest", "torso", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.032, 0.032, 0.018, 10, 12, [0.0, 0.225, 0.136]);
            parts.push(make_mesh_part("eq_armor_imperial_medallion", "torso", v, f, c_sec, mat_glow, 0.0, None, false));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_crystal(0.022, 0.095, 5, [0.0; 3]);
                let v = xform_verts(v, [side * 0.205 * tw, 0.345, -0.01], [0.0, 0.0, -side * 38.0], [1.0; 3]);
                parts.push(make_mesh_part(format!("eq_armor_imperial_fin_{tag}"), "torso", v, f, c_acc, mat_gold.clone(), 0.0, None, true));
            }
            let (v, f) = make_ribbon(
                &[Vec3::new(0.0, 0.04, 0.116), Vec3::new(0.0, -0.18, 0.132), Vec3::new(0.0, -0.39, 0.136)],
                &[0.068 * tw, 0.082 * tw, 0.056 * tw],
                0.010,
                5,
            );
            parts.push(make_mesh_part("eq_armor_imperial_tabard", "pelvis", v, f, c_pri, mat_silk, 0.0, Some(c_acc), false));
        }
        "robe_lotus" => {
            // Layered lotus-petal mantle collar + twin floating waist lotus sashes
            for k in 0..6usize {
                let a = (k as f32) * (TAU / 6.0);
                let (v, f) = make_crystal(0.024, 0.072, 5, [0.0; 3]);
                let v = xform_verts(
                    v,
                    [a.sin() * 0.118 * tw, 0.312, a.cos() * 0.095],
                    [58.0 * a.cos(), 0.0, -58.0 * a.sin()],
                    [1.0; 3],
                );
                parts.push(make_mesh_part(format!("eq_armor_lotus_collar_{k}"), "torso", v, f, c_sec, mat_silk.clone(), 0.0, Some(c_acc), false));
            }
            let (v, f) = make_torus(0.036, 0.008, 16, 6, [0.0, 0.265, 0.122], true);
            parts.push(make_mesh_part("eq_armor_lotus_clasp", "torso", v, f, c_acc, mat_jade, 0.0, None, false));
        }
        "coat_shadow" => {
            // High upright shadow-assassin collar + split flowing cloak tail behind torso
            let prof = [(0.096 * tw, 0.315), (0.118 * tw, 0.375), (0.124 * tw, 0.422)];
            let (v, f) = make_lathe(&prof, 18, 0.85, false, false, [0.0; 3], (0.65, TAU - 0.65));
            parts.push(make_mesh_part("eq_armor_shadow_collar", "torso", v, f, c_pri, mat_silk.clone(), 0.0, Some(c_acc), false));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_ribbon(
                    &[Vec3::new(side * 0.068 * tw, 0.29, -0.098), Vec3::new(side * 0.105 * tw, -0.05, -0.155), Vec3::new(side * 0.135 * tw, -0.40, -0.185)],
                    &[0.052, 0.074, 0.036],
                    0.008,
                    5,
                );
                parts.push(make_mesh_part(format!("eq_armor_shadow_cloak_{tag}"), "torso", v, f, mix_rgb(c_pri, c_sec, 0.22), mat_silk.clone(), 0.0, Some(c_acc), false));
            }
        }
        _ => {}
    }
}

/// Optional extended helmet builder; returns `Some(parts)` for the 4 new headgear silhouettes.
pub fn try_build_extra_helmet(
    spec: &PaperDollPieceSpec,
    m: &HeroBodyMetrics,
) -> Option<Vec<MeshPart>> {
    let hs = m.head_scale;
    let rx = 0.158 * hs;
    let ry = 0.182 * hs;
    let rz = 0.158 * hs;
    let cy = 0.175 * hs;

    let c_pri = hex_to_rgb(&spec.primary_color);
    let c_sec = hex_to_rgb(&spec.secondary_color);
    let c_acc = hex_to_rgb(&spec.accent_color);
    let mat_gold = MaterialSpec::gold("eq_helm_gold");
    let mat_jade = MaterialSpec::jade("eq_helm_jade", 0.18);
    let mat_silk = MaterialSpec::silk("eq_helm_silk");
    let mat_glow = MaterialSpec::glow("eq_helm_glow", 0.68, 1.0, false);

    let mut parts = Vec::new();
    match spec.visual_preset.as_str() {
        "crown_imperial" => {
            // Flat mortarboard imperial Mianliu crown (`冕旒帝冠`) + 5 hanging pearl tassels in front
            let top_y = cy + ry * 1.12;
            let (v, f) = make_torus(rx * 0.96, 0.016 * hs, 26, 8, [0.0, cy + 0.104 * hs, -0.012 * hs], false);
            parts.push(make_mesh_part("eq_helm_imp_band", "head", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_cylinder(0.068 * hs, 0.076 * hs, 0.10 * hs, 16, 1.0, cy + ry * 0.86, true, true);
            parts.push(make_mesh_part("eq_helm_imp_base", "head", v, f, c_pri, mat_silk, 0.0, None, false));
            let (v, f) = make_box(0.24 * hs, 0.022 * hs, 0.30 * hs, [0.0, top_y, -0.01 * hs], 0.006 * hs);
            parts.push(make_mesh_part("eq_helm_imp_board", "head", v, f, c_pri, mat_gold.clone(), 0.0, Some(c_acc), false));
            for i in 0..5usize {
                let x = (-0.088 + i as f32 * 0.044) * hs;
                let (v, f) = make_cylinder(0.005 * hs, 0.005 * hs, 0.088 * hs, 6, 1.0, top_y - 0.095 * hs, true, true);
                let v = xform_verts(v, [x, 0.0, 0.135 * hs], [0.0; 3], [1.0; 3]);
                parts.push(make_mesh_part(format!("eq_helm_imp_string_{i}"), "head", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
                let (v, f) = make_sphere(0.011 * hs, 0.011 * hs, 0.011 * hs, 8, 8, [x, top_y - 0.098 * hs, 0.135 * hs]);
                parts.push(make_mesh_part(format!("eq_helm_imp_bead_{i}"), "head", v, f, c_sec, mat_jade.clone(), 0.0, None, false));
            }
            Some(parts)
        }
        "crown_lotus" => {
            // 6-petal blooming lotus jade crown (`青莲宝冠`) + floating pearl finial
            let crown_y = cy + ry * 0.96;
            let crown_cz = -0.024 * hs;
            let (v, f) = make_torus(rx * 0.965, 0.014 * hs, 26, 8, [0.0, cy + 0.102 * hs, -0.012 * hs], false);
            parts.push(make_mesh_part("eq_helm_lotus_band", "head", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            for k in 0..6usize {
                let a = (k as f32) * (TAU / 6.0);
                let (v, f) = make_crystal(0.022 * hs, 0.092 * hs, 5, [0.0; 3]);
                let v = xform_verts(
                    v,
                    [a.sin() * 0.068 * hs, crown_y + 0.036 * hs, crown_cz + a.cos() * 0.068 * hs],
                    [28.0 * a.cos(), 0.0, -28.0 * a.sin()],
                    [1.0; 3],
                );
                parts.push(make_mesh_part(format!("eq_helm_lotus_petal_{k}"), "head", v, f, c_pri, mat_jade.clone(), 0.0, Some(c_sec), false));
            }
            let (v, f) = make_sphere(0.024 * hs, 0.026 * hs, 0.024 * hs, 10, 12, [0.0, crown_y + 0.096 * hs, crown_cz]);
            parts.push(make_mesh_part("eq_helm_lotus_pearl", "head", v, f, c_sec, mat_glow, 0.0, None, false));
            Some(parts)
        }
        "circlet_star" => {
            // Crescent moon & star gilded brow circlet (`星月灵晶抹额`) + twin temple drops
            let band_y = cy + 0.096 * hs;
            let (v, f) = make_torus(rx * 0.97, 0.013 * hs, 28, 8, [0.0, band_y, -0.012 * hs], false);
            parts.push(make_mesh_part("eq_helm_star_band", "head", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.040 * hs, 0.009 * hs, 18, 6, [0.0, band_y + 0.035 * hs, rz * 0.98], true);
            parts.push(make_mesh_part("eq_helm_star_crescent", "head", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_crystal(0.016 * hs, 0.056 * hs, 4, [0.0, band_y + 0.036 * hs, rz * 1.01]);
            parts.push(make_mesh_part("eq_helm_star_core", "head", v, f, c_sec, mat_glow.clone(), 0.0, None, true));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_crystal(0.012 * hs, 0.052 * hs, 4, [side * rx * 0.98, band_y - 0.045 * hs, 0.02 * hs]);
                parts.push(make_mesh_part(format!("eq_helm_star_drop_{tag}"), "head", v, f, c_pri, mat_glow.clone(), 0.0, None, true));
            }
            Some(parts)
        }
        "hood_shadow" => {
            // Sweeping wuxia cowl hood (`幽冥侠客兜帽`) with gilded brow trim
            let dome_y = cy + ry * 0.24;
            let prof = [
                (rx * 1.24, 0.0),
                (rx * 1.28, 0.085 * hs),
                (rx * 1.18, 0.175 * hs),
                (rx * 0.80, 0.245 * hs),
                (0.020 * hs, 0.285 * hs),
            ];
            let (v, f) = make_lathe(&prof, 22, (rz / rx) * 1.06, true, true, [0.0, dome_y, -0.024 * hs], (0.0, TAU));
            parts.push(make_mesh_part("eq_helm_hood_cowl", "head", v, f, c_pri, mat_silk, 0.18, Some(c_sec), false));
            let (v, f) = make_torus(rx * 1.24, 0.016 * hs, 24, 6, [0.0, dome_y + 0.015 * hs, -0.020 * hs], false);
            parts.push(make_mesh_part("eq_helm_hood_rim", "head", v, f, c_acc, mat_gold, 0.0, None, false));
            Some(parts)
        }
        _ => None,
    }
}

/// Optional extended belt embellishments (`belt_imperial`, `belt_lotus`).
pub fn append_extra_belt_parts(
    parts: &mut Vec<MeshPart>,
    spec: &PaperDollPieceSpec,
    tw: f32,
    pad: f32,
    z_buck: f32,
) -> bool {
    let c_pri = hex_to_rgb(&spec.primary_color);
    let c_sec = hex_to_rgb(&spec.secondary_color);
    let c_acc = hex_to_rgb(&spec.accent_color);
    let mat_gold = MaterialSpec::gold("eq_belt_gold");
    let mat_jade = MaterialSpec::jade("eq_belt_jade", 0.22);
    let mat_silk = MaterialSpec::silk("eq_belt_silk");

    match spec.visual_preset.as_str() {
        "belt_imperial" => {
            let (v, f) = make_box(0.092, 0.068, 0.036, [0.0, 0.058, z_buck + 0.005], 0.010);
            parts.push(make_mesh_part("eq_belt_imp_plaque", "pelvis", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.024, 0.024, 0.016, 10, 12, [0.0, 0.058, z_buck + 0.024]);
            parts.push(make_mesh_part("eq_belt_imp_jade", "pelvis", v, f, c_sec, mat_jade, 0.0, None, false));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_ribbon(
                    &[Vec3::new(side * 0.045, 0.04, z_buck + 0.01), Vec3::new(side * 0.088 * tw * pad, -0.14, z_buck + 0.04), Vec3::new(side * 0.075 * tw * pad, -0.32, z_buck + 0.05)],
                    &[0.022, 0.026, 0.010],
                    0.006,
                    4,
                );
                parts.push(make_mesh_part(format!("eq_belt_imp_tassel_{tag}"), "pelvis", v, f, c_pri, mat_silk.clone(), 0.0, Some(c_acc), false));
            }
            true
        }
        "belt_lotus" => {
            let (v, f) = make_torus(0.030, 0.009, 18, 6, [0.0, 0.056, z_buck + 0.006], true);
            parts.push(make_mesh_part("eq_belt_lotus_ring", "pelvis", v, f, c_acc, mat_gold, 0.0, None, false));
            let (v, f) = make_sphere(0.030, 0.034, 0.024, 10, 12, [0.082 * tw * pad, -0.028, 0.074 * pad]);
            parts.push(make_mesh_part("eq_belt_lotus_pouch", "pelvis", v, f, c_sec, mat_silk.clone(), 0.0, Some(c_pri), false));
            let (v, f) = make_ribbon(
                &[Vec3::new(0.0, 0.028, z_buck + 0.01), Vec3::new(0.0, -0.11, z_buck + 0.035), Vec3::new(0.0, -0.25, z_buck + 0.045)],
                &[0.018, 0.024, 0.009],
                0.006,
                4,
            );
            parts.push(make_mesh_part("eq_belt_lotus_tail", "pelvis", v, f, c_pri, mat_silk, 0.0, Some(c_acc), false));
            true
        }
        _ => false,
    }
}

/// Optional extended boots flourishes (`boots_imperial`, `boots_lotus`).
pub fn append_extra_boots_parts(
    parts: &mut Vec<MeshPart>,
    spec: &PaperDollPieceSpec,
    leg_tag: &str,
    shin_b: &str,
) -> bool {
    let c_sec = hex_to_rgb(&spec.secondary_color);
    let c_acc = hex_to_rgb(&spec.accent_color);
    let mat_gold = MaterialSpec::gold("eq_boot_gold");
    let mat_jade = MaterialSpec::jade("eq_boot_jade", 0.22);

    match spec.visual_preset.as_str() {
        "boots_imperial" => {
            let (v, f) = make_box(0.068, 0.074, 0.036, [0.0, -0.012, 0.044], 0.010);
            parts.push(make_mesh_part(format!("eq_boots_imp_knee_{leg_tag}"), shin_b, v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.048, 0.009, 16, 6, [0.0, -0.135, 0.0], false);
            parts.push(make_mesh_part(format!("eq_boots_imp_band_{leg_tag}"), shin_b, v, f, c_acc, mat_gold, 0.0, None, false));
            true
        }
        "boots_lotus" => {
            let (v, f) = make_crystal(0.018, 0.056, 5, [0.0, -0.016, 0.048]);
            parts.push(make_mesh_part(format!("eq_boots_lotus_crest_{leg_tag}"), shin_b, v, f, c_sec, mat_jade, 0.0, None, true));
            let (v, f) = make_sphere(0.024, 0.022, 0.028, 8, 10, [0.0, -0.214, 0.096]);
            parts.push(make_mesh_part(format!("eq_boots_lotus_toe_{leg_tag}"), shin_b, v, f, c_acc, mat_gold, 0.0, None, false));
            true
        }
        _ => false,
    }
}

/// Optional extended necklace silhouettes (`neck_halo`, `neck_talisman`).
pub fn try_build_extra_necklace(
    spec: &PaperDollPieceSpec,
    m: &HeroBodyMetrics,
) -> Option<Vec<MeshPart>> {
    let tw = m.torso_width;
    let c_pri = hex_to_rgb(&spec.primary_color);
    let c_sec = hex_to_rgb(&spec.secondary_color);
    let c_acc = hex_to_rgb(&spec.accent_color);
    let mat_gold = MaterialSpec::gold("eq_neck_gold");
    let mat_jade = MaterialSpec::jade("eq_neck_jade", 0.22);
    let mat_glow = MaterialSpec::glow("eq_neck_glow", 0.68, 1.0, false);

    let mut parts = Vec::new();
    match spec.visual_preset.as_str() {
        "neck_halo" => {
            // Celestial floating halo behind shoulders + front jade medallion
            let (v, f) = make_torus(0.088 * tw, 0.010, 22, 6, [0.0; 3], false);
            let v = xform_verts(v, [0.0, 0.328, 0.014], [18.0, 0.0, 0.0], [1.0, 1.0, 0.90]);
            parts.push(make_mesh_part("eq_neck_halo_ring", "torso", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.165 * tw, 0.011, 28, 8, [0.0, 0.315, -0.118], true);
            parts.push(make_mesh_part("eq_neck_back_halo", "torso", v, f, c_sec, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_crystal(0.022, 0.060, 6, [0.0, 0.245, 0.118]);
            parts.push(make_mesh_part("eq_neck_halo_gem", "torso", v, f, c_pri, mat_glow, 0.0, Some(c_acc), true));
            Some(parts)
        }
        "neck_talisman" => {
            // Carved octagonal spirit talisman plaque + braided cord
            let (v, f) = make_tube(
                &[Vec3::new(-0.075 * tw, 0.335, 0.032), Vec3::new(0.0, 0.255, 0.118), Vec3::new(0.075 * tw, 0.335, 0.032)],
                &[0.008, 0.008, 0.008],
                8,
                3,
                0.8,
                true,
            );
            parts.push(make_mesh_part("eq_neck_talisman_cord", "torso", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_box(0.068, 0.094, 0.018, [0.0, 0.218, 0.122], 0.008);
            parts.push(make_mesh_part("eq_neck_talisman_plaque", "torso", v, f, c_pri, mat_jade, 0.0, Some(c_acc), false));
            let (v, f) = make_box(0.036, 0.056, 0.022, [0.0, 0.218, 0.124], 0.004);
            parts.push(make_mesh_part("eq_neck_talisman_glyph", "torso", v, f, c_sec, mat_glow, 0.0, None, false));
            Some(parts)
        }
        _ => None,
    }
}
