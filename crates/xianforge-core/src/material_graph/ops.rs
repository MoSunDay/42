//! Pure-functional scalar & RGBA field operators for the declarative `material_graph` DAG evaluator.

use crate::core::palette::hex_to_rgb;

/// Intermediate buffer produced by a node in the `material_graph` DAG.
#[derive(Debug, Clone)]
pub enum FieldBuf {
    Scalar {
        width: u32,
        height: u32,
        data: Vec<f32>,
    },
    Color {
        width: u32,
        height: u32,
        data: Vec<[f32; 4]>,
    },
}

impl FieldBuf {
    pub fn dims(&self) -> (u32, u32) {
        match self {
            Self::Scalar { width, height, .. } | Self::Color { width, height, .. } => {
                (*width, *height)
            }
        }
    }

    pub fn as_scalar(&self) -> Vec<f32> {
        match self {
            Self::Scalar { data, .. } => data.clone(),
            Self::Color { data, .. } => data
                .iter()
                .map(|c| (c[0] * 0.299 + c[1] * 0.587 + c[2] * 0.114).clamp(0.0, 1.0))
                .collect(),
        }
    }

    pub fn as_color(&self) -> Vec<[f32; 4]> {
        match self {
            Self::Color { data, .. } => data.clone(),
            Self::Scalar { data, .. } => data.iter().map(|&v| [v, v, v, 1.0]).collect(),
        }
    }
}

pub fn constant_scalar(width: u32, height: u32, value: f32) -> FieldBuf {
    FieldBuf::Scalar {
        width,
        height,
        data: vec![value.clamp(0.0, 1.0); (width * height) as usize],
    }
}

pub fn constant_color(width: u32, height: u32, hex: &str, alpha: f32) -> FieldBuf {
    let c = hex_to_rgb(hex);
    FieldBuf::Color {
        width,
        height,
        data: vec![[c.x, c.y, c.z, alpha.clamp(0.0, 1.0)]; (width * height) as usize],
    }
}

pub fn op_invert(src: &FieldBuf) -> FieldBuf {
    match src {
        FieldBuf::Scalar { width, height, data } => FieldBuf::Scalar {
            width: *width,
            height: *height,
            data: data.iter().map(|&v| (1.0 - v).clamp(0.0, 1.0)).collect(),
        },
        FieldBuf::Color { width, height, data } => FieldBuf::Color {
            width: *width,
            height: *height,
            data: data
                .iter()
                .map(|c| [(1.0 - c[0]).clamp(0.0, 1.0), (1.0 - c[1]).clamp(0.0, 1.0), (1.0 - c[2]).clamp(0.0, 1.0), c[3]])
                .collect(),
        },
    }
}

pub fn op_levels(
    src: &FieldBuf,
    in_min: f32,
    in_max: f32,
    gamma: f32,
    out_min: f32,
    out_max: f32,
) -> FieldBuf {
    let span = (in_max - in_min).abs().max(1e-5);
    let sign = if in_max >= in_min { 1.0 } else { -1.0 };
    let g = gamma.clamp(0.1, 8.0);
    let remap = |v: f32| -> f32 {
        let t = (((v - in_min) * sign) / span).clamp(0.0, 1.0).powf(g);
        (out_min + (out_max - out_min) * t).clamp(0.0, 1.0)
    };
    match src {
        FieldBuf::Scalar { width, height, data } => FieldBuf::Scalar {
            width: *width,
            height: *height,
            data: data.iter().map(|&v| remap(v)).collect(),
        },
        FieldBuf::Color { width, height, data } => FieldBuf::Color {
            width: *width,
            height: *height,
            data: data
                .iter()
                .map(|c| [remap(c[0]), remap(c[1]), remap(c[2]), c[3]])
                .collect(),
        },
    }
}

#[inline]
fn blend_channel(a: f32, b: f32, mode: &str) -> f32 {
    match mode {
        "multiply" | "mul" => a * b,
        "screen" => 1.0 - (1.0 - a) * (1.0 - b),
        "overlay" => {
            if a < 0.5 {
                2.0 * a * b
            } else {
                1.0 - 2.0 * (1.0 - a) * (1.0 - b)
            }
        }
        "add" => (a + b).clamp(0.0, 1.0),
        "sub" | "subtract" => (a - b).clamp(0.0, 1.0),
        "max" => a.max(b),
        "min" => a.min(b),
        _ => b, // "mix" / "lerp"
    }
}

