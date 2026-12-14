//! 2.5D Orthographic Directional Soft Shadow Map (texel-snapped PCF) & Lightweight Depth SSAO.
//! Compatible with Native Vulkan/Metal/DX12, WebGPU, and WebGL2 (`downlevel_webgl2_defaults`).

use bytemuck::{Pod, Zeroable};
use xianforge_core::core::math3d::{Mat4, Vec3};

use crate::lighting::PointLightUniform;
use crate::render_core::{mat4_to_col_major, ortho_wgpu, Camera25D, GpuVertex};
use crate::rendering::shaders::SHADOW_SSAO_WGSL;

/// Default native shadow depth resolution (`1024 x 1024`; WebGL2 fallback uses `512 x 512`).
pub const DEFAULT_SHADOW_MAP_SIZE: u32 = 1024;
/// Orthographic camera depth span matching `Camera25D::view_and_proj` (`0.5..96.0`).
const ORTHO_DEPTH_SPAN: f32 = 95.5;

/// Tunable pure-data configuration for directional Guofeng shadows & contact SSAO.
#[derive(Debug, Clone, Copy)]
pub struct ShadowLightConfig {
    pub light_dir: [f32; 3],
    pub shadow_tint: [f32; 3],
    pub shadow_strength: f32,
    pub depth_bias: f32,
    pub shadow_enabled: bool,
    pub ssao_enabled: bool,
    pub ssao_strength: f32,
    pub ssao_radius_px: f32,
    pub ssao_tint: [f32; 3],
}

impl Default for ShadowLightConfig {
    fn default() -> Self {
        Self {
            light_dir: [0.46, 0.78, 0.42],
            shadow_tint: [0.46, 0.52, 0.72],
            shadow_strength: 0.44,
            depth_bias: 0.0022,
            shadow_enabled: true,
            ssao_enabled: true,
            ssao_strength: 0.36,
            ssao_radius_px: 7.0,
            ssao_tint: [0.42, 0.48, 0.66],
        }
    }
}

/// GPU uniform shared across shadow depth pass, main-pass `@group(3)` PCF sampling, and contact SSAO.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct ShadowLightUniform {
    pub light_view_proj: [[f32; 4]; 4],
    pub light_dir_bias: [f32; 4],
    pub shadow_tint_strength: [f32; 4],
    pub texel_and_ssao: [f32; 4],
    pub ssao_tint_bias: [f32; 4],
}

/// Pure function: compute a texel-snapped orthographic directional light view-projection matrix
/// centered around `cam_target` so panning the camera produces zero shadow-edge shimmering.
pub fn compute_snapped_ortho_shadow_matrix(
    cam_target: Vec3,
    half_height: f32,
    light_dir: Vec3,
    map_size: u32,
) -> Mat4 {
    let dir = if light_dir.len() > 1e-5 { light_dir.normalized() } else { Vec3::new(0.46, 0.78, 0.42).normalized() };
    let radius = (half_height * 2.15).clamp(6.0, 26.0);
    let dist = 32.0f32;
    let eye_raw = cam_target + dir * dist;
    let up_ref = if dir.y.abs() > 0.96 { Vec3::new(0.0, 0.0, 1.0) } else { Vec3::UP };
    let base_view = Mat4::look_at(eye_raw, cam_target, up_ref);

    // Snap world origin in light-view space to exact shadow texel increments
    let texel_world = (2.0 * radius) / map_size.max(64) as f32;
    let origin_ls = base_view.transform_point(Vec3::ZERO);
    let snap_x = (origin_ls.x / texel_world).round() * texel_world - origin_ls.x;
    let snap_y = (origin_ls.y / texel_world).round() * texel_world - origin_ls.y;
    let snap_mat = Mat4::trs([snap_x, snap_y, 0.0], [0.0; 3], [1.0; 3]);

    let proj = ortho_wgpu(radius, radius, 1.0, dist * 2.0 + 18.0);
    proj.mul(&snap_mat.mul(&base_view))
}

fn build_shadow_uniform(config: &ShadowLightConfig, camera: &Camera25D, map_size: u32) -> ShadowLightUniform {
    let ldir = Vec3::new(config.light_dir[0], config.light_dir[1], config.light_dir[2]).normalized();
    let lvp = compute_snapped_ortho_shadow_matrix(camera.target, camera.half_height, ldir, map_size);
    ShadowLightUniform {
        light_view_proj: mat4_to_col_major(&lvp),
        light_dir_bias: [ldir.x, ldir.y, ldir.z, config.depth_bias],
        shadow_tint_strength: [
            config.shadow_tint[0],
            config.shadow_tint[1],
            config.shadow_tint[2],
            if config.shadow_enabled { config.shadow_strength } else { 0.0 },
        ],
        texel_and_ssao: [
            1.0 / map_size as f32,
            if config.ssao_enabled { config.ssao_strength } else { 0.0 },
            config.ssao_radius_px,
            ORTHO_DEPTH_SPAN,
        ],
        ssao_tint_bias: [config.ssao_tint[0], config.ssao_tint[1], config.ssao_tint[2], 0.055],
    }
}

fn uniform_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn depth_tex_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Depth,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

/// Manages the `Depth32Float` directional shadow map, `@group(3)` PCF comparison bind group,
/// 4-bone skinned depth-only shadow pipeline, and multiplicative depth contact SSAO pass.
pub(crate) struct ShadowAndSsaoState {
    pub(crate) config: ShadowLightConfig,
    map_size: u32,
    shadow_uniform_buf: wgpu::Buffer,
    point_lights_buf: wgpu::Buffer,
    shadow_pass_bg: wgpu::BindGroup,
    pub(crate) shadow_sample_bgl: wgpu::BindGroupLayout,
    shadow_sample_bg: wgpu::BindGroup,
    shadow_depth_view: wgpu::TextureView,
    _shadow_depth_tex: wgpu::Texture,
    pub(crate) shadow_map_pipeline: wgpu::RenderPipeline,
    ssao_bgl: wgpu::BindGroupLayout,
    ssao_pipeline: wgpu::RenderPipeline,
    ssao_bg: Option<(u32, u32, wgpu::BindGroup)>,
}

