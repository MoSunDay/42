//! Floating 3D projection of cast tactical artifacts (`ActiveArtifactManifestation`)
//! driven by the 6 physical motion archetypes (`Bell / Mirror / Vessel / Drum / OffensiveWeapon / BannerSealFan`).

use game_data::{ArtifactCategory, Grade};

use crate::catalog::AssetCatalog;
use crate::render_core::SceneDrawRequest;

use super::artifact_kinematics::{
    append_archetype_effect_draws, classify_artifact_archetype, sample_artifact_kinematics,
    ArtifactMotionArchetype, ArtifactPoseSample,
};

/// Floating 3D projection of a cast tactical artifact (`spec.asset_id`) hovering above the caster
/// or battlefield center axis with archetype-authentic physical trajectory, grade aura & PVP burn sparks.
#[derive(Debug, Clone)]
pub struct ActiveArtifactManifestation {
    pub artifact_id: String,
    pub asset_id: String,
    pub grade: Grade,
    pub is_major_tactic: bool,
    pub start_pos: [f32; 3],
    pub hover_pos: [f32; 3],
    pub target_pos: [f32; 3],
    pub target_yaw_deg: f32,
    pub elapsed_sec: f32,
    pub duration_sec: f32,
    pub pvp_charge_consumed: bool,
    pub burn_sparks_emitted: bool,
}

impl ActiveArtifactManifestation {
    pub fn new(
        artifact_id: impl Into<String>,
        asset_id: impl Into<String>,
        grade: Grade,
        category: ArtifactCategory,
        caster_pos: [f32; 3],
        primary_target_pos: Option<[f32; 3]>,
        pvp_charge_consumed: bool,
    ) -> Self {
        let is_major_tactic = matches!(category, ArtifactCategory::MajorTactic);
        let hover_pos = if is_major_tactic {
            [caster_pos[0] * 0.35, 2.15, caster_pos[2] * 0.35]
        } else {
            [caster_pos[0], 1.85, caster_pos[2]]
        };
        let target_pos = primary_target_pos.unwrap_or([caster_pos[0] * -0.4, 0.5, caster_pos[2] * -0.4]);
        let target_yaw_deg = if let Some(tp) = primary_target_pos {
            (tp[0] - caster_pos[0]).atan2(tp[2] - caster_pos[2]).to_degrees()
        } else {
            0.0
        };
        Self {
            artifact_id: artifact_id.into(),
            asset_id: asset_id.into(),
            grade,
            is_major_tactic,
            start_pos: [caster_pos[0], 0.95, caster_pos[2]],
            hover_pos,
            target_pos,
            target_yaw_deg,
            elapsed_sec: 0.0,
            duration_sec: if is_major_tactic { 0.95 } else { 0.78 },
            pvp_charge_consumed,
            burn_sparks_emitted: false,
        }
    }

    /// Lock manifestation lifetime to the active `BattleActionDirector` sequence duration
    /// so the 3D artifact remains aloft through Windup, Approach, ImpactBeats, and Recovery.
    pub fn with_duration(mut self, duration_sec: f32) -> Self {
        self.duration_sec = duration_sec.clamp(0.85, 2.60);
        self
    }

    pub fn archetype(&self) -> ArtifactMotionArchetype {
        classify_artifact_archetype(&self.artifact_id)
    }

    pub fn sample_pose(&self) -> ArtifactPoseSample {
        let u = (self.elapsed_sec / self.duration_sec.max(0.05)).clamp(0.0, 1.0);
        sample_artifact_kinematics(
            &self.artifact_id,
            self.start_pos,
            self.hover_pos,
            self.target_pos,
            self.target_yaw_deg,
            self.is_major_tactic,
            u,
        )
    }

    pub fn current_pos(&self) -> [f32; 3] {
        self.sample_pose().pos
    }

    pub fn append_draws(&self, catalog: &AssetCatalog, out: &mut Vec<SceneDrawRequest>) {
        if !catalog.has_visual(&self.asset_id) {
            return;
        }
        let u = (self.elapsed_sec / self.duration_sec.max(0.05)).clamp(0.0, 1.0);
        let scale_in = (u / 0.18).clamp(0.0, 1.0);
        let pose = self.sample_pose();

        // 1. Real 3D artifact model driven by its physical archetype kinematics (zero uniform 360° spin!)
        let mut req = SceneDrawRequest::new(&self.asset_id, pose.pos);
        req.yaw_deg = pose.yaw_deg;
        req.pitch_deg = pose.pitch_deg;
        req.roll_deg = pose.roll_deg;
        req.scale = pose.scale_uniform;
        req.scale_xyz = pose.scale_xyz;
        req.anim_name = Some("idle".to_string());
        req.time_sec = self.elapsed_sec;
        req.cast_shadow = false;
        req.grade_highlight = Some(self.grade);
        req.potential_ignited = self.grade == Grade::Jia || self.is_major_tactic;
        out.push(req);

        // 2. Archetype-specific companion VFX draws (sonic rings / mirror fan / waterfall / drumsticks / stamp)
        append_archetype_effect_draws(
            &self.artifact_id,
            &pose,
            self.target_pos,
            self.target_yaw_deg,
            self.grade,
            u,
            out,
        );

        // 3. Luminous backing sacred halo rotating behind/below the floating artifact
        let mut halo = SceneDrawRequest::new(
            if self.is_major_tactic { "__vfx_fx__:circle:lotus" } else { "__vfx_fx__:circle:bagua" },
            [pose.pos[0], (pose.pos[1] - 0.22).max(0.04), pose.pos[2]],
        );
        halo.yaw_deg = -u * 210.0;
        halo.scale = if self.is_major_tactic { 1.48 * scale_in } else { 1.02 * scale_in };
        halo.anim_name = None;
        halo.time_sec = self.elapsed_sec;
        halo.cast_shadow = false;
        halo.vfx_progress = u.max(0.002);
        halo.vfx_intensity = if self.grade == Grade::Jia { 1.42 } else { 1.18 };
        halo.dye_tint = match self.grade {
            Grade::Jia => [1.0, 0.80, 0.22, 0.88],
            Grade::Yi => [0.76, 0.44, 1.0, 0.86],
            Grade::Bing => [0.36, 0.78, 1.0, 0.84],
            Grade::Ding => [0.46, 0.90, 0.72, 0.80],
            Grade::Wu => [0.64, 0.68, 0.74, 0.74],
        };
        halo.vfx_secondary_color = [1.0, 0.96, 0.84, 1.0];
        out.push(halo);
    }
}