pub fn op_blend(
    a: &FieldBuf,
    b: &FieldBuf,
    mode: &str,
    factor: f32,
    mask: Option<&FieldBuf>,
) -> FieldBuf {
    let (w, h) = a.dims();
    let mode_lc = mode.trim().to_ascii_lowercase();
    let mask_s = mask.map(FieldBuf::as_scalar);
    let f_base = factor.clamp(0.0, 1.0);

    match (a, b) {
        (FieldBuf::Scalar { data: da, .. }, FieldBuf::Scalar { data: db, .. }) => {
            let data = da
                .iter()
                .zip(db.iter())
                .enumerate()
                .map(|(i, (&va, &vb))| {
                    let f = f_base * mask_s.as_ref().map_or(1.0, |m| m[i]);
                    let blended = blend_channel(va, vb, &mode_lc);
                    (va + (blended - va) * f).clamp(0.0, 1.0)
                })
                .collect();
            FieldBuf::Scalar { width: w, height: h, data }
        }
        _ => {
            let ca = a.as_color();
            let cb = b.as_color();
            let data = ca
                .iter()
                .zip(cb.iter())
                .enumerate()
                .map(|(i, (pa, pb))| {
                    let f = f_base * mask_s.as_ref().map_or(1.0, |m| m[i]);
                    let r = blend_channel(pa[0], pb[0], &mode_lc);
                    let g = blend_channel(pa[1], pb[1], &mode_lc);
                    let bl = blend_channel(pa[2], pb[2], &mode_lc);
                    let al = pa[3] + (pb[3] - pa[3]) * f;
                    [
                        (pa[0] + (r - pa[0]) * f).clamp(0.0, 1.0),
                        (pa[1] + (g - pa[1]) * f).clamp(0.0, 1.0),
                        (pa[2] + (bl - pa[2]) * f).clamp(0.0, 1.0),
                        al.clamp(0.0, 1.0),
                    ]
                })
                .collect();
            FieldBuf::Color { width: w, height: h, data }
        }
    }
}

/// Map a scalar field through an ordered list of `(pos, [r, g, b, a])` pigment stops.
pub fn op_color_ramp(src: &FieldBuf, stops: &[(f32, [f32; 4])]) -> FieldBuf {
    let (w, h) = src.dims();
    let s = src.as_scalar();
    if stops.is_empty() {
        return FieldBuf::Color {
            width: w,
            height: h,
            data: s.iter().map(|&v| [v, v, v, 1.0]).collect(),
        };
    }
    let mut sorted = stops.to_vec();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));

    let data = s
        .iter()
        .map(|&v| {
            let x = v.clamp(0.0, 1.0);
            if x <= sorted[0].0 {
                return sorted[0].1;
            }
            for win in sorted.windows(2) {
                let (p0, c0) = win[0];
                let (p1, c1) = win[1];
                if x <= p1 {
                    let t = ((x - p0) / (p1 - p0).max(1e-6)).clamp(0.0, 1.0);
                    return [
                        c0[0] + (c1[0] - c0[0]) * t,
                        c0[1] + (c1[1] - c0[1]) * t,
                        c0[2] + (c1[2] - c0[2]) * t,
                        c0[3] + (c1[3] - c0[3]) * t,
                    ];
                }
            }
            sorted[sorted.len() - 1].1
        })
        .collect();
    FieldBuf::Color { width: w, height: h, data }
}

#[inline]
fn sample_wrap(data: &[f32], w: i32, h: i32, x: i32, y: i32) -> f32 {
    let wx = x.rem_euclid(w) as usize;
    let wy = y.rem_euclid(h) as usize;
    data[wy * (w as usize) + wx]
}

/// Periodic 3x3 Sobel normal-map generator (100% seamless across wrap borders).
pub fn op_sobel_normal(src: &FieldBuf, strength: f32) -> FieldBuf {
    let (w, h) = src.dims();
    let s = src.as_scalar();
    let iw = w.max(1) as i32;
    let ih = h.max(1) as i32;
    let st = strength.clamp(0.0, 12.0);
    let mut out = Vec::with_capacity((w * h) as usize);

    for y in 0..ih {
        for x in 0..iw {
            let tl = sample_wrap(&s, iw, ih, x - 1, y - 1);
            let t = sample_wrap(&s, iw, ih, x, y - 1);
            let tr = sample_wrap(&s, iw, ih, x + 1, y - 1);
            let l = sample_wrap(&s, iw, ih, x - 1, y);
            let r = sample_wrap(&s, iw, ih, x + 1, y);
            let bl = sample_wrap(&s, iw, ih, x - 1, y + 1);
            let b = sample_wrap(&s, iw, ih, x, y + 1);
            let br = sample_wrap(&s, iw, ih, x + 1, y + 1);

            let dx = (tr + 2.0 * r + br) - (tl + 2.0 * l + bl);
            let dy = (bl + 2.0 * b + br) - (tl + 2.0 * t + tr);
            let nx = -dx * st;
            let ny = -dy * st;
            let nz = 1.0f32;
            let inv = 1.0 / (nx * nx + ny * ny + nz * nz).sqrt().max(1e-6);
            out.push([
                (nx * inv * 0.5 + 0.5).clamp(0.0, 1.0),
                (ny * inv * 0.5 + 0.5).clamp(0.0, 1.0),
                (nz * inv * 0.5 + 0.5).clamp(0.0, 1.0),
                1.0,
            ]);
        }
    }
    FieldBuf::Color { width: w, height: h, data: out }
}

