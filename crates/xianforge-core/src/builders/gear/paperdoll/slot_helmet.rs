//! All 6 distinct Guofeng Helmet / Headgear styles bound cleanly to `head`:
//! `crown_jade`, `helm_warlord`, `diadem_thunder`, `headband_phoenix`, `hat_bamboo`, `hairpin_frost`.

use std::f32::consts::TAU;

use crate::core::ir::{make_mesh_part, MaterialSpec, MeshPart};
use crate::core::math3d::Vec3;
use crate::core::palette::hex_to_rgb;
use crate::core::primitives::{
    make_crystal, make_cylinder, make_lathe, make_ribbon, make_sphere, make_torus, xform_verts,
};

use super::{HeroBodyMetrics, PaperDollPieceSpec};

pub fn build_helmet_parts(spec: &PaperDollPieceSpec, m: &HeroBodyMetrics) -> Vec<MeshPart> {
    let mut parts = Vec::new();
    let hs = m.head_scale;
    let rx = 0.175 * hs;
    let ry = 0.180 * hs;
    let rz = 0.168 * hs;
    let cy = 0.175 * hs;

    let c_pri = hex_to_rgb(&spec.primary_color);
    let c_sec = hex_to_rgb(&spec.secondary_color);
    let c_acc = hex_to_rgb(&spec.accent_color);

    let mat_gold = MaterialSpec::gold("eq_helm_gold");
    let mat_metal = MaterialSpec::metal("eq_helm_metal");
    let mat_jade = MaterialSpec::jade("eq_helm_jade", 0.16);
    let mat_cloth = MaterialSpec::cloth("eq_helm_cloth");
    let mat_silk = MaterialSpec::silk("eq_helm_silk");
    let mat_glow = MaterialSpec::glow("eq_helm_glow", 0.65, 1.0, false);

    match spec.visual_preset.as_str() {
        "hat_bamboo" => {
            // Wide-brimmed wuxia woven bamboo hat + jade finial + twin side tassels
            let hat_y = cy + ry * 0.68;
            let prof = [(rx * 1.98, 0.0), (rx * 1.50, 0.056), (rx * 0.92, 0.118), (rx * 0.34, 0.162), (0.015, 0.182)];
            let (v, f) = make_lathe(&prof, 26, 1.0, true, true, [0.0, hat_y, -0.015], (0.0, TAU));
            parts.push(make_mesh_part("eq_helm_bamboo_cone", "head", v, f, c_sec, mat_cloth.clone(), 0.22, Some(c_pri), false));
            let (v, f) = make_torus(rx * 1.95, 0.014, 28, 6, [0.0, hat_y, -0.015], false);
            parts.push(make_mesh_part("eq_helm_bamboo_rim", "head", v, f, c_pri, mat_cloth, 0.0, None, false));
            let (v, f) = make_sphere(0.026, 0.028, 0.026, 8, 12, [0.0, hat_y + 0.188, -0.015]);
            parts.push(make_mesh_part("eq_helm_bamboo_finial", "head", v, f, c_acc, mat_jade, 0.0, None, false));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_ribbon(
                    &[Vec3::new(side * rx * 1.60, hat_y, 0.0), Vec3::new(side * rx * 1.68, hat_y - 0.14, -0.02), Vec3::new(side * rx * 1.62, hat_y - 0.26, -0.03)],
                    &[0.012, 0.015, 0.008],
                    0.005,
                    4,
                );
                parts.push(make_mesh_part(format!("eq_helm_hat_tassel_{tag}"), "head", v, f, c_acc, mat_silk.clone(), 0.0, None, false));
            }
        }
        "helm_warlord" => {
            // Full iron warlord dome + upturned gilded visor + twin iron side-wings + sweeping crimson war plume
            let prof = [(rx * 1.13, 0.0), (rx * 1.16, 0.052), (rx * 1.04, 0.125), (rx * 0.65, 0.185), (0.018, 0.210)];
            let (v, f) = make_lathe(&prof, 22, rz / rx, true, true, [0.0, cy + ry * 0.36, -0.020], (0.0, TAU));
            parts.push(make_mesh_part("eq_helm_dome", "head", v, f, c_pri, mat_metal, 0.18, Some(c_sec), false));
            let (v, f) = make_torus(rx * 1.14, 0.018, 24, 8, [0.0, cy + ry * 0.38, -0.020], false);
            let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, rz / rx]);
            parts.push(make_mesh_part("eq_helm_brow_guard", "head", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_ribbon(
                    &[Vec3::new(side * rx * 1.10, cy + ry * 0.56, 0.02), Vec3::new(side * rx * 1.48, cy + ry * 0.96, -0.04), Vec3::new(side * rx * 1.62, cy + ry * 1.24, -0.10)],
                    &[0.028, 0.042, 0.012],
                    0.010,
                    4,
                );
                parts.push(make_mesh_part(format!("eq_helm_wing_{tag}"), "head", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            }
            let (v, f) = make_ribbon(
                &[Vec3::new(0.0, cy + ry * 0.36 + 0.215, -0.020), Vec3::new(0.0, cy + ry * 0.36 + 0.295, -0.105), Vec3::new(0.0, cy + ry * 0.36 + 0.220, -0.220)],
                &[0.022, 0.038, 0.012],
                0.012,
                4,
            );
            parts.push(make_mesh_part("eq_helm_plume", "head", v, f, hex_to_rgb("#C93232"), mat_silk, 0.0, None, false));
        }
        "diadem_thunder" => {
            // Tall three-prong star-moon purple-gold Taoist diadem + floating glowing thunder orb over brow
            let base_y = cy + ry * 0.92;
            let (v, f) = make_lathe(&[(0.056, 0.0), (0.074, 0.055), (0.064, 0.110), (0.046, 0.128)], 16, 1.0, true, true, [0.0, base_y, -0.038], (0.0, TAU));
            parts.push(make_mesh_part("eq_helm_thunder_crown", "head", v, f, c_pri, mat_gold.clone(), 0.0, Some(c_sec), false));
            for &(ang_x, h_scale, tag) in &[(-0.052f32, 0.85, "r"), (0.0, 1.18, "c"), (0.052, 0.85, "l")] {
                let (v, f) = make_crystal(0.016, 0.110 * h_scale, 6, [0.0; 3]);
                let v = xform_verts(v, [ang_x, base_y + 0.115, -0.018], [10.0, 0.0, -ang_x * 260.0], [1.0; 3]);
                parts.push(make_mesh_part(format!("eq_helm_prong_{tag}"), "head", v, f, c_acc, mat_glow.clone(), 0.0, None, false));
            }
            let (v, f) = make_sphere(0.024, 0.024, 0.024, 10, 12, [0.0, cy + 0.145 * hs, rz * 1.04]);
            parts.push(make_mesh_part("eq_helm_thunder_orb", "head", v, f, c_acc, mat_glow, 0.0, None, false));
        }
        "headband_phoenix" => {
            // Woven crimson-gold heroic martial forehead band + front phoenix crest + twin sweeping phoenix tail feathers
            let (v, f) = make_torus(rx * 1.02, 0.019, 26, 8, [0.0, cy + 0.125 * hs, -0.016], false);
            let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, (rz / rx) * 1.0]);
            parts.push(make_mesh_part("eq_helm_phoenix_band", "head", v, f, c_pri, mat_silk.clone(), 0.0, Some(c_acc), false));
            let (v, f) = make_crystal(0.020, 0.064, 6, [0.0; 3]);
            let v = xform_verts(v, [0.0, cy + 0.155 * hs, rz * 1.00], [-14.0, 0.0, 0.0], [1.0; 3]);
            parts.push(make_mesh_part("eq_helm_phoenix_crest", "head", v, f, c_acc, mat_gold, 0.0, None, false));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_ribbon(
                    &[Vec3::new(side * rx * 0.96, cy + 0.125 * hs, 0.0), Vec3::new(side * rx * 1.38, cy + 0.210 * hs, -0.10), Vec3::new(side * rx * 1.56, cy + 0.290 * hs, -0.22)],
                    &[0.020, 0.032, 0.010],
                    0.007,
                    5,
                );
                parts.push(make_mesh_part(format!("eq_helm_phoenix_feather_{tag}"), "head", v, f, c_pri, mat_silk.clone(), 0.0, Some(c_acc), false));
            }
        }
        "hairpin_frost" => {
            // Ornate twin-wing ice-crystal tiara + dangling frost-pearl step-shake ornaments (`步摇`)
            let (v, f) = make_torus(rx * 0.98, 0.012, 24, 6, [0.0, cy + 0.138 * hs, -0.012], false);
            let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, (rz / rx) * 0.98]);
            parts.push(make_mesh_part("eq_helm_frost_tiara", "head", v, f, c_pri, mat_gold.clone(), 0.0, None, false));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_crystal(0.018, 0.088, 6, [0.0; 3]);
                let v = xform_verts(v, [side * rx * 0.68, cy + ry * 1.02, 0.020], [8.0, 0.0, side * -38.0], [1.0; 3]);
                parts.push(make_mesh_part(format!("eq_helm_frost_wing_{tag}"), "head", v, f, c_sec, mat_glow.clone(), 0.0, None, false));
                let (v, f) = make_cylinder(0.004, 0.004, 0.115, 6, 1.0, -0.115, true, true);
                let v = xform_verts(v, [side * rx * 1.02, cy + ry * 0.65, 0.030], [0.0; 3], [1.0; 3]);
                parts.push(make_mesh_part(format!("eq_helm_buyao_chain_{tag}"), "head", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
                let (v, f) = make_sphere(0.016, 0.018, 0.016, 8, 10, [side * rx * 1.02, cy + ry * 0.65 - 0.120, 0.030]);
                parts.push(make_mesh_part(format!("eq_helm_buyao_pearl_{tag}"), "head", v, f, c_sec, mat_jade.clone(), 0.0, None, false));
            }
        }
        _ => {
            // `crown_jade`: Classic sculpted lotus-petal white-jade Taoist crown + silk circlet + horizontal gold pin
            let (v, f) = make_torus(rx * 1.01, 0.014, 26, 8, [0.0, cy + 0.128 * hs, -0.018], false);
            let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, (rz / rx) * 0.99]);
            parts.push(make_mesh_part("eq_helm_circlet", "head", v, f, c_sec, mat_silk, 0.0, None, false));
            let (v, f) = make_sphere(0.020, 0.024, 0.016, 8, 10, [0.0, cy + 0.130 * hs, rz * 0.98]);
            parts.push(make_mesh_part("eq_helm_brow_gem", "head", v, f, c_acc, mat_jade.clone(), 0.0, None, false));
            let (v, f) = make_lathe(&[(0.052, 0.0), (0.066, 0.052), (0.058, 0.092), (0.044, 0.106)], 16, 1.0, true, true, [0.0, cy + ry * 0.94, -0.045], (0.0, TAU));
            parts.push(make_mesh_part("eq_helm_crown", "head", v, f, c_pri, mat_jade, 0.0, Some(c_acc), false));
            let (v, f) = make_cylinder(0.008, 0.008, 0.22, 8, 1.0, 0.0, true, true);
            let v = xform_verts(v, [0.0, cy + ry * 1.06, -0.045], [0.0, 0.0, 90.0], [1.0; 3]);
            parts.push(make_mesh_part("eq_helm_hairpin", "head", v, f, c_acc, mat_gold, 0.0, None, false));
        }
    }

    parts
}
