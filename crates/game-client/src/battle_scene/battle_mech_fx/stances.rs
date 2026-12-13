//! Combat Stances & Mechanism Reactions:
//! True Defend Shield Shimmer, Protector Tether & Guard Sparks, Sidestep Dodge Afterimages,
//! 180° Turnaround Smoke-Puff Retreat, and Hovering Golden Lotus BlessedRevive Flourish.

use shared_proto::{BattleSide, UnitRef};

use crate::vfx_choreo::{ParticleEmitParams, ParticleEmitterShape, VfxPhaseKind};

use super::super::{AnimMotionCurve, BattleClientState, FloatingTextKind, UnitAnimOverride};
use super::mech_stage;

impl BattleClientState {
    /// True `Defend` shield raise: registers persistent `defending_units`, braces weapon & flashes micro-shield!
    pub(in super::super) fn play_unit_defended_fx(&mut self, unit: UnitRef) {
        self.defending_units.insert(unit);
        let uname = self.unit_display_name(unit);
        let (pos, _) = self.unit_world_pos(unit);
        self.unit_overrides.insert(
            unit,
            UnitAnimOverride::phased("guard", [0.0; 3], 0.56, AnimMotionCurve::InPlace),
        );
        self.unit_anim_sm.entry(unit).or_default().trigger_guard_brace(0.80, 0.30);
        self.choreographer.spawn_custom_stage(mech_stage(
            VfxPhaseKind::Impact, "__vfx_fx__:barrier:dome",
            [pos[0], 0.55, pos[2]], [pos[0], 0.55, pos[2]],
            0.0, 0.0, 0.0, 0.74, 1.06, [0.42, 0.88, 1.0], [1.0, 0.90, 0.44], 1.24, 0.52,
        ));
        self.active_playback_banner = format!("【{uname}】防御架盾！");
        self.push_sfx("sfx_guard_block");
        self.push_floating_text(
            [pos[0], 1.80, pos[2]], "防御架盾".into(), FloatingTextKind::Status, 0, 0, "frost", 0.94,
        );
    }

    /// True nimble physical `UnitDodged`: perpendicular sidestep + 2 cyan afterimage ghosts + wind burst!
    pub(in super::super) fn play_unit_dodged_fx(&mut self, actor: UnitRef, target: UnitRef) {
        let (apos, _) = self.unit_world_pos(actor);
        let (tpos, tyaw) = self.unit_world_pos(target);
        let dx = tpos[0] - apos[0];
        let dz = tpos[2] - apos[2];
        let dist = (dx * dx + dz * dz).sqrt().max(0.05);
        let (side_x, side_z) = (-dz / dist, dx / dist);
        let sidestep = [side_x * 0.34, 0.08, side_z * 0.34];

        let mut dodge_ov = UnitAnimOverride::new("dodge", sidestep, 0.46, true);
        dodge_ov.update_curve();
        self.unit_overrides.insert(target, dodge_ov);
        self.unit_squash.trigger_custom(self.camera_rig.preset, target, [0.88, 1.14, 0.98], -0.9);

        let (asset_id, scale) = self
            .unit_snapshot(target)
            .map(|u| {
                let a = if self.catalog.has_visual(&u.asset_id) {
                    u.asset_id.clone()
                } else {
                    "hero_jianxiake".to_string()
                };
                (a, if u.is_pet { 0.86 } else { 1.04 })
            })
            .unwrap_or_else(|| ("hero_jianxiake".to_string(), 1.04));
        let side_ch = if target.side == BattleSide::TeamA { 'A' } else { 'B' };
        let key = format!("{side_ch}{}_dodge", target.slot);
        for (i, frac) in [0.0f32, 0.55].into_iter().enumerate() {
            let gpos = [tpos[0] + sidestep[0] * frac, tpos[1] + 0.03 * frac, tpos[2] + sidestep[2] * frac];
            self.impact_fx.spawn_immediate_afterimage(
                &key, &asset_id, gpos, tyaw, scale, "dodge", 0.06 * (i as f32),
                [0.36, 0.92, 1.0], 0.26,
            );
        }
        self.particle_pool.emit(ParticleEmitParams {
            origin: [tpos[0], 0.42, tpos[2]],
            shape: ParticleEmitterShape::RingBurst { radius: 0.22, speed_min: 1.4, speed_max: 2.8 },
            count: 10, density: 1.0, color_start: [0.46, 0.94, 1.0], color_end: [0.95, 1.0, 1.0],
            size: 0.06, lifetime_sec: 0.32, gravity: 0.0, bounce_restitution: 0.0, velocity_stretch: 0.05,
        });
        self.push_sfx("sfx_dodge_whoosh");
        self.push_floating_text(
            [tpos[0], 1.72, tpos[2]], "闪避!".into(), FloatingTextKind::Status, 0, 0, "frost", 1.02,
        );
    }

