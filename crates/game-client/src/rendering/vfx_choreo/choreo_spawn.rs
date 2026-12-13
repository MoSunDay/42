//! Recipe-driven 4-stage timeline spawning (`Anticipation -> Travel -> Impact -> Afterglow`).

use xianforge_core::{parse_combat_motion_spec, CombatMotionSpec};

use crate::catalog::AssetCatalog;

use super::choreographer::SkillVfxChoreographer;
use super::types::{SkillVfxRecipe, TravelStyle, VfxPhaseKind, VfxStageInstance};

/// Resolve optional declarative [`CombatMotionSpec`] overrides from a VFX blueprint in the catalog.
pub fn resolve_blueprint_motion_spec(catalog: &AssetCatalog, vfx_asset_id: &str) -> Option<CombatMotionSpec> {
    let bp = catalog.resolve_visual(vfx_asset_id).ok()?;
    parse_combat_motion_spec(&bp).ok()
}

/// Apply [`CombatMotionSpec`] tuning overrides (`scale`, `glow_intensity`, `duration`) onto a recipe.
pub fn apply_motion_spec_to_recipe(recipe: &SkillVfxRecipe, spec: &CombatMotionSpec) -> SkillVfxRecipe {
    let mut out = recipe.clone();
    out.impact_scale = (out.impact_scale * spec.scale).clamp(0.35, 3.0);
    if spec.explicit_duration {
        let base_dur = out.impact_duration.max(0.20);
        let ratio = (spec.duration_sec / 0.85).clamp(0.45, 2.2);
        out.impact_duration = (base_dur * ratio).clamp(0.22, 2.2);
    }
    if let Some((mode, dur, sc)) = out.cast_circle {
        out.cast_circle = Some((mode, dur, (sc * spec.scale).clamp(0.4, 3.0)));
    }
    if let Some((mode, dur, sc)) = out.afterglow {
        out.afterglow = Some((mode, dur, (sc * spec.scale).clamp(0.4, 3.0)));
    }
    out
}

