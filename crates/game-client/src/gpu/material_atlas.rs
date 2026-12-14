//! Multi-channel procedural GPU material texture atlas (`Albedo` / `Normal` / `ORM` / `Emissive`)
//! with periodic wrap-border gutters for seamless tiled sampling on WebGPU & WebGL2 (`texture_2d`).

use bytemuck::{Pod, Zeroable};

/// Default atlas grid dimension (`4 x 4 = 16` slots; slot `0` = untextured, slots `1..=16` = tiles).
pub const DEFAULT_ATLAS_GRID: u32 = 4;
/// Outer tile size in texels (`128 x 128` -> `512 x 512` power-of-two atlas for WebGL2).
pub const DEFAULT_TILE_PX: u32 = 128;
/// Periodic wrap gutter in texels on each side of a tile to prevent linear-filter edge bleeding.
pub const DEFAULT_PAD_PX: u32 = 4;

/// Four-channel procedural material tile pixels uploaded into one atlas slot (`1..=N`).
#[derive(Debug, Clone)]
pub struct MaterialTilePixels {
    pub width: u32,
    pub height: u32,
    /// `RGB` base color tint + `A` blend strength over vertex albedo (`255` = full texture).
    pub albedo_rgba: Vec<u8>,
    /// Tangent-space normal map (`[128, 128, 255, 255]` = flat `(0, 0, 1)`).
    pub normal_rgba: Vec<u8>,
    /// `R` = AO (`255` = unoccluded), `G` = roughness scale (`255` = 1.0), `B` = metallic, `A` = mask.
    pub orm_rgba: Vec<u8>,
    /// `RGB` emissive tint + `A` selective bloom/emissive intensity.
    pub emissive_rgba: Vec<u8>,
}

impl MaterialTilePixels {
    /// Construct a neutral pass-through tile (`albedo=white`, `normal=flat`, `orm=unoccluded`, `emissive=0`).
    pub fn neutral(size: u32) -> Self {
        let s = size.max(4);
        let n = (s * s) as usize;
        let mut normal_rgba = Vec::with_capacity(n * 4);
        let mut orm_rgba = Vec::with_capacity(n * 4);
        for _ in 0..n {
            normal_rgba.extend_from_slice(&[128, 128, 255, 255]);
            orm_rgba.extend_from_slice(&[255, 255, 0, 0]);
        }
        Self {
            width: s,
            height: s,
            albedo_rgba: vec![255; n * 4],
            normal_rgba,
            orm_rgba,
            emissive_rgba: vec![0; n * 4],
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.width == 0 || self.height == 0 {
            return Err("MaterialTilePixels dimensions must be > 0".into());
        }
        let expected = (self.width as usize) * (self.height as usize) * 4;
        if self.albedo_rgba.len() != expected
            || self.normal_rgba.len() != expected
            || self.orm_rgba.len() != expected
            || self.emissive_rgba.len() != expected
        {
            return Err(format!(
                "MaterialTilePixels buffer length mismatch: expected {expected} bytes per channel"
            ));
        }
        Ok(())
    }
}

/// GPU uniform describing the multi-channel material atlas grid & shading modulation weights.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct MaterialAtlasUniform {
    /// `[grid_cols, grid_rows, tile_px, pad_px]`
    pub grid_params: [f32; 4],
    /// `[enabled (1.0/0.0), normal_strength, ao_strength, max_slot]`
    pub flags: [f32; 4],
}

/// Pure function: copy `src` into atlas slot `slot_idx` (0-based) with periodic wrap-border gutters
/// so linear sampling with `fract(uv)` never bleeds across neighboring material tiles.
#[allow(clippy::too_many_arguments)]
pub fn blit_tile_with_wrap_padding(
    dst: &mut [u8],
    atlas_w: u32,
    slot_idx: u32,
    grid_cols: u32,
    tile_px: u32,
    pad_px: u32,
    src: &[u8],
    src_w: u32,
    src_h: u32,
) {
    let inner = tile_px.saturating_sub(pad_px * 2).max(1);
    let col = slot_idx % grid_cols.max(1);
    let row = slot_idx / grid_cols.max(1);
    let origin_x = col * tile_px;
    let origin_y = row * tile_px;

    for ty in 0..tile_px {
        let iy = (ty as i32 - pad_px as i32).rem_euclid(inner as i32) as u32;
        let sy = ((iy as u64 * src_h as u64) / inner as u64).min(src_h.saturating_sub(1) as u64) as u32;
        for tx in 0..tile_px {
            let ix = (tx as i32 - pad_px as i32).rem_euclid(inner as i32) as u32;
            let sx = ((ix as u64 * src_w as u64) / inner as u64).min(src_w.saturating_sub(1) as u64) as u32;
            let s_off = ((sy * src_w + sx) * 4) as usize;
            let d_off = (((origin_y + ty) * atlas_w + (origin_x + tx)) * 4) as usize;
            if s_off + 4 <= src.len() && d_off + 4 <= dst.len() {
                dst[d_off..d_off + 4].copy_from_slice(&src[s_off..s_off + 4]);
            }
        }
    }
}

