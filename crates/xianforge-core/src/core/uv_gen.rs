//! Pure-functional UV unwrapping, tangent-space basis generation, and 4-bone Linear Blend Skinning
//! (LBS) helpers shared across `xianforge-core`, `xianforge-studio`, and `game-client` GPU pipelines.

use std::f32::consts::TAU;

use super::ir::MeshPart;
use super::math3d::{transform_normal_mat3, Mat4, Vec3};

/// Generate seamless triplanar box-projected UVs from vertex positions and normals.
/// Chooses the dominant normal axis per vertex so existing procedural meshes receive distortion-free UVs.
pub fn generate_triplanar_uvs(vertices: &[Vec3], normals: &[Vec3], scale: f32) -> Vec<[f32; 2]> {
    let s = if scale.is_finite() && scale.abs() > 1e-5 { scale } else { 1.0 };
    vertices
        .iter()
        .enumerate()
        .map(|(i, &p)| {
            let n = normals.get(i).copied().unwrap_or(Vec3::UP);
            let ax = n.x.abs();
            let ay = n.y.abs();
            let az = n.z.abs();
            if ay >= ax && ay >= az {
                [p.x * s, p.z * s]
            } else if ax >= az {
                let sign = if n.x >= 0.0 { 1.0 } else { -1.0 };
                [p.z * sign * s, p.y * s]
            } else {
                let sign = if n.z >= 0.0 { 1.0 } else { -1.0 };
                [p.x * sign * s, p.y * s]
            }
        })
        .collect()
}

/// Generate cylindrical UVs around the vertical Y axis centered at `center_xz`.
/// Ideal for torsos, sleeves, limbs, pillars, tree trunks, and vessels.
pub fn generate_cylindrical_uvs(
    vertices: &[Vec3],
    center_xz: [f32; 2],
    height_scale: f32,
) -> Vec<[f32; 2]> {
    let hs = if height_scale.is_finite() && height_scale.abs() > 1e-5 {
        height_scale
    } else {
        1.0
    };
    vertices
        .iter()
        .map(|&p| {
            let dx = p.x - center_xz[0];
            let dz = p.z - center_xz[1];
            let u = (dz.atan2(dx) / TAU).rem_euclid(1.0);
            let v = p.y * hs;
            [u, v]
        })
        .collect()
}

/// Fallback orthonormal tangent perpendicular to `n` when triangle UVs are degenerate.
#[inline]
pub fn fallback_tangent(n: Vec3) -> [f32; 4] {
    let nn = if n.len() > 1e-6 { n.normalized() } else { Vec3::UP };
    let ref_axis = if nn.y.abs() < 0.95 { Vec3::UP } else { Vec3::new(1.0, 0.0, 0.0) };
    let t = ref_axis.cross(nn).normalized();
    let t = if t.len() > 1e-6 { t } else { Vec3::new(1.0, 0.0, 0.0) };
    [t.x, t.y, t.z, 1.0]
}

/// Compute smooth per-vertex orthogonalized tangents `[tx, ty, tz, handedness]` using Lengyel method.
/// Guarantees unit-length finite vectors with `w in {-1.0, +1.0}` even on degenerate UV triangles.
pub fn compute_vertex_tangents(
    vertices: &[Vec3],
    normals: &[Vec3],
    uvs: &[[f32; 2]],
    faces: &[[u32; 3]],
) -> Vec<[f32; 4]> {
    let count = vertices.len();
    if count == 0 {
        return Vec::new();
    }
    let mut tan1 = vec![Vec3::ZERO; count];
    let mut tan2 = vec![Vec3::ZERO; count];

    for &[ia, ib, ic] in faces {
        let (a, b, c) = (ia as usize, ib as usize, ic as usize);
        if a >= count || b >= count || c >= count {
            continue;
        }
        let v0 = vertices[a];
        let v1 = vertices[b];
        let v2 = vertices[c];
        let uv0 = uvs.get(a).copied().unwrap_or([0.0, 0.0]);
        let uv1 = uvs.get(b).copied().unwrap_or([0.0, 0.0]);
        let uv2 = uvs.get(c).copied().unwrap_or([0.0, 0.0]);

        let e1 = v1 - v0;
        let e2 = v2 - v0;
        let du1 = uv1[0] - uv0[0];
        let dv1 = uv1[1] - uv0[1];
        let du2 = uv2[0] - uv0[0];
        let dv2 = uv2[1] - uv0[1];
        let det = du1 * dv2 - du2 * dv1;
        if det.abs() < 1e-8 || !det.is_finite() {
            continue;
        }
        let inv = 1.0 / det;
        let sdir = (e1 * dv2 - e2 * dv1) * inv;
        let tdir = (e2 * du1 - e1 * du2) * inv;
        if !sdir.x.is_finite() || !tdir.x.is_finite() {
            continue;
        }
        tan1[a] = tan1[a] + sdir;
        tan1[b] = tan1[b] + sdir;
        tan1[c] = tan1[c] + sdir;
        tan2[a] = tan2[a] + tdir;
        tan2[b] = tan2[b] + tdir;
        tan2[c] = tan2[c] + tdir;
    }

    (0..count)
        .map(|i| {
            let n = normals.get(i).copied().unwrap_or(Vec3::UP).normalized();
            let t = tan1[i];
            let ortho = t - n * n.dot(t);
            if ortho.len() < 1e-6 || !ortho.x.is_finite() {
                return fallback_tangent(n);
            }
            let tu = ortho.normalized();
            let handedness = if n.cross(t).dot(tan2[i]) < 0.0 { -1.0 } else { 1.0 };
            [tu.x, tu.y, tu.z, handedness]
        })
        .collect()
}

