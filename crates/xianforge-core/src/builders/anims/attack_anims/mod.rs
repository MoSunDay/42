//! Modular 10-weapon & 7-move martial attack choreography library (`12–16` frames @ 24 fps).
//!
//! Features:
//! - Authentic anticipation crouch/twist -> explosive smear-stretched burst -> overshoot -> settle
//! - Smooth phase-shifted secondary hair/ribbon wave (zero 1-frame snap!)
//! - Explicit `HitFrame`, `WeaponTrailStart`, `WeaponTrailEnd` & `VfxCue` event tracks.

mod special_moves;
mod weapon_styles_a;
mod weapon_styles_b;

use std::collections::BTreeMap;

use crate::core::anim_events::AnimEvent;
use crate::core::ir::{AnimationClip, BonePose};

use super::poses::{lerp3, put_rot, put_target_rot, HumanoidStance};

pub use special_moves::build_martial_attack_clips;

/// Full list of all 10 distinct weapon attack archetypes supported by `build_attack_clip`.
pub const ALL_WEAPON_ATTACK_ARCHETYPES: [&str; 11] = [
    "sword", "saber", "spear", "orb", "staff", "hammer", "fan", "whisk", "bow", "chakram", "unarmed",
];

/// Full list of all 7 specialized physical combat move clips built alongside `"attack"`.
pub const ALL_SPECIAL_ATTACK_CLIPS: [&str; 7] = [
    "attack_combo_1",
    "attack_combo_2",
    "attack_combo_3",
    "attack_aoe",
    "attack_pierce",
    "charge_iaido",
    "counter_attack",
];

#[derive(Clone, Copy)]
pub(super) struct AttackKeyframe {
    pub pelvis_pos: [f32; 3],
    pub pelvis_rot: [f32; 3],
    pub torso: [f32; 3],
    pub leg_l: [f32; 3],
    pub shin_l: [f32; 3],
    pub leg_r: [f32; 3],
    pub shin_r: [f32; 3],
    pub arm_l: [f32; 3],
    pub forearm_l: [f32; 3],
    pub arm_r: [f32; 3],
    pub forearm_r: [f32; 3],
    pub weapon_r: [f32; 3],
    pub weapon_smear: [f32; 3],
    pub vfx_rot: [f32; 3],
    pub vfx_scale: f32,
}

#[allow(clippy::too_many_arguments)]
pub(super) const fn kf(
    pelvis_pos: [f32; 3],
    torso: [f32; 3],
    leg_l: [f32; 3],
    shin_l: [f32; 3],
    leg_r: [f32; 3],
    shin_r: [f32; 3],
    arm_l: [f32; 3],
    forearm_l: [f32; 3],
    arm_r: [f32; 3],
    forearm_r: [f32; 3],
    weapon_r: [f32; 3],
    vfx_yaw: f32,
) -> AttackKeyframe {
    AttackKeyframe {
        pelvis_pos,
        pelvis_rot: [0.0; 3],
        torso,
        leg_l,
        shin_l,
        leg_r,
        shin_r,
        arm_l,
        forearm_l,
        arm_r,
        forearm_r,
        weapon_r,
        weapon_smear: [1.0, 1.0, 1.0],
        vfx_rot: [0.0, vfx_yaw, 0.0],
        vfx_scale: 1.0,
    }
}

impl AttackKeyframe {
    pub(super) const fn with_smear(mut self, smear: [f32; 3]) -> Self {
        self.weapon_smear = smear;
        self
    }

    pub(super) const fn with_pelvis_rot(mut self, rot: [f32; 3]) -> Self {
        self.pelvis_rot = rot;
        self
    }

    pub(super) const fn with_vfx(mut self, rot: [f32; 3], scale: f32) -> Self {
        self.vfx_rot = rot;
        self.vfx_scale = scale;
        self
    }
}

pub(super) fn rest_kf(stance: &HumanoidStance, vfx_yaw: f32) -> AttackKeyframe {
    kf(
        [0.0; 3],
        stance.torso_rot,
        stance.leg_l_rot,
        stance.shin_l_rot,
        stance.leg_r_rot,
        stance.shin_r_rot,
        stance.arm_l_rot,
        stance.forearm_l_rot,
        stance.arm_r_rot,
        stance.forearm_r_rot,
        stance.weapon_rot,
        vfx_yaw,
    )
}