/// Periodic height-cavity ambient occlusion estimator (`1.0` = open ridge, lower in crevices).
pub fn op_cavity_ao(src: &FieldBuf, strength: f32) -> FieldBuf {
    let (w, h) = src.dims();
    let s = src.as_scalar();
    let iw = w.max(1) as i32;
    let ih = h.max(1) as i32;
    let st = strength.clamp(0.0, 2.0);
    let mut out = Vec::with_capacity((w * h) as usize);

    for y in 0..ih {
        for x in 0..iw {
            let center = sample_wrap(&s, iw, ih, x, y);
            let avg = (sample_wrap(&s, iw, ih, x - 1, y)
                + sample_wrap(&s, iw, ih, x + 1, y)
                + sample_wrap(&s, iw, ih, x, y - 1)
                + sample_wrap(&s, iw, ih, x, y + 1)
                + sample_wrap(&s, iw, ih, x - 2, y - 2)
                + sample_wrap(&s, iw, ih, x + 2, y - 2)
                + sample_wrap(&s, iw, ih, x - 2, y + 2)
                + sample_wrap(&s, iw, ih, x + 2, y + 2))
                * 0.125;
            let dip = (avg - center).max(0.0) * 2.2;
            let base_low = (1.0 - center) * 0.28;
            let ao = (1.0 - (dip + base_low) * st).clamp(0.25, 1.0);
            out.push(ao);
        }
    }
    FieldBuf::Scalar { width: w, height: h, data: out }
}

/// Periodic convex ridge / edge-wear mask (`1.0` on sharp protruding corners & ridges).
pub fn op_edge_mask(src: &FieldBuf, threshold: f32, sharpness: f32) -> FieldBuf {
    let (w, h) = src.dims();
    let s = src.as_scalar();
    let iw = w.max(1) as i32;
    let ih = h.max(1) as i32;
    let thr = threshold.clamp(0.0, 0.9);
    let sh = sharpness.clamp(0.5, 16.0);
    let mut out = Vec::with_capacity((w * h) as usize);

    for y in 0..ih {
        for x in 0..iw {
            let c = sample_wrap(&s, iw, ih, x, y);
            let avg = (sample_wrap(&s, iw, ih, x - 1, y)
                + sample_wrap(&s, iw, ih, x + 1, y)
                + sample_wrap(&s, iw, ih, x, y - 1)
                + sample_wrap(&s, iw, ih, x, y + 1))
                * 0.25;
            let convex = ((c - avg) * sh - thr).clamp(0.0, 1.0);
            out.push(convex);
        }
    }
    FieldBuf::Scalar { width: w, height: h, data: out }
}

/// Pack `AO` (R), `Roughness` (G), `Metallic` (B), and `Detail Mask` (A) into one RGBA ORM field.
#[allow(clippy::too_many_arguments)]
pub fn op_pack_orm(
    width: u32,
    height: u32,
    ao: Option<&FieldBuf>,
    roughness: Option<&FieldBuf>,
    metallic: Option<&FieldBuf>,
    mask: Option<&FieldBuf>,
    ao_def: f32,
    rough_def: f32,
    metal_def: f32,
    mask_def: f32,
) -> FieldBuf {
    let n = (width * height) as usize;
    let ao_v = ao.map(FieldBuf::as_scalar);
    let r_v = roughness.map(FieldBuf::as_scalar);
    let m_v = metallic.map(FieldBuf::as_scalar);
    let k_v = mask.map(FieldBuf::as_scalar);
    let mut data = Vec::with_capacity(n);
    for i in 0..n {
        data.push([
            ao_v.as_ref().map_or(ao_def, |v| v[i]).clamp(0.0, 1.0),
            r_v.as_ref().map_or(rough_def, |v| v[i]).clamp(0.0, 1.0),
            m_v.as_ref().map_or(metal_def, |v| v[i]).clamp(0.0, 1.0),
            k_v.as_ref().map_or(mask_def, |v| v[i]).clamp(0.0, 1.0),
        ]);
    }
    FieldBuf::Color { width, height, data }
}

/// Quantize a `FieldBuf` into packed `RGBA8` bytes.
pub fn field_to_rgba8(field: &FieldBuf) -> Vec<u8> {
    let cols = field.as_color();
    let mut out = Vec::with_capacity(cols.len() * 4);
    for c in cols {
        out.push((c[0].clamp(0.0, 1.0) * 255.0).round() as u8);
        out.push((c[1].clamp(0.0, 1.0) * 255.0).round() as u8);
        out.push((c[2].clamp(0.0, 1.0) * 255.0).round() as u8);
        out.push((c[3].clamp(0.0, 1.0) * 255.0).round() as u8);
    }
    out
}
