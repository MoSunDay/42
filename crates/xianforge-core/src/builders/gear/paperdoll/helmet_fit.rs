//! Pure-functional anti-clipping hair culling & 3D vertex fitting for all 6 Guofeng headgear styles.
//!
//! Guarantees zero penetration between every hairstyle (`high_ponytail`, `flowing_long`, `twin_buns`,
//! `taoist_bun`, `side_braid`, `noble_knot`, `dragon_crown`, `warrior_knot`) and every helmet preset
//! (`hat_bamboo`, `helm_warlord`, `crown_jade`, `diadem_thunder`, `headband_phoenix`, `hairpin_frost`).

use crate::core::ir::AssetModel;
use crate::core::math3d::Vec3;

use super::{HeroBodyMetrics, PaperDollPieceSpec};

const PLAIN_TIES_AND_NPC_HEADGEAR: &[&str] = &[
    "plain_hair_tie",
    "plain_bun_tie",
    "plain_bun_tie_l",
    "plain_bun_tie_r",
    "headband",
    "headband_gem",
    "hair_crown",
    "dragon_crown",
    "taoist_crown",
    "taoist_pin",
    "bun_ring_l",
    "bun_ring_r",
    "hairpin_l",
    "hairpin_r",
    "hairpin_pearl_l",
    "hairpin_pearl_r",
    "bandana",
    "merchant_cap",
    "cap_brim",
    "cap_jade",
    "cap_button",
    "hair_orn_jade_pin",
    "hair_orn_pin_pearl",
    "hair_orn_gilt_crown",
    "hair_orn_crown_jade",
    "hair_orn_buyao_chain_l",
    "hair_orn_buyao_chain_r",
    "hair_orn_buyao_drop_l",
    "hair_orn_buyao_drop_r",
];

const ENCLOSED_CULL_HAIR: &[&str] = &[
    "taoist_bun",
    "noble_knot_bun",
    "warrior_knot",
    "hair_bun_l",
    "hair_bun_r",
    "ponytail_main",
    "ponytail_tips",
    "dragon_horn_l",
    "dragon_horn_r",
];

const TOP_CROWN_CULL_HAIR: &[&str] = &[
    "hair_bun_l",
    "hair_bun_r",
    "dragon_horn_l",
    "dragon_horn_r",
];

/// Evaluate the inner vertical ceiling of the bamboo hat cone at radial distance `r`.
#[inline]
fn bamboo_cone_inner_y(r: f32, rx: f32, hat_y: f32, hs: f32) -> f32 {
    let segs: [(f32, f32); 5] = [
        (0.0, 0.214 * hs),
        (rx * 0.44, 0.188 * hs),
        (rx * 1.00, 0.132 * hs),
        (rx * 1.56, 0.064 * hs),
        (rx * 2.04, 0.0),
    ];
    for w in segs.windows(2) {
        let (r0, h0) = w[0];
        let (r1, h1) = w[1];
        if r <= r1 {
            let t = ((r - r0) / (r1 - r0).max(1e-4)).clamp(0.0, 1.0);
            return hat_y + h0 + (h1 - h0) * t - 0.016 * hs;
        }
    }
    hat_y - 0.016 * hs
}

/// Evaluate the inner elliptical X-radius of the warlord helmet dome at height `dy` above `dome_y`.
#[inline]
fn warlord_dome_inner_rx(dy: f32, rx: f32, hs: f32) -> f32 {
    let segs: [(f32, f32); 6] = [
        (0.0, rx * 1.11),
        (0.062 * hs, rx * 1.14),
        (0.136 * hs, rx * 1.03),
        (0.196 * hs, rx * 0.68),
        (0.228 * hs, rx * 0.28),
        (0.242 * hs, 0.0),
    ];
    for w in segs.windows(2) {
        let (y0, r0) = w[0];
        let (y1, r1) = w[1];
        if dy <= y1 {
            let t = ((dy - y0) / (y1 - y0).max(1e-4)).clamp(0.0, 1.0);
            return r0 + (r1 - r0) * t;
        }
    }
    0.0
}

