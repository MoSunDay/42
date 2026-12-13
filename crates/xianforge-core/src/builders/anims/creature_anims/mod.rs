//! 12 Independent Articulated Skeleton Animation Libraries for all 32 Xianxia Pets & Bosses.
//!
//! Replaces the legacy 12->5 family collapse with dedicated per-family kinematics across all 12
//! skeleton topologies (`paopao`, `linghu`, `turtle`, `dragon_baby`, `golem`, `avian`, `beast_quad`,
//! `serpent`, `sword_spirit`, `humanoid_spirit`, `wisp_lotus`, `monkey_warrior`) and expands the
//! clip suite to 16 combat-ready clips including `dash`, `dodge`, `summon_in`, `recall_out`,
//! `cast_aoe`, and `hit_heavy` with exact `0.250s` `HitFrame` events.

mod combat;
mod locomotion;

use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

use crate::core::ir::{AnimationClip, BonePose};

/// All 16 standard creature combat & lifecycle animation clips.
pub const STANDARD_CREATURE_ANIMS: [&str; 16] = [
    "idle",
    "walk",
    "dash",
    "attack",
    "cast",
    "cast_aoe",
    "guard",
    "dodge",
    "hit",
    "hit_heavy",
    "sealed",
    "dead",
    "revive",
    "victory",
    "summon_in",
    "recall_out",
];

/// Canonical list of all 12 independent creature skeleton families.
pub const ALL_12_CREATURE_FAMILIES: [&str; 12] = [
    "paopao",
    "linghu",
    "turtle",
    "dragon_baby",
    "golem",
    "avian",
    "beast_quad",
    "serpent",
    "sword_spirit",
    "humanoid_spirit",
    "wisp_lotus",
    "monkey_warrior",
];

/// Normalize an archetype string onto its exact 1-of-12 skeleton family (zero 12->5 collapse!).
pub fn normalize_creature_family(archetype: &str) -> &'static str {
    match archetype {
        "paopao" => "paopao",
        "linghu" => "linghu",
        "turtle" => "turtle",
        "dragon_baby" => "dragon_baby",
        "golem" => "golem",
        "avian" => "avian",
        "beast_quad" => "beast_quad",
        "serpent" => "serpent",
        "sword_spirit" => "sword_spirit",
        "humanoid_spirit" => "humanoid_spirit",
        "wisp_lotus" => "wisp_lotus",
        "monkey_warrior" => "monkey_warrior",
        _ => "golem",
    }
}

pub(super) fn tau_frac(i: usize, n: usize) -> f32 {
    TAU * (i as f32 / n.max(1) as f32)
}

pub(super) fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

pub(super) fn p_rot(m: &mut BTreeMap<String, BonePose>, k: &str, rx: f32, ry: f32, rz: f32) {
    m.insert(k.into(), BonePose::rot(rx, ry, rz));
}

pub(super) fn p_trs(
    m: &mut BTreeMap<String, BonePose>,
    k: &str,
    pos: [f32; 3],
    rot: [f32; 3],
    scale: [f32; 3],
) {
    m.insert(k.into(), BonePose { pos, rot, scale });
}

fn blend_pose_map(target: &BTreeMap<String, BonePose>, w: f32) -> BTreeMap<String, BonePose> {
    let id = BonePose::default();
    target
        .iter()
        .map(|(k, p)| {
            (
                k.clone(),
                BonePose {
                    pos: lerp3(id.pos, p.pos, w),
                    rot: lerp3(id.rot, p.rot, w),
                    scale: lerp3(id.scale, p.scale, w),
                },
            )
        })
        .collect()
}

