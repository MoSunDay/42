//! Pure Rust External 3D Mesh Importer (.obj & Binary glTF 2.0 .glb) -> Guofeng Deferred Cel-Shader Pipeline.
//!
//! Zero external crates: parses Wavefront .obj (triangles/quads/n-gons) and glTF 2.0 .glb
//! (JSON + BIN chunks, accessor/bufferView decoding for POSITION, optional COLOR_0, u16/u32 indices),
//! auto-centers, grounds on Y=0, normalizes height, recomputes smooth normals, and feeds directly into
//! XianForge's 2.5D Sprite Sheet + Ink Outline + Portrait + GLB pipeline!

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::core::data::{parse_json, Value};
use crate::core::ir::{make_mesh_part, AnimationClip, AssetModel, BonePose, MaterialSpec, ShaderType};
use crate::core::math3d::Vec3;
use crate::core::palette::hex_to_rgb;
use crate::core::primitives::xform_verts;

use super::append_extra_parts;

pub struct RawMeshData {
    pub vertices: Vec<Vec3>,
    pub faces: Vec<[u32; 3]>,
    pub colors: Option<Vec<Vec3>>,
}

/// Parse an ASCII Wavefront `.obj` file (supports v, f with v, v/vt, v//vn, v/vt/vn, negative indices & n-gon fan triangulation).
pub fn parse_obj_bytes(data: &[u8]) -> Result<RawMeshData, String> {
    let text = std::str::from_utf8(data).map_err(|e| format!("Invalid UTF-8 in OBJ: {e}"))?;
    let mut vertices: Vec<Vec3> = Vec::new();
    let mut vcolors: Vec<Vec3> = Vec::new();
    let mut has_vcolor = false;
    let mut faces: Vec<[u32; 3]> = Vec::new();

    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let mut parts = t.split_whitespace();
        let Some(tag) = parts.next() else { continue; };
        match tag {
            "v" => {
                let vals: Vec<f32> = parts.filter_map(|p| p.parse::<f32>().ok()).collect();
                if vals.len() >= 3 {
                    vertices.push(Vec3::new(vals[0], vals[1], vals[2]));
                    if vals.len() >= 6 {
                        has_vcolor = true;
                        vcolors.push(Vec3::new(vals[3], vals[4], vals[5]).clamp01());
                    } else {
                        vcolors.push(Vec3::new(0.82, 0.84, 0.88));
                    }
                }
            }
            "f" => {
                let mut idxs: Vec<u32> = Vec::new();
                for tok in parts {
                    let v_str = tok.split('/').next().unwrap_or("");
                    if let Ok(raw_i) = v_str.parse::<i64>() {
                        let resolved = if raw_i < 0 {
                            (vertices.len() as i64 + raw_i) as usize
                        } else {
                            (raw_i - 1) as usize
                        };
                        if resolved < vertices.len() {
                            idxs.push(resolved as u32);
                        }
                    }
                }
                if idxs.len() >= 3 {
                    for k in 1..(idxs.len() - 1) {
                        faces.push([idxs[0], idxs[k], idxs[k + 1]]);
                    }
                }
            }
            _ => {}
        }
    }

    if vertices.is_empty() || faces.is_empty() {
        return Err("OBJ contains no valid vertices or faces".into());
    }
    Ok(RawMeshData {
        vertices,
        faces,
        colors: if has_vcolor { Some(vcolors) } else { None },
    })
}

