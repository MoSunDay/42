//! Smooth 3D SDF CSG primitives (`Sphere`, `Capsule`, `Box`) & Marching Tetrahedra isosurface extractor.

use crate::core::math3d::Vec3;

use super::organic_prims::RichMesh;

#[derive(Debug, Clone, Copy)]
pub enum SdfOp {
    SmoothUnion,
    SmoothSub,
}

#[derive(Debug, Clone)]
pub enum SdfShape {
    Sphere { center: Vec3, radius: f32 },
    Capsule { a: Vec3, b: Vec3, radius: f32 },
    Box { center: Vec3, half: Vec3, round: f32 },
}

#[derive(Debug, Clone)]
pub struct SdfPrim {
    pub shape: SdfShape,
    pub op: SdfOp,
    pub smooth_k: f32,
}

fn eval_shape_sdf(p: Vec3, shape: &SdfShape) -> f32 {
    match shape {
        SdfShape::Sphere { center, radius } => (p - *center).len() - *radius,
        SdfShape::Capsule { a, b, radius } => {
            let pa = p - *a;
            let ba = *b - *a;
            let h = (pa.dot(ba) / ba.dot(ba).max(1e-6)).clamp(0.0, 1.0);
            (pa - ba * h).len() - *radius
        }
        SdfShape::Box { center, half, round } => {
            let d = Vec3::new(
                (p.x - center.x).abs() - half.x,
                (p.y - center.y).abs() - half.y,
                (p.z - center.z).abs() - half.z,
            );
            let out = Vec3::new(d.x.max(0.0), d.y.max(0.0), d.z.max(0.0)).len();
            let inside = d.x.max(d.y).max(d.z).min(0.0);
            out + inside - *round
        }
    }
}

#[inline]
fn smin(a: f32, b: f32, k: f32) -> f32 {
    let kk = k.max(1e-4);
    let h = (0.5 + 0.5 * (b - a) / kk).clamp(0.0, 1.0);
    (b + (a - b) * h) - kk * h * (1.0 - h)
}

fn eval_scene_sdf(p: Vec3, prims: &[SdfPrim]) -> f32 {
    let mut d = f32::MAX;
    for (i, pr) in prims.iter().enumerate() {
        let dp = eval_shape_sdf(p, &pr.shape);
        if i == 0 {
            d = dp;
        } else {
            d = match pr.op {
                SdfOp::SmoothUnion => smin(d, dp, pr.smooth_k),
                SdfOp::SmoothSub => -smin(-d, dp, pr.smooth_k),
            };
        }
    }
    d
}

