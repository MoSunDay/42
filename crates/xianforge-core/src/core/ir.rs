//! Canonical 3D Intermediate Representation (IR) for meshes, skeletons, materials, and animations.

use std::collections::BTreeMap;

use super::anim_events::{anim_events_to_value, default_events_for_clip, AnimEvent};
use super::data::Value;
use super::math3d::{compute_vertex_normals, transform_normal_mat3, Mat4, Vec3};
use super::motion_spec::{combat_motion_spec_to_value, CombatMotionSpec};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ShaderType {
    Cloth = 0,
    Skin = 1,
    Hair = 2,
    Metal = 3,
    Jade = 4,
    Vfx = 5,
}

impl ShaderType {
    pub fn as_str(self) -> &'static str {
        match self {
            ShaderType::Cloth => "cloth",
            ShaderType::Skin => "skin",
            ShaderType::Hair => "hair",
            ShaderType::Metal => "metal",
            ShaderType::Jade => "jade",
            ShaderType::Vfx => "vfx",
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "skin" => ShaderType::Skin,
            "hair" => ShaderType::Hair,
            "metal" => ShaderType::Metal,
            "jade" => ShaderType::Jade,
            "vfx" | "unlit" => ShaderType::Vfx,
            _ => ShaderType::Cloth,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MaterialSpec {
    pub name: String,
    pub shader: ShaderType,
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: f32,
    pub opacity: f32,
    pub unlit: bool,
    pub outline: bool,
    pub double_sided: bool,
    /// Multi-channel GPU material atlas slot (`0` = pure vertex color / untextured, `1..=65535` = atlas tile).
    pub texture_slot: u16,
    /// UV repeat tiling multiplier `[su, sv]` applied when `texture_slot > 0`.
    pub uv_scale: [f32; 2],
}

impl Default for MaterialSpec {
    fn default() -> Self {
        Self {
            name: "default".into(),
            shader: ShaderType::Cloth,
            metallic: 0.0,
            roughness: 0.60,
            emissive: 0.0,
            opacity: 1.0,
            unlit: false,
            outline: true,
            double_sided: false,
            texture_slot: 0,
            uv_scale: [1.0, 1.0],
        }
    }
}

impl MaterialSpec {
    pub fn cloth(name: &str) -> Self {
        Self { name: name.into(), shader: ShaderType::Cloth, roughness: 0.66, ..Default::default() }
    }
    pub fn silk(name: &str) -> Self {
        Self { name: name.into(), shader: ShaderType::Cloth, roughness: 0.42, double_sided: true, ..Default::default() }
    }
    pub fn skin(name: &str) -> Self {
        Self { name: name.into(), shader: ShaderType::Skin, roughness: 0.52, ..Default::default() }
    }
    pub fn hair(name: &str) -> Self {
        Self { name: name.into(), shader: ShaderType::Hair, metallic: 0.05, roughness: 0.36, ..Default::default() }
    }
    pub fn gold(name: &str) -> Self {
        Self { name: name.into(), shader: ShaderType::Metal, metallic: 0.84, roughness: 0.20, ..Default::default() }
    }
    pub fn metal(name: &str) -> Self {
        Self { name: name.into(), shader: ShaderType::Metal, metallic: 0.68, roughness: 0.26, ..Default::default() }
    }
    pub fn jade(name: &str, emissive: f32) -> Self {
        Self { name: name.into(), shader: ShaderType::Jade, metallic: 0.20, roughness: 0.20, emissive, ..Default::default() }
    }
    pub fn face_unlit(name: &str) -> Self {
        Self { name: name.into(), shader: ShaderType::Vfx, unlit: true, outline: false, ..Default::default() }
    }
    pub fn glow(name: &str, emissive: f32, opacity: f32, double_sided: bool) -> Self {
        Self { name: name.into(), shader: ShaderType::Vfx, emissive, opacity, unlit: true, outline: false, double_sided, ..Default::default() }
    }

    pub fn to_value(&self) -> Value {
        let mut m = Value::empty_map();
        m.insert("name", Value::Str(self.name.clone()));
        m.insert("shader", Value::Str(self.shader.as_str().into()));
        m.insert("metallic", Value::Float(round4(self.metallic)));
        m.insert("roughness", Value::Float(round4(self.roughness)));
        m.insert("emissive", Value::Float(round4(self.emissive)));
        m.insert("opacity", Value::Float(round4(self.opacity)));
        m.insert("unlit", Value::Bool(self.unlit));
        m.insert("outline", Value::Bool(self.outline));
        m.insert("double_sided", Value::Bool(self.double_sided));
        m.insert("texture_slot", Value::Int(self.texture_slot as i64));
        m.insert(
            "uv_scale",
            Value::Seq(vec![
                Value::Float(round4(self.uv_scale[0])),
                Value::Float(round4(self.uv_scale[1])),
            ]),
        );
        m
    }

    /// Return a new `MaterialSpec` bound to a GPU material atlas slot and UV tiling scale.
    pub fn with_texture_slot(mut self, slot: u16, uv_scale: [f32; 2]) -> Self {
        self.texture_slot = slot;
        self.uv_scale = uv_scale;
        self
    }
}

#[derive(Debug, Clone)]
pub struct MeshPart {
    pub name: String,
    pub bone: String,
    pub vertices: Vec<Vec3>,
    pub faces: Vec<[u32; 3]>,
    pub normals: Vec<Vec3>,
    pub colors: Vec<Vec3>,
    /// Optional per-vertex UVs `[u, v]` (empty => auto-generated triplanar UVs on demand).
    pub uvs: Vec<[f32; 2]>,
    /// Optional per-vertex orthogonalized tangents `[tx, ty, tz, handedness]`.
    pub tangents: Vec<[f32; 4]>,
    /// Optional per-vertex 4-bone smooth skinning indices into `AssetModel::bone_order`.
    pub skin_joints: Vec<[u8; 4]>,
    /// Optional per-vertex 4-bone smooth skinning weights summing to `1.0`.
    pub skin_weights: Vec<[f32; 4]>,
    /// Optional baked per-vertex ambient occlusion in `[0.0, 1.0]`.
    pub baked_ao: Vec<f32>,
    /// Optional baked per-vertex calligraphic ink-outline width multiplier (`0.25..=2.0`).
    pub ink_weights: Vec<f32>,
    pub material: MaterialSpec,
    pub visible_anims: Option<Vec<String>>,
    pub visible_phase: Option<(f32, f32)>,
}

impl MeshPart {
    /// Returns true if this mesh part carries per-vertex 4-bone smooth skinning data.
    pub fn has_smooth_skinning(&self) -> bool {
        self.skin_joints.len() == self.vertices.len()
            && self.skin_weights.len() == self.vertices.len()
            && !self.vertices.is_empty()
    }

    /// Attach explicit per-vertex UVs and automatically compute smooth Lengyel tangents.
    pub fn with_uvs(mut self, uvs: Vec<[f32; 2]>) -> Self {
        self.tangents =
            super::uv_gen::compute_vertex_tangents(&self.vertices, &self.normals, &uvs, &self.faces);
        self.uvs = uvs;
        self
    }

    /// Populate triplanar UVs and smooth tangents in one pure transformation step.
    pub fn with_triplanar_uvs(self, scale: f32) -> Self {
        let uvs = super::uv_gen::generate_triplanar_uvs(&self.vertices, &self.normals, scale);
        self.with_uvs(uvs)
    }

    /// Attach normalized 4-bone smooth skinning attributes (`joints` clamped to `< max_bones`).
    pub fn with_skinning(
        mut self,
        joints: Vec<[u8; 4]>,
        weights: Vec<[f32; 4]>,
        max_bones: u8,
    ) -> Self {
        let mut nj = Vec::with_capacity(joints.len());
        let mut nw = Vec::with_capacity(weights.len());
        for (j, w) in joints.into_iter().zip(weights) {
            let (cj, cw) = super::uv_gen::normalize_skin_weights(j, w, max_bones);
            nj.push(cj);
            nw.push(cw);
        }
        self.skin_joints = nj;
        self.skin_weights = nw;
        self
    }

    pub fn transformed(&self, mat: &Mat4) -> Self {
        let nm = mat.normal_matrix();
        let vertices = self.vertices.iter().map(|&v| mat.transform_point(v)).collect();
        let normals = self.normals.iter().map(|&n| transform_normal_mat3(n, &nm)).collect();
        let tangents = self
            .tangents
            .iter()
            .map(|&t| {
                let tv = transform_normal_mat3(Vec3::new(t[0], t[1], t[2]), &nm);
                [tv.x, tv.y, tv.z, t[3]]
            })
            .collect();
        Self {
            name: self.name.clone(),
            bone: self.bone.clone(),
            vertices,
            faces: self.faces.clone(),
            normals,
            colors: self.colors.clone(),
            uvs: self.uvs.clone(),
            tangents,
            skin_joints: self.skin_joints.clone(),
            skin_weights: self.skin_weights.clone(),
            baked_ao: self.baked_ao.clone(),
            ink_weights: self.ink_weights.clone(),
            material: self.material.clone(),
            visible_anims: self.visible_anims.clone(),
            visible_phase: self.visible_phase,
        }
    }

    /// Evaluate per-vertex 4-bone Linear Blend Skinning on CPU when smooth weights exist,
    /// falling back cleanly to rigid `fallback_mat` otherwise.
    pub fn skinned(&self, bone_mats: &[Mat4], fallback_mat: &Mat4) -> Self {
        if !self.has_smooth_skinning() || bone_mats.is_empty() {
            return self.transformed(fallback_mat);
        }
        let n = self.vertices.len();
        let mut vertices = Vec::with_capacity(n);
        let mut normals = Vec::with_capacity(n);
        let has_t = self.tangents.len() == n;
        let mut tangents = Vec::with_capacity(if has_t { n } else { 0 });
        for i in 0..n {
            let t_in = if has_t {
                self.tangents[i]
            } else {
                [1.0, 0.0, 0.0, 1.0]
            };
            let (sp, sn, st) = super::uv_gen::skin_vertex_4bone(
                self.vertices[i],
                self.normals[i],
                t_in,
                self.skin_joints[i],
                self.skin_weights[i],
                bone_mats,
            );
            vertices.push(sp);
            normals.push(sn);
            if has_t {
                tangents.push(st);
            }
        }
        Self {
            name: self.name.clone(),
            bone: self.bone.clone(),
            vertices,
            faces: self.faces.clone(),
            normals,
            colors: self.colors.clone(),
            uvs: self.uvs.clone(),
            tangents,
            skin_joints: self.skin_joints.clone(),
            skin_weights: self.skin_weights.clone(),
            baked_ao: self.baked_ao.clone(),
            ink_weights: self.ink_weights.clone(),
            material: self.material.clone(),
            visible_anims: self.visible_anims.clone(),
            visible_phase: self.visible_phase,
        }
    }

    pub fn to_json_value(&self) -> Value {
        let mut m = Value::empty_map();
        m.insert("name", Value::Str(self.name.clone()));
        m.insert("bone", Value::Str(self.bone.clone()));
        let mut verts = Vec::with_capacity(self.vertices.len() * 3);
        for v in &self.vertices {
            verts.push(Value::Float(round4(v.x)));
            verts.push(Value::Float(round4(v.y)));
            verts.push(Value::Float(round4(v.z)));
        }
        let mut norms = Vec::with_capacity(self.normals.len() * 3);
        for n in &self.normals {
            norms.push(Value::Float(round4(n.x)));
            norms.push(Value::Float(round4(n.y)));
            norms.push(Value::Float(round4(n.z)));
        }
        let mut cols = Vec::with_capacity(self.colors.len() * 3);
        for c in &self.colors {
            cols.push(Value::Float(round4(c.x)));
            cols.push(Value::Float(round4(c.y)));
            cols.push(Value::Float(round4(c.z)));
        }
        let mut faces = Vec::with_capacity(self.faces.len() * 3);
        for &[a, b, c] in &self.faces {
            faces.push(Value::Int(a as i64));
            faces.push(Value::Int(b as i64));
            faces.push(Value::Int(c as i64));
        }
        m.insert("vertices", Value::Seq(verts));
        m.insert("normals", Value::Seq(norms));
        m.insert("colors", Value::Seq(cols));
        m.insert("faces", Value::Seq(faces));
        m.insert("material", self.material.to_value());
        m.insert(
            "visible_anims",
            match &self.visible_anims {
                Some(v) => Value::Seq(v.iter().map(|s| Value::Str(s.clone())).collect()),
                None => Value::Null,
            },
        );
        m.insert(
            "visible_phase",
            match self.visible_phase {
                Some((a, b)) => Value::Seq(vec![Value::Float(a as f64), Value::Float(b as f64)]),
                None => Value::Null,
            },
        );
        m
    }
}

#[allow(clippy::too_many_arguments)]
pub fn make_mesh_part(
    name: impl Into<String>,
    bone: impl Into<String>,
    raw_verts: Vec<Vec3>,
    raw_faces: Vec<[u32; 3]>,
    color: Vec3,
    material: MaterialSpec,
    ao_vertical: f32,
    top_tint: Option<Vec3>,
    flat_normals: bool,
) -> MeshPart {
    let (vertices, faces, normals) = if flat_normals && !raw_faces.is_empty() {
        let mut fv = Vec::with_capacity(raw_faces.len() * 3);
        let mut ff = Vec::with_capacity(raw_faces.len());
        let mut fnrms = Vec::with_capacity(raw_faces.len() * 3);
        for (i, &[a, b, c]) in raw_faces.iter().enumerate() {
            let v0 = raw_verts[a as usize];
            let v1 = raw_verts[b as usize];
            let v2 = raw_verts[c as usize];
            let n = (v1 - v0).cross(v2 - v0).normalized();
            let base = (i * 3) as u32;
            fv.push(v0);
            fv.push(v1);
            fv.push(v2);
            fnrms.push(n);
            fnrms.push(n);
            fnrms.push(n);
            ff.push([base, base + 1, base + 2]);
        }
        (fv, ff, fnrms)
    } else {
        let n = compute_vertex_normals(&raw_verts, &raw_faces);
        (raw_verts, raw_faces, n)
    };

    let mut colors = vec![color; vertices.len()];
    if !vertices.is_empty() && (ao_vertical > 0.0 || top_tint.is_some()) {
        let mut ymin = f32::INFINITY;
        let mut ymax = f32::NEG_INFINITY;
        for v in &vertices {
            ymin = ymin.min(v.y);
            ymax = ymax.max(v.y);
        }
        let span = (ymax - ymin).max(1e-5);
        for (v, c) in vertices.iter().zip(colors.iter_mut()) {
            let t = ((v.y - ymin) / span).clamp(0.0, 1.0);
            let mut col = if let Some(top) = top_tint {
                color.lerp(top, t)
            } else {
                color
            };
            if ao_vertical > 0.0 {
                let ao = 1.0 - ao_vertical * (1.0 - t);
                col = col * ao;
            }
            *c = col.clamp01();
        }
    }

    MeshPart {
        name: name.into(),
        bone: bone.into(),
        vertices,
        faces,
        normals,
        colors,
        uvs: Vec::new(),
        tangents: Vec::new(),
        skin_joints: Vec::new(),
        skin_weights: Vec::new(),
        baked_ao: Vec::new(),
        ink_weights: Vec::new(),
        material,
        visible_anims: None,
        visible_phase: None,
    }
}

#[derive(Debug, Clone)]
pub struct Bone {
    pub name: String,
    pub parent: Option<String>,
    pub pivot: [f32; 3],
    pub rest_rot: [f32; 3],
    pub rest_scale: [f32; 3],
}

impl Bone {
    pub fn to_value(&self) -> Value {
        let mut m = Value::empty_map();
        m.insert("name", Value::Str(self.name.clone()));
        m.insert("parent", self.parent.as_ref().map(|s| Value::Str(s.clone())).unwrap_or(Value::Null));
        m.insert("pivot", Value::Seq(self.pivot.iter().map(|&x| Value::Float(round4(x))).collect()));
        m.insert("rest_rot", Value::Seq(self.rest_rot.iter().map(|&x| Value::Float(round4(x))).collect()));
        m.insert("rest_scale", Value::Seq(self.rest_scale.iter().map(|&x| Value::Float(round4(x))).collect()));
        m
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BonePose {
    pub pos: [f32; 3],
    pub rot: [f32; 3],
    pub scale: [f32; 3],
}

impl Default for BonePose {
    fn default() -> Self {
        Self { pos: [0.0; 3], rot: [0.0; 3], scale: [1.0; 3] }
    }
}

impl BonePose {
    pub fn pos(x: f32, y: f32, z: f32) -> Self {
        Self { pos: [x, y, z], ..Default::default() }
    }
    pub fn rot(rx: f32, ry: f32, rz: f32) -> Self {
        Self { rot: [rx, ry, rz], ..Default::default() }
    }
    pub fn to_value(&self) -> Value {
        let mut m = Value::empty_map();
        m.insert("pos", Value::Seq(self.pos.iter().map(|&x| Value::Float(round4(x))).collect()));
        m.insert("rot", Value::Seq(self.rot.iter().map(|&x| Value::Float(round4(x))).collect()));
        m.insert("scale", Value::Seq(self.scale.iter().map(|&x| Value::Float(round4(x))).collect()));
        m
    }
}

#[derive(Debug, Clone)]
pub struct AnimationClip {
    pub name: String,
    pub frames: usize,
    pub fps: u32,
    pub loop_anim: bool,
    pub frame_poses: Vec<BTreeMap<String, BonePose>>,
    pub events: Vec<AnimEvent>,
}

impl AnimationClip {
    pub fn new(
        name: impl Into<String>,
        fps: u32,
        loop_anim: bool,
        frame_poses: Vec<BTreeMap<String, BonePose>>,
    ) -> Self {
        let name_str = name.into();
        let frames = frame_poses.len();
        let events = default_events_for_clip(&name_str, frames);
        Self { name: name_str, frames, fps, loop_anim, frame_poses, events }
    }

    pub fn with_events(mut self, mut events: Vec<AnimEvent>) -> Self {
        events.sort_by(|a, b| a.norm_t.total_cmp(&b.norm_t));
        self.events = events;
        self
    }

    pub fn to_value(&self) -> Value {
        let mut m = Value::empty_map();
        m.insert("name", Value::Str(self.name.clone()));
        m.insert("frames", Value::Int(self.frames as i64));
        m.insert("fps", Value::Int(self.fps as i64));
        m.insert("loop", Value::Bool(self.loop_anim));
        let fps_seq = self
            .frame_poses
            .iter()
            .map(|pm| {
                let mut om = Value::empty_map();
                for (b, p) in pm {
                    om.insert(b.clone(), p.to_value());
                }
                om
            })
            .collect();
        m.insert("frame_poses", Value::Seq(fps_seq));
        m.insert("events", anim_events_to_value(&self.events));
        m
    }
}

#[derive(Debug, Clone)]
pub struct AssetModel {
    pub asset_id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub rarity: String,
    pub scene_type: String,
    pub parts: Vec<MeshPart>,
    pub hidden_parts: Vec<(String, String)>, // (part_name, bone_name) preserved for UI unhide
    pub bones: BTreeMap<String, Bone>,
    pub bone_order: Vec<String>,
    pub animations: BTreeMap<String, AnimationClip>,
    pub palette: BTreeMap<String, String>,
    pub render_meta: Value,
    pub motion_spec: Option<CombatMotionSpec>,
}

impl AssetModel {
    pub fn new(asset_id: impl Into<String>, name: impl Into<String>, category: impl Into<String>) -> Self {
        Self {
            asset_id: asset_id.into(),
            name: name.into(),
            category: category.into(),
            description: String::new(),
            rarity: "rare".into(),
            scene_type: String::new(),
            parts: Vec::new(),
            hidden_parts: Vec::new(),
            bones: BTreeMap::new(),
            bone_order: Vec::new(),
            animations: BTreeMap::new(),
            palette: BTreeMap::new(),
            render_meta: Value::empty_map(),
            motion_spec: None,
        }
    }

    pub fn add_bone(&mut self, name: &str, parent: Option<&str>, pivot: [f32; 3], rest_rot: [f32; 3]) {
        self.bones.insert(
            name.to_string(),
            Bone {
                name: name.to_string(),
                parent: parent.map(|s| s.to_string()),
                pivot,
                rest_rot,
                rest_scale: [1.0; 3],
            },
        );
        if !self.bone_order.iter().any(|b| b == name) {
            self.bone_order.push(name.to_string());
        }
    }

    pub fn add_part(&mut self, part: MeshPart) {
        if !self.bones.contains_key(&part.bone) {
            self.add_bone(&part.bone, None, [0.0; 3], [0.0; 3]);
        }
        self.parts.push(part);
    }

    pub fn evaluate_bone_matrices(&self, pose: Option<&BTreeMap<String, BonePose>>) -> BTreeMap<String, Mat4> {
        let mut world: BTreeMap<String, Mat4> = BTreeMap::new();
        for bname in &self.bone_order {
            self.resolve_bone(bname, pose, &mut world);
        }
        world
    }

    fn resolve_bone(&self, name: &str, pose: Option<&BTreeMap<String, BonePose>>, world: &mut BTreeMap<String, Mat4>) -> Mat4 {
        if let Some(&m) = world.get(name) {
            return m;
        }
        let Some(bone) = self.bones.get(name) else {
            return Mat4::identity();
        };
        let dp = pose.and_then(|p| p.get(name)).copied().unwrap_or_default();
        let pos = [bone.pivot[0] + dp.pos[0], bone.pivot[1] + dp.pos[1], bone.pivot[2] + dp.pos[2]];
        let rot = [bone.rest_rot[0] + dp.rot[0], bone.rest_rot[1] + dp.rot[1], bone.rest_rot[2] + dp.rot[2]];
        let scl = [bone.rest_scale[0] * dp.scale[0], bone.rest_scale[1] * dp.scale[1], bone.rest_scale[2] * dp.scale[2]];
        let local = Mat4::trs(pos, rot, scl);
        let m = if let Some(parent) = &bone.parent {
            let pm = self.resolve_bone(parent, pose, world);
            pm.mul(&local)
        } else {
            local
        };
        world.insert(name.to_string(), m);
        m
    }

    pub fn posed_parts(&self, anim_name: Option<&str>, frame_idx: usize) -> Vec<MeshPart> {
        let mut pose_ref: Option<&BTreeMap<String, BonePose>> = None;
        let mut phase = 0.0f32;
        if let Some(an) = anim_name {
            if let Some(clip) = self.animations.get(an) {
                if !clip.frame_poses.is_empty() {
                    let idx = frame_idx % clip.frame_poses.len();
                    pose_ref = Some(&clip.frame_poses[idx]);
                    phase = idx as f32 / clip.frame_poses.len().max(1) as f32;
                }
            }
        }
        let mats = self.evaluate_bone_matrices(pose_ref);
        let rest_mats = if pose_ref.is_some() { self.evaluate_bone_matrices(None) } else { mats.clone() };
        let skin_mats_ordered: Vec<Mat4> = self
            .bone_order
            .iter()
            .map(|b| {
                let anim = mats.get(b).copied().unwrap_or_else(Mat4::identity);
                let rest = rest_mats.get(b).copied().unwrap_or_else(Mat4::identity);
                anim.mul(&rest.inverse())
            })
            .collect();
        let mut out = Vec::with_capacity(self.parts.len());
        for p in &self.parts {
            if let Some(anims) = &p.visible_anims {
                match anim_name {
                    Some(an) if anims.iter().any(|x| x == an) => {}
                    _ => continue,
                }
            }
            if let Some((t0, t1)) = p.visible_phase {
                if anim_name.is_some() && !(phase >= t0 && phase <= t1) {
                    continue;
                }
            }
            if let Some(pose) = pose_ref {
                if let Some(bp) = pose.get(&p.bone) {
                    if bp.scale[0].abs() < 1e-4 && bp.scale[1].abs() < 1e-4 && bp.scale[2].abs() < 1e-4 {
                        continue;
                    }
                }
            }
            let mat = mats.get(&p.bone).copied().unwrap_or_else(Mat4::identity);
            if p.has_smooth_skinning() {
                let bind = rest_mats.get(&p.bone).copied().unwrap_or_else(Mat4::identity);
                out.push(p.transformed(&bind).skinned(&skin_mats_ordered, &Mat4::identity()));
            } else {
                out.push(p.transformed(&mat));
            }
        }
        out
    }

    pub fn rest_bounds(&self) -> (Vec3, Vec3) {
        let posed = self.posed_parts(None, 0);
        let mut bmin = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
        let mut bmax = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        let mut any = false;
        for p in &posed {
            for &v in &p.vertices {
                any = true;
                bmin.x = bmin.x.min(v.x);
                bmin.y = bmin.y.min(v.y);
                bmin.z = bmin.z.min(v.z);
                bmax.x = bmax.x.max(v.x);
                bmax.y = bmax.y.max(v.y);
                bmax.z = bmax.z.max(v.z);
            }
        }
        if !any {
            (Vec3::ZERO, Vec3::ONE)
        } else {
            (bmin, bmax)
        }
    }

    pub fn vertex_count(&self) -> usize {
        self.parts.iter().map(|p| p.vertices.len()).sum()
    }

    pub fn triangle_count(&self) -> usize {
        self.parts.iter().map(|p| p.faces.len()).sum()
    }

    pub fn stats_value(&self) -> Value {
        let (bmin, bmax) = self.rest_bounds();
        let mut m = Value::empty_map();
        m.insert("asset_id", Value::Str(self.asset_id.clone()));
        m.insert("name", Value::Str(self.name.clone()));
        m.insert("category", Value::Str(self.category.clone()));
        m.insert("parts", Value::Int(self.parts.len() as i64));
        m.insert("bones", Value::Int(self.bones.len() as i64));
        m.insert("vertices", Value::Int(self.vertex_count() as i64));
        m.insert("triangles", Value::Int(self.triangle_count() as i64));
        let mut anims = Value::empty_map();
        for (k, v) in &self.animations {
            let mut am = Value::empty_map();
            am.insert("frames", Value::Int(v.frames as i64));
            am.insert("fps", Value::Int(v.fps as i64));
            am.insert("loop", Value::Bool(v.loop_anim));
            anims.insert(k.clone(), am);
        }
        m.insert("animations", anims);
        m.insert("bounds_min", Value::Seq(vec![Value::Float(round4(bmin.x)), Value::Float(round4(bmin.y)), Value::Float(round4(bmin.z))]));
        m.insert("bounds_max", Value::Seq(vec![Value::Float(round4(bmax.x)), Value::Float(round4(bmax.y)), Value::Float(round4(bmax.z))]));
        m.insert("height", Value::Float(round4(bmax.y - bmin.y)));
        m
    }

    pub fn to_ir_value(&self) -> Value {
        let mut m = Value::empty_map();
        m.insert("schema_version", Value::Str("2.0-rust".into()));
        m.insert("asset_id", Value::Str(self.asset_id.clone()));
        m.insert("name", Value::Str(self.name.clone()));
        m.insert("category", Value::Str(self.category.clone()));
        m.insert("stats", self.stats_value());
        m.insert("bone_order", Value::Seq(self.bone_order.iter().map(|s| Value::Str(s.clone())).collect()));
        let mut bm = Value::empty_map();
        for (k, v) in &self.bones {
            bm.insert(k.clone(), v.to_value());
        }
        m.insert("bones", bm);
        m.insert("parts", Value::Seq(self.parts.iter().map(|p| p.to_json_value()).collect()));
        let hidden_seq = self
            .hidden_parts
            .iter()
            .map(|(n, b)| {
                let mut hm = Value::empty_map();
                hm.insert("name", Value::Str(n.clone()));
                hm.insert("bone", Value::Str(b.clone()));
                hm
            })
            .collect();
        m.insert("hidden_parts", Value::Seq(hidden_seq));
        let mut am = Value::empty_map();
        for (k, v) in &self.animations {
            am.insert(k.clone(), v.to_value());
        }
        m.insert("animations", am);
        if let Some(spec) = &self.motion_spec {
            m.insert("motion_spec", combat_motion_spec_to_value(spec));
        }
        m
    }
}

#[inline]
fn round4(x: f32) -> f64 {
    ((x as f64) * 10000.0).round() / 10000.0
}
