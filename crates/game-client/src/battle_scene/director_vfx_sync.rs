//! Phase-locked VFX choreography, Magic Combo Wave-2 travel, Afterglow & BlessedRevive helpers
//! invoked by `director_bridge.rs`.

use shared_proto::{BattleEvent, BattleSide, UnitRef};

use crate::camera_kinematics::CinematicCameraPreset;
use crate::screen_fx::ImpactFrameStyle;
use crate::vfx_choreo::{
    recipe_for_artifact, recipe_for_skill, ParticleEmitParams, ParticleEmitterShape, SkillVfxRecipe,
};

use super::choreo_compiler::{ActionSequenceKind, ReactionSubBeat};
use super::director::director_active_sequence;
use super::{ActiveCastVisualContext, BattleClientState};

/// Pure casting clip router mapping non-melee skill category / artifact cast to the 6 differentiated
/// Guofeng casting clips (`cast_seal`, `cast_heal`, `cast_buff`, `cast_magic_aoe`, `cast_artifact`).
pub fn resolve_cast_anim_clip(skill_kind: game_data::SkillKind, is_artifact: bool) -> &'static str {
    if is_artifact {
        return "cast_artifact";
    }
    match skill_kind {
        game_data::SkillKind::Seal | game_data::SkillKind::Debuff => "cast_seal",
        game_data::SkillKind::Heal | game_data::SkillKind::Revive | game_data::SkillKind::Cleanse => "cast_heal",
        game_data::SkillKind::Buff => "cast_buff",
        game_data::SkillKind::MagicAttack => "cast_magic_aoe",
        game_data::SkillKind::ChargeUp => "charge_iaido",
        game_data::SkillKind::CounterStance => "guard",
        game_data::SkillKind::PhysicalAttack => "cast",
    }
}

/// Pure physical move clip selector mapping skill semantics & combo strike index to the
/// specialized 12–16 frame choreography library (`attack_combo_1..3`, `attack_aoe`, `attack_pierce`,
/// `charge_iaido`, `counter_attack`, or weapon-authentic `"attack"`).
pub fn resolve_melee_attack_clip(
    skill_id: Option<&str>,
    strike_index: u8,
    is_multi_hit: bool,
) -> &'static str {
    if is_multi_hit {
        return match strike_index {
            0 => "attack_combo_1",
            1 => "attack_combo_2",
            _ => "attack_combo_3",
        };
    }
    if let Some(sid) = skill_id {
        if sid.contains("triple_slash") || sid.contains("pojun") {
            return match strike_index {
                0 => "attack_combo_1",
                1 => "attack_combo_2",
                _ => "attack_combo_3",
            };
        }
        if sid.contains("pierce") || sid.contains("antiheal") || sid.contains("duanmai") {
            return "attack_pierce";
        }
        if sid.contains("frost_blades") || sid.contains("blade_rain") || sid.contains("whirl") || sid.contains("aoe") {
            return "attack_aoe";
        }
        if sid.contains("cangfeng") || sid.contains("charge") {
            return "charge_iaido";
        }
        if sid.contains("counter") {
            return "counter_attack";
        }
    }
    "attack"
}

fn recipe_for_cast_ctx(ctx: &ActiveCastVisualContext) -> SkillVfxRecipe {
    if ctx.is_artifact {
        recipe_for_artifact(&ctx.id)
    } else {
        recipe_for_skill(&ctx.id, &ctx.vfx_asset_id, ctx.skill_kind)
    }
}

impl BattleClientState {
    pub(super) fn spawn_cast_wave0_travel(&mut self, approach_duration_sec: f32) {
        let Some(mut ctx) = self.active_cast_visual.clone() else {
            return;
        };
        if ctx.travel_wave0_spawned {
            return;
        }
        ctx.travel_wave0_spawned = true;
        let wave0_entries: Vec<([f32; 3], f32)> = self
            .director
            .as_ref()
            .and_then(director_active_sequence)
            .map(|s| {
                s.sequence
                    .impact_beats
                    .iter()
                    .enumerate()
                    .filter(|(_, b)| b.wave_index == 0)
                    .map(|(bi, b)| {
                        let off = s.profile.beat_offsets_sec.get(bi).copied().unwrap_or(0.0);
                        (self.unit_world_pos(b.target).0, off)
                    })
                    .collect()
            })
            .unwrap_or_default();
        if !wave0_entries.is_empty() {
            let positions: Vec<[f32; 3]> = wave0_entries.iter().map(|(p, _)| *p).collect();
            let staggers: Vec<f32> = wave0_entries.iter().map(|(_, d)| *d).collect();
            let used_ritual = !ctx.is_artifact
                && self.choreographer.spawn_ritual_travel(
                    &ctx.id,
                    ctx.caster_pos,
                    &positions,
                    &staggers,
                    approach_duration_sec.max(0.16),
                );
            if !used_ritual {
                let recipe = recipe_for_cast_ctx(&ctx);
                self.choreographer.spawn_phase_travel(
                    &recipe,
                    &ctx.vfx_asset_id,
                    ctx.caster_pos,
                    &positions,
                    &staggers,
                    approach_duration_sec.max(0.16),
                    &self.catalog,
                );
            }
        }
        self.active_cast_visual = Some(ctx);
    }

