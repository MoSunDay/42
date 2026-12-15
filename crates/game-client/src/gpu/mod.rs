//! Cross-platform `wgpu 30` 2.5D Guofeng Cel+Ink Renderer (Native Vulkan/GL/DX12 + WASM WebGPU/WebGL2).

pub mod egui_overlay;
pub mod instanced_vfx;
pub mod material_atlas;
mod pass_batch;
mod pipelines;
pub mod postprocess;
mod render_pass;
mod resources;
pub mod shadow_pass;
pub mod ui_fx_pass;

use std::collections::HashMap;

pub use egui_overlay::{render_egui_output_to_view, EguiOverlayStats};
pub use ui_fx_pass::{paint_ui_fx_rect, register_ui_fx_resources, UiFxGpuResources, UiFxMode, UiFxParams};
#[cfg(not(target_arch = "wasm32"))]
pub use egui_overlay::{render_egui_offscreen_rgba, EguiOffscreenFrame, EguiOffscreenRenderer};
pub use instanced_vfx::{
    is_instanced_static_vfx, sort_translucent_back_to_front, VfxInstanceRaw,
};
use instanced_vfx::InstancedVfxState;
pub use postprocess::{
    detect_hdr_scene_format, PostProcessConfig, PostProcessUniform, BLOOM_MIP_COUNT,
};
pub use material_atlas::{
    GpuMaterialAtlas, MaterialAtlasCpu, MaterialAtlasUniform,
    MaterialTilePixels,
};
use postprocess::PostProcessState;
pub use shadow_pass::{
    compute_snapped_ortho_shadow_matrix, ShadowLightConfig, ShadowLightUniform,
    DEFAULT_SHADOW_MAP_SIZE,
};
use shadow_pass::ShadowAndSsaoState;
use crate::lighting::ScenePointLight;

struct GpuMesh {
    opaque_vb: Option<wgpu::Buffer>,
    opaque_ib: Option<wgpu::Buffer>,
    opaque_index_count: u32,
    translucent_vb: Option<wgpu::Buffer>,
    translucent_ib: Option<wgpu::Buffer>,
    translucent_index_count: u32,
    additive_vb: Option<wgpu::Buffer>,
    additive_ib: Option<wgpu::Buffer>,
    additive_index_count: u32,
}

struct EntityUniformSlot {
    entity_buf: wgpu::Buffer,
    palette_buf: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    static_bind_group: wgpu::BindGroup,
}

struct GpuAtlasTexture {
    width: u32,
    height: u32,
    texture: wgpu::Texture,
    _view: wgpu::TextureView,
}

struct CachedDepthTarget {
    width: u32,
    height: u32,
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
}

/// Draw submission metrics returned after rendering a frame to any GPU surface or offscreen target.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameDrawStats {
    pub draw_calls: usize,
    pub triangles_submitted: usize,
    pub gpu_mesh_count: usize,
    pub bone_palette_uploads: usize,
    pub bone_upload_bytes: usize,
    pub instanced_vfx_batches: usize,
    pub instanced_vfx_instances: usize,
}

/// GPU readback result for offscreen rendering, thumbnails, and automated visual validation.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
pub struct RenderedFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub non_bg_pixels: usize,
    pub draw_calls: usize,
    pub triangles_submitted: usize,
    pub elapsed_ms: f64,
    pub adapter_name: String,
    pub gpu_mesh_count: usize,
    pub bone_palette_uploads: usize,
    pub bone_upload_bytes: usize,
    pub instanced_vfx_batches: usize,
    pub instanced_vfx_instances: usize,
}

/// Live engine telemetry fed directly into `egui` HUD overlays.
#[derive(Debug, Clone)]
pub struct EngineDiagnostics {
    pub adapter_name: String,
    pub embedded_blueprint_bytes: usize,
    pub gpu_mesh_count: usize,
    pub atlas_regions: usize,
    pub active_bgm: String,
    pub last_frame_ms: f64,
    pub draw_calls: usize,
    pub triangles: usize,
}

