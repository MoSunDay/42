//! Multi-segment secondary follow-through & stratified spine wave engine.
//!
//! Computes phase-shifted (`0.18–0.28` cycle delay) trailing motion for 2-segment chains
//! (`hair_tail -> hair_tail_2`, `ribbon_l -> ribbon_l_2`, `ribbon_r -> ribbon_r_2`,
//! `skirt_front`, `skirt_back`) and distributes organic `spine -> torso -> chest` spinal layering
//! across all humanoid animation clips with zero 1-frame snaps.

use std::f32::consts::TAU;

use crate::core::ir::{AnimationClip, BonePose};

/// Default phase delay (in fraction of cycle / motion period) between segment 1 and segment 2.
pub const SECONDARY_CHAIN_PHASE_LAG: f32 = 0.22;

/// Secondary bone names driven by the 2-segment phase-lagged follow-through engine.
pub const SECONDARY_CHAIN_BONES: [&str; 5] = [
    "hair_tail_2",
    "ribbon_l_2",
    "ribbon_r_2",
    "skirt_front",
    "skirt_back",
];

#[inline]
fn get_rot(clip: &AnimationClip, idx: usize, bone: &str) -> [f32; 3] {
    clip.frame_poses[idx]
        .get(bone)
        .map(|p| p.rot)
        .unwrap_or([0.0; 3])
}

#[inline]
fn get_pos(clip: &AnimationClip, idx: usize, bone: &str) -> [f32; 3] {
    clip.frame_poses[idx]
        .get(bone)
        .map(|p| p.pos)
        .unwrap_or([0.0; 3])
}

#[inline]
fn sample_cyclic_or_clamped(frames: &[[f32; 3]], pos: f32, is_loop: bool) -> [f32; 3] {
    let n = frames.len();
    if n == 0 {
        return [0.0; 3];
    }
    if n == 1 {
        return frames[0];
    }
    let (i0, i1, alpha) = if is_loop {
        let w = pos.rem_euclid(n as f32);
        let a = (w.floor() as usize) % n;
        let b = (a + 1) % n;
        (a, b, w - w.floor())
    } else {
        let c = pos.clamp(0.0, (n - 1) as f32);
        let a = c.floor() as usize;
        let b = (a + 1).min(n - 1);
        (a, b, c - c.floor())
    };
    let a = frames[i0];
    let b = frames[i1];
    [
        a[0] + (b[0] - a[0]) * alpha,
        a[1] + (b[1] - a[1]) * alpha,
        a[2] + (b[2] - a[2]) * alpha,
    ]
}

fn smooth_series(src: &[[f32; 3]], is_loop: bool) -> Vec<[f32; 3]> {
    let n = src.len();
    if n < 3 {
        return src.to_vec();
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let p = if is_loop {
            src[(i + n - 1) % n]
        } else {
            src[i.saturating_sub(1)]
        };
        let c = src[i];
        let nx = if is_loop {
            src[(i + 1) % n]
        } else {
            src[(i + 1).min(n - 1)]
        };
        out.push([
            p[0] * 0.22 + c[0] * 0.56 + nx[0] * 0.22,
            p[1] * 0.22 + c[1] * 0.56 + nx[1] * 0.22,
            p[2] * 0.22 + c[2] * 0.56 + nx[2] * 0.22,
        ]);
    }
    out
}

