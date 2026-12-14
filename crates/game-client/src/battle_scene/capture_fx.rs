//! Turn-based Pet Capture choreography, VFX (`vfx_capture_rope`, `vfx_capture_orb_success`,
//! `vfx_capture_orb_fail`), SFX (`sfx_capture_throw`, `sfx_capture_success`, `sfx_capture_fail`)
//! and hourly Bing+ victory-escrow tracking inside [`BattleClientState`].

use game_data::Grade;
use shared_proto::UnitRef;

use crate::vfx_choreo::{ParticleEmitParams, ParticleEmitterShape, VfxPhaseKind, VfxStageInstance};

use super::{BattleClientState, FloatingTextKind, UnitAnimOverride};

/// Record of a wild summon captured during battle that is held in escrow until victory
/// (hourly Bing+ guardian encounters enforce anti-cheese victory escrow).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EscrowedCaptureNotice {
    pub pet_name: String,
    pub grade: Option<Grade>,
}

/// Format an optional Tiangan grade + pet name as `「乙品·九尾灵狐」` or `「灵兽名」`.
pub fn format_captured_pet_label(pet_name: &str, grade: Option<Grade>) -> String {
    match grade {
        Some(g) => format!("「{}品·{pet_name}」", g.zh_title()),
        None => format!("「{pet_name}」"),
    }
}

/// Pure helper returning human-readable capture tool name for playback banners & logs.
pub fn capture_tool_display_name(tool_item_def_id: Option<&str>) -> &'static str {
    match tool_item_def_id {
        Some("item_pet_capture_jade_net") => "玄玉捕灵网",
        Some("item_pet_capture_rope") => "缚灵索",
        _ => "徒手驭灵",
    }
}

