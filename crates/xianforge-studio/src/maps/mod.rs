//! Studio disk IO, Production 2.5D Elevated Isometric PNG Preview / Minimap / Collision Baker,
//! and runtime manifest export for MapData v2.

use std::collections::BTreeMap;
use std::f32::consts::TAU;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::builders::compile_procedural_blueprint;
use crate::core::blueprint::load_blueprint;
use crate::core::data::{parse_yaml, Value};
use crate::core::math3d::Vec3;
use crate::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};
use crate::render::manifest::generate_assets_manifest;
use crate::render::rasterizer::{compute_camera_framing, render_model_frame, RenderOptions};
use crate::render::RgbaImage;

pub use xianforge_core::maps_core::{
    analyze_map_connectivity, find_walkable_path, scaffold_map,
    terrain_palette_value, terrain_spec, validate_world_portal_graph, MapConnectivity, MapData,
};

#[derive(Debug, Clone)]
pub struct MapBuildReport {
    pub map_id: String,
    pub name: String,
    pub width: usize,
    pub height: usize,
    pub walkable_cells: usize,
    pub blocked_cells: usize,
    pub props_count: usize,
    pub markers_count: usize,
    pub out_dir: PathBuf,
    pub duration_ms: u64,
    pub connectivity: MapConnectivity,
}

impl MapBuildReport {
    pub fn to_value(&self) -> Value {
        let mut m = Value::empty_map();
        m.insert("map_id", Value::Str(self.map_id.clone()));
        m.insert("name", Value::Str(self.name.clone()));
        m.insert("width", Value::Int(self.width as i64));
        m.insert("height", Value::Int(self.height as i64));
        m.insert("walkable_cells", Value::Int(self.walkable_cells as i64));
        m.insert("blocked_cells", Value::Int(self.blocked_cells as i64));
        m.insert("props_count", Value::Int(self.props_count as i64));
        m.insert("markers_count", Value::Int(self.markers_count as i64));
        m.insert("out_dir", Value::Str(self.out_dir.to_string_lossy().into_owned()));
        m.insert("duration_ms", Value::Int(self.duration_ms as i64));
        m.insert("connectivity", self.connectivity.to_value());
        m
    }
}

pub fn discover_maps(assets_dir: &Path) -> BTreeMap<String, PathBuf> {
    let mut out = BTreeMap::new();
    for sub in ["maps", "maps_ext"] {
        let root = assets_dir.join(sub);
        let Ok(rd) = fs::read_dir(&root) else { continue; };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if !p.is_file() {
                continue;
            }
            let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
            if !matches!(ext.as_str(), "json" | "yaml" | "yml") {
                continue;
            }
            if let Ok(text) = fs::read_to_string(&p) {
                if let Ok(val) = parse_yaml(&text) {
                    if let Some(id) = val.get("id").and_then(|v| v.as_str()) {
                        out.insert(id.to_string(), p);
                    }
                }
            }
        }
    }
    out
}

pub fn resolve_map_path(target: &str, assets_dir: &Path) -> Result<PathBuf, String> {
    let p = PathBuf::from(target);
    if p.is_file() {
        return Ok(p);
    }
    let catalog = discover_maps(assets_dir);
    if let Some(found) = catalog.get(target) {
        return Ok(found.clone());
    }
    Err(format!("Map not found: '{target}' in {}/maps or maps_ext", assets_dir.display()))
}

pub fn load_map(target: &str, assets_dir: &Path) -> Result<(MapData, PathBuf), String> {
    let path = resolve_map_path(target, assets_dir)?;
    let text = fs::read_to_string(&path).map_err(|e| format!("Read {}: {e}", path.display()))?;
    let val = parse_yaml(&text)?;
    let map = MapData::from_value(&val)?;
    Ok((map, path))
}

