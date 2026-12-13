//! Skinned & Animated Binary glTF 2.0 (`.glb`) skeleton/skin/animation builder.
//!
//! Exports full joint node hierarchies (`nodes` + `skins` + `inverseBindMatrices`)
//! and multi-clip TRS animation channels (`animations`/`samplers`) with
//! hemisphere-continuous unit quaternions matching `Mat4::trs` (`T * Rz * Ry * Rx * S`).

use std::collections::BTreeMap;

use crate::core::data::Value;
use crate::core::ir::AssetModel;
use crate::core::math3d::Mat4;

pub struct SkinExportData {
    pub joint_nodes: Vec<Value>,
    pub root_joint_nodes: Vec<i64>,
    pub skin: Value,
    pub joint_index_by_bone: BTreeMap<String, u16>,
    pub rest_world: BTreeMap<String, Mat4>,
    pub animations: Vec<Value>,
}

#[inline]
pub fn pad4(buf: &mut Vec<u8>) -> usize {
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
    buf.len()
}

pub fn push_bv(bvs: &mut Vec<Value>, offset: usize, len: usize, target: Option<i64>) -> i64 {
    let idx = bvs.len() as i64;
    let mut m = Value::empty_map();
    m.insert("buffer", Value::Int(0));
    m.insert("byteOffset", Value::Int(offset as i64));
    m.insert("byteLength", Value::Int(len as i64));
    if let Some(t) = target {
        m.insert("target", Value::Int(t));
    }
    bvs.push(m);
    idx
}

pub fn push_acc(
    accs: &mut Vec<Value>,
    bv: i64,
    comp_type: i64,
    count: usize,
    kind: &str,
    minmax: Option<(&[f32], &[f32])>,
) -> i64 {
    let idx = accs.len() as i64;
    let mut m = Value::empty_map();
    m.insert("bufferView", Value::Int(bv));
    m.insert("componentType", Value::Int(comp_type));
    m.insert("count", Value::Int(count as i64));
    m.insert("type", Value::Str(kind.into()));
    if let Some((mn, mx)) = minmax {
        m.insert("min", Value::Seq(mn.iter().map(|&x| Value::Float(x as f64)).collect()));
        m.insert("max", Value::Seq(mx.iter().map(|&x| Value::Float(x as f64)).collect()));
    }
    accs.push(m);
    idx
}

/// Convert ZYX intrinsic Euler angles in degrees (matching `Mat4::trs = T * Rz * Ry * Rx * S`)
/// into a glTF 2.0 unit quaternion `[x, y, z, w]`.
pub fn euler_zyx_deg_to_quat(rot_deg: [f32; 3]) -> [f32; 4] {
    let (sx, cx) = (rot_deg[0].to_radians() * 0.5).sin_cos();
    let (sy, cy) = (rot_deg[1].to_radians() * 0.5).sin_cos();
    let (sz, cz) = (rot_deg[2].to_radians() * 0.5).sin_cos();
    let x = sx * cy * cz - cx * sy * sz;
    let y = cx * sy * cz + sx * cy * sz;
    let z = cx * cy * sz - sx * sy * cz;
    let w = cx * cy * cz + sx * sy * sz;
    let len = (x * x + y * y + z * z + w * w).sqrt().max(1e-8);
    [x / len, y / len, z / len, w / len]
}

