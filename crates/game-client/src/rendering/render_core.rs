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
pub use super::shaders::GUOFENG_25D_WGSL;

/// Maximum hardware-skinned FK bones per procedural `AssetModel`.
pub const MAX_GPU_BONES: usize = 32;

/// Canonical Xianxia 2.5D classic turn-based MMO camera pitch angle (degrees).
/// ~40° top-down 3/4 view matching 梦幻西游 / 神武 / 问道 so ground roads, plazas & movement read naturally.
pub const DEFAULT_ISOMETRIC_PITCH_DEG: f32 = 40.0;
pub const DEFAULT_WORLD_HALF_HEIGHT: f32 = 6.8;
pub const MIN_WORLD_HALF_HEIGHT: f32 = 4.6;
pub const MAX_WORLD_HALF_HEIGHT: f32 = 10.5;
pub const DEFAULT_BATTLE_PITCH_DEG: f32 = 36.0;
pub const DEFAULT_BATTLE_HALF_HEIGHT: f32 = 4.85;

/// Packed 96-byte GPU vertex uploaded from `xianforge-core` 3D IR (UV + Tangent + 4-Bone LBS + Material Slot).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct GpuVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
    /// `[metallic, roughness, emissive, opacity]`
    pub mat_params: [f32; 4],
    /// `bits 0..3 = shader_id, bit 4 = unlit, bit 5 = outline, bit 6 = occluder,
    /// bits 8..15 = primary bone_index, bits 16..31 = material_atlas_slot (0 = untextured)`
    pub flags_and_bone: u32,
    /// Per-vertex texture coordinates `[u, v]` (pre-scaled by `MaterialSpec::uv_scale`).
    pub uv: [f32; 2],
    /// Orthogonalized tangent `[tx, ty, tz, handedness]` (`w in {-1.0, +1.0}`).
    pub tangent: [f32; 4],
    /// Packed 4x u8 bone indices (`j0 | (j1<<8) | (j2<<16) | (j3<<24)`).
    pub skin_joints: u32,
    /// Packed 4x u8 normalized weights summing to 255 (`0` => rigid `flags_and_bone >> 8` fast path).
    pub skin_weights: u32,
    pub _pad: [u32; 2],
}

impl Default for GpuVertex {
    fn default() -> Self {
        Self {
            pos: [0.0; 3],
            normal: [0.0, 1.0, 0.0],
            color: [1.0; 3],
            mat_params: [0.0, 0.5, 0.0, 1.0],
            flags_and_bone: 0,
            uv: [0.0, 0.0],
            tangent: [1.0, 0.0, 0.0, 1.0],
            skin_joints: 0,
            skin_weights: 0,
            _pad: [0, 0],
        }
    }
}

impl GpuVertex {
    pub const STRIDE: u64 = std::mem::size_of::<GpuVertex>() as u64;
}

/// Camera uniform buffer (`176` bytes, 16-byte aligned for WGSL).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct CameraUniform {
    pub view_proj: [[f32; 4]; 4],
    pub view_rot: [[f32; 4]; 4],
    /// `[time_sec, viewport_w, viewport_h, outline_px]`
    pub params: [f32; 4],
    /// `[fog_r, fog_g, fog_b, fog_density]`
    pub fog_color_density: [f32; 4],
    /// `[cam_target_x, cam_target_y, cam_target_z, half_height]`
    pub cam_target: [f32; 4],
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

/// Maximum absolute camera Dutch-tilt roll angle (degrees) for impact / ultimate cinematics.
pub const MAX_CAMERA_ROLL_DEG: f32 = 4.0;

/// 2.5D orthographic isometric camera locked to Xianxia pitch with optional Dutch-tilt roll.
#[derive(Debug, Clone, Copy)]
pub struct Camera25D {
    pub target: Vec3,
    pub half_height: f32,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    /// Optional view-axis Dutch-tilt roll angle in degrees (`-4.0..=+4.0`, 0.0 = level).
    pub roll_deg: f32,
    pub distance: f32,
    pub outline_px: f32,
    /// Optional battle focus spotlight vignette strength (`0.0` = off, `0.0..=0.45` dims outer arena).
    pub vignette_strength: f32,
}

