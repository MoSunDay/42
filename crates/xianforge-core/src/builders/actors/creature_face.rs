//! Procedural 6-state facial expression rig for all 12 creature/pet skeleton archetypes.
//!
//! Automatically detects each creature's face anchor bone (`"head"` or `"body"`) and existing
//! eye geometry, binds default eyes cleanly to `"face_normal"` (zero rest-pose shift), and
//! adds sculpted `face_fierce` (roar/attack), `face_wince` (hit/sealed), `face_ko` (defeated),
//! `face_happy` (victory), and `face_chant` (casting) bones within the 32-bone GPU budget.

use std::collections::BTreeMap;

use crate::core::ir::{make_mesh_part, AssetModel, MaterialSpec};
use crate::core::math3d::Vec3;
use crate::core::palette::hex_to_rgb;
use crate::core::primitives::{make_box, make_sphere, xform_verts};

/// Attach the canonical 6-bone facial expression rig (`face_normal`, `face_fierce`, `face_wince`,
/// `face_ko`, `face_happy`, `face_chant`) to any built creature `AssetModel`.
pub fn attach_creature_expression_rig(
    model: &mut AssetModel,
    palette: &BTreeMap<String, String>,
) {
    let parent_bone = if model.bones.contains_key("head") {
        "head"
    } else if model.bones.contains_key("body") {
        "body"
    } else {
        "root"
    };

    // Detect existing eye/blush/smile parts on parent_bone to compute exact face anchor & re-bind to face_normal
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut sum_y = 0.0f32;
    let mut max_z = f32::NEG_INFINITY;
    let mut eye_vert_count = 0usize;

    for part in &mut model.parts {
        if part.bone != parent_bone {
            continue;
        }
        let lname = part.name.to_lowercase();
        let is_eye = lname.contains("eye");
        let is_expr_part = is_eye || lname.contains("smile") || lname.contains("mouth");
        if is_eye {
            for v in &part.vertices {
                min_x = min_x.min(v.x);
                max_x = max_x.max(v.x);
                sum_y += v.y;
                max_z = max_z.max(v.z);
                eye_vert_count += 1;
            }
        }
        if is_expr_part {
            part.bone = "face_normal".to_string();
        }
    }

    let (eye_sep, eye_y, eye_z) = if eye_vert_count > 0 {
        let half_span = ((max_x - min_x) * 0.36).clamp(0.036, 0.14);
        let cy = sum_y / (eye_vert_count as f32);
        (half_span, cy, max_z + 0.008)
    } else {
        // Fallback for sword/rune spirits without explicit sphere eyes
        (0.048, 0.06, 0.085)
    };

    for expr_bone in super::face::FACE_EXPR_BONES {
        if !model.bones.contains_key(expr_bone) {
            model.add_bone(expr_bone, Some(parent_bone), [0.0; 3], [0.0; 3]);
        }
    }

    let c_eye = hex_to_rgb(palette.get("eye").map(|s| s.as_str()).unwrap_or("#2D2345"));
    let c_glow = hex_to_rgb(palette.get("glow").map(|s| s.as_str()).unwrap_or("#FFDD55"));
    let c_blush = hex_to_rgb(palette.get("blush").map(|s| s.as_str()).unwrap_or("#FF98AA"));
    let mat_face = MaterialSpec::face_unlit("pet_face_expr");
    let mat_glow = MaterialSpec::glow("pet_face_glow", 0.92, 1.0, false);
    let r = (eye_sep * 0.42).clamp(0.018, 0.045);

    let add_bar = |model: &mut AssetModel,
                   name: String,
                   bone: &str,
                   w: f32,
                   h: f32,
                   d: f32,
                   pos: [f32; 3],
                   rot: [f32; 3],
                   col: Vec3,
                   mat: MaterialSpec,
                   anims: &[&str]| {
        let (v, f) = make_box(w, h, d, [0.0; 3], h * 0.18);
        let v = xform_verts(v, pos, rot, [1.0; 3]);
        let mut part = make_mesh_part(name, bone, v, f, col, mat, 0.0, None, false);
        part.visible_anims = Some(anims.iter().map(|s| (*s).to_string()).collect());
        model.add_part(part);
    };

    // 1. `face_fierce` (roar/attack: fierce glowing slanted eyes + angry brows + open roar mouth)
    let fierce_anims = &["attack", "dash", "attack_combo_1", "attack_combo_2", "attack_combo_3", "attack_aoe", "attack_pierce", "counter_attack"];
    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let x = side * eye_sep;
        let (v, f) = make_sphere(r * 0.95, r * 0.62, r * 0.50, 6, 8, [x, eye_y, eye_z]);
        let mut p = make_mesh_part(format!("pet_fierce_eye_{tag}"), "face_fierce", v, f, c_glow, mat_glow.clone(), 0.0, None, false);
        p.visible_anims = Some(fierce_anims.iter().map(|s| (*s).to_string()).collect());
        model.add_part(p);
        add_bar(model, format!("pet_fierce_brow_{tag}"), "face_fierce", r * 2.3, r * 0.48, r * 0.42, [x, eye_y + r * 0.92, eye_z + 0.004], [0.0, 0.0, -side * 24.0], c_eye, mat_face.clone(), fierce_anims);
    }
    let (v, f) = make_sphere(r * 1.10, r * 0.78, r * 0.42, 6, 8, [0.0, eye_y - r * 1.45, eye_z]);
    let mut mp = make_mesh_part("pet_fierce_roar", "face_fierce", v, f, Vec3::new(0.58, 0.14, 0.18), mat_face.clone(), 0.0, None, false);
    mp.visible_anims = Some(fierce_anims.iter().map(|s| (*s).to_string()).collect());
    model.add_part(mp);

    // 2. `face_wince` (hit/sealed/weak: tight `> <` wincing eyes)
    let wince_anims = &["hit", "hit_light", "hit_heavy", "guard_hit", "sealed", "weak_idle"];
    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let x = side * eye_sep;
        add_bar(model, format!("pet_wince_top_{tag}"), "face_wince", r * 2.0, r * 0.40, r * 0.36, [x, eye_y + r * 0.36, eye_z], [0.0, 0.0, -side * 26.0], c_eye, mat_face.clone(), wince_anims);
        add_bar(model, format!("pet_wince_bot_{tag}"), "face_wince", r * 2.0, r * 0.40, r * 0.36, [x, eye_y - r * 0.36, eye_z], [0.0, 0.0, side * 26.0], c_eye, mat_face.clone(), wince_anims);
    }

    // 3. `face_ko` (defeated: closed `X` unconscious eyes)
    let ko_anims = &["dead"];
    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let x = side * eye_sep;
        add_bar(model, format!("pet_ko_a_{tag}"), "face_ko", r * 2.1, r * 0.36, r * 0.34, [x, eye_y, eye_z], [0.0, 0.0, 42.0], c_eye, mat_face.clone(), ko_anims);
        add_bar(model, format!("pet_ko_b_{tag}"), "face_ko", r * 2.1, r * 0.36, r * 0.34, [x, eye_y, eye_z], [0.0, 0.0, -42.0], c_eye, mat_face.clone(), ko_anims);
    }

    // 4. `face_happy` (victory: cheerful `^ ^` arched crescent eyes + rosy cheek glow)
    let happy_anims = &["victory"];
    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let x = side * eye_sep;
        add_bar(model, format!("pet_happy_l_{tag}"), "face_happy", r * 1.2, r * 0.38, r * 0.36, [x - r * 0.45, eye_y + r * 0.16, eye_z], [0.0, 0.0, 28.0], c_eye, mat_face.clone(), happy_anims);
        add_bar(model, format!("pet_happy_r_{tag}"), "face_happy", r * 1.2, r * 0.38, r * 0.36, [x + r * 0.45, eye_y + r * 0.16, eye_z], [0.0, 0.0, -28.0], c_eye, mat_face.clone(), happy_anims);
        let (v, f) = make_sphere(r * 0.85, r * 0.45, r * 0.32, 6, 8, [x + side * r * 0.65, eye_y - r * 0.85, eye_z - 0.004]);
        let mut bp = make_mesh_part(format!("pet_happy_blush_{tag}"), "face_happy", v, f, c_blush, mat_face.clone(), 0.0, None, false);
        bp.visible_anims = Some(happy_anims.iter().map(|s| (*s).to_string()).collect());
        model.add_part(bp);
    }

    // 5. `face_chant` (casting spirit skill: luminous mystic glowing eyes + forehead spirit sigil)
    let chant_anims = &["cast", "cast_seal", "cast_heal", "cast_buff", "cast_magic_aoe", "cast_artifact", "summon_pet", "use_item"];
    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let x = side * eye_sep;
        add_bar(model, format!("pet_chant_eye_{tag}"), "face_chant", r * 2.1, r * 0.38, r * 0.36, [x, eye_y, eye_z], [0.0, 0.0, side * 8.0], c_glow, mat_glow.clone(), chant_anims);
    }
    let (v, f) = make_sphere(r * 0.55, r * 0.72, r * 0.30, 6, 8, [0.0, eye_y + r * 1.15, eye_z + 0.005]);
    let mut sig = make_mesh_part("pet_chant_sigil", "face_chant", v, f, c_glow, mat_glow, 0.0, None, false);
    sig.visible_anims = Some(chant_anims.iter().map(|s| (*s).to_string()).collect());
    model.add_part(sig);
}