    /// True PVE `UnitRetreated`: 180° turnaround outward sprint + jade smoke-puff dissipation!
    pub(in super::super) fn play_unit_retreated_fx(&mut self, actor: UnitRef, side: BattleSide) {
        let aname = self.unit_display_name(actor);
        let (pos, _) = self.unit_world_pos(actor);
        let escape = match side {
            BattleSide::TeamA => [2.45f32, 0.0, 1.95],
            BattleSide::TeamB => [-2.45f32, 0.0, -1.95],
        };
        self.unit_overrides.insert(
            actor,
            UnitAnimOverride::phased("dash", escape, 0.88, AnimMotionCurve::RetreatDash),
        );
        self.choreographer.spawn_custom_stage(mech_stage(
            VfxPhaseKind::Impact, "__vfx_fx__:burst:petals",
            [pos[0], 0.45, pos[2]], [pos[0], 0.95, pos[2]],
            0.0, 0.0, 0.0, 0.95, 1.65, [0.42, 0.96, 0.78], [0.92, 1.0, 0.96], 1.32, 0.58,
        ));
        self.particle_pool.emit(ParticleEmitParams {
            origin: [pos[0], 0.30, pos[2]],
            shape: ParticleEmitterShape::RingBurst { radius: 0.28, speed_min: 1.8, speed_max: 3.6 },
            count: 22, density: 1.0, color_start: [0.44, 0.96, 0.78], color_end: [0.88, 0.96, 0.92],
            size: 0.11, lifetime_sec: 0.56, gravity: -0.6, bounce_restitution: 0.0, velocity_stretch: 0.04,
        });
        self.active_playback_banner = format!("【{aname}】施展遁术撤离战场！");
        self.push_floating_text(
            [pos[0], 1.90, pos[2]], "遁走撤退".into(), FloatingTextKind::Status, 0, 0, "heal", 1.12,
        );
        self.combat_log.push(format!("【{aname}】成功撤离战场"));
    }

    /// Luminous golden guard tether linking protector -> guarded ally during `Approach`.
    pub(in super::super) fn spawn_protector_tether_fx(&mut self, protector: UnitRef, guarded: UnitRef, dur: f32) {
        let (ppos, _) = self.unit_world_pos(protector);
        let (gpos, _) = self.unit_world_pos(guarded);
        let mid = [(ppos[0] + gpos[0]) * 0.5, 0.68, (ppos[2] + gpos[2]) * 0.5];
        let yaw = (gpos[0] - ppos[0]).atan2(gpos[2] - ppos[2]).to_degrees();
        let dist = ((gpos[0] - ppos[0]).powi(2) + (gpos[2] - ppos[2]).powi(2))
            .sqrt()
            .clamp(0.75, 4.2);
        self.choreographer.spawn_custom_stage(mech_stage(
            VfxPhaseKind::Travel, "__vfx_fx__:beam:chain",
            mid, mid, 0.0, yaw, 90.0, dist * 0.52, dist * 0.62,
            [1.0, 0.86, 0.30], [0.42, 0.92, 1.0], 1.44, dur.clamp(0.24, 0.62),
        ));
    }

