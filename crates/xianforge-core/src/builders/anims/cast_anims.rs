//! 6 Differentiated Guofeng Casting Choreographies (`14–16` frames @ 24 fps) using the
//! stratified `pelvis -> spine -> torso -> chest` rig, `weapon_l` off-hand mudra socket,
//! asymmetric Windup -> Release -> Poise timing, and explicit `VfxCue` / `SfxCue` events:
//! - `cast_seal` (灵虚掐诀凝符 -> 拂袖疾甩符印 -> 点指镇压)
//! - `cast_heal` (拂尘/法杖扬起画弧 -> 柔腕轻洒甘露 -> 慈光定势)
//! - `cast_buff` (双手合印聚气 -> 展臂向天立阵 -> 灵波外扩)
//! - `cast_magic_aoe` (玄雷下蹲引雷/压掌召火 -> 爆冲昂首释放)
//! - `cast_artifact` (双掌凌空托举 -> 灵力灌注御器腾空 -> 指引镇敌)
//! - `summon_pet` (单指凌空画召灵阵 -> 顿地唤灵登场)

use std::collections::BTreeMap;

use crate::core::anim_events::AnimEvent;
use crate::core::ir::{AnimationClip, BonePose};

use super::poses::{lerp3, put_rot, put_target_rot, HumanoidStance};

/// Canonical list of all 6 differentiated non-melee casting & summon animation clips.
pub const ALL_CAST_ANIM_CLIPS: [&str; 6] = [
    "cast_seal",
    "cast_heal",
    "cast_buff",
    "cast_magic_aoe",
    "cast_artifact",
    "summon_pet",
];

#[derive(Clone, Copy)]
struct CastKf {
    pelvis_pos: [f32; 3],
    spine: [f32; 3],
    torso: [f32; 3],
    chest: [f32; 3],
    head: [f32; 3],
    leg_l: [f32; 3],
    shin_l: [f32; 3],
    leg_r: [f32; 3],
    shin_r: [f32; 3],
    arm_l: [f32; 3],
    forearm_l: [f32; 3],
    weapon_l: [f32; 3],
    arm_r: [f32; 3],
    forearm_r: [f32; 3],
    weapon_r: [f32; 3],
    vfx_scale: f32,
    vfx_yaw: f32,
}

#[allow(clippy::too_many_arguments)]
const fn ckf(
    pelvis_pos: [f32; 3],
    spine: [f32; 3],
    torso: [f32; 3],
    chest: [f32; 3],
    head: [f32; 3],
    leg_l: [f32; 3],
    shin_l: [f32; 3],
    leg_r: [f32; 3],
    shin_r: [f32; 3],
    arm_l: [f32; 3],
    forearm_l: [f32; 3],
    weapon_l: [f32; 3],
    arm_r: [f32; 3],
    forearm_r: [f32; 3],
    weapon_r: [f32; 3],
    vfx_scale: f32,
    vfx_yaw: f32,
) -> CastKf {
    CastKf {
        pelvis_pos,
        spine,
        torso,
        chest,
        head,
        leg_l,
        shin_l,
        leg_r,
        shin_r,
        arm_l,
        forearm_l,
        weapon_l,
        arm_r,
        forearm_r,
        weapon_r,
        vfx_scale,
        vfx_yaw,
    }
}

fn rest_ckf(stance: &HumanoidStance, vfx_yaw: f32) -> CastKf {
    ckf(
        [0.0; 3],
        [0.0; 3],
        stance.torso_rot,
        [0.0; 3],
        [0.0; 3],
        stance.leg_l_rot,
        stance.shin_l_rot,
        stance.leg_r_rot,
        stance.shin_r_rot,
        stance.arm_l_rot,
        stance.forearm_l_rot,
        [0.0; 3],
        stance.arm_r_rot,
        stance.forearm_r_rot,
        stance.weapon_rot,
        0.55,
        vfx_yaw,
    )
}

