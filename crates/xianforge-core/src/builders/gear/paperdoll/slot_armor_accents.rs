//! Bespoke 3D silhouette flourishes for all 6 Guofeng Armor presets:
//! `robe_flowing`, `armor_heavy`, `vestment_wide_sleeve`, `warrior_flame`, `tunic_martial`, `gown_celestial`.

use std::f32::consts::TAU;

use crate::core::ir::{make_mesh_part, MaterialSpec, MeshPart};
use crate::core::math3d::Vec3;
use crate::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};
use crate::core::primitives::{
    make_box, make_crystal, make_lathe, make_ribbon, make_sphere, make_torus, make_tube,
    xform_verts,
};

use super::{HeroBodyMetrics, PaperDollPieceSpec};

/// Append unmistakable preset-specific 3D armor features so every style has a distinct silhouette.
pub fn append_armor_style_flourishes(
    parts: &mut Vec<MeshPart>,
    spec: &PaperDollPieceSpec,
    m: &HeroBodyMetrics,
) {
    let tw = m.torso_width;
    let c_pri = hex_to_rgb(&spec.primary_color);
    let c_sec = hex_to_rgb(&spec.secondary_color);
    let c_acc = hex_to_rgb(&spec.accent_color);
    let mat_gold = MaterialSpec::gold("eq_armor_flourish_gold");
    let mat_metal = MaterialSpec::metal("eq_armor_flourish_metal");
    let mat_silk = MaterialSpec::silk("eq_armor_flourish_silk");
    let mat_glow = MaterialSpec::glow("eq_armor_flourish_glow", 0.55, 1.0, false);

    match spec.visual_preset.as_str() {
        "armor_heavy" => {
            // Raised gilded beast-head breastplate + heavy shoulder ridge spikes + back armor plate
            let (v, f) = make_box(0.145 * tw, 0.145, 0.036, [0.0, 0.215, 0.106], 0.012);
            parts.push(make_mesh_part("eq_armor_chest_plate", "torso", v, f, adjust_rgb(c_pri, 0.85), mat_metal.clone(), 0.10, None, false));
            let (v, f) = make_sphere(0.036, 0.036, 0.022, 10, 12, [0.0, 0.220, 0.125]);
            parts.push(make_mesh_part("eq_armor_chest_crest", "torso", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_crystal(0.022, 0.078, 6, [0.0; 3]);
                let v = xform_verts(v, [side * 0.185 * tw, 0.342, 0.0], [0.0, 0.0, side * -38.0], [1.0; 3]);
                parts.push(make_mesh_part(format!("eq_armor_shoulder_horn_{tag}"), "torso", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            }
        }
        "vestment_wide_sleeve" => {
            // Upright high Mystic collar fan behind neck + glowing shoulder thunder runes + twin front stoles
            let (v, f) = make_ribbon(
                &[Vec3::new(-0.095 * tw, 0.325, -0.058), Vec3::new(0.0, 0.415, -0.095), Vec3::new(0.095 * tw, 0.325, -0.058)],
                &[0.030, 0.056, 0.030],
                0.012,
                5,
            );
            parts.push(make_mesh_part("eq_armor_mystic_high_collar", "torso", v, f, c_pri, mat_silk.clone(), 0.15, Some(c_acc), false));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_torus(0.028, 0.006, 14, 6, [side * 0.145 * tw, 0.328, 0.020], true);
                parts.push(make_mesh_part(format!("eq_armor_thunder_seal_{tag}"), "torso", v, f, c_acc, mat_glow.clone(), 0.0, None, false));
                let (v, f) = make_ribbon(
                    &[Vec3::new(side * 0.052 * tw, 0.02, 0.096), Vec3::new(side * 0.068 * tw, -0.20, 0.138), Vec3::new(side * 0.075 * tw, -0.42, 0.168)],
                    &[0.022, 0.028, 0.018],
                    0.006,
                    4,
                );
                parts.push(make_mesh_part(format!("eq_armor_mystic_stole_{tag}"), "pelvis", v, f, c_acc, mat_silk.clone(), 0.0, None, false));
            }
        }
        "warrior_flame" => {
            // Swept upward phoenix-wing shoulder fins + crimson half-cape + golden flame chevron emblem
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_ribbon(
                    &[Vec3::new(side * 0.115 * tw, 0.330, -0.01), Vec3::new(side * 0.215 * tw, 0.395, -0.03), Vec3::new(side * 0.265 * tw, 0.455, -0.06)],
                    &[0.036, 0.052, 0.014],
                    0.012,
                    4,
                );
                parts.push(make_mesh_part(format!("eq_armor_flame_wing_{tag}"), "torso", v, f, c_acc, mat_gold.clone(), 0.0, Some(c_pri), false));
            }
            let (v, f) = make_ribbon(
                &[Vec3::new(0.0, 0.315, -0.096), Vec3::new(0.0, 0.02, -0.165), Vec3::new(0.0, -0.34, -0.220)],
                &[0.125 * tw, 0.175 * tw, 0.205 * tw],
                0.012,
                5,
            );
            parts.push(make_mesh_part("eq_armor_flame_cape", "torso", v, f, c_pri, mat_silk, 0.20, Some(c_acc), false));
        }
        "tunic_martial" => {
            // Sleek diagonal swordsman leather cross-chest strap + emerald bamboo chest clasp (agile silhouette!)
            let (v, f) = make_tube(
                &[
                    Vec3::new(0.095 * tw, 0.335, 0.045),
                    Vec3::new(0.010 * tw, 0.190, 0.112),
                    Vec3::new(-0.088 * tw, 0.025, 0.082),
                ],
                &[0.015, 0.016, 0.015],
                10,
                5,
                0.70,
                true,
            );
            parts.push(make_mesh_part("eq_armor_martial_strap", "torso", v, f, adjust_rgb(c_pri, 0.55), MaterialSpec::cloth("eq_strap"), 0.0, None, false));
            let (v, f) = make_box(0.032, 0.042, 0.018, [0.012 * tw, 0.195, 0.118], 0.005);
            parts.push(make_mesh_part("eq_armor_bamboo_clasp", "torso", v, f, c_acc, MaterialSpec::jade("eq_bamboo_jade", 0.18), 0.0, None, false));
        }
        "gown_celestial" => {
            // Double-tiered lotus-petal fairy overskirt + frosted ice-crystal cloud-shoulder petals
            let over_prof = [
                (0.208 * tw, -0.275),
                (0.175 * tw, -0.145),
                (0.135 * tw, -0.025),
                (0.106 * tw, 0.068),
            ];
            let (v, f) = make_lathe(&over_prof, 24, 0.80, true, true, [0.0; 3], (0.0, TAU));
            parts.push(make_mesh_part(
                "eq_armor_celestial_overskirt",
                "pelvis",
                v,
                f,
                mix_rgb(c_pri, c_sec, 0.35),
                mat_silk.clone(),
                0.18,
                Some(c_acc),
                false,
            ));
            let (v, f) = make_torus(0.204 * tw, 0.009, 26, 6, [0.0, -0.270, 0.0], false);
            let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, 0.80]);
            parts.push(make_mesh_part("eq_armor_celestial_tier_trim", "pelvis", v, f, c_acc, mat_gold, 0.0, None, false));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_crystal(0.018, 0.052, 6, [0.0; 3]);
                let v = xform_verts(v, [side * 0.155 * tw, 0.325, 0.035], [15.0, 0.0, side * -42.0], [1.0; 3]);
                parts.push(make_mesh_part(format!("eq_armor_frost_petal_{tag}"), "torso", v, f, c_sec, mat_glow.clone(), 0.0, None, false));
            }
        }
        _ => {
            // `robe_flowing`: twin curved cloud-silk back mantle tails for serene immortal silhouette
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_ribbon(
                    &[Vec3::new(side * 0.045 * tw, 0.310, -0.088), Vec3::new(side * 0.075 * tw, 0.060, -0.130), Vec3::new(side * 0.095 * tw, -0.220, -0.155)],
                    &[0.028, 0.036, 0.018],
                    0.007,
                    4,
                );
                parts.push(make_mesh_part(format!("eq_armor_cloud_tail_{tag}"), "torso", v, f, c_sec, mat_silk.clone(), 0.12, None, false));
            }
        }
    }
}
