//! Zero-dependency pure-Rust SVG Path parser & 2× SSAA antialiased vector rasterizer
//! (`M/L/H/V/Q/C/Z` absolute & relative commands, nonzero fill, rounded strokes, gradients).

use crate::image::RgbaImage;

/// One flattened polyline sub-path in target pixel coordinates.
#[derive(Debug, Clone)]
pub struct FlatSubPath {
    pub points: Vec<[f32; 2]>,
    pub closed: bool,
}

/// Tokenize an SVG `d="..."` path string into commands and floating-point numbers.
fn tokenize_svg_d(d: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = d.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() || b == b',' {
            i += 1;
            continue;
        }
        if b.is_ascii_alphabetic() {
            out.push((b as char).to_string());
            i += 1;
            continue;
        }
        let start = i;
        if b == b'+' || b == b'-' {
            i += 1;
        }
        let mut seen_dot = false;
        while i < bytes.len() {
            let c = bytes[i];
            if c.is_ascii_digit() {
                i += 1;
            } else if c == b'.' && !seen_dot {
                seen_dot = true;
                i += 1;
            } else {
                break;
            }
        }
        if i > start {
            out.push(d[start..i].to_string());
        } else {
            i += 1;
        }
    }
    out
}

/// Validate and flatten an SVG path string into target-space polylines.
pub fn parse_and_flatten_svg_path(
    d: &str,
    view_box: [f32; 4],
    dst_rect: [f32; 4],
) -> Result<Vec<FlatSubPath>, String> {
    let toks = tokenize_svg_d(d);
    if toks.is_empty() {
        return Err("SVG path 'd' is empty".into());
    }
    let [vx, vy, vw, vh] = view_box;
    let [dx, dy, dw, dh] = dst_rect;
    let sx = dw / vw.max(1e-4);
    let sy = dh / vh.max(1e-4);
    let map_pt = |x: f32, y: f32| -> [f32; 2] { [dx + (x - vx) * sx, dy + (y - vy) * sy] };

    let mut subpaths: Vec<FlatSubPath> = Vec::new();
    let mut cur_pts: Vec<[f32; 2]> = Vec::new();
    let mut cx = 0.0f32;
    let mut cy = 0.0f32;
    let mut start_x = 0.0f32;
    let mut start_y = 0.0f32;
    let mut idx = 0usize;
    let mut cmd = '\0';

    fn next_f(toks: &[String], idx: &mut usize, cmd: char) -> Result<f32, String> {
        let s = toks.get(*idx).ok_or_else(|| format!("SVG path unexpected EOF after '{cmd}'"))?;
        let v: f32 = s.parse().map_err(|_| format!("SVG path invalid float '{s}'"))?;
        *idx += 1;
        Ok(v)
    }

    while idx < toks.len() {
        let tok = &toks[idx];
        if tok.len() == 1 && tok.as_bytes()[0].is_ascii_alphabetic() {
            cmd = tok.as_bytes()[0] as char;
            idx += 1;
        } else if cmd == '\0' {
            return Err(format!("SVG path missing leading command before '{tok}'"));
        }

        match cmd {
            'M' | 'm' => {
                if !cur_pts.is_empty() {
                    subpaths.push(FlatSubPath { points: std::mem::take(&mut cur_pts), closed: false });
                }
                let x = next_f(&toks, &mut idx, cmd)?;
                let y = next_f(&toks, &mut idx, cmd)?;
                if cmd == 'm' { cx += x; cy += y; } else { cx = x; cy = y; }
                start_x = cx;
                start_y = cy;
                cur_pts.push(map_pt(cx, cy));
                cmd = if cmd == 'm' { 'l' } else { 'L' };
            }
            'L' | 'l' => {
                let x = next_f(&toks, &mut idx, cmd)?;
                let y = next_f(&toks, &mut idx, cmd)?;
                if cmd == 'l' { cx += x; cy += y; } else { cx = x; cy = y; }
                cur_pts.push(map_pt(cx, cy));
            }
            'H' | 'h' => {
                let x = next_f(&toks, &mut idx, cmd)?;
                cx = if cmd == 'h' { cx + x } else { x };
                cur_pts.push(map_pt(cx, cy));
            }
            'V' | 'v' => {
                let y = next_f(&toks, &mut idx, cmd)?;
                cy = if cmd == 'v' { cy + y } else { y };
                cur_pts.push(map_pt(cx, cy));
            }
            'Q' | 'q' => {
                let qx = next_f(&toks, &mut idx, cmd)?;
                let qy = next_f(&toks, &mut idx, cmd)?;
                let ex = next_f(&toks, &mut idx, cmd)?;
                let ey = next_f(&toks, &mut idx, cmd)?;
                let (p0x, p0y) = (cx, cy);
                let (p1x, p1y, p2x, p2y) = if cmd == 'q' {
                    (cx + qx, cy + qy, cx + ex, cy + ey)
                } else {
                    (qx, qy, ex, ey)
                };
                for step in 1..=10 {
                    let t = step as f32 / 10.0;
                    let mt = 1.0 - t;
                    let px = mt * mt * p0x + 2.0 * mt * t * p1x + t * t * p2x;
                    let py = mt * mt * p0y + 2.0 * mt * t * p1y + t * t * p2y;
                    cur_pts.push(map_pt(px, py));
                }
                cx = p2x;
                cy = p2y;
            }
            'C' | 'c' => {
                let c1x = next_f(&toks, &mut idx, cmd)?;
                let c1y = next_f(&toks, &mut idx, cmd)?;
                let c2x = next_f(&toks, &mut idx, cmd)?;
                let c2y = next_f(&toks, &mut idx, cmd)?;
                let ex = next_f(&toks, &mut idx, cmd)?;
                let ey = next_f(&toks, &mut idx, cmd)?;
                let (p0x, p0y) = (cx, cy);
                let (a1x, a1y, a2x, a2y, p3x, p3y) = if cmd == 'c' {
                    (cx + c1x, cy + c1y, cx + c2x, cy + c2y, cx + ex, cy + ey)
                } else {
                    (c1x, c1y, c2x, c2y, ex, ey)
                };
                for step in 1..=12 {
                    let t = step as f32 / 12.0;
                    let mt = 1.0 - t;
                    let px = mt * mt * mt * p0x + 3.0 * mt * mt * t * a1x + 3.0 * mt * t * t * a2x + t * t * t * p3x;
                    let py = mt * mt * mt * p0y + 3.0 * mt * mt * t * a1y + 3.0 * mt * t * t * a2y + t * t * t * p3y;
                    cur_pts.push(map_pt(px, py));
                }
                cx = p3x;
                cy = p3y;
            }
            'Z' | 'z' => {
                if !cur_pts.is_empty() {
                    cur_pts.push(map_pt(start_x, start_y));
                    subpaths.push(FlatSubPath { points: std::mem::take(&mut cur_pts), closed: true });
                }
                cx = start_x;
                cy = start_y;
                cmd = '\0';
            }
            other => return Err(format!("Unsupported SVG path command '{other}'")),
        }
    }
    if !cur_pts.is_empty() {
        subpaths.push(FlatSubPath { points: cur_pts, closed: false });
    }
    Ok(subpaths)
}