fn lerp_ckf(a: &CastKf, b: &CastKf, t: f32) -> CastKf {
    let u = t.clamp(0.0, 1.0);
    let s = u * u * (3.0 - 2.0 * u);
    CastKf {
        pelvis_pos: lerp3(a.pelvis_pos, b.pelvis_pos, s),
        spine: lerp3(a.spine, b.spine, s),
        torso: lerp3(a.torso, b.torso, s),
        chest: lerp3(a.chest, b.chest, s),
        head: lerp3(a.head, b.head, s),
        leg_l: lerp3(a.leg_l, b.leg_l, s),
        shin_l: lerp3(a.shin_l, b.shin_l, s),
        leg_r: lerp3(a.leg_r, b.leg_r, s),
        shin_r: lerp3(a.shin_r, b.shin_r, s),
        arm_l: lerp3(a.arm_l, b.arm_l, s),
        forearm_l: lerp3(a.forearm_l, b.forearm_l, s),
        weapon_l: lerp3(a.weapon_l, b.weapon_l, s),
        arm_r: lerp3(a.arm_r, b.arm_r, s),
        forearm_r: lerp3(a.forearm_r, b.forearm_r, s),
        weapon_r: lerp3(a.weapon_r, b.weapon_r, s),
        vfx_scale: a.vfx_scale + (b.vfx_scale - a.vfx_scale) * s,
        vfx_yaw: a.vfx_yaw + (b.vfx_yaw - a.vfx_yaw) * u,
    }
}

fn compile_cast_clip(
    name: &str,
    anchors: &[(f32, CastKf)],
    total_frames: usize,
    fps: u32,
    stance: &HumanoidStance,
    has_long_skirt: bool,
    events: Vec<AnimEvent>,
) -> AnimationClip {
    let n = total_frames.max(12);
    let denom = (n - 1) as f32;
    let leg_k = if has_long_skirt { 0.78 } else { 1.0 };
    let mut poses = Vec::with_capacity(n);

    for i in 0..n {
        let t = (i as f32) / denom;
        let k = sample_cast_anchors(anchors, t);
        let mut m = BTreeMap::new();
        m.insert(
            "pelvis".into(),
            BonePose::pos(k.pelvis_pos[0], k.pelvis_pos[1].max(-0.085), k.pelvis_pos[2]),
        );
        put_rot(&mut m, "spine", k.spine);
        put_target_rot(&mut m, "torso", k.torso, stance.torso_rot, 1.0);
        put_rot(&mut m, "chest", k.chest);
        put_rot(&mut m, "head", k.head);
        put_target_rot(&mut m, "leg_l", k.leg_l, stance.leg_l_rot, leg_k);
        put_target_rot(&mut m, "shin_l", k.shin_l, stance.shin_l_rot, leg_k);
        put_target_rot(&mut m, "leg_r", k.leg_r, stance.leg_r_rot, leg_k);
        put_target_rot(&mut m, "shin_r", k.shin_r, stance.shin_r_rot, leg_k);
        put_target_rot(&mut m, "arm_l", k.arm_l, stance.arm_l_rot, 1.0);
        put_target_rot(&mut m, "forearm_l", k.forearm_l, stance.forearm_l_rot, 1.0);
        put_rot(&mut m, "weapon_l", k.weapon_l);
        put_target_rot(&mut m, "arm_r", k.arm_r, stance.arm_r_rot, 1.0);
        put_target_rot(&mut m, "forearm_r", k.forearm_r, stance.forearm_r_rot, 1.0);
        put_target_rot(&mut m, "weapon_r", k.weapon_r, stance.weapon_rot, 1.0);
        let lift_s = (k.pelvis_pos[1] * 140.0 + k.pelvis_pos[2] * 90.0).clamp(-10.0, 26.0);
        let twist_y = -(k.spine[1] + k.chest[1]) * 0.45;
        put_rot(&mut m, "hair_tail", [10.0 + lift_s * 0.75, twist_y, 0.0]);
        put_rot(&mut m, "ribbon_l", [-8.0 + lift_s * 0.65, twist_y * 0.8, (18.0 + lift_s * 0.5).clamp(10.0, 34.0)]);
        put_rot(&mut m, "ribbon_r", [-8.0 + lift_s * 0.65, twist_y * 0.8, (-18.0 - lift_s * 0.5).clamp(-34.0, -10.0)]);
        m.insert(
            "vfx_cast".into(),
            BonePose {
                pos: [0.0; 3],
                rot: [0.0, k.vfx_yaw, 0.0],
                scale: [k.vfx_scale, 1.0, k.vfx_scale],
            },
        );
        poses.push(m);
    }

    AnimationClip::new(name, fps, false, poses).with_events(events)
}

