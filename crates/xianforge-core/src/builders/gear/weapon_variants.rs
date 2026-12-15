//! Canonical Four-Archetype Guofeng 3D Weapon Builders:
//! 剑 (`sword_*`), 枪 (`spear_*`), 珠 (`orb_*`), 折扇 (`fan_*`) — 16 distinct silhouettes.
//!
//! Pure functional: takes resolved palette RGB colors, bone name, prefix, and variant key,
//! emitting bone-local `MeshPart`s cleanly shared by 3D paper-dolls and standalone item icons.

use std::f32::consts::TAU;

use crate::core::ir::{make_mesh_part, MaterialSpec, MeshPart};
use crate::core::math3d::Vec3;
use crate::core::palette::mix_rgb;
use crate::core::primitives::{
    make_box, make_crystal, make_cylinder, make_diamond_blade, make_extruded_polygon, make_lathe,
    make_ribbon, make_sphere, make_torus, make_tube, xform_verts,
};

#[derive(Clone, Copy)]
pub struct WeaponStyleColors {
    pub blade: Vec3,
    pub guard: Vec3,
    pub grip: Vec3,
    pub glow: Vec3,
    pub ribbon: Vec3,
    pub leaf: Vec3,
    pub tassel: Vec3,
    pub glow_strength: f32,
}

pub use super::weapon_variants_orb_fan::{build_fan_variant, build_orb_variant};

