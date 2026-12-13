//! Structural glTF 2.0 binary (`.glb`) integrity validator.
//!
//! Verifies header magic/version/length, 4-byte chunk alignment, bufferView bounds &
//! alignment, accessor component/type/byteLength bounds, skin joints + `inverseBindMatrices`,
//! `JOINTS_0`/`WEIGHTS_0` attributes, animation channel/sampler references, and unit quaternions.

use crate::core::data::parse_json;

/// Summary returned by [`validate_glb_bytes`].
#[derive(Debug, Clone)]
pub struct GlbInspection {
    pub total_bytes: usize,
    pub node_count: usize,
    pub mesh_count: usize,
    pub primitive_count: usize,
    pub skin_count: usize,
    pub joint_count: usize,
    pub animation_count: usize,
    pub animation_names: Vec<String>,
    pub accessor_count: usize,
    pub buffer_view_count: usize,
    pub has_joints_0: bool,
    pub has_weights_0: bool,
    pub has_inverse_bind_matrices: bool,
}

/// Validate a binary glTF 2.0 (`.glb`) buffer for structural, byte-alignment, skin, and animation integrity.
pub fn validate_glb_bytes(bytes: &[u8]) -> Result<GlbInspection, String> {
    if bytes.len() < 28 {
        return Err("GLB truncated (< 28 bytes)".into());
    }
    if &bytes[0..4] != b"glTF" {
        return Err("Invalid GLB magic header".into());
    }
    let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    if version != 2 {
        return Err(format!("Expected glTF version 2, got {version}"));
    }
    let declared_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    if declared_len != bytes.len() {
        return Err(format!("GLB length mismatch: header={declared_len}, actual={}", bytes.len()));
    }
    let json_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let json_type = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    if json_type != 0x4E4F534A || !json_len.is_multiple_of(4) || 20 + json_len + 8 > bytes.len() {
        return Err("Invalid or unaligned JSON chunk".into());
    }
    let json_str = std::str::from_utf8(&bytes[20..20 + json_len]).map_err(|e| e.to_string())?;
    let bin_hdr = 20 + json_len;
    let bin_len = u32::from_le_bytes([bytes[bin_hdr], bytes[bin_hdr + 1], bytes[bin_hdr + 2], bytes[bin_hdr + 3]]) as usize;
    let bin_type = u32::from_le_bytes([bytes[bin_hdr + 4], bytes[bin_hdr + 5], bytes[bin_hdr + 6], bytes[bin_hdr + 7]]);
    if bin_type != 0x004E4942 || !bin_len.is_multiple_of(4) || bin_hdr + 8 + bin_len != bytes.len() {
        return Err("Invalid or unaligned BIN chunk".into());
    }
    let bin = &bytes[bin_hdr + 8..];
    let gltf = parse_json(json_str).map_err(|e| format!("Invalid glTF JSON: {e}"))?;

    let bvs = gltf.get("bufferViews").and_then(|v| v.as_seq()).ok_or("Missing bufferViews")?;
    let accs = gltf.get("accessors").and_then(|v| v.as_seq()).ok_or("Missing accessors")?;
    let nodes = gltf.get("nodes").and_then(|v| v.as_seq()).ok_or("Missing nodes")?;
    let meshes = gltf.get("meshes").and_then(|v| v.as_seq()).ok_or("Missing meshes")?;

    for (bi, bv) in bvs.iter().enumerate() {
        let off = bv.get_i64("byteOffset", -1);
        let len = bv.get_i64("byteLength", -1);
        if off < 0 || len < 0 || !(off as usize).is_multiple_of(4) || (off as usize) + (len as usize) > bin.len() {
            return Err(format!("bufferView[{bi}] invalid offset/length ({off}/{len} vs bin {})", bin.len()));
        }
    }
    for (ai, acc) in accs.iter().enumerate() {
        let bvi = acc.get_i64("bufferView", -1);
        if bvi < 0 || bvi as usize >= bvs.len() {
            return Err(format!("accessor[{ai}] references invalid bufferView {bvi}"));
        }
        let ct = acc.get_i64("componentType", 0);
        let comp_sz = match ct {
            5120 | 5121 => 1usize,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            _ => return Err(format!("accessor[{ai}] bad componentType {ct}")),
        };
        let elem_n = match acc.get_str("type", "").as_str() {
            "SCALAR" => 1usize,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            "MAT4" => 16,
            o => return Err(format!("accessor[{ai}] bad type '{o}'")),
        };
        let count = acc.get_i64("count", -1);
        let bv_len = bvs[bvi as usize].get_i64("byteLength", 0) as usize;
        if count <= 0 || (count as usize) * elem_n * comp_sz > bv_len {
            return Err(format!("accessor[{ai}] overflows bufferView[{bvi}]"));
        }
    }

    // Validate node children & unit rotation quaternions
    for (ni, node) in nodes.iter().enumerate() {
        if let Some(ch) = node.get("children").and_then(|v| v.as_seq()) {
            if ch.is_empty() {
                return Err(format!("node[{ni}] has empty children array"));
            }
            for c in ch {
                let ci = c.as_i64().unwrap_or(-1);
                if ci < 0 || ci as usize >= nodes.len() {
                    return Err(format!("node[{ni}] child {ci} out of range"));
                }
            }
        }
        if let Some(rot) = node.get("rotation").and_then(|v| v.as_seq()) {
            if rot.len() != 4 {
                return Err(format!("node[{ni}] rotation must have 4 components"));
            }
            let n2: f64 = rot.iter().map(|v| v.as_f64().unwrap_or(0.0).powi(2)).sum();
            if (n2.sqrt() - 1.0).abs() > 1e-3 {
                return Err(format!("node[{ni}] rotation quaternion is non-unit ({n2})"));
            }
        }
    }

    let mut primitive_count = 0usize;
    let mut has_joints_0 = false;
    let mut has_weights_0 = false;
    for m in meshes {
        if let Some(prims) = m.get("primitives").and_then(|v| v.as_seq()) {
            primitive_count += prims.len();
            for p in prims {
                if let Some(attrs) = p.get("attributes") {
                    if attrs.get("JOINTS_0").is_some() { has_joints_0 = true; }
                    if attrs.get("WEIGHTS_0").is_some() { has_weights_0 = true; }
                }
            }
        }
    }

    let skins = gltf.get("skins").and_then(|v| v.as_seq()).unwrap_or(&[]);
    let mut joint_count = 0usize;
    let mut has_ibm = false;
    for (si, sk) in skins.iter().enumerate() {
        let jts = sk.get("joints").and_then(|v| v.as_seq()).ok_or("skin missing joints")?;
        joint_count += jts.len();
        for j in jts {
            let ni = j.as_i64().unwrap_or(-1);
            if ni < 0 || ni as usize >= nodes.len() {
                return Err(format!("skin[{si}] joint node {ni} out of range"));
            }
        }
        if let Some(ibm_i) = sk.get("inverseBindMatrices").and_then(|v| v.as_i64()) {
            has_ibm = true;
            if ibm_i < 0 || ibm_i as usize >= accs.len() {
                return Err(format!("skin[{si}] inverseBindMatrices accessor {ibm_i} out of range"));
            }
            if accs[ibm_i as usize].get_i64("count", 0) as usize != jts.len() {
                return Err(format!("skin[{si}] IBM count mismatch"));
            }
            let bvi = accs[ibm_i as usize].get_i64("bufferView", -1) as usize;
            if bvs[bvi].get("target").is_some() {
                return Err(format!("skin[{si}] IBM bufferView must omit target"));
            }
        }
    }

    let anims = gltf.get("animations").and_then(|v| v.as_seq()).unwrap_or(&[]);
    let mut animation_names = Vec::with_capacity(anims.len());
    for (ai, an) in anims.iter().enumerate() {
        animation_names.push(an.get_str("name", &format!("anim_{ai}")));
        let smps = an.get("samplers").and_then(|v| v.as_seq()).ok_or("anim missing samplers")?;
        let chs = an.get("channels").and_then(|v| v.as_seq()).ok_or("anim missing channels")?;
        if smps.is_empty() || chs.is_empty() {
            return Err(format!("animation[{ai}] has empty samplers or channels"));
        }
        for smp in smps {
            let in_i = smp.get_i64("input", -1);
            let out_i = smp.get_i64("output", -1);
            if in_i < 0 || in_i as usize >= accs.len() || out_i < 0 || out_i as usize >= accs.len() {
                return Err(format!("animation[{ai}] sampler accessor out of range"));
            }
            if accs[in_i as usize].get("min").is_none() || accs[in_i as usize].get("max").is_none() {
                return Err(format!("animation[{ai}] input accessor missing min/max"));
            }
            let in_bv = accs[in_i as usize].get_i64("bufferView", -1) as usize;
            let out_bv = accs[out_i as usize].get_i64("bufferView", -1) as usize;
            if bvs[in_bv].get("target").is_some() || bvs[out_bv].get("target").is_some() {
                return Err(format!("animation[{ai}] sampler bufferView must omit target"));
            }
        }
        for ch in chs {
            let si = ch.get_i64("sampler", -1);
            let ni = ch.get_path("target.node").and_then(|v| v.as_i64()).unwrap_or(-1);
            if si < 0 || si as usize >= smps.len() || ni < 0 || ni as usize >= nodes.len() {
                return Err(format!("animation[{ai}] channel references out-of-range sampler/node"));
            }
            // Verify rotation sampler outputs are unit quaternions
            if ch.get_path("target.path").and_then(|v| v.as_str()) == Some("rotation") {
                let out_i = smps[si as usize].get_i64("output", -1) as usize;
                let count = accs[out_i].get_i64("count", 0) as usize;
                let bv_i = accs[out_i].get_i64("bufferView", -1) as usize;
                let off = bvs[bv_i].get_i64("byteOffset", 0) as usize;
                for k in 0..count {
                    let base = off + k * 16;
                    let qx = f32::from_le_bytes(bin[base..base + 4].try_into().unwrap());
                    let qy = f32::from_le_bytes(bin[base + 4..base + 8].try_into().unwrap());
                    let qz = f32::from_le_bytes(bin[base + 8..base + 12].try_into().unwrap());
                    let qw = f32::from_le_bytes(bin[base + 12..base + 16].try_into().unwrap());
                    let mag = (qx * qx + qy * qy + qz * qz + qw * qw).sqrt();
                    if (mag - 1.0).abs() > 1e-3 {
                        return Err(format!("animation[{ai}] rotation key[{k}] non-unit quat ({mag})"));
                    }
                }
            }
        }
    }

    Ok(GlbInspection {
        total_bytes: bytes.len(),
        node_count: nodes.len(),
        mesh_count: meshes.len(),
        primitive_count,
        skin_count: skins.len(),
        joint_count,
        animation_count: anims.len(),
        animation_names,
        accessor_count: accs.len(),
        buffer_view_count: bvs.len(),
        has_joints_0,
        has_weights_0,
        has_inverse_bind_matrices: has_ibm,
    })
}