fn sample_cast_anchors(anchors: &[(f32, CastKf)], t: f32) -> CastKf {
    if t <= anchors[0].0 || anchors.len() == 1 {
        return anchors[0].1;
    }
    for win in anchors.windows(2) {
        if t <= win[1].0 {
            let span = (win[1].0 - win[0].0).max(1e-5);
            return lerp_ckf(&win[0].1, &win[1].1, (t - win[0].0) / span);
        }
    }
    anchors[anchors.len() - 1].1
}

/// 1. `cast_seal` (灵虚掐诀凝符 -> 拂袖疾甩符印 -> 点指镇压)
fn build_cast_seal(stance: &HumanoidStance, has_long_skirt: bool) -> AnimationClip {
    let anchors = [
        (0.00, rest_ckf(stance, 0.0)),
        (0.24, ckf([0.0, -0.036, -0.042], [4.0, -16.0, -2.0], [2.0, -12.0, 0.0], [-4.0, -18.0, -3.0], [-4.0, 14.0, 0.0], [-14.0, 8.0, 3.0], [24.0, 0.0, 0.0], [10.0, -10.0, -3.0], [20.0, 0.0, 0.0], [-56.0, 26.0, 14.0], [-92.0, -18.0, -36.0], [24.0, -18.0, 12.0], [-42.0, -20.0, -54.0], [-64.0, 16.0, 18.0], [62.0, -20.0, -18.0], 0.85, 65.0)),
        (0.42, ckf([0.0, 0.024, 0.075], [8.0, 14.0, 2.0], [4.0, 18.0, 0.0], [6.0, 26.0, 4.0], [-6.0, -16.0, 0.0], [-22.0, 6.0, 3.0], [26.0, 0.0, 0.0], [16.0, -8.0, -3.0], [14.0, 0.0, 0.0], [-94.0, -4.0, 6.0], [-8.0, -4.0, -6.0], [52.0, 12.0, -8.0], [-36.0, -36.0, -76.0], [-18.0, 8.0, -14.0], [112.0, -34.0, 26.0], 1.28, 170.0)),
        (0.56, ckf([0.0, 0.030, 0.095], [10.0, 18.0, 3.0], [6.0, 22.0, 0.0], [8.0, 34.0, 5.0], [-8.0, -20.0, 0.0], [-24.0, 6.0, 3.0], [28.0, 0.0, 0.0], [18.0, -8.0, -3.0], [14.0, 0.0, 0.0], [-102.0, -8.0, 4.0], [-4.0, 0.0, -4.0], [60.0, 16.0, -10.0], [-24.0, -42.0, -82.0], [-14.0, 6.0, -18.0], [122.0, -38.0, 30.0], 1.32, 235.0)),
        (0.78, ckf([0.0, 0.010, 0.036], [4.0, 8.0, 1.0], [2.0, 12.0, 0.0], [2.0, 12.0, 1.0], [-3.0, -8.0, 0.0], [-12.0, 6.0, 3.0], [14.0, 0.0, 0.0], [8.0, -8.0, -3.0], [10.0, 0.0, 0.0], [-52.0, 4.0, 14.0], [-44.0, -10.0, -18.0], [18.0, 4.0, 0.0], [-18.0, -20.0, -44.0], [-48.0, 12.0, 6.0], [88.0, -24.0, 16.0], 0.90, 310.0)),
        (1.00, rest_ckf(stance, 360.0)),
    ];
    compile_cast_clip(
        "cast_seal",
        &anchors,
        14,
        24,
        stance,
        has_long_skirt,
        vec![
            AnimEvent::vfx_cue(0.22, "seal_gather"),
            AnimEvent::vfx_cue(0.46, "seal_flick_release"),
            AnimEvent::sfx_cue(0.46, "sfx_seal_talisman"),
        ],
    )
}

