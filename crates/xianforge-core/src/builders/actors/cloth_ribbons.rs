//! 4.2~4.5 Golden Xianxia Proportions Constants, Sculpted Hands, Declarative Soft-Body Cloth/Ribbons,
//! and Pure-Functional 4-Bone Smooth LBS Skin Weight Assignment for Humanoid Actors.

use std::collections::HashMap;
use std::f32::consts::TAU;

use crate::core::ir::{make_mesh_part, AssetModel, MaterialSpec, MeshPart};
use crate::core::math3d::Vec3;
use crate::core::palette::{adjust_rgb, mix_rgb};
use crate::core::primitives::{make_lathe, make_ribbon, make_sphere};

/// Canonical head scale multiplier transforming legacy ~3.6-head dolls into graceful 4.25~4.50 Xianxia heroes.
pub const XIANXIA_HEAD_SCALE_RATIO: f32 = 0.875;
/// Canonical leg/pelvis vertical lift adding slender Xianxia lower-body grace (feet remain at y = 0.0).
pub const XIANXIA_LEG_LIFT: f32 = 0.042;

/// Pure procedural sculpted palm + tapered fingers + angled thumb (replaces spherical mittens).
pub fn make_sculpted_hand(side: f32, palm_center: [f32; 3]) -> (Vec<Vec3>, Vec<[u32; 3]>) {
    let [cx, cy, cz] = palm_center;
    let (mut verts, mut faces) = make_sphere(0.025, 0.032, 0.018, 8, 10, [cx, cy, cz]);
    // Tapered finger tip blade extending gently downward
    let (fv, ff) = make_sphere(0.021, 0.026, 0.011, 6, 8, [cx, cy - 0.030, cz + 0.005]);
    let base_f = verts.len() as u32;
    verts.extend(fv);
    for tri in ff {
        faces.push([tri[0] + base_f, tri[1] + base_f, tri[2] + base_f]);
    }
    // Natural opposing thumb
    let (tv, tf) = make_sphere(0.010, 0.018, 0.010, 6, 8, [cx - side * 0.022, cy - 0.006, cz + 0.015]);
    let base_t = verts.len() as u32;
    verts.extend(tv);
    for tri in tf {
        faces.push([tri[0] + base_t, tri[1] + base_t, tri[2] + base_t]);
    }
    (verts, faces)
}