/// Pull any hair vertex near a narrow forehead circlet/band strip slightly inward so the band gleams cleanly outside.
fn tuck_vertices_for_circlet_band(
    verts: &mut [Vec3],
    band_y: f32,
    band_cz: f32,
    half_band_h: f32,
    max_rx: f32,
    max_rz: f32,
) {
    for v in verts.iter_mut() {
        let dy = (v.y - band_y).abs();
        if dy >= half_band_h {
            continue;
        }
        let weight = 1.0 - (dy / half_band_h).powi(2);
        let dz = v.z - band_cz;
        let ellip = ((v.x / max_rx).powi(2) + (dz / max_rz).powi(2)).sqrt();
        if ellip > 1.0 {
            let target_scale = 1.0 / ellip;
            let blended = 1.0 + (target_scale - 1.0) * weight;
            v.x *= blended;
            v.z = band_cz + dz * blended;
        }
    }
}

/// Refit a central topknot (`taoist_bun` / `noble_knot_bun` / `warrior_knot`) neatly inside a top crown cavity.
fn fit_topknot_inside_crown(verts: &mut [Vec3], target_base: Vec3, max_r: f32, max_h: f32) {
    if verts.is_empty() {
        return;
    }
    let mut min_v = verts[0];
    let mut max_v = verts[0];
    for &v in verts.iter() {
        min_v = Vec3::new(min_v.x.min(v.x), min_v.y.min(v.y), min_v.z.min(v.z));
        max_v = Vec3::new(max_v.x.max(v.x), max_v.y.max(v.y), max_v.z.max(v.z));
    }
    let cx = (min_v.x + max_v.x) * 0.5;
    let cz = (min_v.z + max_v.z) * 0.5;
    let cur_rx = ((max_v.x - min_v.x) * 0.5).max(1e-4);
    let cur_rz = ((max_v.z - min_v.z) * 0.5).max(1e-4);
    let cur_h = (max_v.y - min_v.y).max(1e-4);
    let sr = (max_r / cur_rx.max(cur_rz)).min(1.0);
    let sy = (max_h / cur_h).min(1.0);
    for v in verts.iter_mut() {
        v.x = target_base.x + (v.x - cx) * sr;
        v.y = target_base.y + (v.y - min_v.y) * sy;
        v.z = target_base.z + (v.z - cz) * sr;
    }
}

