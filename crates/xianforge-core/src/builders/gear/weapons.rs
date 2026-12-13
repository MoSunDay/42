//! Procedural 3D Xianxia Weapons & Combat VFX (Sword, Spear, Fan, Staff, Saber, Chakram, Bow, Hammer, Whisk, Ingot).

use std::collections::BTreeMap;

use crate::core::data::Value;
use crate::core::ir::{make_mesh_part, MaterialSpec, MeshPart};
use crate::core::math3d::{Mat4, Vec3};
use crate::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};
use crate::core::primitives::{
    make_box, make_crystal, make_cylinder, make_diamond_blade, make_extruded_polygon, make_lathe,
    make_ribbon, make_slash_arc, make_sphere, make_torus, make_tube, xform_verts,
};

use super::weapon_tiers::{
    append_weapon_tier_parts, is_weapon_ignited, parse_weapon_tier, tier_glow_boost,
    tier_scale_boost,
};

pub fn build_weapon_parts(
    weapon_cfg: &Value,
    palette: &BTreeMap<String, String>,
    bone: &str,
    prefix: &str,
) -> Vec<MeshPart> {
    let wtype = weapon_cfg.get_str("type", "none").to_lowercase();
    if matches!(wtype.as_str(), "none" | "" | "null") {
        return Vec::new();
    }

    let tier = parse_weapon_tier(weapon_cfg);
    let ignited = is_weapon_ignited(weapon_cfg);
    let scale = weapon_cfg.get_f32("scale", 1.0) * tier_scale_boost(tier);
    let get_pal = |k: &str, def: &'static str| -> &str { palette.get(k).map(|s| s.as_str()).unwrap_or(def) };
    let c_blade = hex_to_rgb(&weapon_cfg.get_str("blade_color", get_pal("metal", "#D6E2EE")));
    let c_guard = hex_to_rgb(&weapon_cfg.get_str("guard_color", get_pal("accent", "#D8A954")));
    let c_grip = hex_to_rgb(&weapon_cfg.get_str("grip_color", "#4A2E2B"));
    let c_glow = hex_to_rgb(&weapon_cfg.get_str("glow_color", get_pal("weapon_glow", "#74E3EC")));
    let c_rib = hex_to_rgb(get_pal("ribbon", "#E2644F"));
    let glow_s = (weapon_cfg.get_f32("glow", 0.55) + tier_glow_boost(tier, ignited)).clamp(0.0, 1.0);

    let mat_metal = MaterialSpec::metal("weapon_metal");
    let mat_gold = MaterialSpec::gold("weapon_gold");
    let mat_grip = MaterialSpec::cloth("weapon_grip");
    let mat_glow = MaterialSpec::glow("weapon_glow", glow_s, 1.0, false);

    let mut parts = Vec::new();

    match wtype.as_str() {
        "sword" => {
            let (v, f) = make_cylinder(0.018, 0.020, 0.16, 10, 1.0, -0.11, true, true);
            parts.push(make_mesh_part(format!("{prefix}_grip"), bone, v, f, c_grip, mat_grip.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.026, 0.028, 0.026, 8, 10, [0.0, -0.12, 0.0]);
            parts.push(make_mesh_part(format!("{prefix}_pommel"), bone, v, f, c_guard, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_ribbon(&[Vec3::new(0.0, -0.14, 0.0), Vec3::new(-0.02, -0.22, -0.02), Vec3::new(0.01, -0.30, -0.04)], &[0.014, 0.020, 0.007], 0.006, 4);
            parts.push(make_mesh_part(format!("{prefix}_tassel"), bone, v, f, c_rib, MaterialSpec::silk("wpn_tassel"), 0.0, None, false));
            let guard_poly = [(-0.105, 0.01), (-0.042, -0.014), (0.042, -0.014), (0.105, 0.01), (0.060, 0.044), (0.0, 0.062), (-0.060, 0.044)];
            let (v, f) = make_extruded_polygon(&guard_poly, 0.030, 0.0);
            let v = xform_verts(v, [0.0, 0.052, 0.0], [0.0; 3], [1.0; 3]);
            parts.push(make_mesh_part(format!("{prefix}_guard"), bone, v, f, c_guard, mat_gold.clone(), 0.0, None, true));
            let (v, f) = make_sphere(0.021, 0.024, 0.022, 8, 10, [0.0, 0.064, 0.0]);
            parts.push(make_mesh_part(format!("{prefix}_gem"), bone, v, f, c_glow, mat_glow.clone(), 0.0, None, false));
            let (v, f) = make_diamond_blade(0.66, 0.072, 0.056, 0.020, 0.070);
            parts.push(make_mesh_part(format!("{prefix}_blade"), bone, v, f, mix_rgb(c_blade, c_glow, 0.14), mat_metal.clone(), 0.0, Some(mix_rgb(c_blade, Vec3::ONE, 0.35)), true));
            if glow_s > 0.1 {
                let (v, f) = make_diamond_blade(0.50, 0.022, 0.014, 0.024, 0.105);
                parts.push(make_mesh_part(format!("{prefix}_rune"), bone, v, f, c_glow, mat_glow.clone(), 0.0, None, true));
            }
        }
        "spear" => {
            let (v, f) = make_cylinder(0.018, 0.020, 1.15, 10, 1.0, -0.44, true, true);
            parts.push(make_mesh_part(format!("{prefix}_shaft"), bone, v, f, c_grip, mat_grip.clone(), 0.0, None, false));
            let (v, f) = make_cylinder(0.024, 0.010, 0.08, 10, 1.0, -0.50, true, true);
            parts.push(make_mesh_part(format!("{prefix}_butt"), bone, v, f, c_guard, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_cylinder(0.028, 0.032, 0.06, 12, 1.0, 0.68, true, true);
            parts.push(make_mesh_part(format!("{prefix}_collar"), bone, v, f, c_guard, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_lathe(&[(0.050, 0.55), (0.044, 0.62), (0.024, 0.69)], 12, 1.0, true, true, [0.0; 3], (0.0, std::f32::consts::TAU));
            let tc = hex_to_rgb(&weapon_cfg.get_str("tassel_color", "#C4363A"));
            parts.push(make_mesh_part(format!("{prefix}_tassel"), bone, v, f, tc, MaterialSpec::cloth("spear_tassel"), 0.22, None, false));
            let (v, f) = make_diamond_blade(0.34, 0.088, 0.056, 0.022, 0.74);
            parts.push(make_mesh_part(format!("{prefix}_head"), bone, v, f, mix_rgb(c_blade, c_glow, 0.2), mat_metal.clone(), 0.0, Some(mix_rgb(c_glow, Vec3::ONE, 0.42)), true));
        }
        "fan" => {
            let (r_in, r_out, span, segs) = (0.045f32, 0.32f32, 122.0f32.to_radians(), 10usize);
            let mut poly = Vec::new();
            for i in 0..=segs {
                let a = -span * 0.5 + span * (i as f32 / segs as f32);
                poly.push((r_out * a.sin(), r_out * a.cos()));
            }
            for i in (0..=segs).rev() {
                let a = -span * 0.5 + span * (i as f32 / segs as f32);
                poly.push((r_in * a.sin(), r_in * a.cos()));
            }
            let (v, f) = make_extruded_polygon(&poly, 0.011, 0.0);
            let v = xform_verts(v, [0.0, 0.04, 0.0], [0.0; 3], [1.0; 3]);
            let leaf_c = hex_to_rgb(&weapon_cfg.get_str("leaf_color", get_pal("secondary", "#FBF2F5")));
            parts.push(make_mesh_part(format!("{prefix}_leaf"), bone, v, f, leaf_c, MaterialSpec::silk("fan_leaf"), 0.0, Some(c_glow), false));
            let mut rim_pts = Vec::new();
            for i in 0..=8 {
                let a = -span * 0.5 + span * (i as f32 / 8.0);
                rim_pts.push(Vec3::new(r_out * a.sin(), 0.04 + r_out * a.cos(), 0.0));
            }
            let (v, f) = make_tube(&rim_pts, &[0.010], 6, 2, 1.0, true);
            parts.push(make_mesh_part(format!("{prefix}_rim"), bone, v, f, c_guard, mat_gold.clone(), 0.0, None, false));
            for side in [-1.0f32, 1.0] {
                let a = side * span * 0.5;
                let (v, f) = make_tube(&[Vec3::ZERO, Vec3::new(r_out * a.sin(), 0.04 + r_out * a.cos(), 0.0)], &[0.011], 6, 2, 1.0, true);
                parts.push(make_mesh_part(format!("{prefix}_rib_{side}"), bone, v, f, c_guard, mat_gold.clone(), 0.0, None, false));
            }
            let (v, f) = make_ribbon(&[Vec3::ZERO, Vec3::new(0.02, -0.09, -0.02), Vec3::new(0.0, -0.18, -0.03)], &[0.014, 0.020, 0.008], 0.006, 3);
            parts.push(make_mesh_part(format!("{prefix}_tassel"), bone, v, f, c_rib, MaterialSpec::silk("fan_tassel"), 0.0, None, false));
        }
        "staff" => {
            let (v, f) = make_cylinder(0.018, 0.022, 0.94, 10, 1.0, -0.34, true, true);
            parts.push(make_mesh_part(format!("{prefix}_shaft"), bone, v, f, c_grip, mat_grip.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.105, 0.016, 20, 8, [0.0, 0.72, 0.0], true);
            parts.push(make_mesh_part(format!("{prefix}_ring"), bone, v, f, c_guard, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_lathe(&[(0.024, 0.56), (0.044, 0.61), (0.028, 0.63)], 12, 1.0, true, true, [0.0; 3], (0.0, std::f32::consts::TAU));
            parts.push(make_mesh_part(format!("{prefix}_collar"), bone, v, f, c_guard, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_crystal(0.062, 0.14, 6, [0.0, 0.72, 0.0]);
            parts.push(make_mesh_part(format!("{prefix}_orb"), bone, v, f, c_glow, mat_glow.clone(), 0.0, None, true));
        }
        "saber" => {
            let (v, f) = make_cylinder(0.020, 0.022, 0.17, 10, 1.0, -0.11, true, true);
            parts.push(make_mesh_part(format!("{prefix}_grip"), bone, v, f, c_grip, mat_grip.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.038, 0.011, 14, 6, [0.0, -0.13, 0.0], true);
            parts.push(make_mesh_part(format!("{prefix}_ring"), bone, v, f, c_guard, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_cylinder(0.062, 0.062, 0.024, 12, 1.0, 0.05, true, true);
            parts.push(make_mesh_part(format!("{prefix}_guard"), bone, v, f, c_guard, mat_gold.clone(), 0.0, None, false));
            let poly = [(-0.038, 0.07), (0.042, 0.07), (0.072, 0.44), (0.088, 0.60), (0.016, 0.70), (-0.032, 0.60), (-0.042, 0.35)];
            let (v, f) = make_extruded_polygon(&poly, 0.020, 0.0);
            parts.push(make_mesh_part(format!("{prefix}_blade"), bone, v, f, mix_rgb(c_blade, c_glow, 0.12), mat_metal.clone(), 0.0, Some(mix_rgb(c_blade, Vec3::ONE, 0.32)), true));
        }
        "chakram" => {
            let (v, f) = make_torus(0.20, 0.024, 24, 8, [0.0, 0.21, 0.0], true);
            parts.push(make_mesh_part(format!("{prefix}_ring_main"), bone, v, f, c_guard, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.225, 0.011, 24, 6, [0.0, 0.21, 0.0], true);
            parts.push(make_mesh_part(format!("{prefix}_ring_glow"), bone, v, f, c_glow, mat_glow.clone(), 0.0, None, false));
        }
        "bow" => {
            let pts = [Vec3::new(0.0, -0.34, -0.14), Vec3::new(0.0, -0.18, 0.04), Vec3::new(0.0, 0.0, 0.09), Vec3::new(0.0, 0.18, 0.04), Vec3::new(0.0, 0.34, -0.14)];
            let (v, f) = make_tube(&pts, &[0.013, 0.024, 0.028, 0.024, 0.013], 8, 4, 1.0, true);
            parts.push(make_mesh_part(format!("{prefix}_limbs"), bone, v, f, c_guard, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_tube(&[Vec3::new(0.0, -0.34, -0.14), Vec3::new(0.0, 0.34, -0.14)], &[0.007], 6, 2, 1.0, true);
            parts.push(make_mesh_part(format!("{prefix}_string"), bone, v, f, c_glow, mat_glow.clone(), 0.0, None, false));
        }
        "hammer" => {
            let (v, f) = make_cylinder(0.022, 0.025, 0.56, 10, 1.0, -0.16, true, true);
            parts.push(make_mesh_part(format!("{prefix}_handle"), bone, v, f, c_grip, mat_grip.clone(), 0.0, None, false));
            let (v, f) = make_box(0.24, 0.135, 0.135, [0.0, 0.40, 0.0], 0.022);
            parts.push(make_mesh_part(format!("{prefix}_head"), bone, v, f, adjust_rgb(c_blade, 0.52), mat_metal.clone(), 0.0, None, true));
            let (v, f) = make_box(0.048, 0.148, 0.148, [0.0, 0.40, 0.0], 0.010);
            parts.push(make_mesh_part(format!("{prefix}_band"), bone, v, f, c_guard, mat_gold.clone(), 0.0, None, false));
        }
        "whisk" => {
            let (v, f) = make_cylinder(0.016, 0.020, 0.36, 10, 1.0, -0.08, true, true);
            parts.push(make_mesh_part(format!("{prefix}_handle"), bone, v, f, c_grip, mat_grip.clone(), 0.0, None, false));
            let (v, f) = make_cylinder(0.026, 0.030, 0.045, 10, 1.0, 0.27, true, true);
            parts.push(make_mesh_part(format!("{prefix}_ferrule"), bone, v, f, c_guard, mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_tube(&[Vec3::new(0.0, 0.32, 0.0), Vec3::new(0.04, 0.45, 0.04), Vec3::new(0.09, 0.40, 0.12), Vec3::new(0.11, 0.26, 0.17)], &[0.028, 0.062, 0.050, 0.014], 10, 4, 1.0, true);
            parts.push(make_mesh_part(format!("{prefix}_plume"), bone, v, f, Vec3::new(0.95, 0.96, 0.98), MaterialSpec::hair("whisk_hair"), 0.14, None, false));
        }
        "ingot_prop" => {
            let (v, f) = make_lathe(&[(0.048, 0.0), (0.105, 0.028), (0.122, 0.082), (0.085, 0.092)], 16, 0.68, true, true, [0.0, 0.02, 0.04], (0.0, std::f32::consts::TAU));
            parts.push(make_mesh_part(format!("{prefix}_ingot_boat"), bone, v, f, hex_to_rgb("#E8B948"), mat_gold.clone(), 0.0, None, false));
            let (v, f) = make_sphere(0.060, 0.048, 0.044, 10, 14, [0.0, 0.090, 0.04]);
            parts.push(make_mesh_part(format!("{prefix}_ingot_dome"), bone, v, f, hex_to_rgb("#FFE17D"), mat_gold.clone(), 0.0, None, false));
        }
        _ => {}
    }

    append_weapon_tier_parts(&mut parts, &wtype, tier, ignited, c_guard, c_glow, bone, prefix);

    if (scale - 1.0).abs() > 1e-4 {
        let smat = Mat4::scale(scale, scale, scale);
        parts = parts.into_iter().map(|p| p.transformed(&smat)).collect();
    }
    parts
}

pub fn build_combat_vfx_parts(palette: &BTreeMap<String, String>, weapon_cfg: &Value) -> Vec<MeshPart> {
    let glow_hex = weapon_cfg.get_str("glow_color", palette.get("weapon_glow").map(|s| s.as_str()).unwrap_or("#74E3EC"));
    let c_glow = hex_to_rgb(&glow_hex);
    let c_bright = mix_rgb(c_glow, Vec3::ONE, 0.52);
    let mut parts = Vec::new();

    let (v, f) = make_slash_arc(0.38, 0.84, -65.0, 95.0, 18, 0.16, [0.0, 0.68, 0.16]);
    let mut p = make_mesh_part("vfx_slash_outer", "vfx_root", v, f, c_glow, MaterialSpec::glow("vfx_slash", 0.95, 0.80, true), 0.0, None, false);
    p.visible_anims = Some(vec!["attack".into()]);
    p.visible_phase = Some((0.24, 0.65));
    parts.push(p);

    let (v, f) = make_slash_arc(0.56, 0.80, -40.0, 85.0, 14, 0.14, [0.0, 0.70, 0.18]);
    let mut p = make_mesh_part("vfx_slash_core", "vfx_root", v, f, c_bright, MaterialSpec::glow("vfx_slash_core", 1.0, 0.95, true), 0.0, None, false);
    p.visible_anims = Some(vec!["attack".into()]);
    p.visible_phase = Some((0.24, 0.62));
    parts.push(p);

    let (v, f) = make_torus(0.54, 0.020, 24, 8, [0.0, 0.06, 0.0], false);
    let mut p = make_mesh_part("vfx_cast_ring_outer", "vfx_cast", v, f, c_glow, MaterialSpec::glow("vfx_rune", 0.92, 0.86, false), 0.0, None, false);
    p.visible_anims = Some(vec!["cast".into()]);
    p.visible_phase = Some((0.15, 0.95));
    parts.push(p);

    let (v, f) = make_torus(0.34, 0.014, 8, 6, [0.0, 0.08, 0.0], false);
    let mut p = make_mesh_part("vfx_cast_ring_inner", "vfx_cast", v, f, c_bright, MaterialSpec::glow("vfx_rune_in", 1.0, 0.92, false), 0.0, None, false);
    p.visible_anims = Some(vec!["cast".into()]);
    p.visible_phase = Some((0.15, 0.95));
    parts.push(p);

    let (v, f) = make_sphere(0.10, 0.10, 0.10, 10, 14, [0.0, 0.94, 0.34]);
    let mut p = make_mesh_part("vfx_cast_orb", "vfx_cast", v, f, c_bright, MaterialSpec::glow("vfx_orb", 1.0, 0.90, false), 0.0, None, false);
    p.visible_anims = Some(vec!["cast".into()]);
    p.visible_phase = Some((0.25, 0.88));
    parts.push(p);

    parts
}
