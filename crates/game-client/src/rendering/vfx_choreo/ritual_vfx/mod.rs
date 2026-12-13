//! Dedicated 4-Stage Ritual Choreography for all 15 Non-Attack / Control / Support / Stance Class Skills:
//! - Phase 2 bespoke conduction & travel (`mod.rs`)
//! - Phase 3 bespoke ritual climax & stances (`impact.rs`)

mod impact;

use super::choreographer::SkillVfxChoreographer;
use super::types::{VfxPhaseKind, VfxStageInstance};

/// Canonical list of all 15 non-attack / control / support / stance class skills with bespoke ritual VFX.
pub const ALL_NON_ATTACK_RITUAL_SKILLS: [&str; 15] = [
    "lingxu_fengshen_seal",
    "lingxu_suomai_seal",
    "lingxu_mishen_chaos",
    "lingxu_shigu_mark",
    "lingxu_chengxin_cleanse",
    "jishi_spring_rain",
    "jishi_revive_dew",
    "jishi_shield_heal",
    "jishi_lotus_cleanse",
    "jishi_panshi_buff",
    "jishi_qiming_buff",
    "jishi_phys_ward",
    "tianjian_cangfeng_strike",
    "tianjian_counter_guard",
    "xuanlei_spirit_focus",
];

#[allow(clippy::too_many_arguments)]
pub(super) fn ritual_stage(
    phase: VfxPhaseKind,
    asset_id: &str,
    start_pos: [f32; 3],
    end_pos: [f32; 3],
    arc_height: f32,
    yaw_deg: f32,
    pitch_deg: f32,
    roll_deg: f32,
    scale_start: f32,
    scale_end: f32,
    primary_color: [f32; 3],
    secondary_color: [f32; 3],
    intensity: f32,
    delay_sec: f32,
    duration_sec: f32,
) -> VfxStageInstance {
    VfxStageInstance {
        phase,
        asset_id: asset_id.to_string(),
        start_pos,
        end_pos,
        arc_height,
        yaw_deg,
        pitch_deg,
        roll_deg,
        scale_start,
        scale_end,
        primary_color,
        secondary_color,
        intensity,
        vfx_param: 0.0,
        delay_sec,
        elapsed_sec: 0.0,
        duration_sec,
        is_synthetic: true,
    }
}

fn yaw_between(a: [f32; 3], b: [f32; 3]) -> f32 {
    (b[0] - a[0]).atan2(b[2] - a[2]).to_degrees()
}

