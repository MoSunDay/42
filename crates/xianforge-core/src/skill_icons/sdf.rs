//! Analytic 2D SDF vector primitives & color blending helpers for Guofeng icons.

use std::f32::consts::PI;

use crate::core::math3d::Vec3;

#[inline]
pub(super) fn rgb(r: u8, g: u8, b: u8) -> Vec3 {
    Vec3::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
}

#[inline]
pub(super) fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

#[inline]
pub(super) fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let diff = edge1 - edge0;
    if diff.abs() < 1e-6 {
        return if x < edge0 { 0.0 } else { 1.0 };
    }
    let t = ((x - edge0) / diff).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
pub(super) fn rot2(x: f32, y: f32, ang: f32) -> (f32, f32) {
    let (s, c) = ang.sin_cos();
    (x * c - y * s, x * s + y * c)
}

#[inline]
pub(super) fn sd_circle(x: f32, y: f32, r: f32) -> f32 {
    (x * x + y * y).sqrt() - r
}

#[inline]
pub(super) fn sd_ring(x: f32, y: f32, r: f32, half_w: f32) -> f32 {
    ((x * x + y * y).sqrt() - r).abs() - half_w
}

#[inline]
pub(super) fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = (bax * bax + bay * bay).max(1e-6);
    let h = ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0);
    let dx = pax - bax * h;
    let dy = pay - bay * h;
    (dx * dx + dy * dy).sqrt()
}

#[inline]
pub(super) fn sd_capsule(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32, r: f32) -> f32 {
    sd_segment(px, py, ax, ay, bx, by) - r
}

#[inline]
pub(super) fn sd_box(x: f32, y: f32, hx: f32, hy: f32, round: f32) -> f32 {
    let qx = x.abs() - (hx - round);
    let qy = y.abs() - (hy - round);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - round
}

#[inline]
pub(super) fn sd_diamond(x: f32, y: f32, rx: f32, ry: f32) -> f32 {
    let ax = x.abs() / rx.max(1e-4);
    let ay = y.abs() / ry.max(1e-4);
    (ax + ay - 1.0) * (rx.min(ry) * std::f32::consts::FRAC_1_SQRT_2)
}

#[inline]
pub(super) fn sd_hexagon(x: f32, y: f32, r: f32) -> f32 {
    let mut px = x.abs();
    let mut py = y.abs();
    let kx = -0.866_025_4;
    let ky = 0.5;
    let kz = 0.577_350_26;
    let d = 2.0 * (kx * px + ky * py).min(0.0);
    px -= d * kx;
    py -= d * ky;
    px -= px.clamp(-kz * r, kz * r);
    py -= r;
    let len = (px * px + py * py).sqrt();
    if py < 0.0 { -len } else { len }
}

#[inline]
pub(super) fn sd_octagon(x: f32, y: f32, r: f32) -> f32 {
    let ax = x.abs();
    let ay = y.abs();
    let d1 = ax.max(ay) - r;
    let d2 = (ax + ay) * 0.70710677 - r * 1.0823922 * 0.9238795;
    d1.max(d2)
}

/// Tapered crescent / sword slash arc centered at `(0,0)` with angular span `half_span` around `center_ang`.
#[inline]
pub(super) fn sd_crescent_arc(x: f32, y: f32, r: f32, center_ang: f32, half_span: f32, max_thick: f32) -> f32 {
    let (rx, ry) = rot2(x, y, -center_ang);
    let ang = ry.atan2(rx);
    let clamped_ang = ang.clamp(-half_span, half_span);
    let cx = clamped_ang.cos() * r;
    let cy = clamped_ang.sin() * r;
    let dist = ((rx - cx).powi(2) + (ry - cy).powi(2)).sqrt();
    let u = (ang.abs() / half_span.max(1e-4)).clamp(0.0, 1.0);
    let thick = max_thick * (1.0 - u * u).max(0.08);
    dist - thick
}

