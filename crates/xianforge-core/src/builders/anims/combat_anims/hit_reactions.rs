//! Layered humanoid hit-reaction animation clips (`hit_light`, `hit_heavy`, `guard_hit`)
//! providing instantly readable visual separation between light grazes, heavy/crit knockbacks,
//! and braced weapon guards.

use std::collections::BTreeMap;

use crate::core::ir::{AnimationClip, BonePose};

use super::super::poses::{put_rot, put_target_rot, HumanoidStance};

/// Tier 1 (`hit_light`, 12fps, 6 frames): brisk upper-body & chin flinch snapping swiftly back to stance.
pub fn build_hit_light_clip(stance: &HumanoidStance, has_long_skirt: bool) -> AnimationClip {
    let leg_k = if has_long_skirt { 0.40 } else { 1.0 };
    let mut poses = Vec::with_capacity(6);
    for k in [0.65f32, 1.0, 0.58, 0.24, 0.06, 0.0] {
        let mut m = BTreeMap::new();
        m.insert("pelvis".into(), BonePose::pos(0.0, -0.015 * k, -0.045 * k));
        put_rot(&mut m, "torso", [-11.0 * k, 9.0 * k, 3.0 * k]);
        put_rot(&mut m, "head", [-14.0 * k, -7.0 * k, -3.0 * k]);
        put_rot(&mut m, "leg_l", [-6.0 * k * leg_k, 0.0, 0.0]);
        put_rot(&mut m, "shin_l", [12.0 * k * leg_k, 0.0, 0.0]);
        put_rot(&mut m, "arm_l", [-16.0 * k, 6.0 * k, 10.0 * k]);
        put_rot(&mut m, "forearm_l", [-18.0 * k, 0.0, -6.0 * k]);
        put_rot(&mut m, "arm_r", [8.0 * k, -5.0 * k, -10.0 * k]);
        put_rot(&mut m, "weapon_r", [-8.0 * k, 0.0, 6.0 * k]);
        put_rot(&mut m, "hair_tail", [-10.0 * k, 6.0 * k, 0.0]);
        let _ = stance;
        poses.push(m);
    }
    AnimationClip::new("hit_light", 12, false, poses)
}

/// Tier 3 (`hit_heavy`, 12fps, 10 frames): violent rear whip, flung arms, heavy stagger step & recovery.
pub fn build_hit_heavy_clip(
    wtype: &str,
    stance: &HumanoidStance,
    has_long_skirt: bool,
) -> AnimationClip {
    let leg_k = if has_long_skirt { 0.45 } else { 1.0 };
    let wpn_kick = if matches!(wtype, "spear" | "staff" | "hammer") {
        26.0
    } else {
        18.0
    };
    let mut poses = Vec::with_capacity(10);
    // (impact_whip, stagger_brace) across 10 frames: snap back -> hold recoil -> plant foot & recover
    let profile: [(f32, f32); 10] = [
        (0.75, 0.0),
        (1.00, 0.15),
        (0.96, 0.45),
        (0.84, 0.80),
        (0.68, 1.00),
        (0.50, 0.85),
        (0.32, 0.55),
        (0.18, 0.30),
        (0.06, 0.12),
        (0.00, 0.00),
    ];
    for (k, brace) in profile {
        let mut m = BTreeMap::new();
        m.insert(
            "pelvis".into(),
            BonePose::pos(0.0, -0.055 * k - 0.035 * brace, -0.16 * k - 0.05 * brace),
        );
        put_rot(&mut m, "torso", [-32.0 * k + 10.0 * brace, 22.0 * k, 8.0 * k]);
        put_rot(&mut m, "head", [-26.0 * k - 6.0 * brace, -16.0 * k, -7.0 * k]);
        put_rot(&mut m, "leg_l", [(-24.0 * k - 16.0 * brace) * leg_k, 8.0 * brace, 6.0 * k]);
        put_rot(&mut m, "shin_l", [(36.0 * k + 26.0 * brace) * leg_k, 0.0, 0.0]);
        put_rot(&mut m, "leg_r", [(20.0 * k + 18.0 * brace) * leg_k, -10.0 * brace, -6.0 * k]);
        put_rot(&mut m, "shin_r", [(24.0 * k + 18.0 * brace) * leg_k, 0.0, 0.0]);
        put_rot(&mut m, "arm_l", [-48.0 * k + 12.0 * brace, 18.0 * k, 32.0 * k]);
        put_rot(&mut m, "forearm_l", [-42.0 * k, 0.0, -18.0 * k]);
        put_rot(&mut m, "arm_r", [24.0 * k, -16.0 * k, -38.0 * k]);
        put_rot(&mut m, "forearm_r", [24.0 * k, 0.0, -14.0 * k]);
        put_rot(&mut m, "weapon_r", [-wpn_kick * k, 12.0 * k, 18.0 * k]);
        put_rot(&mut m, "hair_tail", [-28.0 * k + 14.0 * brace, 14.0 * k, 0.0]);
        put_rot(&mut m, "ribbon_l", [-24.0 * k, 10.0 * k, 22.0 * k]);
        put_rot(&mut m, "ribbon_r", [-24.0 * k, -10.0 * k, -22.0 * k]);
        let _ = stance;
        poses.push(m);
    }
    AnimationClip::new("hit_heavy", 12, false, poses)
}

