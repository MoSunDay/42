//! Advanced pure-functional 3D organic & architectural mesh primitives for `mesh_graph`:
//! `loft`, `sweep` (Parallel-Transport Bishop frames), `ribbon` (flow UV + bone progression),
//! and `sdf_blend` (smooth 3D CSG union/sub via watertight Marching Tetrahedra).

use std::f32::consts::TAU;

use crate::core::math3d::{catmull_rom_chain, Vec3};

/// Intermediate indexed mesh with explicit UVs returned by advanced primitives & modifiers.
#[derive(Debug, Clone, Default)]
pub struct RichMesh {
    pub verts: Vec<Vec3>,
    pub faces: Vec<[u32; 3]>,
    pub uvs: Vec<[f32; 2]>,
}

/// Cross-section ring for `make_loft`.
#[derive(Debug, Clone)]
pub struct LoftRing {
    pub center: Vec3,
    pub rx: f32,
    pub rz: f32,
    pub twist_deg: f32,
}

/// Generate a 2D unit cross-section polygon (`circle`, `diamond`, `hex`, `star`, `square`).
pub fn make_profile_2d(shape: &str, sides: usize, inner_ratio: f32) -> Vec<[f32; 2]> {
    let s = shape.trim().to_ascii_lowercase();
    match s.as_str() {
        "diamond" => vec![[1.0, 0.0], [0.0, 0.35], [-1.0, 0.0], [0.0, -0.35]],
        "square" | "rect" => vec![[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]],
        "star" => {
            let pts = sides.clamp(3, 12);
            let ir = inner_ratio.clamp(0.18, 0.92);
            (0..pts * 2)
                .map(|i| {
                    let a = TAU * (i as f32) / ((pts * 2) as f32);
                    let r = if i % 2 == 0 { 1.0 } else { ir };
                    [a.cos() * r, a.sin() * r]
                })
                .collect()
        }
        _ => {
            let n = if s == "hex" { 6 } else { sides.clamp(3, 48) };
            (0..n)
                .map(|i| {
                    let a = TAU * (i as f32) / (n as f32);
                    [a.cos(), a.sin()]
                })
                .collect()
        }
    }
}

/// Multi-ring lofted surface with arbitrary 2D cross-section, twist, and automatic cylindrical UVs.
pub fn make_loft(
    rings: &[LoftRing],
    profile_2d: &[[f32; 2]],
    cap_bottom: bool,
    cap_top: bool,
) -> RichMesh {
    let n_rings = rings.len();
    let n_prof = profile_2d.len();
    if n_rings < 2 || n_prof < 3 {
        return RichMesh::default();
    }
    let mut verts = Vec::with_capacity(n_rings * (n_prof + 1) + 2);
    let mut uvs = Vec::with_capacity(n_rings * (n_prof + 1) + 2);
    let mut faces = Vec::new();
    let stride = n_prof + 1;

    for (ri, ring) in rings.iter().enumerate() {
        let v_coord = ri as f32 / (n_rings - 1) as f32;
        let (st, ct) = ring.twist_deg.to_radians().sin_cos();
        for pi in 0..=n_prof {
            let p = profile_2d[pi % n_prof];
            let lx = p[0] * ring.rx;
            let lz = p[1] * ring.rz;
            let rx = lx * ct - lz * st;
            let rz = lx * st + lz * ct;
            verts.push(Vec3::new(ring.center.x + rx, ring.center.y, ring.center.z + rz));
            uvs.push([pi as f32 / n_prof as f32, v_coord]);
        }
    }

    for ri in 0..(n_rings - 1) {
        let r0 = (ri * stride) as u32;
        let r1 = ((ri + 1) * stride) as u32;
        for pi in 0..n_prof as u32 {
            faces.push([r0 + pi, r0 + pi + 1, r1 + pi + 1]);
            faces.push([r0 + pi, r1 + pi + 1, r1 + pi]);
        }
    }

    if cap_bottom {
        let c_idx = verts.len() as u32;
        verts.push(rings[0].center);
        uvs.push([0.5, 0.0]);
        for pi in 0..n_prof as u32 {
            faces.push([c_idx, pi + 1, pi]);
        }
    }
    if cap_top {
        let c_idx = verts.len() as u32;
        let top_base = ((n_rings - 1) * stride) as u32;
        verts.push(rings[n_rings - 1].center);
        uvs.push([0.5, 1.0]);
        for pi in 0..n_prof as u32 {
            faces.push([c_idx, top_base + pi, top_base + pi + 1]);
        }
    }

    RichMesh { verts, faces, uvs }
}

