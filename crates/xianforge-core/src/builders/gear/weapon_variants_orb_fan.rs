//! Procedural 3D weapon variants for Orb (`珠`) and Folding Fan (`折扇`) families.

//! Pure functional: takes resolved palette RGB colors, bone name, prefix, and variant key,
//! emitting bone-local `MeshPart`s cleanly shared by 3D paper-dolls and standalone item icons.

use std::f32::consts::TAU;

use crate::core::ir::{make_mesh_part, MaterialSpec, MeshPart};
use crate::core::math3d::Vec3;
use crate::core::palette::{adjust_rgb, mix_rgb};
use crate::core::primitives::{
    make_crystal, make_diamond_blade, make_extruded_polygon, make_lathe,
    make_ribbon, make_sphere, make_torus, make_tube, xform_verts,
};

use super::weapon_variants::WeaponStyleColors;

pub fn build_orb_variant(
    variant: &str,
    c: WeaponStyleColors,
    bone: &str,
    prefix: &str,
) -> Vec<MeshPart> {
    let mat_gold = MaterialSpec::gold("orb_gold");
    let mat_jade = MaterialSpec::jade("orb_jade", 0.16);
    let mat_glow = MaterialSpec::glow("orb_glow", (c.glow_strength + 0.25).clamp(0.45, 0.95), 0.92, false);
    let mat_silk = MaterialSpec::silk("orb_silk");
    let mut parts = Vec::new();

    let cy = 0.22f32;
    let is_jade = variant == "orb_jade";
    let is_celestial = variant == "orb_celestial";
    let is_lotus = variant == "orb_lotus";

    // Core floating spirit pearl (`核心灵珠`)
    let core_r = if is_jade { 0.102 } else { 0.094 };
    let (v, f) = make_sphere(core_r, core_r, core_r, 14, 18, [0.0, cy, 0.0]);
    let core_mat = if is_jade { mat_jade.clone() } else { mat_glow.clone() };
    parts.push(make_mesh_part(
        format!("{prefix}_orb_core"),
        bone,
        v,
        f,
        mix_rgb(c.blade, c.glow, 0.35),
        core_mat,
        0.0,
        Some(mix_rgb(c.glow, Vec3::ONE, 0.45)),
        false,
    ));

    // Inner incandescent heart crystal
    let (v, f) = make_crystal(0.044, 0.115, 6, [0.0, cy, 0.0]);
    parts.push(make_mesh_part(format!("{prefix}_orb_heart"), bone, v, f, mix_rgb(c.glow, Vec3::ONE, 0.38), mat_glow.clone(), 0.0, None, true));

    // Equatorial primary gilded ring
    let (v, f) = make_torus(0.148, 0.013, 24, 8, [0.0; 3], true);
    let v = xform_verts(v, [0.0, cy, 0.0], [24.0, 18.0, 0.0], [1.0; 3]);
    parts.push(make_mesh_part(format!("{prefix}_orb_ring_a"), bone, v, f, c.guard, mat_gold.clone(), 0.0, None, false));

    if is_jade {
        // Carved jade lotus pedestal + flowing silk tassel below palm
        let (v, f) = make_lathe(&[(0.028, cy - 0.145), (0.078, cy - 0.112), (0.105, cy - 0.088), (0.068, cy - 0.075)], 16, 1.0, true, true, [0.0; 3], (0.0, TAU));
        parts.push(make_mesh_part(format!("{prefix}_orb_cradle"), bone, v, f, c.guard, mat_gold.clone(), 0.0, None, false));
        let (v, f) = make_ribbon(
            &[Vec3::new(0.0, cy - 0.145, 0.0), Vec3::new(0.026, cy - 0.24, -0.02), Vec3::new(-0.012, cy - 0.34, -0.04)],
            &[0.016, 0.024, 0.008],
            0.006,
            4,
        );
        parts.push(make_mesh_part(format!("{prefix}_orb_tassel"), bone, v, f, c.ribbon, mat_silk, 0.0, None, false));
    } else if is_celestial {
        // Bagua octagonal celestial armillary frame + 3 astral shards
        let (v, f) = make_torus(0.184, 0.011, 8, 6, [0.0; 3], true);
        let v = xform_verts(v, [0.0, cy, 0.0], [-22.0, -28.0, 22.5], [1.0; 3]);
        parts.push(make_mesh_part(format!("{prefix}_orb_bagua"), bone, v, f, c.guard, mat_gold.clone(), 0.0, None, false));
        for k in 0..3usize {
            let a = (k as f32) * (TAU / 3.0) + 0.4;
            let (v, f) = make_crystal(0.020, 0.064, 4, [0.185 * a.cos(), cy + 0.185 * a.sin(), 0.0]);
            parts.push(make_mesh_part(format!("{prefix}_orb_star_{k}"), bone, v, f, c.glow, mat_glow.clone(), 0.0, None, true));
        }
    } else if is_lotus {
        // 6 blooming lotus petals encircling the floating spirit orb
        for k in 0..6usize {
            let a = (k as f32) * (TAU / 6.0);
            let (v, f) = make_crystal(0.030, 0.095, 5, [0.0; 3]);
            let v = xform_verts(v, [0.125 * a.cos(), cy - 0.03, 0.125 * a.sin()], [46.0 * a.sin(), 0.0, -46.0 * a.cos()], [1.0; 3]);
            parts.push(make_mesh_part(format!("{prefix}_orb_petal_{k}"), bone, v, f, mix_rgb(c.blade, c.leaf, 0.45), mat_silk.clone(), 0.0, Some(c.guard), false));
        }
    } else {
        // `orb_thunder`: Second crossed ring + 4 orbiting mini spirit beads
        let (v, f) = make_torus(0.168, 0.010, 22, 6, [0.0; 3], true);
        let v = xform_verts(v, [0.0, cy, 0.0], [-36.0, -34.0, 40.0], [1.0; 3]);
        parts.push(make_mesh_part(format!("{prefix}_orb_ring_b"), bone, v, f, c.glow, mat_glow.clone(), 0.0, None, false));
        for k in 0..4usize {
            let a = (k as f32) * (TAU / 4.0) + 0.4;
            let (v, f) = make_sphere(0.024, 0.024, 0.024, 8, 10, [0.175 * a.cos(), cy + 0.055 * (a * 2.0).sin(), 0.175 * a.sin()]);
            parts.push(make_mesh_part(format!("{prefix}_orb_sat_{k}"), bone, v, f, c.glow, mat_glow.clone(), 0.0, None, false));
        }
    }
    parts
}

