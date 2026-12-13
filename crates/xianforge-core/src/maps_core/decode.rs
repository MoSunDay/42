//! `MapData::from_value` v1/v2 map decoding.

use crate::core::data::Value;

use super::atmosphere::MapAtmosphere;
use super::model::{MapData, MapDecal, MapMarker, MapProp, MapRegion};
use super::terrain::terrain_spec;
use super::{MAP_SCHEMA_VERSION, MAX_ELEVATION_LEVEL, MAX_TERRAIN_ID};

fn default_elevation_for_tile(tile_id: u8) -> u8 {
    match tile_id {
        0 => 0,
        6 | 14 => 0,
        7 => 2,
        _ => 1,
    }
}

impl MapData {
    pub fn from_value(v: &Value) -> Result<Self, String> {
        let id = v.get_str("id", "");
        if id.is_empty() {
            return Err("Map missing 'id'".into());
        }
        let schema_version = (v.get_i64("schema_version", 1) as u8).clamp(1, MAP_SCHEMA_VERSION);
        let name = v.get_str("name", &id);
        let zone_type = v.get_str("zone_type", "safe");
        let bgm = v.get_str("bgm", "bgm_changan_city");
        let description = v.get_str("description", "");
        let width = (v.get_i64("width", 20) as usize).clamp(4, 128);
        let height = (v.get_i64("height", 16) as usize).clamp(4, 128);
        let tile_w = (v.get_i64("tile_w", 64) as u32).clamp(16, 256);
        let tile_h = (v.get_i64("tile_h", 32) as u32).clamp(8, 128);

        let parse_grid_row = |row: &Value, width: usize, max_val: u8, default_val: u8| -> Vec<u8> {
            let mut out = vec![default_val; width];
            if let Some(s) = row.as_str() {
                for (x, ch) in s.chars().take(width).enumerate() {
                    if let Some(d) = ch.to_digit(16) {
                        out[x] = (d as u8).min(max_val);
                    }
                }
            } else if let Some(cols) = row.as_seq() {
                for (x, cell) in cols.iter().take(width).enumerate() {
                    let val = if let Some(b) = cell.as_bool() {
                        if b { 1 } else { 0 }
                    } else {
                        cell.as_i64().unwrap_or(default_val as i64).clamp(0, max_val as i64) as u8
                    };
                    out[x] = val;
                }
            }
            out
        };

        let mut tiles = vec![vec![1u8; width]; height];
        if let Some(rows) = v.get("tiles").and_then(|x| x.as_seq()) {
            for (y, row) in rows.iter().take(height).enumerate() {
                tiles[y] = parse_grid_row(row, width, MAX_TERRAIN_ID, 1);
            }
        }

        let mut elevation = vec![vec![1u8; width]; height];
        if let Some(rows) = v.get("elevation").and_then(|x| x.as_seq()) {
            for (y, row) in rows.iter().take(height).enumerate() {
                elevation[y] = parse_grid_row(row, width, MAX_ELEVATION_LEVEL, 1);
            }
        } else {
            for y in 0..height {
                for x in 0..width {
                    elevation[y][x] = default_elevation_for_tile(tiles[y][x]);
                }
            }
        }

        let mut walkable = vec![vec![1u8; width]; height];
        if let Some(rows) = v.get("walkable").and_then(|x| x.as_seq()) {
            for (y, row) in rows.iter().take(height).enumerate() {
                walkable[y] = parse_grid_row(row, width, 1, 0);
            }
        } else {
            for y in 0..height {
                for x in 0..width {
                    walkable[y][x] = terrain_spec(tiles[y][x]).default_walkable;
                }
            }
        }

        let atmosphere = v
            .get("atmosphere")
            .map(|a| MapAtmosphere::from_value(a, &id, &zone_type))
            .unwrap_or_else(|| MapAtmosphere::default_for_map(&id, &zone_type));

        let mut decals = Vec::new();
        if let Some(dseq) = v.get("decals").and_then(|x| x.as_seq()) {
            for d in dseq {
                let kind = d.get_str("kind", "");
                if kind.is_empty() {
                    continue;
                }
                decals.push(MapDecal {
                    x: d.get_f32("x", 0.0).clamp(0.0, width as f32),
                    y: d.get_f32("y", 0.0).clamp(0.0, height as f32),
                    kind,
                    radius: d.get_f32("radius", 1.5).clamp(0.3, 16.0),
                    yaw_deg: d.get_f32("yaw_deg", 0.0),
                    color: d.get_str("color", "#E8BC58"),
                    alpha: d.get_f32("alpha", 0.72).clamp(0.05, 1.0),
                });
            }
        }

        let mut regions = Vec::new();
        if let Some(rseq) = v.get("regions").and_then(|x| x.as_seq()) {
            for r in rseq {
                let rname = r.get_str("name", "");
                if rname.is_empty() {
                    continue;
                }
                let rx = (r.get_i64("x", 0).max(0) as usize).min(width.saturating_sub(1));
                let ry = (r.get_i64("y", 0).max(0) as usize).min(height.saturating_sub(1));
                let rw = (r.get_i64("w", 4).max(1) as usize).min(width.saturating_sub(rx).max(1));
                let rh = (r.get_i64("h", 4).max(1) as usize).min(height.saturating_sub(ry).max(1));
                regions.push(MapRegion {
                    name: rname,
                    x: rx,
                    y: ry,
                    w: rw,
                    h: rh,
                    kind: r.get_str("kind", "scenic"),
                });
            }
        }

        let mut props = Vec::new();
        if let Some(pseq) = v.get("props").and_then(|x| x.as_seq()) {
            for p in pseq {
                let x = p.get_i64("x", 0).max(0) as usize;
                let y = p.get_i64("y", 0).max(0) as usize;
                let asset_id = p.get_str("asset_id", "");
                if !asset_id.is_empty() && x < width && y < height {
                    let fp = p
                        .get("footprint")
                        .and_then(|f| f.as_seq())
                        .filter(|s| s.len() >= 2)
                        .map(|s| [
                            s[0].as_i64().unwrap_or(1).clamp(1, 9) as u8,
                            s[1].as_i64().unwrap_or(1).clamp(1, 9) as u8,
                        ])
                        .unwrap_or([1, 1]);
                    props.push(MapProp {
                        x,
                        y,
                        asset_id,
                        blocks: p.get_bool("blocks", true),
                        scale: p.get_f32("scale", 1.0).clamp(0.3, 3.5),
                        label: p.get_str("label", ""),
                        yaw_deg: p.get_f32("yaw_deg", 0.0),
                        offset_x: p.get_f32("offset_x", 0.0).clamp(-0.5, 0.5),
                        offset_y: p.get_f32("offset_y", 0.0).clamp(-0.5, 0.5),
                        elevation_offset: p.get_f32("elevation_offset", 0.0).clamp(-2.0, 4.0),
                        footprint: fp,
                        tint: p.get_str("tint", ""),
                        layer: p.get_str("layer", "structure"),
                    });
                }
            }
        }

        let mut markers = Vec::new();
        if let Some(mseq) = v.get("markers").and_then(|x| x.as_seq()) {
            for mk in mseq {
                let x = mk.get_i64("x", 0).max(0) as usize;
                let y = mk.get_i64("y", 0).max(0) as usize;
                if x < width && y < height {
                    let target_x = mk
                        .get("target_x")
                        .and_then(|v| v.as_i64())
                        .and_then(|n| if n >= 0 { Some(n as usize) } else { None });
                    let target_y = mk
                        .get("target_y")
                        .and_then(|v| v.as_i64())
                        .and_then(|n| if n >= 0 { Some(n as usize) } else { None });
                    markers.push(MapMarker {
                        x,
                        y,
                        kind: mk.get_str("kind", "spawn"),
                        label: mk.get_str("label", ""),
                        target_map: mk.get_str("target_map", ""),
                        target_x,
                        target_y,
                        npc_role: mk.get_str("npc_role", ""),
                        radius: mk.get_i64("radius", 1).clamp(1, 6) as u8,
                    });
                }
            }
        }

        Ok(Self {
            schema_version,
            id,
            name,
            zone_type,
            bgm,
            description,
            width,
            height,
            tile_w,
            tile_h,
            tiles,
            elevation,
            walkable,
            atmosphere,
            decals,
            regions,
            props,
            markers,
        })
    }
}