/// Extract a watertight smooth 3D SDF blend mesh via 6-tetrahedra-per-cube Marching Tetrahedra.
pub fn make_sdf_blend(prims: &[SdfPrim], grid_res: usize) -> RichMesh {
    if prims.is_empty() {
        return RichMesh::default();
    }
    let res = grid_res.clamp(8, 32);
    let mut bmin = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
    let mut bmax = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    for pr in prims {
        let (p0, p1) = match pr.shape {
            SdfShape::Sphere { center, radius } => {
                let r = Vec3::new(radius, radius, radius);
                (center - r, center + r)
            }
            SdfShape::Capsule { a, b, radius } => {
                let r = Vec3::new(radius, radius, radius);
                (
                    Vec3::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z)) - r,
                    Vec3::new(a.x.max(b.x), a.y.max(b.y), a.z.max(b.z)) + r,
                )
            }
            SdfShape::Box { center, half, round } => {
                let e = half + Vec3::new(round, round, round);
                (center - e, center + e)
            }
        };
        let pad = pr.smooth_k + 0.08;
        bmin = Vec3::new(bmin.x.min(p0.x - pad), bmin.y.min(p0.y - pad), bmin.z.min(p0.z - pad));
        bmax = Vec3::new(bmax.x.max(p1.x + pad), bmax.y.max(p1.y + pad), bmax.z.max(p1.z + pad));
    }

    let n = res + 1;
    let step = (bmax - bmin) * (1.0 / res as f32);
    let mut grid = Vec::with_capacity(n * n * n);
    for z in 0..n {
        for y in 0..n {
            for x in 0..n {
                let p = Vec3::new(
                    bmin.x + x as f32 * step.x,
                    bmin.y + y as f32 * step.y,
                    bmin.z + z as f32 * step.z,
                );
                grid.push((p, eval_scene_sdf(p, prims)));
            }
        }
    }

    let idx3 = |x: usize, y: usize, z: usize| (z * n + y) * n + x;
    const TETS: [[usize; 4]; 6] = [
        [0, 5, 1, 6], [0, 1, 2, 6], [0, 2, 3, 6],
        [0, 3, 7, 6], [0, 7, 4, 6], [0, 4, 5, 6],
    ];
    let mut verts = Vec::new();
    let mut faces = Vec::new();

    for z in 0..res {
        for y in 0..res {
            for x in 0..res {
                let c = [
                    grid[idx3(x, y, z)],             grid[idx3(x + 1, y, z)],
                    grid[idx3(x + 1, y + 1, z)],     grid[idx3(x, y + 1, z)],
                    grid[idx3(x, y, z + 1)],         grid[idx3(x + 1, y, z + 1)],
                    grid[idx3(x + 1, y + 1, z + 1)], grid[idx3(x, y + 1, z + 1)],
                ];
                for tet in TETS {
                    emit_tet_iso([c[tet[0]], c[tet[1]], c[tet[2]], c[tet[3]]], &mut verts, &mut faces);
                }
            }
        }
    }

    let span = bmax - bmin;
    let uvs = verts
        .iter()
        .map(|v| [
            ((v.x - bmin.x) / span.x.max(1e-5)).clamp(0.0, 1.0),
            ((v.y - bmin.y) / span.y.max(1e-5)).clamp(0.0, 1.0),
        ])
        .collect();
    RichMesh { verts, faces, uvs }
}

fn lerp_iso(a: (Vec3, f32), b: (Vec3, f32)) -> Vec3 {
    let denom = b.1 - a.1;
    let t = if denom.abs() > 1e-6 { (-a.1 / denom).clamp(0.0, 1.0) } else { 0.5 };
    a.0.lerp(b.0, t)
}

fn emit_tet_iso(t: [(Vec3, f32); 4], verts: &mut Vec<Vec3>, faces: &mut Vec<[u32; 3]>) {
    let mut inside = Vec::with_capacity(4);
    let mut outside = Vec::with_capacity(4);
    for v in t {
        if v.1 < 0.0 { inside.push(v); } else { outside.push(v); }
    }
    let push_tri = |p0: Vec3, p1: Vec3, p2: Vec3, out_ref: Vec3, vs: &mut Vec<Vec3>, fs: &mut Vec<[u32; 3]>| {
        let n = (p1 - p0).cross(p2 - p0);
        if n.len() < 1e-8 { return; }
        let base = vs.len() as u32;
        if n.dot(out_ref - p0) >= 0.0 {
            vs.extend_from_slice(&[p0, p1, p2]);
        } else {
            vs.extend_from_slice(&[p0, p2, p1]);
        }
        fs.push([base, base + 1, base + 2]);
    };

    match inside.len() {
        1 => {
            let p0 = lerp_iso(inside[0], outside[0]);
            let p1 = lerp_iso(inside[0], outside[1]);
            let p2 = lerp_iso(inside[0], outside[2]);
            push_tri(p0, p1, p2, outside[0].0, verts, faces);
        }
        3 => {
            let p0 = lerp_iso(inside[0], outside[0]);
            let p1 = lerp_iso(inside[1], outside[0]);
            let p2 = lerp_iso(inside[2], outside[0]);
            push_tri(p0, p1, p2, outside[0].0, verts, faces);
        }
        2 => {
            let a = lerp_iso(inside[0], outside[0]);
            let b = lerp_iso(inside[0], outside[1]);
            let c = lerp_iso(inside[1], outside[1]);
            let d = lerp_iso(inside[1], outside[0]);
            push_tri(a, b, c, outside[0].0, verts, faces);
            push_tri(a, c, d, outside[0].0, verts, faces);
        }
        _ => {}
    }
}
