//! Procedural skeletal animation clips for articulated humanoids, NPCs, creatures, and items.

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use crate::core::ir::{AnimationClip, BonePose};

use super::attack_anims::{build_attack_clip, build_martial_attack_clips};
use super::cast_anims::{build_default_cast_clip, build_six_cast_clips};
use super::combat_anims::{
    build_dash_clip, build_dodge_clip, build_guard_clip, build_guard_hit_clip,
    build_hit_heavy_clip, build_hit_light_clip, build_revive_clip, build_ride_idle_clip,
    build_ride_walk_clip, build_sealed_clip, build_use_item_clip, build_victory_clip,
    build_weak_idle_clip,
};
use super::secondary_chain::populate_secondary_chains;
use crate::builders::face::expression_bone_for_anim;
use super::poses::{
    dead_right_arm_weapon_targets, humanoid_stance_for_weapon, lerp3, put_rot, put_target_rot,
    HumanoidStance,
};

type StagePose = ([f32; 3], [f32; 3], [f32; 3], f32, f32);

fn tau_frac(i: usize, n: usize) -> f32 {
    TAU * (i as f32 / n.max(1) as f32)
}

/// Grounded, origin-centered collapse + natural knocked-down held pose (`倒地保持姿势`).
///
/// Key guarantees:
/// - Body stays centered near `(x ≈ 0, z ≈ 0)` so all 8 directions stay cleanly inside the frame.
/// - Body stays strictly on top of the floor (`y >= 0`) instead of sinking underground.
/// - Natural bent-knee slumped posture with head turned aside (no rigid starfish T-pose).
/// - Weapon lies naturally flat on the ground beside the fallen right hand.
fn build_dead_clip(wtype: &str, stance: &HumanoidStance, has_long_skirt: bool) -> AnimationClip {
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

    // 6-stage collapse: buckle -> fall -> hit ground -> bounce settle -> relax -> HELD knocked-down pose
    let stages: &[StagePose] = &[
        ([0.0, 0.00, 0.05], [-10.0, 0.0, 1.5], [0.0, -0.09, -0.02], 0.25, 0.0),
        ([0.0, 0.10, 0.30], [-42.0, 0.0, 4.5], [0.0, -0.05, 0.00], 0.55, 0.0),
        ([0.0, 0.17, 0.58], [-76.0, 0.0, 6.5], [0.0, -0.01, 0.00], 0.85, 6.0),
        ([0.0, 0.19, 0.65], [-84.0, 0.0, 7.5], [0.0, 0.00, 0.00], 0.94, 2.5),
        ([0.0, 0.19, 0.67], [-86.0, 0.0, 8.0], [0.0, 0.00, 0.00], 0.98, 0.5),
        ([0.0, 0.19, 0.68], [-86.0, 0.0, 8.0], [0.0, 0.00, 0.00], 1.00, 0.0),
    ];

    let mut poses = Vec::with_capacity(stages.len());
    for &(rpos, rrot, ppos, w, bounce) in stages {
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
        put_target_rot(&mut m, "torso", [torso_down[0] + bounce * 0.5, torso_down[1], torso_down[2]], stance.torso_rot, w);
        put_rot(&mut m, "head", lerp3([-14.0, -6.0, 4.0], head_down, w));
        put_target_rot(&mut m, "leg_l", leg_l_down, stance.leg_l_rot, w);
        put_target_rot(&mut m, "shin_l", shin_l_down, stance.shin_l_rot, w);
        put_target_rot(&mut m, "leg_r", leg_r_down, stance.leg_r_rot, w);
        put_target_rot(&mut m, "shin_r", shin_r_down, stance.shin_r_rot, w);
        put_target_rot(&mut m, "arm_l", [arm_l_down[0] - bounce, arm_l_down[1], arm_l_down[2] + bounce], stance.arm_l_rot, w);
        put_target_rot(&mut m, "forearm_l", fore_l_down, stance.forearm_l_rot, w);
        put_target_rot(&mut m, "arm_r", [arm_r_down[0] - bounce, arm_r_down[1], arm_r_down[2] - bounce], stance.arm_r_rot, w);
        put_target_rot(&mut m, "forearm_r", fore_r_down, stance.forearm_r_rot, w);
        put_target_rot(&mut m, "weapon_r", wpn_down, stance.weapon_rot, w);
        put_rot(&mut m, "hair_tail", [-26.0 * w - bounce, 14.0 * w, 12.0 * w]);
        put_rot(&mut m, "ribbon_l", [-20.0 * w, 14.0 * w, (46.0 + bounce * 1.5) * w]);
        put_rot(&mut m, "ribbon_r", [-20.0 * w, -14.0 * w, (-46.0 - bounce * 1.5) * w]);
        poses.push(m);
    }

    AnimationClip::new("dead", 8, false, poses)
}

