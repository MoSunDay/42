//! Five-Tier (`戊/丁/丙/乙/甲`) Independent Material Sheen, Celestial Aura,
//! and `+10%` Equipment Burn (`燃烧`) Fiery VFX Overlay System.
//!
//! Pure functional:
//! - Preserves each equipment style's exact silhouette (`appearance_id`) while modulating
//!   surface roughness, metallic luster, and subtle emissive polish by `PaperDollTier`.
//! - Overlays tier-specific additive aura accents (`Bing` subtle jade shimmer, `Yi` purple-gold
//!   spirit runes, `Jia` golden-jade immortal halo + floating crystals).
//! - Independently overlays vivid crimson-gold flame ribbons & orbiting embers on any slot with
//!   `burn_active == true`, and removes them cleanly when burn withers after World Guild War.

use std::f32::consts::TAU;

use crate::core::ir::{make_mesh_part, MaterialSpec, MeshPart, ShaderType};
use crate::core::math3d::Vec3;
use crate::core::palette::{hex_to_rgb, mix_rgb};
use crate::core::primitives::{make_crystal, make_ribbon, make_torus, xform_verts};
use super::style_materials::apply_style_material_slots;

use super::{HeroBodyMetrics, PaperDollPieceSpec, PaperDollSlot, PaperDollTier};

/// Pure immutable descriptor of visual surface & aura parameters for each heavenly-stem grade.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TierVisualProfile {
    pub tier: PaperDollTier,
    pub label_zh: &'static str,
    pub seal_hex: &'static str,
    pub aura_primary_hex: &'static str,
    pub aura_secondary_hex: &'static str,
    pub roughness_delta: f32,
    pub metallic_scale: f32,
    pub metallic_add: f32,
    pub cloth_emissive: f32,
    pub metal_emissive: f32,
    pub desaturate_toward_ash: f32,
    pub brightness_scale: f32,
}

pub const fn tier_visual_profile(tier: PaperDollTier) -> TierVisualProfile {
    match tier {
        PaperDollTier::Wu => TierVisualProfile {
            tier,
            label_zh: "戊品",
            seal_hex: "#8E8B82",
            aura_primary_hex: "#9E9B92",
            aura_secondary_hex: "#C4BFB4",
            roughness_delta: 0.18,
            metallic_scale: 0.52,
            metallic_add: 0.0,
            cloth_emissive: 0.0,
            metal_emissive: 0.0,
            desaturate_toward_ash: 0.22,
            brightness_scale: 0.88,
        },
        PaperDollTier::Ding => TierVisualProfile {
            tier,
            label_zh: "丁品",
            seal_hex: "#5E8DB8",
            aura_primary_hex: "#78AEE0",
            aura_secondary_hex: "#CFE4F8",
            roughness_delta: 0.02,
            metallic_scale: 0.86,
            metallic_add: 0.0,
            cloth_emissive: 0.0,
            metal_emissive: 0.02,
            desaturate_toward_ash: 0.04,
            brightness_scale: 0.98,
        },
        PaperDollTier::Bing => TierVisualProfile {
            tier,
            label_zh: "丙品",
            seal_hex: "#3DA88A",
            aura_primary_hex: "#20D4A0",
            aura_secondary_hex: "#78FFE0",
            roughness_delta: -0.08,
            metallic_scale: 1.0,
            metallic_add: 0.10,
            cloth_emissive: 0.04,
            metal_emissive: 0.14,
            desaturate_toward_ash: 0.0,
            brightness_scale: 1.04,
        },
        PaperDollTier::Yi => TierVisualProfile {
            tier,
            label_zh: "乙品",
            seal_hex: "#9A5CE6",
            aura_primary_hex: "#9B38FF",
            aura_secondary_hex: "#F5B82E",
            roughness_delta: -0.14,
            metallic_scale: 1.0,
            metallic_add: 0.16,
            cloth_emissive: 0.10,
            metal_emissive: 0.26,
            desaturate_toward_ash: 0.0,
            brightness_scale: 1.08,
        },
        PaperDollTier::Jia => TierVisualProfile {
            tier,
            label_zh: "甲品",
            seal_hex: "#E6A832",
            aura_primary_hex: "#FFA814",
            aura_secondary_hex: "#22E4B8",
            roughness_delta: -0.20,
            metallic_scale: 1.0,
            metallic_add: 0.24,
            cloth_emissive: 0.16,
            metal_emissive: 0.38,
            desaturate_toward_ash: 0.0,
            brightness_scale: 1.12,
        },
    }
}