/// 2. `cast_heal` (拂尘/法杖扬起画弧 -> 柔腕轻洒甘露 -> 慈光定势)
fn build_cast_heal(stance: &HumanoidStance, has_long_skirt: bool) -> AnimationClip {
    let anchors = [
        (0.00, rest_ckf(stance, 0.0)),
        (0.22, ckf([0.0, 0.030, -0.015], [-4.0, -10.0, -3.0], [-4.0, -6.0, 0.0], [-6.0, -12.0, -4.0], [-6.0, 8.0, -3.0], [4.0, 6.0, 3.0], [14.0, 0.0, 0.0], [8.0, -6.0, -3.0], [10.0, 0.0, 0.0], [-48.0, 18.0, 26.0], [-62.0, -12.0, -20.0], [-18.0, 12.0, 8.0], [-108.0, -14.0, -42.0], [-36.0, 10.0, -8.0], [54.0, -18.0, -20.0], 0.88, 60.0)),
        (0.46, ckf([0.0, 0.088, 0.032], [-6.0, 8.0, 3.0], [-6.0, 12.0, 0.0], [-10.0, 14.0, 5.0], [-10.0, -6.0, 4.0], [10.0, 8.0, 4.0], [18.0, 0.0, 0.0], [14.0, -8.0, -4.0], [12.0, 0.0, 0.0], [-82.0, -8.0, 34.0], [-24.0, -8.0, -10.0], [32.0, -14.0, 16.0], [-128.0, 18.0, -16.0], [-18.0, 14.0, 10.0], [86.0, -26.0, 24.0], 1.26, 175.0)),
        (0.66, ckf([0.0, 0.072, 0.042], [-4.0, 14.0, 2.0], [-4.0, 16.0, 0.0], [-6.0, 16.0, 3.0], [-6.0, -8.0, 2.0], [8.0, 6.0, 3.0], [14.0, 0.0, 0.0], [10.0, -6.0, -3.0], [10.0, 0.0, 0.0], [-68.0, -16.0, 44.0], [-18.0, -6.0, -8.0], [26.0, -18.0, 12.0], [-74.0, 26.0, -38.0], [-28.0, 12.0, 14.0], [104.0, -32.0, 28.0], 1.22, 250.0)),
        (0.84, ckf([0.0, 0.025, 0.016], [-2.0, 6.0, 1.0], [-1.0, 10.0, 0.0], [-2.0, 6.0, 1.0], [-2.0, -4.0, 0.0], [2.0, 6.0, 3.0], [10.0, 0.0, 0.0], [6.0, -6.0, -3.0], [8.0, 0.0, 0.0], [-36.0, 2.0, 24.0], [-44.0, -10.0, -16.0], [8.0, -6.0, 4.0], [-34.0, 4.0, -30.0], [-52.0, 12.0, 12.0], [84.0, -24.0, 16.0], 0.85, 315.0)),
        (1.00, rest_ckf(stance, 360.0)),
    ];
    compile_cast_clip(
        "cast_heal",
        &anchors,
        14,
        24,
        stance,
        has_long_skirt,
        vec![
            AnimEvent::vfx_cue(0.22, "heal_arc"),
            AnimEvent::vfx_cue(0.50, "heal_dew_release"),
            AnimEvent::sfx_cue(0.50, "sfx_heal_aura"),
        ],
    )
}

