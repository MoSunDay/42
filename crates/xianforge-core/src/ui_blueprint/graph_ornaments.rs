//! Pure-functional Guofeng UI ornament & effect layer rasterizers for `ui_skin_graph`
//! (window-lattice corner scrollwork, scroll wooden rollers, double-gilt/huiwen edges, bevel/shadow/sheen).

use crate::image::RgbaImage;

use super::graph::UiBlendMode;
use super::graph_render::{blend_pixel, eval_shape_sdf, hex_f};
use super::svg_raster::{
    blend_over_rgba, parse_and_flatten_svg_path, rasterize_svg_path_into, SvgPaintStyle,
};

pub fn draw_corner_ornament_layer(
    img: &mut RgbaImage,
    style: &str,
    color: &str,
    accent: &str,
    size: f32,
    inset: f32,
    opacity: f32,
) {
    let (w, h) = (img.width as f32, img.height as f32);
    let col = hex_f(color, opacity);
    let acc = hex_f(accent, opacity);

    if style == "scroll_rods" {
        let rod_h = (size * 0.55).clamp(4.0, h * 0.18);
        for py in 0..img.height as usize {
            let fy = py as f32 + 0.5;
            let in_top = fy <= rod_h;
            let in_bot = fy >= h - rod_h;
            if !in_top && !in_bot {
                continue;
            }
            let local_t = if in_top { fy / rod_h } else { (h - fy) / rod_h };
            let cyl = (0.58 + 0.42 * (local_t * std::f32::consts::PI).sin()).clamp(0.0, 1.0);
            for px in 0..img.width as usize {
                let fx = px as f32 + 0.5;
                let is_cap = fx < rod_h * 1.4 || fx > w - rod_h * 1.4;
                let base = if is_cap { acc } else { col };
                let src = [base[0] * cyl, base[1] * cyl, base[2] * cyl, opacity];
                let idx = (py * img.width as usize + px) * 4;
                let mut dst = [img.data[idx], img.data[idx + 1], img.data[idx + 2], img.data[idx + 3]];
                blend_over_rgba(&mut dst, src);
                img.data[idx..idx + 4].copy_from_slice(&dst);
            }
        }
        return;
    }

    let stroke_w = (size * 0.11).clamp(1.2, 3.0);
    let lattice_d = match style {
        "cloud_scroll" => "M 2 18 Q 2 2 18 2 M 6 14 Q 6 6 14 6 M 10 10 L 14 10",
        "jade_rivet" => "M 6 10 L 10 6 L 14 10 L 10 14 Z",
        _ => "M 2 20 L 2 2 L 20 2 M 7 15 L 7 7 L 15 7 M 11 11 L 15 11",
    };
    let corners = [
        (inset, inset, 1.0f32, 1.0f32),
        (w - inset, inset, -1.0, 1.0),
        (inset, h - inset, 1.0, -1.0),
        (w - inset, h - inset, -1.0, -1.0),
    ];
    for (ox, oy, sx, sy) in corners {
        let rect = [
            if sx > 0.0 { ox } else { ox - size },
            if sy > 0.0 { oy } else { oy - size },
            size,
            size,
        ];
        if let Ok(mut sps) = parse_and_flatten_svg_path(lattice_d, [0.0, 0.0, 22.0, 22.0], rect) {
            for sp in &mut sps {
                for pt in &mut sp.points {
                    if sx < 0.0 { pt[0] = rect[0] + rect[2] - (pt[0] - rect[0]); }
                    if sy < 0.0 { pt[1] = rect[1] + rect[3] - (pt[1] - rect[1]); }
                }
            }
            let st = if style == "jade_rivet" {
                SvgPaintStyle { fill_top: Some(acc), fill_bot: Some(acc), stroke: Some(col), stroke_width: stroke_w, glow: None, glow_radius: 0.0 }
            } else {
                SvgPaintStyle { fill_top: None, fill_bot: None, stroke: Some(col), stroke_width: stroke_w, glow: Some([acc[0], acc[1], acc[2], 0.25]), glow_radius: 2.0 }
            };
            rasterize_svg_path_into(img, &sps, st);
        }
    }
}