fn lerp_kf(a: &AttackKeyframe, b: &AttackKeyframe, t: f32) -> AttackKeyframe {
    // Smoothstep S-curve for organic acceleration/deceleration between anchor poses
    let u = t.clamp(0.0, 1.0);
    let s = u * u * (3.0 - 2.0 * u);
    AttackKeyframe {
        pelvis_pos: lerp3(a.pelvis_pos, b.pelvis_pos, s),
        pelvis_rot: lerp3(a.pelvis_rot, b.pelvis_rot, u), // linear across multi-segment spins
        torso: lerp3(a.torso, b.torso, s),
        leg_l: lerp3(a.leg_l, b.leg_l, s),
        shin_l: lerp3(a.shin_l, b.shin_l, s),
        leg_r: lerp3(a.leg_r, b.leg_r, s),
        shin_r: lerp3(a.shin_r, b.shin_r, s),
        arm_l: lerp3(a.arm_l, b.arm_l, s),
        forearm_l: lerp3(a.forearm_l, b.forearm_l, s),
        arm_r: lerp3(a.arm_r, b.arm_r, s),
        forearm_r: lerp3(a.forearm_r, b.forearm_r, s),
        weapon_r: lerp3(a.weapon_r, b.weapon_r, s),
        weapon_smear: lerp3(a.weapon_smear, b.weapon_smear, u),
        vfx_rot: lerp3(a.vfx_rot, b.vfx_rot, u),
        vfx_scale: a.vfx_scale + (b.vfx_scale - a.vfx_scale) * s,
    }
}

/// Resample hand-authored `(norm_t, AttackKeyframe)` anchors onto `total_frames` @ `fps`
/// with smooth phase-lagged secondary hair/ribbon physics and explicit event markers.
#[allow(clippy::too_many_arguments)]
pub(super) fn compile_attack_clip(
    clip_name: &str,
    anchors: &[(f32, AttackKeyframe)],
    total_frames: usize,
    fps: u32,
    hit_frame_idx: usize,
    trail_start_idx: usize,
    trail_end_idx: usize,
    stance: &HumanoidStance,
    has_long_skirt: bool,
    extra_events: Vec<AnimEvent>,
) -> AnimationClip {
    let n = total_frames.max(8);
    let denom = (n - 1) as f32;
    let mut sampled = Vec::with_capacity(n);
    for i in 0..n {
        let t = (i as f32) / denom;
        let pose = sample_anchors(anchors, t);
        sampled.push(pose);
    }

    // Smooth phase-shifted secondary hair/ribbon wave derived from continuous body motion (zero 1-frame snap!)
    let mut raw_hair = Vec::with_capacity(n);
    let mut raw_rib_l = Vec::with_capacity(n);
    let mut raw_rib_r = Vec::with_capacity(n);
    for i in 0..n {
        let lag = i.saturating_sub(1);
        let prev = lag.saturating_sub(1);
        let next = (lag + 1).min(n - 1);
        let f_lag = &sampled[lag];
        let vz = (sampled[next].pelvis_pos[2] - sampled[prev].pelvis_pos[2]) * 0.5 * (fps as f32);
        let vy = (sampled[next].pelvis_pos[1] - sampled[prev].pelvis_pos[1]) * 0.5 * (fps as f32);
        let pitch_drag = (10.0 + vz * 9.5 - vy * 14.0).clamp(-8.0, 28.0);
        let yaw_drag = (-f_lag.torso[1] * 0.36).clamp(-18.0, 18.0);
        let phase_wave = ((i as f32) * 0.52).sin() * 2.4;
        raw_hair.push([pitch_drag + phase_wave, yaw_drag, (-yaw_drag * 0.22).clamp(-8.0, 8.0)]);
        raw_rib_l.push([
            (pitch_drag + 2.0 - phase_wave * 0.8).clamp(-10.0, 30.0),
            yaw_drag * 0.78,
            (14.0 + vz.abs() * 3.5 + phase_wave).clamp(8.0, 26.0),
        ]);
        raw_rib_r.push([
            (pitch_drag + 2.0 + phase_wave * 0.8).clamp(-10.0, 30.0),
            yaw_drag * 0.78,
            (-14.0 - vz.abs() * 3.5 - phase_wave).clamp(-26.0, -8.0),
        ]);
    }
    let hair_smooth = smooth_tri_pass(&raw_hair);
    let rib_l_smooth = smooth_tri_pass(&raw_rib_l);
    let rib_r_smooth = smooth_tri_pass(&raw_rib_r);

    let leg_scale = if has_long_skirt { 0.78 } else { 1.0 };
    let mut poses = Vec::with_capacity(n);
    for i in 0..n {
        let f = &sampled[i];
        let mut m = BTreeMap::new();
        m.insert(
            "pelvis".into(),
            BonePose {
                pos: [f.pelvis_pos[0], f.pelvis_pos[1].max(-0.085), f.pelvis_pos[2]],
                rot: f.pelvis_rot,
                scale: [1.0; 3],
            },
        );
        put_target_rot(&mut m, "torso", f.torso, stance.torso_rot, 1.0);
        put_rot(
            &mut m,
            "head",
            [
                (-f.torso[0] * 0.42).clamp(-16.0, 16.0),
                (-f.torso[1] * 0.36).clamp(-22.0, 22.0),
                0.0,
            ],
        );
        put_target_rot(&mut m, "leg_l", f.leg_l, stance.leg_l_rot, leg_scale);
        put_target_rot(&mut m, "shin_l", f.shin_l, stance.shin_l_rot, leg_scale);
        put_target_rot(&mut m, "leg_r", f.leg_r, stance.leg_r_rot, leg_scale);
        put_target_rot(&mut m, "shin_r", f.shin_r, stance.shin_r_rot, leg_scale);
        put_target_rot(&mut m, "arm_l", f.arm_l, stance.arm_l_rot, 1.0);
        put_target_rot(&mut m, "forearm_l", f.forearm_l, stance.forearm_l_rot, 1.0);
        put_target_rot(&mut m, "arm_r", f.arm_r, stance.arm_r_rot, 1.0);
        put_target_rot(&mut m, "forearm_r", f.forearm_r, stance.forearm_r_rot, 1.0);
        let wpn_delta = [
            f.weapon_r[0] - stance.weapon_rot[0],
            f.weapon_r[1] - stance.weapon_rot[1],
            f.weapon_r[2] - stance.weapon_rot[2],
        ];
        m.insert(
            "weapon_r".into(),
            BonePose {
                pos: [0.0; 3],
                rot: wpn_delta,
                scale: f.weapon_smear,
            },
        );
        put_rot(&mut m, "hair_tail", hair_smooth[i]);
        put_rot(&mut m, "ribbon_l", rib_l_smooth[i]);
        put_rot(&mut m, "ribbon_r", rib_r_smooth[i]);
        m.insert(
            "vfx_root".into(),
            BonePose {
                pos: [0.0; 3],
                rot: f.vfx_rot,
                scale: [f.vfx_scale; 3],
            },
        );
        poses.push(m);
    }

    let mut events = vec![
        AnimEvent::weapon_trail_start((trail_start_idx.min(n - 1) as f32) / denom),
        AnimEvent::hit_frame((hit_frame_idx.min(n - 1) as f32) / denom, 0),
        AnimEvent::weapon_trail_end((trail_end_idx.min(n - 1) as f32) / denom),
    ];
    events.extend(extra_events);
    AnimationClip::new(clip_name, fps, false, poses).with_events(events)
}

