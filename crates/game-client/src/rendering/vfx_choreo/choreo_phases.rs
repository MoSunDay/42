//! Director phase-locked VFX stage spawners (`Anticipation -> Travel -> Impact -> Afterglow`).
//!
//! Splits monolithic `t=0` VFX spawning into per-phase triggers driven directly by
//! `BattleActionDirector` (`Windup`, `Approach`, `ImpactBeatTriggered`, `MagicComboCallout`, `Recovery`)
//! so travel landings, melee strike frames, and impact bursts lock within `<= 16ms` of damage/effects.

use crate::catalog::AssetCatalog;

use super::choreo_spawn::{apply_motion_spec_to_recipe, resolve_blueprint_motion_spec};
use super::choreographer::SkillVfxChoreographer;
use super::types::{SkillVfxRecipe, TravelStyle, VfxPhaseKind, VfxStageInstance};

impl SkillVfxChoreographer {
    /// Phase 1 (`Windup`): spawn ground gathering magic circle at caster sized to `windup_sec`.
    pub fn spawn_phase_anticipation(
        &mut self,
        recipe: &SkillVfxRecipe,
        fallback_vfx_asset_id: &str,
        caster_pos: [f32; 3],
        windup_sec: f32,
        catalog: &AssetCatalog,
    ) {
        let core_vfx_id = recipe.impact_vfx_asset.unwrap_or(fallback_vfx_asset_id);
        let motion_spec = resolve_blueprint_motion_spec(catalog, core_vfx_id);
        let tuned = motion_spec
            .as_ref()
            .map(|s| apply_motion_spec_to_recipe(recipe, s))
            .unwrap_or_else(|| recipe.clone());
        let glow_mult = motion_spec.as_ref().map(|s| s.glow_intensity).unwrap_or(1.0);

        if let Some((circle_mode, base_dur, scale)) = tuned.cast_circle {
            let dur = windup_sec.max(base_dur).clamp(0.18, 1.10);
            self.push_stage(VfxStageInstance {
                phase: VfxPhaseKind::Anticipation,
                asset_id: format!("__vfx_fx__:circle:{circle_mode}"),
                start_pos: [caster_pos[0], 0.024, caster_pos[2]],
                end_pos: [caster_pos[0], 0.024, caster_pos[2]],
                arc_height: 0.0,
                yaw_deg: 0.0,
                pitch_deg: 0.0,
                roll_deg: 0.0,
                scale_start: scale * 0.65,
                scale_end: scale * 1.12,
                primary_color: tuned.primary_color,
                secondary_color: tuned.secondary_color,
                intensity: 1.25 * glow_mult,
                vfx_param: 0.0,
                delay_sec: 0.0,
                elapsed_sec: 0.0,
                duration_sec: dur,
                is_synthetic: true,
            });
        }
    }

