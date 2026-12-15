//! Extended modern turn-based RPG combat state animations for articulated 18-bone humanoids.
//!
//! Covers: `guard`, `revive` (seamless rise from `dead` final pose), `dodge`, `sealed`,
//! `weak_idle`, `use_item`, `dash`, `victory`, `ride_idle`, and `ride_walk`.

mod hit_reactions;
mod victory_ride;

pub use hit_reactions::{build_guard_hit_clip, build_hit_heavy_clip, build_hit_light_clip};
pub use victory_ride::{build_ride_idle_clip, build_ride_walk_clip, build_victory_clip};

use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

use crate::core::ir::{AnimationClip, BonePose};

use super::poses::{
    dead_right_arm_weapon_targets, lerp3, put_rot, put_target_rot, HumanoidStance,
};

type StagePose = ([f32; 3], [f32; 3], [f32; 3], f32, f32);

pub(super) fn tau_frac(i: usize, n: usize) -> f32 {
    TAU * (i as f32 / n.max(1) as f32)
}

/// Defensive / counter-stance weapon ward (`防御/反击架势`, loop=true).
pub fn build_guard_clip(wtype: &str, stance: &HumanoidStance, has_long_skirt: bool) -> AnimationClip {
    let n = 6usize;
    let leg_k = if has_long_skirt { 0.45 } else { 1.0 };
    let (arm_l_t, fore_l_t, arm_r_t, fore_r_t, wpn_t) = match wtype {
        // 横枪斜护胸前（不遮双目）
        "spear" | "staff" => (
            [-46.0, 22.0, 14.0],
            [-68.0, -22.0, -34.0],
            [-22.0, 10.0, -26.0],
            [-74.0, 16.0, 24.0],
            [68.0, 26.0, -34.0],
        ),
        // 掩扇风壁
        "orb" => (
            [-36.0, 18.0, 14.0],
            [-68.0, -20.0, -24.0],
            [-36.0, 14.0, -14.0],
            [-78.0, 16.0, 26.0],
            [24.0, 8.0, -8.0],
        ),
        "fan" => (
            [-34.0, 16.0, 16.0],
            [-64.0, -18.0, -26.0],
            [-42.0, 16.0, -10.0],
            [-84.0, 18.0, 36.0],
            [62.0, 10.0, -18.0],
        ),
        // 拂尘斜护身前（面容清晰）
        "whisk" => (
            [-44.0, 18.0, 12.0],
            [-72.0, -20.0, -32.0],
            [-24.0, 12.0, -28.0],
            [-76.0, 16.0, 22.0],
            [72.0, 18.0, -28.0],
        ),
        // 横剑格挡
        _ => (
            [-48.0, 20.0, 14.0],
            [-72.0, -20.0, -32.0],
            [-36.0, 22.0, -12.0],
            [-82.0, 20.0, 36.0],
            [64.0, 22.0, -54.0],
        ),
    };

    let mut poses = Vec::with_capacity(n);
    for i in 0..n {
        let s = tau_frac(i, n).sin();
        let mut m = BTreeMap::new();
        m.insert("pelvis".into(), BonePose::pos(0.0, -0.045 + 0.008 * s, -0.02));
        put_target_rot(&mut m, "torso", [10.0 + 1.5 * s, -14.0, 0.0], stance.torso_rot, 1.0);
        put_rot(&mut m, "head", [-8.0 - 1.2 * s, 12.0, 0.0]);
        put_target_rot(&mut m, "leg_l", [-22.0 * leg_k, 10.0, 5.0], stance.leg_l_rot, 1.0);
        put_target_rot(&mut m, "shin_l", [32.0 * leg_k, 0.0, 0.0], stance.shin_l_rot, 1.0);
        put_target_rot(&mut m, "leg_r", [16.0 * leg_k, -12.0, -5.0], stance.leg_r_rot, 1.0);
        put_target_rot(&mut m, "shin_r", [22.0 * leg_k, 0.0, 0.0], stance.shin_r_rot, 1.0);
        put_target_rot(&mut m, "arm_l", [arm_l_t[0] - 2.0 * s, arm_l_t[1], arm_l_t[2]], stance.arm_l_rot, 1.0);
        put_target_rot(&mut m, "forearm_l", fore_l_t, stance.forearm_l_rot, 1.0);
        put_target_rot(&mut m, "arm_r", [arm_r_t[0] + 2.0 * s, arm_r_t[1], arm_r_t[2]], stance.arm_r_rot, 1.0);
        put_target_rot(&mut m, "forearm_r", fore_r_t, stance.forearm_r_rot, 1.0);
        put_target_rot(&mut m, "weapon_r", [wpn_t[0] + 2.5 * s, wpn_t[1], wpn_t[2]], stance.weapon_rot, 1.0);
        put_rot(&mut m, "hair_tail", [10.0 + 4.0 * s, 4.0, 0.0]);
        put_rot(&mut m, "ribbon_l", [10.0 + 5.0 * s, 0.0, 12.0]);
        put_rot(&mut m, "ribbon_r", [10.0 - 5.0 * s, 0.0, -12.0]);
        poses.push(m);
    }
    AnimationClip::new("guard", 6, true, poses)
}