impl Default for Camera25D {
    fn default() -> Self {
        Self::world_turn_based(Vec3::new(0.0, 0.55, 0.0), DEFAULT_WORLD_HALF_HEIGHT)
    }
}

impl Camera25D {
    /// Conventional 2.5D turn-based MMO world exploration camera (fixed 40° 3/4 overhead angle, wide view).
    pub fn world_turn_based(target: Vec3, zoom_half_height: f32) -> Self {
        Self {
            target,
            half_height: zoom_half_height.clamp(MIN_WORLD_HALF_HEIGHT, MAX_WORLD_HALF_HEIGHT),
            yaw_deg: 0.0,
            pitch_deg: DEFAULT_ISOMETRIC_PITCH_DEG,
            roll_deg: 0.0,
            distance: 28.0,
            outline_px: 1.1,
            vignette_strength: 0.0,
        }
    }

    /// Conventional 2.5D turn-based diagonal battle camera (frames full 10v10 formation cleanly above HUD).
    pub fn battle_turn_based() -> Self {
        Self {
            target: Vec3::new(0.0, 0.45, 0.55),
            half_height: DEFAULT_BATTLE_HALF_HEIGHT,
            yaw_deg: 0.0,
            pitch_deg: DEFAULT_BATTLE_PITCH_DEG,
            roll_deg: 0.0,
            distance: 26.0,
            outline_px: 1.15,
            vignette_strength: 0.0,
        }
    }

    /// Heroic plain-robe character creator full-body showcase camera.
    pub fn login_showcase() -> Self {
        Self {
            target: Vec3::new(0.0, 0.92, 0.55),
            half_height: 2.05,
            yaw_deg: 0.0,
            pitch_deg: 16.0,
            roll_deg: 0.0,
            distance: 20.0,
            outline_px: 1.15,
            vignette_strength: 0.0,
        }
    }

    /// Close-up portrait camera focused on head/face/hair for 3D face sculpting.
    pub fn login_face_closeup() -> Self {
        Self {
            target: Vec3::new(0.0, 1.46, 0.55),
            half_height: 0.72,
            yaw_deg: 0.0,
            pitch_deg: 8.0,
            roll_deg: 0.0,
            distance: 18.0,
            outline_px: 1.05,
            vignette_strength: 0.0,
        }
    }

    /// Smoothly interpolate between full-body far view (`zoom = 0.0`) and face close-up (`zoom = 1.0`).
    pub fn login_creator_interpolated(zoom: f32) -> Self {
        let z = zoom.clamp(0.0, 1.0);
        let s = z * z * (3.0 - 2.0 * z);
        let far = Self::login_showcase();
        let near = Self::login_face_closeup();
        let lerp = |a: f32, b: f32| a + (b - a) * s;
        Self {
            target: Vec3::new(
                lerp(far.target.x, near.target.x),
                lerp(far.target.y, near.target.y),
                lerp(far.target.z, near.target.z),
            ),
            half_height: lerp(far.half_height, near.half_height),
            yaw_deg: 0.0,
            pitch_deg: lerp(far.pitch_deg, near.pitch_deg),
            roll_deg: 0.0,
            distance: lerp(far.distance, near.distance),
            outline_px: lerp(far.outline_px, near.outline_px),
            vignette_strength: 0.0,
        }
    }

