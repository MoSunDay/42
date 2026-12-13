//! REST API handlers for XianForge Studio's「物品资产工坊」(Item Asset Workshop).
//!
//! Endpoints:
//! - `GET  /api/items/catalog`      — 10-category × sub-category tree + 210 items + 81 blueprints sync view
//! - `GET  /api/items/manifest`     — downloadable structured JSON binding manifest
//! - `POST /api/items/check`        — bidirectional ItemCatalog <-> assets/items/*.yaml audit
//! - `POST /api/items/scaffold`     — one-click scaffold new item YAML blueprint from `ItemDefId`
//! - `POST /api/items/preview-icon` — live 2x SSAA Tiangan 5-tier frame + badge overlaid PNG preview

use std::sync::{Arc, Mutex};

use crate::core::data::{parse_json, Value};
use crate::render::item_icon_preview::render_item_grade_preview_png;
use crate::render::item_scaffold::scaffold_item_from_def_id;
use crate::render::item_workshop::{build_item_workshop_catalog, check_item_bindings};

use super::http::{json_err, json_ok, HttpRequest};
use super::ConsoleState;

pub(super) fn api_items_catalog(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    match build_item_workshop_catalog(&assets_dir, &dist_dir) {
        Ok(val) => json_ok(val),
        Err(e) => json_err(500, e),
    }
}

pub(super) fn api_items_manifest(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    match build_item_workshop_catalog(&assets_dir, &dist_dir) {
        Ok(mut val) => {
            val.insert("schema", Value::Str("xianforge.item_workshop_manifest.v1".into()));
            (200, "application/json; charset=utf-8", val.to_json_pretty().into_bytes())
        }
        Err(e) => json_err(500, e),
    }
}

pub(super) fn api_items_check(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let assets_dir = state.lock().unwrap().assets_dir.clone();
    match check_item_bindings(&assets_dir) {
        Ok(rep) => {
            let mut out = Value::empty_map();
            out.insert("ok", Value::Bool(rep.ok()));
            out.insert("total_items", Value::Int(rep.total_items as i64));
            out.insert("total_blueprints", Value::Int(rep.total_blueprints as i64));
            out.insert("covered_items", Value::Int(rep.covered_items as i64));
            out.insert("missing_blueprints", Value::Seq(rep.missing_blueprints.into_iter().map(Value::Str).collect()));
            out.insert("orphan_blueprints", Value::Seq(rep.orphan_blueprints.into_iter().map(Value::Str).collect()));
            out.insert("out_of_sync", Value::Seq(rep.out_of_sync.into_iter().map(Value::Str).collect()));
            out.insert("errors", Value::Seq(rep.errors.into_iter().map(Value::Str).collect()));
            json_ok(out)
        }
        Err(e) => json_err(500, e),
    }
}

pub(super) fn api_items_scaffold(
    req: &HttpRequest,
    state: &Arc<Mutex<ConsoleState>>,
) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = match parse_json(&body_str) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("Invalid JSON body: {e}")),
    };
    let item_def_id = payload.get_str("item_def_id", "");
    let asset_id = payload.get("asset_id").and_then(|v| v.as_str());
    let item_type = payload.get("item_type").and_then(|v| v.as_str());
    let name = payload.get("name").and_then(|v| v.as_str());
    let cat = payload.get("item_category").and_then(|v| v.as_str());
    let sub = payload.get("item_sub_category").and_then(|v| v.as_str());
    let overwrite = payload.get_bool("overwrite", false);
    let dry_run = payload.get_bool("dry_run", false);

    let assets_dir = state.lock().unwrap().assets_dir.clone();
    match scaffold_item_from_def_id(
        &assets_dir,
        &item_def_id,
        asset_id,
        item_type,
        name,
        cat,
        sub,
        overwrite,
        dry_run,
    ) {
        Ok((id, path, yaml, model)) => {
            if !dry_run {
                state.lock().unwrap().log(
                    "INFO",
                    "items",
                    format!("Scaffolded item blueprint '{id}' for ItemDefId '{item_def_id}'"),
                );
            }
            let mut out = Value::empty_map();
            out.insert("ok", Value::Bool(true));
            out.insert("id", Value::Str(id));
            out.insert("item_def_id", Value::Str(item_def_id));
            out.insert("path", Value::Str(path.to_string_lossy().into_owned()));
            out.insert("yaml", Value::Str(yaml));
            out.insert("ir", model.to_ir_value());
            out.insert("stats", model.stats_value());
            out.insert("dry_run", Value::Bool(dry_run));
            json_ok(out)
        }
        Err(e) => json_err(400, e),
    }
}

pub(super) fn api_items_preview_icon(
    req: &HttpRequest,
    state: &Arc<Mutex<ConsoleState>>,
) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = match parse_json(&body_str) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("Invalid JSON body: {e}")),
    };
    let target = payload
        .get("item_def_id")
        .and_then(|v| v.as_str())
        .or_else(|| payload.get("asset_id").and_then(|v| v.as_str()))
        .unwrap_or("");
    if target.is_empty() {
        return json_err(400, "item_def_id or asset_id is required");
    }
    let grade = payload.get("grade").and_then(|v| v.as_str());
    let gem_level = payload.get("gem_level").and_then(|v| v.as_i64()).map(|n| n.clamp(1, 10) as u8);
    let bound = payload.get("bound").and_then(|v| v.as_bool());
    let burn_active = payload.get_bool("burn_active", false);
    let size = payload.get_i64("size", 128).clamp(64, 256) as u32;

    let assets_dir = state.lock().unwrap().assets_dir.clone();
    match render_item_grade_preview_png(&assets_dir, target, grade, gem_level, bound, burn_active, size) {
        Ok(png) => (200, "image/png", png),
        Err(e) => json_err(400, e),
    }
}