impl SkillVfxChoreographer {
    /// Phase 2 bespoke conduction/travel choreography for non-attack ritual skills.
    /// Returns `true` if bespoke travel stages were spawned (preventing generic fallback duplication).
    pub fn spawn_ritual_travel(
        &mut self,
        skill_id: &str,
        caster_pos: [f32; 3],
        target_positions: &[[f32; 3]],
        target_staggers: &[f32],
        travel_dur_sec: f32,
    ) -> bool {
        if target_positions.is_empty() {
            return false;
        }
        let dur = travel_dur_sec.clamp(0.18, 0.65);

        match skill_id {
            // 封神玄篆: 3 head-to-tail vermilion-gold flying talisman ribbons curving to target!
            "lingxu_fengshen_seal" => {
                for (ti, &tgt) in target_positions.iter().enumerate() {
                    let base_d = target_staggers.get(ti).copied().unwrap_or(0.0).max(0.0);
                    let yaw = yaw_between(caster_pos, tgt);
                    for k in 0..3 {
                        let kf = k as f32;
                        let lateral = (kf - 1.0) * 0.24;
                        self.push_stage(ritual_stage(
                            VfxPhaseKind::Travel, "__vfx_fx__:orb:seal",
                            [caster_pos[0] + lateral, 0.88 + kf * 0.08, caster_pos[2]],
                            [tgt[0], 0.72, tgt[2]], 0.62 + kf * 0.14,
                            yaw + (kf - 1.0) * 14.0, 0.0, (kf - 1.0) * 26.0, 0.74, 1.10,
                            [0.98, 0.34, 0.24], [1.0, 0.86, 0.36], 1.42,
                            base_d + kf * 0.045, (dur * 0.88).max(0.16),
                        ));
                    }
                }
                true
            }
            // 锁脉天符: ground-skimming frost wave sweeping along floor from caster to target feet!
            "lingxu_suomai_seal" => {
                for (ti, &tgt) in target_positions.iter().enumerate() {
                    let delay = target_staggers.get(ti).copied().unwrap_or(0.0).max(0.0);
                    let yaw = yaw_between(caster_pos, tgt);
                    self.push_stage(ritual_stage(
                        VfxPhaseKind::Travel, "__vfx_fx__:slash:wave",
                        [caster_pos[0], 0.06, caster_pos[2]], [tgt[0], 0.06, tgt[2]],
                        0.0, yaw, 0.0, 0.0, 0.68, 1.42,
                        [0.36, 0.88, 1.0], [0.90, 0.98, 1.0], 1.40, delay, dur,
                    ));
                }
                true
            }
            // 迷神幻阵: twin purple-gold spiraling illusion orbs weaving toward target head!
            "lingxu_mishen_chaos" => {
                for (ti, &tgt) in target_positions.iter().enumerate() {
                    let delay = target_staggers.get(ti).copied().unwrap_or(0.0).max(0.0);
                    let yaw = yaw_between(caster_pos, tgt);
                    for s in [-1.0f32, 1.0] {
                        self.push_stage(ritual_stage(
                            VfxPhaseKind::Travel, "__vfx_fx__:orb:seal",
                            [caster_pos[0] + s * 0.26, 0.96, caster_pos[2]], [tgt[0], 1.24, tgt[2]],
                            0.52 + s * 0.16, yaw + s * 22.0, 0.0, s * 34.0, 0.72, 1.06,
                            [0.78, 0.30, 0.98], [1.0, 0.56, 0.88], 1.36,
                            delay + if s > 0.0 { 0.04 } else { 0.0 }, dur,
                        ));
                    }
                }
                true
            }
            // 蚀骨玄印: steep sky-diving dark-gold armor-shredding talisman lance!
            "lingxu_shigu_mark" => {
                for (ti, &tgt) in target_positions.iter().enumerate() {
                    let delay = target_staggers.get(ti).copied().unwrap_or(0.0).max(0.0);
                    let yaw = yaw_between(caster_pos, tgt);
                    self.push_stage(ritual_stage(
                        VfxPhaseKind::Travel, "__vfx_fx__:beam:blade_drop",
                        [tgt[0], 1.85, tgt[2]], [tgt[0], 0.12, tgt[2]],
                        0.0, yaw, 12.0, 0.0, 0.92, 1.26,
                        [0.64, 0.24, 0.90], [0.98, 0.72, 0.28], 1.44, delay, dur,
                    ));
                }
                true
            }
            // 春风化雨: 85ms staggered emerald wind ribbon chaining caster -> ally 1 -> ally 2 -> ...
            "jishi_spring_rain" => {
                for (ti, &tgt) in target_positions.iter().enumerate() {
                    let delay = target_staggers.get(ti).copied().unwrap_or((ti as f32) * 0.085);
                    let origin = if ti == 0 { caster_pos } else { target_positions[ti - 1] };
                    let yaw = yaw_between(origin, tgt);
                    self.push_stage(ritual_stage(
                        VfxPhaseKind::Travel, "__vfx_fx__:orb:jade",
                        [origin[0], 0.84, origin[2]], [tgt[0], 1.28, tgt[2]],
                        0.58, yaw, 0.0, 0.0, 0.82, 1.18,
                        [0.20, 0.96, 0.64], [0.94, 0.98, 0.62], 1.38, delay, dur,
                    ));
                }
                true
            }
            // 磐石护道印 / 玄灵启明阵 / 圣手护心 / 磐岳御兵盾 / 青莲净世 / 澄心道诀:
            // Expanding caster mother-array ground ripple + luminous conduction arc to EVERY ally!
            "jishi_panshi_buff"
            | "jishi_qiming_buff"
            | "jishi_shield_heal"
            | "jishi_phys_ward"
            | "jishi_lotus_cleanse"
            | "lingxu_chengxin_cleanse" => {
                let (pri, sec, circle_kind) = match skill_id {
                    "jishi_panshi_buff" => ([0.96, 0.78, 0.26], [0.46, 0.94, 0.64], "bagua"),
                    "jishi_qiming_buff" => ([0.30, 0.88, 1.0], [0.50, 0.98, 0.78], "bagua"),
                    "jishi_phys_ward" => ([1.0, 0.84, 0.28], [0.98, 0.98, 0.88], "bagua"),
                    "lingxu_chengxin_cleanse" => ([0.44, 0.96, 0.92], [0.98, 0.98, 1.0], "bagua"),
                    _ => ([0.26, 0.96, 0.76], [0.98, 0.96, 0.70], "lotus"),
                };
                self.push_stage(ritual_stage(
                    VfxPhaseKind::Travel, &format!("__vfx_fx__:circle:{circle_kind}"),
                    [caster_pos[0], 0.028, caster_pos[2]], [caster_pos[0], 0.028, caster_pos[2]],
                    0.0, 0.0, 0.0, 0.0, 1.05, 2.25, pri, sec, 1.24, 0.0, dur,
                ));
                for (ti, &tgt) in target_positions.iter().enumerate() {
                    let delay = target_staggers.get(ti).copied().unwrap_or((ti as f32) * 0.055);
                    let yaw = yaw_between(caster_pos, tgt);
                    self.push_stage(ritual_stage(
                        VfxPhaseKind::Travel, "__vfx_fx__:slash:wave",
                        [caster_pos[0], 0.08, caster_pos[2]], [tgt[0], 0.08, tgt[2]],
                        0.0, yaw, 0.0, 0.0, 0.66, 1.28, pri, sec, 1.30, delay, dur,
                    ));
                    self.push_stage(ritual_stage(
                        VfxPhaseKind::Travel, "__vfx_fx__:orb:jade",
                        [caster_pos[0], 0.82, caster_pos[2]], [tgt[0], 0.66, tgt[2]],
                        0.48, yaw, 0.0, 0.0, 0.68, 1.04, pri, sec, 1.26, delay, dur,
                    ));
                }
                true
            }
            _ => false,
        }
    }
}