impl SkillVfxChoreographer {
    pub fn spawn_from_recipe(
        &mut self,
        recipe: &SkillVfxRecipe,
        fallback_vfx_asset_id: &str,
        caster_pos: [f32; 3],
        target_positions: &[[f32; 3]],
        catalog: &AssetCatalog,
    ) {
        let core_vfx_id = recipe.impact_vfx_asset.unwrap_or(fallback_vfx_asset_id);
        let motion_spec = resolve_blueprint_motion_spec(catalog, core_vfx_id);
        let tuned_recipe = motion_spec
            .as_ref()
            .map(|spec| apply_motion_spec_to_recipe(recipe, spec))
            .unwrap_or_else(|| recipe.clone());
        let recipe = &tuned_recipe;
        let glow_mult = motion_spec.as_ref().map(|s| s.glow_intensity).unwrap_or(1.0);
        let density_param = motion_spec.as_ref().map(|s| s.particle_density).unwrap_or(1.0);

        let targets: Vec<[f32; 3]> = if target_positions.is_empty() {
            vec![caster_pos]
        } else {
            target_positions.to_vec()
        };

        // Phase 1: Anticipation (Ground Magic Circle at caster)
        if let Some((circle_mode, dur, scale)) = recipe.cast_circle {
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
                primary_color: recipe.primary_color,
                secondary_color: recipe.secondary_color,
                intensity: 1.25 * glow_mult,
                vfx_param: 0.0,
                delay_sec: 0.0,
                elapsed_sec: 0.0,
                duration_sec: dur,
                is_synthetic: true,
            });
        }

        let hits = recipe.hit_count.max(1);
        let has_core_asset = catalog.has_visual(core_vfx_id);

        for (t_idx, &tgt) in targets.iter().enumerate() {
            let target_delay = (t_idx as f32) * recipe.aoe_stagger_sec;
            let dx = tgt[0] - caster_pos[0];
            let dz = tgt[2] - caster_pos[2];
            let yaw_to_target = dx.atan2(dz).to_degrees();

            for h_idx in 0..hits {
                let hit_delay = target_delay + (h_idx as f32) * recipe.hit_stagger_sec;
                let hit_scale_boost = 1.0 + (h_idx as f32) * 0.14;

                // Phase 2: Travel (Projectile / Slash Ribbon / SkyDrop / ChainLink / WaveSweep)
                let impact_delay = match recipe.travel {
                    TravelStyle::None => hit_delay + 0.08,
                    TravelStyle::Projectile { orb_style, arc_height, duration } => {
                        self.push_stage(VfxStageInstance {
                            phase: VfxPhaseKind::Travel,
                            asset_id: format!("__vfx_fx__:orb:{orb_style}"),
                            start_pos: [caster_pos[0], 0.85, caster_pos[2]],
                            end_pos: [tgt[0], 0.68, tgt[2]],
                            arc_height,
                            yaw_deg: yaw_to_target,
                            pitch_deg: 0.0,
                            roll_deg: 0.0,
                            scale_start: 0.85 * hit_scale_boost,
                            scale_end: 1.15 * hit_scale_boost,
                            primary_color: recipe.primary_color,
                            secondary_color: recipe.secondary_color,
                            intensity: 1.35,
                            vfx_param: 0.0,
                            delay_sec: hit_delay + 0.05,
                            elapsed_sec: 0.0,
                            duration_sec: duration,
                            is_synthetic: true,
                        });
                        hit_delay + 0.05 + duration * 0.82
                    }
                    TravelStyle::SlashRibbon { slash_style, duration } => {
                        let roll = match h_idx % 3 {
                            0 => -24.0,
                            1 => 28.0,
                            _ => 0.0,
                        };
                        let pitch = match h_idx % 3 {
                            0 => 14.0,
                            1 => -12.0,
                            _ => 22.0,
                        };
                        self.push_stage(VfxStageInstance {
                            phase: VfxPhaseKind::Travel,
                            asset_id: format!("__vfx_fx__:slash:{slash_style}"),
                            start_pos: [tgt[0], 0.68, tgt[2]],
                            end_pos: [tgt[0], 0.68, tgt[2]],
                            arc_height: 0.0,
                            yaw_deg: yaw_to_target + (h_idx as f32) * 35.0,
                            pitch_deg: pitch,
                            roll_deg: roll,
                            scale_start: 0.92 * hit_scale_boost,
                            scale_end: 1.30 * hit_scale_boost,
                            primary_color: recipe.primary_color,
                            secondary_color: recipe.secondary_color,
                            intensity: 1.40,
                            vfx_param: 0.0,
                            delay_sec: hit_delay + 0.04,
                            elapsed_sec: 0.0,
                            duration_sec: duration,
                            is_synthetic: true,
                        });
                        hit_delay + 0.04 + duration * 0.50
                    }
                    TravelStyle::SkyDrop { beam_style, duration } => {
                        self.push_stage(VfxStageInstance {
                            phase: VfxPhaseKind::Travel,
                            asset_id: format!("__vfx_fx__:beam:{beam_style}"),
                            start_pos: [tgt[0], 1.55, tgt[2]],
                            end_pos: [tgt[0], 0.06, tgt[2]],
                            arc_height: 0.0,
                            yaw_deg: (t_idx as f32) * 42.0,
                            pitch_deg: 0.0,
                            roll_deg: 0.0,
                            scale_start: 1.0 * hit_scale_boost,
                            scale_end: 1.18 * hit_scale_boost,
                            primary_color: recipe.primary_color,
                            secondary_color: recipe.secondary_color,
                            intensity: 1.42,
                            vfx_param: 0.0,
                            delay_sec: hit_delay + 0.06,
                            elapsed_sec: 0.0,
                            duration_sec: duration,
                            is_synthetic: true,
                        });
                        hit_delay + 0.06 + duration * 0.65
                    }
                    TravelStyle::ChainLink { beam_style, duration } => {
                        let origin = if t_idx == 0 { caster_pos } else { targets[t_idx - 1] };
                        let mid = [
                            (origin[0] + tgt[0]) * 0.5,
                            0.72,
                            (origin[2] + tgt[2]) * 0.5,
                        ];
                        let seg_yaw = (tgt[0] - origin[0]).atan2(tgt[2] - origin[2]).to_degrees();
                        let dist = ((tgt[0] - origin[0]).powi(2) + (tgt[2] - origin[2]).powi(2)).sqrt().clamp(0.8, 4.5);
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
                            intensity: 1.40,
                            vfx_param: 0.0,
                            delay_sec: hit_delay + 0.04,
                            elapsed_sec: 0.0,
                            duration_sec: duration,
                            is_synthetic: true,
                        });
                        hit_delay + 0.04 + duration * 0.58
                    }
                    TravelStyle::WaveSweep { slash_style, duration } => {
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
                            intensity: 1.38,
                            vfx_param: 0.0,
                            delay_sec: hit_delay + 0.04,
                            elapsed_sec: 0.0,
                            duration_sec: duration,
                            is_synthetic: true,
                        });
                        hit_delay + 0.04 + duration * 0.74
                    }
                };

                // Phase 3a: Impact Core 3D VFX Model (from xianforge catalog)
                if has_core_asset {
                    self.push_stage(VfxStageInstance {
                        phase: VfxPhaseKind::Impact,
                        asset_id: core_vfx_id.to_string(),
                        start_pos: [tgt[0], 0.36, tgt[2]],
                        end_pos: [tgt[0], 0.36, tgt[2]],
                        arc_height: 0.0,
                        yaw_deg: (h_idx as f32) * 48.0,
                        pitch_deg: 0.0,
                        roll_deg: 0.0,
                        scale_start: recipe.impact_scale * 0.85 * hit_scale_boost,
                        scale_end: recipe.impact_scale * 1.12 * hit_scale_boost,
                        primary_color: recipe.primary_color,
                        secondary_color: recipe.secondary_color,
                        intensity: 1.25 * glow_mult,
                        vfx_param: 0.0,
                        delay_sec: impact_delay,
                        elapsed_sec: 0.0,
                        duration_sec: recipe.impact_duration,
                        is_synthetic: false,
                    });
                }

                // Phase 3b: Impact GPU Burst Particles (48 particles in 1 draw call!)
                self.push_stage(VfxStageInstance {
                    phase: VfxPhaseKind::Impact,
                    asset_id: format!("__vfx_fx__:burst:{}", recipe.impact_burst_mode),
                    start_pos: [tgt[0], 0.42, tgt[2]],
                    end_pos: [tgt[0], 0.42, tgt[2]],
                    arc_height: 0.0,
                    yaw_deg: (t_idx as f32) * 53.0 + (h_idx as f32) * 71.0,
                    pitch_deg: 0.0,
                    roll_deg: 0.0,
                    scale_start: 1.05 * hit_scale_boost * (0.75 + 0.25 * density_param),
                    scale_end: 1.05 * hit_scale_boost * (0.75 + 0.25 * density_param),
                    primary_color: recipe.primary_color,
                    secondary_color: recipe.secondary_color,
                    intensity: 1.28 * glow_mult,
                    vfx_param: density_param,
                    delay_sec: impact_delay,
                    elapsed_sec: 0.0,
                    duration_sec: (recipe.impact_duration * 0.88).max(0.36),
                    is_synthetic: true,
                });

                // Phase 3c: Optional Fresnel Spirit Barrier / Seal Dome
                if h_idx == 0 {
                    if let Some(bstyle) = recipe.impact_barrier_style {
                        self.push_stage(VfxStageInstance {
                            phase: VfxPhaseKind::Impact,
                            asset_id: format!("__vfx_fx__:barrier:{bstyle}"),
                            start_pos: [tgt[0], 0.55, tgt[2]],
                            end_pos: [tgt[0], 0.55, tgt[2]],
                            arc_height: 0.0,
                            yaw_deg: 0.0,
                            pitch_deg: 0.0,
                            roll_deg: 0.0,
                            scale_start: 0.72,
                            scale_end: 1.12,
                            primary_color: recipe.primary_color,
                            secondary_color: recipe.secondary_color,
                            intensity: 1.22,
                            vfx_param: 0.45,
                            delay_sec: impact_delay,
                            elapsed_sec: 0.0,
                            duration_sec: recipe.impact_duration + 0.12,
                            is_synthetic: true,
                        });
                    }
                }

                // Phase 4: Afterglow Ground Residue Decal (spawn once per target on final hit)
                if h_idx + 1 == hits {
                    if let Some((aft_mode, aft_dur, aft_scale)) = recipe.afterglow {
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
                            primary_color: recipe.primary_color,
                            secondary_color: recipe.secondary_color,
                            intensity: 1.05,
                            vfx_param: 0.0,
                            delay_sec: impact_delay + 0.05,
                            elapsed_sec: 0.0,
                            duration_sec: aft_dur,
                            is_synthetic: true,
                        });
                    }
                }
            }
        }
    }
}