/// Guarded hit shock absorption (`guard_hit`, 12fps, 7 frames): weapon ward absorbs impact recoil & re-braces.
pub fn build_guard_hit_clip(
    wtype: &str,
    stance: &HumanoidStance,
    has_long_skirt: bool,
) -> AnimationClip {
    let leg_k = if has_long_skirt { 0.45 } else { 1.0 };
    let (arm_l_b, fore_l_b, arm_r_b, fore_r_b, wpn_b) = match wtype {
        "spear" | "staff" => (
            [-48.0, 22.0, 14.0],
            [-70.0, -22.0, -34.0],
            [-24.0, 10.0, -26.0],
            [-76.0, 16.0, 24.0],
            [70.0, 26.0, -34.0],
        ),
        _ => (
            [-50.0, 20.0, 14.0],
            [-74.0, -20.0, -32.0],
            [-38.0, 22.0, -12.0],
            [-84.0, 20.0, 36.0],
            [66.0, 22.0, -54.0],
        ),
    };
    let mut poses = Vec::with_capacity(7);
    for shock in [0.85f32, 1.0, 0.72, 0.42, 0.18, 0.05, 0.0] {
        let mut m = BTreeMap::new();
        m.insert(
            "pelvis".into(),
            BonePose::pos(0.0, -0.055 - 0.025 * shock, -0.03 - 0.06 * shock),
        );
        put_target_rot(
            &mut m,
            "torso",
            [14.0 - 12.0 * shock, -14.0 + 10.0 * shock, 4.0 * shock],
            stance.torso_rot,
            1.0,
        );
        put_rot(&mut m, "head", [-10.0 - 6.0 * shock, 12.0 - 6.0 * shock, 0.0]);
        put_target_rot(&mut m, "leg_l", [(-26.0 - 8.0 * shock) * leg_k, 10.0, 6.0], stance.leg_l_rot, 1.0);
        put_target_rot(&mut m, "shin_l", [(36.0 + 10.0 * shock) * leg_k, 0.0, 0.0], stance.shin_l_rot, 1.0);
        put_target_rot(&mut m, "leg_r", [(18.0 + 6.0 * shock) * leg_k, -12.0, -6.0], stance.leg_r_rot, 1.0);
        put_target_rot(&mut m, "shin_r", [(24.0 + 6.0 * shock) * leg_k, 0.0, 0.0], stance.shin_r_rot, 1.0);
        put_target_rot(
            &mut m,
            "arm_l",
            [arm_l_b[0] - 10.0 * shock, arm_l_b[1] + 8.0 * shock, arm_l_b[2] + 6.0 * shock],
            stance.arm_l_rot,
            1.0,
        );
        put_target_rot(&mut m, "forearm_l", [fore_l_b[0] - 8.0 * shock, fore_l_b[1], fore_l_b[2]], stance.forearm_l_rot, 1.0);
        put_target_rot(
            &mut m,
            "arm_r",
            [arm_r_b[0] - 12.0 * shock, arm_r_b[1] - 8.0 * shock, arm_r_b[2] - 8.0 * shock],
            stance.arm_r_rot,
            1.0,
        );
        put_target_rot(&mut m, "forearm_r", [fore_r_b[0] - 10.0 * shock, fore_r_b[1], fore_r_b[2]], stance.forearm_r_rot, 1.0);
        put_target_rot(
            &mut m,
            "weapon_r",
            [wpn_b[0] - 14.0 * shock, wpn_b[1] + 6.0 * shock, wpn_b[2] + 8.0 * shock],
            stance.weapon_rot,
            1.0,
        );
        put_rot(&mut m, "hair_tail", [12.0 - 16.0 * shock, 6.0 * shock, 0.0]);
        poses.push(m);
    }
    AnimationClip::new("guard_hit", 12, false, poses)
}
