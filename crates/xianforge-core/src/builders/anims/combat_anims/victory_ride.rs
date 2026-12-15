//! Victory celebration & mount-riding humanoid animation clips.

use std::collections::BTreeMap;

use crate::core::ir::{AnimationClip, BonePose};

use super::super::poses::{put_rot, put_target_rot, HumanoidStance};
use super::tau_frac;

/// Signature weapon flourish culminating in a held battle-won stance (`战斗胜利庆功`, loop=false).
pub fn build_victory_clip(wtype: &str, stance: &HumanoidStance, has_long_skirt: bool) -> AnimationClip {
    let leg_k = if has_long_skirt { 0.45 } else { 1.0 };
    let (arm_l_win, fore_l_win, arm_r_win, fore_r_win, wpn_win) = match wtype {
        // 枪立苍穹
        "spear" | "staff" => (
            [8.0, 12.0, 30.0],
            [-54.0, -16.0, -38.0],
            [-28.0, -14.0, -36.0],
            [-54.0, 10.0, 10.0],
            [56.0, -16.0, 16.0],
        ),
        // 仙子展扇盈笑
        "orb" => (
            [-32.0, 18.0, 24.0],
            [-54.0, -14.0, -18.0],
            [-118.0, -8.0, -24.0],
            [-28.0, 8.0, 12.0],
            [14.0, -12.0, 6.0],
        ),
        "fan" => (
            [-22.0, 10.0, 34.0],
            [-46.0, -12.0, -16.0],
            [-48.0, -18.0, -48.0],
            [-64.0, 14.0, 20.0],
            [72.0, -22.0, -14.0],
        ),
        // 道君拂尘稽首（拂尘外展不遮面）
        "whisk" => (
            [-22.0, 12.0, 18.0],
            [-72.0, -18.0, -30.0],
            [-32.0, -16.0, -52.0],
            [-58.0, 12.0, 4.0],
            [70.0, -24.0, 14.0],
        ),
        // 剑侠斜举仙剑庆功（全剑身舒展清晰）
        _ => (
            [6.0, 12.0, 30.0],
            [-52.0, -16.0, -38.0],
            [-54.0, -22.0, -62.0],
            [-26.0, 10.0, -8.0],
            [36.0, -32.0, 22.0],
        ),
    };

    // (hop_y, flourish_w, spin_yaw)
    let steps: &[(f32, f32, f32)] = &[
        (-0.04, 0.15, -10.0),
        (0.08, 0.45, 8.0),
        (0.11, 0.78, 16.0),
        (0.04, 0.95, 10.0),
        (0.00, 1.00, 6.0),
        (0.01, 1.00, 6.0),
        (0.00, 1.00, 6.0),
        (0.00, 1.00, 6.0),
    ];

    let mut poses = Vec::with_capacity(steps.len());
    for &(hy, w, yaw) in steps {
        let mut m = BTreeMap::new();
        m.insert("pelvis".into(), BonePose { pos: [0.0, hy, 0.0], rot: [0.0, yaw, 0.0], scale: [1.0; 3] });
        put_target_rot(&mut m, "torso", [-5.0, 12.0, 0.0], stance.torso_rot, w);
        put_rot(&mut m, "head", [-4.0 * w, -8.0 * w, 4.0 * w]);
        let air = hy.max(0.0);
        put_rot(&mut m, "leg_l", [12.0 * air * 8.0 * leg_k, 0.0, 4.0 * w * leg_k]);
        put_rot(&mut m, "shin_l", [20.0 * air * 8.0 * leg_k, 0.0, 0.0]);
        put_rot(&mut m, "leg_r", [-8.0 * air * 8.0 * leg_k, 0.0, -4.0 * w * leg_k]);
        put_rot(&mut m, "shin_r", [14.0 * air * 8.0 * leg_k, 0.0, 0.0]);
        put_target_rot(&mut m, "arm_l", arm_l_win, stance.arm_l_rot, w);
        put_target_rot(&mut m, "forearm_l", fore_l_win, stance.forearm_l_rot, w);
        put_target_rot(&mut m, "arm_r", arm_r_win, stance.arm_r_rot, w);
        put_target_rot(&mut m, "forearm_r", fore_r_win, stance.forearm_r_rot, w);
        put_target_rot(&mut m, "weapon_r", wpn_win, stance.weapon_rot, w);
        put_rot(&mut m, "hair_tail", [16.0 * w + 60.0 * air, -10.0 * w, 0.0]);
        put_rot(&mut m, "ribbon_l", [-14.0 * w, 0.0, 26.0 * w]);
        put_rot(&mut m, "ribbon_r", [-14.0 * w, 0.0, -26.0 * w]);
        poses.push(m);
    }
    AnimationClip::new("victory", 8, false, poses)
}

