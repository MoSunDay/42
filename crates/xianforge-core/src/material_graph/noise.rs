//! Strictly periodic (torus-tileable on `[0, 1)^2`) pure-functional procedural noise primitives
//! for zero-seam Guofeng material synthesis.

use std::f32::consts::TAU;

#[inline]
pub fn hash_u32(x: u32, y: u32, seed: u32) -> u32 {
    let mut h = x
        .wrapping_mul(0x27D4_EB2D)
        .wrapping_add(y.wrapping_mul(0x1656_67B1))
        .wrapping_add(seed.wrapping_mul(0x9E37_79B9));
    h ^= h >> 15;
    h = h.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 13;
    h = h.wrapping_mul(0xC2B2_AE35);
    h ^ (h >> 16)
}

#[inline]
pub fn hash_f32(x: u32, y: u32, seed: u32) -> f32 {
    (hash_u32(x, y, seed) & 0x00FF_FFFF) as f32 / 16_777_215.0
}

#[inline]
fn quintic(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn wrap_cell(i: i32, period: u32) -> u32 {
    let p = period.max(1) as i32;
    i.rem_euclid(p) as u32
}

/// Seamless tileable value noise in `[0, 1]` over `[0, 1)^2` with integer lattice `(px, py)`.
pub fn tileable_value_noise(u: f32, v: f32, period_x: u32, period_y: u32, seed: u32) -> f32 {
    let px = period_x.max(1);
    let py = period_y.max(1);
    let gx = u.rem_euclid(1.0) * px as f32;
    let gy = v.rem_euclid(1.0) * py as f32;
    let x0 = gx.floor() as i32;
    let y0 = gy.floor() as i32;
    let fx = quintic(gx - x0 as f32);
    let fy = quintic(gy - y0 as f32);

    let ix0 = wrap_cell(x0, px);
    let iy0 = wrap_cell(y0, py);
    let ix1 = wrap_cell(x0 + 1, px);
    let iy1 = wrap_cell(y0 + 1, py);

    let a = hash_f32(ix0, iy0, seed);
    let b = hash_f32(ix1, iy0, seed);
    let c = hash_f32(ix0, iy1, seed);
    let d = hash_f32(ix1, iy1, seed);

    let ab = a + (b - a) * fx;
    let cd = c + (d - c) * fx;
    ab + (cd - ab) * fy
}

#[inline]
fn grad_dot(ix: u32, iy: u32, dx: f32, dy: f32, seed: u32) -> f32 {
    let ang = hash_f32(ix, iy, seed) * TAU;
    ang.cos() * dx + ang.sin() * dy
}

/// Seamless tileable 2D gradient Perlin noise mapped cleanly into `[0, 1]`.
pub fn tileable_perlin(u: f32, v: f32, period_x: u32, period_y: u32, seed: u32) -> f32 {
    let px = period_x.max(1);
    let py = period_y.max(1);
    let gx = u.rem_euclid(1.0) * px as f32;
    let gy = v.rem_euclid(1.0) * py as f32;
    let x0 = gx.floor() as i32;
    let y0 = gy.floor() as i32;
    let dx = gx - x0 as f32;
    let dy = gy - y0 as f32;
    let fx = quintic(dx);
    let fy = quintic(dy);

    let ix0 = wrap_cell(x0, px);
    let iy0 = wrap_cell(y0, py);
    let ix1 = wrap_cell(x0 + 1, px);
    let iy1 = wrap_cell(y0 + 1, py);

    let n00 = grad_dot(ix0, iy0, dx, dy, seed);
    let n10 = grad_dot(ix1, iy0, dx - 1.0, dy, seed);
    let n01 = grad_dot(ix0, iy1, dx, dy - 1.0, seed);
    let n11 = grad_dot(ix1, iy1, dx - 1.0, dy - 1.0, seed);

    let nx0 = n00 + (n10 - n00) * fx;
    let nx1 = n01 + (n11 - n01) * fx;
    let val = nx0 + (nx1 - nx0) * fy;
    (val * 0.7071 + 0.5).clamp(0.0, 1.0)
}

/// Worley Voronoi evaluation mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorleyMode {
    /// Distance to nearest feature point `F1`.
    F1,
    /// Border crack / fissure distance `F2 - F1`.
    F2MinusF1,
    /// Flat per-cell deterministic ID in `[0, 1]`.
    CellId,
}

impl WorleyMode {
    pub fn from_str_id(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "f2_minus_f1" | "cracks" | "edge" | "fissure" => Self::F2MinusF1,
            "cell_id" | "cell" | "id" => Self::CellId,
            _ => Self::F1,
        }
    }
}

