//! Procedural skeletal animation clips for humanoids, NPCs, creatures, items, and scenes.

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use crate::core::ir::{AnimationClip, BonePose};

fn tau_frac(i: usize, n: usize) -> f32 {
    TAU * (i as f32 / n.max(1) as f32)
}

pub fn build_humanoid_animations(requested: &[String]) -> BTreeMap<String, AnimationClip> {
    let mut clips = BTreeMap::new();
    for name in requested {
        match name.as_str() {
            "idle" => {
                let n = 6;
                let mut poses = Vec::with_capacity(n);
                for i in 0..n {
                    let a = tau_frac(i, n);
                    let (s, c) = a.sin_cos();
                    let mut m = BTreeMap::new();
                    m.insert("pelvis".into(), BonePose::pos(0.0, 0.012 * s, 0.0));
                    m.insert("torso".into(), BonePose::rot(1.8 * s, 0.0, 0.0));
                    m.insert("head".into(), BonePose::rot(-2.0 * s, 1.4 * c, 0.0));
                    m.insert("arm_l".into(), BonePose::rot(3.5 * s, 0.0, 2.5 * c));
                    m.insert("arm_r".into(), BonePose::rot(-3.5 * s, 0.0, -2.5 * c));
                    m.insert("hair_tail".into(), BonePose::rot(5.0 + 6.5 * s, 3.5 * c, 0.0));
                    m.insert("ribbon_l".into(), BonePose::rot(8.0 * s, 0.0, 7.0 * c));
                    m.insert("ribbon_r".into(), BonePose::rot(-8.0 * s, 0.0, -7.0 * c));
                    poses.push(m);
                }
                clips.insert("idle".into(), AnimationClip { name: "idle".into(), frames: n, fps: 6, loop_anim: true, frame_poses: poses });
            }
            "walk" => {
                let n = 8;
                let mut poses = Vec::with_capacity(n);
                for i in 0..n {
                    let a = tau_frac(i, n);
                    let (s, c) = a.sin_cos();
                    let mut m = BTreeMap::new();
                    m.insert("pelvis".into(), BonePose { pos: [0.0, s.abs() * 0.042, 0.0], rot: [0.0, 6.0 * s, 2.5 * c], scale: [1.0; 3] });
                    m.insert("torso".into(), BonePose::rot(6.5, -7.5 * s, 0.0));
                    m.insert("head".into(), BonePose::rot(-4.5, 2.5 * s, 0.0));
                    m.insert("leg_l".into(), BonePose::rot(32.0 * s, 0.0, 0.0));
                    m.insert("leg_r".into(), BonePose::rot(-32.0 * s, 0.0, 0.0));
                    m.insert("arm_l".into(), BonePose::rot(-28.0 * s, 0.0, 4.0));
                    m.insert("arm_r".into(), BonePose::rot(24.0 * s, 0.0, -4.0));
                    m.insert("hair_tail".into(), BonePose::rot(16.0 + 9.0 * c.abs(), 7.0 * s, 0.0));
                    m.insert("ribbon_l".into(), BonePose::rot(16.0 + 10.0 * s, 0.0, 11.0 * c));
                    m.insert("ribbon_r".into(), BonePose::rot(16.0 - 10.0 * s, 0.0, -11.0 * c));
                    poses.push(m);
                }
                clips.insert("walk".into(), AnimationClip { name: "walk".into(), frames: n, fps: 10, loop_anim: true, frame_poses: poses });
            }
            "attack" => {
                let spec: &[(f32, f32, f32, f32, f32, f32, f32, f32, f32)] = &[
                    (-6.0, -24.0, -115.0, -20.0, -20.0, 22.0, -0.04, -20.0, -20.0),
                    (-10.0, -40.0, -138.0, -28.0, -30.0, 34.0, -0.07, -30.0, -10.0),
                    (14.0, 34.0, -15.0, 28.0, -45.0, -26.0, 0.11, 48.0, 0.0),
                    (18.0, 46.0, 28.0, 34.0, -25.0, -34.0, 0.13, 64.0, 22.0),
                    (10.0, 22.0, 14.0, 14.0, -12.0, -16.0, 0.06, 32.0, 35.0),
                    (2.0, 4.0, -4.0, 0.0, -4.0, -4.0, 0.01, 6.0, 40.0),
                ];
                let mut poses = Vec::with_capacity(spec.len());
                for &(trx, try_, arrx, arry, arrz, alrx, pz, wrx, vry) in spec {
                    let mut m = BTreeMap::new();
                    m.insert("pelvis".into(), BonePose::pos(0.0, if pz > 0.05 { 0.02 } else { 0.0 }, pz));
                    m.insert("torso".into(), BonePose::rot(trx, try_, 0.0));
                    m.insert("head".into(), BonePose::rot(-trx * 0.4, -try_ * 0.35, 0.0));
                    m.insert("arm_r".into(), BonePose::rot(arrx, arry, arrz));
                    m.insert("arm_l".into(), BonePose::rot(alrx, 0.0, 14.0));
                    m.insert("leg_l".into(), BonePose::rot(if pz > 0.0 { 22.0 } else { -12.0 }, 0.0, 0.0));
                    m.insert("leg_r".into(), BonePose::rot(if pz > 0.0 { -20.0 } else { 15.0 }, 0.0, 0.0));
                    m.insert("weapon_r".into(), BonePose::rot(wrx, 0.0, 0.0));
                    m.insert("hair_tail".into(), BonePose::rot(if pz > 0.0 { 20.0 } else { 8.0 }, -try_ * 0.4, 0.0));
                    m.insert("ribbon_l".into(), BonePose::rot(18.0, -try_ * 0.3, 14.0));
                    m.insert("ribbon_r".into(), BonePose::rot(18.0, -try_ * 0.3, -14.0));
                    m.insert("vfx_root".into(), BonePose::rot(0.0, vry, 0.0));
                    poses.push(m);
                }
                clips.insert("attack".into(), AnimationClip { name: "attack".into(), frames: spec.len(), fps: 10, loop_anim: false, frame_poses: poses });
            }
            "cast" => {
                let n = 6;
                let mut poses = Vec::with_capacity(n);
                for i in 0..n {
                    let t = i as f32 / (n - 1) as f32;
                    let lift = (std::f32::consts::PI * t).sin();
                    let mut m = BTreeMap::new();
                    m.insert("pelvis".into(), BonePose::pos(0.0, 0.11 * lift, 0.0));
                    m.insert("torso".into(), BonePose::rot(-9.0 * lift, 0.0, 0.0));
                    m.insert("head".into(), BonePose::rot(-7.0 * lift, 0.0, 0.0));
                    m.insert("arm_l".into(), BonePose::rot(-96.0 * lift, 0.0, 28.0 * lift));
                    m.insert("arm_r".into(), BonePose::rot(-92.0 * lift, 0.0, -28.0 * lift));
                    m.insert("weapon_r".into(), BonePose::rot(-40.0 * lift, 0.0, 14.0 * lift));
                    m.insert("leg_l".into(), BonePose::rot(12.0 * lift, 0.0, 0.0));
                    m.insert("leg_r".into(), BonePose::rot(6.0 * lift, 0.0, 0.0));
                    m.insert("hair_tail".into(), BonePose::rot(24.0 * lift, 0.0, 0.0));
                    m.insert("ribbon_l".into(), BonePose::rot(-20.0 * lift, 0.0, 24.0 * lift));
                    m.insert("ribbon_r".into(), BonePose::rot(-20.0 * lift, 0.0, -24.0 * lift));
                    m.insert("vfx_cast".into(), BonePose { pos: [0.0; 3], rot: [0.0, i as f32 * 45.0, 0.0], scale: [0.6 + 0.55 * lift, 1.0, 0.6 + 0.55 * lift] });
                    poses.push(m);
                }
                clips.insert("cast".into(), AnimationClip { name: "cast".into(), frames: n, fps: 8, loop_anim: false, frame_poses: poses });
            }
            "hit" => {
                let mut poses = Vec::new();
                for k in [0.6f32, 1.0, 0.55, 0.1] {
                    let mut m = BTreeMap::new();
                    m.insert("pelvis".into(), BonePose::pos(0.0, 0.02 * k, -0.09 * k));
                    m.insert("torso".into(), BonePose::rot(-22.0 * k, 12.0 * k, 0.0));
                    m.insert("head".into(), BonePose::rot(-18.0 * k, -10.0 * k, 0.0));
                    m.insert("arm_l".into(), BonePose::rot(-38.0 * k, 0.0, 32.0 * k));
                    m.insert("arm_r".into(), BonePose::rot(-38.0 * k, 0.0, -32.0 * k));
                    m.insert("leg_l".into(), BonePose::rot(-16.0 * k, 0.0, 0.0));
                    m.insert("leg_r".into(), BonePose::rot(12.0 * k, 0.0, 0.0));
                    poses.push(m);
                }
                clips.insert("hit".into(), AnimationClip { name: "hit".into(), frames: 4, fps: 10, loop_anim: false, frame_poses: poses });
            }
            "dead" => {
                let mut poses = Vec::new();
                for k in [0.25f32, 0.58, 0.90, 1.0] {
                    let mut m = BTreeMap::new();
                    m.insert("root".into(), BonePose { pos: [0.0, -0.20 * k, -0.18 * k], rot: [-82.0 * k, 0.0, 10.0 * k], scale: [1.0; 3] });
                    m.insert("arm_l".into(), BonePose::rot(-26.0 * k, 0.0, 42.0 * k));
                    m.insert("arm_r".into(), BonePose::rot(-22.0 * k, 0.0, -42.0 * k));
                    m.insert("head".into(), BonePose::rot(14.0 * k, 16.0 * k, 0.0));
                    poses.push(m);
                }
                clips.insert("dead".into(), AnimationClip { name: "dead".into(), frames: 4, fps: 6, loop_anim: false, frame_poses: poses });
            }
            "talk" => {
                let n = 6;
                let mut poses = Vec::with_capacity(n);
                for i in 0..n {
                    let a = tau_frac(i, n);
                    let (s, c) = a.sin_cos();
                    let mut m = BTreeMap::new();
                    m.insert("pelvis".into(), BonePose::pos(0.0, 0.01 * s, 0.0));
                    m.insert("torso".into(), BonePose::rot(2.5 * s, 3.5 * c, 0.0));
                    m.insert("head".into(), BonePose::rot(7.0 * s, 5.5 * c, 2.5 * s));
                    m.insert("arm_r".into(), BonePose::rot(-36.0 - 15.0 * s, 8.0 * c, -8.0));
                    m.insert("arm_l".into(), BonePose::rot(-10.0 + 5.0 * c, 0.0, 6.0));
                    poses.push(m);
                }
                clips.insert("talk".into(), AnimationClip { name: "talk".into(), frames: n, fps: 6, loop_anim: true, frame_poses: poses });
            }
            _ => {}
        }
    }
    clips
}

