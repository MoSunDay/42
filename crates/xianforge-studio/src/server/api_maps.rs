//! REST API handlers for 2.5D tile maps, walkability connectivity, and pathfinding.

use std::fs;
use std::sync::{Arc, Mutex};

use crate::core::data::{parse_json, Value};
use crate::maps::{
    analyze_map_connectivity, build_all_maps, build_map_asset, discover_maps, find_walkable_path,
    load_map, resolve_map_path, save_map, scaffold_map, terrain_palette_value, MapData,
};
use crate::render::manifest::generate_assets_manifest;

use super::http::{json_err, json_ok, HttpRequest};
use super::{now_unix, ConsoleState};

pub(super) fn api_list_maps(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    let catalog = discover_maps(&assets_dir);
    let mut items = Vec::with_capacity(catalog.len());
    for (id, path) in &catalog {
        let target = path.to_string_lossy();
        if let Ok((m, _)) = load_map(&target, &assets_dir) {
            let conn = analyze_map_connectivity(&m);
            let built = dist_dir.join("maps").join(id).join("map.json").is_file();
            let mut row = Value::empty_map();
            row.insert("id", Value::Str(id.clone()));
            row.insert("name", Value::Str(m.name));
            row.insert("zone_type", Value::Str(m.zone_type));
            row.insert("bgm", Value::Str(m.bgm));
            row.insert("width", Value::Int(m.width as i64));
            row.insert("height", Value::Int(m.height as i64));
            row.insert("walkable_cells", Value::Int(conn.walkable_cells as i64));
            row.insert("blocked_cells", Value::Int(conn.blocked_cells as i64));
            row.insert("props_count", Value::Int(m.props.len() as i64));
            row.insert("markers_count", Value::Int(m.markers.len() as i64));
            row.insert("built", Value::Bool(built));
            row.insert("preview_url", Value::Str(format!("/dist/maps/{id}/preview.png")));
            row.insert("collision_url", Value::Str(format!("/dist/maps/{id}/collision.png")));
            row.insert("path", Value::Str(path.to_string_lossy().into_owned()));
            items.push(row);
        }
    }
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("maps", Value::Seq(items));
    out.insert("terrains", terrain_palette_value());
    json_ok(out)
}

pub(super) fn api_get_map(id: &str, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let assets_dir = state.lock().unwrap().assets_dir.clone();
    let (m, _) = match load_map(id, &assets_dir) {
        Ok(v) => v,
        Err(e) => return json_err(404, e),
    };
    let conn = analyze_map_connectivity(&m);
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("id", Value::Str(id.to_string()));
    out.insert("map", m.to_value());
    out.insert("connectivity", conn.to_value());
    out.insert("terrains", terrain_palette_value());
    out.insert("preview_url", Value::Str(format!("/dist/maps/{id}/preview.png")));
    out.insert("collision_url", Value::Str(format!("/dist/maps/{id}/collision.png")));
    json_ok(out)
}

pub(super) fn api_create_map(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = match parse_json(&body_str) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("Invalid JSON: {e}")),
    };
    let id = payload.get_str("id", "");
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return json_err(400, "Invalid map id (use letters, digits, '_' or '-')");
    }
    let name = payload.get_str("name", &id);
    let width = payload.get_i64("width", 22) as usize;
    let height = payload.get_i64("height", 16) as usize;
    let zone = payload.get_str("zone_type", "safe");
    let tile = payload.get_i64("base_tile", 1).clamp(0, 7) as u8;
    let bgm = payload.get_str("bgm", "bgm_changan_city");

    let m = scaffold_map(&id, &name, width, height, &zone, tile, &bgm);
    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    if let Err(e) = save_map(&m, &assets_dir) {
        return json_err(500, e);
    }
    let rep = match build_map_asset(&m, &dist_dir) {
        Ok(r) => r,
        Err(e) => return json_err(500, e),
    };
    state.lock().unwrap().log("INFO", "map", format!("Created & built map '{id}' ({}x{})", m.width, m.height));
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("id", Value::Str(id));
    out.insert("map", m.to_value());
    out.insert("report", rep.to_value());
    json_ok(out)
}

