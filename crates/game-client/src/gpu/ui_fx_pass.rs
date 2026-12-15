//! Cross-platform (`Native + WebGPU + WebGL2`) Dynamic Guofeng UI FX GPU Pass for `egui-wgpu 0.36`.
//!
//! Provides:
//! - Real-time 1/4-resolution scene Backdrop Blur (`update_backdrop_from_scene`)
//! - 256-byte dynamic-offset uniform ring (`MAX_UI_FX_DRAWS = 64`, WebGL2 compliant)
//! - `UiFxPaintCallback` (`BackdropBlur`, `GoldSheen`, `InkReveal`, `JadeRipple`).

use std::sync::atomic::{AtomicU32, Ordering};
use bytemuck::{Pod, Zeroable};

pub const UI_FX_WGSL: &str = include_str!("../rendering/shaders/ui_fx.wgsl");
pub const MAX_UI_FX_DRAWS: u32 = 64;
const UNIFORM_STRIDE: u64 = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum UiFxMode {
    BackdropBlur = 0,
    GoldSheen = 1,
    InkReveal = 2,
    JadeRipple = 3,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct UiFxUniform {
    pub rect_px: [f32; 4],
    pub params: [f32; 4],
    pub tint: [f32; 4],
    pub accent: [f32; 4],
    pub screen_px: [f32; 4],
}

#[derive(Debug, Clone, Copy)]
pub struct UiFxParams {
    pub mode: UiFxMode,
    pub time_sec: f32,
    pub radius_px: f32,
    pub progress: f32,
    pub tint_rgba: [f32; 4],
    pub accent_rgb: [f32; 3],
    pub intensity: f32,
}

impl UiFxParams {
    pub fn frosted_backdrop(time_sec: f32, radius_px: f32, progress: f32) -> Self {
        Self {
            mode: UiFxMode::BackdropBlur,
            time_sec,
            radius_px,
            progress: progress.clamp(0.0, 1.0),
            tint_rgba: [0.055, 0.082, 0.155, 0.72],
            accent_rgb: [0.81, 0.63, 0.29],
            intensity: 1.0,
        }
    }

    pub fn gold_sheen(time_sec: f32, radius_px: f32, intensity: f32) -> Self {
        Self {
            mode: UiFxMode::GoldSheen,
            time_sec,
            radius_px,
            progress: 1.0,
            tint_rgba: [0.95, 0.78, 0.36, 0.85],
            accent_rgb: [1.0, 0.96, 0.82],
            intensity: intensity.clamp(0.0, 1.5),
        }
    }

    pub fn ink_reveal(time_sec: f32, radius_px: f32, progress: f32) -> Self {
        Self {
            mode: UiFxMode::InkReveal,
            time_sec,
            radius_px,
            progress: progress.clamp(0.0, 1.0),
            tint_rgba: [0.07, 0.10, 0.18, 0.90],
            accent_rgb: [0.85, 0.68, 0.34],
            intensity: 1.0,
        }
    }

    pub fn jade_ripple(time_sec: f32, radius_px: f32, progress: f32) -> Self {
        Self {
            mode: UiFxMode::JadeRipple,
            time_sec,
            radius_px,
            progress: progress.clamp(0.0, 1.0),
            tint_rgba: [0.36, 0.90, 0.78, 0.75],
            accent_rgb: [0.84, 1.0, 0.95],
            intensity: 1.0,
        }
    }
}

pub struct UiFxGpuResources {
    pub fx_pipeline: wgpu::RenderPipeline,
    pub blur_pipeline: wgpu::RenderPipeline,
    pub bgl: wgpu::BindGroupLayout,
    pub sampler: wgpu::Sampler,
    pub uniform_buf: wgpu::Buffer,
    pub blur_uniform_buf: wgpu::Buffer,
    pub backdrop_tex: wgpu::Texture,
    pub backdrop_view: wgpu::TextureView,
    pub backdrop_size: [u32; 2],
    pub bind_group: wgpu::BindGroup,
    pub target_format: wgpu::TextureFormat,
    next_slot: AtomicU32,
}

fn build_ui_fx_pipeline(
    device: &wgpu::Device,
    label: &str,
    pl: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    frag_entry: &str,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(pl),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_ui_fx"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(frag_entry),
            targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

impl UiFxGpuResources {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, target_format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("xianmeng_ui_fx_shader"),
            source: wgpu::ShaderSource::Wgsl(UI_FX_WGSL.into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("xianmeng_ui_fx_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: std::num::NonZeroU64::new(std::mem::size_of::<UiFxUniform>() as u64),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("xianmeng_ui_fx_pl"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let fx_pipeline = build_ui_fx_pipeline(
            device, "xianmeng_ui_fx_pipeline", &pl, &shader, "fs_ui_fx", target_format, Some(wgpu::BlendState::ALPHA_BLENDING),
        );
        let blur_pipeline = build_ui_fx_pipeline(
            device, "xianmeng_ui_fx_blur_pipeline", &pl, &shader, "fs_backdrop_blur", wgpu::TextureFormat::Rgba8Unorm, None,
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("xianmeng_ui_fx_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("xianmeng_ui_fx_uniforms"),
            size: UNIFORM_STRIDE * (MAX_UI_FX_DRAWS as u64),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let blur_uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("xianmeng_ui_fx_blur_uniform"),
            size: UNIFORM_STRIDE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let (backdrop_tex, backdrop_view) = create_backdrop_target(device, 64, 64);
        let seed = [24u8, 34, 58, 255].repeat(64 * 64);
        queue.write_texture(
            backdrop_tex.as_image_copy(),
            &seed,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(64 * 4), rows_per_image: Some(64) },
            wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
        );
        let bind_group = make_fx_bind_group(device, &bgl, &uniform_buf, &backdrop_view, &sampler);
        Self {
            fx_pipeline, blur_pipeline, bgl, sampler, uniform_buf, blur_uniform_buf,
            backdrop_tex, backdrop_view, backdrop_size: [64, 64], bind_group, target_format,
            next_slot: AtomicU32::new(0),
        }
    }

    /// Downsample & 9-tap Kawase blur live 3D scene texture into 1/4-res backdrop buffer.
    pub fn update_backdrop_from_scene(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        scene_view: &wgpu::TextureView,
        phys_w: u32,
        phys_h: u32,
    ) {
        let bw = (phys_w / 4).clamp(32, 640);
        let bh = (phys_h / 4).clamp(32, 360);
        if self.backdrop_size != [bw, bh] {
            let (tex, view) = create_backdrop_target(device, bw, bh);
            self.backdrop_tex = tex;
            self.backdrop_view = view;
            self.backdrop_size = [bw, bh];
            self.bind_group = make_fx_bind_group(device, &self.bgl, &self.uniform_buf, &self.backdrop_view, &self.sampler);
        }
        let u = UiFxUniform {
            rect_px: [0.0, 0.0, bw as f32, bh as f32],
            params: [0.0; 4],
            tint: [0.0; 4],
            accent: [0.0; 4],
            screen_px: [bw as f32, bh as f32, 1.0, 1.0],
        };
        queue.write_buffer(&self.blur_uniform_buf, 0, bytemuck::bytes_of(&u));
        let src_bg = make_fx_bind_group(device, &self.bgl, &self.blur_uniform_buf, scene_view, &self.sampler);
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("xianmeng_ui_fx_backdrop_blur"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.backdrop_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        rp.set_pipeline(&self.blur_pipeline);
        rp.set_bind_group(0, &src_bg, &[0]);
        rp.draw(0..6, 0..1);
    }

    pub fn reset_frame_slots(&self) {
        self.next_slot.store(0, Ordering::Relaxed);
    }
}

fn create_backdrop_target(device: &wgpu::Device, w: u32, h: u32) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("xianmeng_ui_fx_backdrop_quarter"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

fn make_fx_bind_group(
    device: &wgpu::Device,
    bgl: &wgpu::BindGroupLayout,
    buf: &wgpu::Buffer,
    view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("xianmeng_ui_fx_bg"),
        layout: bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: buf,
                    offset: 0,
                    size: std::num::NonZeroU64::new(std::mem::size_of::<UiFxUniform>() as u64),
                }),
            },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(view) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sampler) },
        ],
    })
}

