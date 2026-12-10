//! Platform-neutral (Native + WASM) 2.5D Guofeng GPU render data types, orthographic isometric
//! camera, GPU FK skeletal palette evaluator, and bounded procedural mesh cache.

use std::collections::{BTreeMap, HashMap};

use bytemuck::{Pod, Zeroable};
use game_data::Grade;
use xianforge_core::core::math3d::{Mat4, Vec3};
use xianforge_core::core::palette::{hex_to_rgb, rarity_palette};
use xianforge_core::AssetModel;

use crate::catalog::AssetCatalog;

/// Canonical WGSL shader source shared by Native `wgpu` and WASM WebGPU/WebGL2 backends.
pub const GUOFENG_25D_WGSL: &str = include_str!("shaders/guofeng_25d.wgsl");

/// Maximum hardware-skinned FK bones per procedural `AssetModel`.
pub const MAX_GPU_BONES: usize = 32;

/// Canonical Xianxia 2.5D isometric camera pitch angle (degrees).
pub const DEFAULT_ISOMETRIC_PITCH_DEG: f32 = 25.0;

/// Packed 64-byte GPU vertex uploaded directly from `xianforge-core` 3D IR (zero PNGs).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct GpuVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
    /// `[metallic, roughness, emissive, opacity]`
    pub mat_params: [f32; 4],
    /// `bits 0..3 = shader_id, bit 4 = unlit, bit 5 = outline, bits 8..15 = bone_index`
    pub flags_and_bone: u32,
    pub _pad: [u32; 2],
}

impl GpuVertex {
    pub const STRIDE: u64 = std::mem::size_of::<GpuVertex>() as u64;
}

/// Camera uniform buffer (`144` bytes, 16-byte aligned for WGSL).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct CameraUniform {
    pub view_proj: [[f32; 4]; 4],
    pub view_rot: [[f32; 4]; 4],
    /// `[time_sec, viewport_w, viewport_h, outline_px]`
    pub params: [f32; 4],
}

/// Per-entity shader parameters driving world transform, dynamic dye tint,
/// Lv7+ potential flame glow, C/B/A/S quality rim, and elliptical contact shadow.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct EntityUniform {
    pub model: [[f32; 4]; 4],
    pub dye_tint: [f32; 4],
    pub potential_glow: [f32; 4],
    pub grade_rim: [f32; 4],
    /// `[ground_y, shadow_radius, shadow_alpha, phase_time]`
    pub shadow_and_phase: [f32; 4],
}

/// GPU FK bone matrix palette (`32 * 64 = 2048` bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct BonePaletteUniform {
    pub bones: [[[f32; 4]; 4]; MAX_GPU_BONES],
}

impl Default for BonePaletteUniform {
    fn default() -> Self {
        let id = mat4_to_col_major(&Mat4::identity());
        Self { bones: [id; MAX_GPU_BONES] }
    }
}

/// Convert `xianforge-core`'s row-major `Mat4` to WGSL column-major `[[f32; 4]; 4]`.
#[inline]
pub fn mat4_to_col_major(m: &Mat4) -> [[f32; 4]; 4] {
    let a = m.m;
    [
        [a[0][0], a[1][0], a[2][0], a[3][0]],
        [a[0][1], a[1][1], a[2][1], a[3][1]],
        [a[0][2], a[1][2], a[2][2], a[3][2]],
        [a[0][3], a[1][3], a[2][3], a[3][3]],
    ]
}

/// Right-handed orthographic projection matrix mapping view-space depth `[-near, -far]` to `wgpu` NDC `[0, 1]`.
pub fn ortho_wgpu(half_w: f32, half_h: f32, near: f32, far: f32) -> Mat4 {
    let inv_w = 1.0 / half_w.max(1e-4);
    let inv_h = 1.0 / half_h.max(1e-4);
    let inv_d = 1.0 / (far - near).max(1e-4);
    Mat4 {
        m: [
            [inv_w, 0.0, 0.0, 0.0],
            [0.0, inv_h, 0.0, 0.0],
            [0.0, 0.0, -inv_d, -near * inv_d],
            [0.0, 0.0, 0.0, 1.0],
        ],
    }
}

/// 2.5D orthographic isometric camera locked to Xianxia 25° pitch.
#[derive(Debug, Clone, Copy)]
pub struct Camera25D {
    pub target: Vec3,
    pub half_height: f32,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub distance: f32,
    pub outline_px: f32,
}

impl Default for Camera25D {
    fn default() -> Self {
        Self {
            target: Vec3::new(0.0, 0.75, 0.0),
            half_height: 3.4,
            yaw_deg: 0.0,
            pitch_deg: DEFAULT_ISOMETRIC_PITCH_DEG,
            distance: 18.0,
            outline_px: 1.25,
        }
    }
}