/// 3. `cast_buff` (双手合印聚气 -> 展臂向天立阵 -> 灵波外扩)
fn build_cast_buff(stance: &HumanoidStance, has_long_skirt: bool) -> AnimationClip {
    let anchors = [
        (0.00, rest_ckf(stance, 0.0)),
        (0.26, ckf([0.0, -0.044, -0.024], [8.0, 0.0, 0.0], [6.0, 2.0, 0.0], [10.0, 0.0, 0.0], [8.0, 0.0, 0.0], [-18.0, 8.0, 4.0], [28.0, 0.0, 0.0], [12.0, -8.0, -4.0], [24.0, 0.0, 0.0], [-54.0, 38.0, -10.0], [-88.0, -24.0, -42.0], [16.0, -24.0, 0.0], [-54.0, -38.0, 10.0], [-88.0, 24.0, 42.0], [42.0, 18.0, -22.0], 0.72, 48.0)),
        (0.48, ckf([0.0, 0.056, 0.030], [-10.0, 0.0, 0.0], [-8.0, 4.0, 0.0], [-18.0, 0.0, 0.0], [-16.0, 0.0, 0.0], [6.0, 10.0, 5.0], [12.0, 0.0, 0.0], [6.0, -10.0, -5.0], [10.0, 0.0, 0.0], [-88.0, -24.0, 68.0], [-14.0, -6.0, -8.0], [-20.0, 18.0, 26.0], [-88.0, 24.0, -68.0], [-14.0, 6.0, 8.0], [66.0, -28.0, -26.0], 1.36, 175.0)),
        (0.68, ckf([0.0, 0.044, 0.026], [-8.0, 0.0, 0.0], [-6.0, 4.0, 0.0], [-12.0, 0.0, 0.0], [-10.0, 0.0, 0.0], [4.0, 8.0, 4.0], [12.0, 0.0, 0.0], [6.0, -8.0, -4.0], [10.0, 0.0, 0.0], [-72.0, -20.0, 62.0], [-24.0, -8.0, -10.0], [-14.0, 12.0, 20.0], [-72.0, 20.0, -62.0], [-24.0, 8.0, 10.0], [72.0, -24.0, -16.0], 1.24, 260.0)),
        (1.00, rest_ckf(stance, 360.0)),
    ];
    compile_cast_clip(
        "cast_buff",
        &anchors,
        14,
        24,
        stance,
        has_long_skirt,
        vec![
            AnimEvent::vfx_cue(0.24, "buff_clasp"),
            AnimEvent::vfx_cue(0.48, "buff_aura_expand"),
            AnimEvent::sfx_cue(0.48, "sfx_buff_shield"),
        ],
    )
}

/// 4. `cast_magic_aoe` (玄雷下蹲蓄力 -> 爆冲昂首引雷 -> 压掌轰落)
fn build_cast_magic_aoe(stance: &HumanoidStance, has_long_skirt: bool) -> AnimationClip {
    let anchors = [
        (0.00, rest_ckf(stance, 0.0)),
        (0.22, ckf([0.0, -0.072, -0.055], [16.0, -12.0, 0.0], [14.0, -10.0, 0.0], [14.0, -14.0, 0.0], [12.0, 10.0, 0.0], [-30.0, 12.0, 6.0], [52.0, 0.0, 0.0], [22.0, -12.0, -6.0], [44.0, 0.0, 0.0], [-38.0, 22.0, 18.0], [-84.0, -18.0, -32.0], [18.0, -14.0, 8.0], [-38.0, -22.0, -18.0], [-84.0, 18.0, 32.0], [44.0, -12.0, 12.0], 0.92, 60.0)),
        (0.42, ckf([0.0, 0.155, 0.030], [-14.0, 4.0, 0.0], [-14.0, 8.0, 0.0], [-22.0, 8.0, 0.0], [-24.0, -4.0, 0.0], [14.0, 8.0, 5.0], [26.0, 0.0, 0.0], [18.0, -8.0, -5.0], [22.0, 0.0, 0.0], [-152.0, -12.0, 32.0], [-12.0, -6.0, -8.0], [-32.0, 8.0, 18.0], [-156.0, 12.0, -32.0], [-10.0, 6.0, 8.0], [24.0, -14.0, -18.0], 1.48, 185.0)),
        (0.56, ckf([0.0, 0.012, 0.115], [16.0, 16.0, 2.0], [14.0, 22.0, 0.0], [16.0, 20.0, 3.0], [-10.0, -14.0, 0.0], [-28.0, 6.0, 5.0], [36.0, 0.0, 0.0], [22.0, -10.0, -5.0], [22.0, 0.0, 0.0], [-74.0, -4.0, 18.0], [-14.0, -6.0, -10.0], [54.0, 6.0, -6.0], [-68.0, 12.0, -24.0], [-16.0, 8.0, 8.0], [134.0, -18.0, 16.0], 1.56, 265.0)),
        (0.78, ckf([0.0, -0.012, 0.048], [6.0, 8.0, 0.0], [5.0, 12.0, 0.0], [4.0, 8.0, 0.0], [-4.0, -6.0, 0.0], [-14.0, 6.0, 4.0], [18.0, 0.0, 0.0], [10.0, -8.0, -4.0], [12.0, 0.0, 0.0], [-38.0, 4.0, 20.0], [-46.0, -12.0, -18.0], [14.0, 0.0, 0.0], [-26.0, 0.0, -26.0], [-48.0, 10.0, 8.0], [92.0, -22.0, 14.0], 1.05, 325.0)),
        (1.00, rest_ckf(stance, 360.0)),
    ];
    compile_cast_clip(
        "cast_magic_aoe",
        &anchors,
        16,
        24,
        stance,
        has_long_skirt,
        vec![
            AnimEvent::vfx_cue(0.20, "magic_charge_crouch"),
            AnimEvent::vfx_cue(0.46, "magic_sky_release"),
            AnimEvent::camera_impulse(0.50, 0.85, 1.8),
            AnimEvent::sfx_cue(0.48, "sfx_thunder_strike"),
        ],
    )
}