pub fn build_humanoid_animations(
    requested: &[String],
    weapon_type: &str,
    has_long_skirt: bool,
    enable_expressions: bool,
) -> BTreeMap<String, AnimationClip> {
    let wtype = weapon_type.to_lowercase();
    let stance = humanoid_stance_for_weapon(&wtype);
    let mut clips: BTreeMap<String, AnimationClip> = BTreeMap::new();

    for name in requested {
        match name.as_str() {
            "idle" => {
                let n = 8usize;
                let mut poses = Vec::with_capacity(n);
                for i in 0..n {
                    let a = tau_frac(i, n);
                    let (s, c) = a.sin_cos();
                    let mut m = BTreeMap::new();
                    m.insert("pelvis".into(), BonePose::pos(0.0, 0.010 * s, 0.0));
                    put_rot(&mut m, "leg_l", [1.6 * s, 0.0, 0.0]);
                    put_rot(&mut m, "shin_l", [-3.2 * s, 0.0, 0.0]);
                    put_rot(&mut m, "leg_r", [1.4 * s, 0.0, 0.0]);
                    put_rot(&mut m, "shin_r", [-2.8 * s, 0.0, 0.0]);
                    put_rot(&mut m, "torso", [1.8 * s, 1.4 * c, 0.0]);
                    put_rot(&mut m, "head", [-1.6 * s, 2.0 * c, 0.0]);
                    put_rot(&mut m, "arm_l", [-2.6 * s, 0.0, 2.0 * c]);
                    put_rot(&mut m, "forearm_l", [3.2 * s, 0.0, -1.5 * c]);
                    match wtype.as_str() {
                        "orb" => {
                            put_rot(&mut m, "arm_r", [-1.6 * s, 0.0, -1.5 * c]);
                            put_rot(&mut m, "forearm_r", [-3.5 * s, 2.5 * c, 1.5 * s]);
                            put_rot(&mut m, "weapon_r", [5.0 * s, 12.0 * c, 4.0 * s]);
                        }
                        "fan" => {
                            put_rot(&mut m, "arm_r", [-2.0 * s, 0.0, -1.8 * c]);
                            put_rot(&mut m, "forearm_r", [-4.5 * s, 3.0 * c, 2.5 * s]);
                            put_rot(&mut m, "weapon_r", [4.0 * s, 9.0 * c, 5.0 * s]);
                        }
                        "whisk" => {
                            put_rot(&mut m, "arm_r", [-1.8 * s, 0.0, -1.6 * c]);
                            put_rot(&mut m, "forearm_r", [-4.0 * s, 3.5 * c, 2.0 * s]);
                            put_rot(&mut m, "weapon_r", [5.5 * s, 6.0 * c, -3.5 * s]);
                        }
                        "ingot_prop" => {
                            put_rot(&mut m, "arm_r", [-1.5 * s, 0.0, -c]);
                            put_rot(&mut m, "forearm_r", [-4.0 * s, 0.0, 0.0]);
                            put_rot(&mut m, "weapon_r", [4.0 * s, 0.0, 0.0]);
                        }
                        _ => {
                            put_rot(&mut m, "arm_r", [2.4 * s, 0.0, -1.8 * c]);
                            put_rot(&mut m, "forearm_r", [-3.8 * s, 2.0 * c, 1.2 * c]);
                            put_rot(&mut m, "weapon_r", [3.2 * s, -2.0 * c, 1.8 * s]);
                        }
                    }
                    put_rot(&mut m, "hair_tail", [5.0 + 6.0 * s, 3.5 * c, 0.0]);
                    put_rot(&mut m, "ribbon_l", [8.0 * s, 0.0, 7.0 * c]);
                    put_rot(&mut m, "ribbon_r", [-8.0 * s, 0.0, -7.0 * c]);
                    poses.push(m);
                }
                clips.insert("idle".into(), AnimationClip::new("idle", 7, true, poses));
            }
            "walk" => {
                let n = 8usize;
                let mut poses = Vec::with_capacity(n);
                for i in 0..n {
                    let a = tau_frac(i, n);
                    let (s, c) = a.sin_cos();
                    let mut m = BTreeMap::new();
                    m.insert(
                        "pelvis".into(),
                        BonePose {
                            pos: [0.0, s.abs() * 0.036 - 0.010, 0.0],
                            rot: [
                                2.0 - stance.pelvis_rot[0],
                                7.5 * s - stance.pelvis_rot[1],
                                2.5 * c - stance.pelvis_rot[2],
                            ],
                            scale: [1.0; 3],
                        },
                    );
                    put_target_rot(&mut m, "torso", [8.0, -9.5 * s, 0.0], stance.torso_rot, 1.0);
                    put_rot(&mut m, "head", [-5.0, 3.0 * s, 0.0]);
                    // Articulated skirt_front/skirt_back unlocks natural stride for long robes (0.42 -> 0.78)!
                    let stride_k = if has_long_skirt { 0.78 } else { 1.0 };
                    put_target_rot(&mut m, "leg_l", [-30.0 * s * stride_k, 4.0, 2.0], stance.leg_l_rot, 1.0);
                    put_target_rot(&mut m, "shin_l", [(10.0 + 30.0 * (-c).max(0.0)) * stride_k, 0.0, 0.0], stance.shin_l_rot, 1.0);
                    put_target_rot(&mut m, "leg_r", [30.0 * s * stride_k, -4.0, -2.0], stance.leg_r_rot, 1.0);
                    put_target_rot(&mut m, "shin_r", [(10.0 + 30.0 * c.max(0.0)) * stride_k, 0.0, 0.0], stance.shin_r_rot, 1.0);
                    put_target_rot(&mut m, "arm_l", [24.0 * s - 4.0, 4.0, 18.0], stance.arm_l_rot, 1.0);
                    put_target_rot(&mut m, "forearm_l", [-46.0 - 12.0 * (-s).max(0.0), -8.0, -10.0], stance.forearm_l_rot, 1.0);
                    match wtype.as_str() {
                        // 剑/刀：持剑斜后掠疾步，流畅洒脱不戳腿
                        "sword" | "saber" => {
                            put_target_rot(&mut m, "arm_r", [22.0 + 10.0 * s, -10.0, -28.0], stance.arm_r_rot, 1.0);
                            put_target_rot(&mut m, "forearm_r", [-28.0 - 8.0 * s, 8.0, 4.0], stance.forearm_r_rot, 1.0);
                            put_target_rot(&mut m, "weapon_r", [112.0 + 6.0 * s, -26.0, 18.0], stance.weapon_rot, 1.0);
                        }
                        // 长枪/法杖：斜前冲锋持枪步态
                        "spear" | "staff" => {
                            put_target_rot(&mut m, "arm_r", [16.0 + 9.0 * s, -8.0, -24.0], stance.arm_r_rot, 1.0);
                            put_target_rot(&mut m, "forearm_r", [-48.0 - 6.0 * s, 8.0, 8.0], stance.forearm_r_rot, 1.0);
                            put_target_rot(&mut m, "weapon_r", [78.0 + 5.0 * s, -20.0, 14.0], stance.weapon_rot, 1.0);
                        }
                        // 折扇：轻盈凌波步，折扇轻护胸侧微曳
                        "orb" => {
                            put_target_rot(&mut m, "arm_r", [-8.0 + 4.0 * s, -6.0, -24.0], stance.arm_r_rot, 1.0);
                            put_target_rot(&mut m, "forearm_r", [-60.0 - 4.0 * s, 10.0, 14.0], stance.forearm_r_rot, 1.0);
                            put_target_rot(&mut m, "weapon_r", [18.0 + 5.0 * s, -10.0 + 8.0 * c, 8.0], stance.weapon_rot, 1.0);
                        }
                        "fan" => {
                            put_target_rot(&mut m, "arm_r", [-16.0 + 6.0 * s, -8.0, -24.0], stance.arm_r_rot, 1.0);
                            put_target_rot(&mut m, "forearm_r", [-72.0 - 5.0 * s, 14.0, 26.0], stance.forearm_r_rot, 1.0);
                            put_target_rot(&mut m, "weapon_r", [74.0 + 5.0 * c, -24.0 + 6.0 * s, 14.0], stance.weapon_rot, 1.0);
                        }
                        // 拂尘：道君御风步，拂尘稳抱臂侧
                        "whisk" => {
                            put_target_rot(&mut m, "arm_r", [-10.0 + 6.0 * s, -6.0, -22.0], stance.arm_r_rot, 1.0);
                            put_target_rot(&mut m, "forearm_r", [-70.0 - 4.0 * s, 12.0, 20.0], stance.forearm_r_rot, 1.0);
                            put_target_rot(&mut m, "weapon_r", [86.0 + 6.0 * s, -20.0, 16.0], stance.weapon_rot, 1.0);
                        }
                        _ => {
                            put_target_rot(&mut m, "arm_r", [-22.0 * s - 4.0, -4.0, -20.0], stance.arm_r_rot, 1.0);
                            put_target_rot(&mut m, "forearm_r", [-46.0 - 10.0 * s.max(0.0), 8.0, 8.0], stance.forearm_r_rot, 1.0);
                        }
                    }
                    put_rot(&mut m, "hair_tail", [18.0 + 9.0 * c.abs(), 7.0 * s, 0.0]);
                    put_rot(&mut m, "ribbon_l", [18.0 + 10.0 * s, 0.0, 12.0 * c]);
                    put_rot(&mut m, "ribbon_r", [18.0 - 10.0 * s, 0.0, -12.0 * c]);
                    poses.push(m);
                }
                clips.insert("walk".into(), AnimationClip::new("walk", 10, true, poses));
            }
            "attack" => {
                clips.insert("attack".into(), build_attack_clip(&wtype, &stance, has_long_skirt));
                for (k, v) in build_martial_attack_clips(&wtype, &stance, has_long_skirt) {
                    clips.entry(k).or_insert(v);
                }
            }
            "attack_combo_1"
            | "attack_combo_2"
            | "attack_combo_3"
            | "attack_aoe"
            | "attack_pierce"
            | "charge_iaido"
            | "counter_attack" => {
                if let Some(c) =
                    build_martial_attack_clips(&wtype, &stance, has_long_skirt).remove(name.as_str())
                {
                    clips.insert(name.clone(), c);
                }
            }
            "cast" => {
                clips.insert("cast".into(), build_default_cast_clip(&wtype, &stance, has_long_skirt));
                for (k, v) in build_six_cast_clips(&stance, has_long_skirt) {
                    clips.entry(k).or_insert(v);
                }
            }
            "cast_seal"
            | "cast_heal"
            | "cast_buff"
            | "cast_magic_aoe"
            | "cast_artifact"
            | "summon_pet" => {
                if let Some(c) = build_six_cast_clips(&stance, has_long_skirt).remove(name.as_str()) {
                    clips.insert(name.clone(), c);
                }
            }
            "hit" => {
                let leg_k = if has_long_skirt { 0.40 } else { 1.0 };
                let mut poses = Vec::new();
                for k in [0.55f32, 1.0, 0.72, 0.30, 0.05] {
                    let mut m = BTreeMap::new();
                    m.insert("pelvis".into(), BonePose::pos(0.0, -0.03 * k, -0.09 * k));
                    put_rot(&mut m, "torso", [-18.0 * k, 14.0 * k, 4.0 * k]);
                    put_rot(&mut m, "head", [-16.0 * k, -10.0 * k, -4.0 * k]);
                    put_rot(&mut m, "leg_l", [-12.0 * k * leg_k, 0.0, 0.0]);
                    put_rot(&mut m, "shin_l", [22.0 * k * leg_k, 0.0, 0.0]);
                    put_rot(&mut m, "leg_r", [10.0 * k * leg_k, 0.0, 0.0]);
                    put_rot(&mut m, "shin_r", [16.0 * k * leg_k, 0.0, 0.0]);
                    put_rot(&mut m, "arm_l", [-28.0 * k, 10.0 * k, 16.0 * k]);
                    put_rot(&mut m, "forearm_l", [-32.0 * k, 0.0, -12.0 * k]);
                    put_rot(&mut m, "arm_r", [14.0 * k, -8.0 * k, -22.0 * k]);
                    put_rot(&mut m, "forearm_r", [16.0 * k, 0.0, -8.0 * k]);
                    put_rot(&mut m, "weapon_r", [-12.0 * k, 0.0, 10.0 * k]);
                    put_rot(&mut m, "hair_tail", [-12.0 * k, 8.0 * k, 0.0]);
                    poses.push(m);
                }
                clips.insert("hit".into(), AnimationClip::new("hit", 11, false, poses));
                clips.insert("hit_light".into(), build_hit_light_clip(&stance, has_long_skirt));
                clips.insert("hit_heavy".into(), build_hit_heavy_clip(&wtype, &stance, has_long_skirt));
                clips.insert("guard_hit".into(), build_guard_hit_clip(&wtype, &stance, has_long_skirt));
            }
            "hit_light" => {
                clips.insert("hit_light".into(), build_hit_light_clip(&stance, has_long_skirt));
            }
            "hit_heavy" => {
                clips.insert("hit_heavy".into(), build_hit_heavy_clip(&wtype, &stance, has_long_skirt));
            }
            "guard_hit" => {
                clips.insert("guard_hit".into(), build_guard_hit_clip(&wtype, &stance, has_long_skirt));
            }
            "dead" => {
                clips.insert("dead".into(), build_dead_clip(&wtype, &stance, has_long_skirt));
            }
            "guard" => {
                clips.insert("guard".into(), build_guard_clip(&wtype, &stance, has_long_skirt));
            }
            "revive" => {
                clips.insert("revive".into(), build_revive_clip(&wtype, &stance, has_long_skirt));
            }
            "dodge" => {
                clips.insert("dodge".into(), build_dodge_clip(&stance, has_long_skirt));
            }
            "sealed" => {
                clips.insert("sealed".into(), build_sealed_clip(&stance, has_long_skirt));
            }
            "weak_idle" => {
                clips.insert("weak_idle".into(), build_weak_idle_clip(&stance, has_long_skirt));
            }
            "use_item" => {
                clips.insert("use_item".into(), build_use_item_clip(&stance));
            }
            "dash" => {
                clips.insert("dash".into(), build_dash_clip(&wtype, &stance, has_long_skirt));
            }
            "victory" => {
                clips.insert("victory".into(), build_victory_clip(&wtype, &stance, has_long_skirt));
            }
            "ride_idle" => {
                clips.insert("ride_idle".into(), build_ride_idle_clip(&stance, has_long_skirt));
            }
            "ride_walk" => {
                clips.insert("ride_walk".into(), build_ride_walk_clip(&stance, has_long_skirt));
            }
            "talk" => {
                let n = 6usize;
                let mut poses = Vec::with_capacity(n);
                for i in 0..n {
                    let a = tau_frac(i, n);
                    let (s, c) = a.sin_cos();
                    let mut m = BTreeMap::new();
                    m.insert("pelvis".into(), BonePose::pos(0.0, 0.008 * s, 0.0));
                    put_rot(&mut m, "torso", [2.5 * s, 3.5 * c, 0.0]);
                    put_rot(&mut m, "head", [6.5 * s, 5.5 * c, 2.5 * s]);
                    match wtype.as_str() {
                        // 铁匠：左手豪爽比划交谈，右手持锤稳重微沉（绝不砸脸！）
                        "hammer" => {
                            put_rot(&mut m, "arm_l", [-32.0 - 12.0 * s, 8.0 * c, -6.0]);
                            put_rot(&mut m, "forearm_l", [-18.0 - 10.0 * c, 0.0, 14.0]);
                            put_rot(&mut m, "arm_r", [4.0 * s, 0.0, -2.0 * c]);
                            put_rot(&mut m, "forearm_r", [-5.0 * s, 0.0, 0.0]);
                            put_rot(&mut m, "weapon_r", [3.0 * s, 0.0, 0.0]);
                        }
                        // 掌柜：欢喜轻掂金元宝，左手热情迎客
                        "ingot_prop" => {
                            put_rot(&mut m, "arm_l", [-24.0 - 10.0 * s, 6.0 * c, 6.0]);
                            put_rot(&mut m, "forearm_l", [-16.0 - 8.0 * c, 0.0, 10.0]);
                            put_rot(&mut m, "arm_r", [-6.0 * s, 0.0, 0.0]);
                            put_rot(&mut m, "forearm_r", [-8.0 * s, 0.0, 0.0]);
                            put_rot(&mut m, "weapon_r", [14.0 * s, 0.0, 0.0]);
                        }
                        // 太上师尊：和蔼轻拂拂尘，左手微扬点化
                        "whisk" => {
                            put_rot(&mut m, "arm_l", [-12.0 - 8.0 * s, 6.0 * c, 4.0]);
                            put_rot(&mut m, "forearm_l", [-10.0 + 6.0 * c, 0.0, 6.0]);
                            put_rot(&mut m, "arm_r", [-8.0 - 6.0 * s, 4.0 * c, -4.0]);
                            put_rot(&mut m, "forearm_r", [-10.0 * s, 8.0 * c, 6.0 * s]);
                            put_rot(&mut m, "weapon_r", [12.0 * s, 10.0 * c, -6.0 * s]);
                        }
                        _ => {
                            put_rot(&mut m, "arm_l", [-18.0 - 10.0 * s, 6.0 * c, 6.0]);
                            put_rot(&mut m, "forearm_l", [-14.0 - 8.0 * c, 0.0, 8.0]);
                            put_rot(&mut m, "arm_r", [-14.0 - 8.0 * s, 4.0 * c, -4.0]);
                            put_rot(&mut m, "forearm_r", [-10.0 * s, 0.0, 4.0]);
                        }
                    }
                    poses.push(m);
                }
                clips.insert("talk".into(), AnimationClip::new("talk", 6, true, poses));
            }
            _ => {}
        }
    }
    for clip in clips.values_mut() {
        populate_secondary_chains(clip);
    }
    if enable_expressions {
        let hide_pose = BonePose { pos: [0.0; 3], rot: [0.0; 3], scale: [0.0; 3] };
        for (clip_name, clip) in &mut clips {
            if expression_bone_for_anim(clip_name) != "face_normal" {
                for frame_pose in &mut clip.frame_poses {
                    frame_pose.insert("face_normal".into(), hide_pose);
                }
            }
        }
    }
    clips
}