    pub(super) fn spawn_cast_wave2_travel(&mut self) {
        let Some(ctx) = self.active_cast_visual.clone() else {
            return;
        };
        let wave2_entries: Vec<([f32; 3], f32)> = self
            .director
            .as_ref()
            .and_then(director_active_sequence)
            .map(|s| {
                let base_t = s.profile.magic_combo_callout_offset_sec.unwrap_or(0.0) + 0.30;
                s.sequence
                    .impact_beats
                    .iter()
                    .enumerate()
                    .filter(|(_, b)| b.wave_index > 0)
                    .map(|(bi, b)| {
                        let beat_t = s.profile.beat_offsets_sec.get(bi).copied().unwrap_or(base_t);
                        (self.unit_world_pos(b.target).0, (beat_t - base_t).max(0.0))
                    })
                    .collect()
            })
            .unwrap_or_default();
        if !wave2_entries.is_empty() {
            let positions: Vec<[f32; 3]> = wave2_entries.iter().map(|(p, _)| *p).collect();
            let staggers: Vec<f32> = wave2_entries.iter().map(|(_, d)| *d).collect();
            let recipe = recipe_for_cast_ctx(&ctx);
            self.choreographer.spawn_phase_travel(
                &recipe,
                &ctx.vfx_asset_id,
                ctx.caster_pos,
                &positions,
                &staggers,
                0.30,
                &self.catalog,
            );
        }
    }

    pub(super) fn spawn_cast_impact_beat(
        &mut self,
        target_pos: [f32; 3],
        strike_index: u8,
        beat_index: usize,
    ) {
        let Some(mut ctx) = self.active_cast_visual.clone() else {
            return;
        };
        if !ctx.is_artifact {
            self.choreographer
                .spawn_ritual_impact(&ctx.id, target_pos, beat_index);
            if matches!(ctx.id.as_str(), "jishi_lotus_cleanse" | "lingxu_chengxin_cleanse") {
                self.particle_pool.emit(ParticleEmitParams {
                    origin: [target_pos[0], 0.65, target_pos[2]],
                    shape: ParticleEmitterShape::RingBurst { radius: 0.25, speed_min: 1.8, speed_max: 3.4 },
                    count: 14, density: 1.0, color_start: [0.58, 0.34, 0.84], color_end: [0.36, 0.96, 0.88],
                    size: 0.075, lifetime_sec: 0.45, gravity: -1.4, bounce_restitution: 0.0, velocity_stretch: 0.04,
                });
            }
        }
        let recipe = recipe_for_cast_ctx(&ctx);
        self.choreographer.spawn_phase_impact_beat(
            &recipe,
            &ctx.vfx_asset_id,
            ctx.caster_pos,
            target_pos,
            strike_index,
            beat_index,
            &self.catalog,
        );
        if ctx.is_major_artifact && !ctx.major_art_impact_fired {
            ctx.major_art_impact_fired = true;
            let kdir = [target_pos[0] - ctx.caster_pos[0], -0.85, target_pos[2] - ctx.caster_pos[2]];
            self.camera_rig.trigger_cinematic_preset(
                CinematicCameraPreset::MajorArtifact,
                target_pos,
                kdir,
            );
            self.camera_rig.trigger_shake(0.14, 0.28, 24.0);
            self.camera_rig
                .trigger_shockwave(target_pos, 0.44, 0.080, 0.032, 0.36);
            self.camera_rig
                .trigger_chromatic_pulse(5.2, 0.015, target_pos, 0.105);
            self.camera_rig
                .trigger_impact_frame(ImpactFrameStyle::DarkGold, 0.032);
            self.camera_rig.trigger_time_dilation(0.28, 0.20);
            self.trigger_hitstop(0.045);
            self.active_cast_visual = Some(ctx.clone());
        } else if beat_index == 0
            && (ctx.id.contains("thunder")
                || ctx.id.contains("meteor")
                || ctx.id.contains("triple_slash")
                || ctx.id.contains("blade_rain")
                || ctx.id.contains("flare"))
        {
            self.camera_rig
                .trigger_shockwave(target_pos, 0.32, 0.060, 0.020, 0.28);
        }
        self.push_sfx(&ctx.main_sfx);
    }

