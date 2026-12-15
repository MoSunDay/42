//! Pure-functional 2× SSAA layered compositing renderer for [`UiSkinGraph`]
//! (SDF shapes, `material_graph` Guofeng textures, Bezier SVG icons, window-lattice/scroll ornaments,
//! edge fretwork, bevel/shadow effects, and interactive state overrides).

use std::collections::BTreeMap;
use std::sync::OnceLock;

use crate::image::RgbaImage;
use crate::material_graph::{
    bake_material_graph, parse_material_library_yaml, resolve_material_blueprint,
    BakedMaterialMaps, MaterialGraphBlueprint,
};

use super::graph::{UiBlendMode, UiInteractionState, UiLayer, UiSkinGraph, UiStateOverride};
use super::graph_ornaments::{draw_corner_ornament_layer, draw_edge_repeat_layer, draw_effect_layer};
use super::svg_raster::{
    blend_over_rgba, downsample_2x_rgba, parse_and_flatten_svg_path, rasterize_svg_path_into,
    SvgPaintStyle,
};
use super::tokens::parse_hex_rgb;
use super::RenderedUiAsset;

const EMBEDDED_GUOFENG_MATERIALS_YAML: &str =
    include_str!("../../../../assets/materials/guofeng_core_materials.yaml");

fn material_library() -> &'static BTreeMap<String, MaterialGraphBlueprint> {
    static LIB: OnceLock<BTreeMap<String, MaterialGraphBlueprint>> = OnceLock::new();
    LIB.get_or_init(|| {
        parse_material_library_yaml(EMBEDDED_GUOFENG_MATERIALS_YAML)
            .expect("embedded guofeng_core_materials.yaml must parse")
    })
}

fn baked_ui_material_tile(material_ref: &str) -> Option<&'static BakedMaterialMaps> {
    static CACHE: OnceLock<BTreeMap<String, BakedMaterialMaps>> = OnceLock::new();
    let map = CACHE.get_or_init(|| {
        let lib = material_library();
        let mut out = BTreeMap::new();
        for key in [
            "xuan_paper_linen",
            "vermilion_lacquer_wood",
            "mutton_fat_jade",
            "shu_brocade_silk",
            "brushed_gilt_gold",
            "spirit_rune_jade",
            "dark_forged_iron",
            "white_jade_marble",
        ] {
            if let Ok(bp) = resolve_material_blueprint(lib, key) {
                if let Ok(baked) = bake_material_graph(&bp, 64) {
                    out.insert(key.to_string(), baked);
                }
            }
        }
        out
    });
    map.get(material_ref).or_else(|| map.get("xuan_paper_linen"))
}

#[inline]
pub(crate) fn hex_f(hex: &str, alpha: f32) -> [f32; 4] {
    let [r, g, b] = parse_hex_rgb(hex);
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, alpha.clamp(0.0, 1.0)]
}

