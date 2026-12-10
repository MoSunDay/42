//! Cross-platform `wgpu 30` 2.5D Guofeng GPU Renderer (Native Vulkan/Metal/DX12 + WASM WebGPU/WebGL2).
//!
//! Uploads `xianforge-core` procedural 3D IR vertex/index buffers ONCE per blueprint,
//! animates FK skeletons purely via GPU uniform bone palettes, drives dynamic dye tinting
//! and Lv7+ ignited potential flame auras in WGSL, and uploads `ProceduralAtlas` UI/icons
//! lazily to a GPU `wgpu::Texture`.

use std::collections::HashMap;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

use crate::atlas::ProceduralAtlas;
use crate::catalog::AssetCatalog;
use crate::render_core::{
    evaluate_bone_palette, BonePaletteUniform, Camera25D, CameraUniform, CompiledMeshData,
    EntityUniform, GpuVertex, ProceduralMeshCache, SceneDrawRequest, GUOFENG_25D_WGSL,
};

struct GpuMesh {
    opaque_vb: Option<wgpu::Buffer>,
    opaque_ib: Option<wgpu::Buffer>,
    opaque_index_count: u32,
    translucent_vb: Option<wgpu::Buffer>,
    translucent_ib: Option<wgpu::Buffer>,
    translucent_index_count: u32,
}

struct EntityUniformSlot {
    entity_buf: wgpu::Buffer,
    palette_buf: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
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
    camera_buf: wgpu::Buffer,
    camera_bg: wgpu::BindGroup,
    entity_slots: Vec<EntityUniformSlot>,
    gpu_meshes: HashMap<String, GpuMesh>,
    atlas_gpu: Option<GpuAtlasTexture>,
    depth_target: Option<CachedDepthTarget>,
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