/// Exact 4x4 Gauss-Jordan matrix inversion for row-major `Mat4` (falls back to identity if singular).
pub fn mat4_inverse(mat: &Mat4) -> Mat4 {
    let mut a = [[0.0f64; 8]; 4];
    for r in 0..4 {
        for c in 0..4 {
            a[r][c] = mat.m[r][c] as f64;
            a[r][c + 4] = if r == c { 1.0 } else { 0.0 };
        }
    }
    for col in 0..4 {
        let mut pivot_row = col;
        let mut best = a[col][col].abs();
        for (r, row) in a.iter().enumerate().skip(col + 1) {
            let cand = row[col].abs();
            if cand > best {
                best = cand;
                pivot_row = r;
            }
        }
        if best < 1e-12 {
            return Mat4::identity();
        }
        if pivot_row != col {
            a.swap(col, pivot_row);
        }
        let diag = a[col][col];
        for v in &mut a[col] {
            *v /= diag;
        }
        for r in 0..4 {
            if r != col {
                let f = a[r][col];
                if f.abs() > 1e-15 {
                    for k in 0..8 {
                        a[r][k] -= f * a[col][k];
                    }
                }
            }
        }
    }
    let mut out = [[0.0f32; 4]; 4];
    for r in 0..4 {
        for c in 0..4 {
            out[r][c] = a[r][c + 4] as f32;
        }
    }
    Mat4 { m: out }
}

/// Write a row-major `Mat4` into glTF binary buffer in OpenGL/glTF column-major order.
pub fn write_column_major_mat4(bin: &mut Vec<u8>, m: &Mat4) {
    // Column-major order is the transpose: all rows of column 0, then column 1, etc.
    let columns: [[f32; 4]; 4] = std::array::from_fn(|col| std::array::from_fn(|row| m.m[row][col]));
    for column in columns {
        for v in column {
            bin.extend_from_slice(&v.to_le_bytes());
        }
    }
}

/// Build joint nodes (node indices `1..=J`), `skins[0]` with `inverseBindMatrices`, and `animations`.
pub fn build_skin_and_animations(
    model: &AssetModel,
    bin: &mut Vec<u8>,
    buffer_views: &mut Vec<Value>,
    accessors: &mut Vec<Value>,
) -> SkinExportData {
    let mut joint_names: Vec<String> = Vec::with_capacity(model.bones.len());
    for b in &model.bone_order {
        if model.bones.contains_key(b) && !joint_names.iter().any(|x| x == b) {
            joint_names.push(b.clone());
        }
    }
    for b in model.bones.keys() {
        if !joint_names.iter().any(|x| x == b) {
            joint_names.push(b.clone());
        }
    }

    let mut joint_index_by_bone: BTreeMap<String, u16> = BTreeMap::new();
    for (ji, name) in joint_names.iter().enumerate() {
        joint_index_by_bone.insert(name.clone(), ji as u16);
    }

    // Node 0 is the skinned mesh node; joints occupy nodes 1..=J
    let mut children_by_joint: Vec<Vec<i64>> = vec![Vec::new(); joint_names.len()];
    let mut root_joint_nodes: Vec<i64> = Vec::new();
    for (ji, name) in joint_names.iter().enumerate() {
        let node_idx = (ji + 1) as i64;
        let parent_ji = model
            .bones
            .get(name)
            .and_then(|b| b.parent.as_ref())
            .and_then(|p| joint_index_by_bone.get(p).copied());
        if let Some(pji) = parent_ji {
            children_by_joint[pji as usize].push(node_idx);
        } else {
            root_joint_nodes.push(node_idx);
        }
    }

    let mut joint_nodes: Vec<Value> = Vec::with_capacity(joint_names.len());
    let mut skin_joint_refs: Vec<Value> = Vec::with_capacity(joint_names.len());
    for (ji, name) in joint_names.iter().enumerate() {
        let bone = &model.bones[name];
        let q = euler_zyx_deg_to_quat(bone.rest_rot);
        let mut node = Value::empty_map();
        node.insert("name", Value::Str(name.clone()));
        node.insert("translation", Value::Seq(bone.pivot.iter().map(|&v| Value::Float(v as f64)).collect()));
        node.insert("rotation", Value::Seq(q.iter().map(|&v| Value::Float(v as f64)).collect()));
        node.insert("scale", Value::Seq(bone.rest_scale.iter().map(|&v| Value::Float(v as f64)).collect()));
        if !children_by_joint[ji].is_empty() {
            node.insert("children", Value::Seq(children_by_joint[ji].iter().map(|&c| Value::Int(c)).collect()));
        }
        joint_nodes.push(node);
        skin_joint_refs.push(Value::Int((ji + 1) as i64));
    }

    let rest_world = model.evaluate_bone_matrices(None);
    let ibm_off = pad4(bin);
    for name in &joint_names {
        let w = rest_world.get(name).copied().unwrap_or_else(Mat4::identity);
        write_column_major_mat4(bin, &mat4_inverse(&w));
    }
    let ibm_bv = push_bv(buffer_views, ibm_off, bin.len() - ibm_off, None);
    let ibm_acc = push_acc(accessors, ibm_bv, 5126, joint_names.len(), "MAT4", None);

    let mut skin = Value::empty_map();
    skin.insert("name", Value::Str(format!("{}_skin", model.asset_id)));
    skin.insert("inverseBindMatrices", Value::Int(ibm_acc));
    skin.insert("joints", Value::Seq(skin_joint_refs));
    if let Some(&root_j) = root_joint_nodes.first() {
        skin.insert("skeleton", Value::Int(root_j));
    }

    let animations = build_animations(model, &joint_names, bin, buffer_views, accessors);
    SkinExportData { joint_nodes, root_joint_nodes, skin, joint_index_by_bone, rest_world, animations }
}

