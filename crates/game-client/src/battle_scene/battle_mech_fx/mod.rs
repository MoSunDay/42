//! Battlefield Mechanism Visual Closure — Summon Entrance, Pet Recall & 4-Category Medicines.
//! Combat stance & reaction handlers (`Defend / Dodge / Retreat / Protect / BlessedRevive`)
//! live in `stances.rs`.

mod stances;

use game_data::MedicineCategory;
use shared_proto::UnitRef;

use crate::vfx_choreo::{ParticleEmitParams, ParticleEmitterShape, VfxPhaseKind, VfxStageInstance};

use super::{BattleClientState, FloatingTextKind, UnitAnimOverride};

/// Pure palette router distinguishing all 4 `MedicineCategory` visuals:
/// `(primary_color, secondary_color, orb_style, text_theme, core_vfx)`.
pub fn medicine_category_visuals(
    category: MedicineCategory,
) -> ([f32; 3], [f32; 3], &'static str, &'static str, &'static str) {
    match category {
        MedicineCategory::HealHp => (
            [0.20, 0.96, 0.56],
            [1.0, 0.92, 0.46],
            "jade",
            "heal",
            "vfx_heal_aura",
        ),
        MedicineCategory::RestoreMp => (
            [0.24, 0.78, 1.0],
            [0.84, 0.97, 1.0],
            "thunder",
            "frost",
            "vfx_jishi_qiming",
        ),
        MedicineCategory::CleanseSeal => (
            [0.74, 0.40, 1.0],
            [1.0, 0.88, 0.36],
            "seal",
            "seal",
            "vfx_lingxu_chengxin",
        ),
        MedicineCategory::CleanseDebuff => (
            [0.26, 0.96, 0.88],
            [0.92, 1.0, 0.96],
            "jade",
            "water",
            "vfx_jishi_lotus_cleanse",
        ),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn mech_stage(
    phase: VfxPhaseKind,
    asset_id: &str,
    start_pos: [f32; 3],
    end_pos: [f32; 3],
    arc_height: f32,
    yaw_deg: f32,
    pitch_deg: f32,
    scale_start: f32,
    scale_end: f32,
    pri: [f32; 3],
    sec: [f32; 3],
    intensity: f32,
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
        roll_deg: 0.0,
        scale_start,
        scale_end,
        primary_color: pri,
        secondary_color: sec,
        intensity,
        vfx_param: 0.5,
        delay_sec: 0.0,
        elapsed_sec: 0.0,
        duration_sec,
        is_synthetic: true,
    }
}

impl BattleClientState {
    /// Phase-2 (`Approach`) star summoning array opening beneath the pet's landing spot.
    pub(super) fn spawn_summon_anticipation_array(&mut self, pet_unit: UnitRef, dur: f32) {
        let (pos, _) = self.unit_world_pos(pet_unit);
        self.choreographer.spawn_custom_stage(mech_stage(
            VfxPhaseKind::Anticipation,
            "__vfx_fx__:circle:bagua",
            [pos[0], 0.03, pos[2]],
            [pos[0], 0.03, pos[2]],
            0.0, 0.0, 0.0, 0.45, 1.55,
            [1.0, 0.86, 0.34], [0.34, 0.92, 1.0], 1.42, dur.max(0.28) + 0.35,
        ));
    }

    /// Upward golden-azure spirit dissolve when a healthy active pet is recalled during swap.
    pub(super) fn play_pet_recalled_fx(&mut self, owner: UnitRef, pet_unit: UnitRef, pet_name: &str) {
        let (pos, _) = self.unit_world_pos(pet_unit);
        let owner_name = self.unit_display_name(owner);
        self.active_playback_banner = format!("【{owner_name}】召回灵兽【{pet_name}】化光退场");
        self.choreographer.spawn_volumetric_pillar(
            pos, "summon", [0.36, 0.88, 1.0], [1.0, 0.92, 0.56], 0.52, 1.02,
        );
        let mut rec_ov = UnitAnimOverride::new("recall_out", [0.0, 0.18, 0.0], 0.44, false);
        rec_ov.update_curve();
        self.unit_overrides.insert(pet_unit, rec_ov);
        self.choreographer.spawn_custom_stage(mech_stage(
            VfxPhaseKind::Afterglow, "__vfx_fx__:burst:petals",
            [pos[0], 0.52, pos[2]], [pos[0], 1.35, pos[2]],
            0.0, 0.0, 0.0, 0.88, 1.32, [0.40, 0.92, 1.0], [1.0, 0.90, 0.44], 1.32, 0.48,
        ));
        self.particle_pool.emit(ParticleEmitParams {
            origin: [pos[0], 0.18, pos[2]],
            shape: ParticleEmitterShape::HelixRise { radius: 0.46, angular_vel: 6.4, rise_speed: 2.9 },
            count: 26, density: 1.0, color_start: [0.38, 0.92, 1.0], color_end: [1.0, 0.92, 0.48],
            size: 0.08, lifetime_sec: 0.55, gravity: 0.0, bounce_restitution: 0.0, velocity_stretch: 0.08,
        });
        self.push_sfx("sfx_pet_recall");
        self.push_floating_text(
            [pos[0], 1.72, pos[2]], format!("化光召回【{pet_name}】"),
            FloatingTextKind::Status, 0, 0, "frost", 0.92,
        );
    }

    /// Star-array + volumetric summon pillar + `0.15 -> 1.08 -> 1.0` elastic pop-in + entrance hop!
    pub(super) fn play_pet_summoned_fx(&mut self, pet_unit: UnitRef) {
        let (pos, _) = self.unit_world_pos(pet_unit);
        self.choreographer.spawn_custom_stage(mech_stage(
            VfxPhaseKind::Impact, "__vfx_fx__:circle:bagua",
            [pos[0], 0.03, pos[2]], [pos[0], 0.03, pos[2]],
            0.0, 0.0, 0.0, 0.65, 1.65, [1.0, 0.86, 0.32], [0.34, 0.92, 1.0], 1.48, 0.72,
        ));
        self.choreographer.spawn_volumetric_pillar(
            pos, "summon", [1.0, 0.86, 0.34], [0.34, 0.92, 1.0], 0.72, 1.24,
        );
        self.unit_squash.trigger_summon_pop_in(self.camera_rig.preset, pet_unit);
        let mut entry_ov = UnitAnimOverride::new("summon_in", [0.0, 0.24, 0.0], 0.46, true);
        entry_ov.update_curve();
        self.unit_overrides.insert(pet_unit, entry_ov);
        self.particle_pool.emit(ParticleEmitParams {
            origin: [pos[0], 0.08, pos[2]],
            shape: ParticleEmitterShape::HelixRise { radius: 0.52, angular_vel: 6.0, rise_speed: 2.5 },
            count: 24, density: 1.0, color_start: [1.0, 0.88, 0.36], color_end: [0.38, 0.94, 1.0],
            size: 0.08, lifetime_sec: 0.62, gravity: 0.0, bounce_restitution: 0.0, velocity_stretch: 0.06,
        });
        self.particle_pool.emit(ParticleEmitParams {
            origin: [pos[0], 0.04, pos[2]],
            shape: ParticleEmitterShape::RingBurst { radius: 0.24, speed_min: 1.6, speed_max: 3.1 },
            count: 14, density: 1.0, color_start: [1.0, 0.92, 0.62], color_end: [0.55, 0.88, 0.96],
            size: 0.07, lifetime_sec: 0.36, gravity: 3.2, bounce_restitution: 0.2, velocity_stretch: 0.04,
        });
    }

    /// Throw a color-coded parabolic medicine orb from actor to target during `Approach`.
    pub(super) fn spawn_medicine_throw_orb(
        &mut self,
        actor: UnitRef,
        target: UnitRef,
        category: MedicineCategory,
        dur: f32,
    ) {
        let (apos, _) = self.unit_world_pos(actor);
        let (tpos, _) = self.unit_world_pos(target);
        let (pri, sec, orb_style, _, _) = medicine_category_visuals(category);
        let yaw = (tpos[0] - apos[0]).atan2(tpos[2] - apos[2]).to_degrees();
        self.choreographer.spawn_custom_stage(mech_stage(
            VfxPhaseKind::Travel, &format!("__vfx_fx__:orb:{orb_style}"),
            [apos[0], 0.92, apos[2]], [tpos[0], 0.72, tpos[2]],
            0.72, yaw, 0.0, 0.74, 1.08, pri, sec, 1.38, dur.clamp(0.18, 0.42),
        ));
    }

    /// 4-category distinct medicine impact VFX (Emerald pillar / Ice-blue spring / Violet-gold ring / Jade dew).
    pub(super) fn play_medicine_applied_fx(&mut self, target: UnitRef, category: MedicineCategory) {
        let (pos, _) = self.unit_world_pos(target);
        let (pri, sec, _, _, core_vfx) = medicine_category_visuals(category);
        self.spawn_vfx(core_vfx, [pos[0], 0.34, pos[2]], 0.56, 1.06);
        match category {
            MedicineCategory::HealHp => {
                self.choreographer.spawn_volumetric_pillar(pos, "heal", pri, sec, 0.64, 1.12);
                self.particle_pool.emit(ParticleEmitParams {
                    origin: [pos[0], 0.12, pos[2]],
                    shape: ParticleEmitterShape::HelixRise { radius: 0.48, angular_vel: 5.5, rise_speed: 2.1 },
                    count: 18, density: 1.0, color_start: pri, color_end: sec,
                    size: 0.075, lifetime_sec: 0.58, gravity: 0.0, bounce_restitution: 0.0, velocity_stretch: 0.05,
                });
            }
            MedicineCategory::RestoreMp => {
                self.choreographer.spawn_volumetric_pillar(pos, "holy", pri, sec, 0.64, 1.08);
                self.choreographer.spawn_custom_stage(mech_stage(
                    VfxPhaseKind::Impact, "__vfx_fx__:circle:lotus",
                    [pos[0], 0.03, pos[2]], [pos[0], 0.03, pos[2]],
                    0.0, 0.0, 0.0, 0.65, 1.35, pri, sec, 1.36, 0.58,
                ));
                self.particle_pool.emit(ParticleEmitParams {
                    origin: [pos[0], 0.15, pos[2]],
                    shape: ParticleEmitterShape::HelixRise { radius: 0.42, angular_vel: 7.2, rise_speed: 2.6 },
                    count: 20, density: 1.0, color_start: pri, color_end: sec,
                    size: 0.07, lifetime_sec: 0.56, gravity: 0.0, bounce_restitution: 0.0, velocity_stretch: 0.06,
                });
            }
            MedicineCategory::CleanseSeal => {
                self.choreographer.spawn_custom_stage(mech_stage(
                    VfxPhaseKind::Impact, "__vfx_fx__:barrier:ring",
                    [pos[0], 0.65, pos[2]], [pos[0], 0.65, pos[2]],
                    0.0, 0.0, 0.0, 0.55, 1.55, pri, sec, 1.44, 0.54,
                ));
                self.choreographer.spawn_custom_stage(mech_stage(
                    VfxPhaseKind::Afterglow, "__vfx_fx__:circle:bagua",
                    [pos[0], 0.03, pos[2]], [pos[0], 0.03, pos[2]],
                    0.0, 0.0, 0.0, 0.72, 1.38, pri, sec, 1.32, 0.58,
                ));
                self.particle_pool.emit(ParticleEmitParams {
                    origin: [pos[0], 0.68, pos[2]],
                    shape: ParticleEmitterShape::RingBurst { radius: 0.25, speed_min: 1.8, speed_max: 3.4 },
                    count: 16, density: 1.0, color_start: pri, color_end: sec,
                    size: 0.075, lifetime_sec: 0.46, gravity: -0.8, bounce_restitution: 0.0, velocity_stretch: 0.05,
                });
            }
            MedicineCategory::CleanseDebuff => {
                self.choreographer.spawn_custom_stage(mech_stage(
                    VfxPhaseKind::Impact, "__vfx_fx__:burst:petals",
                    [pos[0], 0.60, pos[2]], [pos[0], 0.85, pos[2]],
                    0.0, 0.0, 0.0, 0.85, 1.38, pri, sec, 1.38, 0.56,
                ));
                self.particle_pool.emit(ParticleEmitParams {
                    origin: [pos[0], 0.20, pos[2]],
                    shape: ParticleEmitterShape::HelixRise { radius: 0.52, angular_vel: 4.8, rise_speed: 2.0 },
                    count: 18, density: 1.0, color_start: pri, color_end: sec,
                    size: 0.07, lifetime_sec: 0.56, gravity: 0.0, bounce_restitution: 0.0, velocity_stretch: 0.04,
                });
            }
        }
        self.push_sfx("sfx_medicine_use");
    }

    /// Medicine resistance orb shatter: burst into dimmed rebounding shards + subtle rejection shudder!
    pub(super) fn play_medicine_resisted_fx(&mut self, actor: UnitRef, target: UnitRef) {
        let (apos, _) = self.unit_world_pos(actor);
        let (tpos, _) = self.unit_world_pos(target);
        let dx = apos[0] - tpos[0];
        let dz = apos[2] - tpos[2];
        let len = (dx * dx + dz * dz).sqrt().max(0.05);
        let bounce_dir = [dx / len, 0.48, dz / len];

        self.choreographer.spawn_custom_stage(mech_stage(
            VfxPhaseKind::Impact, "__vfx_fx__:burst:shards",
            [tpos[0], 0.72, tpos[2]], [tpos[0], 0.62, tpos[2]],
            0.0, 0.0, 0.0, 0.82, 1.24, [0.68, 0.30, 0.34], [0.40, 0.38, 0.44], 1.18, 0.48,
        ));
        self.particle_pool.emit(ParticleEmitParams {
            origin: [tpos[0], 0.74, tpos[2]],
            shape: ParticleEmitterShape::ConeDirected {
                dir: bounce_dir, half_angle_rad: 0.68, speed_min: 1.8, speed_max: 4.2,
            },
            count: 18, density: 1.0, color_start: [0.64, 0.32, 0.36], color_end: [0.34, 0.34, 0.40],
            size: 0.075, lifetime_sec: 0.44, gravity: 9.8, bounce_restitution: 0.45, velocity_stretch: 0.04,
        });
        self.unit_anim_sm.entry(target).or_default().trigger_hit_flinch(0.42, 9.0, 0.24);
        self.push_sfx("sfx_medicine_resist");
    }
}
