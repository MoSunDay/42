//! Per-family locomotion, stance, and victory animation builders (`idle`, `walk`, `dash`, `guard`, `victory`)
//! across all 12 independent creature skeleton families (zero frozen bones, zero monkey helicopter tail!).

use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

use crate::core::ir::{AnimationClip, BonePose};

use super::{p_rot, p_trs, tau_frac};

pub(super) fn build_idle_clip(fam: &str) -> AnimationClip {
    let n = 8usize;
    let poses = (0..n)
        .map(|i| {
            let (s, c) = tau_frac(i, n).sin_cos();
            let mut m = BTreeMap::new();
            match fam {
                "paopao" => {
                    p_trs(&mut m, "body", [0.0, 0.045 * (s + 1.0) * 0.5, 0.0], [0.0; 3], [1.0 - 0.05 * s, 1.0 + 0.07 * s, 1.0 - 0.05 * s]);
                    p_rot(&mut m, "wing_l", 0.0, 0.0, 22.0 * s);
                    p_rot(&mut m, "wing_r", 0.0, 0.0, -22.0 * s);
                    p_rot(&mut m, "crown", 0.0, 14.0 * c, 0.0);
                }
                "wisp_lotus" => {
                    p_trs(&mut m, "body", [0.0, 0.055 * s, 0.0], [4.0 * c, 12.0 * s, 3.0 * c], [1.0 + 0.04 * c, 1.0 - 0.03 * c, 1.0 + 0.04 * c]);
                    p_rot(&mut m, "wing_l", 8.0 * s, 10.0 * c, 18.0 * s);
                    p_rot(&mut m, "wing_r", 8.0 * s, -10.0 * c, -18.0 * s);
                    p_trs(&mut m, "crown", [0.0, 0.025 * c, 0.0], [0.0, 24.0 * s, 0.0], [1.0 + 0.08 * s; 3]);
                }
                "avian" => {
                    // Alert floating wingbeat + proud head bob + crown feather shimmer + balancing tail plume!
                    p_trs(&mut m, "body", [0.0, 0.065 * s, 0.0], [5.0 * c, 0.0, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", -6.0 * c, 9.0 * s, 4.0 * c);
                    p_rot(&mut m, "crown", -8.0 * s, 6.0 * c, 0.0);
                    p_rot(&mut m, "wing_l", 6.0 * c, 0.0, 30.0 * s + 6.0);
                    p_rot(&mut m, "wing_r", 6.0 * c, 0.0, -30.0 * s - 6.0);
                    p_rot(&mut m, "tail", -12.0 * s, 8.0 * c, 0.0);
                }
                "monkey_warrior" => {
                    // Agile martial combat bounce + staff breathing sway + natural S-curved tail (NO 360° spin!)
                    p_trs(&mut m, "body", [0.0, 0.035 * s.abs(), 0.0], [6.0 + 3.0 * s, 6.0 * c, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", -5.0 * s, -8.0 * c, 4.0 * s);
                    p_rot(&mut m, "wing_l", -14.0 + 8.0 * s, 6.0 * c, 10.0);
                    p_rot(&mut m, "wing_r", 12.0 - 8.0 * s, -6.0 * c, -12.0);
                    p_rot(&mut m, "tail", 14.0 + 10.0 * s, 22.0 * c, 8.0 * s);
                }
                "sword_spirit" => {
                    p_trs(&mut m, "body", [0.0, 0.055 * s, 0.0], [3.0 * c, 8.0 * s, 0.0], [1.0; 3]);
                    p_trs(&mut m, "head", [0.0, 0.03 * c, 0.0], [0.0, 20.0 * s, 0.0], [1.0 + 0.06 * s; 3]);
                    p_trs(&mut m, "wing_l", [0.02 * c, 0.04 * s, 0.0], [8.0 * s, 14.0 * c, 12.0 * s], [1.0; 3]);
                    p_trs(&mut m, "wing_r", [-0.02 * c, -0.04 * s, 0.0], [-8.0 * s, -14.0 * c, -12.0 * s], [1.0; 3]);
                    p_rot(&mut m, "tail", 0.0, 36.0 * s, 4.0 * c);
                }
                "humanoid_spirit" => {
                    p_trs(&mut m, "body", [0.0, 0.045 * s, 0.0], [3.0 * c, 5.0 * s, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", 4.0 * s, -6.0 * c, 3.0 * s);
                    p_rot(&mut m, "wing_l", -10.0 + 6.0 * s, 0.0, 14.0 + 5.0 * c);
                    p_rot(&mut m, "wing_r", 6.0 * c, 0.0, -14.0 - 5.0 * s);
                    p_rot(&mut m, "tail", 4.0 * c, 18.0 * s, 0.0);
                }
                "dragon_baby" => {
                    p_trs(&mut m, "body", [0.0, 0.048 * s, 0.0], [4.0 * c, 6.0 * s, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", -4.0 * c, 7.0 * c, 0.0);
                    p_rot(&mut m, "tail", 14.0 * s, 22.0 * c, 0.0);
                    p_rot(&mut m, "wing_l", 0.0, 0.0, 18.0 * s);
                    p_rot(&mut m, "wing_r", 0.0, 0.0, -18.0 * s);
                }
                "serpent" => {
                    p_trs(&mut m, "body", [0.025 * s, 0.03 * c, 0.0], [5.0 * c, 14.0 * s, 5.0 * s], [1.0; 3]);
                    p_rot(&mut m, "head", -6.0 * c, -12.0 * s, 4.0 * c);
                    p_rot(&mut m, "tail", 6.0 * s, 24.0 * c, 0.0);
                }
                "golem" => {
                    m.insert("body".into(), BonePose::pos(0.0, 0.045 * s, 0.0));
                    p_rot(&mut m, "head", 3.0 * s, 4.0 * c, 0.0);
                    m.insert("wing_l".into(), BonePose::pos(0.0, 0.035 * c, 0.0));
                    m.insert("wing_r".into(), BonePose::pos(0.0, -0.035 * c, 0.0));
                    p_rot(&mut m, "tail", 0.0, 28.0 * s, 0.0);
                }
                "turtle" => {
                    p_trs(&mut m, "body", [0.0, 0.016 * s, 0.0], [3.0 * c, 0.0, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", 5.0 * s, 7.0 * c, 0.0);
                    p_rot(&mut m, "tail", 8.0 * s, 14.0 * c, 0.0);
                    p_rot(&mut m, "leg_fl", 6.0 * s, 0.0, 4.0 * c);
                    p_rot(&mut m, "leg_fr", -6.0 * s, 0.0, -4.0 * c);
                    p_rot(&mut m, "leg_bl", -5.0 * s, 0.0, 0.0);
                    p_rot(&mut m, "leg_br", 5.0 * s, 0.0, 0.0);
                }
                _ => {
                    // `linghu` & `beast_quad`
                    let beast_scale = if fam == "beast_quad" { 1.25 } else { 1.0 };
                    p_trs(&mut m, "body", [0.0, 0.018 * s, 0.0], [3.0 * c, 0.0, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", 4.5 * s, 6.0 * c, 0.0);
                    p_rot(&mut m, "tail", 11.0 * s, 20.0 * c * beast_scale, 0.0);
                    p_rot(&mut m, "ear_l", 0.0, 0.0, 8.0 * s);
                    p_rot(&mut m, "ear_r", 0.0, 0.0, -8.0 * s);
                    p_rot(&mut m, "leg_fl", 5.0 * s, 0.0, 0.0);
                    p_rot(&mut m, "leg_fr", -5.0 * s, 0.0, 0.0);
                    p_rot(&mut m, "leg_bl", -4.0 * s, 0.0, 0.0);
                    p_rot(&mut m, "leg_br", 4.0 * s, 0.0, 0.0);
                }
            }
            m
        })
        .collect();
    AnimationClip::new("idle", 8, true, poses)
}

pub(super) fn build_walk_clip(fam: &str) -> AnimationClip {
    let n = 8usize;
    let poses = (0..n)
        .map(|i| {
            let (s, c) = tau_frac(i, n).sin_cos();
            let hop = s.max(0.0);
            let mut m = BTreeMap::new();
            match fam {
                "paopao" | "wisp_lotus" => {
                    p_trs(&mut m, "body", [0.0, 0.15 * hop, 0.0], [10.0 * s, 0.0, 0.0], [1.0 - 0.08 * hop, 1.0 + 0.12 * hop, 1.0 - 0.08 * hop]);
                    p_rot(&mut m, "wing_l", 0.0, 0.0, 34.0 * c);
                    p_rot(&mut m, "wing_r", 0.0, 0.0, -34.0 * c);
                    p_rot(&mut m, "crown", -8.0 * s, 16.0 * c, 0.0);
                }
                "avian" => {
                    p_trs(&mut m, "body", [0.0, 0.12 * s, 0.05], [14.0 + 5.0 * c, 0.0, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", -10.0, 5.0 * s, 0.0);
                    p_rot(&mut m, "crown", -12.0 * c, 0.0, 0.0);
                    p_rot(&mut m, "wing_l", 12.0 * s, 0.0, 44.0 * c);
                    p_rot(&mut m, "wing_r", 12.0 * s, 0.0, -44.0 * c);
                    p_rot(&mut m, "tail", -16.0 + 12.0 * s, 8.0 * c, 0.0);
                }
                "monkey_warrior" => {
                    p_trs(&mut m, "body", [0.0, 0.11 * hop, 0.04], [14.0, 8.0 * s, 4.0 * c], [1.0; 3]);
                    p_rot(&mut m, "head", -8.0, -6.0 * s, 0.0);
                    p_rot(&mut m, "wing_l", -26.0 + 18.0 * s, 0.0, 12.0);
                    p_rot(&mut m, "wing_r", 24.0 * c, 0.0, -12.0);
                    p_rot(&mut m, "tail", 18.0 + 10.0 * c, 26.0 * s, 0.0);
                }
                "sword_spirit" | "humanoid_spirit" | "golem" => {
                    p_trs(&mut m, "body", [0.0, 0.05 * s, 0.05], [12.0, 5.0 * s, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", -8.0, -4.0 * s, 0.0);
                    p_rot(&mut m, "wing_l", 20.0 * s, 0.0, 12.0);
                    p_rot(&mut m, "wing_r", -20.0 * s, 0.0, -12.0);
                    p_rot(&mut m, "tail", 0.0, 24.0 * s, 0.0);
                }
                "dragon_baby" | "serpent" => {
                    p_trs(&mut m, "body", [0.04 * s, 0.06 * c, 0.03], [9.0 * c, 16.0 * s, 7.0 * s], [1.0; 3]);
                    p_rot(&mut m, "head", -6.0 * c, -10.0 * s, 0.0);
                    p_rot(&mut m, "tail", 14.0 * s, -26.0 * s, 0.0);
                    if fam == "dragon_baby" {
                        p_rot(&mut m, "wing_l", 0.0, 0.0, 28.0 * c);
                        p_rot(&mut m, "wing_r", 0.0, 0.0, -28.0 * c);
                    }
                }
                _ => {
                    // `linghu`, `beast_quad`, `turtle`
                    let stride = if fam == "turtle" { 22.0 } else { 36.0 };
                    p_trs(&mut m, "body", [0.0, 0.055 * s.abs(), 0.0], [7.0 * c, 0.0, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", -4.0 * c, 5.0 * s, 0.0);
                    p_rot(&mut m, "leg_fl", stride * s, 0.0, 0.0);
                    p_rot(&mut m, "leg_fr", -stride * s, 0.0, 0.0);
                    p_rot(&mut m, "leg_bl", -stride * s, 0.0, 0.0);
                    p_rot(&mut m, "leg_br", stride * s, 0.0, 0.0);
                    p_rot(&mut m, "tail", 16.0, 24.0 * s, 0.0);
                    if fam != "turtle" {
                        p_rot(&mut m, "ear_l", -10.0, 0.0, 6.0 * c);
                        p_rot(&mut m, "ear_r", -10.0, 0.0, -6.0 * c);
                    }
                }
            }
            m
        })
        .collect();
    AnimationClip::new("walk", 12, true, poses)
}

pub(super) fn build_dash_clip(fam: &str) -> AnimationClip {
    let n = 8usize;
    let poses = (0..n)
        .map(|i| {
            let t = i as f32 / (n - 1) as f32;
            let (s, c) = (t * TAU).sin_cos();
            let mut m = BTreeMap::new();
            let lean = match fam {
                "avian" | "dragon_baby" | "sword_spirit" => 26.0,
                "turtle" => 16.0,
                _ => 22.0,
            };
            p_trs(&mut m, "body", [0.0, 0.08 * (t * PI).sin(), 0.08], [lean, 0.0, 0.0], [0.92, 1.06, 1.08]);
            if !matches!(fam, "paopao" | "wisp_lotus") {
                p_rot(&mut m, "head", -lean * 0.65, 0.0, 0.0);
                p_rot(&mut m, "tail", -18.0 + 10.0 * s, 16.0 * c, 0.0);
            }
            if matches!(fam, "linghu" | "beast_quad" | "turtle") {
                p_rot(&mut m, "leg_fl", -46.0 * s - 12.0, 0.0, 0.0);
                p_rot(&mut m, "leg_fr", 46.0 * s - 12.0, 0.0, 0.0);
                p_rot(&mut m, "leg_bl", 48.0 * s + 16.0, 0.0, 0.0);
                p_rot(&mut m, "leg_br", -48.0 * s + 16.0, 0.0, 0.0);
            }
            if matches!(fam, "paopao" | "wisp_lotus" | "avian" | "golem" | "sword_spirit" | "humanoid_spirit" | "monkey_warrior" | "dragon_baby") {
                let sweep = if fam == "avian" { -44.0 + 24.0 * s } else { -28.0 + 14.0 * s };
                p_rot(&mut m, "wing_l", sweep, 0.0, -24.0);
                p_rot(&mut m, "wing_r", sweep, 0.0, 24.0);
            }
            m
        })
        .collect();
    AnimationClip::new("dash", 18, true, poses)
}

pub(super) fn build_guard_clip(fam: &str) -> AnimationClip {
    let n = 6usize;
    let poses = (0..n)
        .map(|i| {
            let s = tau_frac(i, n).sin();
            let mut m = BTreeMap::new();
            match fam {
                "turtle" => {
                    p_trs(&mut m, "body", [0.0, -0.045 + 0.006 * s, 0.0], [4.0, 0.0, 0.0], [1.03, 0.98, 1.03]);
                    p_trs(&mut m, "head", [0.0, -0.02, -0.14], [8.0, 0.0, 0.0], [0.76; 3]);
                    for leg in ["leg_fl", "leg_fr", "leg_bl", "leg_br"] {
                        p_trs(&mut m, leg, [0.0, 0.04, 0.0], [0.0; 3], [0.72; 3]);
                    }
                    p_trs(&mut m, "tail", [0.0, 0.02, 0.06], [0.0; 3], [0.70; 3]);
                }
                "paopao" | "wisp_lotus" => {
                    p_trs(&mut m, "body", [0.0, -0.04 + 0.008 * s, 0.0], [6.0, 0.0, 0.0], [1.14, 0.84 + 0.02 * s, 1.14]);
                    p_rot(&mut m, "wing_l", 0.0, 52.0, -18.0);
                    p_rot(&mut m, "wing_r", 0.0, -52.0, 18.0);
                    m.insert("crown".into(), BonePose::pos(0.0, -0.02, 0.0));
                }
                "avian" => {
                    p_trs(&mut m, "body", [0.0, -0.04 + 0.01 * s, -0.02], [10.0, 0.0, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", -10.0, 0.0, 0.0);
                    p_rot(&mut m, "wing_l", -14.0, 48.0, -20.0);
                    p_rot(&mut m, "wing_r", -14.0, -48.0, 20.0);
                    p_rot(&mut m, "tail", 24.0, 0.0, 0.0);
                }
                "linghu" | "beast_quad" => {
                    p_trs(&mut m, "body", [0.0, -0.055 + 0.008 * s, -0.02], [12.0, 0.0, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", -8.0, 0.0, 0.0);
                    p_rot(&mut m, "ear_l", -18.0, 0.0, -20.0);
                    p_rot(&mut m, "ear_r", -18.0, 0.0, 20.0);
                    p_rot(&mut m, "tail", 36.0 + 4.0 * s, 0.0, 0.0);
                }
                "dragon_baby" | "serpent" => {
                    p_trs(&mut m, "body", [0.0, -0.04 + 0.01 * s, -0.02], [12.0, -8.0, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", -10.0, 8.0, 0.0);
                    p_rot(&mut m, "tail", 28.0, 24.0 + 6.0 * s, 0.0);
                }
                _ => {
                    // `monkey_warrior`, `sword_spirit`, `humanoid_spirit`, `golem`
                    p_trs(&mut m, "body", [0.0, -0.05 + 0.01 * s, 0.0], [8.0, 0.0, 0.0], [1.0; 3]);
                    p_trs(&mut m, "wing_l", [-0.08, -0.02, 0.12], [-24.0, -34.0, -16.0], [1.0; 3]);
                    p_trs(&mut m, "wing_r", [0.08, -0.02, 0.12], [-24.0, 34.0, 16.0], [1.0; 3]);
                    p_rot(&mut m, "tail", 14.0, 16.0 * s, 0.0);
                }
            }
            m
        })
        .collect();
    AnimationClip::new("guard", 6, true, poses)
}

pub(super) fn build_victory_clip(fam: &str) -> AnimationClip {
    let hops = [0.0f32, 0.14, 0.02, 0.18, 0.05, 0.02, 0.01, 0.0];
    let poses = hops
        .iter()
        .enumerate()
        .map(|(i, &hy)| {
            let (t, mut m) = (i as f32 / (hops.len() - 1) as f32, BTreeMap::new());
            match fam {
                "paopao" | "wisp_lotus" => {
                    let st = if hy > 0.08 { 0.10 } else { -0.05 * (1.0 - t) };
                    p_trs(&mut m, "body", [0.0, hy, 0.0], [0.0, 20.0 * (TAU * t).sin(), 0.0], [1.0 - st, 1.0 + st, 1.0 - st]);
                    p_rot(&mut m, "wing_l", 0.0, 0.0, 38.0 * (TAU * t * 2.0).sin());
                    p_rot(&mut m, "wing_r", 0.0, 0.0, -38.0 * (TAU * t * 2.0).sin());
                    p_rot(&mut m, "crown", 0.0, 26.0 * (TAU * t).sin(), 0.0);
                }
                "avian" => {
                    p_trs(&mut m, "body", [0.0, hy + 0.06, 0.0], [-14.0 * (hy * 4.5), 14.0 * (TAU * t).sin(), 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", -16.0 * (hy * 4.5), 0.0, 0.0);
                    p_rot(&mut m, "wing_l", 0.0, 0.0, 48.0 * (TAU * t * 2.0).sin());
                    p_rot(&mut m, "wing_r", 0.0, 0.0, -48.0 * (TAU * t * 2.0).sin());
                    p_rot(&mut m, "tail", 20.0, 18.0 * (TAU * t).sin(), 0.0);
                }
                "monkey_warrior" | "sword_spirit" | "humanoid_spirit" | "golem" => {
                    let rise = (PI * t.min(0.85) / 0.85).sin();
                    p_trs(&mut m, "body", [0.0, 0.12 * rise + 0.04, 0.0], [-8.0 * rise, 12.0 * (TAU * t).sin(), 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", -10.0 * rise, 0.0, 0.0);
                    p_rot(&mut m, "wing_l", -52.0 * rise - 18.0, 0.0, 30.0);
                    p_rot(&mut m, "wing_r", -44.0 * rise - 14.0, 0.0, -28.0);
                    p_rot(&mut m, "tail", 18.0 * rise, 26.0 * (TAU * t).sin(), 0.0);
                }
                _ => {
                    p_trs(&mut m, "body", [0.0, hy * 0.85, 0.0], [-10.0 * (hy * 5.0), 14.0 * (TAU * t).sin(), 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", -12.0 * (hy * 5.0), -8.0 * (TAU * t).sin(), 0.0);
                    p_rot(&mut m, "tail", 22.0, 26.0 * (TAU * t * 2.0).sin(), 0.0);
                    if matches!(fam, "linghu" | "beast_quad" | "turtle") {
                        p_rot(&mut m, "leg_fl", -28.0 * (hy * 5.0), 0.0, 12.0);
                        p_rot(&mut m, "leg_fr", -28.0 * (hy * 5.0), 0.0, -12.0);
                    }
                }
            }
            m
        })
        .collect();
    AnimationClip::new("victory", 9, false, poses)
}
