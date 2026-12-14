//! Default Guofeng Plain White Under-Robe (`素白中衣`) Base Body Builder.
//!
//! Designed specifically for the XianEquip 6-slot 3D paper-doll system:
//! - Every unequipped hero spawns wearing ONLY a crisp ivory-white linen under-robe (`交领素白中衣`),
//!   slim inner trousers, soft hemp waist tie, and plain cloth indoor slippers — ZERO outer armor,
//!   ZERO pauldrons, ZERO crowns/helmets, ZERO back ribbons/capes, ZERO weapons.
//! - Limb/torso radii are deliberately tailored 3–6 mm slimmer than outer armor/robes so equipping
//!   any of the 36+ Guofeng equipment pieces in TODO #9–#10 overlays cleanly with zero clipping.

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use crate::core::ir::{make_mesh_part, AssetModel, MaterialSpec};
use crate::core::math3d::Vec3;
use crate::core::palette::{adjust_rgb, hex_to_rgb};
use crate::core::primitives::{
    make_capsule, make_cylinder, make_lathe, make_ribbon, make_sphere, make_torus, make_tube,
};

use super::cloth_ribbons::make_sculpted_hand;
pub use super::plain_hair::build_plain_natural_hair;

/// Build the sleek plain white under-robe (`素白中衣`) body layers:
/// inner trousers, cloth slippers, slim tucked tunic hem, hemp tie, crossed-collar inner shirt,
/// slim cotton sleeves, bare neck, and bare sculpted hands.
pub fn build_plain_underrobe_body(
    model: &mut AssetModel,
    torso_width: f32,
    palette: &BTreeMap<String, String>,
) {
    build_plain_underrobe_body_for_gender(model, torso_width, palette, false);
}