impl Camera25D {
    pub fn to_uniform(&self, viewport_w: u32, viewport_h: u32, time_sec: f32) -> CameraUniform {
        let aspect = (viewport_w.max(1) as f32) / (viewport_h.max(1) as f32);
        let half_h = self.half_height.max(0.25);
        let half_w = half_h * aspect;
        let view = Mat4::isometric_camera(self.yaw_deg, self.pitch_deg, self.target, self.distance);
        let proj = ortho_wgpu(half_w, half_h, 0.5, 96.0);
        let vp = proj.mul(&view);

        // Extract rotation-only 3x3 of view matrix into upper-left of 4x4 for view-space normals
        let mut vrot = Mat4::identity();
        for r in 0..3 {
            for c in 0..3 {
                vrot.m[r][c] = view.m[r][c];
            }
        }

        CameraUniform {
            view_proj: mat4_to_col_major(&vp),
            view_rot: mat4_to_col_major(&vrot),
            params: [time_sec, viewport_w as f32, viewport_h as f32, self.outline_px],
        }
    }
}

/// CPU-side GPU-ready mesh compiled once from a declarative `AssetModel`.
#[derive(Debug, Clone)]
pub struct CompiledMeshData {
    pub asset_id: String,
    pub category: String,
    pub opaque_vertices: Vec<GpuVertex>,
    pub opaque_indices: Vec<u32>,
    pub translucent_vertices: Vec<GpuVertex>,
    pub translucent_indices: Vec<u32>,
    pub bone_names: Vec<String>,
    pub ground_y: f32,
    pub shadow_radius: f32,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
}

impl CompiledMeshData {
    pub fn total_vertices(&self) -> usize {
        self.opaque_vertices.len() + self.translucent_vertices.len()
    }

    pub fn total_triangles(&self) -> usize {
        (self.opaque_indices.len() + self.translucent_indices.len()) / 3
    }
}

/// Convert a procedural `AssetModel` into GPU vertex/index buffers with per-vertex bone indices.
pub fn compile_model_to_gpu_mesh(model: &AssetModel) -> CompiledMeshData {
    let mut bone_names = Vec::new();
    let mut bone_index_map = BTreeMap::new();
    for bname in &model.bone_order {
        if bone_names.len() < MAX_GPU_BONES && !bone_index_map.contains_key(bname) {
            let idx = bone_names.len();
            bone_index_map.insert(bname.clone(), idx);
            bone_names.push(bname.clone());
        }
    }
    if bone_names.is_empty() {
        bone_names.push("root".to_string());
        bone_index_map.insert("root".to_string(), 0);
    }

    let mut opaque_vertices = Vec::new();
    let mut opaque_indices = Vec::new();
    let mut translucent_vertices = Vec::new();
    let mut translucent_indices = Vec::new();

    for part in &model.parts {
        // Keep base mesh visible across default idle/walk/battle poses; VFX parts are always included
        if part.vertices.is_empty() || part.faces.is_empty() {
            continue;
        }
        let bone_idx = (*bone_index_map.get(&part.bone).unwrap_or(&0)).min(MAX_GPU_BONES - 1) as u32;
        let shader_id = (part.material.shader as u32) & 0x0F;
        let unlit_bit = if part.material.unlit { 1u32 << 4 } else { 0 };
        let outline_bit = if part.material.outline { 1u32 << 5 } else { 0 };
        let flags_and_bone = shader_id | unlit_bit | outline_bit | (bone_idx << 8);

        let is_translucent = part.material.opacity < 0.99 || model.category == "vfx";
        let (verts_out, inds_out) = if is_translucent {
            (&mut translucent_vertices, &mut translucent_indices)
        } else {
            (&mut opaque_vertices, &mut opaque_indices)
        };

        let base_v = verts_out.len() as u32;
        for i in 0..part.vertices.len() {
            let v = part.vertices[i];
            let n = part.normals.get(i).copied().unwrap_or(Vec3::UP);
            let c = part.colors.get(i).copied().unwrap_or(Vec3::ONE);
            verts_out.push(GpuVertex {
                pos: [v.x, v.y, v.z],
                normal: [n.x, n.y, n.z],
                color: [c.x, c.y, c.z],
                mat_params: [
                    part.material.metallic,
                    part.material.roughness,
                    part.material.emissive,
                    part.material.opacity,
                ],
                flags_and_bone,
                _pad: [0, 0],
            });
        }
        for &[a, b, c] in &part.faces {
            inds_out.push(base_v + a);
            inds_out.push(base_v + b);
            inds_out.push(base_v + c);
        }
    }

    let (bmin, bmax) = model.rest_bounds();
    let horiz = (bmax.x - bmin.x).max(bmax.z - bmin.z);
    let shadow_radius = match model.category.as_str() {
        "character" | "npc" => 0.42,
        "creature" => (horiz * 0.46).clamp(0.28, 0.56),
        "scene" => (horiz * 0.45).clamp(0.40, 1.05),
        "item" => 0.28,
        _ => 0.0,
    };

    CompiledMeshData {
        asset_id: model.asset_id.clone(),
        category: model.category.clone(),
        opaque_vertices,
        opaque_indices,
        translucent_vertices,
        translucent_indices,
        bone_names,
        ground_y: bmin.y.min(0.0),
        shadow_radius,
        bounds_min: bmin,
        bounds_max: bmax,
    }
}