/// Parse a binary glTF 2.0 (`.glb`) container (JSON chunk + BIN chunk, all mesh primitives merged).
pub fn parse_glb_bytes(data: &[u8]) -> Result<RawMeshData, String> {
    if data.len() < 20 {
        return Err("GLB file too small (< 20 bytes)".into());
    }
    if &data[0..4] != b"glTF" {
        return Err("Invalid GLB magic (expected 'glTF')".into());
    }
    let version = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
    if version != 2 {
        return Err(format!("Unsupported GLB version {version} (expected 2)"));
    }

    let mut offset = 12usize;
    let mut json_bytes: Option<&[u8]> = None;
    let mut bin_bytes: Option<&[u8]> = None;

    while offset + 8 <= data.len() {
        let clen = u32::from_le_bytes([data[offset], data[offset + 1], data[offset + 2], data[offset + 3]]) as usize;
        let ctype = u32::from_le_bytes([data[offset + 4], data[offset + 5], data[offset + 6], data[offset + 7]]);
        offset += 8;
        if offset + clen > data.len() {
            break;
        }
        let chunk = &data[offset..offset + clen];
        if ctype == 0x4E4F534A {
            json_bytes = Some(chunk);
        } else if ctype == 0x004E4942 {
            bin_bytes = Some(chunk);
        }
        offset += clen;
    }

    let jbytes = json_bytes.ok_or_else(|| "GLB missing JSON chunk".to_string())?;
    let bin = bin_bytes.ok_or_else(|| "GLB missing BIN chunk".to_string())?;
    let jstr = std::str::from_utf8(jbytes).map_err(|e| format!("GLB JSON UTF-8: {e}"))?;
    let gltf = parse_json(jstr).map_err(|e| format!("GLB JSON parse: {e}"))?;

    let accessors = gltf.get("accessors").and_then(|v| v.as_seq()).ok_or("GLB missing accessors")?;
    let views = gltf.get("bufferViews").and_then(|v| v.as_seq()).ok_or("GLB missing bufferViews")?;
    let meshes = gltf.get("meshes").and_then(|v| v.as_seq()).ok_or("GLB missing meshes")?;

    let read_accessor_slice = |acc_idx: usize| -> Result<(&[u8], usize, usize, usize), String> {
        let acc = accessors.get(acc_idx).ok_or("Accessor out of bounds")?;
        let bv_idx = acc.get_i64("bufferView", -1) as usize;
        let bv = views.get(bv_idx).ok_or("bufferView out of bounds")?;
        let bv_off = bv.get_i64("byteOffset", 0) as usize;
        let bv_len = bv.get_i64("byteLength", 0) as usize;
        let acc_off = acc.get_i64("byteOffset", 0) as usize;
        let count = acc.get_i64("count", 0) as usize;
        let comp = acc.get_i64("componentType", 5126) as usize;
        let stride = bv.get_i64("byteStride", 0) as usize;
        let start = bv_off + acc_off;
        let end = (bv_off + bv_len).min(bin.len());
        if start > end {
            return Err("Accessor slice out of BIN bounds".into());
        }
        Ok((&bin[start..end], count, comp, stride))
    };

    let mut all_verts: Vec<Vec3> = Vec::new();
    let mut all_cols: Vec<Vec3> = Vec::new();
    let mut any_col = false;
    let mut all_faces: Vec<[u32; 3]> = Vec::new();

    for mesh in meshes {
        let Some(prims) = mesh.get("primitives").and_then(|v| v.as_seq()) else { continue; };
        for prim in prims {
            let Some(attrs) = prim.get("attributes") else { continue; };
            let pos_idx = attrs.get_i64("POSITION", -1);
            if pos_idx < 0 {
                continue;
            }
            let (pslice, pcount, pcomp, pstride) = read_accessor_slice(pos_idx as usize)?;
            if pcomp != 5126 {
                continue;
            }
            let step = if pstride >= 12 { pstride } else { 12 };
            let base_v = all_verts.len() as u32;
            for i in 0..pcount {
                let o = i * step;
                if o + 12 > pslice.len() {
                    break;
                }
                let x = f32::from_le_bytes([pslice[o], pslice[o + 1], pslice[o + 2], pslice[o + 3]]);
                let y = f32::from_le_bytes([pslice[o + 4], pslice[o + 5], pslice[o + 6], pslice[o + 7]]);
                let z = f32::from_le_bytes([pslice[o + 8], pslice[o + 9], pslice[o + 10], pslice[o + 11]]);
                all_verts.push(Vec3::new(x, y, z));
            }
            let added_n = (all_verts.len() as u32 - base_v) as usize;

            // Optional COLOR_0 vertex colors (VEC3 or VEC4 float)
            let col_idx = attrs.get_i64("COLOR_0", -1);
            if col_idx >= 0 {
                if let Ok((cslice, ccount, ccomp, cstride)) = read_accessor_slice(col_idx as usize) {
                    if ccomp == 5126 {
                        let acc_type = accessors[col_idx as usize].get_str("type", "VEC3");
                        let comps = if acc_type == "VEC4" { 4 } else { 3 };
                        let cstep = if cstride >= comps * 4 { cstride } else { comps * 4 };
                        any_col = true;
                        for i in 0..added_n {
                            let o = i.min(ccount.saturating_sub(1)) * cstep;
                            if o + 12 <= cslice.len() {
                                let r = f32::from_le_bytes([cslice[o], cslice[o + 1], cslice[o + 2], cslice[o + 3]]);
                                let g = f32::from_le_bytes([cslice[o + 4], cslice[o + 5], cslice[o + 6], cslice[o + 7]]);
                                let b = f32::from_le_bytes([cslice[o + 8], cslice[o + 9], cslice[o + 10], cslice[o + 11]]);
                                all_cols.push(Vec3::new(r, g, b).clamp01());
                            } else {
                                all_cols.push(Vec3::new(0.82, 0.84, 0.88));
                            }
                        }
                    } else {
                        for _ in 0..added_n {
                            all_cols.push(Vec3::new(0.82, 0.84, 0.88));
                        }
                    }
                } else {
                    for _ in 0..added_n {
                        all_cols.push(Vec3::new(0.82, 0.84, 0.88));
                    }
                }
            } else {
                for _ in 0..added_n {
                    all_cols.push(Vec3::new(0.82, 0.84, 0.88));
                }
            }

            let idx_acc = prim.get_i64("indices", -1);
            if idx_acc >= 0 {
                let (islice, icount, icomp, _) = read_accessor_slice(idx_acc as usize)?;
                let mut idxs: Vec<u32> = Vec::with_capacity(icount);
                match icomp {
                    5123 => {
                        // UNSIGNED_SHORT
                        for i in 0..icount {
                            let o = i * 2;
                            if o + 2 <= islice.len() {
                                idxs.push(u16::from_le_bytes([islice[o], islice[o + 1]]) as u32);
                            }
                        }
                    }
                    5125 => {
                        // UNSIGNED_INT
                        for i in 0..icount {
                            let o = i * 4;
                            if o + 4 <= islice.len() {
                                idxs.push(u32::from_le_bytes([islice[o], islice[o + 1], islice[o + 2], islice[o + 3]]));
                            }
                        }
                    }
                    5121 => {
                        // UNSIGNED_BYTE
                        for &b in islice.iter().take(icount) {
                            idxs.push(b as u32);
                        }
                    }
                    _ => {}
                }
                for tri in idxs.chunks_exact(3) {
                    if (tri[0] as usize) < added_n && (tri[1] as usize) < added_n && (tri[2] as usize) < added_n {
                        all_faces.push([base_v + tri[0], base_v + tri[1], base_v + tri[2]]);
                    }
                }
            } else {
                for i in (0..added_n).step_by(3) {
                    if i + 2 < added_n {
                        all_faces.push([base_v + i as u32, base_v + i as u32 + 1, base_v + i as u32 + 2]);
                    }
                }
            }
        }
    }

    if all_verts.is_empty() || all_faces.is_empty() {
        return Err("GLB contains no valid mesh triangles".into());
    }
    Ok(RawMeshData {
        vertices: all_verts,
        faces: all_faces,
        colors: if any_col { Some(all_cols) } else { None },
    })
}

