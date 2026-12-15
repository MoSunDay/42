//! All 6 distinct Guofeng Necklace styles (`torso`, `ribbon_l/r`) and all 6 distinct Weapon styles (`weapon_r`).

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use crate::builders::gear::weapons::build_weapon_parts;
use crate::core::data::Value;
use crate::core::ir::{make_mesh_part, MaterialSpec, MeshPart};
use crate::core::math3d::Vec3;
use crate::core::palette::{hex_to_rgb, mix_rgb};
use crate::core::primitives::{
    make_crystal, make_cylinder, make_lathe, make_ribbon, make_sphere, make_torus, make_tube,
    xform_verts,
};

use super::{HeroBodyMetrics, PaperDollPieceSpec};

/// Map an appearance `visual_preset` string to a `weapons.rs` weapon type key.
pub fn preset_to_weapon_type(preset: &str) -> &'static str {
    match preset {
        "greatsword" | "saber" => "saber",
        "staff" | "gourd_staff" => "staff",
        "spear" => "spear",
        "fan" => "fan",
        "whisk" => "whisk",
        "bow" => "bow",
        "hammer" => "hammer",
        "chakram" => "chakram",
        _ => "sword",
    }
}

/// Build all 6 distinct Necklace silhouettes (`neck_ribbon`, `neck_mirror`, `neck_beads`, `neck_collar`, `neck_pendant`, `neck_shawl`).
pub fn build_necklace_parts(spec: &PaperDollPieceSpec, m: &HeroBodyMetrics) -> Vec<MeshPart> {
    let mut parts = Vec::new();
    let tw = m.torso_width;
    let c_pri = hex_to_rgb(&spec.primary_color);
    let c_sec = hex_to_rgb(&spec.secondary_color);
    let c_acc = hex_to_rgb(&spec.accent_color);

    let mat_silk = MaterialSpec::silk("eq_neck_silk");
    let mat_gold = MaterialSpec::gold("eq_neck_gold");
    let mat_metal = MaterialSpec::metal("eq_neck_metal");
    let mat_jade = MaterialSpec::jade("eq_neck_jade", 0.22);
    let mat_glow = MaterialSpec::glow("eq_neck_glow", 0.65, 1.0, false);

    match spec.visual_preset.as_str() {
        "neck_mirror" => {
            // Heavy gilded-iron Heart-Protection Mirror (`护心宝镜`) + twin armored chest straps
            let (v, f) = make_cylinder(0.056, 0.056, 0.018, 20, 1.0, 0.0, true, true);
            let v = xform_verts(v, [0.0, 0.225, 0.120], [90.0, 0.0, 0.0], [1.0; 3]);
            parts.push(make_mesh_part("eq_neck_mirror_disc", "torso", v, f, c_sec, mat_metal, 0.0, None, false));
            let (v, f) = make_torus(0.058, 0.010, 22, 8, [0.0, 0.225, 0.125], true);
            parts.push(make_mesh_part("eq_neck_mirror_rim", "torso", v, f, c_acc, mat_gold, 0.0, None, false));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_tube(
                    &[Vec3::new(side * 0.085 * tw, 0.340, 0.035), Vec3::new(side * 0.045 * tw, 0.255, 0.118)],
                    &[0.011, 0.011],
                    8,
                    3,
                    0.8,
                    true,
                );
                parts.push(make_mesh_part(format!("eq_neck_mirror_strap_{tag}"), "torso", v, f, c_pri, MaterialSpec::cloth("eq_mirror_strap"), 0.0, None, false));
            }
        }
        "neck_beads" => {
            // 12 oversized glowing thunder-amber prayer beads draped visibly around chest & shoulders!
            for idx in 0..12 {
                let a = (idx as f32 / 12.0) * TAU;
                let x = a.sin() * 0.102 * tw;
                let z = a.cos() * 0.095 + 0.035;
                let y = 0.295 - (a.cos().max(0.0) * 0.075);
                let (v, f) = make_sphere(0.020, 0.020, 0.020, 8, 10, [x, y, z]);
                let bead_col = if idx % 3 == 0 { c_acc } else { c_pri };
                let bead_mat = if idx % 3 == 0 { mat_glow.clone() } else { mat_jade.clone() };
                parts.push(make_mesh_part(format!("eq_neck_bead_{idx}"), "torso", v, f, bead_col, bead_mat, 0.0, None, false));
            }
        }
        "neck_collar" => {
            // Ornate golden phoenix torc collar (`金凤璎珞项圈`) + 3 fiery hanging crystal drops
            let (v, f) = make_torus(0.094 * tw, 0.015, 26, 8, [0.0; 3], false);
            let v = xform_verts(v, [0.0, 0.326, 0.014], [18.0, 0.0, 0.0], [1.0, 1.0, 0.92]);
            parts.push(make_mesh_part("eq_neck_phoenix_torc", "torso", v, f, c_sec, mat_gold.clone(), 0.0, None, false));
            for &(dx, dy, tag) in &[(-0.042f32, 0.278, "r"), (0.0, 0.258, "c"), (0.042, 0.278, "l")] {
                let (v, f) = make_crystal(0.014, 0.046, 6, [0.0; 3]);
                let v = xform_verts(v, [dx, dy, 0.112], [180.0, 0.0, 0.0], [1.0; 3]);
                parts.push(make_mesh_part(format!("eq_neck_flame_drop_{tag}"), "torso", v, f, c_pri, mat_glow.clone(), 0.0, Some(c_acc), false));
            }
        }
        "neck_pendant" => {
            // Carved emerald Bi-disc jade pendant (`平安玉扣`) + hanging silk tassel over chest
            let (v, f) = make_torus(0.082 * tw, 0.006, 22, 6, [0.0; 3], false);
            let v = xform_verts(v, [0.0, 0.330, 0.012], [18.0, 0.0, 0.0], [1.0, 1.0, 0.90]);
            parts.push(make_mesh_part("eq_neck_jade_cord", "torso", v, f, c_acc, mat_gold, 0.0, None, false));
            let (v, f) = make_torus(0.032, 0.012, 18, 8, [0.0, 0.238, 0.118], true);
            parts.push(make_mesh_part("eq_neck_bi_jade", "torso", v, f, c_sec, mat_jade, 0.0, Some(c_pri), false));
            let (v, f) = make_ribbon(
                &[Vec3::new(0.0, 0.205, 0.120), Vec3::new(0.0, 0.135, 0.116), Vec3::new(0.0, 0.085, 0.108)],
                &[0.010, 0.014, 0.008],
                0.005,
                3,
            );
            parts.push(make_mesh_part("eq_neck_jade_tassel", "torso", v, f, c_pri, mat_silk, 0.0, None, false));
        }
        "neck_shawl" => {
            // Sculpted tiered frosted cloud-shoulder mantle (`云肩`) + billowing ice-blue fairy ribbons
            let shawl_prof = [(0.185 * tw, 0.275), (0.155 * tw, 0.325), (0.085 * tw, 0.352)];
            let (v, f) = make_lathe(&shawl_prof, 24, 0.78, true, true, [0.0; 3], (0.0, TAU));
            parts.push(make_mesh_part("eq_neck_cloud_mantle", "torso", v, f, c_pri, mat_silk.clone(), 0.15, Some(c_sec), false));
            let (v, f) = make_torus(0.182 * tw, 0.008, 26, 6, [0.0, 0.276, 0.0], false);
            let v = xform_verts(v, [0.0; 3], [0.0; 3], [1.0, 1.0, 0.78]);
            parts.push(make_mesh_part("eq_neck_mantle_trim", "torso", v, f, c_acc, mat_gold, 0.0, None, false));
            for &(side, bname) in &[(1.0f32, "ribbon_l"), (-1.0f32, "ribbon_r")] {
                let (v, f) = make_ribbon(
                    &[Vec3::ZERO, Vec3::new(side * 0.14, 0.16, -0.09), Vec3::new(side * 0.28, -0.04, -0.18), Vec3::new(side * 0.22, -0.36, -0.15), Vec3::new(side * 0.26, -0.60, -0.05)],
                    &[0.022, 0.036, 0.038, 0.026, 0.010],
                    0.006,
                    6,
                );
                parts.push(make_mesh_part(format!("eq_neck_{bname}_shawl"), bname, v, f, c_sec, mat_silk.clone(), 0.0, Some(mix_rgb(c_pri, Vec3::ONE, 0.45)), false));
            }
        }
        _ => {
            // `neck_ribbon`: Classic immortal flowing twin silk ribbons (`青云灵气披帛`) + throat clasp
            let (v, f) = make_torus(0.082 * tw, 0.010, 22, 8, [0.0; 3], false);
            let v = xform_verts(v, [0.0, 0.332, 0.012], [16.0, 0.0, 0.0], [1.0, 1.0, 0.90]);
            parts.push(make_mesh_part("eq_neck_collar_ring", "torso", v, f, c_acc, mat_gold, 0.0, None, false));
            let (v, f) = make_sphere(0.028, 0.030, 0.014, 10, 12, [0.0, 0.258, 0.118]);
            parts.push(make_mesh_part("eq_neck_pendant_core", "torso", v, f, c_pri, mat_jade, 0.0, Some(c_sec), false));
            for &(side, bname) in &[(1.0f32, "ribbon_l"), (-1.0f32, "ribbon_r")] {
                let (v, f) = make_ribbon(
                    &[Vec3::ZERO, Vec3::new(side * 0.12, 0.14, -0.09), Vec3::new(side * 0.24, -0.04, -0.17), Vec3::new(side * 0.18, -0.34, -0.15), Vec3::new(side * 0.23, -0.58, -0.06)],
                    &[0.018, 0.028, 0.030, 0.022, 0.008],
                    0.006,
                    6,
                );
                parts.push(make_mesh_part(format!("eq_neck_{bname}_shawl"), bname, v, f, c_pri, mat_silk.clone(), 0.0, Some(mix_rgb(c_pri, c_sec, 0.45)), false));
            }
        }
    }

    parts
}

