//! C/B/A/S 4-Tier 3D Weapon Evolution & Lv7+ Potential-Ignited Divine Weapon Aura.
//!
//! Declarative blueprint keys under `weapon:`:
//! - `tier`: `1 | 2 | 3 | 4` or `"C" | "B" | "A" | "S"` (default `1` / `"C"` -> zero regression)
//! - `ignited`: `bool` (default `false`; when `true`, adds crimson-gold ignited potential flame ribbons & corona)

use std::f32::consts::{PI, TAU};

use crate::core::data::Value;
use crate::core::ir::{make_mesh_part, MaterialSpec, MeshPart};
use crate::core::math3d::Vec3;
use crate::core::palette::{hex_to_rgb, mix_rgb};
use crate::core::primitives::{make_crystal, make_ribbon, make_sphere, make_torus, make_tube, xform_verts};

/// Parse `weapon.tier` supporting `1..=4` integers or `"C"/"B"/"A"/"S"` strings (default `1`).
pub fn parse_weapon_tier(weapon_cfg: &Value) -> u8 {
    if let Some(v) = weapon_cfg.get("tier") {
        if let Some(i) = v.as_i64() {
            return i.clamp(1, 4) as u8;
        }
        if let Some(s) = v.as_str() {
            return match s.trim().to_ascii_uppercase().as_str() {
                "B" | "2" | "SPIRIT" => 2,
                "A" | "3" | "IMMORTAL" => 3,
                "S" | "4" | "DIVINE" => 4,
                _ => 1,
            };
        }
    }
    1
}

/// Parse `weapon.ignited` (Lv7+ potential ignition flame aura, default `false`).
pub fn is_weapon_ignited(weapon_cfg: &Value) -> bool {
    weapon_cfg.get_bool("ignited", false)
}

/// Canonical grade label (`"C" | "B" | "A" | "S"`) for a tier `1..=4`.
pub fn tier_grade_label(tier: u8) -> &'static str {
    match tier {
        2 => "B",
        3 => "A",
        4.. => "S",
        _ => "C",
    }
}

/// Subtle heroic scale multiplier across C/B/A/S tiers (keeps 8-dir framing clean).
pub fn tier_scale_boost(tier: u8) -> f32 {
    match tier {
        2 => 1.03,
        3 => 1.07,
        4.. => 1.11,
        _ => 1.0,
    }
}

/// Glow emissive boost per tier.
pub fn tier_glow_boost(tier: u8, ignited: bool) -> f32 {
    let base: f32 = match tier {
        2 => 0.16,
        3 => 0.28,
        4.. => 0.42,
        _ => 0.0,
    };
    if ignited { (base + 0.25).min(1.0) } else { base }
}

struct WeaponBounds {
    focal_y: f32,
    focal_z: f32,
    y_lo: f32,
    y_hi: f32,
    helix_r: f32,
    corona_r: f32,
}

fn weapon_bounds(wtype: &str) -> WeaponBounds {
    match wtype {
        "spear" => WeaponBounds { focal_y: 0.72, focal_z: 0.0, y_lo: 0.18, y_hi: 0.96, helix_r: 0.068, corona_r: 0.105 },
        "staff" => WeaponBounds { focal_y: 0.72, focal_z: 0.0, y_lo: 0.14, y_hi: 0.80, helix_r: 0.082, corona_r: 0.145 },
        "orb" => WeaponBounds { focal_y: 0.22, focal_z: 0.0, y_lo: 0.05, y_hi: 0.39, helix_r: 0.165, corona_r: 0.215 },
        "fan" => WeaponBounds { focal_y: 0.22, focal_z: 0.0, y_lo: 0.06, y_hi: 0.35, helix_r: 0.145, corona_r: 0.190 },
        "whisk" => WeaponBounds { focal_y: 0.30, focal_z: 0.02, y_lo: 0.04, y_hi: 0.45, helix_r: 0.072, corona_r: 0.105 },
        "hammer" => WeaponBounds { focal_y: 0.40, focal_z: 0.0, y_lo: 0.06, y_hi: 0.48, helix_r: 0.115, corona_r: 0.160 },
        "bow" => WeaponBounds { focal_y: 0.0, focal_z: 0.04, y_lo: -0.28, y_hi: 0.28, helix_r: 0.085, corona_r: 0.140 },
        "chakram" => WeaponBounds { focal_y: 0.21, focal_z: 0.0, y_lo: 0.04, y_hi: 0.38, helix_r: 0.210, corona_r: 0.245 },
        "saber" => WeaponBounds { focal_y: 0.36, focal_z: 0.0, y_lo: 0.08, y_hi: 0.66, helix_r: 0.082, corona_r: 0.115 },
        _ => WeaponBounds { focal_y: 0.38, focal_z: 0.0, y_lo: 0.09, y_hi: 0.68, helix_r: 0.074, corona_r: 0.108 },
    }
}

