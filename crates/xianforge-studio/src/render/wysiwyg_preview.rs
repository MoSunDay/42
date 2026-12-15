//! WYSIWYG Guofeng Preview Renderer & Unified Declarative Graph Inspector for XianForge Studio.
//!
//! Shares 100% single-source lighting (`biome_theme_for_map`), vertex AO/curvature baking
//! (`bake_asset_model`), ACES filmic tone-mapping, and Guofeng ink-outline logic with `game-client`,
//! providing 6 technical-art inspection channels (`Final | Albedo | Normal | Ao | Wireframe | Ink`),
//! 4-angle turnarounds, and unified node/track diagnostics for `material_graph`, `mesh_graph`,
//! `ui_skin_graph`, and `vfx_graph`.

use xianforge_core::baker::{bake_asset_model, BakeConfig};
use xianforge_core::core::data::{parse_yaml, Value};
use xianforge_core::core::ir::AssetModel;
use xianforge_core::core::math3d::Vec3;
use xianforge_core::core::palette::hex_to_rgb;
use xianforge_core::image::RgbaImage;
use xianforge_core::maps_core::{biome_theme_for_map, load_all_biome_themes};
use xianforge_core::{
    compile_mesh_graph_yaml, parse_material_library_yaml, parse_ui_skin_graph_yaml,
    parse_vfx_graph_yaml, resolve_material_blueprint, validate_material_graph, validate_ui_skin_graph, validate_vfx_graph,
};

/// Technical-art inspection channel supported by Studio WYSIWYG viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewChannel {
    Final,
    Albedo,
    Normal,
    Ao,
    Wireframe,
    Ink,
}

impl PreviewChannel {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "albedo" | "base" => Self::Albedo,
            "normal" | "nrm" => Self::Normal,
            "ao" | "baked_ao" => Self::Ao,
            "wireframe" | "wire" => Self::Wireframe,
            "ink" | "outline" => Self::Ink,
            _ => Self::Final,
        }
    }
}

/// Request specification for one Studio WYSIWYG preview render.
#[derive(Debug, Clone)]
pub struct WysiwygPreviewRequest {
    pub biome_id: String,
    pub channel: PreviewChannel,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub width: u32,
    pub height: u32,
}

impl Default for WysiwygPreviewRequest {
    fn default() -> Self {
        Self {
            biome_id: "M01".into(),
            channel: PreviewChannel::Final,
            yaw_deg: 28.0,
            pitch_deg: 18.0,
            width: 320,
            height: 320,
        }
    }
}

#[inline]
fn aces_tonemap(c: Vec3) -> Vec3 {
    let f = |x: f32| {
        let a = 2.51;
        let b = 0.03;
        let d = 2.43;
        let e = 0.59;
        let g = 0.14;
        ((x * (a * x + b)) / (x * (d * x + e) + g)).clamp(0.0, 1.0)
    };
    Vec3::new(f(c.x), f(c.y), f(c.z))
}

#[inline]
fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8
}

fn rot_yaw_pitch(v: Vec3, yaw_rad: f32, pitch_rad: f32) -> Vec3 {
    let (sy, cy) = yaw_rad.sin_cos();
    let x1 = v.x * cy + v.z * sy;
    let z1 = -v.x * sy + v.z * cy;
    let (sp, cp) = pitch_rad.sin_cos();
    let y2 = v.y * cp - z1 * sp;
    let z2 = v.y * sp + z1 * cp;
    Vec3::new(x1, y2, z2)
}