/// Canonical grounded, origin-centered knocked-down final pose per creature family.
fn creature_dead_final_pose(fam: &str) -> BTreeMap<String, BonePose> {
    let mut m = BTreeMap::new();
    match fam {
        "paopao" | "wisp_lotus" => {
            p_trs(&mut m, "root", [0.0, 0.25, 0.24], [-72.0, 0.0, 14.0], [1.0; 3]);
            p_trs(&mut m, "body", [0.0, -0.02, 0.0], [0.0; 3], [1.05, 0.88, 0.92]);
            p_rot(&mut m, "wing_l", 18.0, 0.0, -28.0);
            p_rot(&mut m, "wing_r", 18.0, 0.0, 28.0);
            p_rot(&mut m, "crown", 16.0, 18.0, 12.0);
        }
        "avian" => {
            p_trs(&mut m, "root", [0.0, 0.38, 0.16], [-64.0, 0.0, 14.0], [1.0; 3]);
            p_trs(&mut m, "body", [0.0, -0.02, 0.0], [8.0, 0.0, 0.0], [1.0; 3]);
            p_rot(&mut m, "head", 20.0, 16.0, -10.0);
            p_rot(&mut m, "wing_l", 12.0, 0.0, -22.0);
            p_rot(&mut m, "wing_r", 12.0, 0.0, 22.0);
            p_rot(&mut m, "crown", 16.0, 0.0, 10.0);
            p_rot(&mut m, "tail", -16.0, 14.0, 0.0);
        }
        "turtle" => {
            p_trs(&mut m, "root", [0.0, 0.56, 0.0], [4.0, 0.0, 174.0], [1.0; 3]);
            p_trs(&mut m, "head", [0.0, 0.0, -0.06], [20.0, 18.0, 0.0], [1.0; 3]);
            p_rot(&mut m, "leg_fl", -24.0, 0.0, 18.0);
            p_rot(&mut m, "leg_fr", -18.0, 0.0, -18.0);
            p_rot(&mut m, "leg_bl", 22.0, 0.0, 14.0);
            p_rot(&mut m, "leg_br", 16.0, 0.0, -14.0);
            p_rot(&mut m, "tail", 18.0, 0.0, 0.0);
        }
        "linghu" | "beast_quad" => {
            p_trs(&mut m, "root", [0.0, 0.09, 0.10], [10.0, 8.0, 0.0], [1.0; 3]);
            p_trs(&mut m, "body", [0.0, -0.09, 0.0], [6.0, 0.0, 0.0], [1.06, 0.88, 1.04]);
            p_trs(&mut m, "head", [0.0, -0.04, 0.04], [20.0, 22.0, -16.0], [1.0; 3]);
            p_rot(&mut m, "ear_l", -14.0, 0.0, -34.0);
            p_rot(&mut m, "ear_r", -14.0, 0.0, 34.0);
            p_trs(&mut m, "tail", [0.0; 3], [-22.0, 4.0, 0.0], [0.92; 3]);
            p_rot(&mut m, "leg_fl", -80.0, 0.0, 24.0);
            p_rot(&mut m, "leg_fr", -80.0, 0.0, -24.0);
            p_rot(&mut m, "leg_bl", 80.0, 0.0, 22.0);
            p_rot(&mut m, "leg_br", 80.0, 0.0, -22.0);
        }
        "dragon_baby" | "serpent" => {
            p_trs(&mut m, "root", [0.42, 0.34, 0.04], [0.0, 0.0, 74.0], [1.0; 3]);
            m.insert("body".into(), BonePose::pos(0.0, -0.06, 0.0));
            p_rot(&mut m, "head", 16.0, 14.0, -14.0);
            p_rot(&mut m, "tail", -12.0, 12.0, -18.0);
            if fam == "dragon_baby" {
                p_rot(&mut m, "wing_l", 14.0, 0.0, -28.0);
                p_rot(&mut m, "wing_r", 14.0, 0.0, 28.0);
            }
        }
        _ => {
            p_trs(&mut m, "root", [0.0, 0.44, 0.50], [-72.0, 0.0, 8.0], [1.0; 3]);
            m.insert("body".into(), BonePose::pos(0.0, -0.10, 0.0));
            p_rot(&mut m, "head", 18.0, 14.0, 0.0);
            p_rot(&mut m, "wing_l", 22.0, 0.0, 26.0);
            p_rot(&mut m, "wing_r", 22.0, 0.0, -26.0);
            p_rot(&mut m, "tail", 0.0, 22.0, 0.0);
        }
    }
    m
}

fn build_sealed_clip(fam: &str) -> AnimationClip {
    let n = 8usize;
    let poses = (0..n)
        .map(|i| {
            let (s, c) = tau_frac(i, n).sin_cos();
            let mut m = BTreeMap::new();
            p_trs(&mut m, "body", [0.025 * s, -0.03 + 0.01 * c, 0.0], [10.0 + 4.0 * c, 8.0 * s, 9.0 * c], [1.0; 3]);
            if !matches!(fam, "paopao" | "wisp_lotus") {
                p_rot(&mut m, "head", 14.0 + 5.0 * c, 18.0 * s, 10.0 * c);
            }
            if matches!(fam, "linghu" | "beast_quad") {
                p_rot(&mut m, "ear_l", 0.0, 0.0, -24.0 + 6.0 * s);
                p_rot(&mut m, "ear_r", 0.0, 0.0, 24.0 + 6.0 * s);
            }
            if matches!(fam, "paopao" | "wisp_lotus" | "avian" | "golem" | "sword_spirit" | "humanoid_spirit" | "monkey_warrior" | "dragon_baby") {
                p_rot(&mut m, "wing_l", 8.0 * c, 0.0, -18.0 + 8.0 * s);
                p_rot(&mut m, "wing_r", -8.0 * c, 0.0, 18.0 + 8.0 * s);
            }
            if matches!(fam, "paopao" | "wisp_lotus" | "avian") {
                p_rot(&mut m, "crown", 8.0 * c, 10.0 * s, 0.0);
            }
            if !matches!(fam, "paopao" | "wisp_lotus") {
                p_rot(&mut m, "tail", -12.0, -16.0 * s, 0.0);
            }
            m
        })
        .collect();
    AnimationClip::new("sealed", 6, true, poses)
}

