//! Weapon-specific martial stances and pose math for articulated 18-bone humanoids.

use std::collections::BTreeMap;

use crate::core::ir::BonePose;

/// Rest stance for a humanoid skeleton tailored to the equipped weapon archetype.
#[derive(Debug, Clone, Copy)]
pub struct HumanoidStance {
    pub pelvis_y: f32,
    pub pelvis_rot: [f32; 3],
    pub torso_rot: [f32; 3],
    pub leg_l_rot: [f32; 3],
    pub shin_l_rot: [f32; 3],
    pub leg_r_rot: [f32; 3],
    pub shin_r_rot: [f32; 3],
    pub arm_l_rot: [f32; 3],
    pub forearm_l_rot: [f32; 3],
    pub arm_r_rot: [f32; 3],
    pub forearm_r_rot: [f32; 3],
    pub weapon_pivot: [f32; 3],
    pub weapon_rot: [f32; 3],
}

/// Compute additive delta rotation so `rest + delta == target`.
#[inline]
pub fn delta_rot(target: [f32; 3], rest: [f32; 3]) -> [f32; 3] {
    [target[0] - rest[0], target[1] - rest[1], target[2] - rest[2]]
}

/// Linearly interpolate between two 3-component vectors.
#[inline]
pub fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Scale a 3-component vector by a scalar factor.
#[inline]
pub fn scale3(v: [f32; 3], k: f32) -> [f32; 3] {
    [v[0] * k, v[1] * k, v[2] * k]
}

/// Insert a rotation-only pose for a bone into a frame pose map.
#[inline]
pub fn put_rot(m: &mut BTreeMap<String, BonePose>, bone: &str, rot: [f32; 3]) {
    m.insert(bone.to_string(), BonePose::rot(rot[0], rot[1], rot[2]));
}

/// Insert a delta rotation computed against `rest` and blended by `weight` (`0.0..=1.0`).
#[inline]
pub fn put_target_rot(
    m: &mut BTreeMap<String, BonePose>,
    bone: &str,
    target: [f32; 3],
    rest: [f32; 3],
    weight: f32,
) {
    let d = scale3(delta_rot(target, rest), weight);
    put_rot(m, bone, d);
}