pub fn load_external_mesh_file(path: &Path) -> Result<RawMeshData, String> {
    let bytes = fs::read(path).map_err(|e| format!("Read mesh {}: {e}", path.display()))?;
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
    match ext.as_str() {
        "glb" => parse_glb_bytes(&bytes),
        "obj" => parse_obj_bytes(&bytes),
        other => {
            if bytes.len() >= 4 && &bytes[0..4] == b"glTF" {
                parse_glb_bytes(&bytes)
            } else {
                Err(format!("Unsupported mesh format '.{other}' (use .obj or .glb)"))
            }
        }
    }
}

/// Build an `AssetModel` from an external `.obj` or `.glb` blueprint (`category: external`) with Guofeng shading & turntable/bobbing animations.
pub fn build_external_asset(bp: &Value) -> Result<AssetModel, String> {
    let aid = bp.get_str("id", "external_mesh");
    let name = bp.get_str("name", &aid);
    let mut pal: BTreeMap<String, String> = [
        ("primary", "#3D6DA8"),
        ("secondary", "#EBF1FA"),
        ("accent", "#E2B969"),
        ("ribbon", "#C9404A"),
    ]
    .iter()
    .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
    .collect();
    if let Some(pm) = bp.get("palette").and_then(|v| v.as_map()) {
        for (k, v) in pm {
            if let Some(s) = v.as_str() {
                pal.insert(k.clone(), s.to_string());
            }
        }
    }

    let ext = bp.get("external_mesh").ok_or("Missing 'external_mesh' block")?;
    let raw_path = ext.get_str("path", "");
    if raw_path.is_empty() {
        return Err("external_mesh.path is empty".into());
    }
    let mesh_path = resolve_mesh_path(&raw_path);
    let raw = load_external_mesh_file(&mesh_path)?;

    let target_h = ext.get_f32("target_height", 1.25).clamp(0.2, 4.0);
    let rot_deg = read_vec3(ext, "rot", [0.0, 0.0, 0.0]);
    let mut verts = if rot_deg[0].abs() > 1e-3 || rot_deg[1].abs() > 1e-3 || rot_deg[2].abs() > 1e-3 {
        xform_verts(raw.vertices, [0.0; 3], rot_deg, [1.0; 3])
    } else {
        raw.vertices
    };

    // Normalize bounding box: center X/Z at 0, ground Y at 0, scale uniformly to target_height!
    let mut mn = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
    let mut mx = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    for &v in &verts {
        mn.x = mn.x.min(v.x); mn.y = mn.y.min(v.y); mn.z = mn.z.min(v.z);
        mx.x = mx.x.max(v.x); mx.y = mx.y.max(v.y); mx.z = mx.z.max(v.z);
    }
    let span = (mx.y - mn.y).max((mx.x - mn.x).max(mx.z - mn.z)).max(1e-4);
    let scale = target_h / span;
    let cx = (mn.x + mx.x) * 0.5;
    let cz = (mn.z + mx.z) * 0.5;
    for v in &mut verts {
        v.x = (v.x - cx) * scale;
        v.y = (v.y - mn.y) * scale;
        v.z = (v.z - cz) * scale;
    }

    let shader_name = ext.get_str("shader", "cloth");
    let raw_color = ext.get_str("color", "primary");
    let hex_c = pal.get(&raw_color).map(|s| s.as_str()).unwrap_or(&raw_color);
    let base_rgb = hex_to_rgb(hex_c);
    let use_vcol = ext.get_bool("use_vertex_colors", true);

    let mat = MaterialSpec {
        name: format!("guofeng_{shader_name}"),
        shader: ShaderType::from_str(&shader_name),
        metallic: ext.get_f32("metallic", if shader_name == "metal" { 0.72 } else { 0.14 }),
        roughness: ext.get_f32("roughness", if shader_name == "jade" { 0.22 } else { 0.44 }),
        emissive: ext.get_f32("emissive", 0.0),
        opacity: 1.0,
        unlit: false,
        outline: ext.get_bool("outline", true),
        double_sided: ext.get_bool("double_sided", false),
    };

    let mut model = AssetModel::new(aid, name, "external");
    model.palette = pal.clone();
    model.rarity = bp.get_str("rarity", "epic");
    model.description = bp.get_str("description", "");
    model.add_bone("root", None, [0.0; 3], [0.0; 3]);
    model.add_bone("mesh_root", Some("root"), [0.0; 3], [0.0; 3]);

    let mut part = make_mesh_part(
        "imported_mesh",
        "mesh_root",
        verts,
        raw.faces,
        base_rgb,
        mat,
        0.16,
        None,
        false,
    );
    if use_vcol {
        if let Some(vc) = raw.colors {
            if vc.len() == part.colors.len() {
                // Blend original vertex colors slightly with warm Guofeng ink-grade tint
                let tint = ext.get_f32("color_tint", 0.18).clamp(0.0, 1.0);
                for (dst, src) in part.colors.iter_mut().zip(vc.iter()) {
                    *dst = (*src * (1.0 - tint) + base_rgb * tint).clamp01();
                }
            }
        }
    }
    model.add_part(part);
    append_extra_parts(&mut model, bp, &pal);

    // Subtle idle breathing + showcase turntable animation
    let mut idle_poses = Vec::new();
    for f in 0..6 {
        let ph = (f as f32 / 6.0) * std::f32::consts::TAU;
        let mut map = BTreeMap::new();
        map.insert("mesh_root".into(), BonePose { pos: [0.0, ph.sin() * 0.018, 0.0], rot: [0.0, ph.sin() * 3.0, 0.0], scale: [1.0; 3] });
        idle_poses.push(map);
    }
    model.animations.insert("idle".into(), AnimationClip { name: "idle".into(), frames: 6, fps: 8, loop_anim: true, frame_poses: idle_poses });

    let mut spin_poses = Vec::new();
    for f in 0..8 {
        let mut map = BTreeMap::new();
        map.insert("mesh_root".into(), BonePose { pos: [0.0; 3], rot: [0.0, f as f32 * 45.0, 0.0], scale: [1.0; 3] });
        spin_poses.push(map);
    }
    model.animations.insert("showcase".into(), AnimationClip { name: "showcase".into(), frames: 8, fps: 8, loop_anim: true, frame_poses: spin_poses });

    Ok(model)
}

fn resolve_mesh_path(raw: &str) -> PathBuf {
    let p = PathBuf::from(raw);
    if p.is_file() {
        return p;
    }
    if let Ok(cwd) = std::env::current_dir() {
        let c1 = cwd.join(raw);
        if c1.is_file() {
            return c1;
        }
        let c2 = cwd.join("assets").join("meshes").join(raw);
        if c2.is_file() {
            return c2;
        }
    }
    p
}

fn read_vec3(v: &Value, key: &str, def: [f32; 3]) -> [f32; 3] {
    if let Some(seq) = v.get(key).and_then(|x| x.as_seq()) {
        if seq.len() >= 3 {
            return [
                seq[0].as_f64().unwrap_or(def[0] as f64) as f32,
                seq[1].as_f64().unwrap_or(def[1] as f64) as f32,
                seq[2].as_f64().unwrap_or(def[2] as f64) as f32,
            ];
        }
    }
    def
}