/// Seamless rise from knocked-down `dead` final pose back to standing combat stance (`倒地起身`).
pub fn build_revive_clip(wtype: &str, stance: &HumanoidStance, has_long_skirt: bool) -> AnimationClip {
    let (arm_r_down, fore_r_down, wpn_down) = dead_right_arm_weapon_targets(wtype);
    let torso_down = [2.0, -8.0, -4.0];
    let head_down = [12.0, 30.0, -14.0];
    let (leg_l_down, shin_l_down, leg_r_down, shin_r_down) = if has_long_skirt {
        ([-10.0, 8.0, 5.0], [18.0, 0.0, 0.0], [-4.0, -6.0, -5.0], [12.0, 0.0, 0.0])
    } else {
        ([-32.0, 12.0, 14.0], [60.0, 0.0, 0.0], [-8.0, -10.0, -10.0], [22.0, 0.0, 0.0])
    };
    let arm_l_down = [-12.0, 10.0, 16.0];
    let fore_l_down = [-48.0, -10.0, -30.0];

    let stages: &[StagePose] = &[
        ([0.0, 0.19, 0.68], [-86.0, 0.0, 8.0], [0.0, 0.00, 0.00], 1.00, 0.0),
        ([0.0, 0.14, 0.50], [-62.0, 0.0, 5.5], [0.0, -0.05, 0.00], 0.76, 10.0),
        ([0.0, 0.09, 0.28], [-34.0, 0.0, 3.0], [0.0, -0.12, 0.02], 0.50, 18.0),
        ([0.0, 0.02, 0.10], [-10.0, 0.0, 1.0], [0.0, -0.10, 0.02], 0.26, 14.0),
        ([0.0, 0.00, 0.02], [-2.0, 0.0, 0.0], [0.0, -0.04, 0.00], 0.10, 5.0),
        ([0.0, 0.00, 0.00], [0.0, 0.0, 0.0], [0.0, 0.014, 0.00], 0.02, -2.0),
        ([0.0, 0.00, 0.00], [0.0, 0.0, 0.0], [0.0, 0.00, 0.00], 0.00, 0.0),
    ];

    let mut poses = Vec::with_capacity(stages.len());
    for &(rpos, rrot, ppos, w, brace_x) in stages {
        let mut m = BTreeMap::new();
        m.insert("root".into(), BonePose { pos: rpos, rot: rrot, scale: [1.0; 3] });
        m.insert(
            "pelvis".into(),
            BonePose {
                pos: ppos,
                rot: lerp3([0.0; 3], [-stance.pelvis_rot[0], -stance.pelvis_rot[1], -stance.pelvis_rot[2]], w),
                scale: [1.0; 3],
            },
        );
        let t_rot = lerp3([stance.torso_rot[0] + brace_x, stance.torso_rot[1], stance.torso_rot[2]], torso_down, w);
        put_target_rot(&mut m, "torso", t_rot, stance.torso_rot, 1.0);
        put_rot(&mut m, "head", lerp3([-brace_x * 0.4, 0.0, 0.0], head_down, w));
        put_target_rot(&mut m, "leg_l", leg_l_down, stance.leg_l_rot, w);
        put_target_rot(&mut m, "shin_l", shin_l_down, stance.shin_l_rot, w);
        put_target_rot(&mut m, "leg_r", leg_r_down, stance.leg_r_rot, w);
        put_target_rot(&mut m, "shin_r", shin_r_down, stance.shin_r_rot, w);
        put_target_rot(&mut m, "arm_l", arm_l_down, stance.arm_l_rot, w);
        put_target_rot(&mut m, "forearm_l", fore_l_down, stance.forearm_l_rot, w);
        put_target_rot(&mut m, "arm_r", arm_r_down, stance.arm_r_rot, w);
        put_target_rot(&mut m, "forearm_r", fore_r_down, stance.forearm_r_rot, w);
        put_target_rot(&mut m, "weapon_r", wpn_down, stance.weapon_rot, w);
        put_rot(&mut m, "hair_tail", [-26.0 * w + 8.0 * (1.0 - w) * brace_x.abs() * 0.05, 14.0 * w, 12.0 * w]);
        put_rot(&mut m, "ribbon_l", [-20.0 * w, 14.0 * w, 46.0 * w]);
        put_rot(&mut m, "ribbon_r", [-20.0 * w, -14.0 * w, -46.0 * w]);
        poses.push(m);
    }
    AnimationClip::new("revive", 9, false, poses)
}