pub fn save_map(map: &MapData, assets_dir: &Path) -> Result<PathBuf, String> {
    let existing = discover_maps(assets_dir);
    if let Some(prev) = existing.get(&map.id) {
        fs::write(prev, map.to_pretty_compact_json()).map_err(|e| format!("write {}: {e}", prev.display()))?;
        return Ok(prev.clone());
    }
    let dir = assets_dir.join("maps");
    fs::create_dir_all(&dir).map_err(|e| format!("mkdir {}: {e}", dir.display()))?;
    let dest = dir.join(format!("{}.json", map.id));
    fs::write(&dest, map.to_pretty_compact_json()).map_err(|e| format!("write {}: {e}", dest.display()))?;
    Ok(dest)
}

#[inline]
fn to_rgba(c: Vec3, a: u8) -> [u8; 4] {
    [
        (c.x.clamp(0.0, 1.0) * 255.0).round() as u8,
        (c.y.clamp(0.0, 1.0) * 255.0).round() as u8,
        (c.z.clamp(0.0, 1.0) * 255.0).round() as u8,
        a,
    ]
}

#[inline]
fn blend_pixel(img: &mut RgbaImage, x: i32, y: i32, src: [u8; 4]) {
    if x < 0 || y < 0 || x >= img.width as i32 || y >= img.height as i32 || src[3] == 0 {
        return;
    }
    if src[3] == 255 {
        img.set_pixel(x, y, src);
        return;
    }
    let dst = img.get_pixel(x as u32, y as u32);
    let a = src[3] as f32 / 255.0;
    let inv = 1.0 - a;
    let out = [
        (src[0] as f32 * a + dst[0] as f32 * inv).round().clamp(0.0, 255.0) as u8,
        (src[1] as f32 * a + dst[1] as f32 * inv).round().clamp(0.0, 255.0) as u8,
        (src[2] as f32 * a + dst[2] as f32 * inv).round().clamp(0.0, 255.0) as u8,
        255,
    ];
    img.set_pixel(x, y, out);
}

/// Draw a 3D extruded isometric tile block with sunlit left wall, shaded right wall & textured top face.
#[allow(clippy::too_many_arguments)]
fn draw_iso_prism(
    img: &mut RgbaImage,
    cx: i32,
    cy: i32,
    hw: i32,
    hh: i32,
    depth_px: i32,
    top_rgb: Vec3,
    edge_rgb: Vec3,
    wall_rgb: Vec3,
    is_water: bool,
    is_lava: bool,
    seed: usize,
) {
    let fhw = hw.max(1) as f32;
    let fhh = hh.max(1) as f32;

    // 1. Extruded Left (SW) & Right (SE) isometric cliff/terrace walls
    if depth_px > 0 {
        let left_c = adjust_rgb(wall_rgb, 0.84);
        let right_c = adjust_rgb(wall_rgb, 0.56);
        for dx in -hw..=0 {
            let t = (dx + hw) as f32 / fhw; // 0 at left corner -> 1 at bottom center
            let y_top = cy + (t * fhh).round() as i32;
            for d in 0..depth_px {
                let shade = 1.0 - (d as f32 / (depth_px as f32 + 2.0)) * 0.28;
                img.set_pixel(cx + dx, y_top + d, to_rgba(left_c * shade, 255));
            }
        }
        for dx in 1..=hw {
            let t = (hw - dx) as f32 / fhw; // 1 at bottom center -> 0 at right corner
            let y_top = cy + (t * fhh).round() as i32;
            for d in 0..depth_px {
                let shade = 1.0 - (d as f32 / (depth_px as f32 + 2.0)) * 0.30;
                img.set_pixel(cx + dx, y_top + d, to_rgba(right_c * shade, 255));
            }
        }
    }

    // 2. Top diamond face with organic Guofeng brushwork / water ripples / magma veins
    for dy in -hh..=hh {
        let span = ((1.0 - (dy.abs() as f32 / fhh)) * fhw).round() as i32;
        for dx in -span..=span {
            let norm = (dx.abs() as f32 / fhw) + (dy.abs() as f32 / fhh);
            let mut c = if norm > 0.90 {
                mix_rgb(top_rgb, edge_rgb, 0.45)
            } else {
                // Subtle sunlight gradient across top diamond (NW brighter -> SE slightly cooler)
                let grad = 1.04 - ((dx + dy * 2) as f32 / (fhw * 2.5)) * 0.08;
                top_rgb * grad
            };
            if is_water {
                let wave = (((dx + seed as i32 * 3) as f32 * 0.45).sin() + ((dy * 2 + seed as i32) as f32 * 0.55).cos()) * 0.5;
                if wave > 0.62 {
                    c = mix_rgb(c, Vec3::new(0.76, 0.96, 1.0), 0.36);
                }
            } else if is_lava {
                let heat = (((dx * 2 + seed as i32 * 5) as f32 * 0.35).sin() * ((dy * 3 - seed as i32) as f32 * 0.4).cos()).abs();
                if heat > 0.52 {
                    c = mix_rgb(c, Vec3::new(1.0, 0.88, 0.32), 0.55);
                }
            }
            img.set_pixel(cx + dx, cy + dy, to_rgba(c, 255));
        }
    }
}