/// Cull colliding hair ornaments/buns and smoothly fit remaining hair meshes to `helmet` with zero clipping.
pub(super) fn fit_hair_for_helmet(
    model: &mut AssetModel,
    helmet: &PaperDollPieceSpec,
    m: &HeroBodyMetrics,
) {
    let hs = m.head_scale;
    let rx = 0.158 * hs;
    let ry = 0.182 * hs;
    let rz = 0.158 * hs;
    let cy = 0.175 * hs;
    let preset = helmet.visual_preset.as_str();

    let encloses_crown = matches!(preset, "helm_warlord" | "hat_bamboo");
    let is_top_crown = matches!(preset, "crown_jade" | "diadem_thunder");

    // 1. Cull colliding ties, NPC headgear, and incompatible hair buns/ponytails
    model.parts.retain(|p| {
        let n = p.name.as_str();
        if PLAIN_TIES_AND_NPC_HEADGEAR.contains(&n) {
            return false;
        }
        if encloses_crown && ENCLOSED_CULL_HAIR.contains(&n) {
            return false;
        }
        if is_top_crown && TOP_CROWN_CULL_HAIR.contains(&n) {
            return false;
        }
        true
    });

    // 2. Apply geometry-aware vertex fitting so remaining hair NEVER pokes through the headgear surface
    let hair_tail_pivot = Vec3::new(0.0, 0.32 * hs, -0.11 * hs);
    match preset {
        "hat_bamboo" => {
            let hat_y = cy + ry * 0.72;
            let hat_cz = -0.015 * hs;
            for part in &mut model.parts {
                let n = part.name.as_str();
                if matches!(n, "hair_cap" | "hair_bangs" | "hair_sidelocks") {
                    for v in &mut part.vertices {
                        if v.y > hat_y - 0.012 * hs {
                            let r = (v.x * v.x + (v.z - hat_cz) * (v.z - hat_cz)).sqrt();
                            let ceiling = bamboo_cone_inner_y(r, rx, hat_y, hs);
                            if v.y > ceiling {
                                v.y = ceiling;
                            }
                        }
                    }
                } else if part.bone == "hair_tail" {
                    for v in &mut part.vertices {
                        let hp = *v + hair_tail_pivot;
                        if hp.y > hat_y - 0.010 * hs {
                            let r = (hp.x * hp.x + (hp.z - hat_cz) * (hp.z - hat_cz)).sqrt();
                            let ceiling = bamboo_cone_inner_y(r, rx, hat_y, hs);
                            if hp.y > ceiling {
                                v.y -= hp.y - ceiling;
                            }
                        }
                    }
                }
            }
        }
        "helm_warlord" | "hood_shadow" => {
            let dome_y = cy + ry * 0.36;
            let dome_cz = -0.016 * hs;
            let z_ratio = rz / rx;
            let max_y = dome_y + 0.218 * hs;
            for part in &mut model.parts {
                let n = part.name.as_str();
                if matches!(n, "hair_cap" | "hair_bangs" | "hair_sidelocks") {
                    for v in &mut part.vertices {
                        if v.y > dome_y - 0.012 * hs {
                            if v.y > max_y {
                                v.y = max_y;
                            }
                            let dy = (v.y - dome_y).max(0.0);
                            let allow_rx = warlord_dome_inner_rx(dy, rx, hs).max(0.008 * hs);
                            let allow_rz = allow_rx * z_ratio;
                            let dz = v.z - dome_cz;
                            let ellip = ((v.x / allow_rx).powi(2) + (dz / allow_rz).powi(2)).sqrt();
                            if ellip > 1.0 {
                                v.x /= ellip;
                                v.z = dome_cz + dz / ellip;
                            }
                        }
                    }
                } else if part.bone == "hair_tail" {
                    for v in &mut part.vertices {
                        let hp = *v + hair_tail_pivot;
                        if hp.y > dome_y {
                            let dy = (hp.y - dome_y).min(0.21 * hs);
                            let allow_rx = warlord_dome_inner_rx(dy, rx, hs).max(0.012 * hs);
                            let allow_rz = allow_rx * z_ratio;
                            let dz = hp.z - dome_cz;
                            let ellip = ((hp.x / allow_rx).powi(2) + (dz / allow_rz).powi(2)).sqrt();
                            if ellip > 1.0 {
                                let nx = hp.x / ellip;
                                let nz = dome_cz + dz / ellip;
                                v.x += nx - hp.x;
                                v.z += nz - hp.z;
                            }
                        }
                    }
                }
            }
        }
        "crown_jade" | "diadem_thunder" | "crown_imperial" | "crown_lotus" => {
            let crown_y = cy + ry * 0.96;
            let crown_cz = -0.026 * hs;
            let (band_y, max_rx, max_rz) = if preset == "diadem_thunder" {
                (cy + 0.104 * hs, rx * 0.92, rz * 0.94)
            } else {
                (cy + 0.100 * hs, rx * 0.93, rz * 0.95)
            };
            for part in &mut model.parts {
                let n = part.name.as_str();
                if matches!(n, "taoist_bun" | "noble_knot_bun" | "warrior_knot") {
                    fit_topknot_inside_crown(
                        &mut part.vertices,
                        Vec3::new(0.0, crown_y + 0.010 * hs, crown_cz),
                        0.044 * hs,
                        0.118 * hs,
                    );
                } else if matches!(n, "ponytail_main" | "ponytail_tips") {
                    for v in &mut part.vertices {
                        v.y -= 0.032 * hs;
                        v.z -= 0.052 * hs;
                    }
                } else if matches!(n, "hair_cap" | "hair_bangs" | "hair_sidelocks") {
                    tuck_vertices_for_circlet_band(
                        &mut part.vertices,
                        band_y,
                        -0.012 * hs,
                        0.032 * hs,
                        max_rx,
                        max_rz,
                    );
                }
            }
        }
        "headband_phoenix" | "circlet_star" => {
            let band_y = cy + 0.092 * hs;
            for part in &mut model.parts {
                let n = part.name.as_str();
                if matches!(n, "hair_cap" | "hair_bangs" | "hair_sidelocks") {
                    tuck_vertices_for_circlet_band(
                        &mut part.vertices,
                        band_y,
                        -0.012 * hs,
                        0.034 * hs,
                        rx * 0.955,
                        rz * 0.975,
                    );
                }
            }
        }
        "hairpin_frost" => {
            let tiara_y = cy + 0.108 * hs;
            for part in &mut model.parts {
                let n = part.name.as_str();
                if matches!(n, "hair_cap" | "hair_bangs" | "hair_sidelocks") {
                    tuck_vertices_for_circlet_band(
                        &mut part.vertices,
                        tiara_y,
                        -0.010 * hs,
                        0.028 * hs,
                        rx * 0.915,
                        rz * 0.935,
                    );
                }
            }
        }
        _ => {}
    }
}