fn build_hit_clip(fam: &str, heavy: bool) -> AnimationClip {
    let ks = if heavy { [0.45f32, 1.0, 0.92, 0.65, 0.35, 0.12, 0.0].as_slice() } else { [0.6f32, 1.0, 0.5, 0.1].as_slice() };
    let amp = if heavy { 1.48 } else { 1.0 };
    let poses = ks
        .iter()
        .map(|&k| {
            let mut m = BTreeMap::new();
            let sx = 1.0 + (if heavy { 0.16 } else { 0.08 }) * k;
            let sy = 1.0 - (if heavy { 0.18 } else { 0.09 }) * k;
            p_trs(&mut m, "body", [0.0, (if heavy { 0.12 } else { 0.03 }) * k, -0.11 * amp * k], [-22.0 * amp * k, 0.0, (if heavy { 10.0 } else { 0.0 }) * k], [sx, sy, sx]);
            if !matches!(fam, "paopao" | "wisp_lotus") {
                p_rot(&mut m, "head", -16.0 * amp * k, 8.0 * k, 0.0);
                p_rot(&mut m, "tail", 18.0 * k, -14.0 * k, 0.0);
            }
            if matches!(fam, "linghu" | "beast_quad" | "turtle") {
                p_rot(&mut m, "leg_fl", -26.0 * amp * k, 0.0, 12.0 * k);
                p_rot(&mut m, "leg_fr", -26.0 * amp * k, 0.0, -12.0 * k);
                p_rot(&mut m, "leg_bl", 18.0 * k, 0.0, 0.0);
                p_rot(&mut m, "leg_br", 18.0 * k, 0.0, 0.0);
            }
            if matches!(fam, "paopao" | "wisp_lotus" | "avian" | "golem" | "sword_spirit" | "humanoid_spirit" | "monkey_warrior" | "dragon_baby") {
                p_rot(&mut m, "wing_l", -16.0 * k, 0.0, -32.0 * amp * k);
                p_rot(&mut m, "wing_r", -16.0 * k, 0.0, 32.0 * amp * k);
            }
            m
        })
        .collect();
    AnimationClip::new(if heavy { "hit_heavy" } else { "hit" }, if heavy { 16 } else { 10 }, false, poses)
}

fn build_dodge_clip(fam: &str) -> AnimationClip {
    let n = 8usize;
    let poses = (0..n)
        .map(|i| {
            let t = i as f32 / (n - 1) as f32;
            let k = (t * PI).sin();
            let mut m = BTreeMap::new();
            p_trs(&mut m, "body", [0.16 * k, 0.06 * k, -0.05 * k], [8.0 * k, -26.0 * k, -18.0 * k], [0.92 + 0.08 * (1.0 - k), 1.0 + 0.10 * k, 0.96]);
            if !matches!(fam, "paopao" | "wisp_lotus") {
                p_rot(&mut m, "head", -6.0 * k, 22.0 * k, 10.0 * k);
                p_rot(&mut m, "tail", 14.0 * k, 28.0 * k, 0.0);
            }
            if matches!(fam, "paopao" | "wisp_lotus" | "avian" | "golem" | "sword_spirit" | "humanoid_spirit" | "monkey_warrior" | "dragon_baby") {
                p_rot(&mut m, "wing_l", 0.0, 0.0, 32.0 * k);
                p_rot(&mut m, "wing_r", 0.0, 0.0, -18.0 * k);
            }
            m
        })
        .collect();
    AnimationClip::new("dodge", 18, false, poses)
}

