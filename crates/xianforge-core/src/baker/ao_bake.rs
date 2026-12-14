//! Spatial-hash accelerated hemisphere ambient occlusion & ground-contact dirt baker.
//! 100% pure Rust, deterministic, ray-free form-factor estimation running < 40ms on 10k-tri models.

use std::collections::HashMap;

use crate::core::ir::MeshPart;
use crate::core::math3d::Vec3;

#[derive(Debug, Clone, Copy)]
struct TriDisc {
    center: Vec3,
    normal: Vec3,
    area: f32,
}

/// Spatial hash grid of triangle emitter discs for O(1) local neighborhood AO queries.
pub(crate) struct AoSpatialGrid {
    cell_size: f32,
    inv_cell: f32,
    cells: HashMap<(i32, i32, i32), Vec<TriDisc>>,
}

impl AoSpatialGrid {
    pub(crate) fn build(parts: &[MeshPart], radius: f32) -> Self {
        let cell_size = radius.clamp(0.05, 2.0);
        let inv_cell = 1.0 / cell_size;
        let mut cells: HashMap<(i32, i32, i32), Vec<TriDisc>> = HashMap::new();

        for part in parts {
            if part.material.unlit || part.material.opacity < 0.85 {
                continue;
            }
            for &[ia, ib, ic] in &part.faces {
                let (a, b, c) = (ia as usize, ib as usize, ic as usize);
                if a >= part.vertices.len() || b >= part.vertices.len() || c >= part.vertices.len() {
                    continue;
                }
                let v0 = part.vertices[a];
                let v1 = part.vertices[b];
                let v2 = part.vertices[c];
                let cross = (v1 - v0).cross(v2 - v0);
                let area = cross.len() * 0.5;
                if area < 1e-7 {
                    continue;
                }
                let center = (v0 + v1 + v2) * (1.0 / 3.0);
                let normal = cross.normalized();
                let key = cell_key(center, inv_cell);
                let bucket = cells.entry(key).or_default();
                // Cap per-cell emitter count to keep dense meshes strictly bounded in O(V) time
                if bucket.len() < 24 {
                    bucket.push(TriDisc { center, normal, area });
                }
            }
        }
        Self { cell_size, inv_cell, cells }
    }

    /// Estimate smooth hemisphere occlusion factor in `[min_ao, 1.0]` for vertex `(pos, normal)`.
    pub(crate) fn query_ao(&self, pos: Vec3, normal: Vec3, strength: f32, min_ao: f32) -> f32 {
        let r = self.cell_size;
        let r2 = r * r;
        let (cx, cy, cz) = cell_key(pos, self.inv_cell);
        let n = if normal.len() > 1e-6 { normal.normalized() } else { Vec3::UP };
        let mut occ = 0.0f32;
        let mut checked = 0usize;

        for dz in -1..=1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let Some(bucket) = self.cells.get(&(cx + dx, cy + dy, cz + dz)) else {
                        continue;
                    };
                    for disc in bucket {
                        let d = disc.center - pos;
                        let dist2 = d.dot(d);
                        if dist2 < 1e-6 || dist2 > r2 {
                            continue;
                        }
                        let inv_d = 1.0 / dist2.sqrt();
                        let dir = d * inv_d;
                        let cos_recv = dir.dot(n);
                        if cos_recv <= 0.04 {
                            continue;
                        }
                        // Disc form factor weighted by distance falloff and receiver cosine
                        let cos_emit = (-dir.dot(disc.normal)).clamp(0.15, 1.0);
                        let falloff = (1.0 - (dist2 / r2)).max(0.0);
                        let ff = (disc.area * cos_recv * cos_emit) / (std::f32::consts::PI * dist2 + disc.area);
                        occ += ff * falloff * 2.4;
                        checked += 1;
                        if checked >= 96 {
                            return (1.0 - (occ * strength).clamp(0.0, 1.0 - min_ao)).clamp(min_ao, 1.0);
                        }
                    }
                }
            }
        }
        (1.0 - (occ * strength).clamp(0.0, 1.0 - min_ao)).clamp(min_ao, 1.0)
    }
}

#[inline]
fn cell_key(p: Vec3, inv_cell: f32) -> (i32, i32, i32) {
    (
        (p.x * inv_cell).floor() as i32,
        (p.y * inv_cell).floor() as i32,
        (p.z * inv_cell).floor() as i32,
    )
}

/// Compute per-vertex AO (`[min_ao, 1.0]`) and ground-proximity dirt mask (`[0.0, 1.0]`).
pub(crate) fn compute_part_ao_and_ground(
    part: &MeshPart,
    grid: &AoSpatialGrid,
    model_min_y: f32,
    ao_strength: f32,
    min_ao: f32,
    ground_band: f32,
) -> (Vec<f32>, Vec<f32>) {
    let n = part.vertices.len();
    let mut ao = Vec::with_capacity(n);
    let mut dirt = Vec::with_capacity(n);
    let gband = ground_band.max(1e-4);

    for i in 0..n {
        let v = part.vertices[i];
        let nrm = part.normals.get(i).copied().unwrap_or(Vec3::UP);
        let hemi_ao = grid.query_ao(v, nrm, ao_strength, min_ao);
        // Subtle extra contact darkening when close to ground plane and facing down/sideways
        let h_above = (v.y - model_min_y).max(0.0);
        let g_prox = (1.0 - (h_above / gband).clamp(0.0, 1.0)).powi(2);
        let ground_ao = 1.0 - g_prox * 0.22 * (1.0 - nrm.y.clamp(0.0, 1.0) * 0.6);
        ao.push((hemi_ao * ground_ao).clamp(min_ao, 1.0));
        dirt.push(g_prox);
    }
    (ao, dirt)
}
