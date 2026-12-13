//! Extended procedural 3D creature skeleton families for the 32-species Xianxia Pet Catalog.
//!
//! Adds 7 distinct articulated skeleton families on top of the original 5 (`paopao`, `linghu`,
//! `turtle`, `dragon_baby`, `golem`):
//! - `avian` (仙禽羽翼系)
//! - `beast_quad` (猛兽瑞兽系)
//! - `serpent` (灵蛇游龙系)
//! - `sword_spirit` (悬浮器灵/剑灵/八卦/丹炉系)
//! - `humanoid_spirit` (人形仙灵/剑童/鲛女/冥使系)
//! - `wisp_lotus` (莲灵花仙系)
//! - `monkey_warrior` (灵猿战将系)

use std::f32::consts::{PI, TAU};

use crate::core::data::Value;
use crate::core::ir::{make_mesh_part, AssetModel, MaterialSpec, ShaderType};
use crate::core::math3d::Vec3;
use crate::core::palette::{adjust_rgb, mix_rgb};
use crate::core::primitives::{
    make_almond_patch, make_capsule, make_crystal, make_extruded_polygon, make_lathe, make_sphere,
    make_torus, make_tube, xform_verts,
};

pub struct CreatureStylePalette {
    pub pri: Vec3,
    pub sec: Vec3,
    pub acc: Vec3,
    pub eye: Vec3,
    pub blush: Vec3,
    pub glow: Vec3,
    pub mat_body: MaterialSpec,
    pub mat_jade: MaterialSpec,
    pub mat_face: MaterialSpec,
    pub mat_gold: MaterialSpec,
    pub mat_glow: MaterialSpec,
}

/// Build geometry & bones for any of the 7 extended creature skeleton families.
/// Returns `true` if `archetype` matched one of the extended families.
pub fn build_extended_creature(
    archetype: &str,
    cfg: &Value,
    model: &mut AssetModel,
    s: &CreatureStylePalette,
) -> bool {
    match archetype {
        "avian" => build_avian(cfg, model, s),
        "beast_quad" => build_beast_quad(cfg, model, s),
        "serpent" => build_serpent(model, s),
        "sword_spirit" => build_sword_spirit(cfg, model, s),
        "humanoid_spirit" => build_humanoid_spirit(cfg, model, s),
        "wisp_lotus" => build_wisp_lotus(model, s),
        "monkey_warrior" => build_monkey_warrior(model, s),
        _ => return false,
    }
    true
}

fn add_cute_eyes(
    model: &mut AssetModel,
    bone: &str,
    rx: f32,
    ry: f32,
    rz: f32,
    center: [f32; 3],
    s: &CreatureStylePalette,
) {
    for (side, tag) in [(-1.0f32, "r"), (1.0f32, "l")] {
        let th = PI * 0.5 + side * 0.38;
        let (v, f) = make_almond_patch(rx + 0.008, ry + 0.008, rz + 0.008, th, 0.24, PI * 0.46, 0.24, 0.10, 0.0, center);
        model.add_part(make_mesh_part(format!("ext_eye_{tag}"), bone, v, f, s.eye, s.mat_face.clone(), 0.0, None, false));
        let (v, f) = make_almond_patch(rx + 0.013, ry + 0.013, rz + 0.013, th + 0.05, 0.085, PI * 0.41, 0.09, 0.0, 0.0, center);
        model.add_part(make_mesh_part(format!("ext_eye_hi_{tag}"), bone, v, f, Vec3::ONE, s.mat_face.clone(), 0.0, None, false));
        let (v, f) = make_almond_patch(rx + 0.007, ry + 0.007, rz + 0.007, th + side * 0.16, 0.16, PI * 0.58, 0.09, 0.0, 0.0, center);
        model.add_part(make_mesh_part(format!("ext_blush_{tag}"), bone, v, f, s.blush, s.mat_face.clone(), 0.0, None, false));
    }
}

