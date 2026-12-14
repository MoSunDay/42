//! GPU depth target, entity uniform slot pool, mesh upload & procedural atlas sync.

use crate::atlas::ProceduralAtlas;
use crate::render_core::{BonePaletteUniform, CompiledMeshData, EntityUniform};

use super::{CachedDepthTarget, EntityUniformSlot, GpuAtlasTexture, GpuMesh, WgpuRenderer};

impl WgpuRenderer {
    pub(super) fn ensure_depth_target(&mut self, width: u32, height: u32) {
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
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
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

    pub(super) fn ensure_entity_slots(&mut self, needed: usize) {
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
            let static_bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("entity_static_bg"),
                layout: &self.entity_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: entity_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: self.identity_palette_buf.as_entire_binding(),
                    },
                ],
            });
            self.entity_slots.push(EntityUniformSlot {
                entity_buf,
                palette_buf,
                bind_group,
                static_bind_group,
            });
        }
    }

    pub(super) fn upsert_dynamic_gpu_mesh(&mut self, compiled: &CompiledMeshData) {
        self.gpu_meshes.remove(&compiled.asset_id);
        self.ensure_gpu_mesh(compiled);
    }

    pub(super) fn ensure_gpu_mesh(&mut self, compiled: &CompiledMeshData) {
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

        let (additive_vb, additive_ib, additive_index_count) =
            if !compiled.additive_vertices.is_empty() && !compiled.additive_indices.is_empty() {
                (
                    Some(upload_buf(
                        "mesh_additive_vfx_vb",
                        bytemuck::cast_slice(&compiled.additive_vertices),
                        wgpu::BufferUsages::VERTEX,
                    )),
                    Some(upload_buf(
                        "mesh_additive_vfx_ib",
                        bytemuck::cast_slice(&compiled.additive_indices),
                        wgpu::BufferUsages::INDEX,
                    )),
                    compiled.additive_indices.len() as u32,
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
                additive_vb,
                additive_ib,
                additive_index_count,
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

}