fn build_summon_in_clip(fam: &str) -> AnimationClip {
    let n = 10usize;
    let poses = (0..n)
        .map(|i| {
            let t = i as f32 / (n - 1) as f32;
            let hop = (t * PI).sin();
            let settle = (1.0 - t).powi(2);
            let mut m = BTreeMap::new();
            let sy = if t < 0.35 { 0.84 + 0.30 * (t / 0.35) } else { 1.14 - 0.14 * ((t - 0.35) / 0.65) };
            let sx = 1.0 / sy.sqrt();
            p_trs(&mut m, "body", [0.0, 0.24 * hop, -0.10 * settle], [-18.0 * hop + 12.0 * settle, 0.0, 0.0], [sx, sy, sx]);
            if !matches!(fam, "paopao" | "wisp_lotus") {
                p_rot(&mut m, "head", -16.0 * hop, 0.0, 0.0);
                p_rot(&mut m, "tail", 26.0 * hop, 20.0 * (t * TAU).sin(), 0.0);
            }
            if matches!(fam, "linghu" | "beast_quad" | "turtle") {
                p_rot(&mut m, "leg_fl", -34.0 * hop, 0.0, 10.0 * hop);
                p_rot(&mut m, "leg_fr", -34.0 * hop, 0.0, -10.0 * hop);
                p_rot(&mut m, "leg_bl", 28.0 * hop, 0.0, 0.0);
                p_rot(&mut m, "leg_br", 28.0 * hop, 0.0, 0.0);
            }
            if matches!(fam, "paopao" | "wisp_lotus" | "avian" | "golem" | "sword_spirit" | "humanoid_spirit" | "monkey_warrior" | "dragon_baby") {
                p_rot(&mut m, "wing_l", -22.0 * hop, 0.0, 44.0 * hop);
                p_rot(&mut m, "wing_r", -22.0 * hop, 0.0, -44.0 * hop);
            }
            m
        })
        .collect();
    AnimationClip::new("summon_in", 22, false, poses)
}

fn build_recall_out_clip(fam: &str) -> AnimationClip {
    let n = 8usize;
    let poses = (0..n)
        .map(|i| {
            let t = i as f32 / (n - 1) as f32;
            let rise = t * t;
            let s = (1.0 - 0.65 * rise).max(0.20);
            let mut m = BTreeMap::new();
            p_trs(&mut m, "body", [0.0, 0.34 * rise, 0.0], [-14.0 * rise, 140.0 * rise, 0.0], [s * 0.85, s * 1.25, s * 0.85]);
            if !matches!(fam, "paopao" | "wisp_lotus") {
                p_rot(&mut m, "head", -18.0 * rise, 0.0, 0.0);
                p_rot(&mut m, "tail", -20.0 * rise, 0.0, 0.0);
            }
            m
        })
        .collect();
    AnimationClip::new("recall_out", 18, false, poses)
}

fn build_dead_clip(fam: &str) -> AnimationClip {
    let final_pose = creature_dead_final_pose(fam);
    let poses = [0.22f32, 0.56, 0.88, 0.97, 1.0].iter().map(|&w| blend_pose_map(&final_pose, w)).collect();
    AnimationClip::new("dead", 7, false, poses)
}

fn build_revive_clip(fam: &str) -> AnimationClip {
    let final_pose = creature_dead_final_pose(fam);
    let stages = [(1.00f32, 0.00f32), (0.76, 0.00), (0.48, 0.02), (0.22, 0.05), (0.06, 0.09), (0.00, 0.04), (0.00, 0.00)];
    let poses = stages
        .iter()
        .map(|&(w, pop_y)| {
            let mut m = blend_pose_map(&final_pose, w);
            if pop_y > 0.0 {
                m.entry("body".into()).or_default().pos[1] += pop_y;
            }
            m
        })
        .collect();
    AnimationClip::new("revive", 9, false, poses)
}

pub fn build_creature_animations(archetype: &str, requested: &[String]) -> BTreeMap<String, AnimationClip> {
    let fam = normalize_creature_family(archetype);
    requested
        .iter()
        .filter_map(|name| {
            let clip = match name.as_str() {
                "idle" => locomotion::build_idle_clip(fam),
                "walk" => locomotion::build_walk_clip(fam),
                "dash" => locomotion::build_dash_clip(fam),
                "attack" => combat::build_attack_clip(fam),
                "cast" => combat::build_cast_clip(fam),
                "cast_aoe" => combat::build_cast_aoe_clip(fam),
                "guard" => locomotion::build_guard_clip(fam),
                "dodge" => build_dodge_clip(fam),
                "hit" => build_hit_clip(fam, false),
                "hit_heavy" => build_hit_clip(fam, true),
                "sealed" => build_sealed_clip(fam),
                "dead" => build_dead_clip(fam),
                "revive" => build_revive_clip(fam),
                "victory" => locomotion::build_victory_clip(fam),
                "summon_in" => build_summon_in_clip(fam),
                "recall_out" => build_recall_out_clip(fam),
                _ => return None,
            };
            Some((name.clone(), clip))
        })
        .collect()
}
