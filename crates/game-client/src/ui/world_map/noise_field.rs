//! Pure-functional 2D Procedural Noise, Domain Warping, Ridged Mountains, Starfields & Spline SDF Math.
//!
//! Deterministic across Native and `wasm32-unknown-unknown` with zero heap allocations per pixel.

/// Fast deterministic 2D integer hash returning `[0.0, 1.0)`.
#[inline]
pub fn hash2d(ix: i32, iy: i32, seed: u32) -> f32 {
    let mut h = (ix as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((iy as u32).wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(1_442_695_041));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0x00FF_FFFF) as f32 * (1.0 / 16_777_216.0)
}

#[inline]
pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
pub fn mix_rgb(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let k = t.clamp(0.0, 1.0);
    [lerp(a[0], b[0], k), lerp(a[1], b[1], k), lerp(a[2], b[2], k)]
}

#[inline]
pub fn value_noise(x: f32, y: f32, seed: u32) -> f32 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash2d(ix, iy, seed);
    let b = hash2d(ix + 1, iy, seed);
    let c = hash2d(ix, iy + 1, seed);
    let d = hash2d(ix + 1, iy + 1, seed);
    lerp(lerp(a, b, ux), lerp(c, d, ux), uy)
}

/// Multi-octave Fractional Brownian Motion returning `[0.0, 1.0]`.
pub fn fbm(x: f32, y: f32, octaves: u8, seed: u32) -> f32 {
    let mut sum = 0.0f32;
    let mut amp = 0.5f32;
    let mut freq = 1.0f32;
    let mut norm = 0.0f32;
    for i in 0..octaves {
        let rx = x * freq * 0.80 - y * freq * 0.60;
        let ry = x * freq * 0.60 + y * freq * 0.80;
        sum += amp * value_noise(rx, ry, seed.wrapping_add(i as u32 * 97));
        norm += amp;
        amp *= 0.52;
        freq *= 2.04;
    }
    if norm > 0.0 { sum / norm } else { 0.0 }
}

/// Ridged multifractal noise for natural Chinese shanshui mountain spines (`[0.0, 1.0]`).
pub fn ridged_fbm(x: f32, y: f32, octaves: u8, seed: u32) -> f32 {
    let mut sum = 0.0f32;
    let mut amp = 0.52f32;
    let mut freq = 1.0f32;
    let mut norm = 0.0f32;
    for i in 0..octaves {
        let rx = x * freq * 0.82 + y * freq * 0.57;
        let ry = -x * freq * 0.57 + y * freq * 0.82;
        let n = value_noise(rx, ry, seed.wrapping_add(i as u32 * 131));
        let ridge = 1.0 - (n * 2.0 - 1.0).abs();
        sum += amp * ridge * ridge;
        norm += amp;
        amp *= 0.50;
        freq *= 2.08;
    }
    if norm > 0.0 { sum / norm } else { 0.0 }
}

/// Organic domain-warped FBM for drifting cloud banks, coastlines, and mist pools.
pub fn warped_fbm(x: f32, y: f32, warp_amp: f32, seed: u32) -> f32 {
    let wx = fbm(x, y, 3, seed.wrapping_add(17)) - 0.5;
    let wy = fbm(x + 4.3, y + 2.7, 3, seed.wrapping_add(53)) - 0.5;
    fbm(x + wx * warp_amp, y + wy * warp_amp, 4, seed.wrapping_add(101))
}

/// Elliptical Gaussian kernel for regional biome sculpting.
#[inline]
pub fn gauss_blob(x: f32, y: f32, cx: f32, cy: f32, sx: f32, sy: f32) -> f32 {
    let dx = (x - cx) / sx;
    let dy = (y - cy) / sy;
    (-(dx * dx + dy * dy)).exp()
}

/// Smooth anti-aliased circular pinpoint starfield (zero boxy pixels).
pub fn smooth_starfield(nx: f32, ny: f32, cells_x: f32, cells_y: f32, density: f32, seed: u32) -> f32 {
    let gx = nx * cells_x;
    let gy = ny * cells_y;
    let ix = gx.floor() as i32;
    let iy = gy.floor() as i32;
    let fx = gx - ix as f32;
    let fy = gy - iy as f32;
    let pick = hash2d(ix, iy, seed);
    if pick < (1.0 - density) {
        return 0.0;
    }
    let sx = 0.34 + hash2d(ix, iy, seed + 13) * 0.32;
    let sy = 0.34 + hash2d(ix, iy, seed + 29) * 0.32;
    let dx = fx - sx;
    let dy = fy - sy;
    let r2 = dx * dx + dy * dy;
    if r2 > 0.095 {
        return 0.0;
    }
    let edge_fade = 1.0 - smoothstep(0.04, 0.095, r2);
    let bright = ((pick - (1.0 - density)) / density).clamp(0.0, 1.0);
    let core = (-r2 * 220.0).exp();
    let halo = (-r2 * 64.0).exp() * 0.36;
    ((core + halo) * edge_fade * (0.42 + 0.58 * bright)).clamp(0.0, 1.0)
}

/// Shortest Euclidean distance from point `(px, py)` to segment `(ax, ay)-(bx, by)`.
#[inline]
pub fn dist_to_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let vx = bx - ax;
    let vy = by - ay;
    let wx = px - ax;
    let wy = py - ay;
    let len_sq = (vx * vx + vy * vy).max(1e-8);
    let t = ((wx * vx + wy * vy) / len_sq).clamp(0.0, 1.0);
    let cx = ax + vx * t;
    let cy = ay + vy * t;
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

/// Shortest distance from domain-warped point `(px, py)` to a river/chasm polyline.
pub fn dist_to_polyline(px: f32, py: f32, pts: &[(f32, f32)]) -> f32 {
    let mut best = f32::MAX;
    for pair in pts.windows(2) {
        let d = dist_to_segment(px, py, pair[0].0, pair[0].1, pair[1].0, pair[1].1);
        if d < best {
            best = d;
        }
    }
    best
}

/// Subtle silk/Xuan-paper micro-weave modulation (clean organic grain, zero blocky dots).
#[inline]
pub fn silk_paper_grain(px: usize, py: usize, seed: u32) -> f32 {
    let fx = px as f32;
    let fy = py as f32;
    let weave_h = (fy * 1.45 + value_noise(fx * 0.04, fy * 0.12, seed) * 1.1).sin() * 0.011;
    let weave_v = (fx * 1.31 + value_noise(fx * 0.12, fy * 0.04, seed + 7) * 1.0).sin() * 0.008;
    let fine = (hash2d(px as i32, py as i32, seed + 19) - 0.5) * 0.022;
    1.0 + weave_h + weave_v + fine
}

/// Soft antique scroll edge vignette darkening corners gently without clipping highlights.
#[inline]
pub fn scroll_vignette(nx: f32, ny: f32) -> f32 {
    let dx = (nx - 0.5) * 2.0;
    let dy = (ny - 0.5) * 2.0;
    let r2 = dx * dx * 0.68 + dy * dy * 0.78;
    1.0 - smoothstep(0.62, 1.58, r2) * 0.26
}

/// Convert linear `[0..1]` RGB triple into clamped `u8` RGBA slice entry.
#[inline]
pub fn write_rgba(buf: &mut [u8], idx: usize, rgb: [f32; 3]) {
    let o = idx * 4;
    buf[o] = (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8;
    buf[o + 1] = (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8;
    buf[o + 2] = (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8;
    buf[o + 3] = 255;
}
