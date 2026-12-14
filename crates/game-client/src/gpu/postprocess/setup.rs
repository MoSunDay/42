//! GPU pipeline, sampler, uniform buffer and bind group layout setup for `PostProcessState`.

use super::color_grading::{create_lut_texture, generate_identity_lut_strip};
use super::shaders::{POSTPROCESS_BLOOM_WGSL, POSTPROCESS_COMPOSITE_WGSL};
use super::{PostProcessConfig, PostProcessState, PostProcessUniform};

impl PostProcessState {
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene_format: wgpu::TextureFormat,
        target_format: wgpu::TextureFormat,
    ) -> Self {
        let hdr_enabled = scene_format == wgpu::TextureFormat::Rgba16Float;
        let config = PostProcessConfig::for_hdr(hdr_enabled);
        let identity_lut = generate_identity_lut_strip();
        let (lut_texture, lut_view) = create_lut_texture(device, queue, &identity_lut);

        let bloom_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("xianmotion_kawase_bloom_wgsl"),
            source: wgpu::ShaderSource::Wgsl(POSTPROCESS_BLOOM_WGSL.into()),
        });
        let composite_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("xianmotion_hdr_composite_wgsl"),
            source: wgpu::ShaderSource::Wgsl(POSTPROCESS_COMPOSITE_WGSL.into()),
        });

        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("postprocess_uniform_buf"),
            size: std::mem::size_of::<PostProcessUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let linear_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("postprocess_linear_clamp"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        let single_tex_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("postprocess_single_tex_bgl"),
            entries: &[
                uniform_entry(0),
                texture_entry(1),
                sampler_entry(2),
            ],
        });

        let composite_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("postprocess_composite_bgl"),
            entries: &[
                uniform_entry(0),
                texture_entry(1),
                texture_entry(2),
                sampler_entry(3),
                texture_entry(4),
            ],
        });

        let single_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("postprocess_bloom_layout"),
            bind_group_layouts: &[Some(&single_tex_bgl)],
            immediate_size: 0,
        });
        let composite_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("postprocess_composite_layout"),
            bind_group_layouts: &[Some(&composite_bgl)],
            immediate_size: 0,
        });

        let additive_blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };

        let prefilter_pipeline = make_fs_pipeline(
            device,
            "bloom_prefilter_pipeline",
            &single_layout,
            &bloom_shader,
            "fs_bloom_prefilter",
            scene_format,
            wgpu::BlendState::REPLACE,
        );
        let downsample_pipeline = make_fs_pipeline(
            device,
            "bloom_downsample_pipeline",
            &single_layout,
            &bloom_shader,
            "fs_bloom_downsample",
            scene_format,
            wgpu::BlendState::REPLACE,
        );
        let upsample_pipeline = make_fs_pipeline(
            device,
            "bloom_upsample_pipeline",
            &single_layout,
            &bloom_shader,
            "fs_bloom_upsample",
            scene_format,
            additive_blend,
        );
        let composite_pipeline = make_fs_pipeline(
            device,
            "hdr_composite_pipeline",
            &composite_layout,
            &composite_shader,
            "fs_composite",
            target_format,
            wgpu::BlendState::REPLACE,
        );
        let composite_over_pipeline = make_fs_pipeline(
            device,
            "hdr_composite_over_pipeline",
            &composite_layout,
            &composite_shader,
            "fs_composite_over",
            target_format,
            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
        );

        Self {
            scene_format,
            config,
            screen_fx: crate::screen_fx::ScreenPostFxFrame::default(),
            uniform_buf,
            linear_sampler,
            single_tex_bgl,
            composite_bgl,
            prefilter_pipeline,
            downsample_pipeline,
            upsample_pipeline,
            composite_pipeline,
            composite_over_pipeline,
            lut_texture,
            lut_view,
            targets: None,
        }
    }
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

fn make_fs_pipeline(
    device: &wgpu::Device,
    label: &str,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    entry: &str,
    format: wgpu::TextureFormat,
    blend: wgpu::BlendState,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs_fullscreen"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(entry),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}