pub struct WgpuRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    adapter_info: wgpu::AdapterInfo,
    entity_bgl: wgpu::BindGroupLayout,
    shadow_pipeline: wgpu::RenderPipeline,
    outline_pipeline: wgpu::RenderPipeline,
    opaque_pipeline: wgpu::RenderPipeline,
    translucent_pipeline: wgpu::RenderPipeline,
    additive_vfx_pipeline: wgpu::RenderPipeline,
    camera_buf: wgpu::Buffer,
    camera_bg: wgpu::BindGroup,
    identity_palette_buf: wgpu::Buffer,
    instanced_vfx: InstancedVfxState,
    entity_slots: Vec<EntityUniformSlot>,
    gpu_meshes: HashMap<String, GpuMesh>,
    atlas_gpu: Option<GpuAtlasTexture>,
    material_atlas_cpu: MaterialAtlasCpu,
    material_atlas: GpuMaterialAtlas,
    depth_target: Option<CachedDepthTarget>,
    postprocess: PostProcessState,
    shadow_ssao: ShadowAndSsaoState,
    extra_point_lights: Vec<ScenePointLight>,
    active_point_light_count: usize,
    pub atlas_upload_count: u64,
}

impl WgpuRenderer {
    /// Initialize a native headless `wgpu 30` renderer (prefers hardware GPU, falls back cleanly to software Vulkan/Lavapipe).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new_headless() -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(async {
            match instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    force_fallback_adapter: false,
                    compatible_surface: None,
                    ..Default::default()
                })
                .await
            {
                Ok(a) => Ok(a),
                Err(_) => {
                    instance
                        .request_adapter(&wgpu::RequestAdapterOptions {
                            power_preference: wgpu::PowerPreference::LowPower,
                            force_fallback_adapter: true,
                            compatible_surface: None,
                            ..Default::default()
                        })
                        .await
                }
            }
        })
        .map_err(|e| format!("Failed requesting wgpu adapter: {e:?}"))?;

        let adapter_info = adapter.get_info();
        let scene_format = detect_hdr_scene_format(&adapter);
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("xianmeng-wgpu-device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                .using_resolution(adapter.limits()),
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        }))
        .map_err(|e| format!("Failed requesting wgpu device: {e:?}"))?;

        Self::from_device_with_scene_format(
            device,
            queue,
            adapter_info,
            wgpu::TextureFormat::Rgba8Unorm,
            scene_format,
        )
    }

    /// Initialize a native headless renderer explicitly forcing LDR (`Rgba8Unorm`) scene RT
    /// to verify the WebGL2 graceful fallback path (threshold Kawase Bloom + tone mapping).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new_headless_ldr_fallback() -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(async {
            match instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    force_fallback_adapter: false,
                    compatible_surface: None,
                    ..Default::default()
                })
                .await
            {
                Ok(a) => Ok(a),
                Err(_) => {
                    instance
                        .request_adapter(&wgpu::RequestAdapterOptions {
                            power_preference: wgpu::PowerPreference::LowPower,
                            force_fallback_adapter: true,
                            compatible_surface: None,
                            ..Default::default()
                        })
                        .await
                }
            }
        })
        .map_err(|e| format!("Failed requesting wgpu adapter: {e:?}"))?;

        let adapter_info = adapter.get_info();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("xianmeng-wgpu-ldr-fallback-device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                .using_resolution(adapter.limits()),
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        }))
        .map_err(|e| format!("Failed requesting wgpu device: {e:?}"))?;

        Self::from_device_with_scene_format(
            device,
            queue,
            adapter_info,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureFormat::Rgba8Unorm,
        )
    }


    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    pub fn backend(&self) -> wgpu::Backend {
        self.adapter_info.backend
    }

    pub fn adapter_name(&self) -> &str {
        &self.adapter_info.name
    }

    pub fn gpu_mesh_count(&self) -> usize {
        self.gpu_meshes.len()
    }

    pub fn is_hdr_enabled(&self) -> bool {
        self.postprocess.is_hdr_enabled()
    }

    pub fn scene_hdr_format(&self) -> wgpu::TextureFormat {
        self.postprocess.scene_format()
    }

    pub fn postprocess_config(&self) -> PostProcessConfig {
        self.postprocess.config()
    }

    pub fn set_postprocess_config(&mut self, config: PostProcessConfig) {
        self.postprocess.set_config(config);
    }

    pub fn screen_post_fx(&self) -> crate::screen_fx::ScreenPostFxFrame {
        self.postprocess.screen_fx()
    }

    pub fn set_screen_post_fx(&mut self, fx: crate::screen_fx::ScreenPostFxFrame) {
        self.postprocess.set_screen_fx(fx);
    }

    pub fn shadow_light_config(&self) -> ShadowLightConfig {
        self.shadow_ssao.config
    }

    pub fn set_shadow_light_config(&mut self, config: ShadowLightConfig) {
        self.shadow_ssao.config = config;
    }

    /// Declaratively synchronize directional shadows, SSAO, and 16x16x16 3D LUT color grading
    /// directly from a parsed `BiomeTheme` (`assets/maps/biome_themes/*.yaml`).
    pub fn apply_biome_theme(&mut self, theme: &xianforge_core::BiomeTheme) {
        self.shadow_ssao.config.light_dir = theme.lighting.sun_dir;
        self.shadow_ssao.config.shadow_tint = theme.lighting.shadow_tint;
        self.shadow_ssao.config.shadow_strength = theme.lighting.shadow_strength;
        self.shadow_ssao.config.ssao_strength = theme.lighting.ssao_strength;
        self.postprocess
            .apply_biome_grading(&self.queue, &theme.color_grading, 0.78, 0.035);
    }

    /// Supply explicit scene local point lights (merged & distance-culled with auto-harvested draw lights).
    pub fn set_extra_point_lights(&mut self, lights: Vec<ScenePointLight>) {
        self.extra_point_lights = lights;
    }

    pub fn clear_extra_point_lights(&mut self) {
        self.extra_point_lights.clear();
    }

    pub fn active_point_light_count(&self) -> usize {
        self.active_point_light_count
    }

    /// Upload a 4-channel procedural material tile (`Albedo`/`Normal`/`ORM`/`Emissive`) into slot `1..=N`.
    pub fn upload_material_tile(
        &mut self,
        slot_id: u16,
        tile: &MaterialTilePixels,
    ) -> Result<(), String> {
        self.material_atlas_cpu.upsert_slot(slot_id, tile)?;
        self.material_atlas
            .sync_from_cpu(&self.queue, &mut self.material_atlas_cpu);
        Ok(())
    }

    pub fn material_atlas_active_slots(&self) -> u32 {
        self.material_atlas_cpu.active_slots
    }

}

/// Build an immediate-mode `egui` HUD diagnostic frame reporting procedural render & audio telemetry.
pub fn run_egui_diagnostics_frame(ctx: &egui::Context, diag: &EngineDiagnostics) -> usize {
    let raw_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 720.0),
        )),
        ..Default::default()
    };
    let mut output = ctx.run_ui(raw_input, |ui| {
        egui::Window::new("仙盟斩道 · 零巨图渲染引擎状态").show(ui.ctx(), |ui| {
            ui.label(format!("GPU Adapter: {}", diag.adapter_name));
            ui.label(format!(
                "Pure-Text Blueprints: {:.1} KiB (0 PNG / 0 WAV)",
                diag.embedded_blueprint_bytes as f64 / 1024.0
            ));
            ui.label(format!(
                "GPU Meshes: {} | Atlas Regions: {} | Draw Calls: {} | Tris: {}",
                diag.gpu_mesh_count, diag.atlas_regions, diag.draw_calls, diag.triangles
            ));
            ui.label(format!(
                "Frame: {:.2} ms | Active BGM: {}",
                diag.last_frame_ms, diag.active_bgm
            ));
        });
    });
    let shapes = output.shapes.len();
    output.textures_delta.clear();
    shapes
}