/// Render a single WYSIWYG Guofeng preview frame synchronized with `game-client` biome lighting & baker.
pub fn render_model_wysiwyg_preview(model: &AssetModel, req: &WysiwygPreviewRequest) -> RgbaImage {
    let w = req.width.clamp(64, 1024);
    let h = req.height.clamp(64, 1024);
    let mut baked = model.clone();
    let _ = bake_asset_model(&mut baked, &BakeConfig::default());

    let map_key = match req.biome_id.as_str() {
        "M02" => "qingqiu", "M03" => "baicao", "M04" => "mozhu", "M05" => "canglan",
        "M06" => "jianzhong", "M07" => "leize", "M08" => "kunlun", "M09" => "huoshan",
        "M10" => "youming", "L01" => "wanling", "M01" | "battle_altar" => "changan",
        other => other,
    };
    let biome = biome_theme_for_map(map_key);
    let sun_dir = Vec3::new(biome.lighting.sun_dir[0], biome.lighting.sun_dir[1], biome.lighting.sun_dir[2]).normalized();
    let sun_col = hex_to_rgb(&biome.lighting.sun_color);
    let amb_col = hex_to_rgb(&biome.lighting.ambient_color);
    let sky_top = hex_to_rgb(&biome.horizon.sky_top);
    let sky_bot = hex_to_rgb(&biome.horizon.sky_bottom);
    let shadow_tint = Vec3::new(biome.lighting.shadow_tint[0], biome.lighting.shadow_tint[1], biome.lighting.shadow_tint[2]);

    let mut img = RgbaImage::new(w, h);
    match req.channel {
        PreviewChannel::Final => img.fill_vertical_gradient(sky_top * 0.42, sky_bot * 0.35, Some(sun_col * 0.14)),
        PreviewChannel::Ink => img.fill_rect(0, 0, w as i32, h as i32, [242, 237, 224, 255]),
        _ => img.fill_rect(0, 0, w as i32, h as i32, [16, 22, 34, 255]),
    }

    // Compute world bounds to auto-frame asset with generous 16% breathing margin
    let (mut bmin, mut bmax) = (Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY), Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY));
    for part in &baked.parts {
        for &v in &part.vertices {
            bmin = Vec3::new(bmin.x.min(v.x), bmin.y.min(v.y), bmin.z.min(v.z));
            bmax = Vec3::new(bmax.x.max(v.x), bmax.y.max(v.y), bmax.z.max(v.z));
        }
    }
    if !bmin.x.is_finite() {
        return img;
    }
    let center = (bmin + bmax) * 0.5;
    let extent = ((bmax - bmin).len() * 0.52).max(0.35);
    let scale_px = (w.min(h) as f32 * 0.42) / extent;
    let (yaw_r, pitch_r) = (req.yaw_deg.to_radians(), req.pitch_deg.to_radians());

    let mut zbuf = vec![f32::NEG_INFINITY; (w * h) as usize];
    let mut mask = vec![0u8; (w * h) as usize];
    let sun_v = rot_yaw_pitch(sun_dir, yaw_r, pitch_r).normalized();

    for part in &baked.parts {
        if part.vertices.is_empty() || part.faces.is_empty() {
            continue;
        }
        let emissive = part.material.emissive;
        let mut proj: Vec<(f32, f32, f32, Vec3, Vec3, f32, f32)> = Vec::with_capacity(part.vertices.len());
        for (vi, &pos) in part.vertices.iter().enumerate() {
            let rv = rot_yaw_pitch(pos - center, yaw_r, pitch_r);
            let sx = w as f32 * 0.5 + rv.x * scale_px;
            let sy = h as f32 * 0.52 - rv.y * scale_px;
            let n_raw = part.normals.get(vi).copied().unwrap_or(Vec3::new(0.0, 1.0, 0.0));
            let nv = rot_yaw_pitch(n_raw, yaw_r, pitch_r).normalized();
            let col = part.colors.get(vi).copied().unwrap_or(Vec3::new(0.8, 0.8, 0.8));
            let ao = part.baked_ao.get(vi).copied().unwrap_or(1.0).clamp(0.15, 1.0);
            let ink_w = part.ink_weights.get(vi).copied().unwrap_or(0.25).clamp(0.0, 1.0);
            proj.push((sx, sy, rv.z, nv, col, ao, ink_w));
        }

        for &[i0, i1, i2] in &part.faces {
            let (Some(p0), Some(p1), Some(p2)) = (proj.get(i0 as usize), proj.get(i1 as usize), proj.get(i2 as usize)) else { continue; };
            let area = (p1.0 - p0.0) * (p2.1 - p0.1) - (p2.0 - p0.0) * (p1.1 - p0.1);
            if area.abs() < 1e-4 { continue; }
            let inv_a = 1.0 / area;
            let min_x = p0.0.min(p1.0).min(p2.0).floor().max(0.0) as i32;
            let max_x = p0.0.max(p1.0).max(p2.0).ceil().min((w - 1) as f32) as i32;
            let min_y = p0.1.min(p1.1).min(p2.1).floor().max(0.0) as i32;
            let max_y = p0.1.max(p1.1).max(p2.1).ceil().min((h - 1) as f32) as i32;

            for py in min_y..=max_y {
                let fy = py as f32 + 0.5;
                for px in min_x..=max_x {
                    let fx = px as f32 + 0.5;
                    let w0 = ((p1.0 - fx) * (p2.1 - fy) - (p2.0 - fx) * (p1.1 - fy)) * inv_a;
                    let w1 = ((p2.0 - fx) * (p0.1 - fy) - (p0.0 - fx) * (p2.1 - fy)) * inv_a;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 { continue; }
                    let z = p0.2 * w0 + p1.2 * w1 + p2.2 * w2;
                    let idx = (py as u32 * w + px as u32) as usize;
                    if z <= zbuf[idx] { continue; }
                    zbuf[idx] = z;
                    mask[idx] = 1;

                    let n = (p0.3 * w0 + p1.3 * w1 + p2.3 * w2).normalized();
                    let alb = p0.4 * w0 + p1.4 * w1 + p2.4 * w2;
                    let ao = (p0.5 * w0 + p1.5 * w1 + p2.5 * w2).clamp(0.15, 1.0);
                    let ink_w = (p0.6 * w0 + p1.6 * w1 + p2.6 * w2).clamp(0.0, 1.0);
                    let edge_min = w0.min(w1).min(w2);

                    let rgba = match req.channel {
                        PreviewChannel::Albedo => [to_u8(alb.x), to_u8(alb.y), to_u8(alb.z), 255],
                        PreviewChannel::Normal => [
                            ((n.x * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
                            ((n.y * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
                            ((n.z * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
                            255,
                        ],
                        PreviewChannel::Ao => {
                            let g = (ao * 255.0).clamp(0.0, 255.0) as u8;
                            [g, g, g, 255]
                        }
                        PreviewChannel::Wireframe => {
                            if edge_min < 0.06 { [102, 234, 212, 255] } else { [24, 34, 52, 255] }
                        }
                        PreviewChannel::Ink => {
                            let crease = (1.0 - ink_w * 0.78 - (1.0 - n.z.abs()).powf(2.4) * 0.65).clamp(0.08, 0.96);
                            let g = (crease * 255.0) as u8;
                            [g, g, (g as f32 * 0.96) as u8, 255]
                        }
                        PreviewChannel::Final => {
                            let ndotl = n.dot(sun_v).max(0.0);
                            // 2-step Guofeng cel-painterly diffuse + warm-cool shadow tint + rim + AO
                            let cel = 0.25 + 0.75 * ((ndotl * 2.4).clamp(0.0, 1.0) * 0.55 + ndotl * 0.45);
                            let lit = Vec3::new(
                                alb.x * (amb_col.x * 0.45 * shadow_tint.x + sun_col.x * cel * 0.92),
                                alb.y * (amb_col.y * 0.45 * shadow_tint.y + sun_col.y * cel * 0.92),
                                alb.z * (amb_col.z * 0.45 * shadow_tint.z + sun_col.z * cel * 0.92),
                            ) * (0.45 + 0.55 * ao);
                            let rim = (1.0 - n.z.abs()).powf(3.0) * 0.36;
                            let em = alb * (emissive * 0.85);
                            let hdr = lit + sun_col * rim + em;
                            let tm = aces_tonemap(hdr);
                            [to_u8(tm.x), to_u8(tm.y), to_u8(tm.z), 255]
                        }
                    };
                    img.set_pixel(px, py, rgba);
                }
            }
        }
    }

    // Silhouette Guofeng hue-shifted ink outline pass for Final & Ink channels
    if matches!(req.channel, PreviewChannel::Final | PreviewChannel::Ink) {
        let ink_rgba = if req.channel == PreviewChannel::Ink { [18, 20, 28, 255] } else { [22, 28, 42, 220] };
        for y in 1..(h - 1) {
            for x in 1..(w - 1) {
                let idx = (y * w + x) as usize;
                if mask[idx] == 0
                    && (mask[idx - 1] == 1 || mask[idx + 1] == 1 || mask[idx - w as usize] == 1 || mask[idx + w as usize] == 1)
                {
                    img.blend_pixel(x as i32, y as i32, ink_rgba);
                }
            }
        }
    }
    img
}

/// Render a 4-angle (`0° / 90° / 180° / 270°`) WYSIWYG turnaround contact strip.
pub fn render_turntable_strip(model: &AssetModel, req: &WysiwygPreviewRequest, views: usize) -> RgbaImage {
    let n = views.clamp(1, 8);
    let tile_w = req.width.clamp(64, 512);
    let tile_h = req.height.clamp(64, 512);
    let mut strip = RgbaImage::new(tile_w * n as u32, tile_h);
    for k in 0..n {
        let mut r = req.clone();
        r.width = tile_w;
        r.height = tile_h;
        r.yaw_deg = req.yaw_deg + (k as f32) * (360.0 / n as f32);
        let tile = render_model_wysiwyg_preview(model, &r);
        strip.blit(&tile, (k as u32 * tile_w) as i32, 0);
    }
    strip
}

/// Return all 11 canonical Biome lighting presets + battle altar preset as JSON `Value`.
pub fn list_preview_biome_presets() -> Value {
    let mut items = Vec::new();
    for b in load_all_biome_themes().unwrap_or_default() {
        let mut m = Value::empty_map();
        m.insert("id", Value::Str(b.map_id));
        m.insert("theme_id", Value::Str(b.id));
        m.insert("name", Value::Str(b.name));
        m.insert("time_of_day", Value::Str(b.time_of_day));
        m.insert("sun_color", Value::Str(b.lighting.sun_color));
        m.insert("ambient_color", Value::Str(b.lighting.ambient_color));
        items.push(m);
    }
    let mut altar = Value::empty_map();
    altar.insert("id", Value::Str("battle_altar".into()));
    altar.insert("theme_id", Value::Str("battle_altar".into()));
    altar.insert("name", Value::Str("浮岛仙坛战斗舞台".into()));
    altar.insert("time_of_day", Value::Str("dusk".into()));
    altar.insert("sun_color", Value::Str("#FFD599".into()));
    altar.insert("ambient_color", Value::Str("#7A94B8".into()));
    items.push(altar);
    Value::Seq(items)
}

/// Unified compiler & node/track inspector for all 4 declarative DSLs:
/// `material_graph`, `mesh_graph`, `ui_skin_graph`, and `vfx_graph`.
pub fn inspect_declarative_graph_yaml(yaml: &str) -> Result<Value, String> {
    let val = parse_yaml(yaml)?;
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));

    if val.get("materials").is_some() || val.get("material_graph").is_some() {
        let lib = parse_material_library_yaml(yaml)?;
        for mat_id in lib.keys() {
            let resolved = resolve_material_blueprint(&lib, mat_id)?;
            validate_material_graph(&resolved)?;
        }
        out.insert("kind", Value::Str("material_graph".into()));
        out.insert("count", Value::Int(lib.len() as i64));
        out.insert("summary", Value::Str(format!("Validated {} declarative material graphs", lib.len())));
        return Ok(out);
    }
    if val.get("mesh_graph").is_some() {
        let model = compile_mesh_graph_yaml(yaml)?;
        out.insert("kind", Value::Str("mesh_graph".into()));
        out.insert("id", Value::Str(model.asset_id));
        out.insert("part_count", Value::Int(model.parts.len() as i64));
        out.insert("summary", Value::Str(format!("Compiled mesh_graph with {} sculpted parts", model.parts.len())));
        return Ok(out);
    }
    if val.get("ui_skin_graph").is_some() || val.get("layers").is_some() || val.get("ui").and_then(|u| u.get("layers")).is_some() || val.get_str("category", "") == "ui" {
        let skin = parse_ui_skin_graph_yaml(yaml, None)?;
        let errs = validate_ui_skin_graph(&skin);
        if !errs.is_empty() { return Err(errs.join("; ")); }
        out.insert("kind", Value::Str("ui_skin_graph".into()));
        out.insert("id", Value::Str(skin.id));
        out.insert("layer_count", Value::Int(skin.layers.len() as i64));
        out.insert("summary", Value::Str(format!("Validated ui_skin_graph with {} layers", skin.layers.len())));
        return Ok(out);
    }
    if val.get("vfx_graph").is_some() {
        let graph = parse_vfx_graph_yaml(yaml)?;
        validate_vfx_graph(&graph)?;
        out.insert("kind", Value::Str("vfx_graph".into()));
        out.insert("id", Value::Str(graph.id));
        out.insert("track_count", Value::Int(graph.tracks.len() as i64));
        out.insert("summary", Value::Str(format!("Validated vfx_graph ({:.2}s, {} tracks)", graph.duration_sec, graph.tracks.len())));
        return Ok(out);
    }
    Err("YAML does not declare material_graph, mesh_graph, ui_skin_graph, or vfx_graph".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use xianforge_core::builders::compile_procedural_blueprint;

    #[test]
    fn wysiwyg_six_channels_biomes_turntable_and_four_graphs() {
        let hero_yaml = std::fs::read_to_string("../../assets/characters/hero_jianxiake.yaml").expect("hero yaml");
        let model = compile_procedural_blueprint(&parse_yaml(&hero_yaml).unwrap()).expect("compile hero");

        let channels = [
            PreviewChannel::Final, PreviewChannel::Albedo, PreviewChannel::Normal,
            PreviewChannel::Ao, PreviewChannel::Wireframe, PreviewChannel::Ink,
        ];
        let mut frames = Vec::new();
        for ch in channels {
            let img = render_model_wysiwyg_preview(&model, &WysiwygPreviewRequest {
                biome_id: "M01".into(), channel: ch, width: 128, height: 128, ..Default::default()
            });
            assert!(img.non_transparent_pixels() > 10_000);
            frames.push(img);
        }
        // Final vs Albedo vs Normal vs Wireframe must differ distinctly
        assert_ne!(frames[0].data, frames[1].data);
        assert_ne!(frames[1].data, frames[2].data);
        assert_ne!(frames[2].data, frames[4].data);

        // Biome lighting shift (Tianjing M01 vs Chiyan Volcano M09)
        let img_m09 = render_model_wysiwyg_preview(&model, &WysiwygPreviewRequest {
            biome_id: "M09".into(), channel: PreviewChannel::Final, width: 128, height: 128, ..Default::default()
        });
        assert_ne!(frames[0].data, img_m09.data, "biome preset M09 must shift preview lighting");

        // 4-view turnaround strip
        let strip = render_turntable_strip(&model, &WysiwygPreviewRequest { width: 96, height: 96, ..Default::default() }, 4);
        assert_eq!((strip.width, strip.height), (384, 96));

        // Declarative graph inspection for vfx_graph & ui_skin_graph & material_graph
        let vfx_y = std::fs::read_to_string("../../assets/vfx/vfx_sword_rain.yaml").unwrap();
        let vfx_res = inspect_declarative_graph_yaml(&vfx_y).unwrap();
        assert_eq!(vfx_res.get_str("kind", ""), "vfx_graph");

        let skin_y = std::fs::read_to_string("../../assets/ui/skins/ui_skin_lacquer_gilt.yaml").unwrap();
        let skin_res = inspect_declarative_graph_yaml(&skin_y).unwrap();
        assert_eq!(skin_res.get_str("kind", ""), "ui_skin_graph");

        let mat_y = std::fs::read_to_string("../../assets/materials/guofeng_core_materials.yaml").unwrap();
        let mat_res = inspect_declarative_graph_yaml(&mat_y).unwrap();
        assert_eq!(mat_res.get_str("kind", ""), "material_graph");
    }
}