pub fn build_creature_animations(archetype: &str, requested: &[String]) -> BTreeMap<String, AnimationClip> {
    super::creature_anims::build_creature_animations(archetype, requested)
}

pub fn build_item_animations(requested: &[String]) -> BTreeMap<String, AnimationClip> {
    let mut clips = BTreeMap::new();
    for name in requested {
        if name == "idle" {
            let n = 6;
            let mut poses = Vec::with_capacity(n);
            for i in 0..n {
                let a = tau_frac(i, n);
                let mut m = BTreeMap::new();
                m.insert("item_root".into(), BonePose { pos: [0.0, 0.035 * a.sin(), 0.0], rot: [0.0, 9.0 * a.sin(), 0.0], scale: [1.0; 3] });
                poses.push(m);
            }
            clips.insert("idle".into(), AnimationClip::new("idle", 6, true, poses));
        } else if name == "spin" {
            let n = 8;
            let mut poses = Vec::with_capacity(n);
            for i in 0..n {
                let a = tau_frac(i, n);
                let mut m = BTreeMap::new();
                m.insert("item_root".into(), BonePose { pos: [0.0, 0.02 * a.sin(), 0.0], rot: [0.0, i as f32 * (360.0 / n as f32), 0.0], scale: [1.0; 3] });
                poses.push(m);
            }
            clips.insert("spin".into(), AnimationClip::new("spin", 8, true, poses));
        }
    }
    clips
}