/// CPU backing store for the 4-channel material texture atlas.
#[derive(Debug, Clone)]
pub struct MaterialAtlasCpu {
    pub grid_cols: u32,
    pub grid_rows: u32,
    pub tile_px: u32,
    pub pad_px: u32,
    pub width: u32,
    pub height: u32,
    pub albedo: Vec<u8>,
    pub normal: Vec<u8>,
    pub orm: Vec<u8>,
    pub emissive: Vec<u8>,
    pub active_slots: u32,
    pub dirty: bool,
}

impl MaterialAtlasCpu {
    pub fn new(grid_cols: u32, grid_rows: u32, tile_px: u32, pad_px: u32) -> Self {
        let cols = grid_cols.max(1);
        let rows = grid_rows.max(1);
        let tpx = tile_px.max(16);
        let pad = pad_px.min(tpx / 4);
        let width = cols * tpx;
        let height = rows * tpx;
        let count = (width * height) as usize;
        let mut normal = Vec::with_capacity(count * 4);
        let mut orm = Vec::with_capacity(count * 4);
        for _ in 0..count {
            normal.extend_from_slice(&[128, 128, 255, 255]);
            orm.extend_from_slice(&[255, 255, 0, 0]);
        }
        Self {
            grid_cols: cols,
            grid_rows: rows,
            tile_px: tpx,
            pad_px: pad,
            width,
            height,
            albedo: vec![255; count * 4],
            normal,
            orm,
            emissive: vec![0; count * 4],
            active_slots: 0,
            dirty: true,
        }
    }

    pub fn default_guofeng() -> Self {
        Self::new(DEFAULT_ATLAS_GRID, DEFAULT_ATLAS_GRID, DEFAULT_TILE_PX, DEFAULT_PAD_PX)
    }

    pub fn max_slots(&self) -> u16 {
        (self.grid_cols * self.grid_rows).min(u16::MAX as u32) as u16
    }

    /// Write a 1-based material slot (`1..=max_slots()`) into all 4 atlas channels with wrap gutters.
    pub fn upsert_slot(&mut self, slot_id: u16, tile: &MaterialTilePixels) -> Result<(), String> {
        tile.validate()?;
        if slot_id == 0 || slot_id > self.max_slots() {
            return Err(format!(
                "Material atlas slot_id {slot_id} out of range 1..={}",
                self.max_slots()
            ));
        }
        let idx = (slot_id - 1) as u32;
        blit_tile_with_wrap_padding(
            &mut self.albedo, self.width, idx, self.grid_cols, self.tile_px, self.pad_px,
            &tile.albedo_rgba, tile.width, tile.height,
        );
        blit_tile_with_wrap_padding(
            &mut self.normal, self.width, idx, self.grid_cols, self.tile_px, self.pad_px,
            &tile.normal_rgba, tile.width, tile.height,
        );
        blit_tile_with_wrap_padding(
            &mut self.orm, self.width, idx, self.grid_cols, self.tile_px, self.pad_px,
            &tile.orm_rgba, tile.width, tile.height,
        );
        blit_tile_with_wrap_padding(
            &mut self.emissive, self.width, idx, self.grid_cols, self.tile_px, self.pad_px,
            &tile.emissive_rgba, tile.width, tile.height,
        );
        self.active_slots = self.active_slots.max(slot_id as u32);
        self.dirty = true;
        Ok(())
    }

    pub fn to_uniform(&self) -> MaterialAtlasUniform {
        MaterialAtlasUniform {
            grid_params: [
                self.grid_cols as f32,
                self.grid_rows as f32,
                self.tile_px as f32,
                self.pad_px as f32,
            ],
            flags: [
                if self.active_slots > 0 { 1.0 } else { 0.0 },
                1.0,
                1.0,
                self.max_slots() as f32,
            ],
        }
    }
}