fn build_animations(
    model: &AssetModel,
    joint_names: &[String],
    bin: &mut Vec<u8>,
    buffer_views: &mut Vec<Value>,
    accessors: &mut Vec<Value>,
) -> Vec<Value> {
    let mut anims_out = Vec::new();
    for (clip_name, clip) in &model.animations {
        let n_keys = clip.frame_poses.len();
        if n_keys == 0 {
            continue;
        }
        let fps = clip.fps.max(1) as f32;
        let t_off = pad4(bin);
        let mut t_max = 0.0f32;
        for fi in 0..n_keys {
            let t = fi as f32 / fps;
            t_max = t_max.max(t);
            bin.extend_from_slice(&t.to_le_bytes());
        }
        let t_bv = push_bv(buffer_views, t_off, bin.len() - t_off, None);
        let t_acc = push_acc(accessors, t_bv, 5126, n_keys, "SCALAR", Some((&[0.0], &[t_max])));

        let mut samplers: Vec<Value> = Vec::new();
        let mut channels: Vec<Value> = Vec::new();

        for (ji, bname) in joint_names.iter().enumerate() {
            let bone = &model.bones[bname];
            let node_idx = (ji + 1) as i64;
            let (mut has_pos, mut has_rot, mut has_scl) = (false, false, false);
            let mut pos_vals: Vec<[f32; 3]> = Vec::with_capacity(n_keys);
            let mut rot_vals: Vec<[f32; 4]> = Vec::with_capacity(n_keys);
            let mut scl_vals: Vec<[f32; 3]> = Vec::with_capacity(n_keys);
            let mut prev_q: Option<[f32; 4]> = None;

            for frame_map in &clip.frame_poses {
                let dp = frame_map.get(bname).copied().unwrap_or_default();
                if dp.pos[0].abs() > 1e-5 || dp.pos[1].abs() > 1e-5 || dp.pos[2].abs() > 1e-5 {
                    has_pos = true;
                }
                if dp.rot[0].abs() > 1e-4 || dp.rot[1].abs() > 1e-4 || dp.rot[2].abs() > 1e-4 {
                    has_rot = true;
                }
                if (dp.scale[0] - 1.0).abs() > 1e-5
                    || (dp.scale[1] - 1.0).abs() > 1e-5
                    || (dp.scale[2] - 1.0).abs() > 1e-5
                {
                    has_scl = true;
                }
                pos_vals.push([bone.pivot[0] + dp.pos[0], bone.pivot[1] + dp.pos[1], bone.pivot[2] + dp.pos[2]]);
                let mut q = euler_zyx_deg_to_quat([
                    bone.rest_rot[0] + dp.rot[0],
                    bone.rest_rot[1] + dp.rot[1],
                    bone.rest_rot[2] + dp.rot[2],
                ]);
                if let Some(pq) = prev_q {
                    if q[0] * pq[0] + q[1] * pq[1] + q[2] * pq[2] + q[3] * pq[3] < 0.0 {
                        q = [-q[0], -q[1], -q[2], -q[3]];
                    }
                }
                prev_q = Some(q);
                rot_vals.push(q);
                scl_vals.push([
                    bone.rest_scale[0] * dp.scale[0],
                    bone.rest_scale[1] * dp.scale[1],
                    bone.rest_scale[2] * dp.scale[2],
                ]);
            }

            if has_pos {
                push_anim_vec3_channel(
                    node_idx, "translation", "LINEAR", t_acc, &pos_vals,
                    bin, buffer_views, accessors, &mut samplers, &mut channels,
                );
            }
            if has_rot {
                let off = pad4(bin);
                for q in &rot_vals {
                    for &c in q {
                        bin.extend_from_slice(&c.to_le_bytes());
                    }
                }
                let bv = push_bv(buffer_views, off, bin.len() - off, None);
                let out_acc = push_acc(accessors, bv, 5126, n_keys, "VEC4", None);
                push_sampler_and_channel(node_idx, "rotation", "LINEAR", t_acc, out_acc, &mut samplers, &mut channels);
            }
            if has_scl {
                let interp = if bname.starts_with("face_") { "STEP" } else { "LINEAR" };
                push_anim_vec3_channel(
                    node_idx, "scale", interp, t_acc, &scl_vals,
                    bin, buffer_views, accessors, &mut samplers, &mut channels,
                );
            }
        }

        if channels.is_empty() && !joint_names.is_empty() {
            let vals = vec![model.bones[&joint_names[0]].pivot; n_keys];
            push_anim_vec3_channel(
                1, "translation", "LINEAR", t_acc, &vals,
                bin, buffer_views, accessors, &mut samplers, &mut channels,
            );
        }

        let mut anim_obj = Value::empty_map();
        anim_obj.insert("name", Value::Str(clip_name.clone()));
        anim_obj.insert("samplers", Value::Seq(samplers));
        anim_obj.insert("channels", Value::Seq(channels));
        anims_out.push(anim_obj);
    }
    anims_out
}

