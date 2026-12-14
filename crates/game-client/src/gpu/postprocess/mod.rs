//! Offscreen HDR (`Rgba16Float` with automatic `Rgba8Unorm` fallback) + 4-level Dual Kawase Bloom
//! + Guofeng ACES tone mapping & screen-space vignette post-processing pipeline.

pub mod color_grading;
mod setup;
pub mod shaders;
mod targets;

use bytemuck::{Pod, Zeroable};
use xianforge_core::BiomeColorGrading;

use crate::screen_fx::{ScreenPostFxFrame, MAX_SHOCKWAVES};

pub use color_grading::{
    generate_biome_lut_strip, generate_identity_lut_strip, grade_rgb_for_biome,
    sample_lut_strip_cpu, LUT_DIM, LUT_HEIGHT, LUT_WIDTH,
};
use targets::PostProcessTargets;

/// Number of half-resolution Kawase Bloom pyramid levels (`1/2, 1/4, 1/8, 1/16`).
pub const BLOOM_MIP_COUNT: usize = 4;

/// Runtime tunable parameters for HDR Bloom, tone mapping exposure, and screen-space post effects.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PostProcessConfig {
    pub bloom_enabled: bool,
    pub bloom_threshold: f32,
    pub bloom_knee: f32,
    pub bloom_strength: f32,
    pub bloom_scatter: f32,
    pub kawase_offset: f32,
    pub exposure: f32,
    pub vignette_tint: [f32; 3],
    /// Biome 3D LUT blend weight (`0.0` = neutral identity, typical map value `0.70..0.85`).
    pub lut_strength: f32,
    /// Optional subtle Xuan-paper fibrous grain (`0.0` = off, typical `0.02..0.05`).
    pub paper_grain_strength: f32,
}

