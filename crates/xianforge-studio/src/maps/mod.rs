//! Studio disk IO, PNG preview/collision renderer, and runtime manifest export for 2.5D maps.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::core::data::{parse_yaml, Value};
use crate::core::math3d::Vec3;
use crate::core::palette::hex_to_rgb;
use crate::render::manifest::generate_assets_manifest;
use crate::render::RgbaImage;

pub use xianforge_core::maps_core::{
    analyze_map_connectivity, find_walkable_path, scaffold_map, terrain_palette_value,
    terrain_spec, MapConnectivity, MapData,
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
    let root = assets_dir.join("maps");
    let Ok(rd) = fs::read_dir(&root) else { return out; };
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
    Err(format!("Map not found: '{target}' in {}/maps", assets_dir.display()))
}

pub fn load_map(target: &str, assets_dir: &Path) -> Result<(MapData, PathBuf), String> {
    let path = resolve_map_path(target, assets_dir)?;
    let text = fs::read_to_string(&path).map_err(|e| format!("Read {}: {e}", path.display()))?;
    let val = parse_yaml(&text)?;
    let map = MapData::from_value(&val)?;
    Ok((map, path))
}

pub fn save_map(map: &MapData, assets_dir: &Path) -> Result<PathBuf, String> {
    let dir = assets_dir.join("maps");
    fs::create_dir_all(&dir).map_err(|e| format!("mkdir {}: {e}", dir.display()))?;
    let dest = dir.join(format!("{}.json", map.id));
    fs::write(&dest, map.to_pretty_compact_json()).map_err(|e| format!("write {}: {e}", dest.display()))?;
    Ok(dest)
}


fn to_rgba(c: Vec3, a: u8) -> [u8; 4] {
    [
        (c.x.clamp(0.0, 1.0) * 255.0).round() as u8,
        (c.y.clamp(0.0, 1.0) * 255.0).round() as u8,
        (c.z.clamp(0.0, 1.0) * 255.0).round() as u8,
        a,
    ]
}

fn draw_iso_diamond(img: &mut RgbaImage, cx: i32, cy: i32, hw: i32, hh: i32, fill: [u8; 4], edge: [u8; 4]) {
    let fhw = hw.max(1) as f32;
    let fhh = hh.max(1) as f32;
    for dy in -hh..=hh {
        let span = ((1.0 - (dy.abs() as f32 / fhh)) * fhw).round() as i32;
        for dx in -span..=span {
            let norm = (dx.abs() as f32 / fhw) + (dy.abs() as f32 / fhh);
            let col = if norm > 0.88 { edge } else { fill };
            img.set_pixel(cx + dx, cy + dy, col);
        }
    }
}

fn draw_cross_mark(img: &mut RgbaImage, cx: i32, cy: i32, r: i32, col: [u8; 4]) {
    for d in -r..=r {
        img.set_pixel(cx + d, cy + d / 2, col);
        img.set_pixel(cx + d, cy - d / 2, col);
    }
}

