//! Zero-Bone Static VFX GPU Instancing (`InstanceBuffer`, no `BonePalette` upload)
//! and stable back-to-front view-space Z depth sorting for translucent passes.

use bytemuck::{Pod, Zeroable};

use crate::render_core::{EntityUniform, GpuVertex};

/// Per-instance GPU data (`112` bytes) bound at vertex slot 1 (`locations 5..=11`, WebGL2-safe).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct VfxInstanceRaw {
    pub model_cols: [[f32; 4]; 4],
    pub dye_tint: [f32; 4],
    pub grade_rim: [f32; 4],
    pub shadow_and_phase: [f32; 4],
}

impl VfxInstanceRaw {
    pub const STRIDE: u64 = std::mem::size_of::<Self>() as u64;

    pub fn from_entity_uniform(u: &EntityUniform) -> Self {
        Self {
            model_cols: u.model,
            dye_tint: u.dye_tint,
            grade_rim: u.grade_rim,
            shadow_and_phase: u.shadow_and_phase,
        }
    }
}

/// Returns true for zero-bone synthetic VFX draws eligible for `InstanceBuffer` fast-path batching
/// (all `__vfx_fx__:*` circles, barriers, slashes, bursts, orbs, beams, cracks & hit spark crosses).
pub fn is_instanced_static_vfx(asset_id: &str, bone_count: usize, has_dynamic_mesh: bool) -> bool {
    !has_dynamic_mesh && bone_count <= 1 && asset_id.starts_with("__vfx_fx__:")
}

/// Stable back-to-front sort by right-handed camera view-space Z (farthest / most-negative Z first).
pub fn sort_translucent_back_to_front<T>(items: &mut [(f32, T)]) {
    items.sort_by(|(za, _), (zb, _)| za.total_cmp(zb));
}

pub(crate) struct InstancedVfxState {
    pub(crate) translucent_pipeline: wgpu::RenderPipeline,
    pub(crate) additive_pipeline: wgpu::RenderPipeline,
    pub(crate) instance_buf: wgpu::Buffer,
    capacity: usize,
}

impl InstancedVfxState {
    pub(crate) fn new(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        camera_bgl: &wgpu::BindGroupLayout,
        vbuf_layout: wgpu::VertexBufferLayout<'_>,
        scene_format: wgpu::TextureFormat,
        depth_fmt: wgpu::TextureFormat,
        additive_blend: wgpu::BlendState,
    ) -> Self {
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("instanced_vfx_layout"),
            bind_group_layouts: &[Some(camera_bgl)],
            immediate_size: 0,
        });

        let inst_attrs = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 5 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 6 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 7 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 48, shader_location: 8 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 64, shader_location: 9 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 80, shader_location: 10 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 96, shader_location: 11 },
        ];
        let inst_layout = wgpu::VertexBufferLayout {
            array_stride: VfxInstanceRaw::STRIDE,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &inst_attrs,
        };

        let make_pipe = |label: &str, blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs_vfx_instanced"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[Some(vbuf_layout.clone()), Some(inst_layout.clone())],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: depth_fmt,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some("fs_vfx_instanced"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: scene_format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };

        let translucent_pipeline =
            make_pipe("instanced_vfx_translucent_pipeline", wgpu::BlendState::ALPHA_BLENDING);
        let additive_pipeline = make_pipe("instanced_vfx_additive_pipeline", additive_blend);

        let initial_cap = 256usize;
        let instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("instanced_vfx_buf"),
            size: (initial_cap as u64) * VfxInstanceRaw::STRIDE,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let _ = GpuVertex::STRIDE;
        Self {
            translucent_pipeline,
            additive_pipeline,
            instance_buf,
            capacity: initial_cap,
        }
    }

    pub(crate) fn upload_instances(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        instances: &[VfxInstanceRaw],
    ) {
        if instances.is_empty() {
            return;
        }
        if instances.len() > self.capacity {
            let new_cap = instances.len().next_power_of_two().max(256);
            self.instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("instanced_vfx_buf"),
                size: (new_cap as u64) * VfxInstanceRaw::STRIDE,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.capacity = new_cap;
        }
        queue.write_buffer(&self.instance_buf, 0, bytemuck::cast_slice(instances));
    }
}
