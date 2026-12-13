//! Modern Xianxia Mount Builder (`category: mount`).
//!
//! Supports 4 iconic declarative archetypes with articulated `saddle` attachment bone
//! and 3 smooth looping clips (`idle`, `walk`, `sprint`):
//! - `flying_sword` (青冥御剑)
//! - `spirit_gourd` (太虚紫金仙葫芦)
//! - `cloud_crane` (祥云白羽灵鹤)
//! - `jade_qilin` (墨玉踏云瑞麟)

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use crate::core::data::Value;
use crate::core::ir::{make_mesh_part, AnimationClip, AssetModel, BonePose, MaterialSpec};
use crate::core::math3d::Vec3;
use crate::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};
use crate::core::primitives::{
    make_box, make_capsule, make_crystal, make_diamond_blade, make_extruded_polygon, make_lathe,
    make_ribbon, make_sphere, make_torus, make_tube, xform_verts,
};

use crate::builders::append_extra_parts;

pub const STANDARD_MOUNT_ANIMS: [&str; 3] = ["idle", "walk", "sprint"];

fn tau_frac(i: usize, n: usize) -> f32 {
    TAU * (i as f32 / n.max(1) as f32)
}

fn p_rot(m: &mut BTreeMap<String, BonePose>, k: &str, rx: f32, ry: f32, rz: f32) {
    m.insert(k.into(), BonePose::rot(rx, ry, rz));
}

fn p_trs(m: &mut BTreeMap<String, BonePose>, k: &str, pos: [f32; 3], rot: [f32; 3], scale: [f32; 3]) {
    m.insert(k.into(), BonePose { pos, rot, scale });
}

fn make_cloud_puff(cx: f32, cy: f32, cz: f32, s: f32) -> (Vec<Vec3>, Vec<[u32; 3]>) {
    make_sphere(0.16 * s, 0.085 * s, 0.14 * s, 8, 12, [cx, cy, cz])
}