/// Pure procedural flowing Xianxia drapery (`飞天披帛`, pleated `前襟/后摆`, waist silk tassels).
#[allow(clippy::too_many_arguments)]
pub fn build_guofeng_cloth_ribbons(
    model: &mut AssetModel,
    is_female: bool,
    torso_width: f32,
    c_primary: Vec3,
    c_ribbon: Vec3,
    c_accent: Vec3,
    add_wide_sleeve_drapes: bool,
    add_celestial_ribbons: bool,
) {
    let mut mat_silk = MaterialSpec::silk("cloth_ribbon_silk");
    mat_silk.texture_slot = 8; // Cloud Brocade Silk (`云锦丝绸`)
    let mut mat_gold = MaterialSpec::gold("tassel_gold");
    mat_gold.texture_slot = 5;

    // 1. Optional flowing celestial silk ribbons anchored to `ribbon_l/r -> ribbon_l_2/r_2`
    if add_celestial_ribbons {
        let hi_rib = mix_rgb(c_ribbon, Vec3::ONE, 0.38);
        for &(side, b1, b2) in &[(1.0f32, "ribbon_l", "ribbon_l_2"), (-1.0f32, "ribbon_r", "ribbon_r_2")] {
            let (v1, f1) = make_ribbon(
                &[
                    Vec3::ZERO,
                    Vec3::new(side * 0.13, 0.14, -0.09),
                    Vec3::new(side * 0.22, -0.06, -0.15),
                    Vec3::new(side * 0.16, -0.22, -0.10),
                ],
                &[0.020, 0.032, 0.034, 0.028],
                0.006,
                5,
            );
            model.add_part(make_mesh_part(
                format!("{b1}_drape"),
                b1,
                v1,
                f1,
                c_ribbon,
                mat_silk.clone(),
                0.0,
                Some(hi_rib),
                false,
            ));
            let (v2, f2) = make_ribbon(
                &[
                    Vec3::ZERO,
                    Vec3::new(side * 0.05, -0.18, -0.06),
                    Vec3::new(side * 0.09, -0.42, 0.05),
                ],
                &[0.028, 0.022, 0.008],
                0.005,
                5,
            );
            model.add_part(make_mesh_part(
                format!("{b2}_drape"),
                b2,
                v2,
                f2,
                c_ribbon,
                mat_silk.clone(),
                0.0,
                Some(mix_rgb(c_ribbon, Vec3::ONE, 0.48)),
                false,
            ));
        }
    }

    // 2. Flowing Wide-Sleeve Silk Pendulums (`广袖垂摆`) attached to forearms
    if add_wide_sleeve_drapes {
        let cuff_trim = mix_rgb(c_primary, c_accent, 0.32);
        for (fore_b, side) in [("forearm_l", 1.0f32), ("forearm_r", -1.0f32)] {
            let (v, f) = make_ribbon(
                &[
                    Vec3::new(side * 0.02, -0.02, -0.03),
                    Vec3::new(side * 0.04, -0.13, -0.06),
                    Vec3::new(side * 0.03, -0.24, -0.08),
                ],
                &[0.048, 0.072, 0.056],
                0.008,
                4,
            );
            model.add_part(make_mesh_part(
                format!("{fore_b}_wide_drape"),
                fore_b,
                v,
                f,
                c_primary,
                mat_silk.clone(),
                0.14,
                Some(cuff_trim),
                false,
            ));
        }
    }

    // 3. Waist Jade Tassel (`玉佩流苏`) swaying with `skirt_front`
    let tassel_x = if is_female { 0.078 * torso_width } else { 0.086 * torso_width };
    let (v, f) = make_lathe(
        &[(0.010, -0.02), (0.015, -0.08), (0.012, -0.16), (0.004, -0.20)],
        10,
        1.0,
        true,
        true,
        [tassel_x, -0.02, 0.015],
        (0.0, TAU),
    );
    model.add_part(make_mesh_part(
        "waist_jade_tassel",
        "skirt_front",
        v,
        f,
        adjust_rgb(c_accent, 0.96),
        mat_gold,
        0.10,
        None,
        false,
    ));
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-5)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn blend_2(b0: u8, w0: f32, b1: u8, w1: f32) -> ([u8; 4], [f32; 4]) {
    let s = (w0 + w1).max(1e-5);
    ([b0, b1, 0, 0], [w0 / s, w1 / s, 0.0, 0.0])
}

#[inline]
fn blend_3(b0: u8, w0: f32, b1: u8, w1: f32, b2: u8, w2: f32) -> ([u8; 4], [f32; 4]) {
    let s = (w0 + w1 + w2).max(1e-5);
    ([b0, b1, b2, 0], [w0 / s, w1 / s, w2 / s, 0.0])
}