/// Build all 6 distinct Weapon silhouettes (`sword`, `greatsword`, `staff`, `spear`, `fan`, `gourd_staff`) bound to `weapon_r`.
pub fn build_equipped_weapon_parts(
    spec: &PaperDollPieceSpec,
    base_palette: &BTreeMap<String, String>,
) -> Vec<MeshPart> {
    let wtype = preset_to_weapon_type(&spec.visual_preset);
    let mut cfg = BTreeMap::new();
    cfg.insert("type".to_string(), Value::Str(wtype.to_string()));
    cfg.insert("blade_color".to_string(), Value::Str(spec.primary_color.clone()));
    cfg.insert("guard_color".to_string(), Value::Str(spec.accent_color.clone()));
    cfg.insert("glow_color".to_string(), Value::Str(spec.secondary_color.clone()));
    let scale = match spec.visual_preset.as_str() {
        "greatsword" => 1.24,
        "gourd_staff" => 1.06,
        _ => 1.04,
    };
    cfg.insert("scale".to_string(), Value::Float(scale));
    cfg.insert("glow".to_string(), Value::Float(0.28));
    let tier_int = (spec.grade.tier_index().saturating_sub(1)).clamp(1, 4) as i64;
    cfg.insert("tier".to_string(), Value::Int(tier_int));
    cfg.insert("ignited".to_string(), Value::Bool(spec.burn_active));

    let mut pal = base_palette.clone();
    pal.insert("metal".into(), spec.primary_color.clone());
    pal.insert("accent".into(), spec.accent_color.clone());
    pal.insert("weapon_glow".into(), spec.secondary_color.clone());
    pal.insert("ribbon".into(), spec.accent_color.clone());

    let cfg_vec: Vec<(String, Value)> = cfg.into_iter().collect();
    let mut parts = build_weapon_parts(&Value::Map(cfg_vec), &pal, "weapon_r", "eq_wpn");

    // Bespoke 3D additions for `gourd_staff` (sculpted jade alchemy gourd!) & `staff` (floating thunder ring!)
    let c_pri = hex_to_rgb(&spec.primary_color);
    let c_acc = hex_to_rgb(&spec.accent_color);
    if spec.visual_preset == "gourd_staff" {
        let gourd_prof = [(0.006, 0.0), (0.046, 0.03), (0.043, 0.070), (0.022, 0.100), (0.034, 0.132), (0.012, 0.158)];
        let (v, f) = make_lathe(&gourd_prof, 16, 1.0, true, true, [0.066, 0.48, 0.0], (0.0, TAU));
        parts.push(make_mesh_part("eq_wpn_jade_gourd", "weapon_r", v, f, c_pri, MaterialSpec::jade("eq_gourd_jade", 0.24), 0.16, Some(c_acc), false));
        let (v, f) = make_torus(0.034, 0.007, 14, 6, [0.095, 0.575, 0.0], false);
        parts.push(make_mesh_part("eq_wpn_gourd_cord", "weapon_r", v, f, c_acc, MaterialSpec::gold("eq_gourd_gold"), 0.0, None, false));
    } else if spec.visual_preset == "staff" {
        let (v, f) = make_torus(0.115, 0.012, 24, 8, [0.0, 0.72, 0.0], true);
        parts.push(make_mesh_part("eq_wpn_thunder_halo", "weapon_r", v, f, c_acc, MaterialSpec::glow("eq_staff_ring", 0.75, 1.0, false), 0.0, None, false));
    }

    parts
}