/// Graceful tapered lotus petal / leaf pointing upward (`-y`) from `(0, 0)` to `(0, -len)`,
/// constructed as an exact continuous Vesica Piscis lens SDF (zero exterior glow discontinuities!).
#[inline]
pub(super) fn sd_petal(x: f32, y: f32, len: f32, width: f32) -> f32 {
    let half_l = (len * 0.5).max(1e-4);
    let w = width.clamp(1e-4, half_l * 0.95);
    // Circle of radius R whose chord of length `len` has sagitta `w`:
    // R = (half_l^2 + w^2) / (2 * w), center offset d = R - w
    let r = (half_l * half_l + w * w) / (2.0 * w);
    let d = r - w;
    let cy = y + half_l;
    let c1 = ((x - d).powi(2) + cy * cy).sqrt() - r;
    let c2 = ((x + d).powi(2) + cy * cy).sqrt() - r;
    c1.max(c2)
}

/// Classic Xianxia water droplet / flame teardrop pointing upward (`-y`).
#[inline]
pub(super) fn sd_teardrop(x: f32, y: f32, r: f32, tip_y: f32) -> f32 {
    let body = sd_circle(x, y - r * 0.35, r);
    // Tapered upper tip
    let t = ((r * 0.35 - y) / (r * 0.35 - tip_y).max(1e-4)).clamp(0.0, 1.0);
    let half_w = r * (1.0 - t).powf(0.88);
    let dx = x.abs() - half_w;
    let cone = if y < r * 0.35 && y > tip_y {
        dx.max(tip_y - y)
    } else {
        let cy = y.clamp(tip_y, r * 0.35);
        let cx = x.abs().min(half_w);
        ((x.abs() - cx).powi(2) + (y - cy).powi(2)).sqrt()
    };
    body.min(cone)
}

/// Sharp 4-point or N-point radiant star SDF.
#[inline]
pub(super) fn sd_star(x: f32, y: f32, points: f32, r_out: f32, r_in: f32) -> f32 {
    let r = (x * x + y * y).sqrt();
    let a = y.atan2(x);
    let wave = ((a * points).cos() * 0.5 + 0.5).powf(2.2);
    let target_r = r_in + (r_out - r_in) * wave;
    r - target_r
}

/// Upright classical Guofeng sword centered at origin, blade pointing toward `-y` (up), hilt toward `+y`.
#[inline]
pub(super) fn sd_sword(x: f32, y: f32, scale: f32) -> (f32, f32) {
    let sx = x / scale;
    let sy = y / scale;
    // Blade: y in [-0.72, 0.24], tapering to sharp point at -0.72
    let blade_t = ((0.24 - sy) / 0.96).clamp(0.0, 1.0);
    let half_w = if blade_t > 0.78 {
        0.105 * (1.0 - (blade_t - 0.78) / 0.22).max(0.0)
    } else {
        0.105 * (1.0 - 0.18 * blade_t)
    };
    let blade = if (-0.72..=0.24).contains(&sy) {
        let dx = sx.abs() - half_w;
        if dx <= 0.0 {
            dx.max(sy - 0.24).max(-0.72 - sy)
        } else {
            dx
        }
    } else {
        let cy = sy.clamp(-0.72, 0.24);
        let cx = sx.abs().min(half_w);
        ((sx.abs() - cx).powi(2) + (sy - cy).powi(2)).sqrt()
    };
    // Crossguard & hilt + pommel
    let guard = sd_box(sx, sy - 0.27, 0.27, 0.048, 0.02);
    let grip = sd_box(sx, sy - 0.44, 0.042, 0.16, 0.02);
    let pommel = sd_circle(sx, sy - 0.62, 0.075);
    let hilt = guard.min(grip).min(pommel);
    (blade * scale, hilt * scale)
}

/// Multi-segment jagged lightning bolt SDF.
#[inline]
pub(super) fn sd_polyline(x: f32, y: f32, pts: &[(f32, f32)], r: f32) -> f32 {
    let mut best = 1e6f32;
    for w in pts.windows(2) {
        let d = sd_capsule(x, y, w[0].0, w[0].1, w[1].0, w[1].1, r);
        best = best.min(d);
    }
    best
}