    /// Metallic guard spark cross + directed parry sparks when a protector intercepts a blow.
    pub(in super::super) fn play_protector_guard_spark(&mut self, guard: UnitRef, target: UnitRef) {
        let (tpos, _) = self.unit_world_pos(target);
        self.impact_fx.spawn_hit_spark(tpos, [1.0, 0.88, 0.34], [0.56, 0.94, 1.0], 1.08, false);
        self.particle_pool.emit(ParticleEmitParams {
            origin: [tpos[0], 0.68, tpos[2]],
            shape: ParticleEmitterShape::RingBurst { radius: 0.22, speed_min: 2.0, speed_max: 4.0 },
            count: 14, density: 1.0, color_start: [1.0, 0.90, 0.38], color_end: [0.44, 0.90, 1.0],
            size: 0.068, lifetime_sec: 0.36, gravity: 7.5, bounce_restitution: 0.4, velocity_stretch: 0.07,
        });
        let (gpos, _) = self.unit_world_pos(guard);
        self.push_sfx("sfx_protect_intercept");
        self.push_floating_text(
            [gpos[0], 1.88, gpos[2]], "挺身护盾!".into(), FloatingTextKind::Status, 0, 0, "gold", 0.96,
        );
    }

    /// Unified hovering golden lotus seal + volumetric revive pillar for ALL `BlessedRevive` triggers.
    pub(in super::super) fn play_blessed_revive_fx(&mut self, target: UnitRef, hp_restored: u32) {
        let tname = self.unit_display_name(target);
        self.mutate_live_unit(target, |u| {
            u.alive = true;
            u.hp = hp_restored.min(u.max_hp).max(1);
        });
        self.active_playback_banner = format!("【{tname}】触发「神佑复生」(+{hp_restored})！");
        let mut rev_ov = UnitAnimOverride::new("revive", [0.0; 3], 0.85, false);
        rev_ov.update_curve();
        self.unit_overrides.insert(target, rev_ov);
        let (pos, _) = self.unit_world_pos(target);
        self.spawn_vfx("vfx_revive_lotus", [pos[0], 0.32, pos[2]], 0.78, 1.38);
        self.choreographer.spawn_custom_stage(mech_stage(
            VfxPhaseKind::Impact, "__vfx_fx__:circle:lotus",
            [pos[0], 1.62, pos[2]], [pos[0], 1.84, pos[2]],
            0.0, 0.0, 0.0, 0.62, 1.24, [1.0, 0.88, 0.30], [1.0, 0.98, 0.82], 1.56, 0.84,
        ));
        self.choreographer.spawn_custom_stage(mech_stage(
            VfxPhaseKind::Impact, "__vfx_fx__:barrier:ring",
            [pos[0], 0.55, pos[2]], [pos[0], 0.55, pos[2]],
            0.0, 0.0, 0.0, 0.58, 1.68, [1.0, 0.86, 0.32], [0.52, 0.98, 0.76], 1.46, 0.68,
        ));
        self.choreographer.spawn_volumetric_pillar(
            pos, "revive", [1.0, 0.86, 0.32], [0.52, 0.98, 0.76], 0.82, 1.28,
        );
        self.particle_pool.emit(ParticleEmitParams {
            origin: [pos[0], 0.14, pos[2]],
            shape: ParticleEmitterShape::HelixRise { radius: 0.58, angular_vel: 6.4, rise_speed: 2.5 },
            count: 24, density: 1.0, color_start: [1.0, 0.90, 0.34], color_end: [0.52, 0.98, 0.76],
            size: 0.082, lifetime_sec: 0.76, gravity: 0.0, bounce_restitution: 0.0, velocity_stretch: 0.06,
        });
        self.push_sfx_with_duck("sfx_shenyou_revive", true, 1.04);
        self.camera_rig.trigger_zoom_punch(0.055, pos, 0.44, 0.26);
        self.push_floating_text(
            [pos[0], 1.88, pos[2]],
            format!("✦ 神佑复生 +{hp_restored}"),
            FloatingTextKind::Revive, 0, 0, "gold", 1.24,
        );
    }
}