fn build_avian(cfg: &Value, model: &mut AssetModel, s: &CreatureStylePalette) {
    model.add_bone("body", Some("root"), [0.0, 0.46, 0.0], [0.0; 3]);
    model.add_bone("head", Some("body"), [0.0, 0.18, 0.14], [0.0; 3]);
    model.add_bone("wing_l", Some("body"), [0.16, 0.04, -0.02], [0.0; 3]);
    model.add_bone("wing_r", Some("body"), [-0.16, 0.04, -0.02], [0.0; 3]);
    model.add_bone("crown", Some("head"), [0.0, 0.14, 0.0], [0.0; 3]);
    model.add_bone("tail", Some("body"), [0.0, -0.04, -0.22], [0.0; 3]);

    let (v, f) = make_sphere(0.18, 0.16, 0.24, 14, 20, [0.0; 3]);
    model.add_part(make_mesh_part("avian_torso", "body", v, f, s.pri, s.mat_body.clone(), 0.16, Some(s.sec), false));
    let (v, f) = make_sphere(0.14, 0.12, 0.14, 12, 16, [0.0, -0.03, 0.10]);
    model.add_part(make_mesh_part("avian_chest", "body", v, f, s.sec, s.mat_body.clone(), 0.0, None, false));

    let (v, f) = make_sphere(0.14, 0.13, 0.15, 12, 18, [0.0; 3]);
    model.add_part(make_mesh_part("avian_head", "head", v, f, s.pri, s.mat_body.clone(), 0.12, None, false));
    add_cute_eyes(model, "head", 0.14, 0.13, 0.15, [0.0; 3], s);

    // Golden beak + crest feathers
    let (v, f) = make_crystal(0.042, 0.11, 5, [0.0, -0.01, 0.17]);
    let v = xform_verts(v, [0.0; 3], [90.0, 0.0, 0.0], [1.0; 3]);
    model.add_part(make_mesh_part("avian_beak", "head", v, f, s.acc, s.mat_gold.clone(), 0.0, None, false));

    for i in 0..3 {
        let ang = (i as f32 - 1.0) * 18.0;
        let (v, f) = make_crystal(0.032, 0.16 + if i == 1 { 0.05 } else { 0.0 }, 5, [0.0, 0.06, -0.02]);
        let v = xform_verts(v, [0.0; 3], [-25.0, 0.0, ang], [1.0; 3]);
        model.add_part(make_mesh_part(format!("avian_crest_{i}"), "crown", v, f, s.glow, s.mat_glow.clone(), 0.0, None, true));
    }

    // Sweeping immortal wings
    let wing_span = cfg.get_f32("wing_scale", 1.0).clamp(0.8, 1.35);
    let wing_poly = [
        (0.0f32, 0.0f32),
        (0.18 * wing_span, 0.14),
        (0.36 * wing_span, 0.10),
        (0.42 * wing_span, -0.02),
        (0.26 * wing_span, -0.10),
        (0.08 * wing_span, -0.08),
    ];
    for (side, bname) in [(1.0f32, "wing_l"), (-1.0f32, "wing_r")] {
        let mut poly: Vec<(f32, f32)> = wing_poly.iter().map(|&(x, y)| (side * x, y)).collect();
        if side < 0.0 {
            poly.reverse();
        }
        let (v, f) = make_extruded_polygon(&poly, 0.030, 0.0);
        model.add_part(make_mesh_part(format!("{bname}_plume"), bname, v, f, s.pri, s.mat_jade.clone(), 0.14, Some(s.glow), false));
    }

    // Long flowing tail plumes
    let tail_count = cfg.get_i64("tail_count", 3).clamp(2, 5) as usize;
    for i in 0..tail_count {
        let off = (i as f32 - (tail_count as f32 - 1.0) * 0.5) * 0.08;
        let pts = vec![
            Vec3::new(off * 0.4, 0.0, 0.0),
            Vec3::new(off * 1.1, 0.06, -0.16),
            Vec3::new(off * 1.4, -0.04, -0.34),
        ];
        let (v, f) = make_tube(&pts, &[0.038, 0.028, 0.012], 8, 4, 1.0, true);
        model.add_part(make_mesh_part(format!("avian_tail_{i}"), "tail", v, f, mix_rgb(s.sec, s.glow, 0.45), s.mat_glow.clone(), 0.0, None, true));
    }
}

