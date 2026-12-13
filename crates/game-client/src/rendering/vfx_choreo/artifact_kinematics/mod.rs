//! Pure 6-Archetype Physical Motion Kinematics for all 24 Tactical Artifacts.
//!
//! Replaces uniform `u * 360°` icon spin with authentic physical trajectories:
//! - `Bell`: overhead enlarge + 28Hz damped toll swing + 3 descending sonic rings
//! - `Mirror`: lock facing camp + specular prism convergence + 3-fan protective light curtain
//! - `Vessel`: ascend + tilt 45° pouring cascading elixir / starry stream onto allies
//! - `Drum`: upright broadside + dual phantom drumstick double-strike squash + radial airwaves
//! - `OffensiveWeapon`: coil pullback + high-speed target lunge/dive + detonation burst
//! - `BannerSealFan`: vertical banner curtain flutter / heavy seal stamp slam / sweeping wind fan

mod effects;

pub use effects::append_archetype_effect_draws;

use std::f32::consts::{PI, TAU};

/// Canonical list of all 24 tactical artifacts defined in `crates/game-data/data/artifacts.toml`.
pub const ALL_24_ARTIFACT_IDS: [&str; 24] = [
    "art_taiqing_vase",
    "art_suxue_cup",
    "art_liangyi_mirror",
    "art_xuanhuang_bell",
    "art_guixu_gourd",
    "art_ganlin_chalice",
    "art_qingdi_lotus",
    "art_fanhun_talisman",
    "art_pojun_sword",
    "art_guanri_cone",
    "art_lihuo_lamp",
    "art_chixiao_banner",
    "art_suohun_bell",
    "art_hanyu_pendant",
    "art_songfeng_fan",
    "art_jinglei_drum",
    "art_chengfeng_seal",
    "art_xuanshuang_seal",
    "art_fuyao_flag",
    "art_cangqiong_drum",
    "art_zhenyue_seal",
    "art_xuanjia_shield",
    "art_suiyue_hammer",
    "art_zhoutian_banner",
];

/// Six physical motion archetypes governing 3D artifact choreography across all 24 artifacts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArtifactMotionArchetype {
    Bell,
    Mirror,
    Vessel,
    Drum,
    OffensiveWeapon,
    BannerSealFan,
}

/// Pure explicit classifier mapping every one of the 24 artifacts to its physical archetype.
pub fn classify_artifact_archetype(artifact_id: &str) -> ArtifactMotionArchetype {
    match artifact_id {
        "art_xuanhuang_bell" | "art_suohun_bell" => ArtifactMotionArchetype::Bell,
        "art_liangyi_mirror" => ArtifactMotionArchetype::Mirror,
        "art_taiqing_vase" | "art_suxue_cup" | "art_ganlin_chalice" | "art_guixu_gourd" => {
            ArtifactMotionArchetype::Vessel
        }
        "art_jinglei_drum" | "art_cangqiong_drum" => ArtifactMotionArchetype::Drum,
        "art_pojun_sword" | "art_guanri_cone" | "art_lihuo_lamp" | "art_suiyue_hammer" => {
            ArtifactMotionArchetype::OffensiveWeapon
        }
        _ => ArtifactMotionArchetype::BannerSealFan,
    }
}

/// Evaluated 3D transform & elastic deformation of an active floating artifact at normalized time `u`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArtifactPoseSample {
    pub pos: [f32; 3],
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub roll_deg: f32,
    pub scale_xyz: [f32; 3],
    pub scale_uniform: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BannerSubStyle {
    FlagCurtain,
    HeavySealStamp,
    WindFanSweep,
    LotusRadiance,
}