    pub fn view_and_proj(&self, viewport_w: u32, viewport_h: u32) -> (Mat4, Mat4) {
        let aspect = (viewport_w.max(1) as f32) / (viewport_h.max(1) as f32);
        let half_h = self.half_height.max(0.25);
        let half_w = half_h * aspect;
        let base_view = Mat4::isometric_camera(self.yaw_deg, self.pitch_deg, self.target, self.distance);
        let roll_clamped = self.roll_deg.clamp(-MAX_CAMERA_ROLL_DEG, MAX_CAMERA_ROLL_DEG);
        let view = if roll_clamped.abs() > 1e-4 {
            Mat4::rot_z(roll_clamped.to_radians()).mul(&base_view)
        } else {
            base_view
        };
        let proj = ortho_wgpu(half_w, half_h, 0.5, 96.0);
        (view, proj)
    }

    /// Project a 3D world point to normalized screen/canvas coordinates `(u, v) ∈ [0, 1]²`
    /// where `(0, 0)` is top-left and `(1, 1)` is bottom-right.
    pub fn project_to_norm(&self, world_pos: Vec3, viewport_w: u32, viewport_h: u32) -> Option<[f32; 2]> {
        let (view, proj) = self.view_and_proj(viewport_w, viewport_h);
        let vp = proj.mul(&view);
        let ndc = vp.transform_point(world_pos);
        if !ndc.x.is_finite() || !ndc.y.is_finite() || !ndc.z.is_finite() {
            return None;
        }
        let u = (ndc.x + 1.0) * 0.5;
        let v = (1.0 - ndc.y) * 0.5;
        Some([u, v])
    }

    /// Return the orthographic camera ray `(origin, unit_dir)` at normalized canvas coordinates
    /// `(norm_x, norm_y) ∈ [0, 1]²` (`(0, 0)` top-left, `(1, 1)` bottom-right).
    /// Derived directly from the final rolled `view_and_proj` basis so picking matches 2D HUD
    /// projection & GPU rendering to sub-pixel (`< 0.01px`) precision even under non-zero `roll_deg`.
    pub fn ortho_ray(
        &self,
        norm_x: f32,
        norm_y: f32,
        viewport_w: u32,
        viewport_h: u32,
    ) -> (Vec3, Vec3) {
        let ndc_x = norm_x.clamp(0.0, 1.0) * 2.0 - 1.0;
        let ndc_y = 1.0 - norm_y.clamp(0.0, 1.0) * 2.0;

        let aspect = (viewport_w.max(1) as f32) / (viewport_h.max(1) as f32);
        let half_h = self.half_height.max(0.25);
        let half_w = half_h * aspect;

        let (view, _) = self.view_and_proj(viewport_w, viewport_h);
        let r = Vec3::new(view.m[0][0], view.m[0][1], view.m[0][2]);
        let u = Vec3::new(view.m[1][0], view.m[1][1], view.m[1][2]);
        let f = Vec3::new(-view.m[2][0], -view.m[2][1], -view.m[2][2]);

        let ray_origin = self.target + r * (ndc_x * half_w) + u * (ndc_y * half_h);
        (ray_origin, f)
    }

    /// Exact orthographic raycast from normalized canvas coordinates `(norm_x, norm_y) ∈ [0, 1]²`
    /// onto an arbitrary horizontal plane `y = plane_y`.
    pub fn raycast_ground_at_y(
        &self,
        norm_x: f32,
        norm_y: f32,
        viewport_w: u32,
        viewport_h: u32,
        plane_y: f32,
    ) -> Vec3 {
        let (ray_origin, f) = self.ortho_ray(norm_x, norm_y, viewport_w, viewport_h);
        let fy = if f.y.abs() < 1e-4 { -0.5 } else { f.y };
        let t = (plane_y - ray_origin.y) / fy;
        ray_origin + f * t
    }

    /// Exact orthographic raycast from normalized canvas coordinates `(norm_x, norm_y) ∈ [0, 1]²`
    /// onto the horizontal ground plane `y = 0`.
    pub fn raycast_ground_y0(&self, norm_x: f32, norm_y: f32, viewport_w: u32, viewport_h: u32) -> Vec3 {
        self.raycast_ground_at_y(norm_x, norm_y, viewport_w, viewport_h, 0.0)
    }

