//! Pure-functional 3D character appearance customization (gender, hairstyle, pigments, face sculpting).
//!
//! Operates directly on declarative `Value` blueprints before `build_humanoid` / `compose_character_with_equipment`,
//! guaranteeing custom gender, hair, skin, eye color, and face sculpting remain intact whether the
//! character stands in default plain white under-robe (`素白中衣`) or wears all 6 equipment slots.

use crate::core::data::Value;
use crate::core::math3d::Vec3;

/// Zero-dependency appearance patch applied onto any plain-robe hero blueprint before 3D compilation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeroAppearancePatch {
    pub is_female: bool,
    pub hair_style: String,
    pub hair_color: String,
    pub skin_tone: String,
    pub face_shape: String,
    pub eye_style: String,
    pub eye_color: String,
    pub brow_style: String,
    pub mouth_style: String,
    pub face_width_pct: u8,
    pub chin_length_pct: u8,
    pub eye_scale_pct: u8,
    pub eye_spacing_pct: u8,
    pub brow_tilt_pct: u8,
    pub lip_hue_idx: u8,
}

fn set_map_field(parent: &mut Value, section: &str, key: &str, val: Value) {
    if let Value::Map(ref mut entries) = parent {
        for (k, v) in entries.iter_mut() {
            if k == section {
                v.insert(key, val);
                return;
            }
        }
        let mut sub = Value::empty_map();
        sub.insert(key, val);
        entries.push((section.to_string(), sub));
    }
}

/// Pure function returning a new blueprint `Value` with gender proportions, pigments, hairstyle,
/// and 3D face-sculpting parameters applied cleanly.
pub fn apply_hero_appearance_patch(base_bp: &Value, patch: &HeroAppearancePatch) -> Value {
    let mut bp = base_bp.clone();

    // Gender body proportions (keeping limb bounds cleanly compatible with all 36 equipment pieces!)
    let (scale, torso_width, head_scale) = if patch.is_female {
        (0.96_f64, 0.90_f64, 1.03_f64)
    } else {
        (1.01_f64, 1.03_f64, 1.01_f64)
    };
    set_map_field(&mut bp, "proportions", "scale", Value::Float(scale));
    set_map_field(&mut bp, "proportions", "torso_width", Value::Float(torso_width));
    set_map_field(&mut bp, "proportions", "head_scale", Value::Float(head_scale));

    // Pigments
    set_map_field(&mut bp, "palette", "hair", Value::Str(patch.hair_color.clone()));
    set_map_field(&mut bp, "palette", "skin", Value::Str(patch.skin_tone.clone()));
    set_map_field(&mut bp, "palette", "eye", Value::Str(patch.eye_color.clone()));
    set_map_field(
        &mut bp,
        "palette",
        "blush",
        Value::Str(if patch.is_female { "#F499B2" } else { "#EB9C98" }.to_string()),
    );

    // Hair & sculpted facial attributes
    set_map_field(
        &mut bp,
        "appearance",
        "gender",
        Value::Str(if patch.is_female { "female" } else { "male" }.to_string()),
    );
    set_map_field(&mut bp, "appearance", "hair_style", Value::Str(patch.hair_style.clone()));
    set_map_field(&mut bp, "appearance", "face_shape", Value::Str(patch.face_shape.clone()));
    set_map_field(&mut bp, "appearance", "eye_style", Value::Str(patch.eye_style.clone()));
    set_map_field(&mut bp, "appearance", "brow_style", Value::Str(patch.brow_style.clone()));
    set_map_field(&mut bp, "appearance", "mouth_style", Value::Str(patch.mouth_style.clone()));
    set_map_field(&mut bp, "appearance", "beard", Value::Str("none".to_string()));
    set_map_field(
        &mut bp,
        "appearance",
        "face_width_pct",
        Value::Int(i64::from(patch.face_width_pct.clamp(85, 115))),
    );
    set_map_field(
        &mut bp,
        "appearance",
        "chin_length_pct",
        Value::Int(i64::from(patch.chin_length_pct.clamp(85, 115))),
    );
    set_map_field(
        &mut bp,
        "appearance",
        "eye_scale_pct",
        Value::Int(i64::from(patch.eye_scale_pct.clamp(82, 122))),
    );
    set_map_field(
        &mut bp,
        "appearance",
        "eye_spacing_pct",
        Value::Int(i64::from(patch.eye_spacing_pct.clamp(85, 115))),
    );
    set_map_field(
        &mut bp,
        "appearance",
        "brow_tilt_pct",
        Value::Int(i64::from(patch.brow_tilt_pct.clamp(70, 130))),
    );
    set_map_field(
        &mut bp,
        "appearance",
        "lip_hue_idx",
        Value::Int(i64::from(patch.lip_hue_idx.min(4))),
    );

    bp
}

/// Pure function computing sculpted 3D cranium/face radii `[rx, ry, rz]` from face shape preset & sliders.
pub fn compute_sculpted_head_radii(head_scale: f32, appearance: &Value) -> [f32; 3] {
    let shape = appearance.get_str("face_shape", "oval").to_lowercase();
    let is_female = appearance.get_str("gender", "male").eq_ignore_ascii_case("female");
    let (sx_preset, sy_preset, sz_preset) = match shape.as_str() {
        "slender" => (0.93, 1.04, 0.96),
        "round" => (1.07, 0.95, 1.03),
        "heroic" => (1.03, 1.02, 1.01),
        _ => (1.00, 1.00, 1.00), // oval
    };
    let gender_w = if is_female { 0.96 } else { 1.02 };
    let width_mul = (appearance.get_f32("face_width_pct", 100.0).clamp(85.0, 115.0)) / 100.0;
    let chin_mul = (appearance.get_f32("chin_length_pct", 100.0).clamp(85.0, 115.0)) / 100.0;

    [
        0.158 * head_scale * sx_preset * gender_w * width_mul,
        0.182 * head_scale * sy_preset * chin_mul,
        0.158 * head_scale * sz_preset * (0.92 + 0.08 * width_mul),
    ]
}

/// Pure lookup for curated Guofeng lip pigment (`0..=4`).
pub fn lip_color_for_index(idx: u8, mouth_style: &str) -> Vec3 {
    match idx {
        1 => Vec3::new(0.90, 0.45, 0.52), // 春桃淡粉
        2 => Vec3::new(0.86, 0.25, 0.26), // 明艳朱砂
        3 => Vec3::new(0.76, 0.36, 0.40), // 温润豆沙
        4 => Vec3::new(0.66, 0.18, 0.28), // 典雅绛红
        _ => {
            if mouth_style == "smile" {
                Vec3::new(0.84, 0.35, 0.39)
            } else {
                Vec3::new(0.72, 0.34, 0.35)
            }
        }
    }
}
