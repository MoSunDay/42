//! All 6 distinct Guofeng Helmet / Headgear styles bound cleanly to `head`:
//! `crown_jade`, `helm_warlord`, `diadem_thunder`, `headband_phoenix`, `hat_bamboo`, `hairpin_frost`.
//! All vertical offsets, radii, and decorative elements scale proportionally with `head_scale`.

use std::f32::consts::TAU;

use crate::core::ir::{make_mesh_part, MaterialSpec, MeshPart};
use crate::core::math3d::Vec3;
use crate::core::palette::hex_to_rgb;
use crate::core::primitives::{
    make_crystal, make_cylinder, make_lathe, make_ribbon, make_sphere, make_torus, xform_verts,
};

use super::{HeroBodyMetrics, PaperDollPieceSpec};

pub fn build_helmet_parts(spec: &PaperDollPieceSpec, m: &HeroBodyMetrics) -> Vec<MeshPart> {
    if let Some(extra) = super::slot_extras::try_build_extra_helmet(spec, m) {
        return extra;
    }
    let mut parts = Vec::new();
    let hs = m.head_scale;
    let rx = 0.158 * hs;
    let ry = 0.182 * hs;
    let rz = 0.158 * hs;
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
            let hat_y = cy + ry * 0.72;
            let hat_cz = -0.015 * hs;
            let prof = [
                (rx * 2.04, 0.0),
                (rx * 1.56, 0.068 * hs),
                (rx * 1.00, 0.138 * hs),
                (rx * 0.44, 0.192 * hs),
                (0.016 * hs, 0.218 * hs),
            ];
            let (v, f) = make_lathe(&prof, 28, 1.0, true, true, [0.0, hat_y, hat_cz], (0.0, TAU));
            parts.push(make_mesh_part("eq_helm_bamboo_cone", "head", v, f, c_sec, mat_cloth.clone(), 0.22, Some(c_pri), false));
            let (v, f) = make_torus(rx * 2.01, 0.015 * hs, 28, 6, [0.0, hat_y, hat_cz], false);
            parts.push(make_mesh_part("eq_helm_bamboo_rim", "head", v, f, c_pri, mat_cloth, 0.0, None, false));
            let (v, f) = make_sphere(0.026 * hs, 0.028 * hs, 0.026 * hs, 8, 12, [0.0, hat_y + 0.224 * hs, hat_cz]);
            parts.push(make_mesh_part("eq_helm_bamboo_finial", "head", v, f, c_acc, mat_jade, 0.0, None, false));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_ribbon(
                    &[
                        Vec3::new(side * rx * 1.66, hat_y, 0.0),
                        Vec3::new(side * rx * 1.74, hat_y - 0.14 * hs, -0.02 * hs),
                        Vec3::new(side * rx * 1.68, hat_y - 0.26 * hs, -0.03 * hs),
                    ],
                    &[0.012 * hs, 0.015 * hs, 0.008 * hs],
                    0.005 * hs,
                    4,
                );
                parts.push(make_mesh_part(format!("eq_helm_hat_tassel_{tag}"), "head", v, f, c_acc, mat_silk.clone(), 0.0, None, false));
            }
        }
        "helm_warlord" => {
            // Full iron warlord dome + upturned gilded brow guard + twin iron side-wings + sweeping crimson war plume
            let dome_y = cy + ry * 0.36;
            let dome_cz = -0.016 * hs;
            let prof = [
                (rx * 1.19, 0.0),
                (rx * 1.22, 0.062 * hs),
                (rx * 1.12, 0.136 * hs),
                (rx * 0.78, 0.196 * hs),
                (rx * 0.36, 0.228 * hs),
                (0.018 * hs, 0.242 * hs),
            ];
            let (v, f) = make_lathe(&prof, 24, rz / rx, true, true, [0.0, dome_y, dome_cz], (0.0, TAU));
            parts.push(make_mesh_part("eq_helm_dome", "head", v, f, c_pri, mat_metal, 0.18, Some(c_sec), false));
            let (v, f) = make_torus(rx * 1.21, 0.020 * hs, 26, 8, [0.0, dome_y + 0.012 * hs, dome_cz], false);
            let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, rz / rx]);
            parts.push(make_mesh_part("eq_helm_brow_guard", "head", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_ribbon(
                    &[
                        Vec3::new(side * rx * 1.18, dome_y + 0.044 * hs, 0.018 * hs),
                        Vec3::new(side * rx * 1.56, dome_y + 0.122 * hs, -0.042 * hs),
                        Vec3::new(side * rx * 1.70, dome_y + 0.180 * hs, -0.105 * hs),
                    ],
                    &[0.028 * hs, 0.042 * hs, 0.012 * hs],
                    0.010 * hs,
                    4,
                );
                parts.push(make_mesh_part(format!("eq_helm_wing_{tag}"), "head", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            }
            let (v, f) = make_ribbon(
                &[
                    Vec3::new(0.0, dome_y + 0.244 * hs, dome_cz),
                    Vec3::new(0.0, dome_y + 0.326 * hs, dome_cz - 0.095 * hs),
                    Vec3::new(0.0, dome_y + 0.248 * hs, dome_cz - 0.215 * hs),
                ],
                &[0.022 * hs, 0.038 * hs, 0.012 * hs],
                0.012 * hs,
                4,
            );
            parts.push(make_mesh_part("eq_helm_plume", "head", v, f, hex_to_rgb("#C93232"), mat_silk, 0.0, None, false));
        }
        "diadem_thunder" => {
            // Snug purple-gold brow filigree + flush 3-prong star-moon diadem + glowing brow thunder orb
            let base_y = cy + ry * 0.96;
            let crown_cz = -0.026 * hs;
            let band_y = cy + 0.104 * hs;
            let band_cz = -0.012 * hs;
            let (v, f) = make_torus(rx * 0.965, 0.011 * hs, 28, 8, [0.0, band_y, band_cz], false);
            let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, (rz / rx) * 1.02]);
            parts.push(make_mesh_part("eq_helm_thunder_circlet", "head", v, f, c_pri, mat_gold.clone(), 0.0, Some(c_sec), false));
            let (v, f) = make_lathe(
                &[
                    (0.058 * hs, 0.0),
                    (0.076 * hs, 0.058 * hs),
                    (0.066 * hs, 0.114 * hs),
                    (0.048 * hs, 0.132 * hs),
                ],
                18,
                1.0,
                true,
                true,
                [0.0, base_y, crown_cz],
                (0.0, TAU),
            );
            parts.push(make_mesh_part("eq_helm_thunder_crown", "head", v, f, c_pri, mat_gold.clone(), 0.0, Some(c_sec), false));
            for &(ang_x, h_scale, tag) in &[(-0.052f32, 0.85, "r"), (0.0, 1.18, "c"), (0.052, 0.85, "l")] {
                let (v, f) = make_crystal(0.016 * hs, 0.110 * hs * h_scale, 6, [0.0; 3]);
                let v = xform_verts(v, [ang_x * hs, base_y + 0.120 * hs, crown_cz + 0.014 * hs], [10.0, 0.0, -ang_x * 260.0], [1.0; 3]);
                parts.push(make_mesh_part(format!("eq_helm_prong_{tag}"), "head", v, f, c_acc, mat_glow.clone(), 0.0, None, false));
            }
            let (v, f) = make_sphere(0.022 * hs, 0.022 * hs, 0.022 * hs, 10, 12, [0.0, band_y + 0.008 * hs, band_cz + rz * 1.02]);
            parts.push(make_mesh_part("eq_helm_thunder_orb", "head", v, f, c_acc, mat_glow, 0.0, None, false));
        }
        "headband_phoenix" => {
            // Snug woven crimson-gold martial forehead band + front phoenix crest + twin sweeping temple feathers
            let band_y = cy + 0.092 * hs;
            let band_cz = -0.012 * hs;
            let (v, f) = make_torus(rx * 1.005, 0.018 * hs, 28, 8, [0.0, band_y, band_cz], false);
            let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, (rz / rx) * 1.02]);
            parts.push(make_mesh_part("eq_helm_phoenix_band", "head", v, f, c_pri, mat_silk.clone(), 0.0, Some(c_acc), false));
            let (v, f) = make_crystal(0.019 * hs, 0.062 * hs, 6, [0.0; 3]);
            let v = xform_verts(v, [0.0, band_y + 0.028 * hs, band_cz + rz * 1.04 + 0.008 * hs], [-14.0, 0.0, 0.0], [1.0; 3]);
            parts.push(make_mesh_part("eq_helm_phoenix_crest", "head", v, f, c_acc, mat_gold, 0.0, None, false));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_ribbon(
                    &[
                        Vec3::new(side * rx * 0.99, band_y + 0.008 * hs, 0.012 * hs),
                        Vec3::new(side * rx * 1.44, band_y + 0.096 * hs, -0.088 * hs),
                        Vec3::new(side * rx * 1.64, band_y + 0.178 * hs, -0.200 * hs),
                    ],
                    &[0.019 * hs, 0.032 * hs, 0.010 * hs],
                    0.007 * hs,
                    5,
                );
                parts.push(make_mesh_part(format!("eq_helm_phoenix_feather_{tag}"), "head", v, f, c_pri, mat_silk.clone(), 0.0, Some(c_acc), false));
            }
        }
        "hairpin_frost" => {
            // Snug front-arch ice-crystal tiara (clear of twin buns!) + dangling temple frost-pearl step-shakes (`步摇`)
            let tiara_y = cy + 0.108 * hs;
            let tiara_cz = -0.010 * hs;
            let (v, f) = make_torus(rx * 0.955, 0.012 * hs, 28, 8, [0.0, tiara_y, tiara_cz], false);
            let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, (rz / rx) * 1.02]);
            parts.push(make_mesh_part("eq_helm_frost_tiara", "head", v, f, c_pri, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_crystal(0.014 * hs, 0.052 * hs, 6, [0.0; 3]);
            let v = xform_verts(v, [0.0, tiara_y + 0.022 * hs, tiara_cz + rz * 0.99], [-12.0, 0.0, 0.0], [1.0; 3]);
            parts.push(make_mesh_part("eq_helm_frost_gem", "head", v, f, c_sec, mat_glow.clone(), 0.0, None, false));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_crystal(0.015 * hs, 0.078 * hs, 6, [0.0; 3]);
                let v = xform_verts(
                    v,
                    [side * rx * 0.42, cy + ry * 0.98, rz * 0.54],
                    [-12.0, 0.0, side * -30.0],
                    [1.0; 3],
                );
                parts.push(make_mesh_part(format!("eq_helm_frost_wing_{tag}"), "head", v, f, c_sec, mat_glow.clone(), 0.0, None, false));
                let (v, f) = make_cylinder(0.004 * hs, 0.004 * hs, 0.112 * hs, 6, 1.0, -0.112 * hs, true, true);
                let v = xform_verts(v, [side * rx * 1.01, cy + ry * 0.56, 0.032 * hs], [0.0; 3], [1.0; 3]);
                parts.push(make_mesh_part(format!("eq_helm_buyao_chain_{tag}"), "head", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
                let (v, f) = make_sphere(0.015 * hs, 0.017 * hs, 0.015 * hs, 8, 10, [side * rx * 1.01, cy + ry * 0.56 - 0.116 * hs, 0.032 * hs]);
                parts.push(make_mesh_part(format!("eq_helm_buyao_pearl_{tag}"), "head", v, f, c_sec, mat_jade.clone(), 0.0, None, false));
            }
        }
        _ => {
            // `crown_jade`: Classic sculpted lotus-petal white-jade Taoist crown + snug silk circlet + horizontal gold pin
            let crown_y = cy + ry * 0.96;
            let crown_cz = -0.026 * hs;
            let circ_y = cy + 0.100 * hs;
            let circ_cz = -0.012 * hs;
            let (v, f) = make_torus(rx * 0.975, 0.014 * hs, 28, 8, [0.0, circ_y, circ_cz], false);
            let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, (rz / rx) * 1.02]);
            parts.push(make_mesh_part("eq_helm_circlet", "head", v, f, c_sec, mat_silk, 0.0, None, false));
            let (v, f) = make_sphere(0.019 * hs, 0.023 * hs, 0.015 * hs, 8, 10, [0.0, circ_y + 0.004 * hs, circ_cz + rz * 1.02]);
            parts.push(make_mesh_part("eq_helm_brow_gem", "head", v, f, c_acc, mat_jade.clone(), 0.0, None, false));
            let (v, f) = make_lathe(
                &[
                    (0.056 * hs, 0.0),
                    (0.072 * hs, 0.056 * hs),
                    (0.064 * hs, 0.102 * hs),
                    (0.048 * hs, 0.118 * hs),
                ],
                18,
                1.0,
                true,
                true,
                [0.0, crown_y, crown_cz],
                (0.0, TAU),
            );
            parts.push(make_mesh_part("eq_helm_crown", "head", v, f, c_pri, mat_jade, 0.0, Some(c_acc), false));
            let (v, f) = make_cylinder(0.008 * hs, 0.008 * hs, 0.24 * hs, 8, 1.0, 0.0, true, true);
            let v = xform_verts(v, [0.0, crown_y + 0.068 * hs, crown_cz], [0.0, 0.0, 90.0], [1.0; 3]);
            parts.push(make_mesh_part("eq_helm_hairpin", "head", v, f, c_acc, mat_gold, 0.0, None, false));
        }
    }

    parts
}
