//! Flagship Sleek 3.3-Head Guofeng Character & NPC Builder with REAL Sculpted Human-Anime Faces.
//!
//! Face Anatomy (三庭五眼):
//! - Natural rounded human cranium + soft oval cheeks + gentle chin (ZERO pointy alien cone!)
//! - Subtle sculpted 3D nose bridge & tip catching warm SSS highlight/shadow
//! - Expressive almond human-anime eyes with curved upper lash arch, clean sclera, gradient iris,
//!   double catchlights, and subtle warm lower-lid shadow
//! - Natural angled sword-brows (剑眉) / willow-brows (柳叶眉) cleanly above eyes
//! - Graceful curved human mouth placed naturally between nose and chin
//! - Seamless parted flowing hair framing forehead & temples (ZERO dark helmet visor bar!)

use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

use crate::core::data::Value;
use crate::core::ir::{make_mesh_part, AssetModel, MaterialSpec};
use crate::core::math3d::{Mat4, Vec3};
use crate::core::palette::{adjust_rgb, default_character_palette, hex_to_rgb, mix_rgb};
use crate::core::primitives::{
    make_almond_patch, make_box, make_capsule, make_cylinder, make_face_arc, make_human_head,
    make_human_nose, make_lathe, make_ribbon, make_sphere, make_torus, make_tube, xform_verts,
};

use super::animations::build_humanoid_animations;
use super::append_extra_parts;
use super::weapons::{build_combat_vfx_parts, build_weapon_parts};