fn draw_iso_diamond(img: &mut RgbaImage, cx: i32, cy: i32, hw: i32, hh: i32, fill: [u8; 4], edge: [u8; 4]) {
    let fhw = hw.max(1) as f32;
    let fhh = hh.max(1) as f32;
    for dy in -hh..=hh {
        let span = ((1.0 - (dy.abs() as f32 / fhh)) * fhw).round() as i32;
        for dx in -span..=span {
            let norm = (dx.abs() as f32 / fhw) + (dy.abs() as f32 / fhh);
            let col = if norm > 0.86 { edge } else { fill };
            blend_pixel(img, cx + dx, cy + dy, col);
        }
    }
}

fn draw_iso_ellipse_alpha(img: &mut RgbaImage, cx: i32, cy: i32, rx: i32, ry: i32, rgb: Vec3, max_alpha: f32) {
    let frx = rx.max(1) as f32;
    let fry = ry.max(1) as f32;
    for dy in -ry..=ry {
        for dx in -rx..=rx {
            let d2 = (dx as f32 / frx).powi(2) + (dy as f32 / fry).powi(2);
            if d2 < 1.0 {
                let a = ((1.0 - d2) * (1.0 - d2) * max_alpha * 255.0).round().clamp(0.0, 255.0) as u8;
                blend_pixel(img, cx + dx, cy + dy, to_rgba(rgb, a));
            }
        }
    }
}

fn draw_iso_ring_alpha(img: &mut RgbaImage, cx: i32, cy: i32, rx: i32, ry: i32, rgb: Vec3, alpha: f32) {
    let steps = ((rx + ry) * 3).max(24);
    let col = to_rgba(rgb, (alpha * 255.0).round().clamp(0.0, 255.0) as u8);
    for i in 0..steps {
        let a = TAU * (i as f32 / steps as f32);
        let px = cx + (a.cos() * rx as f32).round() as i32;
        let py = cy + (a.sin() * ry as f32).round() as i32;
        blend_pixel(img, px, py, col);
        blend_pixel(img, px + 1, py, col);
    }
}

fn draw_cross_mark(img: &mut RgbaImage, cx: i32, cy: i32, r: i32, col: [u8; 4]) {
    for d in -r..=r {
        img.set_pixel(cx + d, cy + d / 2, col);
        img.set_pixel(cx + d, cy - d / 2, col);
    }
}