    /// Phase 2 (`Approach` or Wave-2 lead-in): spawn travel projectiles/beams/waves timed to land
    /// right as each target's `ImpactBeatTriggered` fires (`delay_sec = target_offsets[i]`).
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_phase_travel(
        &mut self,
        recipe: &SkillVfxRecipe,
        fallback_vfx_asset_id: &str,
        caster_pos: [f32; 3],
        target_positions: &[[f32; 3]],
        target_stagger_offsets: &[f32],
        travel_dur_sec: f32,
        catalog: &AssetCatalog,
    ) {
        if target_positions.is_empty() {
            return;
        }
        let core_vfx_id = recipe.impact_vfx_asset.unwrap_or(fallback_vfx_asset_id);
        let motion_spec = resolve_blueprint_motion_spec(catalog, core_vfx_id);
        let glow_mult = motion_spec.as_ref().map(|s| s.glow_intensity).unwrap_or(1.0);
        let dur = travel_dur_sec.clamp(0.14, 0.70);

        for (t_idx, &tgt) in target_positions.iter().enumerate() {
            let delay = target_stagger_offsets.get(t_idx).copied().unwrap_or(0.0).max(0.0);
            let dx = tgt[0] - caster_pos[0];
            let dz = tgt[2] - caster_pos[2];
            let yaw_to_target = dx.atan2(dz).to_degrees();

            match recipe.travel {
                TravelStyle::None | TravelStyle::SlashRibbon { .. } => {
                    // Melee SlashRibbon fires directly on `ImpactBeatTriggered` at the exact HitFrame!
                }
                TravelStyle::Projectile { orb_style, arc_height, .. } => {
                    self.push_stage(VfxStageInstance {
                        phase: VfxPhaseKind::Travel,
                        asset_id: format!("__vfx_fx__:orb:{orb_style}"),
                        start_pos: [caster_pos[0], 0.85, caster_pos[2]],
                        end_pos: [tgt[0], 0.68, tgt[2]],
                        arc_height,
                        yaw_deg: yaw_to_target,
                        pitch_deg: 0.0,
                        roll_deg: 0.0,
                        scale_start: 0.85,
                        scale_end: 1.15,
                        primary_color: recipe.primary_color,
                        secondary_color: recipe.secondary_color,
                        intensity: 1.35 * glow_mult,
                        vfx_param: 0.0,
                        delay_sec: delay,
                        elapsed_sec: 0.0,
                        duration_sec: dur,
                        is_synthetic: true,
                    });
                }
                TravelStyle::SkyDrop { beam_style, .. } => {
                    self.push_stage(VfxStageInstance {
                        phase: VfxPhaseKind::Travel,
                        asset_id: format!("__vfx_fx__:beam:{beam_style}"),
                        start_pos: [tgt[0], 1.55, tgt[2]],
                        end_pos: [tgt[0], 0.06, tgt[2]],
                        arc_height: 0.0,
                        yaw_deg: (t_idx as f32) * 42.0,
                        pitch_deg: 0.0,
                        roll_deg: 0.0,
                        scale_start: 1.0,
                        scale_end: 1.18,
                        primary_color: recipe.primary_color,
                        secondary_color: recipe.secondary_color,
                        intensity: 1.42 * glow_mult,
                        vfx_param: 0.0,
                        delay_sec: delay,
                        elapsed_sec: 0.0,
                        duration_sec: dur,
                        is_synthetic: true,
                    });
                }
                TravelStyle::ChainLink { beam_style, .. } => {
                    let origin = if t_idx == 0 { caster_pos } else { target_positions[t_idx - 1] };
                    let mid = [(origin[0] + tgt[0]) * 0.5, 0.72, (origin[2] + tgt[2]) * 0.5];
                    let seg_yaw = (tgt[0] - origin[0]).atan2(tgt[2] - origin[2]).to_degrees();
                    let dist = ((tgt[0] - origin[0]).powi(2) + (tgt[2] - origin[2]).powi(2))
                        .sqrt()
                        .clamp(0.8, 4.5);
                    self.push_stage(VfxStageInstance {
                        phase: VfxPhaseKind::Travel,
                        asset_id: format!("__vfx_fx__:beam:{beam_style}"),
                        start_pos: mid,
                        end_pos: mid,
                        arc_height: 0.0,
                        yaw_deg: seg_yaw,
                        pitch_deg: 90.0,
                        roll_deg: 0.0,
                        scale_start: dist * 0.55,
                        scale_end: dist * 0.65,
                        primary_color: recipe.primary_color,
                        secondary_color: recipe.secondary_color,
                        intensity: 1.40 * glow_mult,
                        vfx_param: 0.0,
                        delay_sec: delay,
                        elapsed_sec: 0.0,
                        duration_sec: dur,
                        is_synthetic: true,
                    });
                }
                TravelStyle::WaveSweep { slash_style, .. } => {
                    self.push_stage(VfxStageInstance {
                        phase: VfxPhaseKind::Travel,
                        asset_id: format!("__vfx_fx__:slash:{slash_style}"),
                        start_pos: [caster_pos[0], 0.32, caster_pos[2]],
                        end_pos: [tgt[0], 0.34, tgt[2]],
                        arc_height: 0.08,
                        yaw_deg: yaw_to_target,
                        pitch_deg: 0.0,
                        roll_deg: 0.0,
                        scale_start: 0.75,
                        scale_end: 1.48,
                        primary_color: recipe.primary_color,
                        secondary_color: recipe.secondary_color,
                        intensity: 1.38 * glow_mult,
                        vfx_param: 0.0,
                        delay_sec: delay,
                        elapsed_sec: 0.0,
                        duration_sec: dur,
                        is_synthetic: true,
                    });
                }
            }
        }
    }