fn build_human_face(
    model: &mut AssetModel,
    head_c: [f32; 3],
    head_r: [f32; 3],
    head_scale: f32,
    palette: &BTreeMap<String, String>,
    appearance: &Value,
) {
    let [rx, ry, rz] = head_r;
    let c_skin = hex_to_rgb(palette.get("skin").map(|s| s.as_str()).unwrap_or("#FCE0CA"));
    let c_hair = hex_to_rgb(palette.get("hair").map(|s| s.as_str()).unwrap_or("#262130"));
    let c_eye = hex_to_rgb(palette.get("eye").map(|s| s.as_str()).unwrap_or("#2B568A"));
    let c_eye_hi = mix_rgb(c_eye, Vec3::new(0.95, 0.99, 1.0), 0.56);
    let c_blush = hex_to_rgb(palette.get("blush").map(|s| s.as_str()).unwrap_or("#EE9CA0"));
    let c_lash = Vec3::new(0.11, 0.09, 0.15);
    let c_lid_soft = Vec3::new(0.46, 0.28, 0.29);
    let c_white = Vec3::new(0.99, 0.99, 1.0);

    let mat_face = MaterialSpec::face_unlit("face_feature");
    let mat_skin = MaterialSpec::skin("nose_skin");
    let mat_beard = MaterialSpec::hair("beard");

    let eye_style = appearance.get_str("eye_style", "heroic").to_lowercase();
    let brow_style = appearance.get_str("brow_style", "heroic").to_lowercase();
    let mouth_style = appearance.get_str("mouth_style", "smile").to_lowercase();
    let beard_style = appearance.get_str("beard", "none").to_lowercase();

    // Shell hugging the sculpted front face (accounts for 0.955 subtle front flatten in make_human_head)
    let (rfx, rfy, rfz) = (rx * 1.006, ry * 1.006, rz * 0.968);

    // --- 1. Delicate Sculpted 3D Human Nose ---
    let (vn, fn_) = make_human_nose(head_scale * 0.84, [head_c[0], head_c[1] - 0.034 * head_scale, head_c[2] + rz * 0.922]);
    model.add_part(make_mesh_part("face_nose", "head", vn, fn_, adjust_rgb(c_skin, 1.01), mat_skin, 0.05, None, false));

    // --- 2. Flagship Guofeng Anime-Human Almond Eyes (ZERO white gap above iris, lush upper lashes!) ---
    let eye_phi = PI * 0.528;
    let is_cute = eye_style == "cute";
    let eye_w = if is_cute { 0.390 } else { 0.368 };
    let eye_h = if is_cute { 0.285 } else { 0.232 };
    let c_eye_dark = adjust_rgb(c_eye, 0.30);
    let c_eye_glow = mix_rgb(c_eye, Vec3::new(0.94, 0.99, 1.0), 0.65);
    let c_crease = mix_rgb(c_skin, Vec3::new(0.56, 0.34, 0.34), 0.44);

    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let th = PI * 0.5 + side * 0.348;
        let tilt = side * (if is_cute { 0.03 } else { 0.08 });

        if eye_style == "wise" {
            // Warm smiling closed eyes (`^ ^` curved kindly upward!)
            let (v, f) = make_face_arc(
                rfx * 1.014, rfy * 1.014, rfz * 1.014,
                th - 0.160, th + 0.160,
                eye_phi + 0.010,
                0.064,
                0.036,
                0.0,
                head_c,
            );
            model.add_part(make_mesh_part(format!("eye_wise_{tag}"), "head", v, f, c_lash, mat_face.clone(), 0.0, None, false));
        } else {
            // Clean almond white sclera
            let (v, f) = make_almond_patch(rfx * 1.006, rfy * 1.006, rfz * 1.006, th, eye_w, eye_phi, eye_h, 0.34, tilt, head_c);
            model.add_part(make_mesh_part(format!("eye_sclera_{tag}"), "head", v, f, c_white, mat_face.clone(), 0.0, None, false));

            // Large jewel iris filling ~96% of eye height & tucking cleanly RIGHT UNDER the thick upper lash!
            let iris_th = th - side * 0.010;
            let iris_phi = eye_phi + 0.004;
            let (v, f) = make_almond_patch(rfx * 1.011, rfy * 1.011, rfz * 1.011, iris_th, eye_w * 0.68, iris_phi, eye_h * 0.96, 0.06, 0.0, head_c);
            model.add_part(make_mesh_part(format!("eye_limbal_{tag}"), "head", v, f, c_eye_dark, mat_face.clone(), 0.0, None, false));

            // Rich jewel iris body (deep top -> luminous crescent bottom!)
            let (v, f) = make_almond_patch(rfx * 1.015, rfy * 1.015, rfz * 1.015, iris_th, eye_w * 0.58, iris_phi + 0.006, eye_h * 0.84, 0.05, 0.0, head_c);
            model.add_part(make_mesh_part(format!("eye_iris_{tag}"), "head", v, f, c_eye_glow, mat_face.clone(), 0.0, Some(adjust_rgb(c_eye, 0.44)), false));

            // Deep soulful pupil
            let (v, f) = make_almond_patch(rfx * 1.019, rfy * 1.019, rfz * 1.019, iris_th, eye_w * 0.32, iris_phi - 0.002, eye_h * 0.46, 0.0, 0.0, head_c);
            model.add_part(make_mesh_part(format!("eye_pupil_{tag}"), "head", v, f, c_lash, mat_face.clone(), 0.0, None, false));

            // Dual luminous anime catchlights (primary pearl upper-left + soft lower-right sparkle!)
            let (v, f) = make_almond_patch(rfx * 1.024, rfy * 1.024, rfz * 1.024, iris_th + 0.050, eye_w * 0.22, iris_phi - 0.042, eye_h * 0.30, 0.0, 0.0, head_c);
            model.add_part(make_mesh_part(format!("eye_hi1_{tag}"), "head", v, f, c_white, mat_face.clone(), 0.0, None, false));
            let (v, f) = make_almond_patch(rfx * 1.024, rfy * 1.024, rfz * 1.024, iris_th - 0.048, eye_w * 0.11, iris_phi + 0.046, eye_h * 0.16, 0.0, 0.0, head_c);
            model.add_part(make_mesh_part(format!("eye_hi2_{tag}"), "head", v, f, c_eye_hi, mat_face.clone(), 0.0, None, false));

            // Lush curved upper eyelash line SEAMLESSLY capping top of sclera & top edge of iris (ZERO skin gap!)
            let (v, f) = make_face_arc(
                rfx * 1.023, rfy * 1.023, rfz * 1.023,
                th - eye_w * 0.56, th + eye_w * 0.56,
                eye_phi - eye_h * 0.10,
                eye_h * 0.35,
                if is_cute { 0.056 } else { 0.048 },
                -side * 0.024,
                head_c,
            );
            model.add_part(make_mesh_part(format!("eye_lash_{tag}"), "head", v, f, c_lash, mat_face.clone(), 0.0, None, false));

            // Delicate double-eyelid fold crease (双眼皮) sitting snugly just above upper lash
            let (v, f) = make_face_arc(
                rfx * 1.012, rfy * 1.012, rfz * 1.012,
                th - eye_w * 0.42, th + eye_w * 0.42,
                eye_phi - eye_h * 0.46,
                0.032,
                0.012,
                -side * 0.010,
                head_c,
            );
            model.add_part(make_mesh_part(format!("eye_crease_{tag}"), "head", v, f, c_crease, mat_face.clone(), 0.0, None, false));

            // Soft delicate lower eyelid contour
            let (v, f) = make_face_arc(
                rfx * 1.012, rfy * 1.012, rfz * 1.012,
                th - eye_w * 0.40, th + eye_w * 0.40,
                eye_phi + eye_h * 0.46,
                -0.015,
                0.014,
                0.0,
                head_c,
            );
            model.add_part(make_mesh_part(format!("eye_lower_{tag}"), "head", v, f, c_lid_soft, mat_face.clone(), 0.0, None, false));
        }

        // Subtle warm cheek blush wash right beneath outer eye corner
        let (v, f) = make_almond_patch(rfx * 1.003, rfy * 1.003, rfz * 1.003, th + side * 0.11, 0.21, eye_phi + 0.158, 0.078, 0.12, 0.0, head_c);
        model.add_part(make_mesh_part(format!("blush_{tag}"), "head", v, f, mix_rgb(c_skin, c_blush, 0.38), mat_face.clone(), 0.0, None, false));

        // Expressive human eyebrows framed cleanly at golden height (phi = 0.414*PI)
        let brow_col = if brow_style == "elder" { Vec3::new(0.68, 0.72, 0.80) } else { adjust_rgb(c_hair, 0.85) };
        let brow_tilt = match brow_style.as_str() {
            "stern" => -side * 0.062,   // heroic fierce sword-brow
            "heroic" => -side * 0.042,  // handsome confident sword-brow (剑眉)
            "gentle" => side * 0.018,   // soft arched willow-brow (柳叶眉)
            "elder" => side * 0.024,    // kind sage eyebrows
            _ => -side * 0.014,
        };
        let brow_thick = if matches!(brow_style.as_str(), "stern" | "elder") { 0.044 } else if brow_style == "gentle" { 0.025 } else { 0.032 };
        let (v, f) = make_face_arc(
            rfx * 1.018, rfy * 1.018, rfz * 1.018,
            th - 0.160, th + 0.160,
            PI * 0.414,
            0.032,
            brow_thick,
            brow_tilt,
            head_c,
        );
        model.add_part(make_mesh_part(format!("brow_{tag}"), "head", v, f, brow_col, mat_face.clone(), 0.0, None, false));
    }

    // --- 3. Warm Expressive Human Mouth (crisp gentle curved smile!) ---
    if mouth_style != "hidden" {
        let m_col = if mouth_style == "smile" { Vec3::new(0.84, 0.35, 0.39) } else { Vec3::new(0.72, 0.34, 0.35) };
        let arch = if mouth_style == "smile" { -0.048 } else if mouth_style == "calm" { -0.024 } else { -0.012 };
        let span = if mouth_style == "smile" { 0.235 } else { 0.185 };
        let (v, f) = make_face_arc(
            rfx * 1.018, rfy * 1.018, rfz * 1.022,
            PI * 0.5 - span * 0.5, PI * 0.5 + span * 0.5,
            PI * 0.684,
            arch,
            0.036,
            0.0,
            head_c,
        );
        model.add_part(make_mesh_part("mouth", "head", v, f, m_col, mat_face.clone(), 0.0, None, false));
        // Soft lower-lip highlight shadow grounding the mouth cleanly
        let (v, f) = make_face_arc(
            rfx * 1.014, rfy * 1.014, rfz * 1.016,
            PI * 0.5 - span * 0.28, PI * 0.5 + span * 0.28,
            PI * 0.724,
            -0.012,
            0.018,
            0.0,
            head_c,
        );
        model.add_part(make_mesh_part("lip_shadow", "head", v, f, mix_rgb(c_skin, Vec3::new(0.76, 0.42, 0.44), 0.44), mat_face.clone(), 0.0, None, false));
    }

    // --- 4. Refined Facial Hair for NPCs ---
    match beard_style.as_str() {
        "long_beard" => {
            let b_col = Vec3::new(0.93, 0.94, 0.97);
            let (v, f) = make_tube(
                &[
                    Vec3::new(0.0, head_c[1] - 0.115 * head_scale, rz * 0.80),
                    Vec3::new(0.0, head_c[1] - 0.26 * head_scale, rz * 0.88),
                    Vec3::new(0.0, head_c[1] - 0.43 * head_scale, rz * 0.70),
                ],
                &[0.052, 0.042, 0.010],
                10,
                4,
                0.52,
                true,
            );
            model.add_part(make_mesh_part("beard_long", "head", v, f, b_col, mat_beard.clone(), 0.14, None, false));
            for side in [-1.0f32, 1.0] {
                let (v, f) = make_tube(
                    &[
                        Vec3::new(side * 0.012, head_c[1] - 0.068 * head_scale, rz * 0.92),
                        Vec3::new(side * 0.075, head_c[1] - 0.092 * head_scale, rz * 0.86),
                        Vec3::new(side * 0.132, head_c[1] - 0.138 * head_scale, rz * 0.72),
                    ],
                    &[0.018, 0.016, 0.006],
                    8,
                    3,
                    1.0,
                    true,
                );
                model.add_part(make_mesh_part(format!("mustache_{side}"), "head", v, f, b_col, mat_beard.clone(), 0.0, None, false));
            }
        }
        "short_beard" => {
            let b_col = adjust_rgb(c_hair, 0.90);
            let (v, f) = make_tube(
                &[
                    Vec3::new(0.0, head_c[1] - 0.115 * head_scale, rz * 0.78),
                    Vec3::new(0.0, head_c[1] - 0.180 * head_scale, rz * 0.82),
                    Vec3::new(0.0, head_c[1] - 0.228 * head_scale, rz * 0.70),
                ],
                &[0.042, 0.034, 0.010],
                8,
                3,
                0.55,
                true,
            );
            model.add_part(make_mesh_part("beard_short", "head", v, f, b_col, mat_beard.clone(), 0.16, None, false));
            for side in [-1.0f32, 1.0] {
                let (v, f) = make_tube(
                    &[
                        Vec3::new(side * 0.012, head_c[1] - 0.068 * head_scale, rz * 0.92),
                        Vec3::new(side * 0.066, head_c[1] - 0.084 * head_scale, rz * 0.85),
                        Vec3::new(side * 0.102, head_c[1] - 0.108 * head_scale, rz * 0.72),
                    ],
                    &[0.015, 0.014, 0.005],
                    6,
                    3,
                    1.0,
                    true,
                );
                model.add_part(make_mesh_part(format!("smith_mustache_{side}"), "head", v, f, b_col, mat_beard.clone(), 0.0, None, false));
            }
        }
        "mustache" => {
            let b_col = adjust_rgb(c_hair, 0.90);
            for side in [-1.0f32, 1.0] {
                let (v, f) = make_tube(
                    &[
                        Vec3::new(side * 0.010, head_c[1] - 0.066 * head_scale, rz * 0.92),
                        Vec3::new(side * 0.066, head_c[1] - 0.080 * head_scale, rz * 0.86),
                        Vec3::new(side * 0.108, head_c[1] - 0.105 * head_scale, rz * 0.74),
                    ],
                    &[0.014, 0.013, 0.005],
                    6,
                    3,
                    1.0,
                    true,
                );
                model.add_part(make_mesh_part(format!("mustache_{side}"), "head", v, f, b_col, mat_beard.clone(), 0.0, None, false));
            }
        }
        _ => {}
    }
}

