//! Phase 3 bespoke ritual climax & self-stance geometry for all 15 non-attack class skills.

use std::f32::consts::TAU;

use super::ritual_stage;
use super::super::choreographer::SkillVfxChoreographer;
use super::super::types::VfxPhaseKind;

impl SkillVfxChoreographer {
    /// Phase 3 bespoke ritual climax locked to `delay_sec = 0.0` (exact `ImpactBeatTriggered` frame).
    pub fn spawn_ritual_impact(
        &mut self,
        skill_id: &str,
        target_pos: [f32; 3],
        _target_index: usize,
    ) -> bool {
        match skill_id {
            // 封神玄篆: 4 rising dark-gold ink chains crisscrossing inward + snapping bagua lock!
            "lingxu_fengshen_seal" => {
                for q in 0..4 {
                    let ang = (q as f32) * (TAU * 0.25) + 0.785;
                    let sx = target_pos[0] + ang.cos() * 0.62;
                    let sz = target_pos[2] + ang.sin() * 0.62;
                    self.push_stage(ritual_stage(
                        VfxPhaseKind::Impact, "__vfx_fx__:beam:chain",
                        [sx, 0.05, sz], [target_pos[0], 0.74, target_pos[2]],
                        0.0, ang.to_degrees(), 28.0, 0.0, 0.68, 0.92,
                        [0.42, 0.22, 0.86], [1.0, 0.84, 0.34], 1.45, 0.0, 0.62,
                    ));
                }
                self.push_stage(ritual_stage(
                    VfxPhaseKind::Impact, "__vfx_fx__:circle:bagua",
                    [target_pos[0], 0.032, target_pos[2]], [target_pos[0], 0.032, target_pos[2]],
                    0.0, 0.0, 0.0, 0.0, 1.48, 0.96, [0.76, 0.36, 1.0], [1.0, 0.86, 0.36], 1.50, 0.0, 0.64,
                ));
                true
            }
            // 锁脉天符: rising hexagonal frost crystal pillar encasing target from ground up!
            "lingxu_suomai_seal" => {
                self.push_stage(ritual_stage(
                    VfxPhaseKind::Impact, "__vfx_fx__:beam:pillar",
                    [target_pos[0], -0.20, target_pos[2]], [target_pos[0], 0.42, target_pos[2]],
                    0.0, 30.0, 0.0, 0.0, 0.72, 1.18, [0.36, 0.88, 1.0], [0.88, 0.98, 1.0], 1.48, 0.0, 0.68,
                ));
                self.push_stage(ritual_stage(
                    VfxPhaseKind::Impact, "__vfx_fx__:circle:crack_frost",
                    [target_pos[0], 0.028, target_pos[2]], [target_pos[0], 0.028, target_pos[2]],
                    0.0, 0.0, 0.0, 0.0, 0.65, 1.32, [0.42, 0.90, 1.0], [0.92, 0.99, 1.0], 1.32, 0.0, 0.70,
                ));
                true
            }
            // 迷神幻阵: overhead purple-gold butterfly petals & spinning dizzy halo ring!
            "lingxu_mishen_chaos" => {
                self.push_stage(ritual_stage(
                    VfxPhaseKind::Impact, "__vfx_fx__:barrier:ring",
                    [target_pos[0], 1.42, target_pos[2]], [target_pos[0], 1.48, target_pos[2]],
                    0.0, 0.0, 14.0, 0.0, 0.42, 1.18, [0.80, 0.32, 1.0], [1.0, 0.56, 0.88], 1.44, 0.0, 0.66,
                ));
                self.push_stage(ritual_stage(
                    VfxPhaseKind::Impact, "__vfx_fx__:burst:petals",
                    [target_pos[0], 1.35, target_pos[2]], [target_pos[0], 1.35, target_pos[2]],
                    0.0, 0.0, 0.0, 0.0, 0.88, 1.28, [0.84, 0.36, 1.0], [1.0, 0.72, 0.90], 1.36, 0.0, 0.58,
                ));
                true
            }
            // 蚀骨玄印: armor-shredding dark-gold shock crack + shards!
            "lingxu_shigu_mark" => {
                self.push_stage(ritual_stage(
                    VfxPhaseKind::Impact, "__vfx_fx__:circle:crack_phys",
                    [target_pos[0], 0.030, target_pos[2]], [target_pos[0], 0.030, target_pos[2]],
                    0.0, 22.0, 0.0, 0.0, 0.70, 1.24, [0.64, 0.24, 0.92], [0.98, 0.42, 0.44], 1.38, 0.0, 0.62,
                ));
                true
            }
            // 澄心道诀: counter-rotating Yin-Yang Taiji discs expanding outward to sweep away debuff haze!
            "lingxu_chengxin_cleanse" => {
                for (sign, sc_end, col) in [(1.0f32, 1.42, [0.46, 0.96, 0.92]), (-1.0, 1.16, [0.96, 0.98, 1.0])] {
                    let y0 = 0.034 + if sign < 0.0 { 0.26 } else { 0.0 };
                    let y1 = 0.034 + if sign < 0.0 { 0.48 } else { 0.0 };
                    self.push_stage(ritual_stage(
                        VfxPhaseKind::Impact, "__vfx_fx__:circle:bagua",
                        [target_pos[0], y0, target_pos[2]], [target_pos[0], y1, target_pos[2]],
                        0.0, sign * 90.0, 0.0, 0.0, 0.54, sc_end, col, [1.0, 0.96, 0.82], 1.36, 0.0, 0.62,
                    ));
                }
                true
            }
            // 春风化雨: overhead dew rain column descending gently onto each ally + foot lotus!
            "jishi_spring_rain" => {
                self.push_stage(ritual_stage(
                    VfxPhaseKind::Impact, "__vfx_fx__:beam:holy",
                    [target_pos[0], 1.45, target_pos[2]], [target_pos[0], 0.30, target_pos[2]],
                    0.0, 0.0, 0.0, 0.0, 0.85, 1.08, [0.22, 0.96, 0.66], [0.96, 0.98, 0.66], 1.34, 0.0, 0.56,
                ));
                self.push_stage(ritual_stage(
                    VfxPhaseKind::Impact, "__vfx_fx__:circle:lotus",
                    [target_pos[0], 0.028, target_pos[2]], [target_pos[0], 0.028, target_pos[2]],
                    0.0, 0.0, 0.0, 0.0, 0.64, 1.24, [0.20, 0.94, 0.62], [0.98, 0.96, 0.64], 1.30, 0.0, 0.62,
                ));
                true
            }
            // 玄元甘露: dual-layer blooming golden-emerald lotus + volumetric revive spirit pillar!
            "jishi_revive_dew" => {
                for (sc0, sc1, y) in [(0.48f32, 1.44, 0.028), (0.34, 1.06, 0.044)] {
                    self.push_stage(ritual_stage(
                        VfxPhaseKind::Impact, "__vfx_fx__:circle:lotus",
                        [target_pos[0], y, target_pos[2]], [target_pos[0], y, target_pos[2]],
                        0.0, 0.0, 0.0, 0.0, sc0, sc1, [1.0, 0.86, 0.30], [0.42, 0.98, 0.74], 1.46, 0.0, 0.84,
                    ));
                }
                self.spawn_volumetric_pillar(target_pos, "revive", [1.0, 0.86, 0.30], [0.44, 0.98, 0.74], 0.84, 1.24);
                true
            }
            // 圣手护心 / 磐岳御兵盾: bottom-up rising hexagonal golden/jade Fresnel dome!
            "jishi_shield_heal" | "jishi_phys_ward" => {
                let (pri, sec) = if skill_id == "jishi_phys_ward" {
                    ([1.0, 0.84, 0.28], [0.98, 0.98, 0.86])
                } else {
                    ([0.24, 0.96, 0.74], [1.0, 0.90, 0.46])
                };
                self.push_stage(ritual_stage(
                    VfxPhaseKind::Impact, "__vfx_fx__:barrier:dome",
                    [target_pos[0], 0.12, target_pos[2]], [target_pos[0], 0.58, target_pos[2]],
                    0.0, 0.0, 0.0, 0.0, 0.52, 1.18, pri, sec, 1.42, 0.0, 0.68,
                ));
                true
            }
            // 青莲净世: expanding inner & outer jade lotus purification ripple!
            "jishi_lotus_cleanse" => {
                for (sc0, sc1, d) in [(0.42f32, 1.46, 0.0), (0.62, 1.68, 0.06)] {
                    self.push_stage(ritual_stage(
                        VfxPhaseKind::Impact, "__vfx_fx__:circle:lotus",
                        [target_pos[0], 0.032, target_pos[2]], [target_pos[0], 0.032, target_pos[2]],
                        0.0, 0.0, 0.0, 0.0, sc0, sc1, [0.32, 0.96, 0.88], [0.96, 1.0, 0.96], 1.38, d, 0.58,
                    ));
                }
                true
            }
            // 藏锋蓄势: inward-contracting golden sword cyclone drawing Qi into the sheath!
            "tianjian_cangfeng_strike" => {
                self.push_stage(ritual_stage(
                    VfxPhaseKind::Impact, "__vfx_fx__:circle:sword",
                    [target_pos[0], 0.035, target_pos[2]], [target_pos[0], 0.035, target_pos[2]],
                    0.0, 0.0, 0.0, 0.0, 1.56, 0.62, [1.0, 0.86, 0.30], [0.44, 0.94, 1.0], 1.48, 0.0, 0.62,
                ));
                self.push_stage(ritual_stage(
                    VfxPhaseKind::Impact, "__vfx_fx__:barrier:ring",
                    [target_pos[0], 0.62, target_pos[2]], [target_pos[0], 0.56, target_pos[2]],
                    0.0, 0.0, 0.0, 0.0, 1.38, 0.58, [1.0, 0.88, 0.36], [0.52, 0.96, 1.0], 1.44, 0.0, 0.58,
                ));
                true
            }
            // 剑心护体: 3 orbiting cyan-gold spirit swords circling the guardian!
            "tianjian_counter_guard" => {
                for k in 0..3 {
                    let a0 = (k as f32) * (TAU / 3.0);
                    let a1 = a0 + 2.094;
                    let r = 0.76;
                    self.push_stage(ritual_stage(
                        VfxPhaseKind::Impact, "__vfx_fx__:orb:blade",
                        [target_pos[0] + a0.cos() * r, 0.74, target_pos[2] + a0.sin() * r],
                        [target_pos[0] + a1.cos() * r, 0.78, target_pos[2] + a1.sin() * r],
                        0.12, a0.to_degrees() + 90.0, 0.0, 18.0, 0.94, 1.08,
                        [0.34, 0.90, 1.0], [1.0, 0.90, 0.48], 1.44, (k as f32) * 0.04, 0.68,
                    ));
                }
                true
            }
            // 聚灵归元: dual thunder-fire counter-rotating halos converging overhead!
            "xuanlei_spirit_focus" => {
                self.push_stage(ritual_stage(
                    VfxPhaseKind::Impact, "__vfx_fx__:barrier:ring",
                    [target_pos[0], 1.56, target_pos[2]], [target_pos[0], 1.36, target_pos[2]],
                    0.0, 0.0, 12.0, 0.0, 1.32, 0.82, [0.62, 0.44, 1.0], [0.66, 0.94, 1.0], 1.46, 0.0, 0.66,
                ));
                self.push_stage(ritual_stage(
                    VfxPhaseKind::Impact, "__vfx_fx__:barrier:ring",
                    [target_pos[0], 1.24, target_pos[2]], [target_pos[0], 1.42, target_pos[2]],
                    0.0, 90.0, -12.0, 0.0, 1.24, 0.74, [1.0, 0.44, 0.16], [1.0, 0.86, 0.34], 1.44, 0.04, 0.64,
                ));
                true
            }
            _ => false,
        }
    }
}
