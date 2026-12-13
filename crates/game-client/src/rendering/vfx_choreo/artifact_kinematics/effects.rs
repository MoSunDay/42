//! Archetype-specific companion 3D VFX draw builders for all 24 tactical artifacts.

use std::f32::consts::PI;

use game_data::Grade;

use crate::render_core::SceneDrawRequest;

use super::{
    banner_sub_style, classify_artifact_archetype, ArtifactMotionArchetype, ArtifactPoseSample,
    BannerSubStyle,
};

fn grade_tint(grade: Grade) -> [f32; 4] {
    match grade {
        Grade::Jia => [1.0, 0.82, 0.24, 0.92],
        Grade::Yi => [0.76, 0.44, 1.0, 0.88],
        Grade::Bing => [0.36, 0.82, 1.0, 0.86],
        Grade::Ding => [0.40, 0.94, 0.76, 0.82],
        Grade::Wu => [0.70, 0.74, 0.80, 0.76],
    }
}

#[allow(clippy::too_many_arguments)]
fn make_fx_draw(
    asset_id: &str,
    pos: [f32; 3],
    yaw_deg: f32,
    pitch_deg: f32,
    roll_deg: f32,
    scale: f32,
    progress: f32,
    intensity: f32,
    pri: [f32; 4],
    sec: [f32; 4],
) -> SceneDrawRequest {
    let mut req = SceneDrawRequest::new(asset_id, pos);
    req.yaw_deg = yaw_deg;
    req.pitch_deg = pitch_deg;
    req.roll_deg = roll_deg;
    req.scale = scale.max(0.08);
    req.anim_name = None;
    req.cast_shadow = false;
    req.vfx_progress = progress.clamp(0.002, 1.0);
    req.vfx_intensity = intensity;
    req.dye_tint = pri;
    req.vfx_secondary_color = sec;
    req
}