/// Build any of the 4 Sword variants (`sword_frost`, `sword_heavy`, `sword_celestial`, `sword_ancient`).
pub fn build_sword_variant(
    variant: &str,
    c: WeaponStyleColors,
    bone: &str,
    prefix: &str,
) -> Vec<MeshPart> {
    let mat_metal = MaterialSpec::metal("weapon_metal");
    let mat_gold = MaterialSpec::gold("weapon_gold");
    let mat_grip = MaterialSpec::cloth("weapon_grip");
    let mat_jade = MaterialSpec::jade("weapon_jade", 0.22);
    let mat_glow = MaterialSpec::glow("weapon_glow", c.glow_strength, 1.0, false);
    let mut parts = Vec::new();

    let is_heavy = variant == "sword_heavy";
    let is_celestial = variant == "sword_celestial";
    let is_ancient = variant == "sword_ancient";

    // Grip & Pommel
    let grip_r = if is_heavy { 0.022 } else { 0.018 };
    let grip_len = if is_heavy { 0.20 } else { 0.16 };
    let (v, f) = make_cylinder(grip_r, grip_r + 0.002, grip_len, 10, 1.0, -0.11 - (grip_len - 0.16), true, true);
    parts.push(make_mesh_part(format!("{prefix}_grip"), bone, v, f, c.grip, mat_grip, 0.0, None, false));
    let pom_y = -0.12 - (grip_len - 0.16);
    if is_celestial || is_ancient {
        let (v, f) = make_torus(0.032, 0.009, 16, 6, [0.0, pom_y - 0.014, 0.0], true);
        parts.push(make_mesh_part(format!("{prefix}_pommel_ring"), bone, v, f, c.guard, mat_gold.clone(), 0.0, None, false));
    } else {
        let (v, f) = make_sphere(0.028, 0.030, 0.028, 8, 10, [0.0, pom_y, 0.0]);
        parts.push(make_mesh_part(format!("{prefix}_pommel"), bone, v, f, c.guard, mat_gold.clone(), 0.0, None, false));
    }
    let (v, f) = make_ribbon(
        &[Vec3::new(0.0, pom_y - 0.02, 0.0), Vec3::new(-0.022, pom_y - 0.11, -0.02), Vec3::new(0.01, pom_y - 0.19, -0.04)],
        &[0.014, 0.022, 0.007],
        0.006,
        4,
    );
    parts.push(make_mesh_part(format!("{prefix}_tassel"), bone, v, f, c.ribbon, MaterialSpec::silk("wpn_tassel"), 0.0, None, false));

    // Guard silhouette differentiated per sword variant
    let guard_poly: [(f32, f32); 7] = if is_heavy {
        [(-0.135, 0.025), (-0.056, -0.022), (0.056, -0.022), (0.135, 0.025), (0.088, 0.068), (0.0, 0.082), (-0.088, 0.068)]
    } else if is_celestial {
        [(-0.145, 0.048), (-0.048, -0.012), (0.048, -0.012), (0.145, 0.048), (0.072, 0.056), (0.0, 0.084), (-0.072, 0.056)]
    } else if is_ancient {
        [(-0.095, 0.0), (-0.052, -0.018), (0.052, -0.018), (0.095, 0.0), (0.078, 0.048), (0.0, 0.060), (-0.078, 0.048)]
    } else {
        [(-0.108, 0.012), (-0.042, -0.014), (0.042, -0.014), (0.108, 0.012), (0.060, 0.046), (0.0, 0.064), (-0.060, 0.046)]
    };
    let (v, f) = make_extruded_polygon(&guard_poly, if is_heavy { 0.042 } else { 0.030 }, 0.0);
    let v = xform_verts(v, [0.0, 0.052, 0.0], [0.0; 3], [1.0; 3]);
    parts.push(make_mesh_part(format!("{prefix}_guard"), bone, v, f, c.guard, mat_gold.clone(), 0.0, None, true));

    let (v, f) = make_sphere(0.023, 0.026, 0.024, 8, 10, [0.0, 0.064, 0.0]);
    parts.push(make_mesh_part(format!("{prefix}_gem"), bone, v, f, c.glow, mat_glow.clone(), 0.0, None, false));

    // Blade profile
    let (b_len, b_w_base, b_w_mid, b_thick) = if is_heavy {
        (0.74, 0.118, 0.102, 0.028)
    } else if is_celestial {
        (0.70, 0.076, 0.054, 0.020)
    } else if is_ancient {
        (0.65, 0.084, 0.068, 0.022)
    } else {
        (0.68, 0.072, 0.056, 0.020)
    };
    let blade_mat = if is_ancient { mat_jade.clone() } else { mat_metal.clone() };
    let (v, f) = make_diamond_blade(b_len, b_w_base, b_w_mid, b_thick, 0.070);
    parts.push(make_mesh_part(
        format!("{prefix}_blade"),
        bone,
        v,
        f,
        mix_rgb(c.blade, c.glow, 0.14),
        blade_mat,
        0.0,
        Some(mix_rgb(c.blade, Vec3::ONE, 0.35)),
        true,
    ));

    if c.glow_strength > 0.08 {
        let (v, f) = make_diamond_blade(b_len * 0.76, b_w_base * 0.32, b_w_mid * 0.25, b_thick + 0.005, 0.105);
        parts.push(make_mesh_part(format!("{prefix}_rune"), bone, v, f, c.glow, mat_glow.clone(), 0.0, None, true));
    }

    // Variant signature embellishments
    if is_heavy {
        for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
            let (v, f) = make_box(0.024, 0.14, 0.036, [side * 0.064, 0.16, 0.0], 0.006);
            parts.push(make_mesh_part(format!("{prefix}_heavy_collar_{tag}"), bone, v, f, c.guard, mat_gold.clone(), 0.0, None, true));
        }
    } else if is_celestial {
        let (v, f) = make_torus(0.088, 0.009, 20, 6, [0.0, 0.18, 0.0], true);
        parts.push(make_mesh_part(format!("{prefix}_astral_ring"), bone, v, f, c.glow, mat_glow.clone(), 0.0, None, false));
        for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
            let (v, f) = make_crystal(0.015, 0.088, 4, [0.0; 3]);
            let v = xform_verts(v, [side * 0.085, 0.20, 0.0], [0.0, 0.0, -side * 18.0], [1.0; 3]);
            parts.push(make_mesh_part(format!("{prefix}_wing_shard_{tag}"), bone, v, f, c.guard, mat_gold.clone(), 0.0, None, true));
        }
    } else if is_ancient {
        for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
            let (v, f) = make_torus(0.026, 0.007, 14, 6, [side * 0.082, 0.066, 0.0], true);
            parts.push(make_mesh_part(format!("{prefix}_jade_ear_{tag}"), bone, v, f, c.glow, mat_jade.clone(), 0.0, None, false));
        }
    }
    parts
}