fn build_beast_quad(cfg: &Value, model: &mut AssetModel, s: &CreatureStylePalette) {
    model.add_bone("body", Some("root"), [0.0, 0.34, 0.0], [0.0; 3]);
    model.add_bone("head", Some("body"), [0.0, 0.16, 0.24], [0.0; 3]);
    model.add_bone("ear_l", Some("head"), [0.12, 0.16, -0.02], [0.0; 3]);
    model.add_bone("ear_r", Some("head"), [-0.12, 0.16, -0.02], [0.0; 3]);
    model.add_bone("tail", Some("body"), [0.0, 0.06, -0.26], [0.0; 3]);
    model.add_bone("leg_fl", Some("body"), [0.13, -0.12, 0.16], [0.0; 3]);
    model.add_bone("leg_fr", Some("body"), [-0.13, -0.12, 0.16], [0.0; 3]);
    model.add_bone("leg_bl", Some("body"), [0.13, -0.12, -0.15], [0.0; 3]);
    model.add_bone("leg_br", Some("body"), [-0.13, -0.12, -0.15], [0.0; 3]);

    let bulk = cfg.get_f32("bulk", 1.0).clamp(0.85, 1.25);
    let (v, f) = make_sphere(0.22 * bulk, 0.19 * bulk, 0.29, 14, 20, [0.0; 3]);
    model.add_part(make_mesh_part("beast_torso", "body", v, f, s.pri, s.mat_body.clone(), 0.16, None, false));
    // Mane / collar ruff
    let (v, f) = make_torus(0.18 * bulk, 0.055, 16, 10, [0.0, 0.07, 0.18], false);
    model.add_part(make_mesh_part("beast_mane", "body", v, f, s.sec, s.mat_body.clone(), 0.12, Some(s.acc), false));

    let (v, f) = make_sphere(0.18, 0.16, 0.18, 12, 18, [0.0; 3]);
    model.add_part(make_mesh_part("beast_head", "head", v, f, s.pri, s.mat_body.clone(), 0.10, None, false));
    add_cute_eyes(model, "head", 0.18, 0.16, 0.18, [0.0; 3], s);

    // Horns / ears + spirit crown
    let horn_style = cfg.get_str("horn_style", "ears");
    for (side, bname) in [(1.0f32, "ear_l"), (-1.0f32, "ear_r")] {
        let (v, f) = make_crystal(0.048, if horn_style == "antler" { 0.22 } else { 0.14 }, 6, [0.0, 0.06, 0.0]);
        let v = xform_verts(v, [0.0; 3], [-12.0, 0.0, -side * 18.0], [1.0; 3]);
        let mat = if horn_style == "antler" || horn_style == "qilin" { s.mat_gold.clone() } else { s.mat_body.clone() };
        let col = if horn_style == "antler" || horn_style == "qilin" { s.acc } else { s.sec };
        model.add_part(make_mesh_part(format!("beast_{bname}"), bname, v, f, col, mat, 0.0, None, false));
    }

    for bname in ["leg_fl", "leg_fr", "leg_bl", "leg_br"] {
        let (v, f) = make_capsule(0.062 * bulk, 0.18, 10, -0.17, None);
        model.add_part(make_mesh_part(format!("beast_{bname}"), bname, v, f, adjust_rgb(s.pri, 0.88), s.mat_body.clone(), 0.0, None, false));
        let (v, f) = make_sphere(0.066 * bulk, 0.040, 0.075 * bulk, 8, 10, [0.0, -0.18, 0.02]);
        model.add_part(make_mesh_part(format!("beast_paw_{bname}"), bname, v, f, s.acc, s.mat_gold.clone(), 0.0, None, false));
    }

    let pts = vec![Vec3::ZERO, Vec3::new(0.0, 0.10, -0.16), Vec3::new(0.0, 0.24, -0.22)];
    let (v, f) = make_tube(&pts, &[0.055, 0.048, 0.026], 10, 4, 1.0, true);
    model.add_part(make_mesh_part("beast_tail", "tail", v, f, s.glow, s.mat_glow.clone(), 0.0, None, true));
}