fn build_hair_and_headgear(
    model: &mut AssetModel,
    head_c: [f32; 3],
    head_r: [f32; 3],
    palette: &BTreeMap<String, String>,
    appearance: &Value,
) {
    let [rx, ry, rz] = head_r;
    let [cx, cy, cz] = head_c;
    let c_hair = hex_to_rgb(palette.get("hair").map(|s| s.as_str()).unwrap_or("#262130"));
    let c_hair_hi = mix_rgb(c_hair, Vec3::ONE, 0.15);
    let c_accent = hex_to_rgb(palette.get("accent").map(|s| s.as_str()).unwrap_or("#D8A954"));
    let c_ribbon = hex_to_rgb(palette.get("ribbon").map(|s| s.as_str()).unwrap_or("#69BFC4"));
    let c_primary = hex_to_rgb(palette.get("primary").map(|s| s.as_str()).unwrap_or("#2D5D7B"));

    let mat_hair = MaterialSpec::hair("hair");
    let mat_gold = MaterialSpec::gold("head_gold");
    let mat_jade = MaterialSpec::jade("head_jade", 0.12);
    let mat_cloth = MaterialSpec::silk("head_cloth");

    let hair_style = appearance.get_str("hair_style", "high_ponytail").to_lowercase();

    // 1. Natural Cranium Hair Shell (sits cleanly over top & back of skull, never bulging over eyes!)
    let (v, f) = make_sphere(rx * 1.07, ry * 1.04, rz * 1.11, 14, 22, [cx, cy + 0.022, cz - 0.032]);
    model.add_part(make_mesh_part("hair_cap", "head", v, f, c_hair, mat_hair.clone(), 0.18, Some(c_hair_hi), false));

    // 2. Natural Parted Forehead Sweeps (parted from crown -> sweeping smoothly to temples ABOVE brows!)
    if hair_style != "merchant_cap" {
        if hair_style == "taoist_bun" {
            // Sleek swept-back silver hairline + graceful temple strands (clean forehead above wise brows!)
            let (v, f) = make_sphere(rx * 0.96, ry * 0.38, rz * 0.98, 10, 18, [cx, cy + ry * 0.72, cz - 0.018]);
            model.add_part(make_mesh_part("elder_hairline", "head", v, f, c_hair, mat_hair.clone(), 0.0, Some(c_hair_hi), false));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_tube(
                    &[
                        Vec3::new(cx + side * rx * 0.80, cy + 0.11, cz + 0.035),
                        Vec3::new(cx + side * rx * 0.90, cy - 0.05, cz + 0.042),
                        Vec3::new(cx + side * rx * 0.80, cy - 0.19, cz + 0.018),
                    ],
                    &[0.028, 0.022, 0.008],
                    8,
                    3,
                    0.55,
                    true,
                );
                model.add_part(make_mesh_part(format!("elder_temple_{tag}"), "head", v, f, c_hair, mat_hair.clone(), 0.0, None, false));
            }
        } else if hair_style == "twin_buns" {
            // Soft Center-Parted Fairy Hair Sweeps (温柔中分八字刘海 — frames forehead & temples cleanly!)
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                // Main sweeping front curtain lock from crown parting to temple
                let (v, f) = make_tube(
                    &[
                        Vec3::new(cx + side * 0.015, cy + ry * 0.92, cz + rz * 0.42),
                        Vec3::new(cx + side * rx * 0.56, cy + ry * 0.64, cz + rz * 0.86),
                        Vec3::new(cx + side * rx * 0.96, cy + ry * 0.18, cz + rz * 0.52),
                    ],
                    &[0.044, 0.052, 0.022],
                    8,
                    4,
                    0.42,
                    true,
                );
                model.add_part(make_mesh_part(format!("fairy_sweep_{tag}"), "head", v, f, c_hair, mat_hair.clone(), 0.0, Some(c_hair_hi), false));
                // Delicate wispy inner bang strand stopping cleanly ABOVE eyebrows!
                let (v, f) = make_tube(
                    &[
                        Vec3::new(cx + side * 0.012, cy + ry * 0.88, cz + rz * 0.55),
                        Vec3::new(cx + side * 0.048, cy + ry * 0.64, cz + rz * 0.96),
                        Vec3::new(cx + side * 0.068, cy + ry * 0.42, cz + rz * 0.96),
                    ],
                    &[0.028, 0.024, 0.006],
                    7,
                    3,
                    0.35,
                    true,
                );
                model.add_part(make_mesh_part(format!("fairy_wisp_{tag}"), "head", v, f, c_hair, mat_hair.clone(), 0.0, Some(c_hair_hi), false));
            }
        } else {
            // Handsome Side-Parted Guofeng Hero Sweeps (俊逸偏分额发 — natural diagonal parting, zero visor!)
            let sweeps: &[([f32; 3], [f32; 3], [f32; 3], [f32; 3])] = &[
                // Wide right-to-left diagonal sweep across upper forehead
                ([0.045, ry * 0.92, rz * 0.40], [-0.025, ry * 0.72, rz * 0.90], [-rx * 0.82, ry * 0.30, rz * 0.68], [0.046, 0.052, 0.020]),
                // Secondary diagonal sweep framing right temple
                ([0.045, ry * 0.90, rz * 0.42], [rx * 0.56, ry * 0.66, rz * 0.84], [rx * 0.95, ry * 0.22, rz * 0.52], [0.042, 0.048, 0.020]),
                // Subtle tapered center-left wisp just above left brow
                ([0.020, ry * 0.86, rz * 0.56], [-0.045, ry * 0.62, rz * 0.96], [-0.085, ry * 0.40, rz * 0.94], [0.030, 0.024, 0.006]),
                // Subtle tapered right wisp above right brow
                ([0.055, ry * 0.84, rz * 0.56], [0.088, ry * 0.60, rz * 0.93], [0.115, ry * 0.38, rz * 0.86], [0.026, 0.022, 0.006]),
            ];
            for (idx, (p0, p1, p2, rad)) in sweeps.iter().enumerate() {
                let (v, f) = make_tube(
                    &[
                        Vec3::new(cx + p0[0], cy + p0[1], cz + p0[2]),
                        Vec3::new(cx + p1[0], cy + p1[1], cz + p1[2]),
                        Vec3::new(cx + p2[0], cy + p2[1], cz + p2[2]),
                    ],
                    rad,
                    8,
                    4,
                    0.40,
                    true,
                );
                model.add_part(make_mesh_part(format!("hero_sweep_{idx}"), "head", v, f, c_hair, mat_hair.clone(), 0.0, Some(c_hair_hi), false));
            }
        }
    }

    // 3. Natural Cheek-Hugging Side Locks (柔顺贴脸鬓发)
    if matches!(hair_style.as_str(), "high_ponytail" | "twin_buns" | "dragon_crown") {
        let lock_len = if hair_style == "twin_buns" { 0.26 } else { 0.19 };
        for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
            let (v, f) = make_tube(
                &[
                    Vec3::new(cx + side * rx * 0.90, cy + 0.06, cz + 0.052),
                    Vec3::new(cx + side * rx * 0.92, cy - lock_len * 0.46, cz + 0.068),
                    Vec3::new(cx + side * rx * 0.72, cy - lock_len, cz + 0.056),
                ],
                &[0.032, 0.025, 0.006],
                8,
                4,
                0.50,
                true,
            );
            model.add_part(make_mesh_part(format!("hair_sidelock_{tag}"), "head", v, f, c_hair, mat_hair.clone(), 0.0, Some(c_hair_hi), false));
        }
    }

    // 4. Style-specific Crowns, Buns, Hats & Dynamic Back Hair
    match hair_style.as_str() {
        "high_ponytail" => {
            // Snug silk forehead headband sitting cleanly along the upper hairline!
            let (v, f) = make_torus(rx * 0.96, 0.013, 24, 8, [cx, cy + 0.122, cz - 0.020], false);
            let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, (rz / rx) * 0.98]);
            model.add_part(make_mesh_part("headband", "head", v, f, c_ribbon, mat_cloth.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.018, 0.022, 0.014, 8, 10, [cx, cy + 0.122, cz + rz * 0.92]);
            model.add_part(make_mesh_part("headband_gem", "head", v, f, c_accent, mat_gold.clone(), 0.0, None, false));
            // Gold topknot crown (束发金冠)
            let (v, f) = make_lathe(&[(0.044, 0.0), (0.054, 0.042), (0.046, 0.068)], 14, 1.0, true, true, [cx, cy + ry * 0.94, cz - 0.062], (0.0, TAU));
            model.add_part(make_mesh_part("hair_crown", "head", v, f, c_accent, mat_gold.clone(), 0.0, None, false));
            // Sweeping dynamic ponytail
            let (v, f) = make_tube(
                &[Vec3::ZERO, Vec3::new(0.0, 0.09, -0.08), Vec3::new(0.0, -0.08, -0.20), Vec3::new(0.0, -0.34, -0.24)],
                &[0.052, 0.072, 0.054, 0.010],
                10,
                5,
                0.75,
                true,
            );
            model.add_part(make_mesh_part("ponytail_main", "hair_tail", v, f, c_hair, mat_hair.clone(), 0.22, Some(c_hair_hi), false));
            for side in [-1.0f32, 1.0] {
                let (v, f) = make_ribbon(
                    &[Vec3::new(side * 0.02, -0.01, -0.02), Vec3::new(side * 0.08, -0.10, -0.14), Vec3::new(side * 0.13, -0.26, -0.20)],
                    &[0.016, 0.020, 0.008],
                    0.006,
                    4,
                );
                model.add_part(make_mesh_part(format!("headband_tail_{side}"), "hair_tail", v, f, c_ribbon, mat_cloth.clone(), 0.0, None, false));
            }
        }
        "twin_buns" => {
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (bx, by, bz) = (cx + side * rx * 0.84, cy + ry * 0.85, cz - 0.015);
                let (v, f) = make_sphere(0.068, 0.068, 0.064, 10, 14, [bx, by, bz]);
                model.add_part(make_mesh_part(format!("hair_bun_{tag}"), "head", v, f, c_hair, mat_hair.clone(), 0.0, Some(c_hair_hi), false));
                let (v, f) = make_torus(0.052, 0.011, 14, 6, [bx - side * 0.015, by - 0.022, bz], false);
                model.add_part(make_mesh_part(format!("bun_ring_{tag}"), "head", v, f, c_accent, mat_gold.clone(), 0.0, None, false));
                let (v, f) = make_cylinder(0.006, 0.006, 0.13, 8, 1.0, 0.0, true, true);
                let v = xform_verts(v, [bx, by + 0.01, bz], [0.0, 0.0, side * -48.0], [1.0; 3]);
                model.add_part(make_mesh_part(format!("hairpin_{tag}"), "head", v, f, c_accent, mat_gold.clone(), 0.0, None, false));
                let (v, f) = make_sphere(0.015, 0.015, 0.015, 6, 8, [bx + side * 0.085, by + 0.085, bz]);
                model.add_part(make_mesh_part(format!("hairpin_pearl_{tag}"), "head", v, f, c_ribbon, mat_jade.clone(), 0.0, None, false));
                let (v, f) = make_ribbon(
                    &[Vec3::new(side * 0.13, 0.02, 0.0), Vec3::new(side * 0.18, -0.14, -0.08), Vec3::new(side * 0.16, -0.34, -0.14)],
                    &[0.016, 0.020, 0.008],
                    0.006,
                    4,
                );
                model.add_part(make_mesh_part(format!("bun_ribbon_{tag}"), "hair_tail", v, f, c_ribbon, mat_cloth.clone(), 0.0, None, false));
            }
            let (v, f) = make_tube(&[Vec3::new(0.0, -0.04, -0.02), Vec3::new(0.0, -0.22, -0.10), Vec3::new(0.0, -0.46, -0.14)], &[0.115, 0.135, 0.075], 12, 4, 0.30, true);
            model.add_part(make_mesh_part("hair_back_long", "hair_tail", v, f, c_hair, mat_hair.clone(), 0.22, Some(c_hair_hi), false));
        }
        "dragon_crown" => {
            let (v, f) = make_lathe(&[(0.048, 0.0), (0.060, 0.045), (0.072, 0.092), (0.052, 0.108)], 12, 1.0, true, true, [cx, cy + ry * 0.94, cz - 0.03], (0.0, TAU));
            model.add_part(make_mesh_part("dragon_crown", "head", v, f, c_accent, mat_gold.clone(), 0.0, None, false));
            let horn_col = hex_to_rgb(palette.get("weapon_glow").map(|s| s.as_str()).unwrap_or("#79C5EC"));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_tube(
                    &[
                        Vec3::new(cx + side * 0.082, cy + ry * 0.76, cz + 0.03),
                        Vec3::new(cx + side * 0.145, cy + ry * 1.08, cz - 0.02),
                        Vec3::new(cx + side * 0.195, cy + ry * 1.30, cz - 0.09),
                    ],
                    &[0.022, 0.015, 0.005],
                    8,
                    4,
                    1.0,
                    true,
                );
                model.add_part(make_mesh_part(format!("dragon_horn_{tag}"), "head", v, f, horn_col, MaterialSpec::jade("dragon_horn", 0.22), 0.0, None, false));
            }
            let (v, f) = make_tube(&[Vec3::new(0.0, -0.03, -0.02), Vec3::new(0.0, -0.22, -0.12), Vec3::new(0.0, -0.44, -0.17)], &[0.105, 0.122, 0.052], 10, 4, 0.36, true);
            model.add_part(make_mesh_part("hair_back_dragon", "hair_tail", v, f, c_hair, mat_hair.clone(), 0.22, Some(c_hair_hi), false));
        }
        "taoist_bun" => {
            let (v, f) = make_sphere(0.056, 0.056, 0.056, 8, 12, [cx, cy + ry * 0.98, cz - 0.02]);
            model.add_part(make_mesh_part("taoist_bun", "head", v, f, c_hair, mat_hair.clone(), 0.0, None, false));
            let (v, f) = make_lathe(&[(0.050, 0.0), (0.064, 0.055), (0.054, 0.105), (0.040, 0.12)], 12, 1.0, true, true, [cx, cy + ry * 0.94, cz - 0.02], (0.0, TAU));
            model.add_part(make_mesh_part("taoist_crown", "head", v, f, c_accent, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_cylinder(0.008, 0.008, 0.20, 8, 1.0, 0.0, true, true);
            let v = xform_verts(v, [cx, cy + ry * 1.07, cz - 0.02], [0.0, 0.0, 90.0], [1.0; 3]);
            model.add_part(make_mesh_part("taoist_pin", "head", v, f, hex_to_rgb("#6EE7B7"), mat_jade.clone(), 0.0, None, false));
            let (v, f) = make_tube(&[Vec3::new(0.0, -0.04, -0.02), Vec3::new(0.0, -0.20, -0.09), Vec3::new(0.0, -0.38, -0.12)], &[0.10, 0.11, 0.05], 10, 4, 0.34, true);
            model.add_part(make_mesh_part("taoist_back_hair", "hair_tail", v, f, c_hair, mat_hair.clone(), 0.16, None, false));
        }
        "merchant_cap" => {
            let prof = [(rx * 1.06, 0.0), (rx * 1.08, 0.032), (rx * 0.98, 0.102), (rx * 0.68, 0.152), (0.015, 0.180)];
            let (v, f) = make_lathe(&prof, 20, rz / rx, true, true, [cx, cy + 0.068, cz - 0.01], (0.0, TAU));
            model.add_part(make_mesh_part("merchant_cap", "head", v, f, c_primary, MaterialSpec::cloth("cap"), 0.18, None, false));
            let (v, f) = make_torus(rx * 1.06, 0.014, 22, 8, [cx, cy + 0.075, cz - 0.01], false);
            model.add_part(make_mesh_part("cap_brim", "head", v, f, c_accent, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.024, 0.030, 0.016, 8, 10, [cx, cy + 0.120, cz + rz * 1.01]);
            model.add_part(make_mesh_part("cap_jade", "head", v, f, hex_to_rgb("#4ADE80"), mat_jade.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.022, 0.022, 0.022, 8, 10, [cx, cy + 0.252, cz - 0.01]);
            model.add_part(make_mesh_part("cap_button", "head", v, f, c_accent, mat_gold.clone(), 0.0, None, false));
        }
        _ => {
            let (v, f) = make_torus(rx * 0.97, 0.016, 22, 8, [cx, cy + 0.118, cz - 0.018], false);
            let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, (rz / rx) * 0.98]);
            model.add_part(make_mesh_part("bandana", "head", v, f, c_ribbon, mat_cloth.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.056, 0.052, 0.056, 8, 12, [cx, cy + ry * 1.00, cz - 0.04]);
            model.add_part(make_mesh_part("warrior_knot", "head", v, f, c_hair, mat_hair.clone(), 0.0, None, false));
        }
    }
}

pub fn build_humanoid(bp: &Value) -> AssetModel {
    let asset_id = bp.get_str("id", "hero");
    let name = bp.get_str("name", &asset_id);
    let category = bp.get_str("category", "character");

    let mut palette = default_character_palette();
    for (k, v) in bp.get_string_map("palette") {
        palette.insert(k, v);
    }
    let props = bp.get("proportions").cloned().unwrap_or_else(Value::empty_map);
    let appearance = bp.get("appearance").cloned().unwrap_or_else(Value::empty_map);
    let outfit = bp.get("outfit").cloned().unwrap_or_else(Value::empty_map);
    let weapon_cfg = bp.get("weapon").cloned().unwrap_or_else(Value::empty_map);

    let body_scale = props.get_f32("scale", 1.0);
    let head_scale = props.get_f32("head_scale", 1.0);
    let torso_width = props.get_f32("torso_width", 1.0).clamp(0.86, 1.08);

    let g = |k: &str| hex_to_rgb(palette.get(k).map(|s| s.as_str()).unwrap_or("#CCCCCC"));
    let (c_skin, c_primary, c_secondary, c_accent, c_ribbon, c_boots) =
        (g("skin"), g("primary"), g("secondary"), g("accent"), g("ribbon"), g("boots"));

    let mat_skin = MaterialSpec::skin("skin");
    let mat_cloth = MaterialSpec::cloth("cloth");
    let mat_silk = MaterialSpec::silk("silk");
    let mat_gold = MaterialSpec::gold("gold");
    let mat_armor = MaterialSpec::metal("armor");
    let mat_jade = MaterialSpec::jade("jade", 0.14);

    let mut model = AssetModel::new(asset_id, name, &category);
    model.description = bp.get_str("description", "");
    model.palette = palette.clone();
    model.render_meta = bp.get("render").cloned().unwrap_or_else(Value::empty_map);

    // 1. Sleek 3.3-3.5 Head Heroic Skeleton (feet at y = 0.0)
    model.add_bone("root", None, [0.0, 0.0, 0.0], [0.0; 3]);
    model.add_bone("vfx_root", Some("root"), [0.0, 0.14, 0.0], [0.0; 3]);
    model.add_bone("vfx_cast", Some("root"), [0.0, 0.0, 0.0], [0.0; 3]);
    model.add_bone("pelvis", Some("root"), [0.0, 0.54, 0.0], [0.0, -4.0, 0.0]);
    model.add_bone("leg_l", Some("pelvis"), [0.068 * torso_width, -0.02, 0.0], [4.0, 6.0, 2.0]);
    model.add_bone("leg_r", Some("pelvis"), [-0.068 * torso_width, -0.02, 0.0], [-4.0, -6.0, -2.0]);
    model.add_bone("torso", Some("pelvis"), [0.0, 0.08, 0.0], [0.0, 4.0, 0.0]);
    model.add_bone("arm_l", Some("torso"), [0.146 * torso_width, 0.30, 0.0], [-6.0, 0.0, 12.0]);
    model.add_bone("arm_r", Some("torso"), [-0.146 * torso_width, 0.30, 0.0], [-18.0, 0.0, -15.0]);

    let wtype = weapon_cfg.get_str("type", "none").to_lowercase();
    let wpn_rest = match wtype.as_str() {
        "spear" | "staff" => [18.0, -14.0, 14.0],
        "fan" => [34.0, -24.0, 20.0],
        "sword" | "saber" => [40.0, -24.0, 22.0],
        "whisk" => [38.0, -22.0, 26.0],
        _ => [42.0, -16.0, 16.0],
    };
    model.add_bone("weapon_r", Some("arm_r"), [-0.02, -0.34, 0.04], wpn_rest);
    model.add_bone("head", Some("torso"), [0.0, 0.40, 0.0], [0.0; 3]);
    model.add_bone("hair_tail", Some("head"), [0.0, 0.32 * head_scale, -0.11 * head_scale], [0.0; 3]);
    model.add_bone("ribbon_l", Some("torso"), [0.13 * torso_width, 0.28, -0.05], [0.0; 3]);
    model.add_bone("ribbon_r", Some("torso"), [-0.13 * torso_width, 0.28, -0.05], [0.0; 3]);

    // 2. Slender Legs & Sleek Guofeng Boots
    for bname in ["leg_l", "leg_r"] {
        let (v, f) = make_capsule(0.042, 0.33, 12, -0.30, Some(0.049));
        model.add_part(make_mesh_part(format!("{bname}_trouser"), bname, v, f, adjust_rgb(c_primary, 0.68), mat_cloth.clone(), 0.22, None, false));
        let (v, f) = make_cylinder(0.044, 0.040, 0.25, 12, 1.0, -0.50, true, true);
        model.add_part(make_mesh_part(format!("{bname}_boot_shaft"), bname, v, f, c_boots, mat_cloth.clone(), 0.25, None, false));
        let (v, f) = make_torus(0.043, 0.009, 14, 6, [0.0, -0.255, 0.0], false);
        model.add_part(make_mesh_part(format!("{bname}_boot_trim"), bname, v, f, c_accent, mat_gold.clone(), 0.0, None, false));
        let (v, f) = make_sphere(0.043, 0.036, 0.078, 8, 12, [0.0, -0.484, 0.028]);
        model.add_part(make_mesh_part(format!("{bname}_foot"), bname, v, f, c_boots, mat_cloth.clone(), 0.25, None, false));
    }

    // 3. Slim-Waist Multi-Panel Flowing Hanfu Skirt / Split Coat-Tails
    let robe_style = outfit.get_str("style", "warrior").to_lowercase();
    if matches!(robe_style.as_str(), "robe" | "fairy" | "elder" | "merchant") {
        let prof = [(0.185 * torso_width, -0.44), (0.155 * torso_width, -0.26), (0.122 * torso_width, -0.08), (0.096 * torso_width, 0.06)];
        let (v, f) = make_lathe(&prof, 20, 0.78, true, true, [0.0; 3], (0.0, TAU));
        model.add_part(make_mesh_part("robe_skirt", "pelvis", v, f, c_primary, mat_cloth.clone(), 0.26, Some(mix_rgb(c_primary, c_secondary, 0.22)), false));
        let (v, f) = make_torus(0.182 * torso_width, 0.011, 24, 6, [0.0, -0.435, 0.0], false);
        let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, 0.78]);
        model.add_part(make_mesh_part("robe_hem_trim", "pelvis", v, f, c_accent, mat_gold.clone(), 0.0, None, false));
        let (v, f) = make_ribbon(&[Vec3::new(0.0, 0.02, 0.088), Vec3::new(0.0, -0.18, 0.125), Vec3::new(0.0, -0.40, 0.155)], &[0.048 * torso_width, 0.062 * torso_width, 0.052 * torso_width], 0.008, 4);
        model.add_part(make_mesh_part("robe_front_sash", "pelvis", v, f, c_secondary, mat_silk.clone(), 0.14, None, false));
    } else {
        let prof = [(0.125 * torso_width, -0.12), (0.108 * torso_width, -0.02), (0.095 * torso_width, 0.07)];
        let (v, f) = make_lathe(&prof, 16, 0.76, true, true, [0.0; 3], (0.0, TAU));
        model.add_part(make_mesh_part("tunic_hips", "pelvis", v, f, c_primary, mat_cloth.clone(), 0.22, None, false));
        let (v, f) = make_ribbon(&[Vec3::new(0.0, 0.02, 0.082), Vec3::new(0.0, -0.16, 0.105), Vec3::new(0.0, -0.34, 0.118)], &[0.052 * torso_width, 0.064 * torso_width, 0.048 * torso_width], 0.010, 4);
        model.add_part(make_mesh_part("front_tabard", "pelvis", v, f, c_secondary, mat_silk.clone(), 0.16, None, false));
        let (v, f) = make_box(0.095 * torso_width, 0.018, 0.018, [0.0, -0.34, 0.118], 0.004);
        model.add_part(make_mesh_part("front_tabard_trim", "pelvis", v, f, c_accent, mat_gold.clone(), 0.0, None, false));
        for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
            let (v, f) = make_ribbon(&[Vec3::new(side * 0.035, 0.01, -0.082), Vec3::new(side * 0.075, -0.18, -0.125), Vec3::new(side * 0.105, -0.38, -0.165)], &[0.048, 0.062, 0.042], 0.010, 4);
            model.add_part(make_mesh_part(format!("back_coattail_{tag}"), "pelvis", v, f, c_primary, mat_silk.clone(), 0.22, None, false));
            let (v, f) = make_ribbon(&[Vec3::new(side * 0.102 * torso_width, 0.01, 0.0), Vec3::new(side * 0.132 * torso_width, -0.12, -0.01), Vec3::new(side * 0.145 * torso_width, -0.24, -0.015)], &[0.058, 0.068, 0.045], 0.012, 3);
            model.add_part(make_mesh_part(format!("hip_tasset_{tag}"), "pelvis", v, f, c_primary, mat_cloth.clone(), 0.20, None, false));
        }
    }

    // Waist girdle & jade pendant
    let (v, f) = make_cylinder(0.102 * torso_width, 0.096 * torso_width, 0.075, 20, 0.76, 0.025, true, true);
    model.add_part(make_mesh_part("waist_belt", "pelvis", v, f, adjust_rgb(c_accent, 0.90), mat_gold.clone(), 0.0, None, false));
    let (v, f) = make_box(0.062, 0.054, 0.032, [0.0, 0.062, 0.084], 0.008);
    model.add_part(make_mesh_part("belt_buckle", "pelvis", v, f, c_accent, mat_gold.clone(), 0.0, None, false));
    let (v, f) = make_torus(0.024, 0.007, 14, 6, [0.085 * torso_width, -0.03, 0.075], true);
    model.add_part(make_mesh_part("waist_jade", "pelvis", v, f, hex_to_rgb("#5CEAD4"), mat_jade.clone(), 0.0, None, false));

    // 4. Slender V-Tapered Torso, Crossed Collar & Crescent Pauldrons
    let t_prof = [(0.092 * torso_width, 0.0), (0.112 * torso_width, 0.14), (0.138 * torso_width, 0.28), (0.082 * torso_width, 0.35)];
    let (v, f) = make_lathe(&t_prof, 20, 0.72, true, true, [0.0; 3], (0.0, TAU));
    let base_col = if matches!(robe_style.as_str(), "warrior" | "dragon") { c_secondary } else { c_primary };
    model.add_part(make_mesh_part("torso_base", "torso", v, f, base_col, mat_cloth.clone(), 0.20, None, false));

    let j_prof = [(0.098 * torso_width, 0.01), (0.119 * torso_width, 0.14), (0.145 * torso_width, 0.285), (0.090 * torso_width, 0.345)];
    let (v, f) = make_lathe(&j_prof, 18, 0.73, false, false, [0.0; 3], (-PI * 0.78, PI * 0.78));
    let v = xform_verts(v, [0.0; 3], [0.0, 90.0, 0.0], [1.0; 3]);
    model.add_part(make_mesh_part("torso_outer_robe", "torso", v, f, c_primary, mat_cloth.clone(), 0.20, None, false));

    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let (v, f) = make_tube(&[Vec3::new(side * 0.076 * torso_width, 0.335, 0.068), Vec3::new(side * 0.025 * torso_width, 0.20, 0.102), Vec3::new(-side * 0.024 * torso_width, 0.06, 0.088)], &[0.017, 0.016, 0.013], 8, 3, 1.0, true);
        model.add_part(make_mesh_part(format!("collar_{tag}"), "torso", v, f, c_accent, mat_gold.clone(), 0.0, None, false));
    }

    if robe_style == "apron" {
        let (v, f) = make_ribbon(&[Vec3::new(0.0, 0.26, 0.095), Vec3::new(0.0, 0.02, 0.092), Vec3::new(0.0, -0.26, 0.11)], &[0.105 * torso_width, 0.120 * torso_width, 0.125 * torso_width], 0.014, 3);
        model.add_part(make_mesh_part("smith_apron", "torso", v, f, hex_to_rgb("#4E3226"), mat_cloth.clone(), 0.22, None, false));
    }

    let has_pauldrons = outfit.get_bool("pauldrons", matches!(robe_style.as_str(), "warrior" | "dragon" | "fairy"));
    if has_pauldrons {
        let (p_col, p_mat) = if matches!(robe_style.as_str(), "warrior" | "dragon") { (c_accent, mat_gold.clone()) } else { (c_secondary, mat_cloth.clone()) };
        for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
            let (v, f) = make_ribbon(&[Vec3::new(side * 0.095 * torso_width, 0.335, 0.0), Vec3::new(side * 0.162 * torso_width, 0.305, 0.0), Vec3::new(side * 0.205 * torso_width, 0.235, 0.0)], &[0.042, 0.062, 0.036], 0.018, 4);
            model.add_part(make_mesh_part(format!("pauldron_{tag}"), "torso", v, f, p_col, p_mat.clone(), 0.14, None, false));
        }
    }

    let (v, f) = make_cylinder(0.043, 0.039, 0.10, 14, 1.0, 0.33, true, true);
    model.add_part(make_mesh_part("neck", "torso", v, f, adjust_rgb(c_skin, 0.94), mat_skin.clone(), 0.0, None, false));

    // 5. Slender Arms & Sleeves
    let wide_sleeves = outfit.get_bool("wide_sleeves", matches!(robe_style.as_str(), "robe" | "fairy" | "elder" | "merchant"));
    for bname in ["arm_l", "arm_r"] {
        if wide_sleeves {
            let (v, f) = make_lathe(&[(0.072, -0.30), (0.058, -0.16), (0.042, -0.04), (0.038, 0.03)], 14, 0.82, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part(format!("{bname}_sleeve"), bname, v, f, c_primary, mat_cloth.clone(), 0.22, None, false));
            let (v, f) = make_torus(0.070, 0.009, 16, 6, [0.0, -0.295, 0.0], false);
            let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, 0.82]);
            model.add_part(make_mesh_part(format!("{bname}_cuff"), bname, v, f, c_accent, mat_gold.clone(), 0.0, None, false));
        } else {
            let (v, f) = make_capsule(0.037, 0.32, 12, -0.30, Some(0.042));
            model.add_part(make_mesh_part(format!("{bname}_upper"), bname, v, f, c_secondary, mat_cloth.clone(), 0.16, None, false));
            let (v, f) = make_cylinder(0.040, 0.045, 0.14, 12, 1.0, -0.30, true, true);
            model.add_part(make_mesh_part(format!("{bname}_bracer"), bname, v, f, c_primary, mat_armor.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.044, 0.008, 14, 6, [0.0, -0.165, 0.0], false);
            model.add_part(make_mesh_part(format!("{bname}_bracer_trim"), bname, v, f, c_accent, mat_gold.clone(), 0.0, None, false));
        }
        let (v, f) = make_sphere(0.036, 0.040, 0.034, 8, 10, [0.0, -0.33, 0.01]);
        model.add_part(make_mesh_part(format!("{bname}_hand"), bname, v, f, c_skin, mat_skin.clone(), 0.0, None, false));
    }

    // 6. Sculpted Natural Human-Anime Head, Ears, 3D Nose, Expressive Face & Parted Hair!
    let head_r = [0.175 * head_scale, 0.180 * head_scale, 0.168 * head_scale];
    let head_c = [0.0, 0.175 * head_scale, 0.0];
    let (v, f) = make_human_head(head_r[0], head_r[1], head_r[2], head_c);
    model.add_part(make_mesh_part("head_base", "head", v, f, c_skin, mat_skin.clone(), 0.05, None, false));

    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let (v, f) = make_sphere(0.025 * head_scale, 0.038 * head_scale, 0.020 * head_scale, 8, 10, [side * head_r[0] * 0.96, head_c[1] - 0.012, -0.008]);
        model.add_part(make_mesh_part(format!("ear_{tag}"), "head", v, f, adjust_rgb(c_skin, 0.96), mat_skin.clone(), 0.0, None, false));
    }

    build_human_face(&mut model, head_c, head_r, head_scale, &palette, &appearance);
    build_hair_and_headgear(&mut model, head_c, head_r, &palette, &appearance);

    // 7. Back Accessories
    let back_style = outfit.get_str("back_accessory", "ribbons").to_lowercase();
    match back_style.as_str() {
        "ribbons" | "xian_ribbons" => {
            for &(side, bname) in &[(1.0f32, "ribbon_l"), (-1.0f32, "ribbon_r")] {
                let (v, f) = make_ribbon(
                    &[Vec3::ZERO, Vec3::new(side * 0.12, 0.14, -0.09), Vec3::new(side * 0.24, -0.04, -0.17), Vec3::new(side * 0.18, -0.34, -0.15), Vec3::new(side * 0.23, -0.58, -0.06)],
                    &[0.018, 0.028, 0.030, 0.022, 0.008],
                    0.006,
                    6,
                );
                model.add_part(make_mesh_part(format!("{bname}_silk"), bname, v, f, c_ribbon, mat_silk.clone(), 0.0, Some(mix_rgb(c_ribbon, Vec3::ONE, 0.40)), false));
            }
        }
        "cape" => {
            let (v, f) = make_ribbon(&[Vec3::new(0.0, 0.30, -0.095), Vec3::new(0.0, 0.0, -0.165), Vec3::new(0.0, -0.38, -0.225)], &[0.135 * torso_width, 0.185 * torso_width, 0.225 * torso_width], 0.014, 5);
            model.add_part(make_mesh_part("hero_cape", "torso", v, f, c_ribbon, mat_silk.clone(), 0.22, None, false));
        }
        "halo" => {
            let (v, f) = make_torus(0.30, 0.012, 32, 8, [0.0, 0.44, -0.15], true);
            model.add_part(make_mesh_part("immortal_halo", "torso", v, f, c_accent, MaterialSpec::glow("halo", 0.78, 1.0, false), 0.0, None, false));
        }
        "sword_sheath" => {
            let (v, f) = make_box(0.048, 0.72, 0.024, [0.0, 0.10, -0.12], 0.006);
            let v = xform_verts(v, [0.0; 3], [0.0, 0.0, -28.0], [1.0; 3]);
            model.add_part(make_mesh_part("back_sheath", "torso", v, f, adjust_rgb(c_primary, 0.7), mat_armor.clone(), 0.0, None, false));
        }
        _ => {}
    }

    // 8. Weapon, Combat VFX & Custom Extra Parts
    for wp in build_weapon_parts(&weapon_cfg, &palette, "weapon_r", "wpn") {
        model.add_part(wp);
    }
    if category == "character" {
        for vp in build_combat_vfx_parts(&palette, &weapon_cfg) {
            model.add_part(vp);
        }
    }
    append_extra_parts(&mut model, bp, &palette);

    if (body_scale - 1.0).abs() > 1e-4 {
        let smat = Mat4::scale(body_scale, body_scale, body_scale);
        for b in model.bones.values_mut() {
            b.pivot = [b.pivot[0] * body_scale, b.pivot[1] * body_scale, b.pivot[2] * body_scale];
        }
        model.parts = model.parts.into_iter().map(|p| p.transformed(&smat)).collect();
    }

    let default_anims: Vec<String> = if category == "npc" {
        vec!["idle".into(), "talk".into()]
    } else {
        vec!["idle".into(), "walk".into(), "attack".into(), "cast".into(), "hit".into(), "dead".into()]
    };
    let req = bp.get_string_list("animations").unwrap_or(default_anims);
    model.animations = build_humanoid_animations(&req);

    model
}