/// Resolve per-vertex UVs and tangents for any `MeshPart`, generating triplanar UVs & Lengyel
/// tangents on demand when the part did not supply explicit attributes.
pub fn resolve_part_uvs_and_tangents(part: &MeshPart) -> (Vec<[f32; 2]>, Vec<[f32; 4]>) {
    let count = part.vertices.len();
    let uvs = if part.uvs.len() == count {
        part.uvs.clone()
    } else {
        generate_triplanar_uvs(&part.vertices, &part.normals, 1.0)
    };
    let tangents = if part.tangents.len() == count {
        part.tangents.clone()
    } else {
        compute_vertex_tangents(&part.vertices, &part.normals, &uvs, &part.faces)
    };
    (uvs, tangents)
}

/// Clamp joint indices to `< max_bones` and normalize 4-bone skinning weights to sum to `1.0`.
pub fn normalize_skin_weights(
    joints: [u8; 4],
    weights: [f32; 4],
    max_bones: u8,
) -> ([u8; 4], [f32; 4]) {
    let cap = max_bones.max(1) - 1;
    let clamped_joints = [
        joints[0].min(cap),
        joints[1].min(cap),
        joints[2].min(cap),
        joints[3].min(cap),
    ];
    let clean_w = [
        if weights[0].is_finite() && weights[0] > 0.0 { weights[0] } else { 0.0 },
        if weights[1].is_finite() && weights[1] > 0.0 { weights[1] } else { 0.0 },
        if weights[2].is_finite() && weights[2] > 0.0 { weights[2] } else { 0.0 },
        if weights[3].is_finite() && weights[3] > 0.0 { weights[3] } else { 0.0 },
    ];
    let sum = clean_w[0] + clean_w[1] + clean_w[2] + clean_w[3];
    if sum <= 1e-6 {
        return ([clamped_joints[0], 0, 0, 0], [1.0, 0.0, 0.0, 0.0]);
    }
    let inv = 1.0 / sum;
    (
        clamped_joints,
        [clean_w[0] * inv, clean_w[1] * inv, clean_w[2] * inv, clean_w[3] * inv],
    )
}

/// Pack 4 `u8` bone indices into a single GPU `u32` (`j0 | (j1<<8) | (j2<<16) | (j3<<24)`).
#[inline]
pub const fn pack_skin_joints(joints: [u8; 4]) -> u32 {
    (joints[0] as u32)
        | ((joints[1] as u32) << 8)
        | ((joints[2] as u32) << 16)
        | ((joints[3] as u32) << 24)
}

/// Unpack 4 `u8` bone indices from a GPU `u32`.
#[inline]
pub const fn unpack_skin_joints(packed: u32) -> [u8; 4] {
    [
        (packed & 0xFF) as u8,
        ((packed >> 8) & 0xFF) as u8,
        ((packed >> 16) & 0xFF) as u8,
        ((packed >> 24) & 0xFF) as u8,
    ]
}

/// Quantize normalized 4-bone weights into 4 `u8` values whose sum is strictly `255`
/// using largest-remainder distribution so GPU unpacking (`w / 255.0`) sums to exact `1.0`.
pub fn pack_skin_weights_unorm8(weights: [f32; 4]) -> u32 {
    let (_, nw) = normalize_skin_weights([0; 4], weights, 1);
    let scaled = [nw[0] * 255.0, nw[1] * 255.0, nw[2] * 255.0, nw[3] * 255.0];
    let mut floors = [
        scaled[0].floor() as u32,
        scaled[1].floor() as u32,
        scaled[2].floor() as u32,
        scaled[3].floor() as u32,
    ];
    let mut rem = 255i32 - (floors[0] + floors[1] + floors[2] + floors[3]) as i32;
    let mut fracs = [
        (0usize, scaled[0] - floors[0] as f32),
        (1usize, scaled[1] - floors[1] as f32),
        (2usize, scaled[2] - floors[2] as f32),
        (3usize, scaled[3] - floors[3] as f32),
    ];
    fracs.sort_by(|a, b| b.1.total_cmp(&a.1));
    for &(idx, _) in &fracs {
        if rem <= 0 {
            break;
        }
        floors[idx] += 1;
        rem -= 1;
    }
    (floors[0] & 0xFF)
        | ((floors[1] & 0xFF) << 8)
        | ((floors[2] & 0xFF) << 16)
        | ((floors[3] & 0xFF) << 24)
}