fn build_serpent(model: &mut AssetModel, s: &CreatureStylePalette) {
    model.add_bone("body", Some("root"), [0.0, 0.34, 0.0], [0.0; 3]);
    model.add_bone("head", Some("body"), [0.0, 0.22, 0.18], [0.0; 3]);
    model.add_bone("tail", Some("body"), [0.0, -0.12, -0.18], [0.0; 3]);

    let coil_pts: Vec<Vec3> = (0..10)
        .map(|i| {
            let t = i as f32 / 9.0;
            let a = t * TAU * 1.15;
            Vec3::new(a.sin() * (0.24 - 0.10 * t), -0.18 + t * 0.42, a.cos() * (0.22 - 0.08 * t))
        })
        .collect();
    let radii: Vec<f32> = (0..10).map(|i| 0.085 - (i as f32) * 0.004).collect();
    let (v, f) = make_tube(&coil_pts, &radii, 12, 3, 1.0, true);
    model.add_part(make_mesh_part("serpent_coil", "body", v, f, s.pri, s.mat_jade.clone(), 0.20, Some(s.glow), false));

    let (v, f) = make_sphere(0.15, 0.12, 0.19, 12, 18, [0.0; 3]);
    model.add_part(make_mesh_part("serpent_head", "head", v, f, s.pri, s.mat_jade.clone(), 0.15, None, false));
    add_cute_eyes(model, "head", 0.15, 0.12, 0.19, [0.0; 3], s);

    let (v, f) = make_crystal(0.045, 0.15, 6, [0.0, 0.14, 0.02]);
    model.add_part(make_mesh_part("serpent_crest", "head", v, f, s.glow, s.mat_glow.clone(), 0.0, None, true));

    let (v, f) = make_torus(0.24, 0.020, 20, 8, [0.0, 0.0, 0.0], false);
    model.add_part(make_mesh_part("serpent_ring", "tail", v, f, s.acc, s.mat_gold.clone(), 0.0, None, false));
}

fn build_sword_spirit(cfg: &Value, model: &mut AssetModel, s: &CreatureStylePalette) {
    model.add_bone("body", Some("root"), [0.0, 0.50, 0.0], [0.0; 3]);
    model.add_bone("head", Some("body"), [0.0, 0.22, 0.0], [0.0; 3]);
    model.add_bone("wing_l", Some("body"), [0.28, 0.04, 0.0], [0.0; 3]);
    model.add_bone("wing_r", Some("body"), [-0.28, 0.04, 0.0], [0.0; 3]);
    model.add_bone("tail", Some("body"), [0.0, -0.22, 0.0], [0.0; 3]);

    let form = cfg.get_str("spirit_form", "blade");
    if form == "cauldron" {
        let profile = [(0.02, -0.18), (0.16, -0.15), (0.24, -0.02), (0.20, 0.14), (0.23, 0.18), (0.12, 0.19)];
        let (v, f) = make_lathe(&profile, 20, 1.0, true, true, [0.0; 3], (0.0, TAU));
        model.add_part(make_mesh_part("spirit_vessel", "body", v, f, s.pri, s.mat_gold.clone(), 0.18, Some(s.acc), false));
    } else {
        let (v, f) = make_crystal(0.14, 0.56, 6, [0.0, 0.04, 0.0]);
        model.add_part(make_mesh_part("spirit_core_blade", "body", v, f, s.pri, s.mat_jade.clone(), 0.20, Some(s.glow), true));
    }

    let (v, f) = make_torus(0.28, 0.024, 24, 8, [0.0, 0.04, -0.08], true);
    model.add_part(make_mesh_part("spirit_halo", "body", v, f, s.acc, s.mat_gold.clone(), 0.0, None, false));

    let (v, f) = make_sphere(0.11, 0.11, 0.11, 12, 16, [0.0; 3]);
    model.add_part(make_mesh_part("spirit_orb", "head", v, f, s.glow, s.mat_glow.clone(), 0.0, None, true));

    for (side, bname) in [(1.0f32, "wing_l"), (-1.0f32, "wing_r")] {
        let (v, f) = make_crystal(0.048, 0.34, 4, [0.0, 0.0, 0.0]);
        let v = xform_verts(v, [0.0; 3], [0.0, 0.0, -side * 16.0], [1.0; 3]);
        model.add_part(make_mesh_part(format!("spirit_sub_{bname}"), bname, v, f, s.sec, s.mat_jade.clone(), 0.12, Some(s.glow), true));
    }
    let (v, f) = make_torus(0.16, 0.018, 18, 6, [0.0, 0.0, 0.0], false);
    model.add_part(make_mesh_part("spirit_base_ring", "tail", v, f, s.glow, s.mat_glow.clone(), 0.0, None, true));
}

