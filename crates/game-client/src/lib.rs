//! Native & `wasm32-unknown-unknown` pure Rust client core for 《仙盟斩道》.
//!
//! Zero-huge-image procedural architecture:
//! - [`catalog`]: 130 embedded pure-text YAML/JSON blueprints (`94.4 KiB`, zero PNG/WAV).
//! - [`render_core`]: 2.5D Guofeng WGSL shader, orthographic isometric camera, GPU FK bone palettes.
//! - [`atlas`]: On-demand procedural Guofeng 9-Slice UI & 128px quality-framed icon Texture Atlas.
//! - [`audio_engine`]: Zero-WAV physical-modeling Guofeng BGM/SFX synthesis & real-time PCM mixer.
//! - [`gpu`]: Cross-platform `wgpu 30` 4-pass 2.5D renderer (Native Vulkan/Metal/DX12 + WASM WebGPU/WebGL2).
//! - [`platform`]: Native vs Browser WASM adapters (WebGPU/WebGL2 fallback, `/ws` binary frames, audio unlock & single-file blueprint bundle).

pub mod assets;
pub mod battle_scene;
pub mod gpu;
pub mod platform;
pub mod rendering;
pub mod scene_layout;
pub mod ui;
pub mod world_scene;

pub use assets::{audio_engine, audio_runtime, catalog};
pub use rendering::{
    anim_additive, anim_blend, atlas, battle_camera, camera_kinematics, facial_expr, lighting,
    map_renderer,
    paperdoll_cache, render_core, screen_fx, spring_bone, vfx_choreo,
};
pub use ui::{
    bag_panel, daily_checklist, egui_host, growth_panel, growth_xianequip, item_icon_cache, item_workbench_host,
    market_tryon, party_panel, pet_workbench, social_panel, ui_auth_creator, ui_bag, ui_battle,
    ui_chat_links, ui_face_sculptor, ui_growth, life_state, life_workbench, ui_item_tooltip, ui_life_hud, ui_life_profession_modal, ui_party_formation,
    ui_pet_workbench, ui_sect_hall, ui_social, ui_theme, ui_world, ui_world_chat, ui_world_hud,
};

