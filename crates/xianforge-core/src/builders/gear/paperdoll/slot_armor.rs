//! Modular bone-bound 3D geometry builder for the `Armor` slot (`torso`, `pelvis`, `arm_l/r`, `forearm_l/r`).
//! All radii maintain >= 6 mm clearance over `plain_body.rs` so zero under-robe clipping occurs.

use std::f32::consts::{PI, TAU};

use crate::core::ir::{make_mesh_part, MaterialSpec, MeshPart};
use crate::core::math3d::Vec3;
use crate::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};
use crate::core::primitives::{
    make_box, make_capsule, make_cylinder, make_lathe, make_ribbon, make_torus, make_tube,
    xform_verts,
};

use super::slot_armor_accents::append_armor_style_flourishes;
use super::{HeroBodyMetrics, PaperDollPieceSpec};

/// Build outer Armor / Robe / Vestment geometry bound cleanly to `torso`, `pelvis`, `arm_*`, `forearm_*`.
pub fn build_armor_parts(spec: &PaperDollPieceSpec, m: &HeroBodyMetrics) -> Vec<MeshPart> {
    let mut parts = Vec::new();
    let tw = m.torso_width;
    let c_pri = hex_to_rgb(&spec.primary_color);
    let c_sec = hex_to_rgb(&spec.secondary_color);
    let c_acc = hex_to_rgb(&spec.accent_color);

    let mat_cloth = MaterialSpec::cloth("eq_armor_cloth");
    let mat_silk = MaterialSpec::silk("eq_armor_silk");
    let mat_gold = MaterialSpec::gold("eq_armor_gold");
    let mat_metal = MaterialSpec::metal("eq_armor_metal");

    let preset = spec.visual_preset.as_str();
    let is_long_robe = matches!(preset, "robe_flowing" | "vestment_wide_sleeve" | "gown_celestial" | "robe_lotus");
    let is_heavy = matches!(preset, "armor_heavy" | "armor_imperial");
    let is_martial = matches!(preset, "tunic_martial" | "coat_shadow");
    let is_wide_sleeve = is_long_robe;

    // 1. Torso Outer Jacket / Cuirass (radius +12mm outside plain_underrobe_torso -> zero clipping!)
    let t_prof = if is_heavy {
        [(0.104 * tw, -0.01), (0.126 * tw, 0.14), (0.150 * tw, 0.295), (0.072 * tw, 0.366)]
    } else {
        [(0.100 * tw, -0.01), (0.120 * tw, 0.14), (0.144 * tw, 0.295), (0.068 * tw, 0.366)]
    };
    let torso_mat = if is_heavy { mat_metal.clone() } else { mat_cloth.clone() };
    let (v, f) = make_lathe(&t_prof, 22, 0.74, true, true, [0.0; 3], (0.0, TAU));
    parts.push(make_mesh_part(
        "eq_armor_torso_shell",
        "torso",
        v,
        f,
        c_pri,
        torso_mat.clone(),
        0.22,
        Some(mix_rgb(c_pri, c_sec, 0.18)),
        false,
    ));

    let o_prof = [(0.104 * tw, 0.01), (0.124 * tw, 0.14), (0.147 * tw, 0.295), (0.071 * tw, 0.362)];
    let (v, f) = make_lathe(&o_prof, 18, 0.75, false, false, [0.0; 3], (-PI * 0.72, PI * 0.72));
    let v = xform_verts(v, [0.0; 3], [0.0, 90.0, 0.0], [1.0; 3]);
    parts.push(make_mesh_part(
        "eq_armor_outer_wrap",
        "torso",
        v,
        f,
        if is_heavy { adjust_rgb(c_pri, 0.85) } else { c_sec },
        if is_heavy { mat_metal.clone() } else { mat_silk.clone() },
        0.18,
        None,
        false,
    ));

    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let (v, f) = make_tube(
            &[
                Vec3::new(side * 0.076 * tw, 0.342, 0.076),
                Vec3::new(side * 0.025 * tw, 0.210, 0.112),
                Vec3::new(-side * 0.025 * tw, 0.060, 0.096),
            ],
            &[0.016, 0.015, 0.012],
            10,
            4,
            0.95,
            true,
        );
        parts.push(make_mesh_part(format!("eq_armor_collar_{tag}"), "torso", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
    }

    // 2. Sculpted Shoulder Pauldrons / Silk Mantle Caps (omitted on nimble `tunic_martial`)
    if !is_martial {
        let (p_col, p_mat) = if is_heavy || preset == "warrior_flame" {
            (c_acc, mat_gold.clone())
        } else {
            (c_sec, mat_silk.clone())
        };
        let pauldron_reach = if is_heavy { 0.225 } else { 0.198 };
        for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
            let (v, f) = make_ribbon(
                &[
                    Vec3::new(side * 0.092 * tw, 0.340, 0.0),
                    Vec3::new(side * 0.160 * tw, 0.312, 0.0),
                    Vec3::new(side * pauldron_reach * tw, 0.236, 0.0),
                ],
                &[0.044, if is_heavy { 0.074 } else { 0.058 }, 0.036],
                if is_heavy { 0.024 } else { 0.016 },
                4,
            );
            parts.push(make_mesh_part(format!("eq_armor_pauldron_{tag}"), "torso", v, f, p_col, p_mat.clone(), 0.14, None, false));
        }
    }

    // 3. Pelvis Skirt / Split War-Coat & Tassets
    if is_long_robe {
        let skirt_prof = [(0.192 * tw, -0.445), (0.160 * tw, -0.260), (0.128 * tw, -0.075), (0.104 * tw, 0.068)];
        let (v, f) = make_lathe(&skirt_prof, 24, 0.78, true, true, [0.0; 3], (0.0, TAU));
        parts.push(make_mesh_part(
            "eq_armor_robe_skirt",
            "pelvis",
            v,
            f,
            c_pri,
            mat_cloth.clone(),
            0.24,
            Some(mix_rgb(c_pri, c_sec, 0.26)),
            false,
        ));
        let (v, f) = make_torus(0.188 * tw, 0.011, 24, 6, [0.0, -0.440, 0.0], false);
        let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, 0.78]);
        parts.push(make_mesh_part("eq_armor_robe_hem_trim", "pelvis", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
        let (v, f) = make_ribbon(
            &[Vec3::new(0.0, 0.02, 0.095), Vec3::new(0.0, -0.18, 0.132), Vec3::new(0.0, -0.41, 0.162)],
            &[0.050 * tw, 0.064 * tw, 0.054 * tw],
            0.008,
            4,
        );
        parts.push(make_mesh_part("eq_armor_front_panel", "pelvis", v, f, c_sec, mat_silk.clone(), 0.14, None, false));
    } else {
        let hip_prof = [(0.136 * tw, -0.155), (0.118 * tw, -0.020), (0.104 * tw, 0.072)];
        let (v, f) = make_lathe(&hip_prof, 20, 0.77, true, true, [0.0; 3], (0.0, TAU));
        parts.push(make_mesh_part("eq_armor_hip_guard", "pelvis", v, f, c_pri, torso_mat, 0.20, None, false));
        let (v, f) = make_ribbon(
            &[Vec3::new(0.0, 0.02, 0.090), Vec3::new(0.0, -0.16, 0.114), Vec3::new(0.0, -0.35, 0.126)],
            &[0.054 * tw, 0.066 * tw, 0.050 * tw],
            0.010,
            4,
        );
        parts.push(make_mesh_part("eq_armor_front_tabard", "pelvis", v, f, c_sec, mat_silk.clone(), 0.16, None, false));
        let (v, f) = make_box(0.098 * tw, 0.018, 0.018, [0.0, -0.35, 0.126], 0.004);
        parts.push(make_mesh_part("eq_armor_tabard_trim", "pelvis", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
        for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
            let (v, f) = make_ribbon(
                &[Vec3::new(side * 0.038, 0.01, -0.088), Vec3::new(side * 0.078, -0.18, -0.132), Vec3::new(side * 0.108, -0.38, -0.172)],
                &[0.050, 0.064, 0.044],
                0.010,
                4,
            );
            parts.push(make_mesh_part(format!("eq_armor_coattail_{tag}"), "pelvis", v, f, c_pri, mat_silk.clone(), 0.20, None, false));
            let (v, f) = make_ribbon(
                &[Vec3::new(side * 0.110 * tw, 0.01, 0.0), Vec3::new(side * 0.140 * tw, -0.12, -0.01), Vec3::new(side * 0.152 * tw, -0.25, -0.015)],
                &[0.060, 0.070, 0.046],
                0.013,
                3,
            );
            parts.push(make_mesh_part(
                format!("eq_armor_tasset_{tag}"),
                "pelvis",
                v,
                f,
                if is_heavy { c_acc } else { c_pri },
                if is_heavy { mat_metal.clone() } else { mat_cloth.clone() },
                0.18,
                None,
                false,
            ));
        }
    }

    // 4. Outer Sleeves / Armored Bracers bound to `arm_l/r` and `forearm_l/r`
    for (arm_b, fore_b) in [("arm_l", "forearm_l"), ("arm_r", "forearm_r")] {
        if is_wide_sleeve {
            let wf = if preset == "vestment_wide_sleeve" { 1.12 } else { 1.0 };
            let (v, f) = make_lathe(&[(0.044, -0.175), (0.044, -0.09), (0.045, -0.01), (0.043, 0.028)], 16, 0.88, true, true, [0.0; 3], (0.0, TAU));
            parts.push(make_mesh_part(format!("eq_armor_{arm_b}_wide_upper"), arm_b, v, f, c_pri, mat_cloth.clone(), 0.16, None, false));
            let (v, f) = make_lathe(&[(0.054 * wf, -0.142), (0.050 * wf, -0.06), (0.044, 0.008), (0.040, 0.024)], 16, 0.88, true, true, [0.0; 3], (0.0, TAU));
            parts.push(make_mesh_part(format!("eq_armor_{arm_b}_wide_fore"), fore_b, v, f, c_pri, mat_silk.clone(), 0.18, Some(mix_rgb(c_pri, c_sec, 0.20)), false));
            let (v, f) = make_torus(0.053 * wf, 0.0065, 16, 6, [0.0, -0.138, 0.0], false);
            let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, 0.88]);
            parts.push(make_mesh_part(format!("eq_armor_{arm_b}_cuff"), fore_b, v, f, c_acc, mat_gold.clone(), 0.0, None, false));
        } else {
            let (v, f) = make_capsule(0.042, 0.17, 14, -0.17, Some(0.047));
            parts.push(make_mesh_part(format!("eq_armor_{arm_b}_upper"), arm_b, v, f, c_sec, mat_cloth.clone(), 0.16, None, false));
            let (v, f) = make_cylinder(0.042, 0.046, 0.152, 14, 1.0, -0.145, true, true);
            parts.push(make_mesh_part(
                format!("eq_armor_{arm_b}_bracer"),
                fore_b,
                v,
                f,
                c_pri,
                if is_heavy { mat_metal.clone() } else { mat_cloth.clone() },
                0.0,
                None,
                false,
            ));
            let (v, f) = make_torus(0.046, 0.008, 16, 6, [0.0, -0.008, 0.0], false);
            parts.push(make_mesh_part(format!("eq_armor_{arm_b}_bracer_trim"), fore_b, v, f, c_acc, mat_gold.clone(), 0.0, None, false));
        }
    }

    append_armor_style_flourishes(&mut parts, spec, m);
    super::slot_extras::append_extra_armor_flourishes(&mut parts, spec, m);
    parts
}