/// Agile wuxia sidestep evade (`轻功侧闪`, loop=false).
pub fn build_dodge_clip(stance: &HumanoidStance, has_long_skirt: bool) -> AnimationClip {
    let leg_k = if has_long_skirt { 0.45 } else { 1.0 };
    let weights = [0.45f32, 0.95, 1.0, 0.70, 0.28, 0.0];
    let mut poses = Vec::with_capacity(weights.len());
    for k in weights {
        let mut m = BTreeMap::new();
        m.insert("pelvis".into(), BonePose { pos: [0.16 * k, 0.04 * k, -0.10 * k], rot: [0.0, -24.0 * k, -10.0 * k], scale: [1.0; 3] });
        put_rot(&mut m, "torso", [12.0 * k, -16.0 * k, -8.0 * k]);
        put_rot(&mut m, "head", [-6.0 * k, 28.0 * k, 6.0 * k]);
        put_rot(&mut m, "leg_l", [-20.0 * k * leg_k, 0.0, 10.0 * k * leg_k]);
        put_rot(&mut m, "shin_l", [34.0 * k * leg_k, 0.0, 0.0]);
        put_rot(&mut m, "leg_r", [14.0 * k * leg_k, 0.0, -8.0 * k * leg_k]);
        put_rot(&mut m, "shin_r", [22.0 * k * leg_k, 0.0, 0.0]);
        put_rot(&mut m, "arm_l", [-20.0 * k, 10.0 * k, 22.0 * k]);
        put_rot(&mut m, "forearm_l", [-18.0 * k, 0.0, -12.0 * k]);
        put_rot(&mut m, "arm_r", [16.0 * k, -12.0 * k, -16.0 * k]);
        put_rot(&mut m, "forearm_r", [-10.0 * k, 0.0, 8.0 * k]);
        put_rot(&mut m, "weapon_r", [-12.0 * k, -10.0 * k, 8.0 * k]);
        put_rot(&mut m, "hair_tail", [18.0 * k, 26.0 * k, 10.0 * k]);
        put_rot(&mut m, "ribbon_l", [16.0 * k, 24.0 * k, 24.0 * k]);
        put_rot(&mut m, "ribbon_r", [16.0 * k, 24.0 * k, -10.0 * k]);
        let _ = stance;
        poses.push(m);
    }
    AnimationClip::new("dodge", 12, false, poses)
}

/// Sealed / confused staggered loop (`封印/混乱受控待机`, loop=true).
pub fn build_sealed_clip(stance: &HumanoidStance, has_long_skirt: bool) -> AnimationClip {
    let n = 8usize;
    let leg_k = if has_long_skirt { 0.45 } else { 1.0 };
    let mut poses = Vec::with_capacity(n);
    for i in 0..n {
        let (s, c) = tau_frac(i, n).sin_cos();
        let mut m = BTreeMap::new();
        m.insert("pelvis".into(), BonePose { pos: [0.025 * s, -0.035 + 0.008 * c, -0.01], rot: [0.0, 6.0 * s, 5.0 * c], scale: [1.0; 3] });
        put_target_rot(&mut m, "torso", [14.0 + 3.0 * c, 8.0 * s, 6.0 * c], stance.torso_rot, 1.0);
        put_rot(&mut m, "head", [16.0 + 5.0 * c, 18.0 * s, 10.0 * c]);
        put_rot(&mut m, "leg_l", [-8.0 * leg_k, 0.0, 2.0 * leg_k]);
        put_rot(&mut m, "shin_l", [16.0 * leg_k, 0.0, 0.0]);
        put_rot(&mut m, "leg_r", [-4.0 * leg_k, 0.0, -2.0 * leg_k]);
        put_rot(&mut m, "shin_r", [14.0 * leg_k, 0.0, 0.0]);
        put_target_rot(&mut m, "arm_l", [-8.0 + 4.0 * s, 12.0, 10.0], stance.arm_l_rot, 1.0);
        put_target_rot(&mut m, "forearm_l", [-56.0 + 6.0 * c, -12.0, -26.0], stance.forearm_l_rot, 1.0);
        put_target_rot(&mut m, "arm_r", [6.0 - 4.0 * s, -8.0, -16.0], stance.arm_r_rot, 1.0);
        put_target_rot(&mut m, "forearm_r", [-38.0 + 6.0 * c, 8.0, 14.0], stance.forearm_r_rot, 1.0);
        put_rot(&mut m, "weapon_r", [14.0 + 5.0 * c, 0.0, -6.0 * s]);
        put_rot(&mut m, "hair_tail", [12.0, -14.0 * s, -6.0 * c]);
        put_rot(&mut m, "ribbon_l", [8.0 * c, -10.0 * s, 10.0]);
        put_rot(&mut m, "ribbon_r", [-8.0 * c, -10.0 * s, -10.0]);
        poses.push(m);
    }
    AnimationClip::new("sealed", 6, true, poses)
}

