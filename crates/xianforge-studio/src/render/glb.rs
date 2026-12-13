//! Native Binary glTF 2.0 (.glb) and Wavefront (.obj) 3D Mesh Exporters.
//!
//! When `anim.is_none()` and the model defines bones, [`export_glb`] writes a full
//! glTF 2.0 skinned & animated asset (`nodes` joint hierarchy, `skins` with
//! `inverseBindMatrices`, `JOINTS_0`/`WEIGHTS_0`, and all `animations` clips).

use std::fs;
use std::path::Path;

use crate::core::data::Value;
use crate::core::ir::{AssetModel, MeshPart};
use crate::core::math3d::Mat4;

use super::glb_skin::{build_skin_and_animations, pad4, push_acc, push_bv};

/// Export posed 3D model to Wavefront `.obj` (with vertex colors `v x y z r g b`).
pub fn export_obj(model: &AssetModel, path: &Path, anim: Option<&str>, frame: usize) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let parts = model.posed_parts(anim, frame);
    let mut out = String::new();
    out.push_str(&format!("# XianForge Pure Rust 3D Export: {} ({})\n", model.name, model.asset_id));
    let mut v_offset = 1u32;
    for part in &parts {
        if part.vertices.is_empty() || part.faces.is_empty() {
            continue;
        }
        out.push_str(&format!("o {}\n", part.name));
        for (v, c) in part.vertices.iter().zip(part.colors.iter()) {
            out.push_str(&format!("v {:.5} {:.5} {:.5} {:.4} {:.4} {:.4}\n", v.x, v.y, v.z, c.x, c.y, c.z));
        }
        for n in &part.normals {
            out.push_str(&format!("vn {:.5} {:.5} {:.5}\n", n.x, n.y, n.z));
        }
        for &[a, b, c] in &part.faces {
            let (ia, ib, ic) = (a + v_offset, b + v_offset, c + v_offset);
            out.push_str(&format!("f {ia}//{ia} {ib}//{ib} {ic}//{ic}\n"));
        }
        v_offset += part.vertices.len() as u32;
    }
    fs::write(path, out).map_err(|e| format!("write {}: {e}", path.display()))
}