pub fn build_creature_animations(archetype: &str, requested: &[String]) -> BTreeMap<String, AnimationClip> {
    let mut clips = BTreeMap::new();
    for name in requested {
        match name.as_str() {
            "idle" => {
                let n = 6;
                let mut poses = Vec::with_capacity(n);
                for i in 0..n {
                    let a = tau_frac(i, n);
                    let (s, c) = a.sin_cos();
                    let mut m = BTreeMap::new();
                    if archetype == "paopao" {
                        m.insert("body".into(), BonePose { pos: [0.0, 0.045 * (s + 1.0) * 0.5, 0.0], rot: [0.0; 3], scale: [1.0 - 0.05 * s, 1.0 + 0.07 * s, 1.0 - 0.05 * s] });
                        m.insert("wing_l".into(), BonePose::rot(0.0, 0.0, 22.0 * s));
                        m.insert("wing_r".into(), BonePose::rot(0.0, 0.0, -22.0 * s));
                        m.insert("crown".into(), BonePose::rot(0.0, 12.0 * c, 0.0));
                    } else if archetype == "golem" {
                        m.insert("body".into(), BonePose::pos(0.0, 0.045 * s, 0.0));
                        m.insert("head".into(), BonePose::rot(3.0 * s, 4.0 * c, 0.0));
                        m.insert("wing_l".into(), BonePose::pos(0.0, 0.03 * c, 0.0));
                        m.insert("wing_r".into(), BonePose::pos(0.0, -0.03 * c, 0.0));
                        m.insert("tail".into(), BonePose::rot(0.0, i as f32 * 60.0, 0.0));
                    } else {
                        m.insert("body".into(), BonePose::pos(0.0, 0.015 * s, 0.0));
                        m.insert("head".into(), BonePose::rot(4.0 * s, 5.0 * c, 0.0));
                        m.insert("tail".into(), BonePose::rot(10.0 * s, 18.0 * c, 0.0));
                        m.insert("ear_l".into(), BonePose::rot(0.0, 0.0, 6.0 * s));
                        m.insert("ear_r".into(), BonePose::rot(0.0, 0.0, -6.0 * s));
                    }
                    poses.push(m);
                }
                clips.insert("idle".into(), AnimationClip { name: "idle".into(), frames: n, fps: 7, loop_anim: true, frame_poses: poses });
            }
            "walk" => {
                let n = 6;
                let mut poses = Vec::with_capacity(n);
                for i in 0..n {
                    let a = tau_frac(i, n);
                    let (s, c) = a.sin_cos();
                    let hop = s.max(0.0);
                    let mut m = BTreeMap::new();
                    if archetype == "paopao" {
                        m.insert("body".into(), BonePose { pos: [0.0, 0.17 * hop, 0.0], rot: [10.0 * s, 0.0, 0.0], scale: [1.0 - 0.09 * hop, 1.0 + 0.13 * hop, 1.0 - 0.09 * hop] });
                        m.insert("wing_l".into(), BonePose::rot(0.0, 0.0, 34.0 * c));
                        m.insert("wing_r".into(), BonePose::rot(0.0, 0.0, -34.0 * c));
                    } else {
                        m.insert("body".into(), BonePose { pos: [0.0, 0.05 * s.abs(), 0.0], rot: [6.0 * c, 0.0, 0.0], scale: [1.0; 3] });
                        m.insert("leg_fl".into(), BonePose::rot(30.0 * s, 0.0, 0.0));
                        m.insert("leg_fr".into(), BonePose::rot(-30.0 * s, 0.0, 0.0));
                        m.insert("leg_bl".into(), BonePose::rot(-30.0 * s, 0.0, 0.0));
                        m.insert("leg_br".into(), BonePose::rot(30.0 * s, 0.0, 0.0));
                        m.insert("tail".into(), BonePose::rot(15.0, 22.0 * s, 0.0));
                    }
                    poses.push(m);
                }
                clips.insert("walk".into(), AnimationClip { name: "walk".into(), frames: n, fps: 10, loop_anim: true, frame_poses: poses });
            }
            "attack" => {
                let lunges = [(-0.08f32, -12.0f32), (-0.12, -18.0), (0.20, 22.0), (0.24, 26.0), (0.09, 9.0), (0.0, 0.0)];
                let mut poses = Vec::new();
                for (lz, rx) in lunges {
                    let mut m = BTreeMap::new();
                    m.insert("body".into(), BonePose { pos: [0.0, if lz > 0.1 { 0.08 } else { 0.0 }, lz], rot: [rx, 0.0, 0.0], scale: [1.0; 3] });
                    m.insert("head".into(), BonePose::rot(rx * 0.5, 0.0, 0.0));
                    m.insert("tail".into(), BonePose::rot(if lz > 0.0 { 24.0 } else { -10.0 }, 0.0, 0.0));
                    m.insert("wing_l".into(), BonePose::rot(0.0, 0.0, if lz > 0.0 { 36.0 } else { -14.0 }));
                    m.insert("wing_r".into(), BonePose::rot(0.0, 0.0, if lz > 0.0 { -36.0 } else { 14.0 }));
                    poses.push(m);
                }
                clips.insert("attack".into(), AnimationClip { name: "attack".into(), frames: poses.len(), fps: 10, loop_anim: false, frame_poses: poses });
            }
            "hit" => {
                let mut poses = Vec::new();
                for k in [0.6f32, 1.0, 0.5, 0.1] {
                    let mut m = BTreeMap::new();
                    m.insert("body".into(), BonePose { pos: [0.0, 0.03 * k, -0.10 * k], rot: [-22.0 * k, 0.0, 0.0], scale: [1.0; 3] });
                    poses.push(m);
                }
                clips.insert("hit".into(), AnimationClip { name: "hit".into(), frames: 4, fps: 10, loop_anim: false, frame_poses: poses });
            }
            "dead" => {
                let mut poses = Vec::new();
                for k in [0.25f32, 0.6, 0.9, 1.0] {
                    let mut m = BTreeMap::new();
                    m.insert("root".into(), BonePose { pos: [0.0, -0.14 * k, 0.0], rot: [-75.0 * k, 0.0, 20.0 * k], scale: [1.0; 3] });
                    poses.push(m);
                }
                clips.insert("dead".into(), AnimationClip { name: "dead".into(), frames: 4, fps: 6, loop_anim: false, frame_poses: poses });
            }
            _ => {}
        }
    }
    clips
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
            clips.insert("idle".into(), AnimationClip { name: "idle".into(), frames: n, fps: 6, loop_anim: true, frame_poses: poses });
        } else if name == "spin" {
            let n = 8;
            let mut poses = Vec::with_capacity(n);
            for i in 0..n {
                let a = tau_frac(i, n);
                let mut m = BTreeMap::new();
                m.insert("item_root".into(), BonePose { pos: [0.0, 0.02 * a.sin(), 0.0], rot: [0.0, i as f32 * (360.0 / n as f32), 0.0], scale: [1.0; 3] });
                poses.push(m);
            }
            clips.insert("spin".into(), AnimationClip { name: "spin".into(), frames: n, fps: 8, loop_anim: true, frame_poses: poses });
        }
    }
    clips
}