        Self::from_device(device, queue, adapter_info, wgpu::TextureFormat::Rgba8Unorm)
    }

    /// Build all 4 Guofeng 2.5D GPU pipelines (`shadow`, `outline`, `opaque`, `translucent`) for `target_format`.
    pub fn from_device(
        device: wgpu::Device,
        queue: wgpu::Queue,
        adapter_info: wgpu::AdapterInfo,
        target_format: wgpu::TextureFormat,
    ) -> Result<Self, String> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("guofeng_25d_wgsl"),
            source: wgpu::ShaderSource::Wgsl(GUOFENG_25D_WGSL.into()),
        });

        let camera_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("camera_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let entity_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("entity_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("guofeng_25d_layout"),
            bind_group_layouts: &[Some(&camera_bgl), Some(&entity_bgl)],
            immediate_size: 0,
        });

        let vertex_attrs = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 12,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 24,
                shader_location: 2,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 36,
                shader_location: 3,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Uint32,
                offset: 52,
                shader_location: 4,
            },
        ];
        let vbuf_layout = wgpu::VertexBufferLayout {
            array_stride: GpuVertex::STRIDE,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &vertex_attrs,
        };

        let depth_fmt = wgpu::TextureFormat::Depth32Float;

        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("guofeng_shadow_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_shadow"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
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
                module: &shader,
                entry_point: Some("fs_shadow"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let outline_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("guofeng_outline_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_outline"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(vbuf_layout.clone())],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: Some(wgpu::Face::Front),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_fmt,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_outline"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let opaque_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("guofeng_opaque_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(vbuf_layout.clone())],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_fmt,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let translucent_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("guofeng_translucent_vfx_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(vbuf_layout)],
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
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let camera_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("camera_uniform_buf"),
            size: std::mem::size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let camera_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera_bg"),
            layout: &camera_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buf.as_entire_binding(),
            }],
        });

        Ok(Self {
            device,
            queue,
            adapter_info,
            entity_bgl,
            shadow_pipeline,
            outline_pipeline,
            opaque_pipeline,
            translucent_pipeline,
            camera_buf,
            camera_bg,
            entity_slots: Vec::new(),
            gpu_meshes: HashMap::new(),
            atlas_gpu: None,
            depth_target: None,
            atlas_upload_count: 0,
        })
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

    fn ensure_depth_target(&mut self, width: u32, height: u32) {
        let recreate = self
            .depth_target
            .as_ref()
            .is_none_or(|d| d.width != width || d.height != height);
        if recreate {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("guofeng_depth_32f"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth32Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            self.depth_target = Some(CachedDepthTarget {
                width,
                height,
                _texture: texture,
                view,
            });
        }
    }

    fn ensure_entity_slots(&mut self, needed: usize) {
        while self.entity_slots.len() < needed {
            let entity_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("entity_uniform_buf"),
                size: std::mem::size_of::<EntityUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let palette_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("bone_palette_buf"),
                size: std::mem::size_of::<BonePaletteUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("entity_bg"),
                layout: &self.entity_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: entity_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: palette_buf.as_entire_binding(),
                    },
                ],
            });
            self.entity_slots.push(EntityUniformSlot {
                entity_buf,
                palette_buf,
                bind_group,
            });
        }
    }

    fn ensure_gpu_mesh(&mut self, compiled: &CompiledMeshData) {
        if self.gpu_meshes.contains_key(&compiled.asset_id) {
            return;
        }
        let upload_buf = |label: &str, bytes: &[u8], usage: wgpu::BufferUsages| -> wgpu::Buffer {
            let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: bytes.len().max(4) as u64,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            if !bytes.is_empty() {
                self.queue.write_buffer(&buf, 0, bytes);
            }
            buf
        };

        let (opaque_vb, opaque_ib, opaque_index_count) =
            if !compiled.opaque_vertices.is_empty() && !compiled.opaque_indices.is_empty() {
                (
                    Some(upload_buf(
                        "mesh_opaque_vb",
                        bytemuck::cast_slice(&compiled.opaque_vertices),
                        wgpu::BufferUsages::VERTEX,
                    )),
                    Some(upload_buf(
                        "mesh_opaque_ib",
                        bytemuck::cast_slice(&compiled.opaque_indices),
                        wgpu::BufferUsages::INDEX,
                    )),
                    compiled.opaque_indices.len() as u32,
                )
            } else {
                (None, None, 0)
            };

        let (translucent_vb, translucent_ib, translucent_index_count) =
            if !compiled.translucent_vertices.is_empty() && !compiled.translucent_indices.is_empty()
            {
                (
                    Some(upload_buf(
                        "mesh_vfx_vb",
                        bytemuck::cast_slice(&compiled.translucent_vertices),
                        wgpu::BufferUsages::VERTEX,
                    )),
                    Some(upload_buf(
                        "mesh_vfx_ib",
                        bytemuck::cast_slice(&compiled.translucent_indices),
                        wgpu::BufferUsages::INDEX,
                    )),
                    compiled.translucent_indices.len() as u32,
                )
            } else {
                (None, None, 0)
            };

        self.gpu_meshes.insert(
            compiled.asset_id.clone(),
            GpuMesh {
                opaque_vb,
                opaque_ib,
                opaque_index_count,
                translucent_vb,
                translucent_ib,
                translucent_index_count,
            },
        );
    }

    /// Upload on-demand procedural 9-Slice UI & 128px item icon atlas to GPU Texture when dirty.
    pub fn sync_atlas(&mut self, atlas: &mut ProceduralAtlas) -> bool {
        if !atlas.dirty && self.atlas_gpu.is_some() {
            return false;
        }
        let recreate = self
            .atlas_gpu
            .as_ref()
            .is_none_or(|g| g.width != atlas.width || g.height != atlas.height);
        if recreate {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("xianmeng_procedural_atlas"),
                size: wgpu::Extent3d {
                    width: atlas.width,
                    height: atlas.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            self.atlas_gpu = Some(GpuAtlasTexture {
                width: atlas.width,
                height: atlas.height,
                texture,
                _view: view,
            });
        }
        if let Some(ref gpu_tex) = self.atlas_gpu {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &gpu_tex.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &atlas.pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(atlas.width * 4),
                    rows_per_image: Some(atlas.height),
                },
                wgpu::Extent3d {
                    width: atlas.width,
                    height: atlas.height,
                    depth_or_array_layers: 1,
                },
            );
            atlas.dirty = false;
            self.atlas_upload_count += 1;
            return true;
        }
        false
    }

    fn encode_scene_passes(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        color_view: &wgpu::TextureView,
        catalog: &AssetCatalog,
        mesh_cache: &mut ProceduralMeshCache,
        width: u32,
        height: u32,
        camera: &Camera25D,
        time_sec: f32,
        clear_rgba: [f64; 4],
        draws: &[SceneDrawRequest],
    ) -> Result<FrameDrawStats, String> {
        let w = width.max(16);
        let h = height.max(16);
        self.ensure_depth_target(w, h);
        self.ensure_entity_slots(draws.len());

        let mut prepared_ids = Vec::with_capacity(draws.len());
        for (slot_idx, req) in draws.iter().enumerate() {
            let (model, compiled) = mesh_cache.get_or_compile(catalog, &req.asset_id)?;
            let entity_uni = req.to_entity_uniform(compiled);
            let palette_uni = evaluate_bone_palette(
                model,
                &compiled.bone_names,
                req.anim_name.as_deref(),
                req.time_sec,
            );
            let compiled_clone = if !self.gpu_meshes.contains_key(&compiled.asset_id) {
                Some(compiled.clone())
            } else {
                None
            };
            if let Some(c) = compiled_clone {
                self.ensure_gpu_mesh(&c);
            }
            let slot = &self.entity_slots[slot_idx];
            self.queue
                .write_buffer(&slot.entity_buf, 0, bytemuck::bytes_of(&entity_uni));
            self.queue
                .write_buffer(&slot.palette_buf, 0, bytemuck::bytes_of(&palette_uni));
            prepared_ids.push((req.asset_id.clone(), req.cast_shadow));
        }

        let cam_uni = camera.to_uniform(w, h, time_sec);
        self.queue
            .write_buffer(&self.camera_buf, 0, bytemuck::bytes_of(&cam_uni));

        let depth_view = &self.depth_target.as_ref().expect("depth target").view;
        let mut draw_calls = 0usize;
        let mut triangles_submitted = 0usize;

        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("guofeng_25d_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: clear_rgba[0],
                            g: clear_rgba[1],
                            b: clear_rgba[2],
                            a: clear_rgba[3],
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            rp.set_bind_group(0, &self.camera_bg, &[]);

            // Pass 1: Soft elliptical ground contact shadows
            rp.set_pipeline(&self.shadow_pipeline);
            for (slot_idx, (_, cast_shadow)) in prepared_ids.iter().enumerate() {
                if *cast_shadow {
                    rp.set_bind_group(1, &self.entity_slots[slot_idx].bind_group, &[]);
                    rp.draw(0..6, 0..1);
                    draw_calls += 1;
                    triangles_submitted += 2;
                }
            }

            // Pass 2: Hue-tinted Guofeng ink outlines
            rp.set_pipeline(&self.outline_pipeline);
            for (slot_idx, (asset_id, _)) in prepared_ids.iter().enumerate() {
                if let Some(gm) = self.gpu_meshes.get(asset_id) {
                    if let (Some(vb), Some(ib)) = (&gm.opaque_vb, &gm.opaque_ib) {
                        rp.set_bind_group(1, &self.entity_slots[slot_idx].bind_group, &[]);
                        rp.set_vertex_buffer(0, vb.slice(..));
                        rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                        rp.draw_indexed(0..gm.opaque_index_count, 0, 0..1);
                        draw_calls += 1;
                        triangles_submitted += (gm.opaque_index_count / 3) as usize;
                    }
                }
            }

            // Pass 3: Opaque 6-material Guofeng shading pass
            rp.set_pipeline(&self.opaque_pipeline);
            for (slot_idx, (asset_id, _)) in prepared_ids.iter().enumerate() {
                if let Some(gm) = self.gpu_meshes.get(asset_id) {
                    if let (Some(vb), Some(ib)) = (&gm.opaque_vb, &gm.opaque_ib) {
                        rp.set_bind_group(1, &self.entity_slots[slot_idx].bind_group, &[]);
                        rp.set_vertex_buffer(0, vb.slice(..));
                        rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                        rp.draw_indexed(0..gm.opaque_index_count, 0, 0..1);
                        draw_calls += 1;
                        triangles_submitted += (gm.opaque_index_count / 3) as usize;
                    }
                }
            }

            // Pass 4: Translucent emissive VFX / flame / aura pass
            rp.set_pipeline(&self.translucent_pipeline);
            for (slot_idx, (asset_id, _)) in prepared_ids.iter().enumerate() {
                if let Some(gm) = self.gpu_meshes.get(asset_id) {
                    if let (Some(vb), Some(ib)) = (&gm.translucent_vb, &gm.translucent_ib) {
                        rp.set_bind_group(1, &self.entity_slots[slot_idx].bind_group, &[]);
                        rp.set_vertex_buffer(0, vb.slice(..));
                        rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                        rp.draw_indexed(0..gm.translucent_index_count, 0, 0..1);
                        draw_calls += 1;
                        triangles_submitted += (gm.translucent_index_count / 3) as usize;
                    }
                }
            }
        }

        Ok(FrameDrawStats {
            draw_calls,
            triangles_submitted,
            gpu_mesh_count: self.gpu_meshes.len(),
        })
    }

    /// Render a live 60 FPS frame directly into a swapchain / WebGPU / WebGL2 `TextureView`.
    pub fn render_to_surface_view(
        &mut self,
        color_view: &wgpu::TextureView,
        catalog: &AssetCatalog,
        mesh_cache: &mut ProceduralMeshCache,
        width: u32,
        height: u32,
        camera: &Camera25D,
        time_sec: f32,
        clear_rgba: [f64; 4],
        draws: &[SceneDrawRequest],
    ) -> Result<FrameDrawStats, String> {
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("guofeng_25d_surface_encoder"),
            });
        let stats = self.encode_scene_passes(
            &mut encoder,
            color_view,
            catalog,
            mesh_cache,
            width,
            height,
            camera,
            time_sec,
            clear_rgba,
            draws,
        )?;
        self.queue.submit(std::iter::once(encoder.finish()));
        Ok(stats)
    }

    /// Execute full 4-pass 2.5D Guofeng GPU render into an offscreen RGBA8 texture and read back pixels.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn render_scene_offscreen(
        &mut self,
        catalog: &AssetCatalog,
        mesh_cache: &mut ProceduralMeshCache,
        width: u32,
        height: u32,
        camera: &Camera25D,
        time_sec: f32,
        clear_rgba: [f64; 4],
        draws: &[SceneDrawRequest],
    ) -> Result<RenderedFrame, String> {
        let t0 = Instant::now();
        let w = width.max(16);
        let h = height.max(16);

        let color_tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen_color"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let color_view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("guofeng_25d_offscreen_encoder"),
            });

        let stats = self.encode_scene_passes(
            &mut encoder,
            &color_view,
            catalog,
            mesh_cache,
            w,
            h,
            camera,
            time_sec,
            clear_rgba,
            draws,
        )?;

        let unpadded_bpr = w * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bpr = unpadded_bpr.div_ceil(align) * align;
        let staging_size = (padded_bpr as u64) * (h as u64);

        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback_staging"),
            size: staging_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &color_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );

        self.queue.submit(std::iter::once(encoder.finish()));

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| format!("wgpu device poll failed: {e:?}"))?;
        rx.recv()
            .map_err(|e| format!("Readback channel failed: {e}"))?
            .map_err(|e| format!("Staging buffer map failed: {e:?}"))?;

        let mapped = slice
            .get_mapped_range()
            .map_err(|e| format!("get_mapped_range failed: {e:?}"))?;
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        let bg_r = (clear_rgba[0] * 255.0).round() as i32;
        let bg_g = (clear_rgba[1] * 255.0).round() as i32;
        let bg_b = (clear_rgba[2] * 255.0).round() as i32;
        let mut non_bg_pixels = 0usize;

        for row in 0..h as usize {
            let start = row * padded_bpr as usize;
            let row_slice = &mapped[start..start + unpadded_bpr as usize];
            rgba.extend_from_slice(row_slice);
            for px in row_slice.chunks_exact(4) {
                let diff = (px[0] as i32 - bg_r).abs()
                    + (px[1] as i32 - bg_g).abs()
                    + (px[2] as i32 - bg_b).abs();
                if diff > 12 {
                    non_bg_pixels += 1;
                }
            }
        }
        drop(mapped);
        staging.unmap();

        Ok(RenderedFrame {
            width: w,
            height: h,
            rgba,
            non_bg_pixels,
            draw_calls: stats.draw_calls,
            triangles_submitted: stats.triangles_submitted,
            elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
            adapter_name: self.adapter_info.name.clone(),
            gpu_mesh_count: stats.gpu_mesh_count,
        })
    }
}

/// Build an immediate-mode `egui` HUD diagnostic frame reporting procedural render & audio telemetry.
#[cfg(not(target_arch = "wasm32"))]
pub fn run_egui_diagnostics_frame(ctx: &egui::Context, diag: &EngineDiagnostics) -> usize {
    let raw_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 720.0),
        )),
        ..Default::default()
    };
    let mut output = ctx.run_ui(raw_input, |ui| {
        egui::Window::new("仙盟问道 · 零巨图渲染引擎状态").show(ui.ctx(), |ui| {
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
