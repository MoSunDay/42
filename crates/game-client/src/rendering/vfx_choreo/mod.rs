//! Modern 4-Stage Skill VFX Choreography Engine & Procedural GPU VFX Mesh Builders.
//!
//! Upgrades turn-based skill playback from single-point static mesh overlays to commercial-grade
//! 4-stage choreography (`Anticipation -> Travel -> Impact -> Afterglow`) powered by Pass 5
//! Additive Glow, ink-wash slash ribbons (`shader_id = 9`), Fresnel spirit barriers (`shader_id = 12`),
//! procedural ground magic circle decals (`shader_id = 13`), and single draw-call GPU instant burst
//! particles (`shader_id = 14`).

mod artifact_kinematics;
mod artifact_manifest;
mod choreo_phases;
mod choreo_spawn;
mod choreographer;
pub mod graph_player;
pub mod hit_spark_afterimage;
mod meshes;
mod pre_aim;
mod recipes;
mod ritual_vfx;
mod status_auras;
mod types;
pub mod vfx_particles;
pub mod weapon_trail;

pub use artifact_kinematics::{
    classify_artifact_archetype, sample_artifact_kinematics, ArtifactMotionArchetype,
    ArtifactPoseSample, ALL_24_ARTIFACT_IDS,
};
pub use artifact_manifest::ActiveArtifactManifestation;
pub use choreo_spawn::{apply_motion_spec_to_recipe, resolve_blueprint_motion_spec};
pub use choreographer::SkillVfxChoreographer;
pub use graph_player::{resolve_track_anchor, VfxGraphFrameOutput, VfxGraphPlayInstance, VfxGraphPlayer, MAX_ACTIVE_GRAPH_INSTANCES};
pub use hit_spark_afterimage::{
    DashAfterimage, GroundDecalKind, GroundImpactDecal, HitSparkCross, ImpactSparkAndAfterimageManager, GROUND_DECAL_DURATION_SEC,
    AFTERIMAGE_CAPTURE_INTERVAL_SEC, HIT_SPARK_DURATION_SEC, MAX_AFTERIMAGES_PER_UNIT,
};
pub use meshes::{
    build_world_branched_lightning_mesh, compile_synthetic_vfx_mesh,
    LIGHTNING_JITTER_INTERVAL_SEC, LIGHTNING_JITTER_SEEDS,
};
pub use pre_aim::{append_pre_aim_3d_draws, PreAimPreview, PreAimTheme};
pub use recipes::{recipe_for_artifact, recipe_for_skill, ALL_14_PET_CORE_SKILLS};
pub use ritual_vfx::ALL_NON_ATTACK_RITUAL_SKILLS;
pub use status_auras::{
    append_persistent_status_auras_for_unit, append_persistent_status_auras_with_focus, status_aura_spec, ALL_36_STATUS_AURA_KEYS,
};
pub use types::{
    PhaseActivityCounts, SchoolVfxTheme, SkillVfxRecipe, StatusAuraSpec, StatusAuraTier,
    TravelStyle, VfxPhaseKind, VfxStageInstance, MAX_ACTIVE_STAGES, SHADER_FRESNEL_BARRIER,
    SHADER_MAGIC_CIRCLE, SHADER_SLASH_RIBBON, SHADER_VFX_BURST, SHADER_VFX_CORE,
};
pub use vfx_particles::{
    DirectedParticlePool, ParticleEmitParams, ParticleEmitterShape, DYNAMIC_PARTICLES_ASSET_ID,
    MAX_PARTICLES,
};
pub use weapon_trail::{
    catmull_rom, infer_weapon_bone_and_span, sample_weapon_guard_tip_world, WeaponRibbonTrail,
    WeaponTrailManager, WeaponTrailSample, DYNAMIC_TRAIL_PREFIX, MAX_TRAIL_SAMPLES,
};