fn build_helix_ribbon(
    y0: f32,
    y1: f32,
    radius: f32,
    turns: f32,
    phase_rad: f32,
    z_off: f32,
    width: f32,
) -> (Vec<Vec3>, Vec<[u32; 3]>) {
    let steps = 12usize;
    let mut pts = Vec::with_capacity(steps);
    let mut widths = Vec::with_capacity(steps);
    for i in 0..steps {
        let t = i as f32 / (steps - 1) as f32;
        let ang = phase_rad + t * turns * TAU;
        let r = radius * (0.78 + 0.28 * (PI * t).sin());
        pts.push(Vec3::new(r * ang.cos(), y0 + (y1 - y0) * t, z_off + r * ang.sin()));
        widths.push(width * (0.35 + 0.65 * (PI * t).sin()));
    }
    make_ribbon(&pts, &widths, 0.004, 2)
}

/// Append B/A/S tier 3D embellishments and optional Lv7+ ignited potential divine weapon aura.
#[allow(clippy::too_many_arguments)]
pub fn append_weapon_tier_parts(
    parts: &mut Vec<MeshPart>,
    wtype: &str,
    tier: u8,
    ignited: bool,
    c_guard: Vec3,
    c_glow: Vec3,
    bone: &str,
    prefix: &str,
) {
    if matches!(wtype, "none" | "" | "null" | "ingot_prop") || (tier <= 1 && !ignited) {
        return;
    }

    let b = weapon_bounds(wtype);
    let c_divine = mix_rgb(c_glow, hex_to_rgb("#FFD86B"), 0.45);
    let c_jade = mix_rgb(c_glow, Vec3::ONE, 0.32);
    let mat_gold = MaterialSpec::gold("wpn_tier_gold");
    let mat_jade = MaterialSpec::jade("wpn_tier_jade", 0.36);
    let mat_aura = MaterialSpec::glow("wpn_tier_aura", 0.94, 0.88, true);
    let mat_gem = MaterialSpec::glow("wpn_tier_gem", 0.92, 1.0, false);

    // --- Tier 2 (B 灵器): Spirit inlays, engraved gold bands & twin focus jewels ---
    if tier >= 2 {
        match wtype {
            "sword" | "saber" => {
                for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                    let (v, f) = make_sphere(0.015, 0.018, 0.016, 6, 8, [side * 0.072, 0.064, 0.0]);
                    parts.push(make_mesh_part(format!("{prefix}_t2_gem_{tag}"), bone, v, f, c_jade, mat_gem.clone(), 0.0, None, false));
                    let (v, f) = make_crystal(0.011, 0.16, 4, [side * 0.026, 0.24, 0.0]);
                    parts.push(make_mesh_part(format!("{prefix}_t2_inlay_{tag}"), bone, v, f, c_guard, mat_gold.clone(), 0.0, None, true));
                }
            }
            "spear" | "staff" => {
                for (idx, yy) in [0.22f32, 0.42, 0.62].iter().enumerate() {
                    let (v, f) = make_torus(0.026, 0.008, 12, 6, [0.0, *yy, 0.0], false);
                    parts.push(make_mesh_part(format!("{prefix}_t2_band_{idx}"), bone, v, f, c_guard, mat_gold.clone(), 0.0, None, false));
                }
                let (v, f) = make_torus(0.044, 0.010, 14, 6, [0.0, b.focal_y - 0.04, 0.0], false);
                parts.push(make_mesh_part(format!("{prefix}_t2_spirit_collar"), bone, v, f, c_jade, mat_jade.clone(), 0.0, None, false));
            }
            "fan" => {
                let mut arc_pts = Vec::new();
                let span = 104.0f32.to_radians();
                for i in 0..=8 {
                    let a = -span * 0.5 + span * (i as f32 / 8.0);
                    arc_pts.push(Vec3::new(0.22 * a.sin(), 0.04 + 0.22 * a.cos(), 0.008));
                }
                let (v, f) = make_tube(&arc_pts, &[0.008], 6, 2, 1.0, true);
                parts.push(make_mesh_part(format!("{prefix}_t2_fan_rune"), bone, v, f, c_jade, mat_gem.clone(), 0.0, None, false));
                let (v, f) = make_sphere(0.022, 0.022, 0.016, 8, 10, [0.0, 0.055, 0.010]);
                parts.push(make_mesh_part(format!("{prefix}_t2_fan_pearl"), bone, v, f, c_jade, mat_gem.clone(), 0.0, None, false));
            }
            "whisk" => {
                let (v, f) = make_torus(0.034, 0.009, 14, 6, [0.0, 0.295, 0.0], false);
                parts.push(make_mesh_part(format!("{prefix}_t2_ferrule_ring"), bone, v, f, c_jade, mat_jade.clone(), 0.0, None, false));
                let (v, f) = make_sphere(0.024, 0.024, 0.024, 8, 10, [0.0, 0.335, 0.012]);
                parts.push(make_mesh_part(format!("{prefix}_t2_spirit_core"), bone, v, f, c_jade, mat_gem.clone(), 0.0, None, false));
            }
            _ => {
                let (v, f) = make_torus(b.corona_r * 0.72, 0.010, 14, 6, [0.0, b.focal_y, b.focal_z], true);
                parts.push(make_mesh_part(format!("{prefix}_t2_inlay_ring"), bone, v, f, c_jade, mat_jade.clone(), 0.0, None, false));
                let (v, f) = make_crystal(0.024, 0.070, 6, [0.0, b.focal_y, b.focal_z + 0.02]);
                parts.push(make_mesh_part(format!("{prefix}_t2_gem"), bone, v, f, c_jade, mat_gem.clone(), 0.0, None, true));
            }
        }
    }

    // --- Tier 3 (A 仙兵): Floating Xianxia wing-crests & luminous arcane halo ---
    if tier >= 3 {
        match wtype {
            "sword" | "saber" => {
                for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                    let (v, f) = make_tube(
                        &[
                            Vec3::new(side * 0.08, 0.06, 0.0),
                            Vec3::new(side * 0.145, 0.135, 0.0),
                            Vec3::new(side * 0.125, 0.235, 0.0),
                        ],
                        &[0.015, 0.018, 0.005],
                        7, 3, 0.55, true,
                    );
                    parts.push(make_mesh_part(format!("{prefix}_t3_wing_{tag}"), bone, v, f, c_guard, mat_gold.clone(), 0.0, None, false));
                }
                let (v, f) = make_torus(0.072, 0.008, 16, 6, [0.0, 0.22, 0.0], false);
                parts.push(make_mesh_part(format!("{prefix}_t3_rune_ring"), bone, v, f, c_glow, mat_aura.clone(), 0.0, None, false));
            }
            "spear" | "staff" => {
                for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                    let (v, f) = make_tube(
                        &[
                            Vec3::new(side * 0.032, b.focal_y - 0.03, 0.0),
                            Vec3::new(side * 0.115, b.focal_y + 0.06, 0.0),
                            Vec3::new(side * 0.088, b.focal_y + 0.18, 0.0),
                        ],
                        &[0.013, 0.016, 0.005],
                        7, 3, 0.55, true,
                    );
                    parts.push(make_mesh_part(format!("{prefix}_t3_fin_{tag}"), bone, v, f, c_guard, mat_gold.clone(), 0.0, None, false));
                }
                let (v, f) = make_torus(b.corona_r, 0.009, 18, 6, [0.0, b.focal_y + 0.02, 0.0], true);
                parts.push(make_mesh_part(format!("{prefix}_t3_halo"), bone, v, f, c_glow, mat_aura.clone(), 0.0, None, false));
            }
            "fan" => {
                for (i, deg) in [-48.0f32, -24.0, 0.0, 24.0, 48.0].iter().enumerate() {
                    let a = deg.to_radians();
                    let (v, f) = make_crystal(0.016, 0.075, 4, [0.0; 3]);
                    let v = xform_verts(v, [0.355 * a.sin(), 0.04 + 0.355 * a.cos(), 0.0], [0.0, 0.0, -deg], [1.0; 3]);
                    parts.push(make_mesh_part(format!("{prefix}_t3_plume_{i}"), bone, v, f, c_glow, mat_gem.clone(), 0.0, None, true));
                }
            }
            _ => {
                let (v, f) = make_torus(b.corona_r, 0.010, 20, 6, [0.0, b.focal_y, b.focal_z], true);
                parts.push(make_mesh_part(format!("{prefix}_t3_halo"), bone, v, f, c_glow, mat_aura.clone(), 0.0, None, false));
                for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                    let (v, f) = make_crystal(0.018, 0.068, 4, [side * b.corona_r, b.focal_y, b.focal_z]);
                    parts.push(make_mesh_part(format!("{prefix}_t3_shard_{tag}"), bone, v, f, c_guard, mat_gold.clone(), 0.0, None, true));
                }
            }
        }
    }

    // --- Tier 4 (S 绝世神兵): Helical spirit energy ribbon + 3 orbiting astral shards + celestial crown ---
    if tier >= 4 {
        let (v, f) = build_helix_ribbon(b.y_lo, b.y_hi, b.helix_r, 1.65, 0.0, b.focal_z, 0.018);
        parts.push(make_mesh_part(format!("{prefix}_t4_helix"), bone, v, f, c_divine, mat_aura.clone(), 0.0, Some(Vec3::ONE), false));

        let (v, f) = make_torus(b.corona_r * 1.18, 0.011, 22, 6, [0.0, b.focal_y, b.focal_z], false);
        parts.push(make_mesh_part(format!("{prefix}_t4_crown_ring"), bone, v, f, c_divine, mat_aura.clone(), 0.0, None, false));

        for k in 0..3usize {
            let ang = k as f32 * (TAU / 3.0) + 0.35;
            let r = b.corona_r * 1.24;
            let pos = [r * ang.cos(), b.focal_y + 0.04 * (k as f32 - 1.0), b.focal_z + r * ang.sin()];
            let (v, f) = make_crystal(0.018, 0.068, 4, pos);
            parts.push(make_mesh_part(format!("{prefix}_t4_astral_shard_{k}"), bone, v, f, c_divine, mat_gem.clone(), 0.0, None, true));
        }
    }

    // --- Lv7+ Potential Ignited (`weapon.ignited: true`): Crimson-gold dragon flame ribbons & corona ---
    if ignited {
        let c_flame = hex_to_rgb("#FF6B2B");
        let c_flame_core = hex_to_rgb("#FFE066");
        let mat_flame = MaterialSpec::glow("wpn_ignited_flame", 1.0, 0.86, true);
        for (i, phase) in [0.0f32, PI].iter().enumerate() {
            let (v, f) = build_helix_ribbon(b.y_lo - 0.02, b.y_hi + 0.04, b.helix_r * 1.22, 1.85, *phase, b.focal_z, 0.022);
            parts.push(make_mesh_part(format!("{prefix}_ignited_flame_{i}"), bone, v, f, c_flame, mat_flame.clone(), 0.0, Some(c_flame_core), false));
        }
        let (v, f) = make_torus(b.corona_r * 1.32, 0.013, 24, 6, [0.0, b.focal_y, b.focal_z], true);
        parts.push(make_mesh_part(format!("{prefix}_ignited_corona"), bone, v, f, c_flame_core, mat_flame.clone(), 0.0, None, false));
        for k in 0..3usize {
            let ang = k as f32 * (TAU / 3.0) + 1.05;
            let r = b.corona_r * 1.38;
            let pos = [r * ang.cos(), b.y_hi - 0.08 * (k as f32), b.focal_z + r * ang.sin()];
            let (v, f) = make_crystal(0.017, 0.062, 4, pos);
            parts.push(make_mesh_part(format!("{prefix}_ignited_ember_{k}"), bone, v, f, c_flame_core, mat_gem.clone(), 0.0, None, true));
        }
    }
}