/// Bake a crisp, shaded top-down `minimap.png` for runtime UI & Studio inspection.
fn render_minimap_image(map: &MapData) -> RgbaImage {
    let cell = 8u32;
    let img_w = (map.width as u32 * cell).max(64);
    let img_h = (map.height as u32 * cell).max(64);
    let mut img = RgbaImage::new(img_w, img_h);
    img.fill_vertical_gradient(
        hex_to_rgb(&map.atmosphere.sky_top),
        hex_to_rgb(&map.atmosphere.sky_bottom),
        None,
    );

    // 1. Terrain + elevation hill-shading
    for y in 0..map.height {
        for x in 0..map.width {
            let tid = map.tile_at(x, y);
            let ts = terrain_spec(tid);
            let elev = map.elevation_at(x, y);
            let mut rgb = hex_to_rgb(if (x + y) % 2 == 0 { ts.color } else { ts.color_alt });
            if elev >= 2 && tid != 7 {
                rgb = mix_rgb(rgb, Vec3::ONE, 0.08 * (elev - 1) as f32);
            } else if tid == 7 {
                rgb = adjust_rgb(rgb, 0.72);
            }
            let x0 = (x as u32 * cell) as i32;
            let y0 = (y as u32 * cell) as i32;
            img.fill_rect(x0, y0, cell as i32, cell as i32, to_rgba(rgb, 255));
            // Crisp dark contour along height drops
            if y + 1 < map.height && map.elevation_at(x, y + 1) < elev {
                img.fill_rect(x0, y0 + cell as i32 - 1, cell as i32, 1, [15, 23, 42, 180]);
            }
            if x + 1 < map.width && map.elevation_at(x + 1, y) < elev {
                img.fill_rect(x0 + cell as i32 - 1, y0, 1, cell as i32, [15, 23, 42, 180]);
            }
        }
    }

    // 2. Building footprint silhouettes
    for p in &map.props {
        if !p.blocks || p.asset_id.starts_with("npc_") {
            continue;
        }
        for (fx, fy) in p.footprint_cells(map.width, map.height) {
            let x0 = (fx as u32 * cell + 1) as i32;
            let y0 = (fy as u32 * cell + 1) as i32;
            img.fill_rect(x0, y0, (cell - 2) as i32, (cell - 2) as i32, [15, 23, 42, 165]);
        }
    }

    // 3. Key gameplay markers
    for mk in &map.markers {
        let cx = (mk.x as u32 * cell + cell / 2) as i32;
        let cy = (mk.y as u32 * cell + cell / 2) as i32;
        let col = match mk.kind.as_str() {
            "spawn" => [250, 204, 21, 255],
            "portal" => [56, 189, 248, 255],
            "guild_flag" => [249, 115, 22, 255],
            "boss" => [244, 63, 94, 255],
            "npc" => [251, 191, 36, 255],
            _ => [167, 139, 250, 255],
        };
        img.fill_rect(cx - 3, cy - 3, 6, 6, [255, 255, 255, 255]);
        img.fill_rect(cx - 2, cy - 2, 4, 4, col);
    }

    img
}

