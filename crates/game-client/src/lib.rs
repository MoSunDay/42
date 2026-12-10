//! Native & `wasm32-unknown-unknown` pure Rust client core for 《仙盟问道》.
//!
//! Zero-huge-image procedural architecture:
//! - [`catalog`]: 130 embedded pure-text YAML/JSON blueprints (`94.4 KiB`, zero PNG/WAV).
//! - [`render_core`]: 2.5D Guofeng WGSL shader, orthographic isometric camera, GPU FK bone palettes.
//! - [`atlas`]: On-demand procedural Guofeng 9-Slice UI & 128px quality-framed icon Texture Atlas.
//! - [`audio_engine`]: Zero-WAV physical-modeling Guofeng BGM/SFX synthesis & real-time PCM mixer.
//! - [`gpu`] (native): Real `wgpu 30` hardware/Vulkan 4-pass 2.5D renderer + `egui` HUD bridge.

pub mod atlas;
pub mod audio_engine;
pub mod catalog;
#[cfg(not(target_arch = "wasm32"))]
pub mod gpu;
pub mod render_core;

pub use atlas::{render_procedural_icon, AtlasRegion, ProceduralAtlas};
pub use audio_engine::{ProceduralAudioEngine, AUDIO_SAMPLE_RATE, MAX_SFX_VOICES};
#[cfg(not(target_arch = "wasm32"))]
pub use audio_engine::AudioSynthWorker;
pub use catalog::{
    AssetCatalog, AssetCoverageReport, EmbeddedBlueprint, AUDIO_BLUEPRINTS, MAP_BLUEPRINTS,
    VISUAL_BLUEPRINTS,
};
#[cfg(not(target_arch = "wasm32"))]
pub use gpu::{run_egui_diagnostics_frame, EngineDiagnostics, RenderedFrame, WgpuRenderer};
pub use render_core::{
    compile_model_to_gpu_mesh, evaluate_bone_palette, BonePaletteUniform, Camera25D,
    CameraUniform, CompiledMeshData, EntityUniform, GpuVertex, ProceduralMeshCache,
    SceneDrawRequest, DEFAULT_ISOMETRIC_PITCH_DEG, GUOFENG_25D_WGSL, MAX_GPU_BONES,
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