/// Evaluate GPU FK bone matrix palette for an `AssetModel` at animation `(anim_name, time_sec)`.
pub fn evaluate_bone_palette(
    model: &AssetModel,
    bone_names: &[String],
    anim_name: Option<&str>,
    time_sec: f32,
) -> BonePaletteUniform {
    let mut pose_ref = None;
    if let Some(an) = anim_name {
        if let Some(clip) = model.animations.get(an) {
            if !clip.frame_poses.is_empty() {
                let fps = clip.fps.max(1) as f32;
                let total = clip.frame_poses.len();
                let raw_frame = (time_sec.max(0.0) * fps) as usize;
                let frame_idx = if clip.loop_anim {
                    raw_frame % total
                } else {
                    raw_frame.min(total - 1)
                };
                pose_ref = Some(&clip.frame_poses[frame_idx]);
            }
        }
    }
    let mats = model.evaluate_bone_matrices(pose_ref);
    let mut palette = BonePaletteUniform::default();
    for (idx, bname) in bone_names.iter().take(MAX_GPU_BONES).enumerate() {
        if let Some(m) = mats.get(bname) {
            palette.bones[idx] = mat4_to_col_major(m);
        }
    }
    palette
}

/// High-level render draw command submitted by world/battle scenes every frame.
#[derive(Debug, Clone)]
pub struct SceneDrawRequest {
    pub asset_id: String,
    pub world_pos: [f32; 3],
    pub yaw_deg: f32,
    pub scale: f32,
    pub anim_name: Option<String>,
    pub time_sec: f32,
    /// Optional dynamic shader dye tint `[r, g, b, blend]` (zero image cost).
    pub dye_tint: [f32; 4],
    /// True when hero equips Lv7+ ignited potential gear -> drives live flame shader rim.
    pub potential_ignited: bool,
    /// Optional C/B/A/S quality highlight rim.
    pub grade_highlight: Option<Grade>,
    pub cast_shadow: bool,
}

impl SceneDrawRequest {
    pub fn new(asset_id: impl Into<String>, world_pos: [f32; 3]) -> Self {
        Self {
            asset_id: asset_id.into(),
            world_pos,
            yaw_deg: 0.0,
            scale: 1.0,
            anim_name: Some("idle".to_string()),
            time_sec: 0.0,
            dye_tint: [1.0, 1.0, 1.0, 0.0],
            potential_ignited: false,
            grade_highlight: None,
            cast_shadow: true,
        }
    }

    pub fn to_entity_uniform(&self, mesh: &CompiledMeshData) -> EntityUniform {
        let model = Mat4::trs(
            self.world_pos,
            [0.0, self.yaw_deg, 0.0],
            [self.scale, self.scale, self.scale],
        );
        let potential_glow = if self.potential_ignited {
            let rp = rarity_palette("potential_ignited");
            let c = hex_to_rgb(rp.glow);
            [c.x, c.y, c.z, 1.15]
        } else {
            [0.0, 0.0, 0.0, 0.0]
        };
        let grade_rim = match self.grade_highlight {
            Some(g) => {
                let tag = match g {
                    Grade::C => "grade_c",
                    Grade::B => "grade_b",
                    Grade::A => "grade_a",
                    Grade::S => "grade_s",
                };
                let c = hex_to_rgb(rarity_palette(tag).glow);
                [c.x, c.y, c.z, 0.85]
            }
            None => [0.0, 0.0, 0.0, 0.0],
        };
        let shadow_alpha = if self.cast_shadow && mesh.shadow_radius > 0.01 {
            0.42
        } else {
            0.0
        };
        EntityUniform {
            model: mat4_to_col_major(&model),
            dye_tint: self.dye_tint,
            potential_glow,
            grade_rim,
            shadow_and_phase: [mesh.ground_y, mesh.shadow_radius, shadow_alpha, self.time_sec],
        }
    }
}

/// On-demand in-memory cache of compiled `AssetModel` + `CompiledMeshData` (zero disk IO).
#[derive(Debug, Default)]
pub struct ProceduralMeshCache {
    entries: HashMap<String, (AssetModel, CompiledMeshData)>,
    pub cache_hits: u64,
    pub cache_misses: u64,
}

impl ProceduralMeshCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get_or_compile(
        &mut self,
        catalog: &AssetCatalog,
        asset_id: &str,
    ) -> Result<&(AssetModel, CompiledMeshData), String> {
        if self.entries.contains_key(asset_id) {
            self.cache_hits += 1;
            return Ok(&self.entries[asset_id]);
        }
        self.cache_misses += 1;
        let model = catalog.compile_visual(asset_id)?;
        let gpu_mesh = compile_model_to_gpu_mesh(&model);
        self.entries.insert(asset_id.to_string(), (model, gpu_mesh));
        Ok(&self.entries[asset_id])
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