#[allow(clippy::too_many_arguments)]
fn push_anim_vec3_channel(
    node_idx: i64,
    path: &str,
    interp: &str,
    t_acc: i64,
    vals: &[[f32; 3]],
    bin: &mut Vec<u8>,
    buffer_views: &mut Vec<Value>,
    accessors: &mut Vec<Value>,
    samplers: &mut Vec<Value>,
    channels: &mut Vec<Value>,
) {
    let off = pad4(bin);
    for v in vals {
        bin.extend_from_slice(&v[0].to_le_bytes());
        bin.extend_from_slice(&v[1].to_le_bytes());
        bin.extend_from_slice(&v[2].to_le_bytes());
    }
    let bv = push_bv(buffer_views, off, bin.len() - off, None);
    let out_acc = push_acc(accessors, bv, 5126, vals.len(), "VEC3", None);
    push_sampler_and_channel(node_idx, path, interp, t_acc, out_acc, samplers, channels);
}

fn push_sampler_and_channel(
    node_idx: i64,
    path: &str,
    interp: &str,
    in_acc: i64,
    out_acc: i64,
    samplers: &mut Vec<Value>,
    channels: &mut Vec<Value>,
) {
    let s_idx = samplers.len() as i64;
    let mut smp = Value::empty_map();
    smp.insert("input", Value::Int(in_acc));
    smp.insert("interpolation", Value::Str(interp.into()));
    smp.insert("output", Value::Int(out_acc));
    samplers.push(smp);

    let mut tgt = Value::empty_map();
    tgt.insert("node", Value::Int(node_idx));
    tgt.insert("path", Value::Str(path.into()));
    let mut ch = Value::empty_map();
    ch.insert("sampler", Value::Int(s_idx));
    ch.insert("target", tgt);
    channels.push(ch);
}
