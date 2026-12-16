//! `xianforge-core` — Zero-filesystem, WASM-compatible pure Rust procedural engine for 《仙盟斩道》.
//!
//! Provides declarative YAML/JSON parsing, parametric 3D->2.5D IR & FK skeletal animation builders,
//! procedural Guofeng 9-Slice UI texture generation, zero-sample physical-modeling audio DSP synthesis,
//! and 2.5D isometric walkability grid + BFS pathfinding.

#![allow(dead_code)]

pub mod audio;
pub mod baker;
pub mod builders;
pub mod core;
pub mod image;
pub mod maps_core;
pub mod material_graph;
pub mod mesh_graph;
pub mod skill_icons;
pub mod ui_blueprint;
pub mod ui_gen;
pub mod vfx_graph;

pub use crate::audio::{synthesize_audio_blueprint, AudioBuffer};
pub use crate::baker::{bake_asset_model, bake_asset_model_in_place, BakeConfig, BakedModelStats};
pub use crate::builders::actors::appearance_custom::{
    apply_hero_appearance_patch, compute_sculpted_head_radii, HeroAppearancePatch,
};
pub use crate::builders::compile_procedural_blueprint;
pub use crate::builders::paperdoll::{
    build_equipment_icon_by_id, build_equipment_icon_model,
    builtin_appearances, builtin_style_set, builtin_style_sets, compose_character_with_equipment,
    find_builtin_appearance, paperdoll_cache_key, resolve_builtin_appearance, tier_visual_profile,
    BuiltinAppearanceDef, BuiltinStyleSetMeta, HeroBodyMetrics, PaperDollPieceSpec, PaperDollSlot,
    PaperDollTier, PaperDollWeaponType, TierVisualProfile,
};
pub use crate::core::anim_events::{
    anim_event_to_value, anim_events_to_value, clip_duration_secs, default_events_for_clip,
    events_in_window, first_hit_frame_delay_secs, parse_anim_event, parse_anim_events, AnimEvent,
    AnimEventKind,
};
pub use crate::core::blueprint::resolve_blueprint_in_memory;
pub use crate::core::data::{parse_json, parse_yaml, Value};
pub use crate::core::ir::AssetModel;
pub use crate::core::motion_spec::{
    combat_motion_spec_to_value, default_motion_spec_for_vfx, eval_ease,
    parse_combat_motion_spec, AudioCueTrack, CombatMotionSpec, EaseCurve, HitReactionTier,
    ImpactFeelSpec, MotionStageSpec,
};
pub use crate::core::palette::{rarity_palette, RarityPalette};
pub use crate::core::quat::{slerp_euler_zyx_deg, Quat};
pub use crate::image::RgbaImage;
pub use crate::mesh_graph::{
    compile_mesh_graph_blueprint, compile_mesh_graph_with_variant, compile_mesh_graph_yaml,
};
pub use crate::material_graph::{
    bake_material_graph, parse_material_library_yaml, resolve_material_blueprint,
    validate_material_graph, BakedMaterialMaps, MaterialBakeCache, MaterialGraphBlueprint,
};
pub use crate::maps_core::{
    analyze_map_connectivity, biome_theme_for_map, load_all_biome_themes, parse_biome_theme_yaml,
    resolve_biome_theme, BiomeColorGrading, BiomeHorizon, BiomeLighting, BiomeScatterRule,
    BiomeTheme, BiomeWeather, BIOME_THEME_YAMLS, elevation_level_to_world_y, expected_stair_yaw, find_walkable_path,
    find_walkable_path_nearest, is_architectural_terrace_tile, stair_uphill_dir, terrain_spec,
    validate_world_portal_graph, MapAtmosphere, MapConnectivity, MapData, MapDecal, MapMarker,
    MapProp, MapRegion, TerrainSpec, TERRAIN_PALETTE,
};
pub use crate::skill_icons::{
    canonical_status_key, is_pet_skill_icon_id, pet_skill_visual_meta,
    render_pet_skill_icon_rgba, render_skill_icon_rgba, render_status_icon_rgba,
    PetSkillIconCategory, PetSkillIconTier, PetSkillIconTrigger, PetSkillVisualMeta,
    ALL_PET_SKILL_ICON_IDS, ALL_SKILL_AND_PASSIVE_ICON_IDS, ALL_STATUS_ICON_IDS,
};
pub use crate::ui_blueprint::{
    parse_ui_blueprint, parse_ui_blueprint_yaml, render_ui_blueprint, render_ui_blueprint_yaml, render_ui_blueprint_yaml_for_state,
    default_embedded_ui_tokens, parse_ui_skin_graph_yaml, parse_ui_tokens_yaml,
    render_ui_skin_graph, validate_ui_skin_graph, UiBlendMode, UiDesignTokens,
    UiInteractionState, UiLayer, UiMaterialToken, UiSkinGraph,
    scaffold_ui_blueprint_yaml, validate_ui_blueprint, RenderedUiAsset, UiAssetBlueprint,
    UiAssetKind, UiGlyphKind, UiOrnaments, UiPalette,
};
pub use crate::ui_gen::generate_xianmeng_ui_components;
pub use crate::vfx_graph::{
    compile_vfx_graph_to_model, parse_vfx_graph_blueprint, parse_vfx_graph_yaml,
    validate_vfx_graph, ColorRamp, ColorRampStop, KeyframeCurve, KeyframePoint, VfxAnchorSpace,
    VfxBlendMode, VfxEmitterSpec, VfxGraphBlueprint, VfxParticleShape, VfxPhaseTag, VfxTrack,
};