impl BattleClientState {
    /// Dispatch `BattleEvent::CaptureAttempted` with full cast pose, flying rope VFX,
    /// success/fail spirit-orb burst, SFX scheduling, battlefield exit & escrow banner tracking.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn handle_capture_attempted(
        &mut self,
        actor: UnitRef,
        target: UnitRef,
        tool_item_def_id: Option<&str>,
        rate_bps: u16,
        success: bool,
        escrowed_until_victory: bool,
        pet_name: &str,
        grade: Option<Grade>,
    ) {
        self.total_capture_attempts += 1;
        let actor_name = self.unit_display_name(actor);
        let tool_name = capture_tool_display_name(tool_item_def_id);
        let pct = f32::from(rate_bps) / 100.0;

        // 1. Actor cast/throw animation + throw SFX
        let mut throw_ov = UnitAnimOverride::new("use_item", [0.0; 3], 0.72, false);
        throw_ov.update_curve();
        self.unit_overrides.insert(actor, throw_ov);
        self.push_sfx("sfx_capture_throw");

        // 2. Flying spirit-rope/net travel from actor to wild summon target
        let (src, _) = self.unit_world_pos(actor);
        let (dst, _) = self.unit_world_pos(target);
        let start_pos = [src[0], 1.15, src[2]];
        let end_pos = [dst[0], 0.95, dst[2]];
        let dx = end_pos[0] - start_pos[0];
        let dz = end_pos[2] - start_pos[2];
        let yaw_deg = dx.atan2(dz).to_degrees();
        let (pri, sec) = if tool_item_def_id == Some("item_pet_capture_jade_net") {
            ([0.24, 0.92, 0.78], [1.0, 0.88, 0.36])
        } else {
            ([1.0, 0.82, 0.34], [0.46, 0.86, 1.0])
        };
        self.choreographer.spawn_custom_stage(VfxStageInstance {
            phase: VfxPhaseKind::Travel,
            asset_id: "vfx_capture_rope".to_string(),
            start_pos,
            end_pos,
            arc_height: 1.05,
            yaw_deg,
            pitch_deg: 0.0,
            roll_deg: 0.0,
            scale_start: 0.65,
            scale_end: 1.18,
            primary_color: pri,
            secondary_color: sec,
            intensity: 1.45,
            vfx_param: 0.55,
            delay_sec: 0.0,
            elapsed_sec: 0.0,
            duration_sec: 0.34,
            is_synthetic: false,
        });
        self.spawn_vfx("vfx_capture_rope", end_pos, 0.52, 1.12);

        // 3. Resolution: success golden orb + exit + escrow banner, OR fail break-free particles
        if success {
            self.total_captures_succeeded += 1;
            self.spawn_vfx("vfx_capture_orb_success", [dst[0], 0.88, dst[2]], 0.86, 1.28);
            self.sfx_scheduler.schedule("sfx_capture_success", 0.24);
            self.particle_pool.emit(ParticleEmitParams {
                origin: [dst[0], 0.24, dst[2]],
                shape: ParticleEmitterShape::HelixRise {
                    radius: 0.56,
                    angular_vel: 7.4,
                    rise_speed: 3.1,
                },
                count: 28,
                density: 1.0,
                color_start: [1.0, 0.88, 0.36],
                color_end: [0.34, 0.96, 0.82],
                size: 0.09,
                lifetime_sec: 0.68,
                gravity: 0.0,
                bounce_restitution: 0.0,
                velocity_stretch: 0.10,
            });

            // Wild summon is captured and exits the active battlefield immediately
            self.mutate_live_unit(target, |u| {
                u.alive = false;
                u.hp = 0;
            });

            let labeled = format_captured_pet_label(pet_name, grade);
            if escrowed_until_victory {
                self.escrowed_captures.push(EscrowedCaptureNotice {
                    pet_name: pet_name.to_string(),
                    grade,
                });
                self.active_playback_banner = format!(
                    "已暂锁{labeled}，击败全部护灵 NPC 即可正式收归囊中！"
                );
                self.push_floating_text(
                    [dst[0], 1.95, dst[2]],
                    format!("暂锁成功 {labeled}"),
                    FloatingTextKind::Revive,
                    0,
                    0,
                    "gold",
                    1.15,
                );
                self.combat_log.push(format!(
                    "【{actor_name}】以【{tool_name}】暂锁明雷{labeled}（捕获率 {pct:.1}%，需击败护灵生效）"
                ));
            } else {
                self.active_playback_banner = format!(
                    "【{actor_name}】以【{tool_name}】成功收服{labeled}（捕获率 {pct:.1}%）！"
                );
                self.push_floating_text(
                    [dst[0], 1.95, dst[2]],
                    format!("收服成功！{labeled}"),
                    FloatingTextKind::Revive,
                    0,
                    0,
                    "gold",
                    1.12,
                );
                self.combat_log.push(format!(
                    "【{actor_name}】以【{tool_name}】成功收服{labeled}（捕获率 {pct:.1}%）"
                ));
            }
        } else {
            self.spawn_vfx("vfx_capture_orb_fail", [dst[0], 0.88, dst[2]], 0.64, 1.14);
            self.sfx_scheduler.schedule("sfx_capture_fail", 0.22);
            self.particle_pool.emit(ParticleEmitParams {
                origin: [dst[0], 0.42, dst[2]],
                shape: ParticleEmitterShape::RingBurst {
                    radius: 0.45,
                    speed_min: 1.8,
                    speed_max: 3.9,
                },
                count: 20,
                density: 1.0,
                color_start: [0.98, 0.44, 0.34],
                color_end: [0.96, 0.76, 0.36],
                size: 0.08,
                lifetime_sec: 0.48,
                gravity: -2.2,
                bounce_restitution: 0.2,
                velocity_stretch: 0.08,
            });
            self.active_playback_banner = format!(
                "【{pet_name}】挣脱了【{actor_name}】的【{tool_name}】（捕获率 {pct:.1}%）！"
            );
            self.push_floating_text(
                [dst[0], 1.85, dst[2]],
                format!("挣脱了 ({pct:.1}%)"),
                FloatingTextKind::Status,
                0,
                0,
                "ember",
                1.0,
            );
            self.combat_log.push(format!(
                "【{actor_name}】以【{tool_name}】捕捉【{pet_name}】未果，灵兽挣脱（捕获率 {pct:.1}%）"
            ));
        }
    }
}