/// 5. `cast_artifact` (双掌凌空托举 -> 灵力灌注御器腾空 -> 指引镇敌)
fn build_cast_artifact(stance: &HumanoidStance, has_long_skirt: bool) -> AnimationClip {
    let anchors = [
        (0.00, rest_ckf(stance, 0.0)),
        (0.24, ckf([0.0, 0.022, -0.020], [-6.0, -4.0, 0.0], [-6.0, 0.0, 0.0], [-10.0, -4.0, 0.0], [-16.0, 0.0, 0.0], [-8.0, 8.0, 4.0], [14.0, 0.0, 0.0], [6.0, -8.0, -4.0], [12.0, 0.0, 0.0], [-126.0, 14.0, 16.0], [-36.0, -10.0, -16.0], [-42.0, 0.0, 10.0], [-126.0, -14.0, -16.0], [-36.0, 10.0, 16.0], [34.0, -10.0, -10.0], 1.04, 80.0)),
        (0.46, ckf([0.0, 0.092, 0.015], [-10.0, 0.0, 0.0], [-10.0, 4.0, 0.0], [-14.0, 0.0, 0.0], [-20.0, 0.0, 0.0], [10.0, 8.0, 4.0], [18.0, 0.0, 0.0], [14.0, -8.0, -4.0], [14.0, 0.0, 0.0], [-148.0, 10.0, 22.0], [-16.0, -8.0, -12.0], [-52.0, 0.0, 14.0], [-148.0, -10.0, -22.0], [-16.0, 8.0, 12.0], [22.0, -8.0, -12.0], 1.44, 190.0)),
        (0.64, ckf([0.0, 0.046, 0.088], [8.0, 14.0, 2.0], [8.0, 18.0, 0.0], [10.0, 20.0, 3.0], [-6.0, -14.0, 0.0], [-20.0, 6.0, 4.0], [24.0, 0.0, 0.0], [16.0, -8.0, -4.0], [14.0, 0.0, 0.0], [-64.0, 16.0, 24.0], [-68.0, -14.0, -22.0], [16.0, -10.0, 8.0], [-96.0, 10.0, -8.0], [-8.0, 4.0, 4.0], [128.0, -16.0, 12.0], 1.38, 270.0)),
        (1.00, rest_ckf(stance, 360.0)),
    ];
    compile_cast_clip(
        "cast_artifact",
        &anchors,
        16,
        24,
        stance,
        has_long_skirt,
        vec![
            AnimEvent::vfx_cue(0.24, "artifact_levitate"),
            AnimEvent::vfx_cue(0.58, "artifact_command"),
            AnimEvent::sfx_cue(0.46, "sfx_artifact_cast"),
        ],
    )
}