pub fn build_map_asset(map: &MapData, dist_dir: &Path) -> Result<MapBuildReport, String> {
    let t0 = Instant::now();
    let conn = analyze_map_connectivity(map);
    let out_dir = dist_dir.join("maps").join(&map.id);
    fs::create_dir_all(&out_dir).map_err(|e| format!("mkdir {}: {e}", out_dir.display()))?;

    // Adaptive isometric tile size so 22x16..48x36 maps render crisp ~1400-1800px showcase previews
    let span_sum = (map.width + map.height).max(20) as i32;
    let hw = (760 / span_sum).clamp(11, 22);
    let hh = (hw / 2).max(6);
    let elev_step_px = (hh + 1).clamp(6, 11);
    let pad_x = 72i32;
    let pad_top = 110i32;
    let pad_bot = 68i32;
    let img_w = ((map.width + map.height) as i32 * hw + pad_x * 2).max(400) as u32;
    let img_h = ((map.width + map.height) as i32 * hh + pad_top + pad_bot).max(300) as u32;
    let origin_x = map.height as i32 * hw + pad_x;
    let origin_y = pad_top;

    let iso_pos = |gx: usize, gy: usize, elev: u8| -> (i32, i32) {
        let sx = origin_x + (gx as i32 - gy as i32) * hw;
        let sy = origin_y + (gx as i32 + gy as i32) * hh - (elev as i32) * elev_step_px;
        (sx, sy)
    };

    let mut preview = RgbaImage::new(img_w, img_h);
    preview.fill_vertical_gradient(
        hex_to_rgb(&map.atmosphere.sky_top),
        hex_to_rgb(&map.atmosphere.sky_bottom),
        None,
    );
    let mut collision = RgbaImage::new(img_w, img_h);
    collision.fill_vertical_gradient(hex_to_rgb("#131826"), hex_to_rgb("#090D16"), None);

    // 1. Render 3D extruded isometric terrain back-to-front by (x + y) so high terraces occlude properly!
    let mut cells: Vec<(usize, usize)> = Vec::with_capacity(map.width * map.height);
    for y in 0..map.height {
        for x in 0..map.width {
            cells.push((x, y));
        }
    }
    cells.sort_by_key(|&(x, y)| (x + y, y, x));

    for (x, y) in cells {
        let tid = map.tile_at(x, y);
        let elev = map.elevation_at(x, y);
        let (cx, cy) = iso_pos(x, y, elev);
        let ts = terrain_spec(tid);

        if tid != 0 {
            let base_c = hex_to_rgb(if (x + y) % 2 == 0 { ts.color } else { ts.color_alt });
            let edge_c = hex_to_rgb(ts.border);
            let wall_c = if tid == 8 {
                hex_to_rgb("#B5ACA0")
            } else if tid == 4 {
                hex_to_rgb("#6FA6D6")
            } else if tid == 15 {
                hex_to_rgb("#63391F")
            } else if tid == 7 {
                adjust_rgb(base_c, 0.85)
            } else {
                adjust_rgb(base_c, 0.72)
            };
            let depth_px = ((elev as i32 + 1) * elev_step_px).max(elev_step_px);
            draw_iso_prism(
                &mut preview,
                cx,
                cy,
                hw,
                hh,
                depth_px,
                base_c,
                edge_c,
                wall_c,
                ts.is_liquid && !ts.is_lava,
                ts.is_lava,
                x * 31 + y * 17,
            );
            // Draw crisp isometric terrace rim balustrades wherever `is_terrace_railing_edge` holds!
            let rail_rgba = if tid == 5 || tid == 12 {
                [148, 134, 178, 255]
            } else if tid == 4 || tid == 3 {
                [214, 240, 255, 255]
            } else {
                [238, 242, 248, 255]
            };
            let gold_rgba = [234, 186, 78, 255];
            let draw_rail_seg = |img: &mut RgbaImage, x0: i32, y0: i32, x1: i32, y1: i32| {
                let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
                for k in 0..=steps {
                    let px = x0 + (x1 - x0) * k / steps;
                    let py = y0 + (y1 - y0) * k / steps;
                    for dy in 0..=3 {
                        img.set_pixel(px, py - dy, rail_rgba);
                    }
                }
                img.fill_rect(x0 - 1, y0 - 5, 2, 2, gold_rgba);
                img.fill_rect(x1 - 1, y1 - 5, 2, 2, gold_rgba);
            };
            if map.is_terrace_railing_edge(x, y, -1, 0) {
                draw_rail_seg(&mut preview, cx - hw, cy, cx, cy - hh);
            }
            if map.is_terrace_railing_edge(x, y, 0, -1) {
                draw_rail_seg(&mut preview, cx, cy - hh, cx + hw, cy);
            }
            if map.is_terrace_railing_edge(x, y, 1, 0) {
                draw_rail_seg(&mut preview, cx + hw, cy, cx, cy + hh);
            }
            if map.is_terrace_railing_edge(x, y, 0, 1) {
                draw_rail_seg(&mut preview, cx - hw, cy, cx, cy + hh);
            }
        }

        // Collision map (flat isometric with clear walk/block + elevation hue)
        let (ccx, ccy) = iso_pos(x, y, 0);
        let walk = map.walkable[y][x] != 0;
        let (w_fill, w_edge) = if walk {
            let lift = elev.saturating_sub(1).saturating_mul(22);
            ([34u8.saturating_add(lift), 197, 94u8.saturating_add(lift), 235], [134, 239, 172, 255])
        } else {
            ([215, 42, 42, 235], [252, 165, 165, 255])
        };
        draw_iso_diamond(&mut collision, ccx, ccy, hw, hh, w_fill, w_edge);
        if !walk {
            draw_cross_mark(&mut collision, ccx, ccy, (hw / 2 - 2).max(2), [255, 226, 226, 255]);
        }
    }

    // 2. Render Ground Decals on preview (Bagua plazas, petal carpets, rune rings, lava cracks)
    for d in &map.decals {
        let gx = (d.x.round() as usize).min(map.width.saturating_sub(1));
        let gy = (d.y.round() as usize).min(map.height.saturating_sub(1));
        let elev = map.elevation_at(gx, gy);
        let (cx, cy) = iso_pos(gx, gy, elev);
        let rx = (d.radius * hw as f32 * 0.92).round() as i32;
        let ry = (d.radius * hh as f32 * 0.92).round() as i32;
        let rgb = hex_to_rgb(&d.color);
        draw_iso_ellipse_alpha(&mut preview, cx, cy, rx, ry, rgb, d.alpha * 0.42);
        if matches!(d.kind.as_str(), "bagua_plaza" | "guild_crest" | "rune_circle" | "lotus_ring") {
            draw_iso_ring_alpha(&mut preview, cx, cy, rx, ry, rgb, d.alpha * 0.90);
            draw_iso_ring_alpha(&mut preview, cx, cy, (rx * 6) / 10, (ry * 6) / 10, rgb, d.alpha * 0.78);
        }
    }

    // 3. Composite placed XianForge 2.5D props sorted back-to-front by (x + y), honoring prop `yaw_deg`!
    let mut prop_cache: BTreeMap<(String, i32), RgbaImage> = BTreeMap::new();
    let assets_dir_guess = dist_dir.parent().map(|p| p.join("assets"));
    let mut sorted_props = map.props.clone();
    sorted_props.sort_by_key(|p| (p.x + p.y, p.y, p.x));
    for p in &sorted_props {
        let elev = map.elevation_at(p.x, p.y);
        let (cx, cy) = iso_pos(p.x, p.y, elev);
        let shadow_r = ((hw as f32 * 0.95 * p.scale).round() as i32).clamp(6, 36);
        if !matches!(
            p.asset_id.as_str(),
            "scene_lotus_pond"
                | "scene_stone_bridge"
                | "scene_wood_bridge"
                | "scene_starlight_bridge"
                | "scene_stone_stairs"
        ) {
            draw_iso_ellipse_alpha(&mut preview, cx, cy + 2, shadow_r, (shadow_r / 2).max(4), Vec3::new(0.03, 0.04, 0.08), 0.45);
        }
        // Map world yaw into isometric preview camera yaw (iso grid looks from SW->NE at ~45°)
        let is_directional = matches!(
            p.asset_id.as_str(),
            "scene_stone_stairs"
                | "scene_stone_bridge"
                | "scene_wood_bridge"
                | "scene_starlight_bridge"
                | "scene_jade_railing"
                | "scene_city_gate"
                | "scene_city_wall"
                | "scene_celestial_gate"
                | "scene_stone_torii"
                | "scene_ice_arch"
                | "scene_bone_gate"
        );
        let q_yaw = if is_directional {
            (((p.yaw_deg.round() as i32) % 360) + 360) % 360
        } else {
            0
        };
        let cache_key = (p.asset_id.clone(), q_yaw);
        if !prop_cache.contains_key(&cache_key) {
            let mut loaded = None;
            if is_directional {
                if let Some(ref adir) = assets_dir_guess {
                    if let Ok((bp, _)) = load_blueprint(&p.asset_id, adir) {
                        if let Ok(model) = compile_procedural_blueprint(&bp) {
                            let framing = compute_camera_framing(&model, 28.0);
                            // Iso preview projects +X down-right and +Y down-left => camera azimuth = -45°
                            // Subtract prop yaw so stairs/bridges/gates point along exact isometric map axes!
                            let opts = RenderOptions {
                                width: 128,
                                height: 128,
                                yaw_deg: 45.0 - (q_yaw as f32),
                                pitch_deg: 28.0,
                                ssaa: 1,
                                outline_px: 1.0,
                                shadow: false,
                                bloom: false,
                            };
                            loaded = Some(render_model_frame(&model, None, 0, framing, opts));
                        }
                    }
                }
            }
            if loaded.is_none() {
                let cand = dist_dir.join(&p.asset_id).join("preview.png");
                if let Ok(img) = RgbaImage::load_png(&cand) {
                    loaded = Some(img);
                }
            }
            if let Some(img) = loaded {
                prop_cache.insert(cache_key.clone(), img);
            }
        }
        if let Some(sp) = prop_cache.get(&cache_key) {
            let base_sz = (hw as f32 * 3.1).clamp(32.0, 62.0);
            let sz = ((base_sz * p.scale).round() as u32).clamp(24, 148);
            let scaled = sp.resize_smooth(sz, sz);
            preview.blit(&scaled, cx - (sz as i32) / 2, cy - (sz as i32) + hh + 3);
        } else {
            preview.fill_rect(cx - 5, cy - 10, 10, 10, [234, 179, 8, 255]);
        }
    }

    // 4. Draw Spawn / Portal / Guild Flag / Boss markers on BOTH preview and collision maps
    for mk in &map.markers {
        let elev = map.elevation_at(mk.x, mk.y);
        let (cx, cy) = iso_pos(mk.x, mk.y, elev);
        let (ccx, ccy) = iso_pos(mk.x, mk.y, 0);
        let col = match mk.kind.as_str() {
            "spawn" => [250, 204, 21, 255],
            "portal" => [56, 189, 248, 255],
            "guild_flag" => [249, 115, 22, 255],
            "boss" => [244, 63, 94, 255],
            _ => [167, 139, 250, 255],
        };
        draw_iso_diamond(&mut preview, cx, cy, (hw / 2).max(4), (hh / 2).max(3), col, [255, 255, 255, 255]);
        draw_iso_diamond(&mut collision, ccx, ccy, (hw / 2 + 1).max(5), (hh / 2 + 1).max(3), col, [255, 255, 255, 255]);
    }

    let minimap = render_minimap_image(map);

    preview.save_png(&out_dir.join("preview.png"))?;
    minimap.save_png(&out_dir.join("minimap.png"))?;
    collision.save_png(&out_dir.join("collision.png"))?;

    // Write engine-ready `map.json` with terrain palette + connectivity telemetry
    let mut runtime = map.to_value();
    runtime.insert("map_id", Value::Str(map.id.clone()));
    runtime.insert("preview", Value::Str("preview.png".into()));
    runtime.insert("minimap", Value::Str("minimap.png".into()));
    runtime.insert("collision", Value::Str("collision.png".into()));
    runtime.insert("terrain_palette", terrain_palette_value());
    runtime.insert("connectivity", conn.to_value());
    fs::write(out_dir.join("map.json"), runtime.to_json_pretty() + "\n")
        .map_err(|e| format!("write map.json: {e}"))?;

    let _ = generate_assets_manifest(dist_dir);

    Ok(MapBuildReport {
        map_id: map.id.clone(),
        name: map.name.clone(),
        width: map.width,
        height: map.height,
        walkable_cells: conn.walkable_cells,
        blocked_cells: conn.blocked_cells,
        props_count: map.props.len(),
        markers_count: map.markers.len(),
        out_dir,
        duration_ms: t0.elapsed().as_millis() as u64,
        connectivity: conn,
    })
}

pub fn build_all_maps(assets_dir: &Path, dist_dir: &Path) -> Result<Vec<MapBuildReport>, String> {
    let catalog = discover_maps(assets_dir);
    let mut reps = Vec::with_capacity(catalog.len());
    for id in catalog.keys() {
        let (map, _) = load_map(id, assets_dir)?;
        reps.push(build_map_asset(&map, dist_dir)?);
    }
    Ok(reps)
}