fn build_humanoid_spirit(cfg: &Value, model: &mut AssetModel, s: &CreatureStylePalette) {
    model.add_bone("body", Some("root"), [0.0, 0.44, 0.0], [0.0; 3]);
    model.add_bone("head", Some("body"), [0.0, 0.24, 0.0], [0.0; 3]);
    model.add_bone("wing_l", Some("body"), [0.20, 0.08, 0.02], [0.0; 3]);
    model.add_bone("wing_r", Some("body"), [-0.20, 0.08, 0.02], [0.0; 3]);
    model.add_bone("tail", Some("body"), [0.0, -0.26, 0.0], [0.0; 3]);

    // Flowing robe silhouette via lathe
    let robe = [(0.22, -0.26), (0.16, -0.04), (0.15, 0.14), (0.09, 0.18)];
    let (v, f) = make_lathe(&robe, 20, 0.92, true, true, [0.0; 3], (0.0, TAU));
    model.add_part(make_mesh_part("hspirit_robe", "body", v, f, s.pri, s.mat_body.clone(), 0.15, Some(s.sec), false));
    let (v, f) = make_torus(0.15, 0.028, 18, 8, [0.0, 0.02, 0.0], false);
    model.add_part(make_mesh_part("hspirit_sash", "body", v, f, s.acc, s.mat_gold.clone(), 0.0, None, false));

    let (v, f) = make_sphere(0.15, 0.15, 0.14, 14, 20, [0.0; 3]);
    model.add_part(make_mesh_part("hspirit_head", "head", v, f, mix_rgb(s.sec, Vec3::new(1.0, 0.90, 0.84), 0.65), s.mat_face.clone(), 0.0, None, false));
    add_cute_eyes(model, "head", 0.15, 0.15, 0.14, [0.0; 3], s);

    // Hair crown / hat ornament
    let (v, f) = make_sphere(0.165, 0.13, 0.16, 12, 16, [0.0, 0.06, -0.02]);
    model.add_part(make_mesh_part("hspirit_hair", "head", v, f, adjust_rgb(s.pri, 0.55), s.mat_body.clone(), 0.10, None, false));
    let (v, f) = make_torus(0.10, 0.022, 16, 6, [0.0, 0.17, 0.0], false);
    model.add_part(make_mesh_part("hspirit_crown", "head", v, f, s.acc, s.mat_gold.clone(), 0.0, None, false));

    let prop_len = if cfg.get_str("prop", "blade") == "staff" { 0.42 } else { 0.30 };
    for (side, bname) in [(1.0f32, "wing_l"), (-1.0f32, "wing_r")] {
        let (v, f) = make_capsule(0.055, 0.18, 10, -0.15, None);
        let v = xform_verts(v, [side * 0.04, 0.0, 0.04], [0.0; 3], [1.0; 3]);
        model.add_part(make_mesh_part(format!("hspirit_sleeve_{bname}"), bname, v, f, s.sec, s.mat_body.clone(), 0.0, None, false));
        if side > 0.0 {
            let (v, f) = make_crystal(0.036, prop_len, 4, [0.08, -0.02, 0.14]);
            model.add_part(make_mesh_part("hspirit_weapon", bname, v, f, s.glow, s.mat_glow.clone(), 0.0, None, true));
        }
    }
    let (v, f) = make_torus(0.24, 0.022, 22, 8, [0.0, 0.0, 0.0], false);
    model.add_part(make_mesh_part("hspirit_cloud_ring", "tail", v, f, s.glow, s.mat_glow.clone(), 0.0, None, true));
}