    /// Elevation-aware orthographic raycast against a 3D terraced terrain heightfield `sample_y(x, z)`.
    /// Marches top-down from `y = 2.2` to `y = -0.6` and refines the first crossing via bisection
    /// so clicking elevated plazas, bridges, and staircases hits the exact pixel beneath the cursor.
    pub fn raycast_terrain_surface<F>(
        &self,
        norm_x: f32,
        norm_y: f32,
        viewport_w: u32,
        viewport_h: u32,
        sample_y: F,
    ) -> Vec3
    where
        F: Fn(f32, f32) -> f32,
    {
        let (ray_origin, f) = self.ortho_ray(norm_x, norm_y, viewport_w, viewport_h);
        if f.y >= -1e-4 {
            return self.raycast_ground_y0(norm_x, norm_y, viewport_w, viewport_h);
        }
        let y_top = 2.2_f32;
        let y_bot = -0.6_f32;
        let t_start = (y_top - ray_origin.y) / f.y;
        let t_end = (y_bot - ray_origin.y) / f.y;
        const STEPS: usize = 32;

        let mut prev_t = t_start;
        for i in 1..=STEPS {
            let frac = i as f32 / STEPS as f32;
            let cur_t = t_start + (t_end - t_start) * frac;
            let p = ray_origin + f * cur_t;
            let ground_y = sample_y(p.x, p.z);
            if p.y <= ground_y {
                let mut lo = prev_t;
                let mut hi = cur_t;
                for _ in 0..7 {
                    let mid = 0.5 * (lo + hi);
                    let mp = ray_origin + f * mid;
                    if mp.y <= sample_y(mp.x, mp.z) {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                return ray_origin + f * (0.5 * (lo + hi));
            }
            prev_t = cur_t;
        }
        let fallback_y = sample_y(self.target.x, self.target.z);
        self.raycast_ground_at_y(norm_x, norm_y, viewport_w, viewport_h, fallback_y)
    }

    pub fn to_uniform(&self, viewport_w: u32, viewport_h: u32, time_sec: f32) -> CameraUniform {
        self.to_uniform_with_fog(viewport_w, viewport_h, time_sec, [0.0, 0.0, 0.0, 0.0])
    }

    pub fn to_uniform_with_fog(
        &self,
        viewport_w: u32,
        viewport_h: u32,
        time_sec: f32,
        fog_color_density: [f32; 4],
    ) -> CameraUniform {
        let (view, proj) = self.view_and_proj(viewport_w, viewport_h);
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
            fog_color_density,
            cam_target: [self.target.x, self.target.y, self.target.z, self.half_height],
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
    /// High-energy emissive VFX geometry rendered in Pass 5 with Additive (`SrcAlpha + One`) blending.
    pub additive_vertices: Vec<GpuVertex>,
    pub additive_indices: Vec<u32>,
    pub bone_names: Vec<String>,
    pub ground_y: f32,
    pub shadow_radius: f32,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
}

impl CompiledMeshData {
    pub fn total_vertices(&self) -> usize {
        self.opaque_vertices.len() + self.translucent_vertices.len() + self.additive_vertices.len()
    }

    pub fn total_triangles(&self) -> usize {
        (self.opaque_indices.len() + self.translucent_indices.len() + self.additive_indices.len()) / 3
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

    let rest_mats = model.evaluate_bone_matrices(None);
    let mut opaque_vertices = Vec::new();
    let mut opaque_indices = Vec::new();
    let mut translucent_vertices = Vec::new();
    let mut translucent_indices = Vec::new();
    let mut additive_vertices = Vec::new();
    let mut additive_indices = Vec::new();

    for part in &model.parts {
        // Keep base mesh visible across default idle/walk/battle poses; VFX parts are always included
        if part.vertices.is_empty() || part.faces.is_empty() {
            continue;
        }
        let bone_idx = (*bone_index_map.get(&part.bone).unwrap_or(&0)).min(MAX_GPU_BONES - 1) as u32;
        let shader_id = (part.material.shader as u32) & 0x0F;
        let unlit_bit = if part.material.unlit { 1u32 << 4 } else { 0 };
        let outline_bit = if part.material.outline { 1u32 << 5 } else { 0 };
        let occluder_bit = if model.category == "scene" { 1u32 << 6 } else { 0 };
        let mat_slot_bits = (part.material.texture_slot as u32) << 16;
        let flags_and_bone =
            shader_id | unlit_bit | outline_bit | occluder_bit | (bone_idx << 8) | mat_slot_bits;
        let (part_uvs, part_tangents) = xianforge_core::core::uv_gen::resolve_part_uvs_and_tangents(part);
        let has_smooth = part.has_smooth_skinning();
        let uv_scale = part.material.uv_scale;
        let max_bones_u8 = bone_names.len().min(MAX_GPU_BONES) as u8;

        let is_vfx_part = model.category == "vfx"
            || part.material.shader == xianforge_core::core::ir::ShaderType::Vfx;
        let is_additive = is_vfx_part && part.material.emissive >= 0.72 && part.material.opacity < 0.99;
        let is_translucent = part.material.opacity < 0.99 || model.category == "vfx";
        let (verts_out, inds_out) = if is_additive {
            (&mut additive_vertices, &mut additive_indices)
        } else if is_translucent {
            (&mut translucent_vertices, &mut translucent_indices)
        } else {
            (&mut opaque_vertices, &mut opaque_indices)
        };

        let bind_mat = rest_mats.get(&part.bone).copied().unwrap_or_else(Mat4::identity);
        let bind_nm = bind_mat.normal_matrix();
        let base_v = verts_out.len() as u32;
        for i in 0..part.vertices.len() {
            let v = bind_mat.transform_point(part.vertices[i]);
            let n = xianforge_core::core::math3d::transform_normal_mat3(part.normals.get(i).copied().unwrap_or(Vec3::UP), &bind_nm);
            let c = part.colors.get(i).copied().unwrap_or(Vec3::ONE);
            let raw_uv = part_uvs.get(i).copied().unwrap_or([0.0, 0.0]);
            let rt = part_tangents.get(i).copied().unwrap_or([1.0, 0.0, 0.0, 1.0]);
            let tv = xianforge_core::core::math3d::transform_normal_mat3(Vec3::new(rt[0], rt[1], rt[2]), &bind_nm);
            let mut tangent = [tv.x, tv.y, tv.z, rt[3]];
            if let Some(&iw) = part.ink_weights.get(i) {
                if iw > 0.01 {
                    tangent[3] = if tangent[3] < 0.0 { -iw.clamp(0.25, 2.0) } else { iw.clamp(0.25, 2.0) };
                }
            }
            let (skin_joints, skin_weights) = if has_smooth {
                let (nj, nw) = xianforge_core::core::uv_gen::normalize_skin_weights(
                    part.skin_joints[i],
                    part.skin_weights[i],
                    max_bones_u8,
                );
                (
                    xianforge_core::core::uv_gen::pack_skin_joints(nj),
                    xianforge_core::core::uv_gen::pack_skin_weights_unorm8(nw),
                )
            } else {
                (0, 0)
            };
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
                uv: [raw_uv[0] * uv_scale[0], raw_uv[1] * uv_scale[1]],
                tangent,
                skin_joints,
                skin_weights,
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
        "creature" | "mount" => (horiz * 0.46).clamp(0.28, 0.62),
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
        additive_vertices,
        additive_indices,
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
    crate::anim_blend::evaluate_blended_bone_palette(model, bone_names, anim_name, time_sec, None)
}

/// High-level render draw command submitted by world/battle scenes every frame.
#[derive(Debug, Clone)]
pub struct SceneDrawRequest {
    pub asset_id: String,
    pub world_pos: [f32; 3],
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub roll_deg: f32,
    pub scale: f32,
    /// Optional non-uniform per-axis scale multiplier (`[1.0, 1.0, 1.0]` = uniform `scale`) for squash & stretch.
    pub scale_xyz: [f32; 3],
    pub anim_name: Option<String>,
    pub time_sec: f32,
    /// Optional skeletal cross-fade from a prior clip into `anim_name`.
    pub anim_blend: Option<crate::anim_blend::AnimBlendRequest>,
    /// Optional dynamic shader dye tint `[r, g, b, blend]` (zero image cost).
    pub dye_tint: [f32; 4],
    /// True when hero equips Lv7+ ignited potential gear -> drives live flame shader rim.
    pub potential_ignited: bool,
    /// Optional C/B/A/S quality highlight rim.
    pub grade_highlight: Option<Grade>,
    pub cast_shadow: bool,
    /// Normalized VFX lifecycle progress in `(0..=1]` (0 = timeless/static; packed into `shadow_and_phase.z` when `!cast_shadow`).
    pub vfx_progress: f32,
    /// Emissive intensity multiplier for skill VFX shaders (`shadow_and_phase.y` when `!cast_shadow`).
    pub vfx_intensity: f32,
    /// Shader-specific scalar parameter (e.g. shield impact ripple pulse; `shadow_and_phase.x` when `!cast_shadow`).
    pub vfx_param: f32,
    /// Secondary VFX highlight color `[r, g, b, enabled]` packed into `grade_rim` when `grade_highlight` is `None`.
    pub vfx_secondary_color: [f32; 4],
    /// Optional per-frame dynamic GPU mesh (e.g. skeletal Catmull-Rom weapon ribbon trail).
    pub dynamic_mesh: Option<std::sync::Arc<CompiledMeshData>>,
}

impl SceneDrawRequest {
    pub fn new(asset_id: impl Into<String>, world_pos: [f32; 3]) -> Self {
        Self {
            asset_id: asset_id.into(),
            world_pos,
            yaw_deg: 0.0,
            pitch_deg: 0.0,
            roll_deg: 0.0,
            scale: 1.0,
            scale_xyz: [1.0, 1.0, 1.0],
            anim_name: Some("idle".to_string()),
            time_sec: 0.0,
            anim_blend: None,
            dye_tint: [1.0, 1.0, 1.0, 0.0],
            potential_ignited: false,
            grade_highlight: None,
            cast_shadow: true,
            vfx_progress: 0.0,
            vfx_intensity: 1.0,
            vfx_param: 0.0,
            vfx_secondary_color: [0.0, 0.0, 0.0, 0.0],
            dynamic_mesh: None,
        }
    }

    pub fn to_entity_uniform(&self, mesh: &CompiledMeshData) -> EntityUniform {
        let model = Mat4::trs(
            self.world_pos,
            [self.pitch_deg, self.yaw_deg, self.roll_deg],
            [
                self.scale * self.scale_xyz[0],
                self.scale * self.scale_xyz[1],
                self.scale * self.scale_xyz[2],
            ],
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
                    Grade::Wu | Grade::Ding => "grade_c",
                    Grade::Bing => "grade_b",
                    Grade::Yi => "grade_a",
                    Grade::Jia => "grade_s",
                };
                let c = hex_to_rgb(rarity_palette(tag).glow);
                [c.x, c.y, c.z, 0.85]
            }
            None => self.vfx_secondary_color,
        };
        let shadow_and_phase = if self.cast_shadow && mesh.shadow_radius > 0.01 {
            [mesh.ground_y.max(0.0) + 0.012, mesh.shadow_radius, 0.42, self.time_sec]
        } else {
            [self.vfx_param, self.vfx_intensity, self.vfx_progress, self.time_sec]
        };
        EntityUniform {
            model: mat4_to_col_major(&model),
            dye_tint: self.dye_tint,
            potential_glow,
            grade_rim,
            shadow_and_phase,
        }
    }
}

/// On-demand in-memory cache of compiled `AssetModel` + `CompiledMeshData` (zero disk IO),
/// with an embedded bounded LRU pool for dynamically composed 6-slot 3D paper-doll combinations.
#[derive(Debug, Default)]
pub struct ProceduralMeshCache {
    entries: HashMap<String, (AssetModel, CompiledMeshData)>,
    paperdoll_lru: super::paperdoll_cache::PaperdollLruTracker,
    pub cache_hits: u64,
    pub cache_misses: u64,
}

impl ProceduralMeshCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_paperdoll_capacity(capacity: usize) -> Self {
        Self {
            entries: HashMap::new(),
            paperdoll_lru: super::paperdoll_cache::PaperdollLruTracker::new(capacity),
            cache_hits: 0,
            cache_misses: 0,
        }
    }

    /// Insert a pre-composed procedural `AssetModel` (such as a 6-slot paper-doll assembly) directly into cache.
    /// Evict a single compiled procedural mesh (or entire cache) on hot-reload.
    pub fn invalidate(&mut self, id: Option<&str>) {
        if let Some(key) = id {
            self.entries.remove(key);
        } else {
            self.entries.clear();
        }
    }

    pub fn insert_composed_model(&mut self, key: impl Into<String>, mut model: AssetModel) {
        let key = key.into();
        model.asset_id = key.clone();
        let gpu_mesh = compile_model_to_gpu_mesh(&model);
        self.entries.insert(key.clone(), (model, gpu_mesh));
        if key.starts_with(super::paperdoll_cache::PAPERDOLL_ASSET_PREFIX) {
            for evicted in self.paperdoll_lru.record_insert(key) {
                self.entries.remove(&evicted);
            }
        }
    }

    /// Number of dynamically composed 3D paper-doll meshes currently resident in the LRU cache.
    pub fn paperdoll_cache_len(&self) -> usize {
        self.paperdoll_lru.len()
    }

    /// Total number of paper-doll LRU evictions performed so far.
    pub fn paperdoll_evictions(&self) -> u64 {
        self.paperdoll_lru.eviction_count
    }

    /// Drain evicted paper-doll keys so `WgpuRenderer` releases their stale GPU buffers too.
    pub fn drain_evicted_gpu_keys(&mut self) -> Vec<String> {
        self.paperdoll_lru.drain_evicted_gpu_keys()
    }

    pub fn get_or_compile(
        &mut self,
        catalog: &AssetCatalog,
        asset_id: &str,
    ) -> Result<&(AssetModel, CompiledMeshData), String> {
        if self.entries.contains_key(asset_id) {
            self.cache_hits += 1;
            if asset_id.starts_with(super::paperdoll_cache::PAPERDOLL_ASSET_PREFIX) {
                self.paperdoll_lru.touch(asset_id);
            }
            return Ok(&self.entries[asset_id]);
        }
        self.cache_misses += 1;
        if asset_id.starts_with(super::paperdoll_cache::PAPERDOLL_ASSET_PREFIX) {
            let (model, gpu_mesh) =
                super::paperdoll_cache::compile_paperdoll_from_key(catalog, asset_id)?;
            self.entries.insert(asset_id.to_string(), (model, gpu_mesh));
            for evicted in self.paperdoll_lru.record_insert(asset_id.to_string()) {
                self.entries.remove(&evicted);
            }
            return Ok(&self.entries[asset_id]);
        }
        if let Some(compiled) = crate::map_renderer::try_compile_synthetic_map_asset(catalog, asset_id)? {
            self.entries.insert(asset_id.to_string(), compiled);
            return Ok(&self.entries[asset_id]);
        }
        if let Some(vfx_spec) = asset_id.strip_prefix("__vfx_fx__:") {
            let gpu_mesh = crate::vfx_choreo::compile_synthetic_vfx_mesh(vfx_spec)?;
            let mut dummy = AssetModel::new(asset_id, vfx_spec, "vfx");
            dummy.add_bone("root", None, [0.0; 3], [0.0; 3]);
            self.entries.insert(asset_id.to_string(), (dummy, gpu_mesh));
            return Ok(&self.entries[asset_id]);
        }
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