pub(super) fn api_save_map(id: &str, req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = match parse_json(&body_str) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("Invalid JSON: {e}")),
    };
    let map_val = payload.get("map").cloned().unwrap_or(payload);
    let mut m = match MapData::from_value(&map_val) {
        Ok(v) => v,
        Err(e) => return json_err(400, e),
    };
    if !id.is_empty() {
        m.id = id.to_string();
    }
    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    if let Err(e) = save_map(&m, &assets_dir) {
        return json_err(500, e);
    }
    let rep = match build_map_asset(&m, &dist_dir) {
        Ok(r) => r,
        Err(e) => return json_err(500, e),
    };
    state.lock().unwrap().log("INFO", "map", format!("Saved & built map '{}' ({}x{}, walkable={}, blocked={}, {}ms)", m.id, m.width, m.height, rep.walkable_cells, rep.blocked_cells, rep.duration_ms));
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("id", Value::Str(m.id.clone()));
    out.insert("map", m.to_value());
    out.insert("report", rep.to_value());
    out.insert("connectivity", rep.connectivity.to_value());
    out.insert("preview_url", Value::Str(format!("/dist/maps/{}/preview.png?t={}", m.id, now_unix())));
    out.insert("collision_url", Value::Str(format!("/dist/maps/{}/collision.png?t={}", m.id, now_unix())));
    json_ok(out)
}

pub(super) fn api_batch_maps(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    match build_all_maps(&assets_dir, &dist_dir) {
        Ok(reps) => {
            state.lock().unwrap().log("INFO", "map", format!("Batch built {} 2.5D tile maps", reps.len()));
            let mut out = Value::empty_map();
            out.insert("ok", Value::Bool(true));
            out.insert("count", Value::Int(reps.len() as i64));
            out.insert("reports", Value::Seq(reps.iter().map(|r| r.to_value()).collect()));
            json_ok(out)
        }
        Err(e) => json_err(500, e),
    }
}

pub(super) fn api_delete_map(id: &str, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    let Ok(p) = resolve_map_path(id, &assets_dir) else {
        return json_err(404, format!("Map '{id}' not found"));
    };
    let _ = fs::remove_file(&p);
    let _ = fs::remove_dir_all(dist_dir.join("maps").join(id));
    let _ = generate_assets_manifest(&dist_dir);
    state.lock().unwrap().log("INFO", "map", format!("Deleted map '{id}'"));
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    json_ok(out)
}

pub(super) fn api_test_map_path(req: &HttpRequest) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = match parse_json(&body_str) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("Invalid JSON: {e}")),
    };
    let Some(mv) = payload.get("map") else {
        return json_err(400, "Missing 'map'");
    };
    let m = match MapData::from_value(mv) {
        Ok(v) => v,
        Err(e) => return json_err(400, e),
    };
    let sx = payload.get_path("start.0").and_then(|v| v.as_i64()).unwrap_or(0) as usize;
    let sy = payload.get_path("start.1").and_then(|v| v.as_i64()).unwrap_or(0) as usize;
    let gx = payload.get_path("goal.0").and_then(|v| v.as_i64()).unwrap_or(0) as usize;
    let gy = payload.get_path("goal.1").and_then(|v| v.as_i64()).unwrap_or(0) as usize;
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    if let Some(pts) = find_walkable_path(&m, (sx, sy), (gx, gy)) {
        out.insert("reachable", Value::Bool(true));
        out.insert("steps", Value::Int(pts.len() as i64));
        out.insert(
            "path",
            Value::Seq(pts.into_iter().map(|(x, y)| Value::Seq(vec![Value::Int(x as i64), Value::Int(y as i64)])).collect()),
        );
    } else {
        out.insert("reachable", Value::Bool(false));
        out.insert("steps", Value::Int(0));
        out.insert("path", Value::Seq(Vec::new()));
    }
    json_ok(out)
}
