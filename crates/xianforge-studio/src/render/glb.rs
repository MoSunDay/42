//! Native Binary glTF 2.0 (.glb) and Wavefront (.obj) 3D Mesh Exporters.

use std::fs;
use std::path::Path;

use crate::core::data::Value;
use crate::core::ir::AssetModel;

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

/// Export posed 3D model to valid binary glTF 2.0 (`.glb`) ready for Unity / Godot / Blender / Three.js.
pub fn export_glb(model: &AssetModel, path: &Path, anim: Option<&str>, frame: usize) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let parts = model.posed_parts(anim, frame);
    let mut bin: Vec<u8> = Vec::new();
    let mut buffer_views: Vec<Value> = Vec::new();
    let mut accessors: Vec<Value> = Vec::new();
    let mut materials: Vec<Value> = Vec::new();
    let mut primitives: Vec<Value> = Vec::new();

    for part in &parts {
        if part.vertices.is_empty() || part.faces.is_empty() {
            continue;
        }

        // Material entry
        let mat_idx = materials.len() as i64;
        let mut pbr = Value::empty_map();
        pbr.insert("baseColorFactor", Value::Seq(vec![Value::Float(1.0), Value::Float(1.0), Value::Float(1.0), Value::Float(part.material.opacity as f64)]));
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
            let avg = part.colors.iter().fold([0.0f32; 3], |acc, c| [acc[0] + c.x, acc[1] + c.y, acc[2] + c.z]);
            let inv = (part.material.emissive / part.colors.len().max(1) as f32).min(1.0);
            mat_obj.insert("emissiveFactor", Value::Seq(vec![
                Value::Float((avg[0] * inv).clamp(0.0, 1.0) as f64),
                Value::Float((avg[1] * inv).clamp(0.0, 1.0) as f64),
                Value::Float((avg[2] * inv).clamp(0.0, 1.0) as f64),
            ]));
        }
        materials.push(mat_obj);

        // 1. POSITION (VEC3 float32)
        let mut pmin = [f32::INFINITY; 3];
        let mut pmax = [f32::NEG_INFINITY; 3];
        let pos_off = pad4(&mut bin);
        for v in &part.vertices {
            pmin[0] = pmin[0].min(v.x); pmin[1] = pmin[1].min(v.y); pmin[2] = pmin[2].min(v.z);
            pmax[0] = pmax[0].max(v.x); pmax[1] = pmax[1].max(v.y); pmax[2] = pmax[2].max(v.z);
            bin.extend_from_slice(&v.x.to_le_bytes());
            bin.extend_from_slice(&v.y.to_le_bytes());
            bin.extend_from_slice(&v.z.to_le_bytes());
        }
        let pos_len = bin.len() - pos_off;
        let pos_bv = push_bv(&mut buffer_views, pos_off, pos_len, 34962);
        let pos_acc = push_acc(&mut accessors, pos_bv, 5126, part.vertices.len(), "VEC3", Some((pmin, pmax)));

        // 2. NORMAL (VEC3 float32)
        let nrm_off = pad4(&mut bin);
        for n in &part.normals {
            bin.extend_from_slice(&n.x.to_le_bytes());
            bin.extend_from_slice(&n.y.to_le_bytes());
            bin.extend_from_slice(&n.z.to_le_bytes());
        }
        let nrm_len = bin.len() - nrm_off;
        let nrm_bv = push_bv(&mut buffer_views, nrm_off, nrm_len, 34962);
        let nrm_acc = push_acc(&mut accessors, nrm_bv, 5126, part.normals.len(), "VEC3", None);

        // 3. COLOR_0 (VEC3 float32)
        let col_off = pad4(&mut bin);
        for c in &part.colors {
            bin.extend_from_slice(&c.x.to_le_bytes());
            bin.extend_from_slice(&c.y.to_le_bytes());
            bin.extend_from_slice(&c.z.to_le_bytes());
        }
        let col_len = bin.len() - col_off;
        let col_bv = push_bv(&mut buffer_views, col_off, col_len, 34962);
        let col_acc = push_acc(&mut accessors, col_bv, 5126, part.colors.len(), "VEC3", None);

        // 4. INDICES (SCALAR u32)
        let idx_off = pad4(&mut bin);
        for &[a, b, c] in &part.faces {
            bin.extend_from_slice(&a.to_le_bytes());
            bin.extend_from_slice(&b.to_le_bytes());
            bin.extend_from_slice(&c.to_le_bytes());
        }
        let idx_len = bin.len() - idx_off;
        let idx_bv = push_bv(&mut buffer_views, idx_off, idx_len, 34963);
        let idx_acc = push_acc(&mut accessors, idx_bv, 5125, part.faces.len() * 3, "SCALAR", None);

        let mut attrs = Value::empty_map();
        attrs.insert("POSITION", Value::Int(pos_acc));
        attrs.insert("NORMAL", Value::Int(nrm_acc));
        attrs.insert("COLOR_0", Value::Int(col_acc));

        let mut prim = Value::empty_map();
        prim.insert("attributes", attrs);
        prim.insert("indices", Value::Int(idx_acc));
        prim.insert("material", Value::Int(mat_idx));
        primitives.push(prim);
    }

    pad4(&mut bin);

    let mut asset_hdr = Value::empty_map();
    asset_hdr.insert("version", Value::Str("2.0".into()));
    asset_hdr.insert("generator", Value::Str("XianForge Rust 2.0".into()));

    let mut mesh = Value::empty_map();
    mesh.insert("name", Value::Str(model.asset_id.clone()));
    mesh.insert("primitives", Value::Seq(primitives));

    let mut node = Value::empty_map();
    node.insert("name", Value::Str(model.asset_id.clone()));
    node.insert("mesh", Value::Int(0));

    let mut scene = Value::empty_map();
    scene.insert("nodes", Value::Seq(vec![Value::Int(0)]));

    let mut buf_desc = Value::empty_map();
    buf_desc.insert("byteLength", Value::Int(bin.len() as i64));

    let mut gltf = Value::empty_map();
    gltf.insert("asset", asset_hdr);
    gltf.insert("scene", Value::Int(0));
    gltf.insert("scenes", Value::Seq(vec![scene]));
    gltf.insert("nodes", Value::Seq(vec![node]));
    gltf.insert("meshes", Value::Seq(vec![mesh]));
    gltf.insert("materials", Value::Seq(materials));
    gltf.insert("buffers", Value::Seq(vec![buf_desc]));
    gltf.insert("bufferViews", Value::Seq(buffer_views));
    gltf.insert("accessors", Value::Seq(accessors));

    let mut json_bytes = gltf.to_json_compact().into_bytes();
    while json_bytes.len() % 4 != 0 {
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

    fs::write(path, glb).map_err(|e| format!("write {}: {e}", path.display()))
}

fn pad4(buf: &mut Vec<u8>) -> usize {
    while buf.len() % 4 != 0 {
        buf.push(0);
    }
    buf.len()
}

fn push_bv(bvs: &mut Vec<Value>, offset: usize, len: usize, target: i64) -> i64 {
    let idx = bvs.len() as i64;
    let mut m = Value::empty_map();
    m.insert("buffer", Value::Int(0));
    m.insert("byteOffset", Value::Int(offset as i64));
    m.insert("byteLength", Value::Int(len as i64));
    m.insert("target", Value::Int(target));
    bvs.push(m);
    idx
}

fn push_acc(
    accs: &mut Vec<Value>,
    bv: i64,
    comp_type: i64,
    count: usize,
    kind: &str,
    minmax: Option<([f32; 3], [f32; 3])>,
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