pub use anim_additive::{
    apply_additive_overlay, ActiveAdditiveChannel, AdditiveBoneMask, AdditivePoseOverlay,
};
pub use anim_blend::{
    evaluate_blended_bone_palette, resolve_unit_base_anim, AnimBlendRequest, UnitAnimStateMachine,
};
pub use atlas::{render_procedural_icon, AtlasRegion, ProceduralAtlas};
#[cfg(not(target_arch = "wasm32"))]
pub use audio_engine::AudioSynthWorker;
pub use audio_engine::{ProceduralAudioEngine, AUDIO_SAMPLE_RATE, MAX_SFX_VOICES};
pub use audio_runtime::{
    audio_blueprint_variants, build_audio_variants_map, collect_battle_prewarm_manifest,
    compute_playback_rate_jitter, db_to_linear, is_duck_trigger_sfx, resident_embedded_catalog,
    resident_embedded_catalog_load_count, synthesize_cached_interleaved_pcm, AudioPrewarmEntry,
    BattleSfxCue, BgmDuckEnvelope, SfxDispatchDecision, SfxDispatchGuard, BGM_DUCK_ATTACK_SEC,
    BGM_DUCK_DB, BGM_DUCK_RELEASE_SEC, BGM_DUCK_TARGET_GAIN, MAX_SFX_EVENTS_PER_FRAME,
    SFX_DEDUP_WINDOW_MS, SFX_PLAYBACK_RATE_JITTER,
};
pub use battle_camera::{
    BattleCameraRig, CameraMotionPreset, DelayedSfxQueue, UnitHitFlash,
};
pub use camera_kinematics::{
    AsymmetricZoomTrack, CameraRollSpring, CinematicCameraPreset, DirectionalRecoilSpring,
};
pub use lighting::{
    collect_scene_point_lights, infer_draw_point_light, modulate_point_light,
    GpuPointLight, PointLightKind, PointLightUniform, ScenePointLight, MAX_POINT_LIGHTS,
};
pub use screen_fx::{
    ImpactFrameStyle, ScreenImpactFx, ScreenPostFxFrame, ShockwaveEvent, MAX_SHOCKWAVES,
};
pub use battle_scene::{
    classify_impact_tier, compute_skill_talent_modifiers, diagonal_formation_pos,
    format_status_badge, formation_world_pos, is_heavy_single_skill, medicine_resistance_badge,
    next_medicine_reduction_pct, party_effect_visual, resolve_action_skipped_feedback,
    resolve_cast_anim_clip, resolve_hit_reaction, resolve_melee_attack_clip, ActiveBattleVfx,
    ActiveSkillCutin, ArtifactButtonView, BattleClientState, BattleSettlementView, CommandTab,
    FloatingCombatText, FloatingTextKind, HitFeedbackTier, HitReactionPlan, ImpactMatrixSpec,
    ImpactTier, MedicineButtonView, PetSummonButtonView, SkillButtonView, StatusIconBadge,
    UnitAnimOverride, UnitHitstopEntry, UnitHitstopMap, UnitSquashMap, UnitSquashSpring,
    HIT_VIBRATION_BASE_AMP, HIT_VIBRATION_FREQ_HZ,
};
pub use assets::item_blueprints::ITEM_BLUEPRINTS;
pub use assets::pet_blueprints::EXPANDED_PET_BLUEPRINTS;
pub use catalog::{
    AssetCatalog, AssetCoverageReport, EmbeddedBlueprint, AUDIO_BLUEPRINTS, MAP_BLUEPRINTS,
    VISUAL_BLUEPRINTS,
};
#[cfg(not(target_arch = "wasm32"))]
pub use gpu::{
    render_egui_offscreen_rgba, EguiOffscreenFrame, EguiOffscreenRenderer, RenderedFrame,
};
pub use gpu::{render_egui_output_to_view, run_egui_diagnostics_frame, EguiOverlayStats};
pub use gpu::{
    detect_hdr_scene_format, is_instanced_static_vfx, sort_translucent_back_to_front,
    EngineDiagnostics, FrameDrawStats, PostProcessConfig, PostProcessUniform, VfxInstanceRaw,
    WgpuRenderer, BLOOM_MIP_COUNT,
};
pub use growth_panel::{
    grade_frame_key, EnlightenmentResonanceView, EquipCardView, GrowthPanelState, GrowthTab,
    PotentialWarningModal, RechargeSacrificeOption, TalentNodeView, POTENTIAL_RISK_WARNING_TEXT,
};
pub use growth_xianequip::{
    format_xianequip_fixed_stat_summary, BurnWarningModal, CraftRecipeView, MaterialStockView,
    RecipeIngredientView, BURN_RISK_WARNING_TEXT,
};
pub use platform::{
    AudioUnlockState, BlueprintBundle, GraphicsBackendKind, GraphicsPreference, PlatformBootInfo,
    PlatformTransport, TransportState,
};
pub use paperdoll_cache::{
    appearance_entry_to_piece, compile_paperdoll_from_key, equip_slot_to_paperdoll,
    grade_to_paperdoll, hero_appearance_to_patch, paperdoll_asset_key,
    paperdoll_asset_key_for_char, paperdoll_asset_key_with_appearance, parse_paperdoll_asset_key,
    parse_paperdoll_asset_key_full, PaperdollLruTracker, DEFAULT_PAPERDOLL_LRU_CAPACITY,
    PAPERDOLL_ASSET_PREFIX,
};
pub use rendering::item_icon_overlay::{
    composite_item_icon_badges, derive_item_icon_badges, ItemIconBadgeSpec,
};
pub use render_core::{
    compile_model_to_gpu_mesh, evaluate_bone_palette, BonePaletteUniform, Camera25D,
    CameraUniform, CompiledMeshData, EntityUniform, GpuVertex, ProceduralMeshCache,
    SceneDrawRequest, DEFAULT_BATTLE_HALF_HEIGHT, DEFAULT_BATTLE_PITCH_DEG,
    DEFAULT_ISOMETRIC_PITCH_DEG, DEFAULT_WORLD_HALF_HEIGHT, GUOFENG_25D_WGSL,
    MAX_CAMERA_ROLL_DEG, MAX_GPU_BONES, MAX_WORLD_HALF_HEIGHT, MIN_WORLD_HALF_HEIGHT,
};
pub use scene_layout::{
    append_battle_arena_draws, append_real_map_draws, clamp_camera_to_map, find_smooth_world_path,
    is_world_point_walkable, lerp_angle_deg, map_clear_rgba, map_spawn_tile, map_theme,
    nearest_walkable_tile, tile_to_world, world_to_tile_f32, PLAYER_WALK_SPEED, TILE_GROUND_Y,
    TILE_MESH_SCALE, TILE_WORLD_SIZE,
};
pub use party_panel::{
    build_formation_grid_view, preview_party_effect_stats, FormationGridCellView,
    PartyEffectStatPreview, PartyPanelState,
};
pub use pet_workbench::{
    PetBurnConfirmModal, PetRatingView, PetSkillBadgeView, PetSkillUpgradeHighlight,
    PetWorkbenchCard, PetWorkbenchState, PetWorkbenchTab, PET_BURN_CONFIRM_TEXT,
};
pub use market_tryon::{
    merge_tryon_appearances, rasterize_fullbody_turntable, render_paperdoll_tryon_preview,
    MarketTryOnPreview,
};
pub use social_panel::{
    DropCodexItem, GuildChatEntry, MapActivityQuotaView, MapCodexCard, MarketBagItemCard,
    MarketGradeFilter, MarketListingCard, SocialPanelState, SocialTab,
};
pub use item_icon_cache::{paint_item_icon, ItemIconCache};
pub use item_workbench_host::XianItemUiState;
pub use ui_bag::{
    render_bag_egui_frame, show_bag_window, show_bag_window_with_events, BagInteractionEvent,
};
pub use ui_chat_links::{
    format_chat_item_link, parse_chat_item_links, render_chat_line_with_links,
    resolve_link_to_inspect, ChatMessageSegment, ParsedChatItemLink,
};
pub use ui_item_tooltip::{
    build_item_tooltip_model, render_item_tooltip_body, show_pinned_item_modal,
    ItemTooltipIntent, ItemTooltipModel, PinnedItemInspect,
};
pub use ui_battle::render_battle_egui_frame;
pub use ui_growth::{render_growth_egui_frame, show_growth_window};
pub use ui_pet_workbench::render_pet_workbench_egui_frame;
pub use ui_social::{render_social_egui_frame, show_social_window};
pub use ui_theme::{apply_guofeng_theme, grade_color, guofeng_card_frame, render_stat_bar};
pub use ui_world::render_world_egui_frame;
pub use vfx_choreo::{
    append_persistent_status_auras_for_unit, append_pre_aim_3d_draws,
    build_world_branched_lightning_mesh, catmull_rom, compile_synthetic_vfx_mesh,
    infer_weapon_bone_and_span, recipe_for_artifact, recipe_for_skill,
    sample_weapon_guard_tip_world, status_aura_spec, ActiveArtifactManifestation, DashAfterimage,
    DirectedParticlePool, HitSparkCross, ImpactSparkAndAfterimageManager, ParticleEmitParams,
    ParticleEmitterShape, PhaseActivityCounts, PreAimPreview, PreAimTheme, SchoolVfxTheme,
    SkillVfxChoreographer, SkillVfxRecipe, StatusAuraSpec, StatusAuraTier, TravelStyle,
    VfxPhaseKind, VfxStageInstance, WeaponRibbonTrail, WeaponTrailManager, WeaponTrailSample,
    AFTERIMAGE_CAPTURE_INTERVAL_SEC, ALL_NON_ATTACK_RITUAL_SKILLS, DYNAMIC_PARTICLES_ASSET_ID, DYNAMIC_TRAIL_PREFIX,
    HIT_SPARK_DURATION_SEC, LIGHTNING_JITTER_INTERVAL_SEC, LIGHTNING_JITTER_SEEDS,
    MAX_ACTIVE_STAGES, MAX_AFTERIMAGES_PER_UNIT, MAX_PARTICLES, MAX_TRAIL_SAMPLES,
    SHADER_FRESNEL_BARRIER, SHADER_MAGIC_CIRCLE, SHADER_SLASH_RIBBON, SHADER_VFX_BURST,
    SHADER_VFX_CORE,
};
pub use world_scene::{
    evaluate_pvp_button_state, ClassPreviewCard, ClientScreen, LoginUiState, NearbyInteractable,
    OverheadTag, PlayerInteractionMenu, PvpBlockReason, PvpButtonState, WasdDirection,
    WorldClientState, ZoneBannerState,
};

pub fn client_capabilities() -> (&'static str, usize) {
    ("xianmeng-client-procedural-runtime", xianforge_core::audio::ALL_INSTRUMENTS.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_links_xianforge_core_procedurally() {
        let (name, instruments) = client_capabilities();
        assert_eq!(name, "xianmeng-client-procedural-runtime");
        assert_eq!(instruments, 12);
        let ui = xianforge_core::generate_xianmeng_ui_components();
        assert_eq!(ui.len(), 51);
        assert!(GUOFENG_25D_WGSL.contains("fn vs_main"));
        assert!(GUOFENG_25D_WGSL.contains("fn fs_main"));
        assert!(GUOFENG_25D_WGSL.contains("fn vs_outline"));
        assert!(GUOFENG_25D_WGSL.contains("fn vs_shadow"));
    }
}