/// Return a natural Guofeng weapon-holding rest stance for `wtype`.
///
/// Coordinate conventions:
/// - `+Y` up, `+Z` forward, `+X` character-left, `-X` character-right.
/// - `arm_*` / `forearm_*` hang along `-Y`; `Rx(-)` bends forward/up, `Rz(-)` abducts right arm (`-X`).
/// - `leg_*` / `shin_*` hang along `-Y`; `leg Rx(-)` lifts thigh forward, `shin Rx(+)` bends knee backward.
/// - `weapon_r` extends along `+Y` from hand palm; `Rx(+)` tilts tip forward (`+Z`).
pub fn humanoid_stance_for_weapon(wtype: &str) -> HumanoidStance {
    match wtype {
        // 剑侠客 / 刀客：侠客提剑式 — 左手剑指护胸，右肘微屈斜展持剑（全八向完整展现剑身）
        "sword" | "saber" => HumanoidStance {
            pelvis_y: 0.536,
            pelvis_rot: [0.0, -8.0, 0.0],
            torso_rot: [2.0, 10.0, 0.0],
            leg_l_rot: [-8.0, 8.0, 4.0],
            shin_l_rot: [10.0, 0.0, 0.0],
            leg_r_rot: [4.0, -10.0, -4.0],
            shin_r_rot: [8.0, 0.0, 0.0],
            arm_l_rot: [-8.0, 8.0, 16.0],
            forearm_l_rot: [-28.0, -8.0, -10.0],
            arm_r_rot: [10.0, -10.0, -28.0],
            forearm_r_rot: [-46.0, 12.0, 6.0],
            weapon_pivot: [-0.008, -0.172, 0.016],
            weapon_rot: [64.0, -44.0, 24.0],
        },
        // 龙太子 / 枪侠：斜持长枪式 — 右肘前屈斜挑枪锋，左手前护稳重心
        "spear" => HumanoidStance {
            pelvis_y: 0.536,
            pelvis_rot: [0.0, -8.0, 0.0],
            torso_rot: [2.0, 10.0, 0.0],
            leg_l_rot: [-8.0, 8.0, 4.0],
            shin_l_rot: [10.0, 0.0, 0.0],
            leg_r_rot: [5.0, -10.0, -4.0],
            shin_r_rot: [8.0, 0.0, 0.0],
            arm_l_rot: [-10.0, 10.0, 16.0],
            forearm_l_rot: [-28.0, -10.0, -10.0],
            arm_r_rot: [10.0, -6.0, -22.0],
            forearm_r_rot: [-54.0, 8.0, 8.0],
            weapon_pivot: [-0.012, -0.172, 0.014],
            weapon_rot: [68.0, -18.0, 14.0],
        },
        // 法杖：从容斜杖立姿，杖顶晶球清晰位于肩侧上方
        "staff" => HumanoidStance {
            pelvis_y: 0.538,
            pelvis_rot: [0.0, -6.0, 0.0],
            torso_rot: [0.0, 8.0, 0.0],
            leg_l_rot: [-5.0, 6.0, 3.0],
            shin_l_rot: [7.0, 0.0, 0.0],
            leg_r_rot: [3.0, -8.0, -3.0],
            shin_r_rot: [6.0, 0.0, 0.0],
            arm_l_rot: [-8.0, 8.0, 15.0],
            forearm_l_rot: [-26.0, -8.0, -10.0],
            arm_r_rot: [6.0, -6.0, -24.0],
            forearm_r_rot: [-46.0, 8.0, 6.0],
            weapon_pivot: [-0.012, -0.172, 0.016],
            weapon_rot: [56.0, -12.0, 18.0],
        },
        // 御珠法修：掌心托珠悬停胸侧前，左手掐法诀护持（宝珠与星环清晰可见不穿臂）
        "orb" => HumanoidStance {
            pelvis_y: 0.538,
            pelvis_rot: [0.0, -6.0, 0.0],
            torso_rot: [0.0, 8.0, 0.0],
            leg_l_rot: [-5.0, 6.0, 3.0],
            shin_l_rot: [7.0, 0.0, 0.0],
            leg_r_rot: [3.0, -8.0, -3.0],
            shin_r_rot: [6.0, 0.0, 0.0],
            arm_l_rot: [-12.0, 10.0, 16.0],
            forearm_l_rot: [-44.0, -12.0, -14.0],
            arm_r_rot: [-6.0, -8.0, -24.0],
            forearm_r_rot: [-62.0, 12.0, 14.0],
            weapon_pivot: [-0.010, -0.174, 0.022],
            weapon_rot: [18.0, -12.0, 8.0],
        },
        // 灵羽仙子：翩跹执扇式 — 右臂轻扬曲肘托扇于右胸侧，左广袖柔美轻展
        "fan" => HumanoidStance {
            pelvis_y: 0.538,
            pelvis_rot: [0.0, -8.0, 0.0],
            torso_rot: [-2.0, 10.0, 0.0],
            leg_l_rot: [-5.0, 6.0, 2.0],
            shin_l_rot: [7.0, 0.0, 0.0],
            leg_r_rot: [3.0, -8.0, -2.0],
            shin_r_rot: [6.0, 0.0, 0.0],
            arm_l_rot: [-8.0, 6.0, 16.0],
            forearm_l_rot: [-24.0, -8.0, -8.0],
            arm_r_rot: [-4.0, -8.0, -28.0],
            forearm_r_rot: [-36.0, 6.0, 12.0],
            weapon_pivot: [-0.010, -0.172, 0.018],
            weapon_rot: [44.0, -24.0, 28.0],
        },
        // 灵虚道君 / 太上师尊：怀抱拂尘于肩外侧、左手胸前掐道诀（面容清晰不遮挡）
        "whisk" => HumanoidStance {
            pelvis_y: 0.538,
            pelvis_rot: [0.0, -6.0, 0.0],
            torso_rot: [0.0, 8.0, 0.0],
            leg_l_rot: [-4.0, 6.0, 2.0],
            shin_l_rot: [6.0, 0.0, 0.0],
            leg_r_rot: [2.0, -6.0, -2.0],
            shin_r_rot: [5.0, 0.0, 0.0],
            arm_l_rot: [-8.0, 8.0, 15.0],
            forearm_l_rot: [-28.0, -8.0, -10.0],
            arm_r_rot: [-8.0, -8.0, -26.0],
            forearm_r_rot: [-68.0, 12.0, 12.0],
            weapon_pivot: [-0.008, -0.172, 0.016],
            weapon_rot: [82.0, -22.0, 18.0],
        },
        // 锻造铁匠：左手叉腰、右肘屈臂稳握重锤
        "hammer" => HumanoidStance {
            pelvis_y: 0.536,
            pelvis_rot: [0.0, -6.0, 0.0],
            torso_rot: [2.0, 8.0, 0.0],
            leg_l_rot: [-6.0, 10.0, 6.0],
            shin_l_rot: [10.0, 0.0, 0.0],
            leg_r_rot: [4.0, -10.0, -6.0],
            shin_r_rot: [8.0, 0.0, 0.0],
            arm_l_rot: [6.0, 10.0, 28.0],
            forearm_l_rot: [-46.0, -16.0, -38.0],
            arm_r_rot: [10.0, -8.0, -26.0],
            forearm_r_rot: [-62.0, 8.0, 10.0],
            weapon_pivot: [-0.010, -0.172, 0.016],
            weapon_rot: [84.0, -22.0, 16.0],
        },
        // 钱庄掌柜：屈肘平托金元宝于身前
        "ingot_prop" => HumanoidStance {
            pelvis_y: 0.538,
            pelvis_rot: [0.0, -4.0, 0.0],
            torso_rot: [0.0, 6.0, 0.0],
            leg_l_rot: [-4.0, 8.0, 4.0],
            shin_l_rot: [6.0, 0.0, 0.0],
            leg_r_rot: [2.0, -8.0, -4.0],
            shin_r_rot: [6.0, 0.0, 0.0],
            arm_l_rot: [-14.0, 10.0, 18.0],
            forearm_l_rot: [-56.0, -14.0, -24.0],
            arm_r_rot: [-16.0, -8.0, -16.0],
            forearm_r_rot: [-72.0, 10.0, 18.0],
            weapon_pivot: [-0.004, -0.175, 0.020],
            weapon_rot: [88.0, 0.0, -4.0],
        },
        // 弓箭：右臂微屈斜握长弓、左手待弦
        "bow" => HumanoidStance {
            pelvis_y: 0.536,
            pelvis_rot: [0.0, -10.0, 0.0],
            torso_rot: [2.0, 12.0, 0.0],
            leg_l_rot: [-8.0, 8.0, 4.0],
            shin_l_rot: [10.0, 0.0, 0.0],
            leg_r_rot: [4.0, -10.0, -4.0],
            shin_r_rot: [8.0, 0.0, 0.0],
            arm_l_rot: [-24.0, 14.0, 18.0],
            forearm_l_rot: [-64.0, -16.0, -22.0],
            arm_r_rot: [-10.0, -10.0, -22.0],
            forearm_r_rot: [-52.0, 10.0, 10.0],
            weapon_pivot: [-0.008, -0.172, 0.016],
            weapon_rot: [62.0, -18.0, 10.0],
        },
        // 乾坤圈 / 环刃
        "chakram" => HumanoidStance {
            pelvis_y: 0.536,
            pelvis_rot: [0.0, -8.0, 0.0],
            torso_rot: [2.0, 10.0, 0.0],
            leg_l_rot: [-6.0, 8.0, 4.0],
            shin_l_rot: [8.0, 0.0, 0.0],
            leg_r_rot: [4.0, -8.0, -4.0],
            shin_r_rot: [8.0, 0.0, 0.0],
            arm_l_rot: [-16.0, 10.0, 22.0],
            forearm_l_rot: [-52.0, -14.0, -20.0],
            arm_r_rot: [6.0, -8.0, -24.0],
            forearm_r_rot: [-54.0, 10.0, 10.0],
            weapon_pivot: [-0.008, -0.172, 0.016],
            weapon_rot: [82.0, -20.0, 14.0],
        },
        // 空手自然仙侠立姿（垂袖从容，零扭曲空握畸形）
        _ => HumanoidStance {
            pelvis_y: 0.538,
            pelvis_rot: [0.0, -4.0, 0.0],
            torso_rot: [0.0, 4.0, 0.0],
            leg_l_rot: [-2.0, 4.0, 2.0],
            shin_l_rot: [4.0, 0.0, 0.0],
            leg_r_rot: [1.5, -4.0, -2.0],
            shin_r_rot: [3.0, 0.0, 0.0],
            arm_l_rot: [-3.0, 4.0, 11.0],
            forearm_l_rot: [-12.0, -4.0, -3.0],
            arm_r_rot: [-3.0, -4.0, -11.0],
            forearm_r_rot: [-12.0, 4.0, 3.0],
            weapon_pivot: [-0.008, -0.172, 0.016],
            weapon_rot: [68.0, -16.0, 10.0],
        },
    }
}