/// Low-HP fatigued breathing stance (`濒危 <25% HP 喘息待机`, loop=true).
pub fn build_weak_idle_clip(stance: &HumanoidStance, has_long_skirt: bool) -> AnimationClip {
    let n = 8usize;
    let leg_k = if has_long_skirt { 0.45 } else { 1.0 };
    let mut poses = Vec::with_capacity(n);
    for i in 0..n {
        let (s, c) = tau_frac(i, n).sin_cos();
        let mut m = BTreeMap::new();
        m.insert("pelvis".into(), BonePose::pos(0.0, -0.055 + 0.014 * s, -0.02));
        put_target_rot(&mut m, "torso", [16.0 + 4.0 * s, 6.0, 2.0 * c], stance.torso_rot, 1.0);
        put_rot(&mut m, "head", [12.0 - 4.0 * s, -4.0, 2.0 * c]);
        put_rot(&mut m, "leg_l", [-16.0 * leg_k, 0.0, 3.0 * leg_k]);
        put_rot(&mut m, "shin_l", [28.0 * leg_k, 0.0, 0.0]);
        put_rot(&mut m, "leg_r", [8.0 * leg_k, 0.0, -3.0 * leg_k]);
        put_rot(&mut m, "shin_r", [22.0 * leg_k, 0.0, 0.0]);
        put_target_rot(&mut m, "arm_l", [-28.0, 22.0, 10.0], stance.arm_l_rot, 1.0);
        put_target_rot(&mut m, "forearm_l", [-78.0 - 4.0 * s, -22.0, -40.0], stance.forearm_l_rot, 1.0);
        put_rot(&mut m, "arm_r", [8.0 + 3.0 * s, 0.0, -4.0]);
        put_rot(&mut m, "forearm_r", [14.0 - 3.0 * s, 0.0, 0.0]);
        put_rot(&mut m, "weapon_r", [12.0 + 3.0 * s, 0.0, 4.0]);
        put_rot(&mut m, "hair_tail", [8.0 + 5.0 * s, 2.0 * c, 0.0]);
        put_rot(&mut m, "ribbon_l", [6.0 * s, 0.0, 6.0 * c]);
        put_rot(&mut m, "ribbon_r", [-6.0 * s, 0.0, -6.0 * c]);
        poses.push(m);
    }
    AnimationClip::new("weak_idle", 6, true, poses)
}

/// Medicine consumption / pet summoning hand gesture (`服药/结印召唤`, loop=false).
pub fn build_use_item_clip(stance: &HumanoidStance) -> AnimationClip {
    let n = 6usize;
    let mut poses = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / (n - 1) as f32;
        let lift = (PI * t).sin();
        let mut m = BTreeMap::new();
        m.insert("pelvis".into(), BonePose::pos(0.0, 0.018 * lift, 0.0));
        put_target_rot(&mut m, "torso", [-4.0, 14.0, 0.0], stance.torso_rot, lift);
        put_rot(&mut m, "head", [-8.0 * lift, 10.0 * lift, 0.0]);
        put_target_rot(&mut m, "arm_l", [-68.0, 18.0, 10.0], stance.arm_l_rot, lift);
        put_target_rot(&mut m, "forearm_l", [-86.0, -24.0, -34.0], stance.forearm_l_rot, lift);
        put_rot(&mut m, "arm_r", [12.0 * lift, -6.0 * lift, -10.0 * lift]);
        put_rot(&mut m, "forearm_r", [10.0 * lift, 0.0, 0.0]);
        put_rot(&mut m, "hair_tail", [12.0 * lift, -6.0 * lift, 0.0]);
        put_rot(&mut m, "ribbon_l", [-10.0 * lift, 0.0, 16.0 * lift]);
        put_rot(&mut m, "ribbon_r", [-10.0 * lift, 0.0, -16.0 * lift]);
        poses.push(m);
    }
    AnimationClip::new("use_item", 9, false, poses)
}