pub fn build_map_asset(map: &MapData, dist_dir: &Path) -> Result<MapBuildReport, String> {
    let t0 = Instant::now();
    let conn = analyze_map_connectivity(map);
    let out_dir = dist_dir.join("maps").join(&map.id);
    fs::create_dir_all(&out_dir).map_err(|e| format!("mkdir {}: {e}", out_dir.display()))?;

    let tw = 36i32;
    let th = 18i32;
    let hw = tw / 2;
    let hh = th / 2;
    let pad_x = 64i32;
    let pad_top = 84i32;
    let pad_bot = 48i32;
    let img_w = ((map.width + map.height) as i32 * hw + pad_x * 2).max(256) as u32;
    let img_h = ((map.width + map.height) as i32 * hh + pad_top + pad_bot).max(200) as u32;
    let origin_x = map.height as i32 * hw + pad_x;
    let origin_y = pad_top;

    let iso_pos = |gx: usize, gy: usize| -> (i32, i32) {
        let sx = origin_x + (gx as i32 - gy as i32) * hw;
        let sy = origin_y + (gx as i32 + gy as i32) * hh;
        (sx, sy)
    };

    let mut preview = RgbaImage::new(img_w, img_h);
    preview.fill_vertical_gradient(hex_to_rgb("#161E31"), hex_to_rgb("#0B101C"), None);
    let mut collision = RgbaImage::new(img_w, img_h);
    collision.fill_vertical_gradient(hex_to_rgb("#131826"), hex_to_rgb("#090D16"), None);

    // 1. Draw isometric terrain diamonds & walkability collision diamonds
    for y in 0..map.height {
        for x in 0..map.width {
            let (cx, cy) = iso_pos(x, y);
            let ts = terrain_spec(map.tiles[y][x]);
            let checker = if (x + y) % 2 == 0 { 1.0 } else { 0.93 };
            let c_fill = to_rgba(hex_to_rgb(ts.color) * checker, 255);
            let c_edge = to_rgba(hex_to_rgb(ts.border), 255);
            draw_iso_diamond(&mut preview, cx, cy, hw, hh, c_fill, c_edge);

            let walk = map.walkable[y][x] != 0;
            let (w_fill, w_edge) = if walk {
                ([34, 197, 94, 230], [134, 239, 172, 255])
            } else {
                ([220, 38, 38, 230], [252, 165, 165, 255])
            };
            draw_iso_diamond(&mut collision, cx, cy, hw, hh, w_fill, w_edge);
            if !walk {
                draw_cross_mark(&mut collision, cx, cy, hw / 2 - 2, [255, 226, 226, 255]);
            }
        }
    }

    // 2. Load & composite placed XianForge 2.5D props sorted back-to-front by (x + y)!
    let mut prop_cache: BTreeMap<String, RgbaImage> = BTreeMap::new();
    let mut sorted_props = map.props.clone();
    sorted_props.sort_by_key(|p| (p.x + p.y, p.y, p.x));
    for p in &sorted_props {
        let (cx, cy) = iso_pos(p.x, p.y);
        if !prop_cache.contains_key(&p.asset_id) {
            let cand = dist_dir.join(&p.asset_id).join("preview.png");
            if let Ok(img) = RgbaImage::load_png(&cand) {
                prop_cache.insert(p.asset_id.clone(), img);
            }
        }
        if let Some(sp) = prop_cache.get(&p.asset_id) {
            let sz = ((54.0 * p.scale).round() as u32).clamp(24, 128);
            let scaled = sp.resize_smooth(sz, sz);
            preview.blit(&scaled, cx - (sz as i32) / 2, cy - (sz as i32) + hh / 2 + 4);
        } else {
            preview.fill_rect(cx - 6, cy - 12, 12, 12, [234, 179, 8, 255]);
        }
    }

    // 3. Draw Spawn / Portal / Guild Flag / Boss markers on BOTH preview and collision maps
    for mk in &map.markers {
        let (cx, cy) = iso_pos(mk.x, mk.y);
        let col = match mk.kind.as_str() {
            "spawn" => [250, 204, 21, 255],
            "portal" => [56, 189, 248, 255],
            "guild_flag" => [249, 115, 22, 255],
            "boss" => [244, 63, 94, 255],
            _ => [167, 139, 250, 255],
        };
        draw_iso_diamond(&mut preview, cx, cy, hw / 2 + 1, hh / 2 + 1, col, [255, 255, 255, 255]);
        draw_iso_diamond(&mut collision, cx, cy, hw / 2 + 2, hh / 2 + 2, col, [255, 255, 255, 255]);
    }

    preview.save_png(&out_dir.join("preview.png"))?;
    collision.save_png(&out_dir.join("collision.png"))?;

    // Write engine-ready `map.json` with terrain palette + connectivity telemetry
    let mut runtime = map.to_value();
    runtime.insert("map_id", Value::Str(map.id.clone()));
    runtime.insert("preview", Value::Str("preview.png".into()));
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

