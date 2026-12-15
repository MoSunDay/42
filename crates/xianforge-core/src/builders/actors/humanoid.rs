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
    make_box, make_capsule, make_cylinder, make_human_head, make_lathe, make_ribbon, make_sphere,
    make_crystal, make_torus, make_tube, xform_verts,
};

use crate::builders::animations::build_humanoid_animations;
use crate::builders::append_extra_parts;
use super::appearance_custom::compute_sculpted_head_radii;
use super::cloth_ribbons::{
    assign_humanoid_smooth_skin_weights, build_guofeng_cloth_ribbons, make_sculpted_hand,
    XIANXIA_HEAD_SCALE_RATIO, XIANXIA_LEG_LIFT,
};
use super::face::{apply_smoothed_anime_face_normals_and_uv, build_human_face};
use super::plain_body::{build_plain_natural_hair, build_plain_underrobe_body_for_gender};
use crate::builders::poses::humanoid_stance_for_weapon;
use crate::builders::weapons::{build_combat_vfx_parts, build_weapon_parts};

fn build_hair_and_headgear(
    model: &mut AssetModel,
    head_c: [f32; 3],
    head_r: [f32; 3],
    palette: &BTreeMap<String, String>,
    appearance: &Value,
) {
    let [rx, ry, rz] = head_r;
    let [cx, cy, cz] = head_c;
    let c_accent = hex_to_rgb(palette.get("accent").map(|s| s.as_str()).unwrap_or("#D8A954"));
    let c_ribbon = hex_to_rgb(palette.get("ribbon").map(|s| s.as_str()).unwrap_or("#69BFC4"));
    let c_primary = hex_to_rgb(palette.get("primary").map(|s| s.as_str()).unwrap_or("#2D5D7B"));

    let mat_gold = MaterialSpec::gold("head_gold");
    let mat_jade = MaterialSpec::jade("head_jade", 0.12);
    let mat_cloth = MaterialSpec::silk("head_cloth");

    let hair_style = appearance.get_str("hair_style", "high_ponytail").to_lowercase();
    let hair_ctx = super::hair::make_hair_ctx(head_c, head_r, palette, appearance);
    super::hair::build_styled_hair_core(model, &hair_ctx, &hair_style, palette, false);

    // Sect-costumed crowns, hairpins, ribbons & NPC headgear layered cleanly over sculpted hair
    match hair_style.as_str() {
        "high_ponytail" => {
            let (v, f) = make_torus(rx * 0.99, 0.013, 24, 8, [cx, cy + 0.124, cz - 0.018], false);
            let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, (rz / rx) * 0.99]);
            model.add_part(make_mesh_part("headband", "head", v, f, c_ribbon, mat_cloth.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.018, 0.022, 0.014, 8, 10, [cx, cy + 0.124, cz + rz * 0.96]);
            model.add_part(make_mesh_part("headband_gem", "head", v, f, c_accent, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_lathe(&[(0.044, 0.0), (0.054, 0.042), (0.046, 0.068)], 14, 1.0, true, true, [cx, cy + ry * 0.94, cz - rz * 0.56], (0.0, TAU));
            model.add_part(make_mesh_part("hair_crown", "head", v, f, c_accent, mat_gold.clone(), 0.0, None, false));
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
                let (bx, by, bz) = (cx + side * rx * 0.84, cy + ry * 0.86, cz - 0.020);
                let (v, f) = make_torus(0.052, 0.011, 14, 6, [bx - side * 0.018, by - 0.028, bz], false);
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
        }
        "dragon_crown" => {
            let (v, f) = make_lathe(&[(0.048, 0.0), (0.060, 0.045), (0.072, 0.092), (0.052, 0.108)], 12, 1.0, true, true, [cx, cy + ry * 0.96, cz - 0.03], (0.0, TAU));
            model.add_part(make_mesh_part("dragon_crown", "head", v, f, c_accent, mat_gold.clone(), 0.0, None, false));
        }
        "taoist_bun" => {
            let (v, f) = make_lathe(&[(0.052, 0.0), (0.066, 0.055), (0.056, 0.105), (0.042, 0.12)], 12, 1.0, true, true, [cx, cy + ry * 1.01, cz - rz * 0.14], (0.0, TAU));
            model.add_part(make_mesh_part("taoist_crown", "head", v, f, c_accent, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_cylinder(0.008, 0.008, 0.20, 8, 1.0, 0.0, true, true);
            let v = xform_verts(v, [cx, cy + ry * 1.14, cz - rz * 0.14], [0.0, 0.0, 90.0], [1.0; 3]);
            model.add_part(make_mesh_part("taoist_pin", "head", v, f, hex_to_rgb("#6EE7B7"), mat_jade.clone(), 0.0, None, false));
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
        "flowing_long" | "side_braid" | "noble_knot" => {}
        _ => {
            let (v, f) = make_torus(rx * 1.00, 0.016, 22, 8, [cx, cy + 0.120, cz - 0.018], false);
            let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, (rz / rx) * 0.99]);
            model.add_part(make_mesh_part("bandana", "head", v, f, c_ribbon, mat_cloth.clone(), 0.0, None, false));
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
    // Golden 4.2~4.5 Xianxia head-to-body ratio scaling (synced with HeroBodyMetrics!)
    let head_scale = props.get_f32("head_scale", 1.0) * XIANXIA_HEAD_SCALE_RATIO;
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

    // 1. Sleek 3.3-3.5 Head Articulated Heroic Skeleton (18 bones with elbows & knees, feet at y = 0.0)
    let wtype = weapon_cfg.get_str("type", "none").to_lowercase();
    let stance_key = if wtype == "none" {
        "none".to_string()
    } else {
        let explicit = weapon_cfg.get_str("stance", "").to_lowercase();
        if !explicit.is_empty() { explicit } else { wtype.clone() }
    };
    let stance = humanoid_stance_for_weapon(&stance_key);

    model.add_bone("root", None, [0.0, 0.0, 0.0], [0.0; 3]);
    model.add_bone("vfx_root", Some("root"), [0.0, 0.14, 0.0], [0.0; 3]);
    model.add_bone("vfx_cast", Some("root"), [0.0, 0.0, 0.0], [0.0; 3]);
    model.add_bone("pelvis", Some("root"), [0.0, stance.pelvis_y + XIANXIA_LEG_LIFT, 0.0], stance.pelvis_rot);
    model.add_bone("leg_l", Some("pelvis"), [0.068 * torso_width, -0.02, 0.0], stance.leg_l_rot);
    model.add_bone("shin_l", Some("leg_l"), [0.0, -0.270, 0.0], stance.shin_l_rot);
    model.add_bone("leg_r", Some("pelvis"), [-0.068 * torso_width, -0.02, 0.0], stance.leg_r_rot);
    model.add_bone("shin_r", Some("leg_r"), [0.0, -0.270, 0.0], stance.shin_r_rot);
    model.add_bone("skirt_front", Some("pelvis"), [0.0, 0.0, 0.08], [0.0; 3]);
    model.add_bone("skirt_back", Some("pelvis"), [0.0, 0.0, -0.08], [0.0; 3]);
    // Stratified 3-tier spine (`pelvis -> spine -> torso -> chest`) with slender 4.35-head Xianxia proportions
    model.add_bone("spine", Some("pelvis"), [0.0, 0.04, 0.0], [0.0; 3]);
    model.add_bone("torso", Some("spine"), [0.0, 0.04, 0.0], stance.torso_rot);
    model.add_bone("chest", Some("torso"), [0.0, 0.265, 0.0], [0.0; 3]);
    model.add_bone("arm_l", Some("chest"), [0.136 * torso_width, 0.050, 0.0], stance.arm_l_rot);
    model.add_bone("forearm_l", Some("arm_l"), [0.0, -0.17, 0.0], stance.forearm_l_rot);
    model.add_bone("weapon_l", Some("forearm_l"), [0.008, -0.172, 0.016], [0.0; 3]);
    model.add_bone("arm_r", Some("chest"), [-0.136 * torso_width, 0.050, 0.0], stance.arm_r_rot);
    model.add_bone("forearm_r", Some("arm_r"), [0.0, -0.17, 0.0], stance.forearm_r_rot);
    model.add_bone("weapon_r", Some("forearm_r"), stance.weapon_pivot, stance.weapon_rot);
    model.add_bone("head", Some("chest"), [0.0, 0.172, 0.0], [0.0; 3]);
    let enable_expressions = category == "character";
    model.add_bone("face_normal", Some("head"), [0.0; 3], [0.0; 3]);
    if enable_expressions {
        model.add_bone("face_ko", Some("head"), [0.0; 3], [0.0; 3]);
        model.add_bone("face_wince", Some("head"), [0.0; 3], [0.0; 3]);
        model.add_bone("face_happy", Some("head"), [0.0; 3], [0.0; 3]);
        model.add_bone("face_fierce", Some("head"), [0.0; 3], [0.0; 3]);
        model.add_bone("face_chant", Some("head"), [0.0; 3], [0.0; 3]);
    }
    model.add_bone("hair_tail", Some("head"), [0.0, 0.32 * head_scale, -0.11 * head_scale], [0.0; 3]);
    model.add_bone("hair_tail_2", Some("hair_tail"), [0.0, -0.18 * head_scale, -0.04 * head_scale], [0.0; 3]);
    model.add_bone("ribbon_l", Some("chest"), [0.13 * torso_width, 0.04, -0.05], [0.0; 3]);
    model.add_bone("ribbon_l_2", Some("ribbon_l"), [0.16, -0.20, -0.10], [0.0; 3]);
    model.add_bone("ribbon_r", Some("chest"), [-0.13 * torso_width, 0.04, -0.05], [0.0; 3]);
    model.add_bone("ribbon_r_2", Some("ribbon_r"), [-0.16, -0.20, -0.10], [0.0; 3]);

    let robe_style = outfit.get_str("style", "warrior").to_lowercase();
    let is_plain_body = robe_style == "plain_underrobe";
    let is_female = appearance.get_str("gender", "male").eq_ignore_ascii_case("female");

    if is_plain_body {
        build_plain_underrobe_body_for_gender(&mut model, torso_width, &palette, is_female);
    } else {
    // 2. Articulated Slender Legs (Thigh -> Knee -> Boot & Foot)
    for (leg_b, shin_b) in [("leg_l", "shin_l"), ("leg_r", "shin_r")] {
        let (v, f) = make_capsule(0.043, 0.25, 12, -0.25, Some(0.049));
        model.add_part(make_mesh_part(format!("{leg_b}_trouser"), leg_b, v, f, adjust_rgb(c_primary, 0.68), mat_cloth.clone(), 0.22, None, false));
        let (v, f) = make_cylinder(0.044, 0.041, 0.26, 12, 1.0, -0.25, true, true);
        model.add_part(make_mesh_part(format!("{leg_b}_boot_shaft"), shin_b, v, f, c_boots, mat_cloth.clone(), 0.25, None, false));
        let (v, f) = make_torus(0.043, 0.009, 14, 6, [0.0, -0.004, 0.0], false);
        model.add_part(make_mesh_part(format!("{leg_b}_boot_trim"), shin_b, v, f, c_accent, mat_gold.clone(), 0.0, None, false));
        let (v, f) = make_sphere(0.043, 0.036, 0.078, 8, 12, [0.0, -0.234, 0.028]);
        model.add_part(make_mesh_part(format!("{leg_b}_foot"), shin_b, v, f, c_boots, mat_cloth.clone(), 0.25, None, false));
    }

    // 3. Slim-Waist Multi-Panel Flowing Hanfu Skirt / Split Coat-Tails
    if matches!(robe_style.as_str(), "robe" | "fairy" | "elder" | "merchant") {
        let prof = [(0.185 * torso_width, -0.44), (0.155 * torso_width, -0.26), (0.122 * torso_width, -0.08), (0.096 * torso_width, 0.06)];
        let (v, f) = make_lathe(&prof, 20, 0.78, true, true, [0.0; 3], (0.0, TAU));
        model.add_part(make_mesh_part("robe_skirt", "pelvis", v, f, c_primary, mat_cloth.clone(), 0.26, Some(mix_rgb(c_primary, c_secondary, 0.22)), false));
        let (v, f) = make_torus(0.182 * torso_width, 0.011, 24, 6, [0.0, -0.435, 0.0], false);
        let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, 0.78]);
        model.add_part(make_mesh_part("robe_hem_trim", "pelvis", v, f, c_accent, mat_gold.clone(), 0.0, None, false));
        let (v, f) = make_ribbon(&[Vec3::new(0.0, 0.02, 0.008), Vec3::new(0.0, -0.18, 0.045), Vec3::new(0.0, -0.40, 0.075)], &[0.048 * torso_width, 0.062 * torso_width, 0.052 * torso_width], 0.008, 4);
        model.add_part(make_mesh_part("robe_front_sash", "skirt_front", v, f, c_secondary, mat_silk.clone(), 0.14, None, false));
    } else {
        let prof = [(0.125 * torso_width, -0.12), (0.108 * torso_width, -0.02), (0.095 * torso_width, 0.07)];
        let (v, f) = make_lathe(&prof, 16, 0.76, true, true, [0.0; 3], (0.0, TAU));
        model.add_part(make_mesh_part("tunic_hips", "pelvis", v, f, c_primary, mat_cloth.clone(), 0.22, None, false));
        let (v, f) = make_ribbon(&[Vec3::new(0.0, 0.02, 0.002), Vec3::new(0.0, -0.16, 0.025), Vec3::new(0.0, -0.34, 0.038)], &[0.052 * torso_width, 0.064 * torso_width, 0.048 * torso_width], 0.010, 4);
        model.add_part(make_mesh_part("front_tabard", "skirt_front", v, f, c_secondary, mat_silk.clone(), 0.16, None, false));
        let (v, f) = make_box(0.095 * torso_width, 0.018, 0.018, [0.0, -0.34, 0.038], 0.004);
        model.add_part(make_mesh_part("front_tabard_trim", "skirt_front", v, f, c_accent, mat_gold.clone(), 0.0, None, false));
        for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
            let (v, f) = make_ribbon(&[Vec3::new(side * 0.035, 0.01, -0.002), Vec3::new(side * 0.075, -0.18, -0.045), Vec3::new(side * 0.105, -0.38, -0.085)], &[0.048, 0.062, 0.042], 0.010, 4);
            model.add_part(make_mesh_part(format!("back_coattail_{tag}"), "skirt_back", v, f, c_primary, mat_silk.clone(), 0.22, None, false));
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

    // 5. Articulated Slender Arms, Elbows, Forearms & Sleeves
    let wide_sleeves = outfit.get_bool("wide_sleeves", matches!(robe_style.as_str(), "robe" | "fairy" | "elder" | "merchant"));
    for (arm_b, fore_b) in [("arm_l", "forearm_l"), ("arm_r", "forearm_r")] {
        if wide_sleeves {
            let (v, f) = make_lathe(&[(0.056, -0.185), (0.048, -0.10), (0.041, -0.02), (0.038, 0.03)], 14, 0.84, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part(format!("{arm_b}_sleeve_upper"), arm_b, v, f, c_primary, mat_cloth.clone(), 0.20, None, false));
            let (v, f) = make_lathe(&[(0.072, -0.14), (0.062, -0.06), (0.054, 0.015), (0.042, 0.032)], 14, 0.84, true, true, [0.0; 3], (0.0, TAU));
            model.add_part(make_mesh_part(format!("{arm_b}_sleeve"), fore_b, v, f, c_primary, mat_cloth.clone(), 0.22, None, false));
            let (v, f) = make_torus(0.070, 0.009, 16, 6, [0.0, -0.135, 0.0], false);
            let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, 0.84]);
            model.add_part(make_mesh_part(format!("{arm_b}_cuff"), fore_b, v, f, c_accent, mat_gold.clone(), 0.0, None, false));
        } else {
            let (v, f) = make_capsule(0.038, 0.17, 12, -0.17, Some(0.043));
            model.add_part(make_mesh_part(format!("{arm_b}_upper"), arm_b, v, f, c_secondary, mat_cloth.clone(), 0.16, None, false));
            let (v, f) = make_sphere(0.040, 0.040, 0.040, 8, 10, [0.0, 0.0, 0.0]);
            model.add_part(make_mesh_part(format!("{arm_b}_elbow"), fore_b, v, f, c_secondary, mat_cloth.clone(), 0.12, None, false));
            let (v, f) = make_cylinder(0.039, 0.044, 0.155, 12, 1.0, -0.145, true, true);
            model.add_part(make_mesh_part(format!("{arm_b}_bracer"), fore_b, v, f, c_primary, mat_armor.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.044, 0.008, 14, 6, [0.0, -0.006, 0.0], false);
            model.add_part(make_mesh_part(format!("{arm_b}_bracer_trim"), fore_b, v, f, c_accent, mat_gold.clone(), 0.0, None, false));
        }
        let hand_side = if arm_b == "arm_l" { 1.0 } else { -1.0 };
        let (v, f) = make_sculpted_hand(hand_side, [0.0, -0.162, 0.010]);
        model.add_part(make_mesh_part(format!("{arm_b}_hand"), fore_b, v, f, c_skin, mat_skin.clone(), 0.0, None, false));
    }
    }

    // 6. Sculpted Natural Human-Anime Head, Ears, 3D Nose, Expressive Face & Parted Hair!
    let head_r = compute_sculpted_head_radii(head_scale, &appearance);
    let head_c = [0.0, 0.175 * head_scale, 0.0];
    let (v, f) = make_human_head(head_r[0], head_r[1], head_r[2], head_c);
    let mut head_part = make_mesh_part("head_base", "head", v, f, c_skin, mat_skin.clone(), 0.05, None, false);
    apply_smoothed_anime_face_normals_and_uv(&mut head_part, head_c, head_r);
    model.add_part(head_part);

    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let (v, f) = make_sphere(0.025 * head_scale, 0.038 * head_scale, 0.020 * head_scale, 8, 10, [side * head_r[0] * 0.96, head_c[1] - 0.012, -0.008]);
        model.add_part(make_mesh_part(format!("ear_{tag}"), "head", v, f, adjust_rgb(c_skin, 0.96), mat_skin.clone(), 0.0, None, false));
    }

    build_human_face(&mut model, head_c, head_r, head_scale, &palette, &appearance, enable_expressions);
    if is_plain_body {
        build_plain_natural_hair(&mut model, head_c, head_r, &palette, &appearance);
    } else {
        build_hair_and_headgear(&mut model, head_c, head_r, &palette, &appearance);
    }

    // 7. Back Accessories
    let default_back = if is_plain_body { "none" } else { "ribbons" };
    let back_style = outfit.get_str("back_accessory", default_back).to_lowercase();
    match back_style.as_str() {
        "ribbons" | "xian_ribbons" => {
            let wide_slv = !is_plain_body && outfit.get_bool("wide_sleeves", matches!(robe_style.as_str(), "robe" | "fairy" | "elder" | "merchant"));
            build_guofeng_cloth_ribbons(&mut model, is_female, torso_width, c_primary, c_ribbon, c_accent, wide_slv, true);
        }
        "cape" => {
            let (v, f) = make_ribbon(&[Vec3::new(0.0, 0.30, -0.095), Vec3::new(0.0, 0.0, -0.165), Vec3::new(0.0, -0.38, -0.225)], &[0.135 * torso_width, 0.185 * torso_width, 0.225 * torso_width], 0.014, 5);
            model.add_part(make_mesh_part("hero_cape", "torso", v, f, c_ribbon, mat_silk.clone(), 0.22, None, false));
        }
        "halo" => {
            // Celestial 28-Mansion Star Astrolabe Halo (二十八宿星官浑天仪光环 + 星辉披帛)
            let mat_halo_gilt = MaterialSpec::gold("star_mansion_astrolabe").with_texture_slot(5, [2.4, 2.4]);
            let mat_halo_glow = MaterialSpec::glow("halo", 0.62, 0.94, false);
            let mat_halo_jade = MaterialSpec::jade("star_mansion_jade", 0.28).with_texture_slot(15, [2.2, 2.2]);
            let (v, f) = make_torus(0.34, 0.011, 32, 8, [0.0, 0.44, -0.15], true);
            model.add_part(make_mesh_part("immortal_halo", "torso", v, f, c_accent, mat_halo_gilt.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.25, 0.006, 28, 6, [0.0, 0.44, -0.145], true);
            model.add_part(make_mesh_part("star_mansion_inner_ring", "torso", v, f, c_ribbon, mat_halo_glow.clone(), 0.0, None, false));
            for i in 0..4 {
                let a = (i as f32) * (std::f32::consts::TAU * 0.25) + std::f32::consts::FRAC_PI_4;
                let (v, f) = make_crystal(0.020, 0.072, 6, [a.cos() * 0.37, 0.44 + a.sin() * 0.37, -0.15]);
                model.add_part(make_mesh_part(format!("star_mansion_star_{i}"), "torso", v, f, c_accent, mat_halo_jade.clone(), 0.0, None, false));
            }
            build_guofeng_cloth_ribbons(&mut model, is_female, torso_width, c_primary, c_ribbon, c_accent, false, true);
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
        vec![
            "idle".into(),
            "walk".into(),
            "dash".into(),
            "attack".into(),
            "cast".into(),
            "guard".into(),
            "dodge".into(),
            "use_item".into(),
            "hit".into(),
            "weak_idle".into(),
            "sealed".into(),
            "dead".into(),
            "revive".into(),
            "victory".into(),
            "ride_idle".into(),
            "ride_walk".into(),
        ]
    };
    let mut req = bp.get_string_list("animations").unwrap_or_else(|| default_anims.clone());
    if category == "character" {
        for std_anim in &default_anims {
            if !req.iter().any(|a| a == std_anim) {
                req.push(std_anim.clone());
            }
        }
    }
    let has_long_skirt = matches!(robe_style.as_str(), "robe" | "fairy" | "elder" | "merchant");
    model.animations = build_humanoid_animations(&req, &stance_key, has_long_skirt, enable_expressions);
    assign_humanoid_smooth_skin_weights(&mut model);

    model
}