pub fn register_ui_fx_resources(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    egui_renderer: &mut egui_wgpu::Renderer,
    target_format: wgpu::TextureFormat,
) {
    if egui_renderer.callback_resources.get::<UiFxGpuResources>().is_none() {
        egui_renderer.callback_resources.insert(UiFxGpuResources::new(device, queue, target_format));
    }
}

pub struct UiFxPaintCallback {
    pub rect: egui::Rect,
    pub params: UiFxParams,
    slot: AtomicU32,
}

impl egui_wgpu::CallbackTrait for UiFxPaintCallback {
    fn prepare(
        &self,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen_descriptor: &egui_wgpu::ScreenDescriptor,
        _egui_encoder: &mut wgpu::CommandEncoder,
        callback_resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(res) = callback_resources.get::<UiFxGpuResources>() else { return Vec::new(); };
        let slot = res.next_slot.fetch_add(1, Ordering::Relaxed) % MAX_UI_FX_DRAWS;
        self.slot.store(slot, Ordering::Relaxed);
        let ppp = screen_descriptor.pixels_per_point.max(0.5);
        let u = UiFxUniform {
            rect_px: [
                self.rect.min.x * ppp,
                self.rect.min.y * ppp,
                (self.rect.width() * ppp).max(2.0),
                (self.rect.height() * ppp).max(2.0),
            ],
            params: [self.params.mode as u32 as f32, self.params.time_sec, self.params.radius_px * ppp, self.params.progress],
            tint: self.params.tint_rgba,
            accent: [self.params.accent_rgb[0], self.params.accent_rgb[1], self.params.accent_rgb[2], 1.0],
            screen_px: [
                screen_descriptor.size_in_pixels[0].max(1) as f32,
                screen_descriptor.size_in_pixels[1].max(1) as f32,
                self.params.intensity,
                1.0,
            ],
        };
        queue.write_buffer(&res.uniform_buf, (slot as u64) * UNIFORM_STRIDE, bytemuck::bytes_of(&u));
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        callback_resources: &egui_wgpu::CallbackResources,
    ) {
        let Some(res) = callback_resources.get::<UiFxGpuResources>() else { return; };
        let dyn_offset = (self.slot.load(Ordering::Relaxed) as u64 * UNIFORM_STRIDE) as u32;
        render_pass.set_pipeline(&res.fx_pipeline);
        render_pass.set_bind_group(0, &res.bind_group, &[dyn_offset]);
        render_pass.draw(0..6, 0..1);
    }
}

/// Paint one dynamic GPU UI FX rectangle (`BackdropBlur` / `GoldSheen` / `InkReveal` / `JadeRipple`).
pub fn paint_ui_fx_rect(painter: &egui::Painter, rect: egui::Rect, params: UiFxParams) {
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let cb = egui_wgpu::Callback::new_paint_callback(
        rect,
        UiFxPaintCallback { rect, params, slot: AtomicU32::new(0) },
    );
    painter.add(egui::Shape::Callback(cb));
}