/// Target absolute rotations `(arm_r, forearm_r, weapon_r)` for the knocked-down held pose.
///
/// When `root` lies on the ground (`Rx ≈ -86°`), local XY aligns with the horizontal ground plane
/// and local `+Z` points straight up. Keeping weapon local `Rx` near `0°..8°` lays every weapon
/// naturally flat on the ground beside the fallen hero instead of sticking straight into the sky.
pub fn dead_right_arm_weapon_targets(wtype: &str) -> ([f32; 3], [f32; 3], [f32; 3]) {
    match wtype {
        // 长枪 / 法杖：右臂垂落身侧，枪杆顺身平放地面（水平贴地不翘天、首尾居中不裁边）
        "spear" | "staff" => ([4.0, -2.0, -22.0], [-10.0, 4.0, -2.0], [-8.0, 0.0, 10.0]),
        // 折扇：右臂松弛外展平放，打开的扇面如落花平铺地面
        "orb" => ([6.0, -4.0, -24.0], [-14.0, 6.0, -4.0], [10.0, 0.0, 12.0]),
        "fan" => ([8.0, -6.0, -28.0], [-18.0, 10.0, -8.0], [8.0, 0.0, 146.0]),
        // 拂尘：右臂垂落身侧，拂尘柄与尘尾自然贴地平放不裁边
        "whisk" => ([8.0, -6.0, -24.0], [-16.0, 8.0, -4.0], [4.0, 0.0, 164.0]),
        // 剑 / 刀 / 锤等：右臂松弛侧落，武器脱力般顺身斜平放于地面不裁边
        _ => ([8.0, -6.0, -24.0], [-16.0, 8.0, -4.0], [4.0, 0.0, 162.0]),
    }
}