/// Populate stratified `spine` / `chest` layering (if unauthored) and 2-segment phase-lagged
/// follow-through (`hair_tail_2`, `ribbon_l_2`, `ribbon_r_2`, `skirt_front`, `skirt_back`)
/// on any humanoid `AnimationClip`.
pub fn populate_secondary_chains(clip: &mut AnimationClip) {
    let n = clip.frame_poses.len();
    if n == 0 {
        return;
    }
    let is_loop = clip.loop_anim;
    let is_dead = clip.name == "dead";
    let lag_frames = ((n as f32) * SECONDARY_CHAIN_PHASE_LAG).clamp(1.0, 3.2);

    // 1. Stratified spine (`pelvis -> spine -> torso -> chest`): when a clip authors `torso` only,
    //    split 28% onto lower waist `spine`, 52% on `torso`, and 20% onto upper `chest` (preserving
    //    total cumulative rotation while adding authentic organic S-curve spinal layering!).
    let has_explicit_spine = clip
        .frame_poses
        .iter()
        .any(|fp| fp.contains_key("spine") || fp.contains_key("chest"));
    if !has_explicit_spine && !is_dead {
        for (i, fp) in clip.frame_poses.iter_mut().enumerate().take(n) {
            if let Some(tp) = fp.get("torso").copied() {
                let phase = TAU * (i as f32 / n.max(1) as f32);
                let breath = if is_loop { phase.sin() * 1.1 } else { 0.0 };
                let spine_rot = [tp.rot[0] * 0.28, tp.rot[1] * 0.28, tp.rot[2] * 0.28];
                let torso_rot = [tp.rot[0] * 0.52, tp.rot[1] * 0.52, tp.rot[2] * 0.52];
                let chest_rot = [
                    tp.rot[0] * 0.20 - breath,
                    tp.rot[1] * 0.20,
                    tp.rot[2] * 0.20,
                ];
                fp.insert("spine".into(), BonePose::rot(spine_rot[0], spine_rot[1], spine_rot[2]));
                fp.insert(
                    "torso".into(),
                    BonePose {
                        pos: tp.pos,
                        rot: torso_rot,
                        scale: tp.scale,
                    },
                );
                fp.insert("chest".into(), BonePose::rot(chest_rot[0], chest_rot[1], chest_rot[2]));
            }
        }
    }

    // 2. Collect primary segment trajectories for delayed 2nd-segment follow-through
    let hair1: Vec<[f32; 3]> = (0..n).map(|i| get_rot(clip, i, "hair_tail")).collect();
    let rib_l1: Vec<[f32; 3]> = (0..n).map(|i| get_rot(clip, i, "ribbon_l")).collect();
    let rib_r1: Vec<[f32; 3]> = (0..n).map(|i| get_rot(clip, i, "ribbon_r")).collect();
    let pelvis_p: Vec<[f32; 3]> = (0..n).map(|i| get_pos(clip, i, "pelvis")).collect();
    let leg_l_r: Vec<[f32; 3]> = (0..n).map(|i| get_rot(clip, i, "leg_l")).collect();
    let leg_r_r: Vec<[f32; 3]> = (0..n).map(|i| get_rot(clip, i, "leg_r")).collect();

    let mut hair2_raw = Vec::with_capacity(n);
    let mut rib_l2_raw = Vec::with_capacity(n);
    let mut rib_r2_raw = Vec::with_capacity(n);
    let mut skirt_f_raw = Vec::with_capacity(n);
    let mut skirt_b_raw = Vec::with_capacity(n);

    for i in 0..n {
        let src_t = (i as f32) - lag_frames;
        let h_lag = sample_cyclic_or_clamped(&hair1, src_t, is_loop);
        let rl_lag = sample_cyclic_or_clamped(&rib_l1, src_t, is_loop);
        let rr_lag = sample_cyclic_or_clamped(&rib_r1, src_t, is_loop);
        let prev_i = if is_loop { (i + n - 1) % n } else { i.saturating_sub(1) };
        let next_i = if is_loop { (i + 1) % n } else { (i + 1).min(n - 1) };
        let vz = (pelvis_p[next_i][2] - pelvis_p[prev_i][2]) * 0.5 * (clip.fps.max(1) as f32);
        let wave_t = TAU * ((i as f32 / n.max(1) as f32) - SECONDARY_CHAIN_PHASE_LAG);
        let flutter = if is_dead { 0.0 } else { wave_t.sin() * 3.8 };

        // Segment 2 lags parent by ~0.22 cycles and amplifies whip/flutter cleanly
        hair2_raw.push([
            (h_lag[0] * 0.62 + vz * 5.0 + flutter).clamp(-26.0, 34.0),
            (h_lag[1] * 0.70 + wave_t.cos() * 2.5).clamp(-24.0, 24.0),
            (h_lag[2] * 0.65).clamp(-14.0, 14.0),
        ]);
        rib_l2_raw.push([
            (rl_lag[0] * 0.68 + vz * 5.5 + flutter).clamp(-28.0, 36.0),
            (rl_lag[1] * 0.72).clamp(-22.0, 22.0),
            (rl_lag[2] * 0.58 + 3.5 + wave_t.cos() * 3.0).clamp(-12.0, 38.0),
        ]);
        rib_r2_raw.push([
            (rr_lag[0] * 0.68 + vz * 5.5 - flutter).clamp(-28.0, 36.0),
            (rr_lag[1] * 0.72).clamp(-22.0, 22.0),
            (rr_lag[2] * 0.58 - 3.5 - wave_t.cos() * 3.0).clamp(-38.0, 12.0),
        ]);

        // Skirt front lifts smoothly ahead of whichever thigh swings forward (unlocks full leg stride!)
        let max_fwd_thigh = (-leg_l_r[i][0]).max(-leg_r_r[i][0]).max(0.0);
        let max_back_thigh = leg_l_r[i][0].max(leg_r_r[i][0]).max(0.0);
        let lagged_back = {
            let l_lag = sample_cyclic_or_clamped(&leg_l_r, src_t, is_loop);
            let r_lag = sample_cyclic_or_clamped(&leg_r_r, src_t, is_loop);
            l_lag[0].max(r_lag[0]).max(0.0)
        };
        if is_dead {
            skirt_f_raw.push([4.0, 0.0, 0.0]);
            skirt_b_raw.push([-6.0, 0.0, 0.0]);
        } else {
            skirt_f_raw.push([
                (-max_fwd_thigh * 0.72 - 2.0 + flutter * 0.45).clamp(-34.0, 10.0),
                ((leg_l_r[i][0] - leg_r_r[i][0]) * 0.14).clamp(-10.0, 10.0),
                0.0,
            ]);
            skirt_b_raw.push([
                (max_back_thigh * 0.50 + lagged_back * 0.35 + vz.abs() * 4.5 + flutter * 0.6)
                    .clamp(-6.0, 36.0),
                ((leg_r_r[i][0] - leg_l_r[i][0]) * 0.16).clamp(-12.0, 12.0),
                0.0,
            ]);
        }
    }

    let hair2 = smooth_series(&hair2_raw, is_loop);
    let rib_l2 = smooth_series(&rib_l2_raw, is_loop);
    let rib_r2 = smooth_series(&rib_r2_raw, is_loop);
    let skirt_f = smooth_series(&skirt_f_raw, is_loop);
    let skirt_b = smooth_series(&skirt_b_raw, is_loop);

    for i in 0..n {
        let fp = &mut clip.frame_poses[i];
        fp.entry("hair_tail_2".into())
            .or_insert_with(|| BonePose::rot(hair2[i][0], hair2[i][1], hair2[i][2]));
        fp.entry("ribbon_l_2".into())
            .or_insert_with(|| BonePose::rot(rib_l2[i][0], rib_l2[i][1], rib_l2[i][2]));
        fp.entry("ribbon_r_2".into())
            .or_insert_with(|| BonePose::rot(rib_r2[i][0], rib_r2[i][1], rib_r2[i][2]));
        fp.entry("skirt_front".into())
            .or_insert_with(|| BonePose::rot(skirt_f[i][0], skirt_f[i][1], skirt_f[i][2]));
        fp.entry("skirt_back".into())
            .or_insert_with(|| BonePose::rot(skirt_b[i][0], skirt_b[i][1], skirt_b[i][2]));
    }
}
