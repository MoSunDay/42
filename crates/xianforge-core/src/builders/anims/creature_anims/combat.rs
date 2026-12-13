//! Per-family combat attack & spellcasting animation builders (`attack`, `cast`, `cast_aoe`)
//! across all 12 independent creature skeleton families with exact `0.250s` `HitFrame` events.

use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

use crate::core::anim_events::AnimEvent;
use crate::core::ir::AnimationClip;

use super::{p_rot, p_trs};

/// 12-frame @ 24fps (`0.50s`) attack clip with anticipation -> sharp strike peak at frame 6 (`0.250s`) -> settle.
pub(super) fn build_attack_clip(fam: &str) -> AnimationClip {
    // Asymmetric anticipation (-z windup), explosive contact peak at index 6 (t = 0.250s), crisp follow-through
    let curve: [(f32, f32, f32); 12] = [
        (0.00, 0.00, 0.0),
        (-0.06, 0.02, -10.0),
        (-0.12, 0.05, -18.0),
        (-0.14, 0.08, -22.0),
        (-0.04, 0.12, -4.0),
        (0.14, 0.14, 18.0),
        (0.28, 0.10, 28.0), // Frame 6: exact HitFrame at 0.250s!
        (0.24, 0.05, 22.0),
        (0.14, 0.02, 12.0),
        (0.06, 0.01, 5.0),
        (0.02, 0.00, 1.5),
        (0.00, 0.00, 0.0),
    ];

    let poses = curve
        .iter()
        .enumerate()
        .map(|(i, &(lz, ly, rx))| {
            let mut m = BTreeMap::new();
            let strike = (5..=8).contains(&i);
            let windup = (1..=4).contains(&i);
            match fam {
                "avian" => {
                    // Wings sweep wide overhead -> eagle swoop peck & talon lunge + balancing tail plume fan!
                    p_trs(&mut m, "body", [0.0, ly + if windup { 0.10 } else { 0.02 }, lz], [rx * 1.1, 0.0, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", if strike { 26.0 } else { -18.0 }, 0.0, 0.0);
                    p_rot(&mut m, "crown", if strike { -18.0 } else { 14.0 }, 0.0, 0.0);
                    p_rot(&mut m, "wing_l", if windup { -34.0 } else { 22.0 }, 0.0, if windup { 56.0 } else if strike { -38.0 } else { 10.0 });
                    p_rot(&mut m, "wing_r", if windup { -34.0 } else { 22.0 }, 0.0, if windup { -56.0 } else if strike { 38.0 } else { -10.0 });
                    p_rot(&mut m, "tail", if strike { -28.0 } else { 22.0 }, 0.0, 0.0);
                }
                "monkey_warrior" => {
                    // Staff vault leap overhead (`wing_l`) -> crushing vertical staff slam + organic whip tail (NO 360° spin!)
                    let staff_rx = if windup { -112.0 } else if strike { 62.0 } else { 10.0 };
                    p_trs(&mut m, "body", [0.0, ly + if windup { 0.14 } else { 0.0 }, lz * 1.05], [rx * 1.05, if windup { -16.0 } else if strike { 18.0 } else { 0.0 }, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", rx * 0.45, if strike { -12.0 } else { 10.0 }, 0.0);
                    p_rot(&mut m, "wing_l", staff_rx, 0.0, if strike { -14.0 } else { 24.0 });
                    p_rot(&mut m, "wing_r", if strike { -36.0 } else { 24.0 }, 0.0, -18.0);
                    p_rot(&mut m, "tail", if strike { 28.0 } else { -12.0 }, if windup { -22.0 } else if strike { 26.0 } else { 0.0 }, 0.0);
                }
                "beast_quad" | "linghu" => {
                    // Articulated 4-leg pounce: hind legs drive hard back, front claws rake forward!
                    let fierce = if fam == "beast_quad" { 1.20 } else { 1.0 };
                    p_trs(&mut m, "body", [0.0, ly * 1.2, lz * 1.15], [rx * fierce, 0.0, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", if strike { 18.0 * fierce } else { -16.0 }, 0.0, 0.0);
                    p_rot(&mut m, "ear_l", if strike { -24.0 } else { 10.0 }, 0.0, -14.0);
                    p_rot(&mut m, "ear_r", if strike { -24.0 } else { 10.0 }, 0.0, 14.0);
                    p_rot(&mut m, "leg_fl", if windup { 24.0 } else if strike { -62.0 * fierce } else { 0.0 }, 0.0, 10.0);
                    p_rot(&mut m, "leg_fr", if windup { 24.0 } else if strike { -54.0 * fierce } else { 0.0 }, 0.0, -10.0);
                    p_rot(&mut m, "leg_bl", if windup { -28.0 } else if strike { 48.0 * fierce } else { 0.0 }, 0.0, 0.0);
                    p_rot(&mut m, "leg_br", if windup { -28.0 } else if strike { 48.0 * fierce } else { 0.0 }, 0.0, 0.0);
                    p_rot(&mut m, "tail", if strike { 30.0 } else { -14.0 }, if strike { 18.0 } else { -12.0 }, 0.0);
                }
                "turtle" => {
                    // Heavy shell ram charge with kicking flippers
                    p_trs(&mut m, "body", [0.0, ly * 0.7, lz * 1.15], [rx * 0.85, 0.0, 0.0], [1.06, 0.94, 1.06]);
                    p_rot(&mut m, "head", if strike { 22.0 } else { -12.0 }, 0.0, 0.0);
                    p_rot(&mut m, "leg_fl", if strike { 42.0 } else { -24.0 }, 0.0, 12.0);
                    p_rot(&mut m, "leg_fr", if strike { 42.0 } else { -24.0 }, 0.0, -12.0);
                    p_rot(&mut m, "leg_bl", if strike { 50.0 } else { -18.0 }, 0.0, 0.0);
                    p_rot(&mut m, "leg_br", if strike { 50.0 } else { -18.0 }, 0.0, 0.0);
                    p_rot(&mut m, "tail", if strike { 20.0 } else { -10.0 }, 0.0, 0.0);
                }
                "serpent" => {
                    // Coiled spring tension -> explosive linear fang strike!
                    p_trs(&mut m, "body", [0.0, ly * 0.8, lz * 1.3], [rx * 1.15, if windup { -24.0 } else if strike { 14.0 } else { 0.0 }, 0.0], [if windup { 1.12 } else { 0.92 }, 1.0, if strike { 1.18 } else { 0.90 }]);
                    p_rot(&mut m, "head", if strike { 28.0 } else { -22.0 }, 0.0, 0.0);
                    p_rot(&mut m, "tail", if strike { -18.0 } else { 18.0 }, if strike { 26.0 } else { -20.0 }, 0.0);
                }
                "dragon_baby" => {
                    p_trs(&mut m, "body", [0.0, ly * 1.25, lz * 1.1], [rx * 1.05, if windup { -14.0 } else { 10.0 }, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", rx * 0.65, 0.0, 0.0);
                    p_rot(&mut m, "wing_l", 0.0, 0.0, if windup { 46.0 } else if strike { -32.0 } else { 8.0 });
                    p_rot(&mut m, "wing_r", 0.0, 0.0, if windup { -46.0 } else if strike { 32.0 } else { -8.0 });
                    p_rot(&mut m, "tail", if strike { 30.0 } else { -14.0 }, if strike { -24.0 } else { 20.0 }, 0.0);
                }
                "sword_spirit" => {
                    // Twin floating sub-blades flare wide then pierce forward in unison!
                    p_trs(&mut m, "body", [0.0, ly, lz * 1.1], [rx * 1.1, 0.0, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", 0.0, if strike { 30.0 } else { -18.0 }, 0.0);
                    p_trs(&mut m, "wing_l", [if windup { 0.14 } else { -0.04 }, 0.0, if strike { 0.24 } else { -0.10 }], [if strike { 68.0 } else { -22.0 }, 0.0, if windup { 28.0 } else { -10.0 }], [1.0; 3]);
                    p_trs(&mut m, "wing_r", [if windup { -0.14 } else { 0.04 }, 0.0, if strike { 0.24 } else { -0.10 }], [if strike { 68.0 } else { -22.0 }, 0.0, if windup { -28.0 } else { 10.0 }], [1.0; 3]);
                    p_rot(&mut m, "tail", 0.0, if strike { 40.0 } else { -20.0 }, 0.0);
                }
                "humanoid_spirit" => {
                    p_trs(&mut m, "body", [0.0, ly * 0.8, lz], [rx * 0.85, if windup { -24.0 } else if strike { 26.0 } else { 0.0 }, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", rx * 0.35, if strike { -14.0 } else { 12.0 }, 0.0);
                    p_rot(&mut m, "wing_l", if windup { -82.0 } else if strike { 56.0 } else { 8.0 }, 0.0, if strike { -24.0 } else { 26.0 });
                    p_rot(&mut m, "wing_r", if strike { -24.0 } else { 16.0 }, 0.0, -20.0);
                    p_rot(&mut m, "tail", 0.0, if strike { 24.0 } else { -16.0 }, 0.0);
                }
                "golem" => {
                    let arm_rx = if windup { -72.0 } else if strike { 52.0 } else { 8.0 };
                    p_trs(&mut m, "body", [0.0, ly + if windup { 0.10 } else { 0.0 }, lz * 0.85], [rx * 0.85, 0.0, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", rx * 0.35, 0.0, 0.0);
                    p_rot(&mut m, "wing_l", arm_rx, 0.0, if strike { -18.0 } else { 24.0 });
                    p_rot(&mut m, "wing_r", arm_rx, 0.0, if strike { 18.0 } else { -24.0 });
                    p_rot(&mut m, "tail", 0.0, (i as f32) * 28.0, 0.0);
                }
                _ => {
                    // `paopao` & `wisp_lotus`
                    let (sxz, sy) = if strike { (1.14, 0.86) } else if windup { (0.92, 1.10) } else { (1.0, 1.0) };
                    p_trs(&mut m, "body", [0.0, ly, lz], [rx, 0.0, 0.0], [sxz, sy, sxz]);
                    p_rot(&mut m, "wing_l", 0.0, 0.0, if strike { 42.0 } else { -20.0 });
                    p_rot(&mut m, "wing_r", 0.0, 0.0, if strike { -42.0 } else { 20.0 });
                    p_rot(&mut m, "crown", rx * 0.4, 0.0, 0.0);
                }
            }
            m
        })
        .collect();

    AnimationClip::new("attack", 24, false, poses).with_events(vec![
        AnimEvent::sfx_cue(0.32, "sfx_sword_slash"),
        AnimEvent::hit_frame(0.50, 0),
    ])
}

pub(super) fn build_cast_clip(fam: &str) -> AnimationClip {
    build_cast_impl(fam, "cast", 12, 1.0)
}

pub(super) fn build_cast_aoe_clip(fam: &str) -> AnimationClip {
    build_cast_impl(fam, "cast_aoe", 14, 1.38)
}

fn build_cast_impl(fam: &str, name: &str, n: usize, power: f32) -> AnimationClip {
    let poses = (0..n)
        .map(|i| {
            let t = i as f32 / (n - 1) as f32;
            // Asymmetric gather (0..0.48) -> explosive release flare (0.48..0.72) -> graceful settle
            let lift = if t < 0.48 {
                let u = t / 0.48;
                u * u * 0.72
            } else if t < 0.72 {
                0.72 + 0.28 * (((t - 0.48) / 0.24) * PI).sin()
            } else {
                0.72 * (1.0 - (t - 0.72) / 0.28)
            };
            let flare = if (0.45..=0.78).contains(&t) {
                (((t - 0.45) / 0.33) * PI).sin()
            } else {
                0.0
            };
            let mut m = BTreeMap::new();
            match fam {
                "paopao" | "wisp_lotus" => {
                    p_trs(&mut m, "body", [0.0, 0.13 * power * lift, 0.0], [-12.0 * power * lift, 0.0, 0.0], [1.0 + 0.10 * flare, 1.0 + 0.08 * lift - 0.08 * flare, 1.0 + 0.10 * flare]);
                    p_rot(&mut m, "wing_l", 0.0, 0.0, 44.0 * power * flare + 24.0 * (TAU * t * 2.0).sin() * lift);
                    p_rot(&mut m, "wing_r", 0.0, 0.0, -44.0 * power * flare - 24.0 * (TAU * t * 2.0).sin() * lift);
                    p_trs(&mut m, "crown", [0.0, 0.04 * lift, 0.0], [0.0, 28.0 * (TAU * t).sin(), 0.0], [1.0 + 0.16 * flare; 3]);
                }
                "avian" => {
                    p_trs(&mut m, "body", [0.0, 0.16 * power * lift, 0.0], [-20.0 * lift + 14.0 * flare, 0.0, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", -18.0 * lift + 12.0 * flare, 0.0, 0.0);
                    p_rot(&mut m, "crown", -14.0 * flare, 0.0, 0.0);
                    p_rot(&mut m, "wing_l", -16.0 * lift, 0.0, 52.0 * lift - 68.0 * flare);
                    p_rot(&mut m, "wing_r", -16.0 * lift, 0.0, -52.0 * lift + 68.0 * flare);
                    p_rot(&mut m, "tail", 24.0 * lift - 18.0 * flare, 12.0 * (TAU * t).sin(), 0.0);
                }
                "linghu" | "beast_quad" => {
                    p_trs(&mut m, "body", [0.0, 0.12 * power * lift, -0.02 * lift], [-20.0 * power * lift, 0.0, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", -16.0 * lift + 10.0 * flare, 0.0, 0.0);
                    p_rot(&mut m, "ear_l", 0.0, 0.0, 20.0 * lift);
                    p_rot(&mut m, "ear_r", 0.0, 0.0, -20.0 * lift);
                    p_trs(&mut m, "tail", [0.0; 3], [28.0 * lift, 20.0 * (TAU * t).sin(), 0.0], [1.0 + 0.14 * flare; 3]);
                    p_rot(&mut m, "leg_fl", -36.0 * lift, 0.0, 0.0);
                    p_rot(&mut m, "leg_fr", -36.0 * lift, 0.0, 0.0);
                    p_rot(&mut m, "leg_bl", 16.0 * lift, 0.0, 0.0);
                    p_rot(&mut m, "leg_br", 16.0 * lift, 0.0, 0.0);
                }
                "turtle" => {
                    p_trs(&mut m, "body", [0.0, 0.10 * power * lift, 0.0], [-14.0 * lift, 14.0 * (TAU * t).sin(), 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", -24.0 * lift, 0.0, 0.0);
                    p_rot(&mut m, "leg_fl", -24.0 * lift, 0.0, 18.0 * lift);
                    p_rot(&mut m, "leg_fr", -24.0 * lift, 0.0, -18.0 * lift);
                    p_rot(&mut m, "tail", 18.0 * lift, 0.0, 0.0);
                }
                "dragon_baby" | "serpent" => {
                    p_trs(&mut m, "body", [0.0, 0.16 * power * lift, 0.04 * flare], [-20.0 * lift, 14.0 * (TAU * t).sin(), 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", -14.0 * lift + 12.0 * flare, -10.0 * (TAU * t).sin(), 0.0);
                    p_rot(&mut m, "tail", 26.0 * lift, 28.0 * (TAU * t).sin(), 0.0);
                    if fam == "dragon_baby" {
                        p_rot(&mut m, "wing_l", 0.0, 0.0, 44.0 * flare);
                        p_rot(&mut m, "wing_r", 0.0, 0.0, -44.0 * flare);
                    }
                }
                _ => {
                    // `monkey_warrior`, `sword_spirit`, `humanoid_spirit`, `golem` (smooth bounded tail, ZERO helicopter!)
                    p_trs(&mut m, "body", [0.0, 0.11 * power * lift, 0.0], [-12.0 * lift + 10.0 * flare, 0.0, 0.0], [1.0; 3]);
                    p_rot(&mut m, "head", -12.0 * lift, 0.0, 0.0);
                    p_trs(&mut m, "wing_l", [0.06 * lift, 0.08 * lift, 0.04 * flare], [-42.0 * lift + 28.0 * flare, 0.0, 46.0 * lift], [1.0; 3]);
                    p_trs(&mut m, "wing_r", [-0.06 * lift, 0.08 * lift, 0.04 * flare], [-42.0 * lift + 28.0 * flare, 0.0, -46.0 * lift], [1.0; 3]);
                    p_rot(&mut m, "tail", 18.0 * lift, 24.0 * (TAU * t).sin(), 0.0);
                }
            }
            m
        })
        .collect();
    AnimationClip::new(name, 24, false, poses).with_events(vec![
        AnimEvent::vfx_cue(0.0, "anticipation"),
        AnimEvent::vfx_cue(0.56, "release"),
    ])
}