fn build_flying_sword(model: &mut AssetModel, c_pri: Vec3, c_sec: Vec3, c_acc: Vec3, c_glow: Vec3) {
    let (mat_metal, mat_gold, mat_silk) = (MaterialSpec::metal("sword_body"), MaterialSpec::gold("sword_gold"), MaterialSpec::silk("sword_silk"));
    let mat_glow = MaterialSpec::glow("sword_aura", 0.92, 0.90, true);
    let mat_jade = MaterialSpec::jade("sword_jade", 0.30);

    model.add_bone("mount_body", Some("root"), [0.0, 0.30, 0.0], [0.0; 3]);
    model.add_bone("saddle", Some("mount_body"), [0.0, 0.08, 0.02], [0.0; 3]);
    model.add_bone("tail", Some("mount_body"), [0.0, 0.0, -0.78], [0.0; 3]);
    model.add_bone("aura", Some("mount_body"), [0.0, -0.08, 0.0], [0.0; 3]);

    // Grand broad horizontal flying blade pointing along +Z
    let (v, f) = make_diamond_blade(1.18, 0.23, 0.17, 0.048, -0.40);
    let v = xform_verts(v, [0.0; 3], [90.0, 0.0, 0.0], [1.0; 3]);
    model.add_part(make_mesh_part("sword_blade", "mount_body", v, f, mix_rgb(c_pri, c_sec, 0.35), mat_metal, 0.0, Some(Vec3::ONE), true));

    let (v, f) = make_diamond_blade(0.92, 0.085, 0.048, 0.056, -0.30);
    let v = xform_verts(v, [0.0; 3], [90.0, 0.0, 0.0], [1.0; 3]);
    model.add_part(make_mesh_part("sword_spine_rune", "mount_body", v, f, c_glow, mat_jade, 0.0, None, true));

    // Ornate winged golden crossguard + hilt & pommel at -Z rear
    let guard_poly = [(-0.28, 0.02), (-0.11, -0.05), (0.11, -0.05), (0.28, 0.02), (0.16, 0.11), (0.0, 0.14), (-0.16, 0.11)];
    let (v, f) = make_extruded_polygon(&guard_poly, 0.068, 0.0);
    let v = xform_verts(v, [0.0, 0.0, -0.44], [90.0, 0.0, 0.0], [1.0; 3]);
    model.add_part(make_mesh_part("sword_guard", "mount_body", v, f, c_acc, mat_gold.clone(), 0.0, None, true));

    let (v, f) = make_lathe(&[(0.045, 0.0), (0.054, 0.16), (0.048, 0.30)], 12, 1.0, true, true, [0.0; 3], (0.0, TAU));
    let v = xform_verts(v, [0.0, 0.0, -0.46], [-90.0, 0.0, 0.0], [1.0; 3]);
    model.add_part(make_mesh_part("sword_hilt", "mount_body", v, f, adjust_rgb(c_pri, 0.45), MaterialSpec::cloth("sword_hilt"), 0.0, None, false));

    let (v, f) = make_sphere(0.068, 0.068, 0.072, 10, 12, [0.0, 0.0, -0.78]);
    model.add_part(make_mesh_part("sword_pommel", "mount_body", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
    let (v, f) = make_sphere(0.052, 0.052, 0.052, 8, 12, [0.0, 0.02, -0.42]);
    model.add_part(make_mesh_part("sword_core_gem", "mount_body", v, f, c_glow, mat_glow.clone(), 0.0, None, false));

    // Flowing sword tassel & spirit ribbons trailing behind
    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let (v, f) = make_ribbon(
            &[Vec3::new(side * 0.02, 0.0, 0.0), Vec3::new(side * 0.12, -0.02, -0.22), Vec3::new(side * 0.06, 0.03, -0.48)],
            &[0.030, 0.042, 0.012], 0.008, 4,
        );
        model.add_part(make_mesh_part(format!("sword_tassel_{tag}"), "tail", v, f, c_sec, mat_silk.clone(), 0.0, Some(c_glow), false));
    }

    // Hovering cloud-energy halo & twin side wisp trails
    let (v, f) = make_torus(0.36, 0.020, 24, 8, [0.0, 0.0, 0.02], false);
    model.add_part(make_mesh_part("sword_aura_ring", "aura", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let (v, f) = make_cloud_puff(side * 0.24, -0.03, -0.08, 0.92);
        model.add_part(make_mesh_part(format!("sword_cloud_{tag}"), "aura", v, f, mix_rgb(c_sec, c_glow, 0.35), mat_glow.clone(), 0.0, None, false));
    }
}

fn build_spirit_gourd(model: &mut AssetModel, c_pri: Vec3, c_sec: Vec3, c_acc: Vec3, c_glow: Vec3) {
    let (mat_jade, mat_gold, mat_silk) = (MaterialSpec::jade("gourd_body", 0.14), MaterialSpec::gold("gourd_gold"), MaterialSpec::silk("gourd_silk"));
    let mat_glow = MaterialSpec::glow("gourd_aura", 0.88, 0.88, true);

    model.add_bone("mount_body", Some("root"), [0.0, 0.42, 0.0], [0.0; 3]);
    model.add_bone("saddle", Some("mount_body"), [0.0, 0.24, -0.08], [0.0; 3]);
    model.add_bone("tail", Some("mount_body"), [0.0, 0.0, -0.56], [0.0; 3]);
    model.add_bone("aura", Some("mount_body"), [0.0, -0.22, 0.0], [0.0; 3]);

    // Sculpted double-bulb celestial gourd lying horizontally along +Z
    let prof = [
        (0.015, -0.58), (0.24, -0.52), (0.34, -0.34), (0.31, -0.14),
        (0.145, 0.04), (0.235, 0.22), (0.245, 0.38), (0.14, 0.50), (0.068, 0.56),
    ];
    let (v, f) = make_lathe(&prof, 22, 1.0, true, true, [0.0; 3], (0.0, TAU));
    let v = xform_verts(v, [0.0; 3], [90.0, 0.0, 0.0], [1.0; 3]);
    model.add_part(make_mesh_part("gourd_vessel", "mount_body", v, f, c_pri, mat_jade, 0.14, Some(mix_rgb(c_pri, c_acc, 0.35)), false));

    // Ornate golden neck collar, ruby stopper & waist silk tie
    let (v, f) = make_torus(0.155, 0.026, 20, 8, [0.0, 0.0, 0.04], true);
    model.add_part(make_mesh_part("gourd_waist_band", "mount_body", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
    let (v, f) = make_sphere(0.088, 0.088, 0.11, 10, 14, [0.0, 0.0, 0.61]);
    model.add_part(make_mesh_part("gourd_stopper", "mount_body", v, f, c_sec, mat_gold.clone(), 0.0, None, false));
    let (v, f) = make_box(0.24, 0.055, 0.28, [0.0, 0.29, -0.20], 0.022);
    model.add_part(make_mesh_part("gourd_cushion", "mount_body", v, f, c_sec, mat_silk.clone(), 0.0, None, false));

    // Flowing waist ribbons trailing from gourd
    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let (v, f) = make_ribbon(
            &[Vec3::new(side * 0.12, 0.04, 0.40), Vec3::new(side * 0.30, 0.08, 0.08), Vec3::new(side * 0.22, -0.02, -0.28)],
            &[0.034, 0.048, 0.014], 0.008, 5,
        );
        model.add_part(make_mesh_part(format!("gourd_ribbon_{tag}"), "tail", v, f, c_sec, mat_silk.clone(), 0.0, Some(c_glow), false));
    }

    // Auspicious cloud cushion & luminous hover halo beneath gourd
    let (v, f) = make_torus(0.38, 0.018, 24, 8, [0.0, 0.0, 0.0], false);
    model.add_part(make_mesh_part("gourd_aura_ring", "aura", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
    for (idx, &(cx, cy, cz, sc)) in [(-0.28, 0.04, -0.10, 1.1), (0.28, 0.04, -0.10, 1.1), (0.0, 0.02, -0.34, 1.25), (0.0, 0.02, 0.28, 0.95)].iter().enumerate() {
        let (v, f) = make_cloud_puff(cx, cy, cz, sc);
        model.add_part(make_mesh_part(format!("gourd_cloud_{idx}"), "aura", v, f, mix_rgb(Vec3::ONE, c_glow, 0.28), mat_glow.clone(), 0.0, None, false));
    }
}

fn build_cloud_crane(model: &mut AssetModel, c_pri: Vec3, c_sec: Vec3, c_acc: Vec3, c_glow: Vec3) {
    let (mat_body, mat_gold, mat_face) = (MaterialSpec::silk("crane_feather"), MaterialSpec::gold("crane_gold"), MaterialSpec::face_unlit("crane_eye"));
    let mat_glow = MaterialSpec::glow("crane_cloud", 0.84, 0.88, true);

    model.add_bone("mount_body", Some("root"), [0.0, 0.56, 0.0], [0.0; 3]);
    model.add_bone("saddle", Some("mount_body"), [0.0, 0.14, -0.02], [0.0; 3]);
    model.add_bone("head", Some("mount_body"), [0.0, 0.14, 0.26], [0.0; 3]);
    model.add_bone("wing_l", Some("mount_body"), [0.16, 0.06, 0.04], [0.0; 3]);
    model.add_bone("wing_r", Some("mount_body"), [-0.16, 0.06, 0.04], [0.0; 3]);
    model.add_bone("tail", Some("mount_body"), [0.0, 0.02, -0.34], [0.0; 3]);
    model.add_bone("aura", Some("mount_body"), [0.0, -0.28, 0.0], [0.0; 3]);

    // Slender crane body + golden lotus saddle
    let (v, f) = make_sphere(0.20, 0.16, 0.36, 14, 20, [0.0; 3]);
    model.add_part(make_mesh_part("crane_torso", "mount_body", v, f, c_pri, mat_body.clone(), 0.12, None, false));
    let (v, f) = make_torus(0.14, 0.026, 18, 8, [0.0, 0.13, -0.02], false);
    model.add_part(make_mesh_part("crane_saddle_ring", "mount_body", v, f, c_acc, mat_gold.clone(), 0.0, None, false));

    // Graceful S-curved neck, crested head, crimson crown & golden beak
    let (v, f) = make_tube(
        &[Vec3::new(0.0, -0.04, -0.02), Vec3::new(0.0, 0.16, 0.10), Vec3::new(0.0, 0.34, 0.06), Vec3::new(0.0, 0.42, 0.14)],
        &[0.072, 0.056, 0.048, 0.052], 10, 4, 1.0, true,
    );
    model.add_part(make_mesh_part("crane_neck", "head", v, f, c_pri, mat_body.clone(), 0.0, None, false));
    let (v, f) = make_sphere(0.088, 0.078, 0.105, 10, 14, [0.0, 0.44, 0.16]);
    model.add_part(make_mesh_part("crane_head", "head", v, f, c_pri, mat_body.clone(), 0.0, None, false));
    let (v, f) = make_sphere(0.048, 0.032, 0.058, 8, 10, [0.0, 0.505, 0.15]);
    model.add_part(make_mesh_part("crane_crown", "head", v, f, hex_to_rgb("#E14B5A"), mat_face.clone(), 0.0, None, false));
    let (v, f) = make_crystal(0.032, 0.18, 4, [0.0; 3]);
    let v = xform_verts(v, [0.0, 0.42, 0.30], [90.0, 0.0, 0.0], [1.0; 3]);
    model.add_part(make_mesh_part("crane_beak", "head", v, f, c_acc, mat_gold.clone(), 0.0, None, true));

    // Sweeping wide celestial wings
    let wing_poly = [(0.0, 0.04), (0.34, 0.12), (0.72, 0.02), (0.64, -0.14), (0.32, -0.16), (0.04, -0.08)];
    for &(side, bname) in &[(1.0f32, "wing_l"), (-1.0f32, "wing_r")] {
        let mut poly: Vec<(f32, f32)> = wing_poly.iter().map(|&(x, y)| (side * x, y)).collect();
        if side < 0.0 { poly.reverse(); }
        let (v, f) = make_extruded_polygon(&poly, 0.036, 0.0);
        let v = xform_verts(v, [0.0; 3], [82.0, 0.0, 0.0], [1.0; 3]);
        model.add_part(make_mesh_part(format!("{bname}_plume"), bname, v, f, c_pri, mat_body.clone(), 0.0, Some(c_sec), false));
        let (v, f) = make_ribbon(
            &[Vec3::new(side * 0.20, 0.02, -0.06), Vec3::new(side * 0.52, 0.04, -0.16), Vec3::new(side * 0.74, 0.02, -0.24)],
            &[0.035, 0.048, 0.018], 0.008, 3,
        );
        model.add_part(make_mesh_part(format!("{bname}_tip"), bname, v, f, c_sec, mat_glow.clone(), 0.0, Some(c_glow), false));
    }

    // Fanned luminous tail feathers + auspicious cloud aura below
    for (idx, deg) in [-24.0f32, 0.0, 24.0].iter().enumerate() {
        let a = deg.to_radians();
        let (v, f) = make_ribbon(
            &[Vec3::ZERO, Vec3::new(0.18 * a.sin(), 0.03, -0.20 * a.cos()), Vec3::new(0.42 * a.sin(), 0.06, -0.44 * a.cos())],
            &[0.042, 0.055, 0.016], 0.008, 3,
        );
        model.add_part(make_mesh_part(format!("crane_tail_{idx}"), "tail", v, f, c_sec, mat_body.clone(), 0.0, Some(c_glow), false));
    }
    for (idx, &(cx, cz, sc)) in [(-0.22, 0.0, 1.05), (0.22, 0.0, 1.05), (0.0, -0.18, 1.15)].iter().enumerate() {
        let (v, f) = make_cloud_puff(cx, 0.0, cz, sc);
        model.add_part(make_mesh_part(format!("crane_cloud_{idx}"), "aura", v, f, mix_rgb(c_pri, c_glow, 0.42), mat_glow.clone(), 0.0, None, false));
    }
}

fn build_jade_qilin(model: &mut AssetModel, c_pri: Vec3, c_sec: Vec3, c_acc: Vec3, c_glow: Vec3) {
    let (mat_jade, mat_gold, mat_silk) = (MaterialSpec::jade("qilin_scale", 0.14), MaterialSpec::gold("qilin_gold"), MaterialSpec::silk("qilin_saddle"));
    let mat_glow = MaterialSpec::glow("qilin_flame", 0.90, 0.92, true);

    model.add_bone("mount_body", Some("root"), [0.0, 0.46, 0.0], [0.0; 3]);
    model.add_bone("saddle", Some("mount_body"), [0.0, 0.18, -0.02], [0.0; 3]);
    model.add_bone("head", Some("mount_body"), [0.0, 0.18, 0.34], [0.0; 3]);
    model.add_bone("tail", Some("mount_body"), [0.0, 0.06, -0.38], [0.0; 3]);
    model.add_bone("leg_fl", Some("mount_body"), [0.16, -0.10, 0.24], [0.0; 3]);
    model.add_bone("leg_fr", Some("mount_body"), [-0.16, -0.10, 0.24], [0.0; 3]);
    model.add_bone("leg_bl", Some("mount_body"), [0.16, -0.10, -0.24], [0.0; 3]);
    model.add_bone("leg_br", Some("mount_body"), [-0.16, -0.10, -0.24], [0.0; 3]);

    // Muscular obsidian-jade Qilin body + brocade gold saddle
    let (v, f) = make_sphere(0.24, 0.20, 0.40, 14, 20, [0.0; 3]);
    model.add_part(make_mesh_part("qilin_torso", "mount_body", v, f, c_pri, mat_jade.clone(), 0.16, Some(mix_rgb(c_pri, c_glow, 0.25)), false));
    let (v, f) = make_sphere(0.21, 0.19, 0.19, 10, 14, [0.0, 0.06, 0.26]);
    model.add_part(make_mesh_part("qilin_mane_chest", "mount_body", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
    let (v, f) = make_box(0.32, 0.075, 0.30, [0.0, 0.17, -0.02], 0.024);
    model.add_part(make_mesh_part("qilin_saddle_cloth", "mount_body", v, f, c_sec, mat_silk, 0.0, None, false));
    let (v, f) = make_torus(0.15, 0.020, 16, 6, [0.0, 0.20, -0.02], false);
    model.add_part(make_mesh_part("qilin_saddle_trim", "mount_body", v, f, c_acc, mat_gold.clone(), 0.0, None, false));

    // Majestic horned Qilin head
    let (v, f) = make_sphere(0.165, 0.155, 0.19, 12, 16, [0.0, 0.10, 0.06]);
    model.add_part(make_mesh_part("qilin_head", "head", v, f, c_pri, mat_jade.clone(), 0.0, None, false));
    let (v, f) = make_box(0.13, 0.095, 0.13, [0.0, 0.05, 0.22], 0.028);
    model.add_part(make_mesh_part("qilin_snout", "head", v, f, adjust_rgb(c_pri, 1.15), mat_jade.clone(), 0.0, None, false));
    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
        let (v, f) = make_sphere(0.026, 0.020, 0.020, 6, 8, [side * 0.095, 0.12, 0.20]);
        model.add_part(make_mesh_part(format!("qilin_eye_{tag}"), "head", v, f, c_glow, mat_glow.clone(), 0.0, None, false));
        let (v, f) = make_tube(
            &[Vec3::new(side * 0.07, 0.21, 0.04), Vec3::new(side * 0.14, 0.34, -0.04), Vec3::new(side * 0.18, 0.44, -0.14)],
            &[0.026, 0.018, 0.006], 8, 3, 1.0, true,
        );
        model.add_part(make_mesh_part(format!("qilin_horn_{tag}"), "head", v, f, c_acc, mat_gold.clone(), 0.0, None, false));
    }

    // Articulated quadruped legs with flaming celestial cloud hooves
    for bname in ["leg_fl", "leg_fr", "leg_bl", "leg_br"] {
        let (v, f) = make_capsule(0.064, 0.34, 10, -0.34, Some(0.072));
        model.add_part(make_mesh_part(format!("{bname}_limb"), bname, v, f, c_pri, mat_jade.clone(), 0.18, None, false));
        let (v, f) = make_sphere(0.074, 0.048, 0.088, 8, 10, [0.0, -0.32, 0.02]);
        model.add_part(make_mesh_part(format!("{bname}_hoof"), bname, v, f, c_acc, mat_gold.clone(), 0.0, None, false));
        let (v, f) = make_cloud_puff(0.0, -0.26, -0.05, 0.62);
        model.add_part(make_mesh_part(format!("{bname}_flame"), bname, v, f, c_glow, mat_glow.clone(), 0.0, None, false));
    }

    // Sweeping luminous Qilin flame tail
    let (v, f) = make_tube(
        &[Vec3::ZERO, Vec3::new(0.0, 0.14, -0.22), Vec3::new(0.0, 0.34, -0.36), Vec3::new(0.0, 0.46, -0.24)],
        &[0.056, 0.105, 0.095, 0.020], 10, 4, 1.0, true,
    );
    model.add_part(make_mesh_part("qilin_tail", "tail", v, f, c_glow, mat_glow, 0.0, Some(c_acc), false));
}

fn build_mount_animations(archetype: &str) -> BTreeMap<String, AnimationClip> {
    let mut clips = BTreeMap::new();
    let is_quad = archetype == "jade_qilin";
    let is_bird = archetype == "cloud_crane";

    for (name, fps, amp_y, pitch, wing_deg, stride) in [
        ("idle", 7u32, 0.045f32, 0.0f32, 22.0f32, 0.0f32),
        ("walk", 10u32, 0.055f32, 6.0f32, 36.0f32, 28.0f32),
        ("sprint", 12u32, 0.075f32, 11.0f32, 48.0f32, 42.0f32),
    ] {
        let n = 6usize;
        let poses = (0..n)
            .map(|i| {
                let (s, c) = tau_frac(i, n).sin_cos();
                let mut m = BTreeMap::new();
                if is_quad {
                    let bounce = if stride > 0.0 { amp_y * s.abs() } else { 0.014 * s };
                    p_trs(&mut m, "mount_body", [0.0, bounce, 0.0], [pitch * 0.45 * c, 0.0, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", -pitch * 0.3 + 4.0 * s, 5.0 * c, 0.0);
                    p_rot(&mut m, "tail", 14.0 + 10.0 * s, 18.0 * c, 0.0);
                    if name == "sprint" {
                        p_rot(&mut m, "leg_fl", stride * s, 0.0, 0.0);
                        p_rot(&mut m, "leg_fr", stride * (s + 0.25).clamp(-1.0, 1.0), 0.0, 0.0);
                        p_rot(&mut m, "leg_bl", -stride * s, 0.0, 0.0);
                        p_rot(&mut m, "leg_br", -stride * (s + 0.25).clamp(-1.0, 1.0), 0.0, 0.0);
                    } else if stride > 0.0 {
                        p_rot(&mut m, "leg_fl", stride * s, 0.0, 0.0);
                        p_rot(&mut m, "leg_fr", -stride * s, 0.0, 0.0);
                        p_rot(&mut m, "leg_bl", -stride * s, 0.0, 0.0);
                        p_rot(&mut m, "leg_br", stride * s, 0.0, 0.0);
                    }
                } else {
                    p_trs(&mut m, "mount_body", [0.0, amp_y * s, 0.0], [pitch + 3.0 * c, 3.0 * s, 0.0], [1.0; 3]);
                    p_rot(&mut m, "tail", 8.0 * s, 14.0 * c, 0.0);
                    p_rot(&mut m, "aura", 0.0, i as f32 * 60.0, 0.0);
                    if is_bird {
                        p_rot(&mut m, "head", -pitch * 0.5 + 4.0 * s, 4.0 * c, 0.0);
                        p_rot(&mut m, "wing_l", 0.0, 0.0, wing_deg * s);
                        p_rot(&mut m, "wing_r", 0.0, 0.0, -wing_deg * s);
                    }
                }
                m
            })
            .collect();
        clips.insert(name.into(), AnimationClip::new(name, fps, true, poses));
    }
    clips
}

pub fn build_mount(bp: &Value) -> AssetModel {
    let asset_id = bp.get_str("id", "mount_unknown");
    let name = bp.get_str("name", &asset_id);
    let cfg = bp.get("mount").cloned().unwrap_or_else(Value::empty_map);
    let archetype = cfg.get_str("archetype", "flying_sword").to_lowercase();

    let mut palette: BTreeMap<String, String> = [
        ("primary", "#3A7CA5"),
        ("secondary", "#EBF7FF"),
        ("accent", "#E8BC58"),
        ("glow", "#67E8F9"),
    ]
    .iter()
    .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
    .collect();
    for (k, v) in bp.get_string_map("palette") {
        palette.insert(k, v);
    }

    let c_pri = hex_to_rgb(&palette["primary"]);
    let c_sec = hex_to_rgb(&palette["secondary"]);
    let c_acc = hex_to_rgb(&palette["accent"]);
    let c_glow = hex_to_rgb(&palette["glow"]);

    let mut model = AssetModel::new(asset_id, name, "mount");
    model.description = bp.get_str("description", "");
    model.palette = palette.clone();
    model.render_meta = bp.get("render").cloned().unwrap_or_else(Value::empty_map);
    model.add_bone("root", None, [0.0; 3], [0.0; 3]);

    match archetype.as_str() {
        "spirit_gourd" => build_spirit_gourd(&mut model, c_pri, c_sec, c_acc, c_glow),
        "cloud_crane" => build_cloud_crane(&mut model, c_pri, c_sec, c_acc, c_glow),
        "jade_qilin" => build_jade_qilin(&mut model, c_pri, c_sec, c_acc, c_glow),
        _ => build_flying_sword(&mut model, c_pri, c_sec, c_acc, c_glow),
    }

    append_extra_parts(&mut model, bp, &palette);
    model.animations = build_mount_animations(&archetype);
    model
}
