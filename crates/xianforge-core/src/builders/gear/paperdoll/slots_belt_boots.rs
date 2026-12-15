//! All 6 distinct Guofeng Belt styles (`pelvis`) and all 6 distinct Guofeng Boots styles (`shin_l/r`).

use crate::core::ir::{make_mesh_part, MaterialSpec, MeshPart};
use crate::core::math3d::Vec3;
use crate::core::palette::{hex_to_rgb, mix_rgb};
use crate::core::primitives::{
    make_box, make_crystal, make_cylinder, make_ribbon, make_sphere, make_torus, xform_verts,
};

use super::{HeroBodyMetrics, PaperDollPieceSpec};

/// Build all 6 distinct Belt silhouettes (`belt_sash`, `belt_plate`, `belt_cord`, `belt_flame`, `belt_leather`, `belt_ribbon`).
pub fn build_belt_parts(
    spec: &PaperDollPieceSpec,
    m: &HeroBodyMetrics,
    over_armor: bool,
) -> Vec<MeshPart> {
    let mut parts = Vec::new();
    let tw = m.torso_width;
    let pad = if over_armor { 1.08 } else { 1.0 };
    let c_pri = hex_to_rgb(&spec.primary_color);
    let c_sec = hex_to_rgb(&spec.secondary_color);
    let c_acc = hex_to_rgb(&spec.accent_color);

    let mat_gold = MaterialSpec::gold("eq_belt_gold");
    let mat_metal = MaterialSpec::metal("eq_belt_metal");
    let mat_silk = MaterialSpec::silk("eq_belt_silk");
    let mat_cloth = MaterialSpec::cloth("eq_belt_cloth");
    let mat_jade = MaterialSpec::jade("eq_belt_jade", 0.18);
    let mat_glow = MaterialSpec::glow("eq_belt_glow", 0.55, 1.0, false);

    let preset = spec.visual_preset.as_str();
    let band_h = match preset {
        "belt_plate" | "belt_flame" => 0.095,
        "belt_cord" => 0.044,
        "belt_leather" => 0.058,
        _ => 0.074,
    };
    let band_mat = match preset {
        "belt_plate" | "belt_flame" => mat_metal.clone(),
        "belt_leather" => mat_cloth.clone(),
        _ => mat_silk.clone(),
    };
    let (v, f) = make_cylinder(0.106 * tw * pad, 0.100 * tw * pad, band_h, 22, 0.77, 0.020, true, true);
    parts.push(make_mesh_part("eq_belt_band", "pelvis", v, f, c_pri, band_mat, 0.14, None, false));
    let z_buck = 0.088 * pad;

    if super::slot_extras::append_extra_belt_parts(&mut parts, spec, tw, pad, z_buck) {
        return parts;
    }
    match preset {
        "belt_plate" => {
            // Protruding armored beast-head relief buckle + twin side iron hip plates
            let (v, f) = make_box(0.084, 0.072, 0.040, [0.0, 0.062, z_buck + 0.005], 0.010);
            parts.push(make_mesh_part("eq_belt_beast_buckle", "pelvis", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_box(0.036, 0.086, 0.072, [side * 0.114 * tw * pad, 0.035, 0.0], 0.008);
                parts.push(make_mesh_part(format!("eq_belt_side_plate_{tag}"), "pelvis", v, f, c_sec, mat_metal.clone(), 0.0, None, false));
            }
        }
        "belt_cord" => {
            // Double braided palace rings + glowing thunder orb pendant
            let (v, f) = make_torus(0.108 * tw * pad, 0.012, 24, 8, [0.0, 0.042, 0.0], false);
            let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, 0.78]);
            parts.push(make_mesh_part("eq_belt_cord_ring", "pelvis", v, f, c_sec, mat_silk.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.026, 0.026, 0.026, 10, 12, [0.095 * tw * pad, -0.045, 0.075 * pad]);
            parts.push(make_mesh_part("eq_belt_thunder_orb", "pelvis", v, f, c_acc, mat_glow, 0.0, None, false));
        }
        "belt_flame" => {
            // Tall crimson corset waist-guard + V-shaped golden flame buckle crest
            let (v, f) = make_box(0.078, 0.068, 0.034, [0.0, 0.064, z_buck + 0.004], 0.008);
            parts.push(make_mesh_part("eq_belt_flame_buckle", "pelvis", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_crystal(0.016, 0.068, 6, [0.0; 3]);
                let v = xform_verts(v, [side * 0.042, 0.088, z_buck + 0.012], [0.0, 0.0, side * -32.0], [1.0; 3]);
                parts.push(make_mesh_part(format!("eq_belt_flame_crest_{tag}"), "pelvis", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            }
        }
        "belt_leather" => {
            // Bamboo-node emerald belt hook + hanging bamboo flask/scroll charm on hip
            let (v, f) = make_box(0.056, 0.038, 0.026, [0.0, 0.048, z_buck], 0.006);
            parts.push(make_mesh_part("eq_belt_bamboo_hook", "pelvis", v, f, c_acc, mat_jade.clone(), 0.0, None, false));
            let (v, f) = make_cylinder(0.022, 0.022, 0.092, 12, 1.0, -0.095, true, true);
            let v = xform_verts(v, [-0.108 * tw * pad, 0.030, 0.048 * pad], [12.0, 0.0, 14.0], [1.0; 3]);
            parts.push(make_mesh_part("eq_belt_bamboo_scroll", "pelvis", v, f, c_acc, mat_jade, 0.0, None, false));
        }
        "belt_ribbon" => {
            // Wide butterfly bow sash knot + twin sweeping frost-silk long fairy ribbons
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_sphere(0.044, 0.028, 0.020, 8, 10, [side * 0.040, 0.055, z_buck + 0.010]);
                parts.push(make_mesh_part(format!("eq_belt_bow_wing_{tag}"), "pelvis", v, f, c_sec, mat_silk.clone(), 0.0, None, false));
                let (v, f) = make_ribbon(
                    &[Vec3::new(side * 0.024, 0.042, z_buck + 0.012), Vec3::new(side * 0.072, -0.140, z_buck + 0.050), Vec3::new(side * 0.098, -0.340, z_buck + 0.078)],
                    &[0.020, 0.028, 0.014],
                    0.006,
                    5,
                );
                parts.push(make_mesh_part(format!("eq_belt_fairy_trail_{tag}"), "pelvis", v, f, c_pri, mat_silk.clone(), 0.0, Some(c_acc), false));
            }
        }
        _ => {
            // `belt_sash`: Cloud-brocade jade buckle + jade bi-ring + twin silk tassels
            let (v, f) = make_box(0.066, 0.056, 0.032, [0.0, 0.058, z_buck], 0.008);
            parts.push(make_mesh_part("eq_belt_buckle", "pelvis", v, f, c_acc, mat_gold, 0.0, None, false));
            let (v, f) = make_torus(0.020, 0.006, 14, 6, [0.064 * tw * pad, 0.002, 0.082 * pad], true);
            parts.push(make_mesh_part("eq_belt_pendant", "pelvis", v, f, c_sec, mat_jade, 0.0, None, false));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_ribbon(
                    &[Vec3::new(side * 0.020, 0.042, z_buck + 0.008), Vec3::new(side * 0.044, -0.085, z_buck + 0.032), Vec3::new(side * 0.056, -0.225, z_buck + 0.046)],
                    &[0.015, 0.018, 0.010],
                    0.006,
                    4,
                );
                parts.push(make_mesh_part(format!("eq_belt_tassel_{tag}"), "pelvis", v, f, c_sec, mat_silk.clone(), 0.0, None, false));
            }
        }
    }

    parts
}

/// Build all 6 distinct Boots silhouettes (`boots_cloud`, `boots_plate`, `boots_thunder`, `boots_flame`, `boots_swift`, `boots_silk`).
pub fn build_boots_parts(spec: &PaperDollPieceSpec, _m: &HeroBodyMetrics) -> Vec<MeshPart> {
    let mut parts = Vec::new();
    let c_pri = hex_to_rgb(&spec.primary_color);
    let c_sec = hex_to_rgb(&spec.secondary_color);
    let c_acc = hex_to_rgb(&spec.accent_color);

    let preset = spec.visual_preset.as_str();
    let mat_boot = if matches!(preset, "boots_plate" | "boots_flame" | "boots_imperial") {
        MaterialSpec::metal("eq_boot_metal")
    } else if matches!(preset, "boots_silk" | "boots_cloud" | "boots_lotus") {
        MaterialSpec::silk("eq_boot_silk")
    } else {
        MaterialSpec::cloth("eq_boot_cloth")
    };
    let mat_gold = MaterialSpec::gold("eq_boot_gold");
    let mat_glow = MaterialSpec::glow("eq_boot_glow", 0.60, 1.0, false);

    for (leg_tag, shin_b) in [("l", "shin_l"), ("r", "shin_r")] {
        let shaft_r = if preset == "boots_plate" { 0.050 } else { 0.045 };
        let (v, f) = make_cylinder(shaft_r, shaft_r - 0.003, 0.278, 14, 1.0, -0.268, true, true);
        parts.push(make_mesh_part(
            format!("eq_boots_shaft_{leg_tag}"),
            shin_b,
            v,
            f,
            c_pri,
            mat_boot.clone(),
            0.20,
            Some(mix_rgb(c_pri, c_sec, 0.22)),
            false,
        ));
        let (v, f) = make_sphere(0.045, 0.037, 0.084, 10, 14, [0.0, -0.256, 0.028]);
        parts.push(make_mesh_part(format!("eq_boots_foot_{leg_tag}"), shin_b, v, f, c_sec, mat_boot.clone(), 0.18, None, false));

        if super::slot_extras::append_extra_boots_parts(&mut parts, spec, leg_tag, shin_b) {
            continue;
        }
        match preset {
            "boots_plate" => {
                // Sculpted iron kneecap guard + reinforced metal toe-plate
                let (v, f) = make_box(0.064, 0.068, 0.034, [0.0, -0.015, 0.042], 0.010);
                parts.push(make_mesh_part(format!("eq_boots_kneeguard_{leg_tag}"), shin_b, v, f, c_acc, mat_gold.clone(), 0.0, None, false));
                let (v, f) = make_box(0.056, 0.034, 0.040, [0.0, -0.236, 0.072], 0.008);
                parts.push(make_mesh_part(format!("eq_boots_toecap_{leg_tag}"), shin_b, v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            }
            "boots_thunder" => {
                // Twin glowing thunder-amber ankle rings
                for (idx, y_off) in [-0.030f32, -0.155].iter().enumerate() {
                    let (v, f) = make_torus(0.050, 0.008, 16, 6, [0.0, *y_off, 0.0], false);
                    parts.push(make_mesh_part(format!("eq_boots_thunder_ring_{leg_tag}_{idx}"), shin_b, v, f, c_acc, mat_glow.clone(), 0.0, None, false));
                }
            }
            "boots_flame" => {
                // Flared flame-gold winged ankle fins on outer ankles
                let side = if leg_tag == "l" { 1.0f32 } else { -1.0f32 };
                let (v, f) = make_ribbon(
                    &[Vec3::new(side * 0.044, -0.185, 0.0), Vec3::new(side * 0.088, -0.145, -0.042), Vec3::new(side * 0.105, -0.085, -0.085)],
                    &[0.022, 0.032, 0.010],
                    0.008,
                    4,
                );
                parts.push(make_mesh_part(format!("eq_boots_flame_wing_{leg_tag}"), shin_b, v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            }
            "boots_swift" => {
                // Three crisp cross-wrapped martial shin bindings (`绑腿`)
                for (idx, y_off) in [-0.045f32, -0.105, -0.165].iter().enumerate() {
                    let (v, f) = make_torus(0.046, 0.007, 16, 6, [0.0, *y_off, 0.0], false);
                    parts.push(make_mesh_part(format!("eq_boots_wrap_{leg_tag}_{idx}"), shin_b, v, f, c_acc, MaterialSpec::cloth("eq_wrap"), 0.0, None, false));
                }
            }
            "boots_silk" => {
                // Delicate pearl-frost ankle jewel + upturned embroidered toe-tip
                let (v, f) = make_sphere(0.016, 0.016, 0.016, 8, 10, [0.0, -0.010, 0.048]);
                parts.push(make_mesh_part(format!("eq_boots_frost_pearl_{leg_tag}"), shin_b, v, f, c_acc, mat_glow.clone(), 0.0, None, false));
                let (v, f) = make_sphere(0.022, 0.024, 0.026, 8, 10, [0.0, -0.214, 0.095]);
                parts.push(make_mesh_part(format!("eq_boots_upturned_toe_{leg_tag}"), shin_b, v, f, c_acc, mat_gold.clone(), 0.0, None, false));
            }
            _ => {
                // `boots_cloud`: gold cuff ring + classic upturned cloud-toe scroll
                let (v, f) = make_torus(0.046, 0.009, 16, 6, [0.0, -0.004, 0.0], false);
                parts.push(make_mesh_part(format!("eq_boots_cuff_{leg_tag}"), shin_b, v, f, c_acc, mat_gold.clone(), 0.0, None, false));
                let (v, f) = make_sphere(0.024, 0.024, 0.026, 8, 10, [0.0, -0.218, 0.094]);
                parts.push(make_mesh_part(format!("eq_boots_cloud_toe_{leg_tag}"), shin_b, v, f, c_pri, mat_boot.clone(), 0.0, None, false));
            }
        }
    }

    parts
}