/// Sweep a 2D cross-section along a 3D Catmull-Rom curve using twist-free Parallel Transport frames.
pub fn make_sweep(
    path: &[Vec3],
    profile_2d: &[[f32; 2]],
    scales: &[f32],
    subdivisions: usize,
    cap_ends: bool,
) -> RichMesh {
    let spine = catmull_rom_chain(path, subdivisions.clamp(1, 12));
    let n = spine.len();
    let m = profile_2d.len();
    if n < 2 || m < 3 {
        return RichMesh::default();
    }

    let mut tangents = Vec::with_capacity(n);
    for i in 0..n {
        let dir = if i == 0 {
            spine[1] - spine[0]
        } else if i == n - 1 {
            spine[n - 1] - spine[n - 2]
        } else {
            spine[i + 1] - spine[i - 1]
        };
        tangents.push(if dir.len() > 1e-6 { dir.normalized() } else { Vec3::UP });
    }

    // Twist-minimizing Bishop / Parallel-Transport frame along curve
    let t0 = tangents[0];
    let up_ref = if t0.y.abs() < 0.92 { Vec3::UP } else { Vec3::new(1.0, 0.0, 0.0) };
    let mut right = t0.cross(up_ref).normalized();
    let mut normal = right.cross(t0).normalized();

    let stride = m + 1;
    let mut verts = Vec::with_capacity(n * stride + 2);
    let mut uvs = Vec::with_capacity(n * stride + 2);
    let mut faces = Vec::new();

    for i in 0..n {
        if i > 0 {
            let t = tangents[i];
            let proj = right - t * right.dot(t);
            if proj.len() > 1e-5 {
                right = proj.normalized();
                normal = right.cross(t).normalized();
            }
        }
        let frac = i as f32 / (n - 1) as f32;
        let scl = sample_scalar_curve(scales, frac).max(0.002);
        let c = spine[i];
        for j in 0..=m {
            let p = profile_2d[j % m];
            let wp = c + right * (p[0] * scl) + normal * (p[1] * scl);
            verts.push(wp);
            uvs.push([j as f32 / m as f32, frac]);
        }
    }

    for i in 0..(n - 1) {
        let r0 = (i * stride) as u32;
        let r1 = ((i + 1) * stride) as u32;
        for j in 0..m as u32 {
            faces.push([r0 + j, r0 + j + 1, r1 + j + 1]);
            faces.push([r0 + j, r1 + j + 1, r1 + j]);
        }
    }

    if cap_ends {
        let c0 = verts.len() as u32;
        verts.push(spine[0]);
        uvs.push([0.5, 0.0]);
        for j in 0..m as u32 {
            faces.push([c0, j + 1, j]);
        }
        let c1 = verts.len() as u32;
        let top = ((n - 1) * stride) as u32;
        verts.push(spine[n - 1]);
        uvs.push([0.5, 1.0]);
        for j in 0..m as u32 {
            faces.push([c1, top + j, top + j + 1]);
        }
    }

    RichMesh { verts, faces, uvs }
}

/// Flow ribbon primitive (for silk sashes, wide sleeves, sword tassels) with clean `[0..1]` flow UVs.
pub fn make_flow_ribbon(
    path: &[Vec3],
    widths: &[f32],
    subdivisions: usize,
    thickness: f32,
) -> RichMesh {
    let t = thickness.clamp(0.004, 0.25);
    let prof = [[1.0, 0.0], [0.0, t], [-1.0, 0.0], [0.0, -t]];
    make_sweep(path, &prof, widths, subdivisions, true)
}

pub use super::sdf::{make_sdf_blend, SdfOp, SdfPrim, SdfShape};

fn sample_scalar_curve(vals: &[f32], t: f32) -> f32 {
    if vals.is_empty() { return 0.1; }
    if vals.len() == 1 { return vals[0]; }
    let pos = t.clamp(0.0, 1.0) * (vals.len() - 1) as f32;
    let i0 = (pos.floor() as usize).min(vals.len() - 1);
    let i1 = (i0 + 1).min(vals.len() - 1);
    let frac = pos - i0 as f32;
    vals[i0] + (vals[i1] - vals[i0]) * frac
}