/// Append archetype-specific companion 3D effects (sonic rings, mirror light fan, elixir waterfall,
/// dual phantom drumsticks, weapon dive burst, or seal stamp shockwave).
#[allow(clippy::too_many_arguments)]
pub fn append_archetype_effect_draws(
    artifact_id: &str,
    pose: &ArtifactPoseSample,
    target_pos: [f32; 3],
    target_yaw_deg: f32,
    grade: Grade,
    u_raw: f32,
    out: &mut Vec<SceneDrawRequest>,
) {
    let u = u_raw.clamp(0.0, 1.0);
    let gcol = grade_tint(grade);
    let white_gold = [1.0, 0.96, 0.82, 1.0];

    match classify_artifact_archetype(artifact_id) {
        ArtifactMotionArchetype::Bell => {
            let sonic_col = if artifact_id == "art_suohun_bell" {
                [0.72, 0.36, 1.0, 0.90]
            } else {
                [1.0, 0.82, 0.26, 0.92]
            };
            for start_u in [0.28f32, 0.45, 0.62] {
                if u >= start_u && u <= start_u + 0.30 {
                    let ru = ((u - start_u) / 0.30).clamp(0.0, 1.0);
                    let ring_y = (pose.pos[1] - 0.16) * (1.0 - ru) + 0.08 * ru;
                    out.push(make_fx_draw(
                        "__vfx_fx__:barrier:ring",
                        [pose.pos[0], ring_y, pose.pos[2]],
                        ru * 120.0, 0.0, 0.0,
                        0.68 + 1.55 * ru, ru, 1.45 * (1.0 - ru * 0.4), sonic_col, white_gold,
                    ));
                }
            }
        }
        ArtifactMotionArchetype::Mirror => {
            if (0.24..=0.86).contains(&u) {
                let mu = ((u - 0.24) / 0.62).clamp(0.0, 1.0);
                out.push(make_fx_draw(
                    "__vfx_fx__:barrier:prism",
                    pose.pos, target_yaw_deg, 12.0, 0.0,
                    0.95 + 0.45 * (mu * PI).sin(), mu, 1.52,
                    [0.46, 0.92, 1.0, 0.88], [1.0, 0.90, 0.44, 1.0],
                ));
                for fan_deg in [-24.0f32, 0.0, 24.0] {
                    out.push(make_fx_draw(
                        "__vfx_fx__:slash:wave",
                        [pose.pos[0], pose.pos[1] - 0.28, pose.pos[2]],
                        target_yaw_deg + fan_deg, 18.0, fan_deg * 0.35,
                        0.95 + 0.85 * mu, mu, 1.32,
                        [1.0, 0.88, 0.42, 0.82], [0.46, 0.94, 1.0, 1.0],
                    ));
                }
            }
        }
        ArtifactMotionArchetype::Vessel => {
            if (0.24..=0.84).contains(&u) {
                let vu = ((u - 0.24) / 0.60).clamp(0.0, 1.0);
                let is_gourd = artifact_id == "art_guixu_gourd";
                let stream_col = if is_gourd { [1.0, 0.84, 0.30, 0.90] } else { [0.28, 0.96, 0.78, 0.88] };
                out.push(make_fx_draw(
                    "__vfx_fx__:beam:holy",
                    [pose.pos[0], pose.pos[1] * 0.52, pose.pos[2]],
                    target_yaw_deg, 16.0, 0.0,
                    0.82 + 0.42 * (vu * PI).sin(), vu, 1.48, stream_col, white_gold,
                ));
                out.push(make_fx_draw(
                    if is_gourd { "__vfx_fx__:burst:petals" } else { "__vfx_fx__:burst:heal" },
                    [pose.pos[0], 0.36, pose.pos[2]],
                    vu * 90.0, 0.0, 0.0,
                    1.05 + 0.35 * vu, vu, 1.35, stream_col, white_gold,
                ));
            }
        }
        ArtifactMotionArchetype::Drum => {
            let drum_col = if artifact_id == "art_jinglei_drum" {
                [0.64, 0.48, 1.0, 0.92]
            } else {
                [1.0, 0.76, 0.26, 0.92]
            };
            for (idx, beat_u) in [0.32f32, 0.54].into_iter().enumerate() {
                if u >= beat_u && u <= beat_u + 0.26 {
                    let bu = ((u - beat_u) / 0.26).clamp(0.0, 1.0);
                    let side = if idx == 0 { -1.0f32 } else { 1.0 };
                    out.push(make_fx_draw(
                        "__vfx_fx__:slash:sword",
                        [pose.pos[0] + side * 0.26, pose.pos[1] + 0.14, pose.pos[2]],
                        target_yaw_deg + side * 28.0, 22.0, side * 38.0,
                        0.92, bu, 1.55, [1.0, 0.88, 0.36, 0.94], white_gold,
                    ));
                    out.push(make_fx_draw(
                        "__vfx_fx__:barrier:ring",
                        pose.pos, target_yaw_deg, 0.0, 0.0,
                        0.72 + 1.48 * bu, bu, 1.42 * (1.0 - bu * 0.35), drum_col, white_gold,
                    ));
                }
            }
        }
        ArtifactMotionArchetype::OffensiveWeapon => {
            let wep_col = if artifact_id == "art_lihuo_lamp" {
                [1.0, 0.42, 0.16, 0.92]
            } else {
                [1.0, 0.80, 0.28, 0.92]
            };
            if (0.26..=0.60).contains(&u) {
                let du = ((u - 0.26) / 0.34).clamp(0.0, 1.0);
                out.push(make_fx_draw(
                    "__vfx_fx__:slash:thrust",
                    pose.pos, target_yaw_deg, pose.pitch_deg, 0.0,
                    1.18, du, 1.52, wep_col, white_gold,
                ));
            }
            if u >= 0.52 {
                let eu = ((u - 0.52) / 0.44).clamp(0.0, 1.0);
                out.push(make_fx_draw(
                    "__vfx_fx__:burst:shards",
                    [target_pos[0], 0.58, target_pos[2]],
                    target_yaw_deg, 0.0, 0.0,
                    1.28, eu, 1.48, wep_col, white_gold,
                ));
            }
        }
        ArtifactMotionArchetype::BannerSealFan => match banner_sub_style(artifact_id) {
            BannerSubStyle::HeavySealStamp => {
                if u >= 0.48 {
                    let su = ((u - 0.48) / 0.46).clamp(0.0, 1.0);
                    out.push(make_fx_draw(
                        "__vfx_fx__:barrier:ring",
                        [target_pos[0], 0.16, target_pos[2]],
                        su * 80.0, 0.0, 0.0,
                        0.75 + 1.40 * su, su, 1.42, gcol, white_gold,
                    ));
                }
            }
            BannerSubStyle::FlagCurtain => {
                let curtain_col = if artifact_id == "art_chixiao_banner" {
                    [1.0, 0.28, 0.32, 0.88]
                } else {
                    [0.34, 0.94, 0.88, 0.88]
                };
                out.push(make_fx_draw(
                    "__vfx_fx__:beam:holy",
                    [pose.pos[0], pose.pos[1] * 0.55, pose.pos[2]],
                    target_yaw_deg, 0.0, pose.roll_deg * 0.5,
                    0.96, u, 1.32, curtain_col, white_gold,
                ));
            }
            BannerSubStyle::WindFanSweep => {
                if (0.22..=0.78).contains(&u) {
                    let fu = ((u - 0.22) / 0.56).clamp(0.0, 1.0);
                    out.push(make_fx_draw(
                        "__vfx_fx__:slash:wave",
                        pose.pos, pose.yaw_deg, 10.0, pose.roll_deg * 0.6,
                        1.05 + 0.55 * fu, fu, 1.38, [0.32, 0.96, 0.88, 0.88], white_gold,
                    ));
                }
            }
            BannerSubStyle::LotusRadiance => {
                out.push(make_fx_draw(
                    "__vfx_fx__:circle:lotus",
                    [pose.pos[0], pose.pos[1] - 0.18, pose.pos[2]],
                    -u * 180.0, 0.0, 0.0,
                    1.15 + 0.35 * (u * PI).sin(), u, 1.36, gcol, white_gold,
                ));
            }
        },
    }
}