/// Build any of the 4 Folding Fan (`折扇`) variants (`fan_bamboo`, `fan_feather`, `fan_iron`, `fan_celestial`).
pub fn build_fan_variant(
    variant: &str,
    c: WeaponStyleColors,
    bone: &str,
    prefix: &str,
) -> Vec<MeshPart> {
    let mat_gold = MaterialSpec::gold("fan_gold");
    let mat_metal = MaterialSpec::metal("fan_metal");
    let mat_silk = MaterialSpec::silk("fan_leaf");
    let mat_glow = MaterialSpec::glow("fan_glow", c.glow_strength, 1.0, false);
    let mut parts = Vec::new();

    let is_feather = variant == "fan_feather";
    let is_iron = variant == "fan_iron";
    let is_celestial = variant == "fan_celestial";

    let (r_in, r_out, span_deg, segs) = if is_celestial {
        (0.052f32, 0.36f32, 138.0f32, 12usize)
    } else if is_iron {
        (0.050f32, 0.34f32, 126.0f32, 10usize)
    } else {
        (0.046f32, 0.33f32, 124.0f32, 10usize)
    };
    let span = span_deg.to_radians();

    // Fan leaf surface (primary + secondary gradient)
    let mut poly = Vec::new();
    for i in 0..=segs {
        let a = -span * 0.5 + span * (i as f32 / segs as f32);
        poly.push((r_out * a.sin(), r_out * a.cos()));
    }
    for i in (0..=segs).rev() {
        let a = -span * 0.5 + span * (i as f32 / segs as f32);
        poly.push((r_in * a.sin(), r_in * a.cos()));
    }
    let (v, f) = make_extruded_polygon(&poly, 0.012, 0.0);
    let v = xform_verts(v, [0.0, 0.04, 0.0], [0.0; 3], [1.0; 3]);
    let leaf_mat = if is_iron { mat_metal.clone() } else { mat_silk.clone() };
    parts.push(make_mesh_part(
        format!("{prefix}_leaf"),
        bone,
        v,
        f,
        mix_rgb(c.blade, c.leaf, 0.52),
        leaf_mat,
        0.0,
        Some(mix_rgb(c.leaf, c.glow, 0.35)),
        false,
    ));

    // Painted inner contrast band across fan arc for crisp icon readability
    let mut band_poly = Vec::new();
    let (br_in, br_out) = (r_in + (r_out - r_in) * 0.42, r_out - 0.024);
    for i in 0..=segs {
        let a = -span * 0.46 + span * 0.92 * (i as f32 / segs as f32);
        band_poly.push((br_out * a.sin(), br_out * a.cos()));
    }
    for i in (0..=segs).rev() {
        let a = -span * 0.46 + span * 0.92 * (i as f32 / segs as f32);
        band_poly.push((br_in * a.sin(), br_in * a.cos()));
    }
    let (v, f) = make_extruded_polygon(&band_poly, 0.016, 0.0);
    let v = xform_verts(v, [0.0, 0.04, 0.0], [0.0; 3], [1.0; 3]);
    parts.push(make_mesh_part(format!("{prefix}_leaf_band"), bone, v, f, c.blade, mat_silk.clone(), 0.0, Some(c.guard), false));

    // Outer rim + 5 radial ribs (clearly reads as a Folding Fan / 折扇!)
    let mut rim_pts = Vec::new();
    for i in 0..=10 {
        let a = -span * 0.5 + span * (i as f32 / 10.0);
        rim_pts.push(Vec3::new(r_out * a.sin(), 0.04 + r_out * a.cos(), 0.0));
    }
    let (v, f) = make_tube(&rim_pts, &[0.011], 6, 2, 1.0, true);
    parts.push(make_mesh_part(format!("{prefix}_rim"), bone, v, f, c.guard, mat_gold.clone(), 0.0, None, false));

    for idx in 0..5usize {
        let a = -span * 0.5 + span * (idx as f32 / 4.0);
        let rib_r = if idx == 0 || idx == 4 { 0.012 } else { 0.007 };
        let (v, f) = make_tube(
            &[Vec3::new(0.0, 0.01, 0.0), Vec3::new(r_out * a.sin(), 0.04 + r_out * a.cos(), 0.0)],
            &[rib_r],
            6,
            2,
            1.0,
            true,
        );
        parts.push(make_mesh_part(
            format!("{prefix}_rib_{idx}"),
            bone,
            v,
            f,
            if idx == 0 || idx == 4 { c.guard } else { adjust_rgb(c.guard, 0.86) },
            mat_gold.clone(),
            0.0,
            None,
            false,
        ));
    }

    // Pivot nail jewel + tassel
    let (v, f) = make_sphere(0.022, 0.022, 0.018, 8, 10, [0.0, 0.02, 0.0]);
    parts.push(make_mesh_part(format!("{prefix}_pivot_gem"), bone, v, f, c.glow, mat_glow.clone(), 0.0, None, false));
    let (v, f) = make_ribbon(
        &[Vec3::ZERO, Vec3::new(0.022, -0.095, -0.015), Vec3::new(0.0, -0.19, -0.025)],
        &[0.015, 0.022, 0.008],
        0.006,
        3,
    );
    parts.push(make_mesh_part(format!("{prefix}_tassel"), bone, v, f, c.ribbon, mat_silk, 0.0, None, false));

    // Variant outer flourishes
    if is_feather {
        for (i, deg) in [-46.0f32, -23.0, 0.0, 23.0, 46.0].iter().enumerate() {
            let a = deg.to_radians();
            let (v, f) = make_crystal(0.019, 0.072, 4, [0.0; 3]);
            let v = xform_verts(v, [(r_out + 0.03) * a.sin(), 0.04 + (r_out + 0.03) * a.cos(), 0.0], [0.0, 0.0, -deg], [1.0; 3]);
            parts.push(make_mesh_part(format!("{prefix}_feather_tip_{i}"), bone, v, f, c.leaf, mat_glow.clone(), 0.0, None, true));
        }
    } else if is_iron {
        for (i, deg) in [-48.0f32, -24.0, 0.0, 24.0, 48.0].iter().enumerate() {
            let a = deg.to_radians();
            let (v, f) = make_diamond_blade(0.082, 0.028, 0.018, 0.012, 0.0);
            let v = xform_verts(v, [r_out * a.sin(), 0.04 + r_out * a.cos(), 0.0], [0.0, 0.0, -deg], [1.0; 3]);
            parts.push(make_mesh_part(format!("{prefix}_iron_blade_{i}"), bone, v, f, adjust_rgb(c.blade, 1.15), mat_metal.clone(), 0.0, None, true));
        }
    } else if is_celestial {
        let (v, f) = make_torus(0.14, 0.009, 20, 6, [0.0, 0.22, -0.022], true);
        parts.push(make_mesh_part(format!("{prefix}_celestial_halo"), bone, v, f, c.glow, mat_glow, 0.0, None, false));
    }
    parts
}
