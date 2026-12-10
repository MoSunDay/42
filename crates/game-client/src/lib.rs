//! Native & `wasm32-unknown-unknown` pure Rust client core for 《仙盟问道》.
//!
//! Zero-huge-image procedural architecture:
//! - [`catalog`]: 130 embedded pure-text YAML/JSON blueprints (`94.4 KiB`, zero PNG/WAV).
//! - [`render_core`]: 2.5D Guofeng WGSL shader, orthographic isometric camera, GPU FK bone palettes.
//! - [`atlas`]: On-demand procedural Guofeng 9-Slice UI & 128px quality-framed icon Texture Atlas.
//! - [`audio_engine`]: Zero-WAV physical-modeling Guofeng BGM/SFX synthesis & real-time PCM mixer.
//! - [`gpu`]: Cross-platform `wgpu 30` 4-pass 2.5D renderer (Native Vulkan/Metal/DX12 + WASM WebGPU/WebGL2).
//! - [`platform`]: Native vs Browser WASM adapters (WebGPU/WebGL2 fallback, `/ws` binary frames, audio unlock & single-file blueprint bundle).

pub mod atlas;
pub mod audio_engine;
pub mod battle_scene;
pub mod catalog;
pub mod gpu;
pub mod growth_panel;
pub mod platform;
pub mod render_core;
pub mod social_panel;
#[cfg(not(target_arch = "wasm32"))]
pub mod ui_battle;
#[cfg(not(target_arch = "wasm32"))]
pub mod ui_growth;
#[cfg(not(target_arch = "wasm32"))]
pub mod ui_social;
#[cfg(not(target_arch = "wasm32"))]
pub mod ui_world;
pub mod world_scene;

pub use atlas::{render_procedural_icon, AtlasRegion, ProceduralAtlas};
#[cfg(not(target_arch = "wasm32"))]
pub use audio_engine::AudioSynthWorker;
pub use audio_engine::{ProceduralAudioEngine, AUDIO_SAMPLE_RATE, MAX_SFX_VOICES};
pub use battle_scene::{
    diagonal_formation_pos, format_status_badge, medicine_resistance_badge,
    next_medicine_reduction_pct, ActiveBattleVfx, ArtifactButtonView, BattleClientState,
    BattleSettlementView, CommandTab, FloatingCombatText, FloatingTextKind, MedicineButtonView,
    PetSummonButtonView, SkillButtonView, StatusIconBadge, UnitAnimOverride,
};
pub use catalog::{
    AssetCatalog, AssetCoverageReport, EmbeddedBlueprint, AUDIO_BLUEPRINTS, MAP_BLUEPRINTS,
    VISUAL_BLUEPRINTS,
};
#[cfg(not(target_arch = "wasm32"))]
pub use gpu::{run_egui_diagnostics_frame, RenderedFrame};
pub use gpu::{EngineDiagnostics, FrameDrawStats, WgpuRenderer};
pub use growth_panel::{
    grade_frame_key, EnlightenmentResonanceView, EquipCardView, GrowthPanelState, GrowthTab,
    PotentialWarningModal, RechargeSacrificeOption, TalentNodeView, POTENTIAL_RISK_WARNING_TEXT,
};
pub use platform::{
    AudioUnlockState, BlueprintBundle, GraphicsBackendKind, GraphicsPreference, PlatformBootInfo,
    PlatformTransport, TransportState,
};
pub use render_core::{
    compile_model_to_gpu_mesh, evaluate_bone_palette, BonePaletteUniform, Camera25D,
    CameraUniform, CompiledMeshData, EntityUniform, GpuVertex, ProceduralMeshCache,
    SceneDrawRequest, DEFAULT_ISOMETRIC_PITCH_DEG, GUOFENG_25D_WGSL, MAX_GPU_BONES,
};
pub use social_panel::{
    DropCodexItem, GuildChatEntry, MapActivityQuotaView, MapCodexCard, MarketBagItemCard,
    MarketGradeFilter, MarketListingCard, SocialPanelState, SocialTab,
};
#[cfg(not(target_arch = "wasm32"))]
pub use ui_battle::render_battle_egui_frame;
#[cfg(not(target_arch = "wasm32"))]
pub use ui_growth::render_growth_egui_frame;
#[cfg(not(target_arch = "wasm32"))]
pub use ui_social::render_social_egui_frame;
#[cfg(not(target_arch = "wasm32"))]
pub use ui_world::render_world_egui_frame;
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
        assert_eq!(ui.len(), 20);
        assert!(GUOFENG_25D_WGSL.contains("fn vs_main"));
        assert!(GUOFENG_25D_WGSL.contains("fn fs_main"));
        assert!(GUOFENG_25D_WGSL.contains("fn vs_outline"));
        assert!(GUOFENG_25D_WGSL.contains("fn vs_shadow"));
    }
}