/// Unpack GPU `u32` quantized weights back to normalized `[f32; 4]`.
#[inline]
pub fn unpack_skin_weights_unorm8(packed: u32) -> [f32; 4] {
    [
        (packed & 0xFF) as f32 / 255.0,
        ((packed >> 8) & 0xFF) as f32 / 255.0,
        ((packed >> 16) & 0xFF) as f32 / 255.0,
        ((packed >> 24) & 0xFF) as f32 / 255.0,
    ]
}

/// Evaluate CPU 4-bone Linear Blend Skinning (LBS) matching the GPU WGSL shader identically.
pub fn skin_vertex_4bone(
    pos: Vec3,
    normal: Vec3,
    tangent: [f32; 4],
    joints: [u8; 4],
    weights: [f32; 4],
    bone_mats: &[Mat4],
) -> (Vec3, Vec3, [f32; 4]) {
    if bone_mats.is_empty() {
        return (pos, normal, tangent);
    }
    let last = bone_mats.len() - 1;
    let (_, w) = normalize_skin_weights(joints, weights, bone_mats.len().min(255) as u8);
    let mut sp = Vec3::ZERO;
    let mut sn = Vec3::ZERO;
    let mut st = Vec3::ZERO;
    let t_vec = Vec3::new(tangent[0], tangent[1], tangent[2]);

    for k in 0..4 {
        let wk = w[k];
        if wk <= 1e-6 {
            continue;
        }
        let m = &bone_mats[(joints[k] as usize).min(last)];
        let nm = m.normal_matrix();
        sp = sp + m.transform_point(pos) * wk;
        sn = sn + transform_normal_mat3(normal, &nm) * wk;
        st = st + transform_normal_mat3(t_vec, &nm) * wk;
    }
    let final_n = if sn.len() > 1e-6 { sn.normalized() } else { normal };
    let ortho_t = st - final_n * final_n.dot(st);
    let final_t = if ortho_t.len() > 1e-6 {
        let tu = ortho_t.normalized();
        [tu.x, tu.y, tu.z, tangent[3]]
    } else {
        fallback_tangent(final_n)
    };
    (sp, final_n, final_t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triplanar_and_tangents_are_finite_and_orthogonal() {
        let verts = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        ];
        let norms = vec![Vec3::new(0.0, 0.0, 1.0); 4];
        let faces = vec![[0, 1, 2], [0, 2, 3]];
        let uvs = generate_triplanar_uvs(&verts, &norms, 2.0);
        assert_eq!(uvs.len(), 4);
        assert!((uvs[2][0] - 2.0).abs() < 1e-5 && (uvs[2][1] - 2.0).abs() < 1e-5);

        let tangents = compute_vertex_tangents(&verts, &norms, &uvs, &faces);
        assert_eq!(tangents.len(), 4);
        for (t, &n) in tangents.iter().zip(&norms) {
            let tv = Vec3::new(t[0], t[1], t[2]);
            assert!((tv.len() - 1.0).abs() < 1e-4);
            assert!(tv.dot(n).abs() < 1e-4);
            assert!(t[3] == 1.0 || t[3] == -1.0);
        }
    }

    #[test]
    fn skin_weight_packing_sums_to_exact_255() {
        let cases = [
            [0.3333, 0.3333, 0.3334, 0.0],
            [0.25, 0.25, 0.25, 0.25],
            [0.7, 0.2, 0.07, 0.03],
            [0.0, 0.0, 0.0, 0.0],
            [-1.0, f32::NAN, 2.0, 1.0],
        ];
        for w in cases {
            let packed = pack_skin_weights_unorm8(w);
            let sum = (packed & 0xFF)
                + ((packed >> 8) & 0xFF)
                + ((packed >> 16) & 0xFF)
                + ((packed >> 24) & 0xFF);
            assert_eq!(sum, 255, "packed sum must equal 255 for {w:?}");
            let unpacked = unpack_skin_weights_unorm8(packed);
            let fsum: f32 = unpacked.iter().sum();
            assert!((fsum - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn cpu_4bone_lbs_blends_translations_linearly() {
        let m0 = Mat4::trs([0.0, 0.0, 0.0], [0.0; 3], [1.0; 3]);
        let m1 = Mat4::trs([2.0, 4.0, 0.0], [0.0; 3], [1.0; 3]);
        let (p, n, t) = skin_vertex_4bone(
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            [1.0, 0.0, 0.0, 1.0],
            [0, 1, 0, 0],
            [0.25, 0.75, 0.0, 0.0],
            &[m0, m1],
        );
        assert!((p.x - 1.5).abs() < 1e-4);
        assert!((p.y - 4.0).abs() < 1e-4);
        assert!((n.z - 1.0).abs() < 1e-4);
        assert!((t[0] - 1.0).abs() < 1e-4);
    }
}