    /// Phase 3 (`ImpactBeatTriggered`): spawn immediate (`delay_sec = 0.0`) strike slash ribbon
    /// (if melee), core 3D VFX, GPU impact burst, and optional Fresnel barrier locked to exact hit frame!
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_phase_impact_beat(
        &mut self,
        recipe: &SkillVfxRecipe,
        fallback_vfx_asset_id: &str,
        caster_pos: [f32; 3],
        target_pos: [f32; 3],
        strike_index: u8,
        target_index: usize,
        catalog: &AssetCatalog,
    ) {
        let core_vfx_id = recipe.impact_vfx_asset.unwrap_or(fallback_vfx_asset_id);
        let motion_spec = resolve_blueprint_motion_spec(catalog, core_vfx_id);
        let tuned = motion_spec
            .as_ref()
            .map(|s| apply_motion_spec_to_recipe(recipe, s))
            .unwrap_or_else(|| recipe.clone());
        let glow_mult = motion_spec.as_ref().map(|s| s.glow_intensity).unwrap_or(1.0);
        let density_param = motion_spec.as_ref().map(|s| s.particle_density).unwrap_or(1.0);
        let hit_scale_boost = 1.0 + (strike_index as f32) * 0.14;
        let yaw_to_target = (target_pos[0] - caster_pos[0])
            .atan2(target_pos[2] - caster_pos[2])
            .to_degrees();

        // Slash ribbon sweeps directly across the target at exact strike contact!
        // Escalates dramatically across 3-hit combos: low rising -> reverse diagonal -> aerial vertical cleave + crack!
        if let TravelStyle::SlashRibbon { slash_style, duration } = tuned.travel {
            let (roll, pitch, combo_boost) = match strike_index % 3 {
                0 => (-32.0, 16.0, 1.00f32),
                1 => (34.0, -12.0, 1.22),
                _ => (0.0, 38.0, 1.50),
            };
            self.push_stage(VfxStageInstance {
                phase: VfxPhaseKind::Impact,
                asset_id: format!("__vfx_fx__:slash:{slash_style}"),
                start_pos: [target_pos[0], 0.68, target_pos[2]],
                end_pos: [target_pos[0], 0.68, target_pos[2]],
                arc_height: 0.0,
                yaw_deg: yaw_to_target + (strike_index as f32) * 32.0,
                pitch_deg: pitch,
                roll_deg: roll,
                scale_start: 0.92 * combo_boost,
                scale_end: 1.34 * combo_boost,
                primary_color: tuned.primary_color,
                secondary_color: tuned.secondary_color,
                intensity: (1.42 + (strike_index as f32) * 0.16) * glow_mult,
                vfx_param: 0.0,
                delay_sec: 0.0,
                elapsed_sec: 0.0,
                duration_sec: duration.clamp(0.18, 0.36),
                is_synthetic: true,
            });
            if strike_index >= 2 {
                self.push_stage(VfxStageInstance {
                    phase: VfxPhaseKind::Afterglow,
                    asset_id: "__vfx_fx__:circle:crack_phys".to_string(),
                    start_pos: [target_pos[0], 0.025, target_pos[2]],
                    end_pos: [target_pos[0], 0.025, target_pos[2]],
                    arc_height: 0.0, yaw_deg: yaw_to_target, pitch_deg: 0.0, roll_deg: 0.0,
                    scale_start: 0.72, scale_end: 1.32,
                    primary_color: tuned.primary_color, secondary_color: tuned.secondary_color,
                    intensity: 1.30 * glow_mult, vfx_param: 0.0,
                    delay_sec: 0.0, elapsed_sec: 0.0, duration_sec: 0.78, is_synthetic: true,
                });
            }
        }

        // Core 3D VFX asset at target impact point
        if catalog.has_visual(core_vfx_id) {
            self.push_stage(VfxStageInstance {
                phase: VfxPhaseKind::Impact,
                asset_id: core_vfx_id.to_string(),
                start_pos: [target_pos[0], 0.36, target_pos[2]],
                end_pos: [target_pos[0], 0.36, target_pos[2]],
                arc_height: 0.0,
                yaw_deg: (strike_index as f32) * 48.0,
                pitch_deg: 0.0,
                roll_deg: 0.0,
                scale_start: tuned.impact_scale * 0.85 * hit_scale_boost,
                scale_end: tuned.impact_scale * 1.12 * hit_scale_boost,
                primary_color: tuned.primary_color,
                secondary_color: tuned.secondary_color,
                intensity: 1.25 * glow_mult,
                vfx_param: 0.0,
                delay_sec: 0.0,
                elapsed_sec: 0.0,
                duration_sec: tuned.impact_duration,
                is_synthetic: false,
            });
        }

        // GPU burst particles at exact impact
        self.push_stage(VfxStageInstance {
            phase: VfxPhaseKind::Impact,
            asset_id: format!("__vfx_fx__:burst:{}", tuned.impact_burst_mode),
            start_pos: [target_pos[0], 0.42, target_pos[2]],
            end_pos: [target_pos[0], 0.42, target_pos[2]],
            arc_height: 0.0,
            yaw_deg: (target_index as f32) * 53.0 + (strike_index as f32) * 71.0,
            pitch_deg: 0.0,
            roll_deg: 0.0,
            scale_start: 1.05 * hit_scale_boost * (0.75 + 0.25 * density_param),
            scale_end: 1.05 * hit_scale_boost * (0.75 + 0.25 * density_param),
            primary_color: tuned.primary_color,
            secondary_color: tuned.secondary_color,
            intensity: 1.28 * glow_mult,
            vfx_param: density_param,
            delay_sec: 0.0,
            elapsed_sec: 0.0,
            duration_sec: (tuned.impact_duration * 0.88).max(0.36),
            is_synthetic: true,
        });

        // Optional Fresnel barrier / seal dome on first strike per target
        if strike_index == 0 {
            if let Some(bstyle) = tuned.impact_barrier_style {
                self.push_stage(VfxStageInstance {
                    phase: VfxPhaseKind::Impact,
                    asset_id: format!("__vfx_fx__:barrier:{bstyle}"),
                    start_pos: [target_pos[0], 0.55, target_pos[2]],
                    end_pos: [target_pos[0], 0.55, target_pos[2]],
                    arc_height: 0.0,
                    yaw_deg: 0.0,
                    pitch_deg: 0.0,
                    roll_deg: 0.0,
                    scale_start: 0.72,
                    scale_end: 1.12,
                    primary_color: tuned.primary_color,
                    secondary_color: tuned.secondary_color,
                    intensity: 1.22 * glow_mult,
                    vfx_param: 0.45,
                    delay_sec: 0.0,
                    elapsed_sec: 0.0,
                    duration_sec: tuned.impact_duration + 0.12,
                    is_synthetic: true,
                });
            }
        }
    }