/// Pure-functional material & vertex-color surface sheen modulation for one equipped slot's meshes.
pub fn tune_slot_parts_for_tier(parts: Vec<MeshPart>, spec: &PaperDollPieceSpec) -> Vec<MeshPart> {
    let prof = tier_visual_profile(spec.grade);
    let ash = Vec3::new(0.46, 0.45, 0.43);
    let burn_tint = Vec3::new(1.0, 0.42, 0.16);

    let tuned = parts
        .into_iter()
        .map(|mut part| {
            let is_vfx = part.material.shader == ShaderType::Vfx;
            if !is_vfx {
                let is_lustrous = matches!(part.material.shader, ShaderType::Metal | ShaderType::Jade);
                part.material.roughness = (part.material.roughness + prof.roughness_delta).clamp(0.10, 0.92);
                part.material.metallic =
                    (part.material.metallic * prof.metallic_scale + if is_lustrous { prof.metallic_add } else { prof.metallic_add * 0.25 })
                        .clamp(0.0, 0.98);
                let em_add = if is_lustrous { prof.metal_emissive } else { prof.cloth_emissive };
                let burn_em = if spec.burn_active { 0.12 } else { 0.0 };
                part.material.emissive = (part.material.emissive + em_add + burn_em).clamp(0.0, 0.95);

                for c in &mut part.colors {
                    let mut col = *c;
                    if prof.desaturate_toward_ash > 0.0 {
                        let luma = col.x * 0.299 + col.y * 0.587 + col.z * 0.114;
                        let gray = mix_rgb(Vec3::new(luma, luma, luma), ash, 0.35);
                        col = mix_rgb(col, gray, prof.desaturate_toward_ash);
                    }
                    col = Vec3::new(
                        (col.x * prof.brightness_scale).clamp(0.0, 1.0),
                        (col.y * prof.brightness_scale).clamp(0.0, 1.0),
                        (col.z * prof.brightness_scale).clamp(0.0, 1.0),
                    );
                    if spec.burn_active {
                        col = mix_rgb(col, burn_tint, 0.12);
                    }
                    *c = col;
                }
            }
            part
        })
        .collect::<Vec<_>>();
    apply_style_material_slots(tuned, spec)
}