/// Classical Guofeng heater/kite shield SDF centered near `(0, 0)`.
#[inline]
pub(super) fn sd_shield(x: f32, y: f32, w: f32, h: f32) -> f32 {
    let ny = (y + h * 0.85) / (h * 1.75).max(1e-4); // 0 at top, 1 at bottom point
    let half_w = if ny < 0.0 || ny > 1.0 {
        0.0
    } else if ny < 0.48 {
        w * (0.94 + 0.06 * (ny * PI).sin())
    } else {
        let t = (ny - 0.48) / 0.52;
        w * (1.0 - t * t).max(0.0)
    };
    let top_y = -h * 0.85 + 0.08 * h * (x.abs() / w.max(1e-4)).min(1.0);
    let bot_y = h * 0.90;
    if y >= top_y && y <= bot_y && x.abs() <= half_w {
        -(half_w - x.abs()).min(y - top_y).min(bot_y - y)
    } else {
        let cy = y.clamp(top_y, bot_y);
        let cny = ((cy + h * 0.85) / (h * 1.75)).clamp(0.0, 1.0);
        let cw = if cny < 0.48 {
            w
        } else {
            let t = (cny - 0.48) / 0.52;
            w * (1.0 - t * t).max(0.0)
        };
        let cx = x.abs().min(cw);
        ((x.abs() - cx).powi(2) + (y - cy).powi(2)).sqrt()
    }
}

/// Heart / vitality crest SDF centered at `(0, 0)`.
#[inline]
pub(super) fn sd_heart(x: f32, y: f32, s: f32) -> f32 {
    let px = x.abs() / s;
    let py = -y / s + 0.28; // point downward
    if py + px > 1.0 {
        let dx = px - 0.25;
        let dy = py - 0.75;
        ((dx * dx + dy * dy).sqrt() - 0.35355) * s
    } else {
        let d1 = (px * px + (py - 1.0).powi(2)).sqrt();
        let m = 0.5 * (px + py).max(0.0);
        let d2 = ((px - m).powi(2) + (py - m).powi(2)).sqrt();
        let d = d1.min(d2);
        let sign = if px - py < 0.0 { -1.0 } else { 1.0 };
        d * sign * s
    }
}

/* ==================== Color Layer Blending Helpers ==================== */

#[inline]
pub(super) fn over(base: Vec3, col: Vec3, alpha: f32) -> Vec3 {
    let a = clamp01(alpha);
    base * (1.0 - a) + col * a
}

#[inline]
pub(super) fn add_glow(base: Vec3, col: Vec3, intensity: f32) -> Vec3 {
    base + col * intensity.max(0.0)
}

#[inline]
pub(super) fn paint_sdf(
    base: Vec3,
    d: f32,
    aa: f32,
    fill: Vec3,
    glow: Vec3,
    glow_rad: f32,
    glow_pow: f32,
) -> Vec3 {
    let cov = smoothstep(aa, -aa, d);
    let g = (-((d.max(0.0)) / glow_rad.max(1e-4)).powf(1.45)).exp() * glow_pow;
    let mut out = add_glow(base, glow, g);
    // Subtle inner highlight core when deeply inside shape
    let core = smoothstep(0.0, -aa * 3.5, d) * 0.22;
    let lit = fill + Vec3::ONE * core;
    out = over(out, lit, cov);
    out
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_sdf_stroke(
    base: Vec3,
    d: f32,
    aa: f32,
    fill: Vec3,
    stroke: Vec3,
    stroke_w: f32,
    glow: Vec3,
    glow_rad: f32,
    glow_pow: f32,
) -> Vec3 {
    let g = (-((d.max(0.0)) / glow_rad.max(1e-4)).powf(1.4)).exp() * glow_pow;
    let mut out = add_glow(base, glow, g);
    let outer = smoothstep(aa, -aa, d - stroke_w);
    let inner = smoothstep(aa, -aa, d);
    out = over(out, stroke, outer);
    out = over(out, fill, inner);
    out
}