    /// Crisp, lightweight single-blade slash arc for basic melee attacks (replaces `vfx_triple_slash` misuse).
    pub fn spawn_basic_attack_slash(
        &mut self,
        caster_pos: [f32; 3],
        target_pos: [f32; 3],
        primary_color: [f32; 3],
        secondary_color: [f32; 3],
    ) {
        let yaw_to_target = (target_pos[0] - caster_pos[0]).atan2(target_pos[2] - caster_pos[2]).to_degrees();
        self.push_stage(VfxStageInstance {
            phase: VfxPhaseKind::Impact, asset_id: "__vfx_fx__:slash:sword".to_string(),
            start_pos: [target_pos[0], 0.64, target_pos[2]], end_pos: [target_pos[0], 0.64, target_pos[2]],
            arc_height: 0.0, yaw_deg: yaw_to_target, pitch_deg: 12.0, roll_deg: -24.0,
            scale_start: 0.80, scale_end: 1.06, primary_color, secondary_color, intensity: 1.24,
            vfx_param: 0.0, delay_sec: 0.0, elapsed_sec: 0.0, duration_sec: 0.22, is_synthetic: true,
        });
    }

    /// Phase 4 (`Recovery`): spawn smoothly dissolving ground afterglow residue decals at targets.
    pub fn spawn_phase_afterglow(
        &mut self,
        recipe: &SkillVfxRecipe,
        fallback_vfx_asset_id: &str,
        target_positions: &[[f32; 3]],
        catalog: &AssetCatalog,
    ) {
        let core_vfx_id = recipe.impact_vfx_asset.unwrap_or(fallback_vfx_asset_id);
        let motion_spec = resolve_blueprint_motion_spec(catalog, core_vfx_id);
        let tuned = motion_spec
            .as_ref()
            .map(|s| apply_motion_spec_to_recipe(recipe, s))
            .unwrap_or_else(|| recipe.clone());
        let glow_mult = motion_spec.as_ref().map(|s| s.glow_intensity).unwrap_or(1.0);

        if let Some((aft_mode, aft_dur, aft_scale)) = tuned.afterglow {
            for (t_idx, &tgt) in target_positions.iter().enumerate() {
                self.push_stage(VfxStageInstance {
                    phase: VfxPhaseKind::Afterglow,
                    asset_id: format!("__vfx_fx__:circle:{aft_mode}"),
                    start_pos: [tgt[0], 0.022, tgt[2]],
                    end_pos: [tgt[0], 0.022, tgt[2]],
                    arc_height: 0.0,
                    yaw_deg: (t_idx as f32) * 37.0,
                    pitch_deg: 0.0,
                    roll_deg: 0.0,
                    scale_start: aft_scale * 0.78,
                    scale_end: aft_scale * 1.16,
                    primary_color: tuned.primary_color,
                    secondary_color: tuned.secondary_color,
                    intensity: 1.05 * glow_mult,
                    vfx_param: 0.0,
                    delay_sec: 0.0,
                    elapsed_sec: 0.0,
                    duration_sec: aft_dur,
                    is_synthetic: true,
                });
            }
        }
    }
}