/// Build additive tier shimmer & celestial aura overlays for one slot (`Bing`+, peaking at `Jia`).
pub fn build_tier_aura_parts(spec: &PaperDollPieceSpec, m: &HeroBodyMetrics) -> Vec<MeshPart> {
    let mut parts = Vec::new();
    let prof = tier_visual_profile(spec.grade);
    let c_pri = hex_to_rgb(prof.aura_primary_hex);
    let c_sec = hex_to_rgb(prof.aura_secondary_hex);
    let tw = m.torso_width;

    match spec.grade {
        PaperDollTier::Wu | PaperDollTier::Ding => return parts,
        PaperDollTier::Bing => {
            // Subtle refined jade-cyan glimmer accents (`丙品` first tradable sheen)
            let mat = MaterialSpec::glow("eq_tier_bing_glow", 0.44, 0.88, true);
            match spec.slot {
                PaperDollSlot::Armor => {
                    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                        let (v, f) = make_ribbon(
                            &[
                                Vec3::new(side * 0.14 * tw, 0.24, -0.06),
                                Vec3::new(side * 0.21 * tw, 0.34, -0.04),
                                Vec3::new(side * 0.18 * tw, 0.44, -0.02),
                            ],
                            &[0.004, 0.010, 0.003],
                            0.003,
                            5,
                        );
                        parts.push(make_mesh_part(format!("eq_tier_bing_wisp_{tag}"), "torso", v, f, c_pri, mat.clone(), 0.0, Some(c_sec), false));
                    }
                }
                PaperDollSlot::Weapon => {
                    let (v, f) = make_torus(0.056, 0.008, 16, 6, [0.0, 0.34, 0.0], false);
                    parts.push(make_mesh_part("eq_tier_bing_weapon_ring", "weapon_r", v, f, c_pri, mat, 0.0, None, false));
                }
                _ => {}
            }
        }
        PaperDollTier::Yi => {
            // Radiant royal-purple & gold floating rune rings & twin orbiting spirit crystals (`乙品`)
            let mat_pri = MaterialSpec::glow("eq_tier_yi_pri", 0.46, 0.90, true);
            let mat_sec = MaterialSpec::glow("eq_tier_yi_sec", 0.50, 0.92, true);
            match spec.slot {
                PaperDollSlot::Armor => {
                    let (v, f) = make_torus(0.24 * tw, 0.010, 28, 6, [0.0; 3], true);
                    let v = xform_verts(v, [0.0, 0.25, -0.145], [0.0; 3], [1.0; 3]);
                    parts.push(make_mesh_part("eq_tier_yi_back_ring", "torso", v, f, c_pri, mat_pri.clone(), 0.0, None, false));
                    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                        let (v, f) = make_crystal(0.018, 0.058, 6, [0.0; 3]);
                        let v = xform_verts(v, [side * 0.235 * tw, 0.345, -0.09], [0.0, 0.0, side * -18.0], [1.0; 3]);
                        parts.push(make_mesh_part(format!("eq_tier_yi_rune_{tag}"), "torso", v, f, c_sec, mat_sec.clone(), 0.0, None, false));
                    }
                }
                PaperDollSlot::Weapon => {
                    let (v, f) = make_torus(0.072, 0.009, 18, 6, [0.0, 0.42, 0.0], false);
                    parts.push(make_mesh_part("eq_tier_yi_weapon_ring", "weapon_r", v, f, c_pri, mat_pri, 0.0, None, false));
                    let (v, f) = make_crystal(0.014, 0.048, 6, [0.0, 0.56, 0.0]);
                    parts.push(make_mesh_part("eq_tier_yi_weapon_spark", "weapon_r", v, f, c_sec, mat_sec, 0.0, None, false));
                }
                PaperDollSlot::Boots => {
                    let (v, f) = make_torus(0.25, 0.009, 26, 6, [0.0, 0.035, 0.0], false);
                    parts.push(make_mesh_part("eq_tier_yi_step_ring", "root", v, f, c_pri, mat_pri, 0.0, None, false));
                }
                _ => {}
            }
        }
        PaperDollTier::Jia => {
            // Supreme golden-jade immortal dorsal halo (`仙品金轮`), 4 floating jade-gold crystals,
            // radiant weapon halo, and celestial lotus foot aura (`甲品`)
            let mat_gold = MaterialSpec::glow("eq_tier_jia_gold", 0.52, 0.92, true);
            let mat_jade = MaterialSpec::glow("eq_tier_jia_jade", 0.48, 0.90, true);
            match spec.slot {
                PaperDollSlot::Armor => {
                    // Slender filigree golden-jade celestial dorsal halo + flowing silk-gold wrap threads (绕身金缕)
                    let (v, f) = make_torus(0.32 * tw, 0.009, 32, 8, [0.0; 3], true);
                    let v = xform_verts(v, [0.0, 0.28, -0.165], [0.0; 3], [1.0; 3]);
                    parts.push(make_mesh_part("eq_tier_jia_halo_outer", "torso", v, f, c_pri, mat_gold.clone(), 0.0, None, false));
                    let (v, f) = make_torus(0.245 * tw, 0.0055, 28, 6, [0.0; 3], true);
                    let v = xform_verts(v, [0.0, 0.28, -0.158], [0.0; 3], [1.0; 3]);
                    parts.push(make_mesh_part("eq_tier_jia_halo_inner", "torso", v, f, c_sec, mat_jade.clone(), 0.0, None, false));
                    for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                        let (v, f) = make_ribbon(
                            &[
                                Vec3::new(side * 0.24 * tw, 0.06, 0.14),
                                Vec3::new(side * 0.30 * tw, 0.24, -0.02),
                                Vec3::new(side * 0.22 * tw, 0.42, -0.16),
                                Vec3::new(0.0, 0.50, -0.18),
                            ],
                            &[0.005, 0.015, 0.012, 0.004],
                            0.004,
                            7,
                        );
                        parts.push(make_mesh_part(format!("eq_tier_jia_gold_silk_{tag}"), "torso", v, f, c_pri, mat_gold.clone(), 0.0, Some(c_sec), false));
                    }
                    // 4 cardinal floating immortal rune crystals orbiting halo
                    for idx in 0..4 {
                        let a = (idx as f32) * (TAU / 4.0) + TAU / 8.0;
                        let px = a.cos() * 0.355 * tw;
                        let py = 0.28 + a.sin() * 0.355 * tw;
                        let (v, f) = make_crystal(0.020, 0.072, 6, [0.0; 3]);
                        let v = xform_verts(v, [px, py, -0.160], [0.0, 0.0, -a.to_degrees() + 90.0], [1.0; 3]);
                        let col = if idx % 2 == 0 { c_pri } else { c_sec };
                        let mat = if idx % 2 == 0 { mat_gold.clone() } else { mat_jade.clone() };
                        parts.push(make_mesh_part(format!("eq_tier_jia_crystal_{idx}"), "torso", v, f, col, mat, 0.0, None, false));
                    }
                }
                PaperDollSlot::Helmet => {
                    // Dorsal vertical Xianxia nimbus behind cranium (never floats like a ring above hats!)
                    let (v, f) = make_torus(0.185 * m.head_scale, 0.0065 * m.head_scale, 26, 6, [0.0, 0.21 * m.head_scale, -0.175 * m.head_scale], true);
                    parts.push(make_mesh_part("eq_tier_jia_crown_halo", "head", v, f, c_pri, mat_gold, 0.0, None, false));
                }
                PaperDollSlot::Weapon => {
                    let (v, f) = make_torus(0.048, 0.005, 18, 6, [0.0, 0.36, 0.0], false);
                    parts.push(make_mesh_part("eq_tier_jia_weapon_halo", "weapon_r", v, f, c_pri, mat_gold.clone(), 0.0, None, false));
                    let (v, f) = make_ribbon(
                        &[
                            Vec3::new(0.028, 0.14, 0.020),
                            Vec3::new(-0.038, 0.36, -0.024),
                            Vec3::new(0.034, 0.60, 0.022),
                            Vec3::new(0.0, 0.84, 0.0),
                        ],
                        &[0.006, 0.015, 0.011, 0.003],
                        0.004,
                        7,
                    );
                    parts.push(make_mesh_part("eq_tier_jia_weapon_stream", "weapon_r", v, f, c_sec, mat_jade, 0.0, Some(c_pri), false));
                    let (v, f) = make_crystal(0.014, 0.056, 6, [0.0, 0.86, 0.0]);
                    parts.push(make_mesh_part("eq_tier_jia_weapon_star", "weapon_r", v, f, c_pri, mat_gold, 0.0, None, false));
                }
                PaperDollSlot::Boots => {
                    let (v, f) = make_torus(0.32, 0.012, 32, 6, [0.0, 0.032, 0.0], false);
                    parts.push(make_mesh_part("eq_tier_jia_foot_halo", "root", v, f, c_pri, mat_gold.clone(), 0.0, None, false));
                    let (v, f) = make_torus(0.24, 0.008, 24, 6, [0.0, 0.045, 0.0], false);
                    parts.push(make_mesh_part("eq_tier_jia_foot_inner", "root", v, f, c_sec, mat_jade, 0.0, None, false));
                }
                _ => {}
            }
        }
    }

    parts
}