impl PostProcessConfig {
    /// Balanced Guofeng defaults tuned specifically for HDR (`Rgba16Float`) vs LDR (`Rgba8Unorm`) fallback.
    pub fn for_hdr(hdr_enabled: bool) -> Self {
        if hdr_enabled {
            Self {
                bloom_enabled: true,
                // Selective HDR Emissive onset at 1.06 - 0.14 = 0.92 (spares SDR robes/stone <= 0.90)
                bloom_threshold: 1.06,
                bloom_knee: 0.14,
                bloom_strength: 0.42,
                bloom_scatter: 0.72,
                kawase_offset: 1.0,
                exposure: 1.0,
                vignette_tint: [0.02, 0.03, 0.08],
                lut_strength: 0.0,
                paper_grain_strength: 0.0,
            }
        } else {
            Self {
                bloom_enabled: true,
                bloom_threshold: 0.72,
                bloom_knee: 0.20,
                bloom_strength: 0.38,
                bloom_scatter: 0.70,
                kawase_offset: 1.0,
                exposure: 1.0,
                vignette_tint: [0.02, 0.03, 0.08],
                lut_strength: 0.0,
                paper_grain_strength: 0.0,
            }
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct PostProcessUniform {
    /// x = bloom_threshold, y = bloom_knee, z = bloom_strength, w = vignette_strength
    pub params0: [f32; 4],
    /// x = exposure, y = bloom_scatter, z = kawase_offset, w = hdr_enabled (1.0 / 0.0)
    pub params1: [f32; 4],
    /// x = chromatic_px, y = radial_blur, z = impact_flash_alpha, w = impact_flash_style
    pub params2: [f32; 4],
    /// rgb = vignette tint color, w = time_sec
    pub tint_color: [f32; 4],
    /// xy = focus_uv, z = viewport_w, w = viewport_h
    pub screen_focus: [f32; 4],
    /// Up to 4 concurrent radial shockwaves: xy = center_uv, z = radius, w = distortion_strength
    pub shockwaves: [[f32; 4]; MAX_SHOCKWAVES],
    /// Ring width for each of the 4 shockwave slots
    pub shockwave_widths: [f32; MAX_SHOCKWAVES],
    /// x = lut_strength, y = paper_grain_strength, z/w = reserved
    pub color_grade_params: [f32; 4],
}

/// Probe adapter texture format capabilities to choose `Rgba16Float` HDR or graceful `Rgba8Unorm` fallback.
pub fn detect_hdr_scene_format(adapter: &wgpu::Adapter) -> wgpu::TextureFormat {
    let features = adapter.get_texture_format_features(wgpu::TextureFormat::Rgba16Float);
    let required_usages =
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
    let can_render_sample = features.allowed_usages.contains(required_usages);
    let can_filter_blend = features.flags.contains(
        wgpu::TextureFormatFeatureFlags::FILTERABLE | wgpu::TextureFormatFeatureFlags::BLENDABLE,
    );
    if can_render_sample && can_filter_blend {
        wgpu::TextureFormat::Rgba16Float
    } else {
        wgpu::TextureFormat::Rgba8Unorm
    }
}

pub(crate) struct PostProcessState {
    scene_format: wgpu::TextureFormat,
    config: PostProcessConfig,
    screen_fx: ScreenPostFxFrame,
    uniform_buf: wgpu::Buffer,
    linear_sampler: wgpu::Sampler,
    single_tex_bgl: wgpu::BindGroupLayout,
    composite_bgl: wgpu::BindGroupLayout,
    prefilter_pipeline: wgpu::RenderPipeline,
    downsample_pipeline: wgpu::RenderPipeline,
    upsample_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    composite_over_pipeline: wgpu::RenderPipeline,
    lut_texture: wgpu::Texture,
    lut_view: wgpu::TextureView,
    targets: Option<PostProcessTargets>,
}

impl PostProcessState {
    pub(crate) fn scene_format(&self) -> wgpu::TextureFormat {
        self.scene_format
    }

    pub(crate) fn is_hdr_enabled(&self) -> bool {
        self.scene_format == wgpu::TextureFormat::Rgba16Float
    }

    pub(crate) fn config(&self) -> PostProcessConfig {
        self.config
    }

    pub(crate) fn set_config(&mut self, config: PostProcessConfig) {
        self.config = config;
    }

    pub(crate) fn screen_fx(&self) -> ScreenPostFxFrame {
        self.screen_fx
    }

    pub(crate) fn set_screen_fx(&mut self, screen_fx: ScreenPostFxFrame) {
        self.screen_fx = screen_fx;
    }

    pub(crate) fn apply_biome_grading(
        &mut self,
        queue: &wgpu::Queue,
        grading: &BiomeColorGrading,
        lut_strength: f32,
        paper_grain_strength: f32,
    ) {
        let strip = generate_biome_lut_strip(grading);
        color_grading::upload_lut_strip(queue, &self.lut_texture, &strip);
        self.config.lut_strength = lut_strength.clamp(0.0, 1.0);
        self.config.paper_grain_strength = paper_grain_strength.clamp(0.0, 0.15);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn encode_postprocess(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        output_view: &wgpu::TextureView,
        width: u32,
        height: u32,
        vignette_strength: f32,
        time_sec: f32,
        preserve_backdrop: bool,
    ) {
        let targets = self
            .targets
            .as_ref()
            .expect("postprocess targets must be ensured before encode_postprocess()");

        let effective_bloom = if self.config.bloom_enabled {
            self.config.bloom_strength.max(0.0)
        } else {
            0.0
        };
        let fx = self.screen_fx;
        let uniform = PostProcessUniform {
            params0: [
                self.config.bloom_threshold,
                self.config.bloom_knee,
                effective_bloom,
                vignette_strength.clamp(0.0, 0.65),
            ],
            params1: [
                self.config.exposure,
                self.config.bloom_scatter,
                self.config.kawase_offset,
                if self.is_hdr_enabled() { 1.0 } else { 0.0 },
            ],
            params2: [
                fx.chromatic_px.clamp(0.0, 8.0),
                fx.radial_blur.clamp(0.0, 0.03),
                fx.impact_flash_alpha.clamp(0.0, 1.0),
                fx.impact_flash_style,
            ],
            tint_color: [
                self.config.vignette_tint[0],
                self.config.vignette_tint[1],
                self.config.vignette_tint[2],
                time_sec,
            ],
            screen_focus: [
                fx.focus_uv[0].clamp(0.0, 1.0),
                fx.focus_uv[1].clamp(0.0, 1.0),
                width.max(1) as f32,
                height.max(1) as f32,
            ],
            shockwaves: fx.shockwaves,
            shockwave_widths: fx.shockwave_widths,
            color_grade_params: [
                self.config.lut_strength.clamp(0.0, 1.0),
                self.config.paper_grain_strength.clamp(0.0, 0.15),
                0.0,
                0.0,
            ],
        };
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&uniform));

        if effective_bloom > 0.0001 {
            Self::run_fs_pass(
                encoder,
                "bloom_prefilter",
                &targets.bloom_mips[0].view,
                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                &self.prefilter_pipeline,
                &targets.scene_sample_bg,
            );
            for lvl in 1..BLOOM_MIP_COUNT {
                Self::run_fs_pass(
                    encoder,
                    "bloom_downsample",
                    &targets.bloom_mips[lvl].view,
                    wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    &self.downsample_pipeline,
                    &targets.bloom_mips[lvl - 1].sample_bg,
                );
            }
            for lvl in (0..(BLOOM_MIP_COUNT - 1)).rev() {
                Self::run_fs_pass(
                    encoder,
                    "bloom_upsample",
                    &targets.bloom_mips[lvl].view,
                    wgpu::LoadOp::Load,
                    &self.upsample_pipeline,
                    &targets.bloom_mips[lvl + 1].sample_bg,
                );
            }
        }

        let (load_op, comp_pipe) = if preserve_backdrop {
            (wgpu::LoadOp::Load, &self.composite_over_pipeline)
        } else {
            (wgpu::LoadOp::Clear(wgpu::Color::BLACK), &self.composite_pipeline)
        };
        Self::run_fs_pass(
            encoder,
            "hdr_guofeng_composite",
            output_view,
            load_op,
            comp_pipe,
            &targets.composite_bg,
        );
    }

    fn run_fs_pass(
        encoder: &mut wgpu::CommandEncoder,
        label: &str,
        target_view: &wgpu::TextureView,
        load_op: wgpu::LoadOp<wgpu::Color>,
        pipeline: &wgpu::RenderPipeline,
        bind_group: &wgpu::BindGroup,
    ) {
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: load_op,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        rp.set_pipeline(pipeline);
        rp.set_bind_group(0, bind_group, &[]);
        rp.draw(0..3, 0..1);
    }
}