pub(super) fn banner_sub_style(artifact_id: &str) -> BannerSubStyle {
    match artifact_id {
        "art_fuyao_flag" | "art_zhoutian_banner" | "art_chixiao_banner" => {
            BannerSubStyle::FlagCurtain
        }
        "art_chengfeng_seal"
        | "art_xuanshuang_seal"
        | "art_zhenyue_seal"
        | "art_xuanjia_shield" => BannerSubStyle::HeavySealStamp,
        "art_songfeng_fan" => BannerSubStyle::WindFanSweep,
        _ => BannerSubStyle::LotusRadiance,
    }
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn pulse_bell(u: f32, center: f32, width: f32) -> f32 {
    let dt = u - center;
    if dt < 0.0 || dt > width {
        0.0
    } else {
        let x = dt / width;
        (1.0 - x).powi(2) * (x * PI).sin().max(0.0) * 2.2
    }
}

/// Pure function evaluating 3D pose, orientation, and squash/stretch for any of the 24 artifacts.
#[allow(clippy::too_many_arguments)]
pub fn sample_artifact_kinematics(
    artifact_id: &str,
    start_pos: [f32; 3],
    hover_pos: [f32; 3],
    target_pos: [f32; 3],
    target_yaw_deg: f32,
    is_major_tactic: bool,
    u_raw: f32,
) -> ArtifactPoseSample {
    let u = u_raw.clamp(0.0, 1.0);
    let scale_in = (u / 0.18).clamp(0.0, 1.0);
    let scale_out = 1.0 - ((u - 0.82).max(0.0) / 0.18).clamp(0.0, 1.0);
    let base_scale = if is_major_tactic { 1.85 } else { 1.60 };
    let scale_uniform = (base_scale * scale_in * scale_out).max(0.08);
    let rise = 1.0 - (1.0 - (u / 0.26).clamp(0.0, 1.0)).powi(3);

    match classify_artifact_archetype(artifact_id) {
        ArtifactMotionArchetype::Bell => {
            let apex = [hover_pos[0], hover_pos[1] + 0.34, hover_pos[2]];
            let mut pos = lerp3(start_pos, apex, rise);
            let (mut roll_deg, mut pitch_deg) = (0.0, 0.0);
            let mut scale_xyz = [1.0, 1.0, 1.0];
            if u >= 0.26 {
                let tu = ((u - 0.26) / 0.56).clamp(0.0, 1.0);
                let decay = 1.0 - tu * 0.45;
                roll_deg = (tu * TAU * 6.5).sin() * 24.0 * decay;
                pitch_deg = (tu * TAU * 3.25).cos() * 10.0 * decay;
                let rp = pulse_bell(u, 0.28, 0.14) + pulse_bell(u, 0.45, 0.14) + pulse_bell(u, 0.62, 0.14);
                pos[1] -= 0.08 * rp;
                scale_xyz = [1.14 + 0.12 * rp, 1.14 - 0.08 * rp, 1.14 + 0.12 * rp];
            }
            ArtifactPoseSample { pos, yaw_deg: target_yaw_deg, pitch_deg, roll_deg, scale_xyz, scale_uniform }
        }
        ArtifactMotionArchetype::Mirror => {
            let mut pos = lerp3(start_pos, [hover_pos[0], hover_pos[1] + 0.18, hover_pos[2]], rise);
            pos[1] += (u * TAU).sin() * 0.04;
            let flip_ease = 1.0 - (1.0 - (u / 0.24).clamp(0.0, 1.0)).powi(3);
            let yaw_deg = target_yaw_deg + (1.0 - flip_ease) * 180.0;
            let pitch_deg = 18.0 * flip_ease;
            let roll_deg = (u * TAU * 1.5).sin() * 3.5;
            let flare = if (0.26..=0.78).contains(&u) { (((u - 0.26) / 0.52) * PI).sin().max(0.0) } else { 0.0 };
            ArtifactPoseSample {
                pos, yaw_deg, pitch_deg, roll_deg,
                scale_xyz: [1.0 + 0.16 * flare, 1.0 + 0.16 * flare, 1.0 - 0.08 * flare],
                scale_uniform,
            }
        }
        ArtifactMotionArchetype::Vessel => {
            let mut pos = lerp3(start_pos, [hover_pos[0], hover_pos[1] + 0.22, hover_pos[2]], rise);
            pos[1] += (u * TAU * 1.2).sin() * 0.05;
            let pour_in = ((u - 0.22) / 0.14).clamp(0.0, 1.0);
            let pour_out = 1.0 - ((u - 0.76).max(0.0) / 0.20).clamp(0.0, 1.0);
            let tilt_env = pour_in * pour_in * (3.0 - 2.0 * pour_in) * pour_out;
            ArtifactPoseSample {
                pos, yaw_deg: target_yaw_deg, pitch_deg: 45.0 * tilt_env,
                roll_deg: (u * TAU * 2.0).sin() * 6.5 * tilt_env,
                scale_xyz: [1.0 + 0.06 * tilt_env, 1.04, 1.0 + 0.06 * tilt_env],
                scale_uniform,
            }
        }
        ArtifactMotionArchetype::Drum => {
            let mut pos = lerp3(start_pos, [hover_pos[0], hover_pos[1] + 0.14, hover_pos[2]], rise);
            let p1 = pulse_bell(u, 0.32, 0.18);
            let p2 = pulse_bell(u, 0.54, 0.20);
            let p = (p1 + p2).min(1.25);
            pos[1] -= 0.10 * p;
            ArtifactPoseSample {
                pos, yaw_deg: target_yaw_deg, pitch_deg: -16.0 * p, roll_deg: (p1 - p2) * 12.0,
                scale_xyz: [1.0 + 0.24 * p, 1.0 - 0.18 * p, 1.0 + 0.22 * p],
                scale_uniform,
            }
        }
        ArtifactMotionArchetype::OffensiveWeapon => {
            let is_hammer = artifact_id == "art_suiyue_hammer";
            let (dx, dz) = (target_pos[0] - start_pos[0], target_pos[2] - start_pos[2]);
            let len = (dx * dx + dz * dz).sqrt().max(0.05);
            let (dir_x, dir_z) = (dx / len, dz / len);
            let coil_pos = [
                hover_pos[0] - dir_x * 0.45,
                hover_pos[1] + if is_hammer { 0.45 } else { 0.05 },
                hover_pos[2] - dir_z * 0.45,
            ];
            let impact_pos = [target_pos[0], if is_hammer { 0.52 } else { 0.86 }, target_pos[2]];
            let (pos, pitch_deg, roll_deg, scale_xyz) = if u < 0.28 {
                let e = 1.0 - (1.0 - (u / 0.28).clamp(0.0, 1.0)).powi(2);
                (lerp3(start_pos, coil_pos, e), if is_hammer { -34.0 * e } else { -18.0 * e }, 0.0, [0.92, 1.12, 0.94])
            } else if u < 0.56 {
                let t = ((u - 0.28) / 0.28).clamp(0.0, 1.0);
                let accel = t.powf(1.65);
                let mut p = lerp3(coil_pos, impact_pos, accel);
                if is_hammer { p[1] += 1.05 * 4.0 * t * (1.0 - t); }
                let pitch = if is_hammer { -34.0 + 112.0 * accel } else { 32.0 * accel };
                (p, pitch, if is_hammer { 0.0 } else { t * 24.0 }, [0.84, 0.88, 1.32])
            } else {
                let t = ((u - 0.56) / 0.44).clamp(0.0, 1.0);
                let reb = (1.0 - t).powi(2);
                let p = [impact_pos[0] - dir_x * 0.24 * t, impact_pos[1] + 0.28 * t, impact_pos[2] - dir_z * 0.24 * t];
                (p, if is_hammer { 78.0 * reb } else { 18.0 * reb }, 0.0, [1.0 + 0.24 * reb, 1.0 - 0.20 * reb, 1.0 + 0.20 * reb])
            };
            ArtifactPoseSample { pos, yaw_deg: target_yaw_deg, pitch_deg, roll_deg, scale_xyz, scale_uniform }
        }
        ArtifactMotionArchetype::BannerSealFan => match banner_sub_style(artifact_id) {
            BannerSubStyle::HeavySealStamp => {
                let high = [target_pos[0], 2.38, target_pos[2]];
                let low = [target_pos[0], 0.64, target_pos[2]];
                let (pos, scale_xyz) = if u < 0.34 {
                    let e = 1.0 - (1.0 - (u / 0.34).clamp(0.0, 1.0)).powi(3);
                    (lerp3(start_pos, high, e), [1.12, 1.12, 1.12])
                } else if u < 0.52 {
                    let t = ((u - 0.34) / 0.18).clamp(0.0, 1.0);
                    (lerp3(high, low, t.powf(2.4)), [0.90, 1.24, 0.90])
                } else {
                    let t = ((u - 0.52) / 0.48).clamp(0.0, 1.0);
                    let sq = (1.0 - t).powi(2);
                    ([low[0], low[1] + 0.24 * t, low[2]], [1.0 + 0.26 * sq, 1.0 - 0.24 * sq, 1.0 + 0.26 * sq])
                };
                ArtifactPoseSample { pos, yaw_deg: target_yaw_deg, pitch_deg: 0.0, roll_deg: 0.0, scale_xyz, scale_uniform }
            }
            BannerSubStyle::FlagCurtain => {
                let pos = lerp3(start_pos, [hover_pos[0], hover_pos[1] + 0.26, hover_pos[2]], rise);
                ArtifactPoseSample {
                    pos, yaw_deg: target_yaw_deg,
                    pitch_deg: 6.0 + (u * TAU * 2.0).cos() * 5.0,
                    roll_deg: (u * TAU * 3.5).sin() * 11.0,
                    scale_xyz: [1.0, 1.12, 1.0], scale_uniform,
                }
            }
            BannerSubStyle::WindFanSweep => {
                let mut pos = lerp3(start_pos, [hover_pos[0], hover_pos[1] + 0.10, hover_pos[2]], rise);
                let sweep_u = ((u - 0.22) / 0.52).clamp(0.0, 1.0);
                let s = sweep_u * sweep_u * (3.0 - 2.0 * sweep_u);
                pos[1] += 0.10 * (sweep_u * PI).sin();
                ArtifactPoseSample {
                    pos, yaw_deg: target_yaw_deg + (-52.0 + 104.0 * s),
                    pitch_deg: 14.0, roll_deg: 28.0 * (sweep_u * PI).sin(),
                    scale_xyz: [1.08, 1.0, 1.08], scale_uniform,
                }
            }
            BannerSubStyle::LotusRadiance => {
                let mut pos = lerp3(start_pos, [hover_pos[0], hover_pos[1] + 0.16, hover_pos[2]], rise);
                pos[1] += (u * TAU * 1.5).sin() * 0.09;
                let bloom = (u * PI).sin().max(0.0);
                ArtifactPoseSample {
                    pos, yaw_deg: target_yaw_deg + u * 90.0, pitch_deg: 6.0 * (u * TAU).sin(), roll_deg: 0.0,
                    scale_xyz: [0.92 + 0.24 * bloom, 0.96 + 0.14 * bloom, 0.92 + 0.24 * bloom],
                    scale_uniform,
                }
            }
        },
    }
}