#[inline]
fn dist_point_seg(px: f32, py: f32, a: [f32; 2], b: [f32; 2]) -> f32 {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let len2 = abx * abx + aby * aby;
    if len2 < 1e-8 {
        return ((px - a[0]).powi(2) + (py - a[1]).powi(2)).sqrt();
    }
    let t = (((px - a[0]) * abx + (py - a[1]) * aby) / len2).clamp(0.0, 1.0);
    let dx = px - (a[0] + abx * t);
    let dy = py - (a[1] + aby * t);
    (dx * dx + dy * dy).sqrt()
}

/// Even-odd / nonzero winding fill check at exact sample `(x, y)` across all closed subpaths.
fn point_in_subpaths(x: f32, y: f32, subpaths: &[FlatSubPath]) -> bool {
    let mut winding = 0i32;
    for sp in subpaths {
        if sp.points.len() < 3 {
            continue;
        }
        for w in sp.points.windows(2) {
            let (a, b) = (w[0], w[1]);
            if a[1] <= y {
                if b[1] > y && (b[0] - a[0]) * (y - a[1]) - (x - a[0]) * (b[1] - a[1]) > 0.0 {
                    winding += 1;
                }
            } else if b[1] <= y && (b[0] - a[0]) * (y - a[1]) - (x - a[0]) * (b[1] - a[1]) < 0.0 {
                winding -= 1;
            }
        }
    }
    winding != 0
}

/// Styling parameters for compositing one flattened SVG vector path onto an RGBA canvas.
#[derive(Debug, Clone, Copy)]
pub struct SvgPaintStyle {
    pub fill_top: Option<[f32; 4]>,
    pub fill_bot: Option<[f32; 4]>,
    pub stroke: Option<[f32; 4]>,
    pub stroke_width: f32,
    pub glow: Option<[f32; 4]>,
    pub glow_radius: f32,
}