fn build_wisp_lotus(model: &mut AssetModel, s: &CreatureStylePalette) {
    model.add_bone("body", Some("root"), [0.0, 0.42, 0.0], [0.0; 3]);
    model.add_bone("wing_l", Some("body"), [0.24, 0.06, 0.0], [0.0; 3]);
    model.add_bone("wing_r", Some("body"), [-0.24, 0.06, 0.0], [0.0; 3]);
    model.add_bone("crown", Some("body"), [0.0, 0.24, 0.0], [0.0; 3]);

    let (v, f) = make_sphere(0.18, 0.20, 0.18, 14, 20, [0.0, 0.04, 0.0]);
    model.add_part(make_mesh_part("lotus_core", "body", v, f, s.sec, s.mat_jade.clone(), 0.14, Some(s.glow), false));
    add_cute_eyes(model, "body", 0.18, 0.20, 0.18, [0.0, 0.04, 0.0], s);

    // 6-petal lotus throne
    for i in 0..6 {
        let ang = (i as f32) * (360.0 / 6.0);
        let (v, f) = make_sphere(0.09, 0.15, 0.05, 8, 12, [0.0, -0.08, 0.20]);
        let v = xform_verts(v, [0.0; 3], [28.0, ang, 0.0], [1.0; 3]);
        model.add_part(make_mesh_part(format!("lotus_petal_{i}"), "body", v, f, s.pri, s.mat_jade.clone(), 0.16, Some(s.sec), false));
    }
    for (side, bname) in [(1.0f32, "wing_l"), (-1.0f32, "wing_r")] {
        let (v, f) = make_crystal(0.055, 0.22, 5, [side * 0.04, 0.0, 0.0]);
        let v = xform_verts(v, [0.0; 3], [0.0, 0.0, -side * 55.0], [1.0; 3]);
        model.add_part(make_mesh_part(format!("lotus_leaf_{bname}"), bname, v, f, s.glow, s.mat_glow.clone(), 0.0, None, true));
    }
    let (v, f) = make_crystal(0.05, 0.12, 6, [0.0, 0.04, 0.0]);
    model.add_part(make_mesh_part("lotus_dew", "crown", v, f, s.acc, s.mat_gold.clone(), 0.0, None, true));
}

fn build_monkey_warrior(model: &mut AssetModel, s: &CreatureStylePalette) {
    let mat_armor = MaterialSpec { name: "ape_armor".into(), shader: ShaderType::Metal, roughness: 0.28, ..Default::default() };
    model.add_bone("body", Some("root"), [0.0, 0.42, 0.0], [0.0; 3]);
    model.add_bone("head", Some("body"), [0.0, 0.24, 0.04], [0.0; 3]);
    model.add_bone("wing_l", Some("body"), [0.24, 0.10, 0.0], [0.0; 3]);
    model.add_bone("wing_r", Some("body"), [-0.24, 0.10, 0.0], [0.0; 3]);
    model.add_bone("tail", Some("body"), [0.0, -0.10, -0.20], [0.0; 3]);

    let (v, f) = make_sphere(0.22, 0.24, 0.19, 14, 20, [0.0; 3]);
    model.add_part(make_mesh_part("ape_torso", "body", v, f, s.pri, mat_armor.clone(), 0.16, None, false));
    let (v, f) = make_sphere(0.16, 0.15, 0.15, 12, 18, [0.0; 3]);
    model.add_part(make_mesh_part("ape_head", "head", v, f, s.sec, s.mat_body.clone(), 0.08, None, false));
    add_cute_eyes(model, "head", 0.16, 0.15, 0.15, [0.0; 3], s);
    let (v, f) = make_torus(0.13, 0.022, 18, 8, [0.0, 0.11, 0.0], false);
    model.add_part(make_mesh_part("ape_circlet", "head", v, f, s.acc, s.mat_gold.clone(), 0.0, None, false));

    for (side, bname) in [(1.0f32, "wing_l"), (-1.0f32, "wing_r")] {
        let (v, f) = make_sphere(0.10, 0.08, 0.10, 10, 12, [0.0, 0.05, 0.0]);
        model.add_part(make_mesh_part(format!("ape_pauldron_{bname}"), bname, v, f, s.acc, s.mat_gold.clone(), 0.0, None, false));
        let (v, f) = make_capsule(0.068, 0.26, 10, -0.25, None);
        let v = xform_verts(v, [side * 0.04, 0.0, 0.04], [0.0; 3], [1.0; 3]);
        model.add_part(make_mesh_part(format!("ape_arm_{bname}"), bname, v, f, s.pri, s.mat_body.clone(), 0.0, None, false));
        if side > 0.0 {
            let (v, f) = make_capsule(0.032, 0.56, 10, -0.34, None);
            let v = xform_verts(v, [0.08, 0.0, 0.12], [0.0; 3], [1.0; 3]);
            model.add_part(make_mesh_part("ape_staff", bname, v, f, s.glow, s.mat_gold.clone(), 0.0, None, true));
        }
    }
    let pts = vec![Vec3::ZERO, Vec3::new(0.0, 0.12, -0.18), Vec3::new(0.06, 0.24, -0.12)];
    let (v, f) = make_tube(&pts, &[0.035, 0.028, 0.018], 8, 4, 1.0, true);
    model.add_part(make_mesh_part("ape_tail", "tail", v, f, s.sec, s.mat_body.clone(), 0.0, None, false));
}
