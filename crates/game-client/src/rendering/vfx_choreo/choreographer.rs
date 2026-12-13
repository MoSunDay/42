//! Bounded 4-stage battle VFX choreography runtime (`SkillVfxChoreographer`).

use game_data::SkillKind;

use crate::catalog::AssetCatalog;
use crate::render_core::SceneDrawRequest;

use super::recipes::{recipe_for_artifact, recipe_for_skill};
use super::types::{PhaseActivityCounts, VfxPhaseKind, VfxStageInstance, MAX_ACTIVE_STAGES};

/// Bounded 4-stage battle VFX choreography runtime owned by `BattleClientState`.
#[derive(Debug, Default)]
pub struct SkillVfxChoreographer {
    stages: Vec<VfxStageInstance>,
    total_spawned: u64,
    dropped_due_to_cap: u64,
}

impl SkillVfxChoreographer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.stages.clear();
    }

    pub fn active_stage_count(&self) -> usize {
        self.stages.len()
    }

    pub fn is_active(&self) -> bool {
        !self.stages.is_empty()
    }

    pub fn total_spawned(&self) -> u64 {
        self.total_spawned
    }

    pub fn dropped_due_to_cap(&self) -> u64 {
        self.dropped_due_to_cap
    }

    pub fn active_phase_counts(&self) -> PhaseActivityCounts {
        let mut counts = PhaseActivityCounts::default();
        for s in &self.stages {
            if !s.is_started() {
                continue;
            }
            match s.phase {
                VfxPhaseKind::Anticipation => counts.anticipation += 1,
                VfxPhaseKind::Travel => counts.travel += 1,
                VfxPhaseKind::Impact => counts.impact += 1,
                VfxPhaseKind::Afterglow => counts.afterglow += 1,
            }
        }
        counts
    }

    pub(super) fn push_stage(&mut self, inst: VfxStageInstance) {
        if self.stages.len() >= MAX_ACTIVE_STAGES {
            // Reclaim oldest Afterglow first; otherwise drop oldest to guarantee strict pool cap.
            if let Some(idx) = self
                .stages
                .iter()
                .position(|s| s.phase == VfxPhaseKind::Afterglow)
            {
                self.stages.swap_remove(idx);
            } else {
                self.stages.remove(0);
            }
            self.dropped_due_to_cap += 1;
        }
        self.stages.push(inst);
        self.total_spawned += 1;
    }

    /// Push a bespoke synthetic stage (medicine orbs, defender shimmer, protector tether, recall shaft).
    pub fn spawn_custom_stage(&mut self, inst: VfxStageInstance) {
        self.push_stage(inst);
    }

    /// Spawn a complete 4-stage skill choreography (`Anticipation -> Travel -> Impact -> Afterglow`)
    /// supporting multi-target staggered AOE cascades and multi-hit combo strikes.
    pub fn spawn_skill_choreography(
        &mut self,
        skill_id: &str,
        vfx_asset_id: &str,
        kind: SkillKind,
        caster_pos: [f32; 3],
        target_positions: &[[f32; 3]],
        catalog: &AssetCatalog,
    ) {
        let recipe = recipe_for_skill(skill_id, vfx_asset_id, kind);
        self.spawn_from_recipe(&recipe, vfx_asset_id, caster_pos, target_positions, catalog);
    }

    /// Spawn a smooth dissipation burst when statuses are cleansed or a unit falls.
    pub fn spawn_dissipation_burst(&mut self, world_pos: [f32; 3], is_cleanse: bool) {
        let (mode, pri, sec) = if is_cleanse {
            ("petals", [0.34, 0.96, 0.88], [0.95, 1.0, 0.96])
        } else {
            ("shards", [0.68, 0.72, 0.86], [0.40, 0.45, 0.62])
        };
        self.push_stage(VfxStageInstance {
            phase: VfxPhaseKind::Afterglow,
            asset_id: format!("__vfx_fx__:burst:{mode}"),
            start_pos: [world_pos[0], 0.55, world_pos[2]],
            end_pos: [world_pos[0], 0.55, world_pos[2]],
            arc_height: 0.0,
            yaw_deg: 0.0,
            pitch_deg: 0.0,
            roll_deg: 0.0,
            scale_start: 1.0,
            scale_end: 1.15,
            primary_color: pri,
            secondary_color: sec,
            intensity: 1.15,
            vfx_param: 0.0,
            delay_sec: 0.0,
            elapsed_sec: 0.0,
            duration_sec: 0.42,
            is_synthetic: true,
        });
    }

    /// Spawn a golden charge-burn dissipation spark ring when a PVP artifact consumes 1 charge.
    pub fn spawn_pvp_charge_burn_sparks(&mut self, world_pos: [f32; 3]) {
        self.push_stage(VfxStageInstance {
            phase: VfxPhaseKind::Afterglow,
            asset_id: "__vfx_fx__:burst:sparks".to_string(),
            start_pos: world_pos,
            end_pos: world_pos,
            arc_height: 0.0,
            yaw_deg: 0.0,
            pitch_deg: 0.0,
            roll_deg: 0.0,
            scale_start: 1.15,
            scale_end: 1.25,
            primary_color: [1.0, 0.74, 0.20],
            secondary_color: [1.0, 0.34, 0.24],
            intensity: 1.38,
            vfx_param: 0.0,
            delay_sec: 0.0,
            elapsed_sec: 0.0,
            duration_sec: 0.48,
            is_synthetic: true,
        });
    }

    /// Spawn a complete 4-stage artifact cast choreography.
    pub fn spawn_artifact_choreography(
        &mut self,
        artifact_id: &str,
        vfx_asset_id: &str,
        caster_pos: [f32; 3],
        target_positions: &[[f32; 3]],
        catalog: &AssetCatalog,
    ) {
        let recipe = recipe_for_artifact(artifact_id);
        self.spawn_from_recipe(&recipe, vfx_asset_id, caster_pos, target_positions, catalog);
    }

    /// Spawn an immediate impact burst + shockwave ring when a hit / crit / magic combo / shield absorb lands.
    pub fn spawn_hit_feedback_burst(
        &mut self,
        world_pos: [f32; 3],
        is_crit: bool,
        is_magic_combo: bool,
        shield_absorbed: u32,
    ) {
        let (burst_mode, pri, sec, scale, intensity) = if is_crit {
            ("sparks", [1.0, 0.82, 0.24], [1.0, 0.36, 0.14], 1.38, 1.45)
        } else if is_magic_combo {
            ("thunder", [0.64, 0.44, 1.0], [0.52, 0.94, 1.0], 1.24, 1.35)
        } else {
            ("sparks", [1.0, 0.90, 0.62], [1.0, 0.62, 0.28], 0.92, 1.05)
        };
        self.push_stage(VfxStageInstance {
            phase: VfxPhaseKind::Impact,
            asset_id: format!("__vfx_fx__:burst:{burst_mode}"),
            start_pos: [world_pos[0], 0.42, world_pos[2]],
            end_pos: [world_pos[0], 0.42, world_pos[2]],
            arc_height: 0.0,
            yaw_deg: 0.0,
            pitch_deg: 0.0,
            roll_deg: 0.0,
            scale_start: scale,
            scale_end: scale,
            primary_color: pri,
            secondary_color: sec,
            intensity,
            vfx_param: 0.0,
            delay_sec: 0.0,
            elapsed_sec: 0.0,
            duration_sec: if is_crit { 0.52 } else { 0.36 },
            is_synthetic: true,
        });
        if is_crit {
            self.push_stage(VfxStageInstance {
                phase: VfxPhaseKind::Afterglow,
                asset_id: "__vfx_fx__:circle:sword".to_string(),
                start_pos: [world_pos[0], 0.028, world_pos[2]],
                end_pos: [world_pos[0], 0.028, world_pos[2]],
                arc_height: 0.0,
                yaw_deg: 0.0,
                pitch_deg: 0.0,
                roll_deg: 0.0,
                scale_start: 0.55,
                scale_end: 1.55,
                primary_color: [1.0, 0.78, 0.22],
                secondary_color: [1.0, 0.98, 0.86],
                intensity: 1.35,
                vfx_param: 0.0,
                delay_sec: 0.0,
                elapsed_sec: 0.0,
                duration_sec: 0.44,
                is_synthetic: true,
            });
        }
        if shield_absorbed > 0 {
            self.push_stage(VfxStageInstance {
                phase: VfxPhaseKind::Impact,
                asset_id: "__vfx_fx__:barrier:dome".to_string(),
                start_pos: [world_pos[0], 0.52, world_pos[2]],
                end_pos: [world_pos[0], 0.52, world_pos[2]],
                arc_height: 0.0,
                yaw_deg: 0.0,
                pitch_deg: 0.0,
                roll_deg: 0.0,
                scale_start: 0.95,
                scale_end: 1.15,
                primary_color: [0.36, 0.86, 1.0],
                secondary_color: [1.0, 0.94, 0.56],
                intensity: 1.25,
                vfx_param: 1.0, // drives impact ripple wave in Shader 12!
                delay_sec: 0.0,
                elapsed_sec: 0.0,
                duration_sec: 0.46,
                is_synthetic: true,
            });
        }
    }

    /// Spawn a rising volumetric Fresnel spirit light pillar (heal / revive / summon / major artifact).
    pub fn spawn_volumetric_pillar(
        &mut self,
        world_pos: [f32; 3],
        variant: &str,
        primary_color: [f32; 3],
        secondary_color: [f32; 3],
        duration_sec: f32,
        scale: f32,
    ) {
        self.push_stage(VfxStageInstance {
            phase: VfxPhaseKind::Impact,
            asset_id: format!("__vfx_fx__:beam:{variant}"),
            start_pos: [world_pos[0], 1.15, world_pos[2]],
            end_pos: [world_pos[0], 1.32, world_pos[2]],
            arc_height: 0.0,
            yaw_deg: 0.0,
            pitch_deg: 0.0,
            roll_deg: 0.0,
            scale_start: scale * 0.78,
            scale_end: scale * 1.12,
            primary_color,
            secondary_color,
            intensity: 1.48,
            vfx_param: 0.0,
            delay_sec: 0.0,
            elapsed_sec: 0.0,
            duration_sec: duration_sec.clamp(0.30, 1.40),
            is_synthetic: true,
        });
    }

    /// Advance all active choreography timelines by `dt_sec` and reap completed stages.
    pub fn tick(&mut self, dt_sec: f32) {
        let dt = dt_sec.max(0.0);
        for s in &mut self.stages {
            if s.delay_sec > 0.0 {
                s.delay_sec -= dt;
                if s.delay_sec < 0.0 {
                    s.elapsed_sec += -s.delay_sec;
                    s.delay_sec = 0.0;
                }
            } else {
                s.elapsed_sec += dt;
            }
        }
        self.stages.retain(|s| !s.is_finished());
    }

    /// Append draw requests for every currently visible choreography stage.
    pub fn append_draws(&self, catalog: &AssetCatalog, out: &mut Vec<SceneDrawRequest>) {
        for s in &self.stages {
            if !s.is_started() {
                continue;
            }
            if !s.is_synthetic && !catalog.has_visual(&s.asset_id) {
                continue;
            }
            let u = s.normalized_progress();
            let pos = s.current_world_pos();
            let scale = s.current_scale();
            // 45ms branched lightning seed jitter cycling (8 pre-compiled seeds, zero per-frame GPU alloc)
            let resolved_id = if s.asset_id == "__vfx_fx__:beam:lightning"
                || s.asset_id == "__vfx_fx__:beam:chain"
            {
                let seed = ((s.elapsed_sec / super::meshes::LIGHTNING_JITTER_INTERVAL_SEC) as u32)
                    % super::meshes::LIGHTNING_JITTER_SEEDS;
                format!("{}_s{seed}", s.asset_id)
            } else {
                s.asset_id.clone()
            };
            let mut req = SceneDrawRequest::new(resolved_id, pos);
            req.yaw_deg = s.yaw_deg;
            req.pitch_deg = s.pitch_deg;
            req.roll_deg = s.roll_deg;
            req.scale = scale;
            req.anim_name = if s.is_synthetic {
                None
            } else {
                Some("play".to_string())
            };
            req.time_sec = s.elapsed_sec;
            req.cast_shadow = false;
            req.vfx_progress = u.max(0.002);
            req.vfx_intensity = s.intensity;
            req.vfx_param = s.vfx_param;
            req.dye_tint = [
                s.primary_color[0],
                s.primary_color[1],
                s.primary_color[2],
                if s.is_synthetic { 0.85 } else { 0.25 },
            ];
            req.vfx_secondary_color = [
                s.secondary_color[0],
                s.secondary_color[1],
                s.secondary_color[2],
                1.0,
            ];
            out.push(req);
        }
    }
}