#[inline]
pub(crate) fn blend_pixel(dst: &mut [u8; 4], src: [f32; 4], mode: UiBlendMode) {
    let sa = src[3].clamp(0.0, 1.0);
    if sa <= 1e-4 {
        return;
    }
    match mode {
        UiBlendMode::Normal => blend_over_rgba(dst, src),
        UiBlendMode::Add => {
            for ch in 0..3 {
                let d = dst[ch] as f32 / 255.0;
                dst[ch] = ((d + src[ch] * sa).clamp(0.0, 1.0) * 255.0).round() as u8;
            }
            dst[3] = dst[3].max((sa * 255.0).round() as u8);
        }
        UiBlendMode::Multiply => {
            for ch in 0..3 {
                let d = dst[ch] as f32 / 255.0;
                let v = d * (1.0 - sa) + (d * src[ch]) * sa;
                dst[ch] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
        UiBlendMode::Screen => {
            for ch in 0..3 {
                let d = dst[ch] as f32 / 255.0;
                let s = 1.0 - (1.0 - d) * (1.0 - src[ch]);
                let v = d * (1.0 - sa) + s * sa;
                dst[ch] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
        UiBlendMode::Overlay => {
            for ch in 0..3 {
                let d = dst[ch] as f32 / 255.0;
                let o = if d < 0.5 { 2.0 * d * src[ch] } else { 1.0 - 2.0 * (1.0 - d) * (1.0 - src[ch]) };
                let v = d * (1.0 - sa) + o * sa;
                dst[ch] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    }
}

#[inline]
pub(crate) fn eval_shape_sdf(shape: &str, px: f32, py: f32, w: f32, h: f32, inset: f32, radius: f32) -> f32 {
    let cx = w * 0.5;
    let cy = h * 0.5;
    let hx = (cx - inset).max(1.0);
    let hy = (cy - inset).max(1.0);
    let ax = (px - cx).abs();
    let ay = (py - cy).abs();
    match shape {
        "circle" => {
            let r = hx.min(hy);
            ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - r
        }
        "capsule" => {
            let r = hx.min(hy);
            let qx = (ax - (hx - r).max(0.0)).max(0.0);
            let qy = (ay - (hy - r).max(0.0)).max(0.0);
            (qx * qx + qy * qy).sqrt() - r
        }
        "octagon" => {
            let cut = radius.min(hx.min(hy) * 0.42);
            let d_box = (ax - hx).max(ay - hy);
            let d_diag = (ax + ay - (hx + hy - cut)) * 0.70710678;
            d_box.max(d_diag)
        }
        _ => {
            let r = radius.min(hx).min(hy);
            let qx = (ax - (hx - r)).max(0.0);
            let qy = (ay - (hy - r)).max(0.0);
            (qx * qx + qy * qy).sqrt() - r
        }
    }
}

fn draw_sdf_shape_layer(
    img: &mut RgbaImage,
    shape: &str,
    inset: f32,
    radius: f32,
    fill_top: Option<&str>,
    fill_bot: Option<&str>,
    stroke: Option<&str>,
    stroke_width: f32,
    opacity: f32,
    blend: UiBlendMode,
    state_ov: Option<&UiStateOverride>,
) {
    let (w, h) = (img.width as f32, img.height as f32);
    let eff_stroke = state_ov
        .and_then(|o| o.border_color.as_deref())
        .filter(|_| stroke.is_some())
        .or(stroke);
    let ft = fill_top.map(|hex| hex_f(hex, opacity));
    let fb = fill_bot.map(|hex| hex_f(hex, opacity)).or(ft);
    let st = eff_stroke.map(|hex| hex_f(hex, opacity));

    for py in 0..img.height as usize {
        let fy = py as f32 + 0.5;
        let vt = ((fy - inset) / (h - 2.0 * inset).max(1.0)).clamp(0.0, 1.0);
        for px in 0..img.width as usize {
            let fx = px as f32 + 0.5;
            let d = eval_shape_sdf(shape, fx, fy, w, h, inset, radius);
            let idx = (py * img.width as usize + px) * 4;
            let mut dst = [img.data[idx], img.data[idx + 1], img.data[idx + 2], img.data[idx + 3]];

            if let (Some(c0), Some(c1)) = (ft, fb) {
                let cov = (0.65 - d).clamp(0.0, 1.3) / 1.3;
                if cov > 0.0 {
                    let s = cov * cov * (3.0 - 2.0 * cov);
                    let col = [
                        c0[0] + (c1[0] - c0[0]) * vt,
                        c0[1] + (c1[1] - c0[1]) * vt,
                        c0[2] + (c1[2] - c0[2]) * vt,
                        (c0[3] + (c1[3] - c0[3]) * vt) * s,
                    ];
                    blend_pixel(&mut dst, col, blend);
                }
            }
            if let Some(sc) = st {
                if stroke_width > 0.05 {
                    let hw = stroke_width * 0.5;
                    let cov = (hw + 0.6 - d.abs()).clamp(0.0, 1.2) / 1.2;
                    if cov > 0.0 {
                        let s = cov * cov * (3.0 - 2.0 * cov);
                        blend_pixel(&mut dst, [sc[0], sc[1], sc[2], sc[3] * s], UiBlendMode::Normal);
                    }
                }
            }
            img.data[idx..idx + 4].copy_from_slice(&dst);
        }
    }
}

fn draw_material_fill_layer(
    img: &mut RgbaImage,
    material_ref: &str,
    clip_shape: &str,
    inset: f32,
    radius: f32,
    tile_scale: f32,
    tint: Option<&str>,
    opacity: f32,
    blend: UiBlendMode,
) {
    let Some(baked) = baked_ui_material_tile(material_ref) else {
        return;
    };
    let (tw, th) = (baked.width as usize, baked.height as usize);
    let (w, h) = (img.width as f32, img.height as f32);
    let tint_rgb = tint.map(|t| hex_f(t, 1.0)).unwrap_or([1.0, 1.0, 1.0, 1.0]);

    for py in 0..img.height as usize {
        let fy = py as f32 + 0.5;
        let ty = ((fy * tile_scale) as usize) % th;
        for px in 0..img.width as usize {
            let fx = px as f32 + 0.5;
            let d = eval_shape_sdf(clip_shape, fx, fy, w, h, inset, radius);
            let cov = (0.6 - d).clamp(0.0, 1.2) / 1.2;
            if cov <= 0.0 {
                continue;
            }
            let tx = ((fx * tile_scale) as usize) % tw;
            let ti = (ty * tw + tx) * 4;
            let ao = baked.orm_rgba[ti] as f32 / 255.0;
            let src = [
                (baked.albedo_rgba[ti] as f32 / 255.0) * tint_rgb[0] * (0.72 + 0.28 * ao),
                (baked.albedo_rgba[ti + 1] as f32 / 255.0) * tint_rgb[1] * (0.72 + 0.28 * ao),
                (baked.albedo_rgba[ti + 2] as f32 / 255.0) * tint_rgb[2] * (0.72 + 0.28 * ao),
                opacity * cov,
            ];
            let idx = (py * img.width as usize + px) * 4;
            let mut dst = [img.data[idx], img.data[idx + 1], img.data[idx + 2], img.data[idx + 3]];
            blend_pixel(&mut dst, src, blend);
            img.data[idx..idx + 4].copy_from_slice(&dst);
        }
    }
}

fn render_layer(img: &mut RgbaImage, layer: &UiLayer, scale: f32, state_ov: Option<&UiStateOverride>) {
    match layer {
        UiLayer::SdfShape { shape, inset, radius, fill_top, fill_bot, stroke, stroke_width, opacity, blend } => {
            draw_sdf_shape_layer(
                img, shape, inset * scale, radius * scale,
                fill_top.as_deref(), fill_bot.as_deref(), stroke.as_deref(),
                stroke_width * scale, *opacity, *blend, state_ov,
            );
        }
        UiLayer::MaterialFill { material_ref, clip_shape, inset, radius, tile_scale, tint, opacity, blend } => {
            draw_material_fill_layer(img, material_ref, clip_shape, inset * scale, radius * scale, tile_scale / scale, tint.as_deref(), *opacity, *blend);
        }
        UiLayer::SvgPath { d, view_box, pad, fill_top, fill_bot, stroke, stroke_width, glow, glow_radius, opacity } => {
            let p = pad * scale;
            let oy = state_ov.map(|o| o.offset_y_px * scale).unwrap_or(0.0);
            let rect = [p, p + oy, (img.width as f32 - 2.0 * p).max(1.0), (img.height as f32 - 2.0 * p).max(1.0)];
            if let Ok(sps) = parse_and_flatten_svg_path(d, *view_box, rect) {
                let tint_override = state_ov.and_then(|o| o.icon_tint.as_deref());
                let style = SvgPaintStyle {
                    fill_top: tint_override.or(fill_top.as_deref()).map(|h| hex_f(h, *opacity)),
                    fill_bot: tint_override.or(fill_bot.as_deref()).map(|h| hex_f(h, *opacity)),
                    stroke: stroke.as_deref().map(|h| hex_f(h, *opacity)),
                    stroke_width: stroke_width * scale,
                    glow: glow.as_deref().map(|h| hex_f(h, *opacity * 0.7)),
                    glow_radius: glow_radius * scale,
                };
                rasterize_svg_path_into(img, &sps, style);
            }
        }
        UiLayer::CornerOrnament { style, color, accent, size, inset, opacity } => {
            let eff_col = state_ov.and_then(|o| o.border_color.as_deref()).unwrap_or(color);
            draw_corner_ornament_layer(img, style, eff_col, accent, size * scale, inset * scale, *opacity);
        }
        UiLayer::EdgeRepeat { style, color, accent, inset, thickness, opacity } => {
            let eff_col = state_ov.and_then(|o| o.border_color.as_deref()).unwrap_or(color);
            draw_edge_repeat_layer(img, style, eff_col, accent, inset * scale, thickness * scale, *opacity);
        }
        UiLayer::Effect { kind, color, inset, radius, strength } => {
            draw_effect_layer(img, kind, color, inset * scale, radius * scale, *strength);
        }
    }
}

/// Deterministically rasterize any [`UiSkinGraph`] at 2× SSAA for a given [`UiInteractionState`].
pub fn render_ui_skin_graph(
    graph: &UiSkinGraph,
    state: UiInteractionState,
    hidpi_2x: bool,
) -> RenderedUiAsset {
    let ss_scale = 2.0f32;
    let hi_w = (graph.width * 2).min(1024);
    let hi_h = (graph.height * 2).min(1024);
    let mut hi = RgbaImage::new(hi_w, hi_h);
    let state_ov = graph.states.get(&state);

    for layer in &graph.layers {
        render_layer(&mut hi, layer, ss_scale, state_ov);
    }
    if let Some(ov) = state_ov {
        for extra in &ov.extra_layers {
            render_layer(&mut hi, extra, ss_scale, Some(ov));
        }
        if let Some(ref gcol) = ov.glow_color {
            if ov.glow_strength > 0.01 {
                draw_effect_layer(&mut hi, "top_sheen", gcol, 3.0 * ss_scale, 8.0 * ss_scale, ov.glow_strength);
            }
        }
        if (ov.brightness_mul - 1.0).abs() > 1e-3 || (ov.opacity_mul - 1.0).abs() > 1e-3 {
            for px in hi.data.chunks_exact_mut(4) {
                for ch in 0..3 {
                    px[ch] = ((px[ch] as f32 * ov.brightness_mul).clamp(0.0, 255.0)).round() as u8;
                }
                px[3] = ((px[3] as f32 * ov.opacity_mul).clamp(0.0, 255.0)).round() as u8;
            }
        }
    }

    let image = if hidpi_2x { hi } else { downsample_2x_rgba(&hi) };
    let slice_9 = if hidpi_2x {
        [graph.slice_9[0] * 2, graph.slice_9[1] * 2, graph.slice_9[2] * 2, graph.slice_9[3] * 2]
    } else {
        graph.slice_9
    };
    RenderedUiAsset {
        id: graph.id.clone(),
        kind: graph.kind,
        slice_9,
        image,
    }
}