/// Build independent `+10%` Equipment Burn (`燃烧`) crimson-gold flame & ember VFX overlays.
/// Returns an empty `Vec` whenever `spec.burn_active == false` (e.g., after World Guild War withering!).
pub fn build_burn_vfx_parts(spec: &PaperDollPieceSpec, m: &HeroBodyMetrics) -> Vec<MeshPart> {
    if !spec.burn_active {
        return Vec::new();
    }
    let mut parts = Vec::new();
    let tw = m.torso_width;
    let c_fire = hex_to_rgb("#E82608");
    let c_gold = hex_to_rgb("#FF9214");
    let mat_fire = MaterialSpec::glow("eq_burn_flame", 0.48, 0.92, true);
    let mat_ember = MaterialSpec::glow("eq_burn_ember", 0.62, 0.94, true);

    match spec.slot {
        PaperDollSlot::Armor => {
            // Swirling twin phoenix-flame ribbons ascending from shoulders + orbiting crimson embers
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_ribbon(
                    &[
                        Vec3::new(side * 0.15 * tw, 0.14, -0.15),
                        Vec3::new(side * 0.24 * tw, 0.30, -0.18),
                        Vec3::new(side * 0.28 * tw, 0.46, -0.20),
                        Vec3::new(side * 0.20 * tw, 0.58, -0.19),
                    ],
                    &[0.018, 0.040, 0.032, 0.008],
                    0.008,
                    6,
                );
                parts.push(make_mesh_part(
                    format!("eq_burn_armor_flame_{tag}"),
                    "torso",
                    v,
                    f,
                    c_fire,
                    mat_fire.clone(),
                    0.0,
                    Some(c_gold),
                    false,
                ));
                let (v, f) = make_crystal(0.022, 0.085, 6, [0.0; 3]);
                let v = xform_verts(v, [side * 0.26 * tw, 0.44, 0.02], [0.0, 0.0, side * -22.0], [1.0; 3]);
                parts.push(make_mesh_part(format!("eq_burn_armor_ember_{tag}"), "torso", v, f, c_gold, mat_ember.clone(), 0.0, None, false));
            }
            let (v, f) = make_torus(0.36 * tw, 0.016, 30, 6, [0.0; 3], false);
            let v = xform_verts(v, [0.0, 0.05, 0.0], [0.0; 3], [1.0; 3]);
            parts.push(make_mesh_part("eq_burn_armor_ground_ring", "root", v, f, c_fire, mat_fire, 0.0, None, false));
        }
        PaperDollSlot::Weapon => {
            // Blazing spiral flame tongue wrapping weapon + 2 flying ember shards
            let (v, f) = make_ribbon(
                &[
                    Vec3::new(0.024, 0.16, 0.022),
                    Vec3::new(-0.032, 0.38, -0.024),
                    Vec3::new(0.030, 0.60, 0.022),
                    Vec3::new(0.0, 0.82, 0.0),
                ],
                &[0.012, 0.024, 0.020, 0.006],
                0.005,
                6,
            );
            parts.push(make_mesh_part("eq_burn_weapon_flame", "weapon_r", v, f, c_fire, mat_fire, 0.0, Some(c_gold), false));
            for &(dx, dy, tag) in &[(-0.042f32, 0.44, "a"), (0.042, 0.64, "b")] {
                let (v, f) = make_crystal(0.013, 0.048, 6, [dx, dy, 0.0]);
                parts.push(make_mesh_part(format!("eq_burn_weapon_ember_{tag}"), "weapon_r", v, f, c_gold, mat_ember.clone(), 0.0, None, false));
            }
        }
        PaperDollSlot::Helmet => {
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_crystal(0.020 * m.head_scale, 0.088 * m.head_scale, 6, [0.0; 3]);
                let v = xform_verts(v, [side * 0.17 * m.head_scale, 0.24 * m.head_scale, -0.175 * m.head_scale], [0.0, 0.0, side * -22.0], [1.0; 3]);
                parts.push(make_mesh_part(format!("eq_burn_helm_flame_{tag}"), "head", v, f, c_fire, mat_fire.clone(), 0.0, Some(c_gold), false));
            }
        }
        PaperDollSlot::Belt => {
            let (v, f) = make_crystal(0.018, 0.052, 6, [0.0, 0.042, 0.118 * tw]);
            parts.push(make_mesh_part("eq_burn_belt_ring", "pelvis", v, f, c_fire, mat_fire, 0.0, Some(c_gold), false));
        }
        PaperDollSlot::Boots => {
            for &(bone, tag) in &[("shin_l", "l"), ("shin_r", "r")] {
                let (v, f) = make_torus(0.095, 0.012, 18, 6, [0.0, -0.18, 0.0], false);
                parts.push(make_mesh_part(format!("eq_burn_boots_flame_{tag}"), bone, v, f, c_fire, mat_fire.clone(), 0.0, None, false));
            }
        }
        PaperDollSlot::Necklace => {
            let (v, f) = make_crystal(0.018, 0.062, 6, [0.0, 0.25, 0.14]);
            parts.push(make_mesh_part("eq_burn_neck_orb", "torso", v, f, c_gold, mat_ember, 0.0, None, false));
        }
    }

    parts
}