    pub(super) fn spawn_cast_afterglow(&mut self) {
        let Some(mut ctx) = self.active_cast_visual.clone() else {
            return;
        };
        if ctx.afterglow_emitted {
            return;
        }
        ctx.afterglow_emitted = true;
        let target_positions: Vec<[f32; 3]> = if ctx.target_units.is_empty() {
            vec![ctx.caster_pos]
        } else {
            ctx.target_units.iter().map(|u| self.unit_world_pos(*u).0).collect()
        };
        let recipe = recipe_for_cast_ctx(&ctx);
        self.choreographer.spawn_phase_afterglow(
            &recipe,
            &ctx.vfx_asset_id,
            &target_positions,
            &self.catalog,
        );
        if let Some(tail) = ctx.tail_sfx.clone() {
            self.sfx_scheduler.schedule(&tail, 0.04);
        }
        self.active_cast_visual = Some(ctx);
    }

    pub(super) fn handle_blessed_revive_reaction(&mut self, reaction: &ReactionSubBeat) -> bool {
        let mut handled_blessed = false;
        for ev in &reaction.events {
            if let BattleEvent::Revived {
                target,
                hp_restored,
                ..
            } = ev
            {
                handled_blessed = true;
                self.play_blessed_revive_fx(*target, *hp_restored);
            } else {
                self.dispatch_event_visuals(ev);
            }
        }
        handled_blessed
    }

    pub(super) fn compute_protector_step_offset(&self, protector: UnitRef, guarded: UnitRef) -> [f32; 3] {
        let (p_pos, _) = self.unit_world_pos(protector);
        let (g_pos, _) = self.unit_world_pos(guarded);
        let front_nudge = match guarded.side {
            BattleSide::TeamA => [-0.55f32, 0.0, -0.45],
            BattleSide::TeamB => [0.55f32, 0.0, 0.45],
        };
        [
            (g_pos[0] + front_nudge[0]) - p_pos[0],
            0.0,
            (g_pos[2] + front_nudge[2]) - p_pos[2],
        ]
    }

    pub(super) fn spawn_melee_landing_dust(&mut self, actor: UnitRef, dash_offset: [f32; 3]) {
        let (base, _) = self.unit_world_pos(actor);
        let foot = [base[0] + dash_offset[0], 0.04, base[2] + dash_offset[2]];
        self.particle_pool.emit(ParticleEmitParams {
            origin: foot,
            shape: ParticleEmitterShape::RingBurst {
                radius: 0.18,
                speed_min: 1.1,
                speed_max: 2.3,
            },
            count: 10,
            density: 1.0,
            color_start: [0.90, 0.84, 0.72],
            color_end: [0.58, 0.54, 0.48],
            size: 0.075,
            lifetime_sec: 0.30,
            gravity: 2.6,
            bounce_restitution: 0.15,
            velocity_stretch: 0.03,
        });
    }

    pub(super) fn spawn_basic_attack_contact(&mut self, actor: UnitRef, target_pos: [f32; 3]) {
        let (apos, _) = self.unit_world_pos(actor);
        let (pri, sec) = match self.unit_snapshot(actor).and_then(|u| u.class_id) {
            Some(game_data::ClassId::Tianjian) => ([0.34, 0.90, 1.0], [1.0, 0.96, 0.80]),
            Some(game_data::ClassId::Xuanlei) => ([0.68, 0.44, 1.0], [1.0, 0.84, 0.46]),
            Some(game_data::ClassId::Lingxu) => ([0.52, 0.42, 0.98], [0.60, 0.96, 1.0]),
            Some(game_data::ClassId::Jishi) => ([0.28, 0.94, 0.70], [1.0, 0.96, 0.74]),
            None => ([1.0, 0.82, 0.40], [1.0, 0.98, 0.88]),
        };
        self.choreographer
            .spawn_basic_attack_slash(apos, target_pos, pri, sec);
        self.impact_fx
            .spawn_hit_spark(target_pos, pri, sec, 0.88, false);
    }

    pub(super) fn active_melee_clip_context(&self) -> (Option<String>, bool) {
        self.director
            .as_ref()
            .and_then(director_active_sequence)
            .map(|s| {
                let sid = match &s.sequence.kind {
                    ActionSequenceKind::MeleeSingle { skill_id, .. }
                    | ActionSequenceKind::MeleeMultiHit { skill_id, .. } => skill_id.clone(),
                    _ => None,
                };
                let multi = matches!(s.sequence.kind, ActionSequenceKind::MeleeMultiHit { .. })
                    || s.sequence.impact_beats.iter().any(|b| b.strike_index > 0);
                (sid, multi)
            })
            .unwrap_or((None, false))
    }

    pub(super) fn compute_counter_step_offset(&self, retaliator: UnitRef, attacker: UnitRef) -> [f32; 3] {
        let (r_pos, _) = self.unit_world_pos(retaliator);
        let (a_pos, _) = self.unit_world_pos(attacker);
        let dx = a_pos[0] - r_pos[0];
        let dz = a_pos[2] - r_pos[2];
        let dist = (dx * dx + dz * dz).sqrt().max(0.01);
        let step = (dist * 0.28).clamp(0.45, 0.95);
        [(dx / dist) * step, 0.0, (dz / dist) * step]
    }
}