/// Export 3D model to binary glTF 2.0 (`.glb`) bytes ready for Blender / Unity / Godot / Three.js.
pub fn export_glb_bytes(model: &AssetModel, anim: Option<&str>, frame: usize) -> Result<Vec<u8>, String> {
    let skinned = anim.is_none() && !model.bones.is_empty();
    let mut bin: Vec<u8> = Vec::new();
    let mut buffer_views: Vec<Value> = Vec::new();
    let mut accessors: Vec<Value> = Vec::new();
    let mut materials: Vec<Value> = Vec::new();
    let mut primitives: Vec<Value> = Vec::new();

    let skin_data = if skinned {
        Some(build_skin_and_animations(model, &mut bin, &mut buffer_views, &mut accessors))
    } else {
        None
    };

    let export_parts: Vec<(MeshPart, Option<u16>)> = if let Some(sd) = &skin_data {
        let mut out = Vec::with_capacity(model.parts.len());
        let has_static_parts = model
            .parts
            .iter()
            .any(|p| p.visible_anims.is_none() && !p.vertices.is_empty() && !p.faces.is_empty());
        for p in &model.parts {
            if (has_static_parts && p.visible_anims.is_some()) || p.vertices.is_empty() || p.faces.is_empty() {
                continue;
            }
            let mat = sd.rest_world.get(&p.bone).copied().unwrap_or_else(Mat4::identity);
            let joint_idx = sd.joint_index_by_bone.get(&p.bone).copied().unwrap_or(0);
            out.push((p.transformed(&mat), Some(joint_idx)));
        }
        out
    } else {
        model
            .posed_parts(anim, frame)
            .into_iter()
            .filter(|p| !p.vertices.is_empty() && !p.faces.is_empty())
            .map(|p| (p, None))
            .collect()
    };

    for (part, joint_idx_opt) in &export_parts {
        // Material entry
        let mat_idx = materials.len() as i64;
        let mut pbr = Value::empty_map();
        pbr.insert(
            "baseColorFactor",
            Value::Seq(vec![
                Value::Float(1.0),
                Value::Float(1.0),
                Value::Float(1.0),
                Value::Float(part.material.opacity as f64),
            ]),
        );
        pbr.insert("metallicFactor", Value::Float(part.material.metallic as f64));
        pbr.insert("roughnessFactor", Value::Float(part.material.roughness as f64));
        let mut mat_obj = Value::empty_map();
        mat_obj.insert("name", Value::Str(part.material.name.clone()));
        mat_obj.insert("pbrMetallicRoughness", pbr);
        mat_obj.insert("doubleSided", Value::Bool(part.material.double_sided));
        if part.material.opacity < 0.99 {
            mat_obj.insert("alphaMode", Value::Str("BLEND".into()));
        }
        if part.material.emissive > 0.05 {
            let avg = part
                .colors
                .iter()
                .fold([0.0f32; 3], |acc, c| [acc[0] + c.x, acc[1] + c.y, acc[2] + c.z]);
            let inv = (part.material.emissive / part.colors.len().max(1) as f32).min(1.0);
            mat_obj.insert(
                "emissiveFactor",
                Value::Seq(vec![
                    Value::Float((avg[0] * inv).clamp(0.0, 1.0) as f64),
                    Value::Float((avg[1] * inv).clamp(0.0, 1.0) as f64),
                    Value::Float((avg[2] * inv).clamp(0.0, 1.0) as f64),
                ]),
            );
        }
        materials.push(mat_obj);

        // 1. POSITION (VEC3 float32)
        let mut pmin = [f32::INFINITY; 3];
        let mut pmax = [f32::NEG_INFINITY; 3];
        let pos_off = pad4(&mut bin);
        for v in &part.vertices {
            pmin[0] = pmin[0].min(v.x);
            pmin[1] = pmin[1].min(v.y);
            pmin[2] = pmin[2].min(v.z);
            pmax[0] = pmax[0].max(v.x);
            pmax[1] = pmax[1].max(v.y);
            pmax[2] = pmax[2].max(v.z);
            bin.extend_from_slice(&v.x.to_le_bytes());
            bin.extend_from_slice(&v.y.to_le_bytes());
            bin.extend_from_slice(&v.z.to_le_bytes());
        }
        let pos_bv = push_bv(&mut buffer_views, pos_off, bin.len() - pos_off, Some(34962));
        let pos_acc = push_acc(&mut accessors, pos_bv, 5126, part.vertices.len(), "VEC3", Some((&pmin, &pmax)));

        // 2. NORMAL (VEC3 float32)
        let nrm_off = pad4(&mut bin);
        for n in &part.normals {
            bin.extend_from_slice(&n.x.to_le_bytes());
            bin.extend_from_slice(&n.y.to_le_bytes());
            bin.extend_from_slice(&n.z.to_le_bytes());
        }
        let nrm_bv = push_bv(&mut buffer_views, nrm_off, bin.len() - nrm_off, Some(34962));
        let nrm_acc = push_acc(&mut accessors, nrm_bv, 5126, part.normals.len(), "VEC3", None);

        // 3. COLOR_0 (VEC3 float32)
        let col_off = pad4(&mut bin);
        for c in &part.colors {
            bin.extend_from_slice(&c.x.to_le_bytes());
            bin.extend_from_slice(&c.y.to_le_bytes());
            bin.extend_from_slice(&c.z.to_le_bytes());
        }
        let col_bv = push_bv(&mut buffer_views, col_off, bin.len() - col_off, Some(34962));
        let col_acc = push_acc(&mut accessors, col_bv, 5126, part.colors.len(), "VEC3", None);

        let mut attrs = Value::empty_map();
        attrs.insert("POSITION", Value::Int(pos_acc));
        attrs.insert("NORMAL", Value::Int(nrm_acc));
        attrs.insert("COLOR_0", Value::Int(col_acc));

        // 4. Optional skinning attributes: JOINTS_0 (VEC4 u16) + WEIGHTS_0 (VEC4 f32)
        if let Some(j_idx) = *joint_idx_opt {
            let j_off = pad4(&mut bin);
            for _ in 0..part.vertices.len() {
                bin.extend_from_slice(&j_idx.to_le_bytes());
                bin.extend_from_slice(&0u16.to_le_bytes());
                bin.extend_from_slice(&0u16.to_le_bytes());
                bin.extend_from_slice(&0u16.to_le_bytes());
            }
            let j_bv = push_bv(&mut buffer_views, j_off, bin.len() - j_off, Some(34962));
            let j_acc = push_acc(&mut accessors, j_bv, 5123, part.vertices.len(), "VEC4", None);

            let w_off = pad4(&mut bin);
            for _ in 0..part.vertices.len() {
                bin.extend_from_slice(&1.0f32.to_le_bytes());
                bin.extend_from_slice(&0.0f32.to_le_bytes());
                bin.extend_from_slice(&0.0f32.to_le_bytes());
                bin.extend_from_slice(&0.0f32.to_le_bytes());
            }
            let w_bv = push_bv(&mut buffer_views, w_off, bin.len() - w_off, Some(34962));
            let w_acc = push_acc(&mut accessors, w_bv, 5126, part.vertices.len(), "VEC4", None);

            attrs.insert("JOINTS_0", Value::Int(j_acc));
            attrs.insert("WEIGHTS_0", Value::Int(w_acc));
        }

        // 5. INDICES (SCALAR u32)
        let idx_off = pad4(&mut bin);
        for &[a, b, c] in &part.faces {
            bin.extend_from_slice(&a.to_le_bytes());
            bin.extend_from_slice(&b.to_le_bytes());
            bin.extend_from_slice(&c.to_le_bytes());
        }
        let idx_bv = push_bv(&mut buffer_views, idx_off, bin.len() - idx_off, Some(34963));
        let idx_acc = push_acc(&mut accessors, idx_bv, 5125, part.faces.len() * 3, "SCALAR", None);

        let mut prim = Value::empty_map();
        prim.insert("attributes", attrs);
        prim.insert("indices", Value::Int(idx_acc));
        prim.insert("material", Value::Int(mat_idx));
        primitives.push(prim);
    }

    pad4(&mut bin);

    let mut asset_hdr = Value::empty_map();
    asset_hdr.insert("version", Value::Str("2.0".into()));
    asset_hdr.insert("generator", Value::Str("XianForge Rust 2.0 (Skinned glTF)".into()));

    let mut mesh = Value::empty_map();
    mesh.insert("name", Value::Str(model.asset_id.clone()));
    mesh.insert("primitives", Value::Seq(primitives));

    let mut mesh_node = Value::empty_map();
    mesh_node.insert("name", Value::Str(model.asset_id.clone()));
    mesh_node.insert("mesh", Value::Int(0));

    let mut all_nodes = Vec::new();
    let mut scene_nodes = vec![Value::Int(0)];
    let mut gltf = Value::empty_map();
    gltf.insert("asset", asset_hdr);
    gltf.insert("scene", Value::Int(0));

    if let Some(sd) = skin_data {
        mesh_node.insert("skin", Value::Int(0));
        all_nodes.push(mesh_node);
        all_nodes.extend(sd.joint_nodes);
        for rj in sd.root_joint_nodes {
            scene_nodes.push(Value::Int(rj));
        }
        let mut scene = Value::empty_map();
        scene.insert("nodes", Value::Seq(scene_nodes));
        gltf.insert("scenes", Value::Seq(vec![scene]));
        gltf.insert("nodes", Value::Seq(all_nodes));
        gltf.insert("meshes", Value::Seq(vec![mesh]));
        gltf.insert("skins", Value::Seq(vec![sd.skin]));
        if !sd.animations.is_empty() {
            gltf.insert("animations", Value::Seq(sd.animations));
        }
    } else {
        all_nodes.push(mesh_node);
        let mut scene = Value::empty_map();
        scene.insert("nodes", Value::Seq(scene_nodes));
        gltf.insert("scenes", Value::Seq(vec![scene]));
        gltf.insert("nodes", Value::Seq(all_nodes));
        gltf.insert("meshes", Value::Seq(vec![mesh]));
    }

    let mut buf_desc = Value::empty_map();
    buf_desc.insert("byteLength", Value::Int(bin.len() as i64));
    gltf.insert("materials", Value::Seq(materials));
    gltf.insert("buffers", Value::Seq(vec![buf_desc]));
    gltf.insert("bufferViews", Value::Seq(buffer_views));
    gltf.insert("accessors", Value::Seq(accessors));

    let mut json_bytes = gltf.to_json_compact().into_bytes();
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }

    let total_len = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total_len);
    glb.extend_from_slice(&0x46546C67u32.to_le_bytes()); // "glTF"
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total_len as u32).to_le_bytes());
    // JSON chunk
    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x4E4F534Au32.to_le_bytes()); // "JSON"
    glb.extend_from_slice(&json_bytes);
    // BIN chunk
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x004E4942u32.to_le_bytes()); // "BIN\0"
    glb.extend_from_slice(&bin);
    Ok(glb)
}

/// Export posed or skinned 3D model to valid binary glTF 2.0 (`.glb`) on disk.
pub fn export_glb(model: &AssetModel, path: &Path, anim: Option<&str>, frame: usize) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let glb = export_glb_bytes(model, anim, frame)?;
    fs::write(path, glb).map_err(|e| format!("write {}: {e}", path.display()))
}