/// Build any of the 4 Spear variants (`spear_dragon`, `spear_halberd`, `spear_thunder`, `spear_jade`).
pub fn build_spear_variant(
    variant: &str,
    c: WeaponStyleColors,
    bone: &str,
    prefix: &str,
) -> Vec<MeshPart> {
    let mat_metal = MaterialSpec::metal("weapon_metal");
    let mat_gold = MaterialSpec::gold("weapon_gold");
    let mat_grip = MaterialSpec::cloth("weapon_grip");
    let mat_jade = MaterialSpec::jade("weapon_jade", 0.20);
    let mat_glow = MaterialSpec::glow("weapon_glow", c.glow_strength, 1.0, false);
    let mut parts = Vec::new();

    let is_halberd = variant == "spear_halberd";
    let is_thunder = variant == "spear_thunder";
    let is_jade = variant == "spear_jade";

    let shaft_mat = if is_jade { mat_jade.clone() } else { mat_grip };
    let shaft_col = if is_jade { mix_rgb(c.blade, c.grip, 0.45) } else { c.grip };
    let (v, f) = make_cylinder(0.018, 0.020, 1.15, 10, 1.0, -0.44, true, true);
    parts.push(make_mesh_part(format!("{prefix}_shaft"), bone, v, f, shaft_col, shaft_mat, 0.0, None, false));
    let (v, f) = make_cylinder(0.024, 0.010, 0.08, 10, 1.0, -0.50, true, true);
    parts.push(make_mesh_part(format!("{prefix}_butt"), bone, v, f, c.guard, mat_gold.clone(), 0.0, None, false));
    let (v, f) = make_cylinder(0.028, 0.034, 0.065, 12, 1.0, 0.68, true, true);
    parts.push(make_mesh_part(format!("{prefix}_collar"), bone, v, f, c.guard, mat_gold.clone(), 0.0, None, false));

    let (v, f) = make_lathe(&[(0.052, 0.55), (0.044, 0.62), (0.024, 0.69)], 12, 1.0, true, true, [0.0; 3], (0.0, TAU));
    parts.push(make_mesh_part(format!("{prefix}_tassel"), bone, v, f, c.tassel, MaterialSpec::cloth("spear_tassel"), 0.22, None, false));

    let (h_len, h_w) = if is_thunder { (0.38, 0.092) } else if is_halberd { (0.36, 0.080) } else { (0.35, 0.090) };
    let (v, f) = make_diamond_blade(h_len, h_w, h_w * 0.62, 0.022, 0.74);
    parts.push(make_mesh_part(
        format!("{prefix}_head"),
        bone,
        v,
        f,
        mix_rgb(c.blade, c.glow, 0.20),
        if is_jade { mat_jade.clone() } else { mat_metal.clone() },
        0.0,
        Some(mix_rgb(c.glow, Vec3::ONE, 0.42)),
        true,
    ));

    if is_halberd {
        // Side crescent halberd blade (`方天月牙刃`)
        let cres = [(0.022, 0.72), (0.145, 0.78), (0.172, 0.87), (0.130, 0.96), (0.068, 0.91), (0.082, 0.84), (0.022, 0.80)];
        let (v, f) = make_extruded_polygon(&cres, 0.016, 0.0);
        parts.push(make_mesh_part(format!("{prefix}_crescent_r"), bone, v, f, c.blade, mat_metal.clone(), 0.0, Some(c.guard), true));
        let (v, f) = make_torus(0.036, 0.008, 14, 6, [-0.056, 0.75, 0.0], true);
        parts.push(make_mesh_part(format!("{prefix}_halberd_ring"), bone, v, f, c.guard, mat_gold.clone(), 0.0, None, false));
    } else if is_thunder {
        for (idx, y_off) in [0.74f32, 0.84].iter().enumerate() {
            let (v, f) = make_torus(0.066 - idx as f32 * 0.012, 0.009, 18, 6, [0.0, *y_off, 0.0], false);
            parts.push(make_mesh_part(format!("{prefix}_thunder_coil_{idx}"), bone, v, f, c.glow, mat_glow.clone(), 0.0, None, false));
        }
    } else if is_jade {
        for k in 0..4usize {
            let a = (k as f32) * (TAU / 4.0);
            let (v, f) = make_crystal(0.016, 0.072, 5, [0.0; 3]);
            let v = xform_verts(v, [0.044 * a.cos(), 0.73, 0.044 * a.sin()], [24.0 * a.sin(), 0.0, -24.0 * a.cos()], [1.0; 3]);
            parts.push(make_mesh_part(format!("{prefix}_lotus_petal_{k}"), bone, v, f, c.guard, mat_gold.clone(), 0.0, None, true));
        }
    } else {
        // `spear_dragon`: Twin gilded dragon-fin prongs at collar
        for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
            let (v, f) = make_tube(
                &[Vec3::new(side * 0.026, 0.70, 0.0), Vec3::new(side * 0.088, 0.77, 0.0), Vec3::new(side * 0.068, 0.86, 0.0)],
                &[0.012, 0.015, 0.005],
                7,
                3,
                0.6,
                true,
            );
            parts.push(make_mesh_part(format!("{prefix}_dragon_fin_{tag}"), bone, v, f, c.guard, mat_gold.clone(), 0.0, None, false));
        }
    }
    parts
}