pub fn draw_edge_repeat_layer(
    img: &mut RgbaImage,
    style: &str,
    color: &str,
    accent: &str,
    inset: f32,
    thickness: f32,
    opacity: f32,
) {
    let (w, h) = (img.width as f32, img.height as f32);
    let col = hex_f(color, opacity);
    let acc = hex_f(accent, opacity * 0.72);
    let inner_gap = if style == "double_gilt" { thickness * 2.2 } else { thickness * 1.6 };
    for py in 0..img.height as usize {
        let fy = py as f32 + 0.5;
        for px in 0..img.width as usize {
            let fx = px as f32 + 0.5;
            let d1 = eval_shape_sdf("rounded_rect", fx, fy, w, h, inset, 8.0).abs();
            let d2 = eval_shape_sdf("rounded_rect", fx, fy, w, h, inset + inner_gap, 6.0).abs();
            let fret = if style == "huiwen" {
                if ((fx + fy) * 0.25).sin() > -0.25 { 1.0 } else { 0.35 }
            } else {
                1.0
            };
            let idx = (py * img.width as usize + px) * 4;
            let mut dst = [img.data[idx], img.data[idx + 1], img.data[idx + 2], img.data[idx + 3]];
            if d1 < thickness * 0.65 {
                let c = (1.0 - d1 / (thickness * 0.65)).clamp(0.0, 1.0) * fret;
                blend_over_rgba(&mut dst, [col[0], col[1], col[2], col[3] * c]);
            } else if d2 < thickness * 0.45 {
                let c = (1.0 - d2 / (thickness * 0.45)).clamp(0.0, 1.0) * fret;
                blend_over_rgba(&mut dst, [acc[0], acc[1], acc[2], acc[3] * c]);
            }
            img.data[idx..idx + 4].copy_from_slice(&dst);
        }
    }
}

pub fn draw_effect_layer(img: &mut RgbaImage, kind: &str, color: &str, inset: f32, radius: f32, strength: f32) {
    let (w, h) = (img.width as f32, img.height as f32);
    let col = hex_f(color, strength);
    for py in 0..img.height as usize {
        let fy = py as f32 + 0.5;
        for px in 0..img.width as usize {
            let fx = px as f32 + 0.5;
            let d = eval_shape_sdf("rounded_rect", fx, fy, w, h, inset, radius);
            let idx = (py * img.width as usize + px) * 4;
            let mut dst = [img.data[idx], img.data[idx + 1], img.data[idx + 2], img.data[idx + 3]];
            match kind {
                "top_sheen" if d <= 0.0 && fy < h * 0.45 => {
                    let t = (1.0 - (fy - inset).max(0.0) / (h * 0.45)).powi(2);
                    blend_pixel(&mut dst, [col[0], col[1], col[2], strength * t], UiBlendMode::Screen);
                }
                "inner_shadow" if d <= 0.0 && d > -10.0 => {
                    let t = (1.0 - (-d / 10.0)).powi(2);
                    blend_over_rgba(&mut dst, [0.02, 0.03, 0.06, strength * t]);
                }
                "bevel_emboss" if d <= 0.0 && d > -4.5 => {
                    let t = (1.0 - (-d / 4.5)).clamp(0.0, 1.0) * strength;
                    if fy < h * 0.5 {
                        blend_pixel(&mut dst, [col[0], col[1], col[2], t], UiBlendMode::Screen);
                    } else {
                        blend_over_rgba(&mut dst, [0.02, 0.03, 0.05, t * 0.8]);
                    }
                }
                "drop_shadow" if d > 0.0 && d < 8.0 => {
                    let t = (1.0 - d / 8.0).powi(2) * strength;
                    blend_over_rgba(&mut dst, [0.01, 0.02, 0.05, t]);
                }
                _ => {}
            }
            img.data[idx..idx + 4].copy_from_slice(&dst);
        }
    }
}