/// 6. `summon_pet` (单指凌空画召灵阵 -> 顿地唤灵登场)
fn build_summon_pet(stance: &HumanoidStance, has_long_skirt: bool) -> AnimationClip {
    let anchors = [
        (0.00, rest_ckf(stance, 0.0)),
        (0.18, ckf([0.0, 0.015, -0.020], [-2.0, -14.0, -3.0], [-2.0, -10.0, 0.0], [-4.0, -14.0, -4.0], [-6.0, 12.0, 0.0], [-10.0, 8.0, 4.0], [16.0, 0.0, 0.0], [8.0, -8.0, -4.0], [14.0, 0.0, 0.0], [-112.0, 26.0, 34.0], [-24.0, -10.0, -12.0], [34.0, -22.0, 18.0], [-16.0, -12.0, -32.0], [-58.0, 12.0, 14.0], [74.0, -20.0, 14.0], 0.86, 70.0)),
        (0.38, ckf([0.0, 0.032, 0.020], [2.0, 10.0, 4.0], [2.0, 14.0, 0.0], [4.0, 18.0, 5.0], [-4.0, -12.0, 0.0], [-14.0, 6.0, 4.0], [18.0, 0.0, 0.0], [12.0, -8.0, -4.0], [14.0, 0.0, 0.0], [-96.0, -24.0, 52.0], [-16.0, -6.0, -8.0], [48.0, 24.0, -16.0], [-46.0, -16.0, -38.0], [-48.0, 10.0, 12.0], [64.0, -22.0, 18.0], 1.18, 180.0)),
        (0.58, ckf([0.0, -0.064, 0.088], [18.0, 18.0, 2.0], [16.0, 20.0, 0.0], [14.0, 16.0, 2.0], [6.0, -12.0, 0.0], [-36.0, 8.0, 5.0], [52.0, 0.0, 0.0], [26.0, -10.0, -5.0], [34.0, 0.0, 0.0], [-46.0, 8.0, 24.0], [-54.0, -14.0, -20.0], [22.0, 0.0, 0.0], [-56.0, 14.0, -12.0], [-14.0, 8.0, 6.0], [148.0, -12.0, 10.0], 1.42, 265.0)),
        (0.80, ckf([0.0, -0.018, 0.034], [6.0, 8.0, 0.0], [4.0, 10.0, 0.0], [4.0, 6.0, 0.0], [0.0, -4.0, 0.0], [-14.0, 6.0, 4.0], [18.0, 0.0, 0.0], [10.0, -8.0, -4.0], [12.0, 0.0, 0.0], [-28.0, 8.0, 20.0], [-52.0, -14.0, -20.0], [8.0, 0.0, 0.0], [-14.0, 0.0, -24.0], [-48.0, 10.0, 8.0], [92.0, -20.0, 14.0], 0.96, 325.0)),
        (1.00, rest_ckf(stance, 360.0)),
    ];
    compile_cast_clip(
        "summon_pet",
        &anchors,
        14,
        24,
        stance,
        has_long_skirt,
        vec![
            AnimEvent::vfx_cue(0.24, "summon_glyph_draw"),
            AnimEvent::vfx_cue(0.56, "summon_ground_stomp"),
            AnimEvent::sfx_cue(0.56, "sfx_charge_focus"),
        ],
    )
}

/// Build the upgraded default asymmetric `"cast"` clip (14 frames @ 24fps, replacing flat symmetric `sin()`).
pub fn build_default_cast_clip(wtype: &str, stance: &HumanoidStance, has_long_skirt: bool) -> AnimationClip {
    let mut clip = match wtype {
        "fan" | "whisk" => build_cast_seal(stance, has_long_skirt),
        "orb" | "staff" => build_cast_heal(stance, has_long_skirt),
        _ => build_cast_buff(stance, has_long_skirt),
    };
    clip.name = "cast".into();
    clip
}

/// Build all 6 differentiated Guofeng casting & summon clips (`cast_seal`, `cast_heal`, `cast_buff`,
/// `cast_magic_aoe`, `cast_artifact`, `summon_pet`).
pub fn build_six_cast_clips(
    stance: &HumanoidStance,
    has_long_skirt: bool,
) -> BTreeMap<String, AnimationClip> {
    let mut out = BTreeMap::new();
    out.insert("cast_seal".into(), build_cast_seal(stance, has_long_skirt));
    out.insert("cast_heal".into(), build_cast_heal(stance, has_long_skirt));
    out.insert("cast_buff".into(), build_cast_buff(stance, has_long_skirt));
    out.insert("cast_magic_aoe".into(), build_cast_magic_aoe(stance, has_long_skirt));
    out.insert("cast_artifact".into(), build_cast_artifact(stance, has_long_skirt));
    out.insert("summon_pet".into(), build_summon_pet(stance, has_long_skirt));
    out
}