/// Gender-aware plain white under-robe (`素白中衣`) body builder:
/// - Male: crisp straight crossed-collar tunic (`交领直裰素白中衣`), tailored shoulders & hemp waist tie.
/// - Female: slender shoulders, cinched waist & graceful knee-length white linen inner skirt (`素白襦裙中衣`).
pub fn build_plain_underrobe_body_for_gender(
    model: &mut AssetModel,
    torso_width: f32,
    palette: &BTreeMap<String, String>,
    is_female: bool,
) {
    let g = |k: &str, fallback: &str| {
        hex_to_rgb(palette.get(k).map(|s| s.as_str()).unwrap_or(fallback))
    };
    let c_skin = g("skin", "#FBD6B9");
    let c_under_white = hex_to_rgb("#F4F6F9");
    let c_under_shade = hex_to_rgb("#E1E7F0");
    let c_collar_piping = hex_to_rgb("#C4D4E2");
    let c_hemp_tie = hex_to_rgb("#C6BEB0");
    let c_slipper = hex_to_rgb("#B2ABA0");
    let c_sole = hex_to_rgb("#7A746B");

    let mat_skin = MaterialSpec::skin("skin");
    let mat_linen = MaterialSpec::cloth("plain_linen");
    let mat_trim = MaterialSpec::silk("plain_trim");

    // 1. Articulated Slender 4.35-Head Inner Trousers + Smooth Knees + Cloth Slippers
    let thigh_r_bot = if is_female { 0.039 } else { 0.042 };
    let thigh_r_top = if is_female { 0.046 } else { 0.048 };
    for (leg_b, shin_b) in [("leg_l", "shin_l"), ("leg_r", "shin_r")] {
        let (v, f) = make_capsule(thigh_r_bot, 0.270, 16, -0.270, Some(thigh_r_top));
        model.add_part(make_mesh_part(
            format!("{leg_b}_plain_trouser"),
            leg_b,
            v,
            f,
            c_under_shade,
            mat_linen.clone(),
            0.16,
            Some(c_under_white),
            false,
        ));
        let (v, f) = make_sphere(thigh_r_bot, thigh_r_bot, thigh_r_bot, 10, 12, [0.0, 0.0, 0.0]);
        model.add_part(make_mesh_part(
            format!("{leg_b}_plain_knee"),
            shin_b,
            v,
            f,
            c_under_shade,
            mat_linen.clone(),
            0.12,
            Some(c_under_white),
            false,
        ));
        let (v, f) = make_cylinder(0.039, 0.032, 0.262, 16, 1.0, -0.252, true, true);
        model.add_part(make_mesh_part(
            format!("{leg_b}_plain_calf"),
            shin_b,
            v,
            f,
            c_under_shade,
            mat_linen.clone(),
            0.14,
            Some(c_under_white),
            false,
        ));
        let (v, f) = make_torus(0.032, 0.0055, 16, 6, [0.0, -0.226, 0.0], false);
        model.add_part(make_mesh_part(
            format!("{leg_b}_plain_ankle_tie"),
            shin_b,
            v,
            f,
            c_hemp_tie,
            mat_linen.clone(),
            0.0,
            None,
            false,
        ));
        let (v, f) = make_sphere(0.038, 0.030, 0.072, 10, 14, [0.0, -0.258, 0.024]);
        model.add_part(make_mesh_part(
            format!("{leg_b}_plain_slipper"),
            shin_b,
            v,
            f,
            c_slipper,
            mat_linen.clone(),
            0.14,
            None,
            false,
        ));
        let (v, f) = make_cylinder(0.037, 0.039, 0.014, 14, 1.55, -0.286, true, true);
        let v: Vec<Vec3> = v.into_iter().map(|p| Vec3::new(p.x, p.y, p.z + 0.022)).collect();
        model.add_part(make_mesh_part(
            format!("{leg_b}_plain_sole"),
            shin_b,
            v,
            f,
            c_sole,
            mat_linen.clone(),
            0.0,
            None,
            false,
        ));
    }

    // 2. Clean Tucked Plain Under-Robe Tunic Hem / Female Inner Skirt & Soft Tie
    let hem_prof: [(f32, f32); 4] = if is_female {
        [
            (0.150 * torso_width, -0.300),
            (0.132 * torso_width, -0.155),
            (0.100 * torso_width, 0.015),
            (0.086 * torso_width, 0.078),
        ]
    } else {
        [
            (0.124 * torso_width, -0.205),
            (0.116 * torso_width, -0.100),
            (0.098 * torso_width, 0.025),
            (0.090 * torso_width, 0.078),
        ]
    };
    let tie_col = if is_female { hex_to_rgb("#C9D6DE") } else { c_hemp_tie };
    let (v, f) = make_lathe(&hem_prof, 24, 0.74, true, true, [0.0; 3], (0.0, TAU));
    model.add_part(make_mesh_part(
        "plain_under_hem",
        "pelvis",
        v,
        f,
        c_under_white,
        mat_linen.clone(),
        0.16,
        Some(c_under_shade),
        false,
    ));

    let waist_r = if is_female { 0.088 } else { 0.094 };
    let (v, f) = make_cylinder(waist_r * torso_width, (waist_r - 0.003) * torso_width, 0.038, 22, 0.75, 0.036, true, true);
    model.add_part(make_mesh_part(
        "plain_inner_tie",
        "pelvis",
        v,
        f,
        tie_col,
        mat_linen.clone(),
        0.10,
        None,
        false,
    ));
    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let tail_len = if is_female { -0.165 } else { -0.115 };
        let (v, f) = make_ribbon(
            &[
                Vec3::new(side * 0.014, 0.048, 0.074),
                Vec3::new(side * 0.036, -0.035, 0.090),
                Vec3::new(side * 0.048, tail_len, 0.098),
            ],
            &[0.011, 0.012, 0.008],
            0.004,
            4,
        );
        model.add_part(make_mesh_part(
            format!("plain_tie_tail_{tag}"),
            "pelvis",
            v,
            f,
            tie_col,
            mat_linen.clone(),
            0.0,
            None,
            false,
        ));
    }

    // 3. Graceful 4.35-Head V-Tapered Plain White Under-Robe Torso (`交领右衽素白中衣`) + Trapezius Slope
    let t_prof: [(f32, f32); 5] = if is_female {
        [
            (0.080 * torso_width, 0.0),
            (0.094 * torso_width, 0.115),
            (0.118 * torso_width, 0.225),
            (0.122 * torso_width, 0.310),
            (0.072 * torso_width, 0.376),
        ]
    } else {
        [
            (0.090 * torso_width, 0.0),
            (0.106 * torso_width, 0.125),
            (0.128 * torso_width, 0.235),
            (0.142 * torso_width, 0.315),
            (0.082 * torso_width, 0.378),
        ]
    };
    let (v, f) = make_lathe(&t_prof, 24, 0.72, true, true, [0.0; 3], (0.0, TAU));
    model.add_part(make_mesh_part(
        "plain_underrobe_torso",
        "torso",
        v,
        f,
        c_under_white,
        mat_linen.clone(),
        0.16,
        Some(c_under_shade),
        false,
    ));

    // Seamless tailored shoulder slopes bridging torso into sleeves (zero doll ball-joint gap!)
    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let (v, f) = make_sphere(
            0.052 * torso_width,
            0.050,
            0.054,
            12,
            16,
            [side * 0.124 * torso_width, 0.292, 0.0],
        );
        model.add_part(make_mesh_part(
            format!("plain_shoulder_{tag}"),
            "torso",
            v,
            f,
            c_under_white,
            mat_linen.clone(),
            0.12,
            Some(c_under_shade),
            false,
        ));
    }

    // Crisp continuous crossed silk lapel piping (`交领右衽`, clean offset outside chest curve!)
    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let (v, f) = make_tube(
            &[
                Vec3::new(side * 0.064 * torso_width, 0.340, 0.068),
                Vec3::new(side * 0.022 * torso_width, 0.215, 0.099),
                Vec3::new(-side * 0.026 * torso_width, 0.065, 0.086),
            ],
            &[0.011, 0.011, 0.009],
            10,
            5,
            0.85,
            true,
        );
        model.add_part(make_mesh_part(
            format!("plain_collar_{tag}"),
            "torso",
            v,
            f,
            c_collar_piping,
            mat_trim.clone(),
            0.0,
            None,
            false,
        ));
    }

    let neck_r = if is_female { 0.035 } else { 0.040 };
    let (v, f) = make_cylinder(neck_r, neck_r - 0.004, 0.118, 16, 1.0, 0.352, true, true);
    model.add_part(make_mesh_part(
        "neck",
        "torso",
        v,
        f,
        adjust_rgb(c_skin, 0.95),
        mat_skin.clone(),
        0.0,
        None,
        false,
    ));

    // 4. Slim Fitted White Linen Inner Sleeves & Sculpted Palm+Thumb Hands
    for (arm_b, fore_b, side) in [("arm_l", "forearm_l", 1.0f32), ("arm_r", "forearm_r", -1.0f32)] {
        let (v, f) = make_capsule(0.034, 0.17, 14, -0.17, Some(0.039));
        model.add_part(make_mesh_part(
            format!("{arm_b}_plain_sleeve_upper"),
            arm_b,
            v,
            f,
            c_under_white,
            mat_linen.clone(),
            0.14,
            Some(c_under_shade),
            false,
        ));
        let (v, f) = make_sphere(0.036, 0.036, 0.036, 10, 12, [0.0, 0.0, 0.0]);
        model.add_part(make_mesh_part(
            format!("{arm_b}_plain_elbow"),
            fore_b,
            v,
            f,
            c_under_white,
            mat_linen.clone(),
            0.10,
            None,
            false,
        ));
        let (v, f) = make_cylinder(0.034, 0.031, 0.142, 14, 1.0, -0.138, true, true);
        model.add_part(make_mesh_part(
            format!("{arm_b}_plain_sleeve_fore"),
            fore_b,
            v,
            f,
            c_under_white,
            mat_linen.clone(),
            0.14,
            Some(c_under_shade),
            false,
        ));
        let (v, f) = make_torus(0.031, 0.005, 14, 6, [0.0, -0.132, 0.0], false);
        model.add_part(make_mesh_part(
            format!("{arm_b}_plain_cuff"),
            fore_b,
            v,
            f,
            c_collar_piping,
            mat_trim.clone(),
            0.0,
            None,
            false,
        ));
        let (v, f) = make_sculpted_hand(side, [0.0, -0.162, 0.010]);
        model.add_part(make_mesh_part(
            format!("{arm_b}_hand"),
            fore_b,
            v,
            f,
            c_skin,
            mat_skin.clone(),
            0.0,
            None,
            false,
        ));
    }
}