#[inline]
pub fn blend_over_rgba(dst: &mut [u8; 4], src: [f32; 4]) {
    let sa = src[3].clamp(0.0, 1.0);
    if sa <= 1e-4 {
        return;
    }
    let da = dst[3] as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 1e-4 {
        return;
    }
    for ch in 0..3 {
        let d = dst[ch] as f32 / 255.0;
        let v = (src[ch] * sa + d * da * (1.0 - sa)) / out_a;
        dst[ch] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    dst[3] = (out_a.clamp(0.0, 1.0) * 255.0).round() as u8;
}

/// Rasterize an SVG path with 2×2 sub-pixel antialiasing (fill + stroke + optional glow).
pub fn rasterize_svg_path_into(
    img: &mut RgbaImage,
    subpaths: &[FlatSubPath],
    style: SvgPaintStyle,
) {
    let (w, h) = (img.width as usize, img.height as usize);
    if w == 0 || h == 0 || subpaths.is_empty() {
        return;
    }
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for sp in subpaths {
        for &[x, y] in &sp.points {
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
    }
    let pad = (style.stroke_width * 0.6 + style.glow_radius + 2.0).ceil();
    let x0 = (min_x - pad).floor().max(0.0) as usize;
    let x1 = (max_x + pad).ceil().min((w - 1) as f32) as usize;
    let y0 = (min_y - pad).floor().max(0.0) as usize;
    let y1 = (max_y + pad).ceil().min((h - 1) as f32) as usize;
    let y_span = (max_y - min_y).max(1.0);
    let half_sw = (style.stroke_width * 0.5).max(0.45);
    let offsets = [(0.25f32, 0.25f32), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)];

    for py in y0..=y1 {
        let cy = py as f32 + 0.5;
        let grad_t = ((cy - min_y) / y_span).clamp(0.0, 1.0);
        for px in x0..=x1 {
            let cx = px as f32 + 0.5;
            let idx = (py * w + px) * 4;
            let mut pixel = [img.data[idx], img.data[idx + 1], img.data[idx + 2], img.data[idx + 3]];

            // 1. Optional soft outer glow around path segments
            if let Some(glow) = style.glow {
                if style.glow_radius > 0.5 {
                    let d = min_dist_subpaths(cx, cy, subpaths);
                    if d < style.glow_radius + half_sw {
                        let k = (1.0 - (d / (style.glow_radius + half_sw)).clamp(0.0, 1.0)).powi(2);
                        blend_over_rgba(&mut pixel, [glow[0], glow[1], glow[2], glow[3] * k]);
                    }
                }
            }

            // 2. 2×2 sub-pixel antialiased vector fill with vertical gradient
            if let Some(ft) = style.fill_top {
                let fb = style.fill_bot.unwrap_or(ft);
                let mut hits = 0u32;
                for &(ox, oy) in &offsets {
                    if point_in_subpaths(px as f32 + ox, py as f32 + oy, subpaths) {
                        hits += 1;
                    }
                }
                if hits > 0 {
                    let cov = hits as f32 * 0.25;
                    let col = [
                        ft[0] + (fb[0] - ft[0]) * grad_t,
                        ft[1] + (fb[1] - ft[1]) * grad_t,
                        ft[2] + (fb[2] - ft[2]) * grad_t,
                        (ft[3] + (fb[3] - ft[3]) * grad_t) * cov,
                    ];
                    blend_over_rgba(&mut pixel, col);
                }
            }

            // 3. Smooth antialiased vector stroke
            if let Some(st) = style.stroke {
                if style.stroke_width > 0.05 {
                    let d = min_dist_subpaths(cx, cy, subpaths);
                    let edge = (half_sw + 0.65 - d).clamp(0.0, 1.3) / 1.3;
                    if edge > 0.0 {
                        let smooth = edge * edge * (3.0 - 2.0 * edge);
                        blend_over_rgba(&mut pixel, [st[0], st[1], st[2], st[3] * smooth]);
                    }
                }
            }

            img.data[idx..idx + 4].copy_from_slice(&pixel);
        }
    }
}

fn min_dist_subpaths(px: f32, py: f32, subpaths: &[FlatSubPath]) -> f32 {
    let mut best = f32::INFINITY;
    for sp in subpaths {
        for w in sp.points.windows(2) {
            best = best.min(dist_point_seg(px, py, w[0], w[1]));
        }
    }
    best
}

/// High-quality premultiplied 2×2 box downsample for crisp 2× SSAA output.
pub fn downsample_2x_rgba(hi: &RgbaImage) -> RgbaImage {
    let dw = (hi.width / 2).max(1);
    let dh = (hi.height / 2).max(1);
    let mut out = RgbaImage::new(dw, dh);
    let hw = hi.width as usize;
    for y in 0..dh as usize {
        for x in 0..dw as usize {
            let mut sum_r = 0.0f32;
            let mut sum_g = 0.0f32;
            let mut sum_b = 0.0f32;
            let mut sum_a = 0.0f32;
            for oy in 0..2 {
                for ox in 0..2 {
                    let i = ((y * 2 + oy) * hw + (x * 2 + ox)) * 4;
                    let a = hi.data[i + 3] as f32 / 255.0;
                    sum_r += (hi.data[i] as f32 / 255.0) * a;
                    sum_g += (hi.data[i + 1] as f32 / 255.0) * a;
                    sum_b += (hi.data[i + 2] as f32 / 255.0) * a;
                    sum_a += a;
                }
            }
            let avg_a = sum_a * 0.25;
            let o = (y * dw as usize + x) * 4;
            if avg_a > 1e-4 {
                out.data[o] = ((sum_r * 0.25 / avg_a).clamp(0.0, 1.0) * 255.0).round() as u8;
                out.data[o + 1] = ((sum_g * 0.25 / avg_a).clamp(0.0, 1.0) * 255.0).round() as u8;
                out.data[o + 2] = ((sum_b * 0.25 / avg_a).clamp(0.0, 1.0) * 255.0).round() as u8;
                out.data[o + 3] = (avg_a.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    }
    out
}