/// GPU-side 4-texture material atlas bind group (`@group(2)`).
pub struct GpuMaterialAtlas {
    pub bind_group_layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
    uniform_buf: wgpu::Buffer,
    albedo_tex: wgpu::Texture,
    normal_tex: wgpu::Texture,
    orm_tex: wgpu::Texture,
    emissive_tex: wgpu::Texture,
    width: u32,
    height: u32,
    pub upload_count: u64,
}

impl GpuMaterialAtlas {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, cpu: &mut MaterialAtlasCpu) -> Self {
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("material_atlas_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                tex_entry(1),
                tex_entry(2),
                tex_entry(3),
                tex_entry(4),
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("material_atlas_uniform_buf"),
            size: std::mem::size_of::<MaterialAtlasUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let albedo_tex = create_rgba_tex(device, "mat_atlas_albedo", cpu.width, cpu.height);
        let normal_tex = create_rgba_tex(device, "mat_atlas_normal", cpu.width, cpu.height);
        let orm_tex = create_rgba_tex(device, "mat_atlas_orm", cpu.width, cpu.height);
        let emissive_tex = create_rgba_tex(device, "mat_atlas_emissive", cpu.width, cpu.height);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mat_atlas_linear_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let av = albedo_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let nv = normal_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let ov = orm_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let ev = emissive_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("material_atlas_bg"),
            layout: &bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&av) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&nv) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&ov) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&ev) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });

        let mut this = Self {
            bind_group_layout,
            bind_group,
            uniform_buf,
            albedo_tex,
            normal_tex,
            orm_tex,
            emissive_tex,
            width: cpu.width,
            height: cpu.height,
            upload_count: 0,
        };
        this.sync_from_cpu(queue, cpu);
        this
    }

    pub fn bind_group(&self) -> &wgpu::BindGroup {
        &self.bind_group
    }

    pub fn sync_from_cpu(&mut self, queue: &wgpu::Queue, cpu: &mut MaterialAtlasCpu) -> bool {
        if !cpu.dirty || cpu.width != self.width || cpu.height != self.height {
            return false;
        }
        let uni = cpu.to_uniform();
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&uni));
        upload_rgba_tex(queue, &self.albedo_tex, cpu.width, cpu.height, &cpu.albedo);
        upload_rgba_tex(queue, &self.normal_tex, cpu.width, cpu.height, &cpu.normal);
        upload_rgba_tex(queue, &self.orm_tex, cpu.width, cpu.height, &cpu.orm);
        upload_rgba_tex(queue, &self.emissive_tex, cpu.width, cpu.height, &cpu.emissive);
        cpu.dirty = false;
        self.upload_count += 1;
        true
    }
}

fn tex_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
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

fn create_rgba_tex(device: &wgpu::Device, label: &str, width: u32, height: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn upload_rgba_tex(queue: &wgpu::Queue, tex: &wgpu::Texture, width: u32, height: u32, rgba: &[u8]) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_padding_mirrors_opposite_tile_edges() {
        let mut cpu = MaterialAtlasCpu::new(2, 2, 16, 2);
        let mut tile = MaterialTilePixels::neutral(12);
        // Mark top-left pixel red and bottom-right pixel blue
        tile.albedo_rgba[0..4].copy_from_slice(&[250, 10, 20, 255]);
        let br = (11 * 12 + 11) * 4;
        tile.albedo_rgba[br..br + 4].copy_from_slice(&[10, 20, 250, 255]);
        cpu.upsert_slot(1, &tile).expect("upsert slot 1");

        // Pixel at (pad-1, pad-1) = (1, 1) wraps to bottom-right of inner tile -> blue
        let p_tl_pad = (1 * cpu.width + 1) * 4;
        assert_eq!(&cpu.albedo[p_tl_pad as usize..p_tl_pad as usize + 4], &[10, 20, 250, 255]);
        // Pixel at (pad+12, pad+12) = (14, 14) wraps to top-left of inner tile -> red
        let p_br_pad = (14 * cpu.width + 14) * 4;
        assert_eq!(&cpu.albedo[p_br_pad as usize..p_br_pad as usize + 4], &[250, 10, 20, 255]);
        assert!(cpu.upsert_slot(0, &tile).is_err());
        assert!(cpu.upsert_slot(5, &tile).is_err());
    }
}