fn sample_anchors(anchors: &[(f32, AttackKeyframe)], t: f32) -> AttackKeyframe {
    if anchors.is_empty() {
        panic!("attack clip anchors must not be empty");
    }
    if t <= anchors[0].0 || anchors.len() == 1 {
        return anchors[0].1;
    }
    for win in anchors.windows(2) {
        let (t0, k0) = win[0];
        let (t1, k1) = win[1];
        if t <= t1 {
            let span = (t1 - t0).max(1e-5);
            return lerp_kf(&k0, &k1, (t - t0) / span);
        }
    }
    anchors[anchors.len() - 1].1
}

fn smooth_tri_pass(src: &[[f32; 3]]) -> Vec<[f32; 3]> {
    let n = src.len();
    let mut cur = src.to_vec();
    for _ in 0..2 {
        let prev_buf = cur.clone();
        for i in 0..n {
            let a = prev_buf[i.saturating_sub(1)];
            let b = prev_buf[i];
            let c = prev_buf[(i + 1).min(n - 1)];
            cur[i] = [
                a[0] * 0.25 + b[0] * 0.50 + c[0] * 0.25,
                a[1] * 0.25 + b[1] * 0.50 + c[1] * 0.25,
                a[2] * 0.25 + b[2] * 0.50 + c[2] * 0.25,
            ];
        }
    }
    cur
}

/// Build a 14-frame @ 24fps (`HitFrame` at Frame 6 = `0.250s`) weapon-authentic melee attack clip
/// covering all 10 weapon archetypes (`sword / saber / spear / staff / hammer / fan / whisk / bow / chakram / unarmed`).
pub fn build_attack_clip(wtype: &str, stance: &HumanoidStance, has_long_skirt: bool) -> AnimationClip {
    let anchors = match wtype {
        "sword" => weapon_styles_a::sword_anchors(stance),
        "saber" => weapon_styles_a::saber_anchors(stance),
        "spear" => weapon_styles_a::spear_anchors(stance),
        "staff" => weapon_styles_a::staff_anchors(stance),
        "hammer" => weapon_styles_a::hammer_anchors(stance),
        "orb" => weapon_styles_b::orb_anchors(stance),
        "fan" => weapon_styles_b::fan_anchors(stance),
        "whisk" => weapon_styles_b::whisk_anchors(stance),
        "bow" => weapon_styles_b::bow_anchors(stance),
        "chakram" => weapon_styles_b::chakram_anchors(stance),
        _ => weapon_styles_b::unarmed_anchors(stance),
    };
    compile_attack_clip(
        "attack",
        &anchors,
        14,
        24,
        6, // exact 6/24 = 0.250s HitFrame!
        4,
        10,
        stance,
        has_long_skirt,
        Vec::new(),
    )
}