/// Seamless periodic 2D Worley / Cellular Voronoi noise in `[0, 1]`.
pub fn tileable_worley(
    u: f32,
    v: f32,
    period_x: u32,
    period_y: u32,
    seed: u32,
    jitter: f32,
    mode: WorleyMode,
) -> f32 {
    let px = period_x.max(1);
    let py = period_y.max(1);
    let jit = jitter.clamp(0.0, 1.0);
    let gx = u.rem_euclid(1.0) * px as f32;
    let gy = v.rem_euclid(1.0) * py as f32;
    let cx = gx.floor() as i32;
    let cy = gy.floor() as i32;

    let mut d1 = f32::MAX;
    let mut d2 = f32::MAX;
    let mut best_id = 0.0f32;

    for oy in -1..=1 {
        for ox in -1..=1 {
            let nx = cx + ox;
            let ny = cy + oy;
            let wx = wrap_cell(nx, px);
            let wy = wrap_cell(ny, py);
            let jx = 0.5 + (hash_f32(wx, wy, seed) - 0.5) * jit;
            let jy = 0.5 + (hash_f32(wx, wy, seed.wrapping_add(1013)) - 0.5) * jit;
            let dx = (nx as f32 + jx) - gx;
            let dy = (ny as f32 + jy) - gy;
            let d = (dx * dx + dy * dy).sqrt();
            if d < d1 {
                d2 = d1;
                d1 = d;
                best_id = hash_f32(wx, wy, seed.wrapping_add(4099));
            } else if d < d2 {
                d2 = d;
            }
        }
    }

    match mode {
        WorleyMode::F1 => d1.clamp(0.0, 1.0),
        WorleyMode::F2MinusF1 => (d2 - d1).clamp(0.0, 1.0),
        WorleyMode::CellId => best_id,
    }
}

/// Seamless multi-octave periodic FBM (or Ridged FBM) in `[0, 1]`.
#[allow(clippy::too_many_arguments)]
pub fn tileable_fbm(
    u: f32,
    v: f32,
    period_x: u32,
    period_y: u32,
    octaves: u32,
    persistence: f32,
    seed: u32,
    ridged: bool,
) -> f32 {
    let octs = octaves.clamp(1, 6);
    let pers = persistence.clamp(0.15, 0.85);
    let mut px = period_x.max(1);
    let mut py = period_y.max(1);
    let mut amp = 1.0f32;
    let mut sum = 0.0f32;
    let mut norm = 0.0f32;

    for i in 0..octs {
        let s = seed.wrapping_add(i.wrapping_mul(7919));
        let mut n = tileable_perlin(u, v, px, py, s);
        if ridged {
            n = 1.0 - (n * 2.0 - 1.0).abs();
            n = n * n;
        }
        sum += n * amp;
        norm += amp;
        amp *= pers;
        px = px.saturating_mul(2).min(256);
        py = py.saturating_mul(2).min(256);
    }
    (sum / norm.max(1e-6)).clamp(0.0, 1.0)
}

/// Seamless domain-warped FBM producing organic jade clouds, marble veining, and ink flow.
pub fn tileable_domain_warp(
    u: f32,
    v: f32,
    period_x: u32,
    period_y: u32,
    octaves: u32,
    strength: f32,
    seed: u32,
) -> f32 {
    let st = strength.clamp(0.0, 0.5);
    let wx = tileable_fbm(u, v, period_x, period_y, 2, 0.5, seed.wrapping_add(31), false) - 0.5;
    let wy = tileable_fbm(u, v, period_x, period_y, 2, 0.5, seed.wrapping_add(97), false) - 0.5;
    tileable_fbm(
        u + wx * st,
        v + wy * st,
        period_x,
        period_y,
        octaves,
        0.52,
        seed.wrapping_add(211),
        false,
    )
}

/// Seamless Guofeng sumi-e ink-wash pigment pooling field in `[0, 1]`.
pub fn tileable_ink_wash(
    u: f32,
    v: f32,
    period_x: u32,
    period_y: u32,
    bleed: f32,
    seed: u32,
) -> f32 {
    let base = tileable_domain_warp(u, v, period_x, period_y, 4, 0.16 + bleed * 0.18, seed);
    let grain = tileable_value_noise(u, v, period_x.saturating_mul(8), period_y.saturating_mul(8), seed ^ 0x5A5A);
    // Pigment concentrates slightly at wash perimeter (wet-edge halo)
    let edge_ring = 1.0 - ((base - 0.52).abs() * 4.5).clamp(0.0, 1.0);
    (base * 0.78 + edge_ring * 0.14 * bleed.clamp(0.0, 1.0) + grain * 0.10).clamp(0.0, 1.0)
}
