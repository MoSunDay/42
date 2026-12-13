//! Natural Hair Silhouette Builder for Plain-Robe Heroes (`素白中衣` base body).
//!
//! Preserves each hero's sculpted cranium hair, parted bangs, cheek sidelocks, ponytail / twin buns /
//! back hair / innate dragon horns, tied ONLY with a simple plain cloth cord (ZERO metallic crowns,
//! jeweled hairpins, or helmets until a Helmet equipment piece is worn).

use std::collections::BTreeMap;

use crate::core::data::Value;
use crate::core::ir::{make_mesh_part, AssetModel, MaterialSpec};
use crate::core::math3d::Vec3;
use crate::core::palette::{hex_to_rgb, mix_rgb};
use crate::core::primitives::{make_sphere, make_torus, make_tube};

type HairSweep = ([f32; 3], [f32; 3], [f32; 3], [f32; 3]);

pub fn build_plain_natural_hair(
    model: &mut AssetModel,
    head_c: [f32; 3],
    head_r: [f32; 3],
    palette: &BTreeMap<String, String>,
    appearance: &Value,
) {
    let [rx, ry, rz] = head_r;
    let [cx, cy, cz] = head_c;
    let c_hair = hex_to_rgb(palette.get("hair").map(|s| s.as_str()).unwrap_or("#262130"));
    let c_hair_hi = mix_rgb(c_hair, Vec3::ONE, 0.16);
    let c_cord = hex_to_rgb("#CFC8BA");
    let mat_hair = MaterialSpec::hair("hair");
    let mat_cord = MaterialSpec::cloth("hair_cord");
    let hair_style = appearance.get_str("hair_style", "high_ponytail").to_lowercase();

    // 1. Cranium Hair Cap
    let (v, f) = make_sphere(rx * 1.07, ry * 1.04, rz * 1.11, 16, 24, [cx, cy + 0.022, cz - 0.032]);
    model.add_part(make_mesh_part("hair_cap", "head", v, f, c_hair, mat_hair.clone(), 0.18, Some(c_hair_hi), false));

    // 2. Forehead Parted Sweeps (clean above brows)
    if hair_style == "taoist_bun" {
        let (v, f) = make_sphere(rx * 0.96, ry * 0.38, rz * 0.98, 12, 20, [cx, cy + ry * 0.72, cz - 0.018]);
        model.add_part(make_mesh_part("elder_hairline", "head", v, f, c_hair, mat_hair.clone(), 0.0, Some(c_hair_hi), false));
        for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
            let (v, f) = make_tube(
                &[
                    Vec3::new(cx + side * rx * 0.80, cy + 0.11, cz + 0.035),
                    Vec3::new(cx + side * rx * 0.90, cy - 0.05, cz + 0.042),
                    Vec3::new(cx + side * rx * 0.80, cy - 0.19, cz + 0.018),
                ],
                &[0.028, 0.022, 0.008],
                10,
                4,
                0.55,
                true,
            );
            model.add_part(make_mesh_part(format!("elder_temple_{tag}"), "head", v, f, c_hair, mat_hair.clone(), 0.0, None, false));
        }
    } else if matches!(hair_style.as_str(), "twin_buns" | "flowing_long") {
        for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
            let (v, f) = make_tube(
                &[
                    Vec3::new(cx + side * 0.015, cy + ry * 0.92, cz + rz * 0.42),
                    Vec3::new(cx + side * rx * 0.56, cy + ry * 0.64, cz + rz * 0.86),
                    Vec3::new(cx + side * rx * 0.96, cy + ry * 0.18, cz + rz * 0.52),
                ],
                &[0.044, 0.052, 0.022],
                10,
                4,
                0.42,
                true,
            );
            model.add_part(make_mesh_part(format!("fairy_sweep_{tag}"), "head", v, f, c_hair, mat_hair.clone(), 0.0, Some(c_hair_hi), false));
            let (v, f) = make_tube(
                &[
                    Vec3::new(cx + side * 0.012, cy + ry * 0.88, cz + rz * 0.55),
                    Vec3::new(cx + side * 0.048, cy + ry * 0.64, cz + rz * 0.96),
                    Vec3::new(cx + side * 0.068, cy + ry * 0.42, cz + rz * 0.96),
                ],
                &[0.028, 0.024, 0.006],
                8,
                3,
                0.35,
                true,
            );
            model.add_part(make_mesh_part(format!("fairy_wisp_{tag}"), "head", v, f, c_hair, mat_hair.clone(), 0.0, Some(c_hair_hi), false));
        }
    } else {
        let sweeps: &[HairSweep] = &[
            ([0.045, ry * 0.92, rz * 0.40], [-0.025, ry * 0.72, rz * 0.90], [-rx * 0.82, ry * 0.30, rz * 0.68], [0.046, 0.052, 0.020]),
            ([0.045, ry * 0.90, rz * 0.42], [rx * 0.56, ry * 0.66, rz * 0.84], [rx * 0.95, ry * 0.22, rz * 0.52], [0.042, 0.048, 0.020]),
            ([0.020, ry * 0.86, rz * 0.56], [-0.045, ry * 0.62, rz * 0.96], [-0.085, ry * 0.40, rz * 0.94], [0.030, 0.024, 0.006]),
            ([0.055, ry * 0.84, rz * 0.56], [0.088, ry * 0.60, rz * 0.93], [0.115, ry * 0.38, rz * 0.86], [0.026, 0.022, 0.006]),
        ];
        for (idx, (p0, p1, p2, rad)) in sweeps.iter().enumerate() {
            let (v, f) = make_tube(
                &[
                    Vec3::new(cx + p0[0], cy + p0[1], cz + p0[2]),
                    Vec3::new(cx + p1[0], cy + p1[1], cz + p1[2]),
                    Vec3::new(cx + p2[0], cy + p2[1], cz + p2[2]),
                ],
                rad,
                10,
                4,
                0.40,
                true,
            );
            model.add_part(make_mesh_part(format!("hero_sweep_{idx}"), "head", v, f, c_hair, mat_hair.clone(), 0.0, Some(c_hair_hi), false));
        }
    }

    // 3. Natural Cheek-Hugging Side Locks
    if matches!(
        hair_style.as_str(),
        "high_ponytail" | "twin_buns" | "dragon_crown" | "flowing_long" | "side_braid" | "noble_knot"
    ) {
        let lock_len = if matches!(hair_style.as_str(), "twin_buns" | "flowing_long") {
            0.27
        } else if hair_style == "side_braid" {
            0.23
        } else {
            0.19
        };
        for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
            let (v, f) = make_tube(
                &[
                    Vec3::new(cx + side * rx * 0.90, cy + 0.06, cz + 0.052),
                    Vec3::new(cx + side * rx * 0.92, cy - lock_len * 0.46, cz + 0.068),
                    Vec3::new(cx + side * rx * 0.72, cy - lock_len, cz + 0.056),
                ],
                &[0.032, 0.025, 0.006],
                10,
                4,
                0.50,
                true,
            );
            model.add_part(make_mesh_part(format!("hair_sidelock_{tag}"), "head", v, f, c_hair, mat_hair.clone(), 0.0, Some(c_hair_hi), false));
        }
    }

    // 4. Natural Back Hair + Simple Plain Cloth Tie (ZERO gold crowns / ornate hairpins!)
    match hair_style.as_str() {
        "high_ponytail" => {
            let (v, f) = make_torus(0.044, 0.008, 16, 6, [cx, cy + ry * 0.95, cz - 0.060], false);
            model.add_part(make_mesh_part("plain_hair_tie", "head", v, f, c_cord, mat_cord, 0.0, None, false));
            let (v, f) = make_tube(
                &[Vec3::ZERO, Vec3::new(0.0, 0.09, -0.08), Vec3::new(0.0, -0.08, -0.20), Vec3::new(0.0, -0.34, -0.24)],
                &[0.052, 0.072, 0.054, 0.010],
                12,
                5,
                0.75,
                true,
            );
            model.add_part(make_mesh_part("ponytail_main", "hair_tail", v, f, c_hair, mat_hair, 0.22, Some(c_hair_hi), false));
        }
        "twin_buns" => {
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (bx, by, bz) = (cx + side * rx * 0.84, cy + ry * 0.85, cz - 0.015);
                let (v, f) = make_sphere(0.068, 0.068, 0.064, 12, 16, [bx, by, bz]);
                model.add_part(make_mesh_part(format!("hair_bun_{tag}"), "head", v, f, c_hair, mat_hair.clone(), 0.0, Some(c_hair_hi), false));
                let (v, f) = make_torus(0.050, 0.008, 14, 6, [bx - side * 0.015, by - 0.022, bz], false);
                model.add_part(make_mesh_part(format!("plain_bun_tie_{tag}"), "head", v, f, c_cord, mat_cord.clone(), 0.0, None, false));
            }
            let (v, f) = make_tube(&[Vec3::new(0.0, -0.04, -0.02), Vec3::new(0.0, -0.22, -0.10), Vec3::new(0.0, -0.46, -0.14)], &[0.115, 0.135, 0.075], 12, 4, 0.30, true);
            model.add_part(make_mesh_part("hair_back_long", "hair_tail", v, f, c_hair, mat_hair, 0.22, Some(c_hair_hi), false));
        }
        "dragon_crown" => {
            let horn_col = hex_to_rgb(palette.get("weapon_glow").map(|s| s.as_str()).unwrap_or("#79C5EC"));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_tube(
                    &[
                        Vec3::new(cx + side * 0.082, cy + ry * 0.76, cz + 0.03),
                        Vec3::new(cx + side * 0.145, cy + ry * 1.08, cz - 0.02),
                        Vec3::new(cx + side * 0.195, cy + ry * 1.30, cz - 0.09),
                    ],
                    &[0.022, 0.015, 0.005],
                    10,
                    4,
                    1.0,
                    true,
                );
                model.add_part(make_mesh_part(format!("dragon_horn_{tag}"), "head", v, f, horn_col, MaterialSpec::jade("dragon_horn", 0.22), 0.0, None, false));
            }
            let (v, f) = make_tube(&[Vec3::new(0.0, -0.03, -0.02), Vec3::new(0.0, -0.22, -0.12), Vec3::new(0.0, -0.44, -0.17)], &[0.105, 0.122, 0.052], 12, 4, 0.36, true);
            model.add_part(make_mesh_part("hair_back_dragon", "hair_tail", v, f, c_hair, mat_hair, 0.22, Some(c_hair_hi), false));
        }
        "flowing_long" => {
            // Soft plain cloth hair-ribbon at mid-crown + voluminous cascading Guofeng back hair
            let (v, f) = make_torus(0.048, 0.007, 16, 6, [cx, cy + ry * 0.56, cz - rz * 0.88], false);
            model.add_part(make_mesh_part("plain_hair_tie", "head", v, f, c_cord, mat_cord, 0.0, None, false));
            let (v, f) = make_tube(
                &[
                    Vec3::new(0.0, 0.02, -0.02),
                    Vec3::new(0.0, -0.18, -0.09),
                    Vec3::new(0.0, -0.42, -0.13),
                    Vec3::new(0.0, -0.62, -0.15),
                ],
                &[0.128, 0.150, 0.132, 0.072],
                14,
                5,
                0.30,
                true,
            );
            model.add_part(make_mesh_part("hair_flowing_long_main", "hair_tail", v, f, c_hair, mat_hair.clone(), 0.22, Some(c_hair_hi), false));
            for &(side, tag) in &[(-1.0f32, "r"), (1.0f32, "l")] {
                let (v, f) = make_tube(
                    &[
                        Vec3::new(side * 0.075, -0.04, -0.03),
                        Vec3::new(side * 0.125, -0.24, -0.07),
                        Vec3::new(side * 0.130, -0.48, -0.09),
                    ],
                    &[0.048, 0.044, 0.018],
                    10,
                    4,
                    0.45,
                    true,
                );
                model.add_part(make_mesh_part(format!("hair_flowing_side_{tag}"), "hair_tail", v, f, c_hair, mat_hair.clone(), 0.16, Some(c_hair_hi), false));
            }
        }
        "side_braid" => {
            // Swept back crown + sculpted side-draped braided plait over left shoulder
            let (v, f) = make_tube(
                &[
                    Vec3::new(0.0, -0.03, -0.03),
                    Vec3::new(0.06, -0.18, -0.07),
                    Vec3::new(0.12, -0.34, 0.02),
                ],
                &[0.088, 0.066, 0.028],
                10,
                4,
                0.55,
                true,
            );
            model.add_part(make_mesh_part("hair_braid_base", "hair_tail", v, f, c_hair, mat_hair.clone(), 0.16, Some(c_hair_hi), false));
            let braid_pts = [
                [0.105, -0.22, 0.010],
                [0.125, -0.29, 0.045],
                [0.132, -0.36, 0.070],
                [0.126, -0.43, 0.085],
                [0.116, -0.49, 0.090],
            ];
            for (idx, pt) in braid_pts.iter().enumerate() {
                let r = 0.036 - idx as f32 * 0.004;
                let (v, f) = make_sphere(r, r * 1.15, r * 0.92, 10, 12, *pt);
                model.add_part(make_mesh_part(format!("hair_braid_bead_{idx}"), "hair_tail", v, f, c_hair, mat_hair.clone(), 0.10, Some(c_hair_hi), false));
            }
            let (v, f) = make_torus(0.022, 0.006, 12, 6, [0.114, -0.525, 0.092], false);
            model.add_part(make_mesh_part("plain_hair_tie", "hair_tail", v, f, c_cord, mat_cord, 0.0, None, false));
        }
        "noble_knot" => {
            // Classic half-up Guofeng topknot bound by plain ivory cloth cord + graceful half-down back hair
            let (v, f) = make_sphere(0.056, 0.058, 0.056, 12, 16, [cx, cy + ry * 0.96, cz - 0.045]);
            model.add_part(make_mesh_part("noble_knot_bun", "head", v, f, c_hair, mat_hair.clone(), 0.12, Some(c_hair_hi), false));
            let (v, f) = make_torus(0.048, 0.008, 16, 6, [cx, cy + ry * 0.91, cz - 0.045], false);
            model.add_part(make_mesh_part("plain_hair_tie", "head", v, f, c_cord, mat_cord, 0.0, None, false));
            let (v, f) = make_tube(
                &[
                    Vec3::new(0.0, -0.02, -0.03),
                    Vec3::new(0.0, -0.22, -0.10),
                    Vec3::new(0.0, -0.45, -0.14),
                ],
                &[0.106, 0.118, 0.058],
                12,
                4,
                0.34,
                true,
            );
            model.add_part(make_mesh_part("hair_noble_back", "hair_tail", v, f, c_hair, mat_hair, 0.20, Some(c_hair_hi), false));
        }
        "taoist_bun" => {
            let (v, f) = make_sphere(0.056, 0.056, 0.056, 10, 14, [cx, cy + ry * 0.98, cz - 0.02]);
            model.add_part(make_mesh_part("taoist_bun", "head", v, f, c_hair, mat_hair.clone(), 0.0, None, false));
            let (v, f) = make_torus(0.048, 0.008, 16, 6, [cx, cy + ry * 0.94, cz - 0.02], false);
            model.add_part(make_mesh_part("plain_bun_tie", "head", v, f, c_cord, mat_cord, 0.0, None, false));
            let (v, f) = make_tube(&[Vec3::new(0.0, -0.04, -0.02), Vec3::new(0.0, -0.20, -0.09), Vec3::new(0.0, -0.38, -0.12)], &[0.10, 0.11, 0.05], 12, 4, 0.34, true);
            model.add_part(make_mesh_part("taoist_back_hair", "hair_tail", v, f, c_hair, mat_hair, 0.16, None, false));
        }
        _ => {
            let (v, f) = make_sphere(0.056, 0.052, 0.056, 10, 14, [cx, cy + ry * 1.00, cz - 0.04]);
            model.add_part(make_mesh_part("warrior_knot", "head", v, f, c_hair, mat_hair, 0.0, None, false));
        }
    }
}