/// Seated / hovering mount riding idle stance (`坐骑骑乘待机`, loop=true, skirt-safe).
pub fn build_ride_idle_clip(stance: &HumanoidStance, has_long_skirt: bool) -> AnimationClip {
    let n = 6usize;
    let leg_k = if has_long_skirt { 0.42 } else { 1.0 };
    let poses = (0..n)
        .map(|i| {
            let (s, c) = tau_frac(i, n).sin_cos();
            let mut m = BTreeMap::new();
            m.insert("pelvis".into(), BonePose { pos: [0.0, 0.015 * s, 0.0], rot: [4.0, 0.0, 0.0], scale: [1.0; 3] });
            put_target_rot(&mut m, "torso", [2.0 + 1.5 * s, 2.0 * c, 0.0], stance.torso_rot, 1.0);
            put_rot(&mut m, "head", [-2.0 * s, 3.0 * c, 0.0]);
            put_target_rot(&mut m, "leg_l", [-56.0 * leg_k, 12.0 * leg_k, 16.0 * leg_k], stance.leg_l_rot, 1.0);
            put_target_rot(&mut m, "shin_l", [64.0 * leg_k, 0.0, 0.0], stance.shin_l_rot, 1.0);
            put_target_rot(&mut m, "leg_r", [-56.0 * leg_k, -12.0 * leg_k, -16.0 * leg_k], stance.leg_r_rot, 1.0);
            put_target_rot(&mut m, "shin_r", [64.0 * leg_k, 0.0, 0.0], stance.shin_r_rot, 1.0);
            put_target_rot(&mut m, "arm_l", [-34.0 - 2.0 * s, 14.0, 12.0], stance.arm_l_rot, 1.0);
            put_target_rot(&mut m, "forearm_l", [-46.0, -14.0, -18.0], stance.forearm_l_rot, 1.0);
            put_rot(&mut m, "arm_r", [2.0 * s, 0.0, -4.0]);
            put_rot(&mut m, "forearm_r", [-3.0 * s, 0.0, 0.0]);
            put_rot(&mut m, "hair_tail", [10.0 + 5.0 * s, 4.0 * c, 0.0]);
            put_rot(&mut m, "ribbon_l", [12.0 + 6.0 * s, 0.0, 10.0 * c]);
            put_rot(&mut m, "ribbon_r", [12.0 - 6.0 * s, 0.0, -10.0 * c]);
            m
        })
        .collect();
    AnimationClip::new("ride_idle", 7, true, poses)
}

/// Dynamic mount riding flight/gallop pose (`坐骑驰骋/御风前行`, loop=true, skirt-safe).
pub fn build_ride_walk_clip(stance: &HumanoidStance, has_long_skirt: bool) -> AnimationClip {
    let n = 6usize;
    let leg_k = if has_long_skirt { 0.42 } else { 1.0 };
    let poses = (0..n)
        .map(|i| {
            let (s, c) = tau_frac(i, n).sin_cos();
            let mut m = BTreeMap::new();
            m.insert("pelvis".into(), BonePose { pos: [0.0, 0.032 * s.abs() - 0.01, 0.02], rot: [8.0, 3.0 * s, 2.0 * c], scale: [1.0; 3] });
            put_target_rot(&mut m, "torso", [10.0 + 3.0 * s, -3.0 * s, 0.0], stance.torso_rot, 1.0);
            put_rot(&mut m, "head", [-8.0 - 2.0 * s, 2.0 * c, 0.0]);
            put_target_rot(&mut m, "leg_l", [(-58.0 + 6.0 * s) * leg_k, 12.0 * leg_k, 16.0 * leg_k], stance.leg_l_rot, 1.0);
            put_target_rot(&mut m, "shin_l", [(68.0 - 5.0 * s) * leg_k, 0.0, 0.0], stance.shin_l_rot, 1.0);
            put_target_rot(&mut m, "leg_r", [(-58.0 - 6.0 * s) * leg_k, -12.0 * leg_k, -16.0 * leg_k], stance.leg_r_rot, 1.0);
            put_target_rot(&mut m, "shin_r", [(68.0 + 5.0 * s) * leg_k, 0.0, 0.0], stance.shin_r_rot, 1.0);
            put_target_rot(&mut m, "arm_l", [-44.0 + 5.0 * s, 14.0, 14.0], stance.arm_l_rot, 1.0);
            put_target_rot(&mut m, "forearm_l", [-42.0, -14.0, -18.0], stance.forearm_l_rot, 1.0);
            put_rot(&mut m, "arm_r", [8.0 + 4.0 * s, -4.0, -8.0]);
            put_rot(&mut m, "forearm_r", [-4.0 * s, 0.0, 0.0]);
            put_rot(&mut m, "hair_tail", [28.0 + 8.0 * c.abs(), 6.0 * s, 0.0]);
            put_rot(&mut m, "ribbon_l", [32.0 + 9.0 * s, 0.0, 14.0 * c]);
            put_rot(&mut m, "ribbon_r", [32.0 - 9.0 * s, 0.0, -14.0 * c]);
            m
        })
        .collect();
    AnimationClip::new("ride_walk", 10, true, poses)
}