/// Low aerodynamic melee dash (`轻功突进冲锋`, loop=true).
pub fn build_dash_clip(wtype: &str, stance: &HumanoidStance, has_long_skirt: bool) -> AnimationClip {
    let n = 6usize;
    let stride_k = if has_long_skirt { 0.48 } else { 1.0 };
    let mut poses = Vec::with_capacity(n);
    for i in 0..n {
        let (s, c) = tau_frac(i, n).sin_cos();
        let mut m = BTreeMap::new();
        m.insert("pelvis".into(), BonePose { pos: [0.0, -0.045 + 0.032 * s.abs(), 0.04], rot: [6.0 - stance.pelvis_rot[0], 10.0 * s - stance.pelvis_rot[1], 3.0 * c], scale: [1.0; 3] });
        put_target_rot(&mut m, "torso", [18.0, -12.0 * s, 0.0], stance.torso_rot, 1.0);
        put_rot(&mut m, "head", [-14.0, 4.0 * s, 0.0]);
        put_target_rot(&mut m, "leg_l", [-38.0 * s * stride_k, 4.0, 2.0], stance.leg_l_rot, 1.0);
        put_target_rot(&mut m, "shin_l", [(16.0 + 38.0 * (-c).max(0.0)) * stride_k, 0.0, 0.0], stance.shin_l_rot, 1.0);
        put_target_rot(&mut m, "leg_r", [38.0 * s * stride_k, -4.0, -2.0], stance.leg_r_rot, 1.0);
        put_target_rot(&mut m, "shin_r", [(16.0 + 38.0 * c.max(0.0)) * stride_k, 0.0, 0.0], stance.shin_r_rot, 1.0);
        put_target_rot(&mut m, "arm_l", [-34.0 + 14.0 * s, 10.0, 20.0], stance.arm_l_rot, 1.0);
        put_target_rot(&mut m, "forearm_l", [-56.0, -12.0, -14.0], stance.forearm_l_rot, 1.0);
        match wtype {
            "spear" | "staff" => {
                put_target_rot(&mut m, "arm_r", [32.0 + 8.0 * s, -10.0, -26.0], stance.arm_r_rot, 1.0);
                put_target_rot(&mut m, "forearm_r", [-52.0, 8.0, 6.0], stance.forearm_r_rot, 1.0);
                put_target_rot(&mut m, "weapon_r", [96.0, -16.0, 12.0], stance.weapon_rot, 1.0);
            }
            "orb" | "fan" | "whisk" => {
                put_target_rot(&mut m, "arm_r", [24.0 + 6.0 * s, -12.0, -34.0], stance.arm_r_rot, 1.0);
                put_target_rot(&mut m, "forearm_r", [-34.0, 10.0, 8.0], stance.forearm_r_rot, 1.0);
                put_target_rot(&mut m, "weapon_r", [92.0, -26.0, 18.0], stance.weapon_rot, 1.0);
            }
            _ => {
                put_target_rot(&mut m, "arm_r", [38.0 + 8.0 * s, -12.0, -32.0], stance.arm_r_rot, 1.0);
                put_target_rot(&mut m, "forearm_r", [-18.0, 8.0, 4.0], stance.forearm_r_rot, 1.0);
                put_target_rot(&mut m, "weapon_r", [122.0, -22.0, 16.0], stance.weapon_rot, 1.0);
            }
        }
        put_rot(&mut m, "hair_tail", [34.0 + 8.0 * c.abs(), 6.0 * s, 0.0]);
        put_rot(&mut m, "ribbon_l", [38.0 + 8.0 * s, 0.0, 14.0 * c]);
        put_rot(&mut m, "ribbon_r", [38.0 - 8.0 * s, 0.0, -14.0 * c]);
        poses.push(m);
    }
    AnimationClip::new("dash", 12, true, poses)
}