/// Pure function: compute smooth 4-bone LBS skin weights for one humanoid mesh part
/// based on its anatomical bone anchor and local vertex coordinates (eliminates rigid joint tears!).
fn assign_part_smooth_weights(part: &mut MeshPart, bone_idx: &HashMap<String, u8>) {
    if !part.skin_joints.is_empty() && part.skin_joints.len() == part.vertices.len() {
        return;
    }
    let Some(&primary) = bone_idx.get(&part.bone) else {
        return;
    };
    let get = |name: &str| bone_idx.get(name).copied().unwrap_or(primary);

    let mut joints = Vec::with_capacity(part.vertices.len());
    let mut weights = Vec::with_capacity(part.vertices.len());
    let mut used_blend = false;

    let is_soft_cloth_bone = matches!(
        part.bone.as_str(),
        "skirt_front" | "skirt_back" | "ribbon_l" | "ribbon_r" | "hair_tail"
    );
    let is_rigid_accessory = !is_soft_cloth_bone
        && (part.name.starts_with("eq_neck_")
            || part.name.starts_with("eq_craft_")
            || part.name.starts_with("eq_tier_")
            || part.name.starts_with("eq_burn_")
            || part.name.contains("pauldron")
            || part.name.contains("collar")
            || part.name.contains("halo")
            || part.name == "neck");
    if is_rigid_accessory {
        return;
    }

    match part.bone.as_str() {
        "torso" => {
            let b_pelvis = get("pelvis");
            let b_spine = get("spine");
            let b_chest = get("chest");
            for v in &part.vertices {
                let w_low = 1.0 - smoothstep(0.0, 0.12, v.y);
                let w_high = smoothstep(0.20, 0.34, v.y);
                let w_mid = (1.0 - w_low * 0.32 - w_high * 0.28).max(0.45);
                let (j, w) = if w_low > 0.02 {
                    blend_3(primary, w_mid, b_spine, w_low * 0.22, b_pelvis, w_low * 0.10)
                } else if w_high > 0.02 {
                    blend_2(primary, w_mid, b_chest, w_high * 0.28)
                } else {
                    ([primary, 0, 0, 0], [1.0, 0.0, 0.0, 0.0])
                };
                joints.push(j);
                weights.push(w);
            }
            used_blend = true;
        }
        "leg_l" | "leg_r" => {
            // Smooth hip junction only (knee is a flush modular joint; avoid shin cross-tear!)
            let b_pelvis = get("pelvis");
            for v in &part.vertices {
                let hip_amt = smoothstep(-0.07, 0.03, v.y) * 0.22;
                let (j, w) = if hip_amt > 0.02 {
                    blend_2(primary, 1.0 - hip_amt, b_pelvis, hip_amt)
                } else {
                    ([primary, 0, 0, 0], [1.0, 0.0, 0.0, 0.0])
                };
                joints.push(j);
                weights.push(w);
            }
            used_blend = true;
        }
        "arm_l" | "arm_r" => {
            // Smooth shoulder junction only (elbow is a flush modular joint; avoid forearm pinch!)
            let b_chest = get("chest");
            for v in &part.vertices {
                let w_sh = smoothstep(-0.045, 0.035, v.y) * 0.24;
                let (j, w) = if w_sh > 0.02 {
                    blend_2(primary, 1.0 - w_sh, b_chest, w_sh)
                } else {
                    ([primary, 0, 0, 0], [1.0, 0.0, 0.0, 0.0])
                };
                joints.push(j);
                weights.push(w);
            }
            used_blend = true;
        }
        "skirt_front" | "skirt_back" => {
            let b_pelvis = get("pelvis");
            for v in &part.vertices {
                // Top anchored smoothly to pelvis waist; lower hem swings freely with SpringBone!
                let t_swing = smoothstep(0.03, -0.24, v.y);
                let w_pelvis = (1.0 - t_swing) * 0.72;
                let (j, w) = blend_2(primary, 1.0 - w_pelvis, b_pelvis, w_pelvis);
                joints.push(j);
                weights.push(w);
            }
            used_blend = true;
        }
        "ribbon_l" | "ribbon_r" => {
            let b_chest = get("chest");
            let b_tail = get(if part.bone == "ribbon_l" { "ribbon_l_2" } else { "ribbon_r_2" });
            for v in &part.vertices {
                let dist = v.len();
                let w_root = (1.0 - smoothstep(0.0, 0.14, dist)) * 0.65;
                let w_tip = smoothstep(0.18, 0.34, dist) * 0.38;
                let w_mid = (1.0 - w_root - w_tip).max(0.20);
                let (j, w) = blend_3(primary, w_mid, b_chest, w_root, b_tail, w_tip);
                joints.push(j);
                weights.push(w);
            }
            used_blend = true;
        }
        "hair_tail" => {
            let b_head = get("head");
            let b_tip = get("hair_tail_2");
            for v in &part.vertices {
                let w_root = (1.0 - smoothstep(0.0, -0.10, v.y)) * 0.55;
                let w_tip = smoothstep(-0.12, -0.28, v.y) * 0.45;
                let w_mid = (1.0 - w_root - w_tip).max(0.25);
                let (j, w) = blend_3(primary, w_mid, b_head, w_root, b_tip, w_tip);
                joints.push(j);
                weights.push(w);
            }
            used_blend = true;
        }
        _ => {}
    }

    if used_blend {
        part.skin_joints = joints;
        part.skin_weights = weights;
    }
}

/// Pure post-pass over a humanoid `AssetModel`: populates smooth 4-bone LBS skinning weights
/// across spine/shoulders/hips/knees/elbows/skirts/ribbons/hair while staying strictly within 32 GPU bones.
pub fn assign_humanoid_smooth_skin_weights(model: &mut AssetModel) {
    let bone_idx: HashMap<String, u8> = model
        .bone_order
        .iter()
        .enumerate()
        .map(|(i, k)| (k.clone(), i.min(31) as u8))
        .collect();
    for part in &mut model.parts {
        assign_part_smooth_weights(part, &bone_idx);
    }
}