impl ShadowAndSsaoState {
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        entity_bgl: &wgpu::BindGroupLayout,
        scene_format: wgpu::TextureFormat,
        is_webgl_fallback: bool,
    ) -> Self {
        let mut config = ShadowLightConfig::default();
        let map_size = if is_webgl_fallback { 512 } else { DEFAULT_SHADOW_MAP_SIZE };
        if is_webgl_fallback {
            config.ssao_radius_px = 5.0;
        }

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("guofeng_shadow_ssao_wgsl"),
            source: wgpu::ShaderSource::Wgsl(SHADOW_SSAO_WGSL.into()),
        });

        let shadow_uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("shadow_light_uniform_buf"),
            size: std::mem::size_of::<ShadowLightUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let point_lights_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("point_lights_uniform_buf"),
            size: std::mem::size_of::<PointLightUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&point_lights_buf, 0, bytemuck::bytes_of(&PointLightUniform::default()));

        let shadow_depth_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("guofeng_ortho_shadow_depth"),
            size: wgpu::Extent3d { width: map_size, height: map_size, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_depth_view = shadow_depth_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let cmp_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow_pcf_cmp_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        let shadow_pass_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow_pass_bgl"),
            entries: &[uniform_entry(0, wgpu::ShaderStages::VERTEX)],
        });
        let shadow_pass_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow_pass_bg"),
            layout: &shadow_pass_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: shadow_uniform_buf.as_entire_binding(),
            }],
        });

        let shadow_sample_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow_sample_bgl"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::FRAGMENT),
                depth_tex_entry(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                uniform_entry(3, wgpu::ShaderStages::FRAGMENT),
            ],
        });
        let shadow_sample_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow_sample_bg"),
            layout: &shadow_sample_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: shadow_uniform_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&shadow_depth_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&cmp_sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: point_lights_buf.as_entire_binding() },
            ],
        });

        let shadow_pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow_map_pipe_layout"),
            bind_group_layouts: &[Some(&shadow_pass_bgl), Some(entity_bgl)],
            immediate_size: 0,
        });
        let shadow_vattrs = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint32, offset: 52, shader_location: 4 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint32, offset: 80, shader_location: 14 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint32, offset: 84, shader_location: 15 },
        ];
        let shadow_map_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("guofeng_shadow_depth_pipeline"),
            layout: Some(&shadow_pipe_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_shadow_depth"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: GpuVertex::STRIDE,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &shadow_vattrs,
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState { constant: 2, slope_scale: 2.2, clamp: 0.0 },
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });

        let ssao_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ssao_bgl"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::FRAGMENT),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let ssao_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ssao_pipe_layout"),
            bind_group_layouts: &[Some(&ssao_bgl)],
            immediate_size: 0,
        });
        let mul_blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::Src,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let ssao_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("guofeng_ssao_contact_pipeline"),
            layout: Some(&ssao_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_ssao_fullscreen"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_ssao_contact"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: scene_format,
                    blend: Some(mul_blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let this = Self {
            config, map_size, shadow_uniform_buf, point_lights_buf, shadow_pass_bg,
            shadow_sample_bgl, shadow_sample_bg, shadow_depth_view,
            _shadow_depth_tex: shadow_depth_tex, shadow_map_pipeline, ssao_bgl,
            ssao_pipeline, ssao_bg: None,
        };
        this.upload_uniforms(queue, &Camera25D::default());
        this
    }

    pub(crate) fn upload_uniforms(&self, queue: &wgpu::Queue, camera: &Camera25D) {
        let sh_uni = build_shadow_uniform(&self.config, camera, self.map_size);
        queue.write_buffer(&self.shadow_uniform_buf, 0, bytemuck::bytes_of(&sh_uni));
    }

    pub(crate) fn upload_point_lights(&self, queue: &wgpu::Queue, lights: &PointLightUniform) {
        queue.write_buffer(&self.point_lights_buf, 0, bytemuck::bytes_of(lights));
    }

    pub(crate) fn shadow_depth_view(&self) -> &wgpu::TextureView { &self.shadow_depth_view }
    pub(crate) fn shadow_pass_bg(&self) -> &wgpu::BindGroup { &self.shadow_pass_bg }
    pub(crate) fn shadow_sample_bg(&self) -> &wgpu::BindGroup { &self.shadow_sample_bg }

    pub(crate) fn encode_ssao_pass(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        scene_view: &wgpu::TextureView,
        depth_view: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) {
        if !self.config.ssao_enabled || self.config.ssao_strength <= 0.001 {
            return;
        }
        let recreate = self.ssao_bg.as_ref().is_none_or(|(w, h, _)| *w != width || *h != height);
        if recreate {
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("ssao_bg"),
                layout: &self.ssao_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.shadow_uniform_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(depth_view) },
                ],
            });
            self.ssao_bg = Some((width, height, bg));
        }
        let (_, _, bg) = self.ssao_bg.as_ref().unwrap();
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("guofeng_ssao_contact_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: scene_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        rp.set_pipeline(&self.ssao_pipeline);
        rp.set_bind_group(0, bg, &[]);
        rp.draw(0..3, 0..1);
    }
}
