//! REST API handlers for platform overview and asset CRUD lifecycle.

use std::collections::BTreeMap;
use std::fs;
use std::sync::{Arc, Mutex};

use crate::audio::discover_audio_blueprints;
use crate::builders::compile_blueprint;
use crate::core::blueprint::{
    category_subdir, discover_blueprints, dye_presets_value, load_blueprint, options_catalog,
    resolve_blueprint_path, resolve_inline_blueprint, save_blueprint, scaffold_blueprint,
    validate_blueprint,
};
use crate::core::data::{parse_json, parse_yaml, Value};
use crate::render::exporter::{build_asset_pack, generate_acceptance_report, BuildConfig};

use super::http::{dir_size_bytes, json_err, json_ok, HttpRequest};
use super::ConsoleState;

pub(super) fn api_overview(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let (assets_dir, dist_dir, uptime, recent_jobs, recent_logs) = {
        let st = state.lock().unwrap();
        (
            st.assets_dir.clone(),
            st.dist_dir.clone(),
            st.started_at.elapsed().as_secs(),
            st.jobs.iter().rev().take(8).map(|j| j.to_value()).collect::<Vec<_>>(),
            st.logs.iter().rev().take(20).map(|l| l.to_value()).collect::<Vec<_>>(),
        )
    };

    let catalog = discover_blueprints(&assets_dir);
    let mut by_cat: BTreeMap<String, i64> = BTreeMap::new();
    let mut built_count = 0i64;
    let mut total_tris = 0i64;
    let mut total_verts = 0i64;

    for (id, path) in &catalog {
        let target = path.to_string_lossy();
        if let Ok((bp, _)) = load_blueprint(&target, &assets_dir) {
            let cat = bp.get_str("category", "other");
            *by_cat.entry(cat).or_insert(0) += 1;
        }
        let atlas_p = dist_dir.join(id).join("atlas.json");
        if let Ok(text) = fs::read_to_string(&atlas_p) {
            built_count += 1;
            if let Ok(atlas) = parse_json(&text) {
                total_tris += atlas.get_path("stats.triangles").and_then(|v| v.as_i64()).unwrap_or(0);
                total_verts += atlas.get_path("stats.vertices").and_then(|v| v.as_i64()).unwrap_or(0);
            }
        }
    }

    let audio_catalog = discover_audio_blueprints(&assets_dir);
    let built_audio = audio_catalog
        .keys()
        .filter(|id| dist_dir.join("audio").join(id).join("audio.json").is_file())
        .count() as i64;
    let dist_bytes = dir_size_bytes(&dist_dir);
    let mut cat_map = Value::empty_map();
    for (k, v) in by_cat {
        cat_map.insert(k, Value::Int(v));
    }

    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("engine", Value::Str("XianForge Pure Rust Engine 2.0".into()));
    out.insert("backend_language", Value::Str("Rust (Zero Python)".into()));
    out.insert("rayon_threads", Value::Int(rayon::current_num_threads() as i64));
    out.insert("uptime_secs", Value::Int(uptime as i64));
    out.insert("total_blueprints", Value::Int(catalog.len() as i64));
    out.insert("built_assets", Value::Int(built_count));
    out.insert("total_audio", Value::Int(audio_catalog.len() as i64));
    out.insert("built_audio", Value::Int(built_audio));
    out.insert("total_triangles", Value::Int(total_tris));
    out.insert("total_vertices", Value::Int(total_verts));
    out.insert("dist_size_mb", Value::Float(((dist_bytes as f64 / (1024.0 * 1024.0)) * 100.0).round() / 100.0));
    out.insert("has_showcase", Value::Bool(dist_dir.join("starter_pack_showcase.png").exists()));
    out.insert("by_category", cat_map);
    out.insert("dye_presets", dye_presets_value());
    out.insert("options", options_catalog());
    out.insert("recent_jobs", Value::Seq(recent_jobs));
    out.insert("recent_logs", Value::Seq(recent_logs));
    json_ok(out)
}

pub(super) fn api_list_assets(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    let catalog = discover_blueprints(&assets_dir);
    let mut items = Vec::with_capacity(catalog.len());
    for (id, path) in &catalog {
        let target = path.to_string_lossy();
        if let Ok((bp, _)) = load_blueprint(&target, &assets_dir) {
            let mut row = Value::empty_map();
            row.insert("id", Value::Str(id.clone()));
            row.insert("name", Value::Str(bp.get_str("name", id)));
            let cat = bp.get_str("category", "item");
            row.insert("category", Value::Str(cat.clone()));
            if cat == "item" {
                let ic = bp.get_str("item_category", "");
                let isc = bp.get_str("item_sub_category", "");
                let bound_ids: Vec<Value> = bp
                    .get("bound_item_def_ids")
                    .and_then(|v| v.as_seq())
                    .map(|s| s.to_vec())
                    .unwrap_or_default();
                let bound_cnt = bound_ids.len() as i64;
                row.insert("item_category", Value::Str(ic.clone()));
                row.insert("item_sub_category", Value::Str(isc.clone()));
                row.insert("bound_item_def_ids", Value::Seq(bound_ids));
                row.insert("bound_item_count", Value::Int(bound_cnt));
                row.insert("unbound_warning", Value::Bool(ic.is_empty() || isc.is_empty()));
            }
            row.insert("description", Value::Str(bp.get_str("description", "")));
            row.insert("dye_preset", Value::Str(bp.get_str("dye_preset", "")));
            row.insert("path", Value::Str(path.to_string_lossy().into_owned()));

            let out_dir = dist_dir.join(id);
            let built = out_dir.join("atlas.json").exists();
            row.insert("built", Value::Bool(built));
            if built {
                row.insert("preview_gif", Value::Str(format!("/dist/{id}/preview_idle.gif")));
                row.insert("preview_png", Value::Str(format!("/dist/{id}/preview.png")));
                row.insert("atlas_url", Value::Str(format!("/dist/{id}/atlas.json")));
                if out_dir.join("portrait_256.png").exists() {
                    row.insert("portrait_url", Value::Str(format!("/dist/{id}/portrait_256.png")));
                }
                if out_dir.join("icon_128.png").exists() {
                    row.insert("icon_url", Value::Str(format!("/dist/{id}/icon_128.png")));
                }
                if out_dir.join("turnaround_sheet.png").exists() {
                    row.insert("turnaround_url", Value::Str(format!("/dist/{id}/turnaround_sheet.png")));
                }
                if out_dir.join("anim_contact_sheet.png").exists() {
                    row.insert("contact_url", Value::Str(format!("/dist/{id}/anim_contact_sheet.png")));
                }
                if out_dir.join(format!("{id}.glb")).exists() {
                    row.insert("glb_url", Value::Str(format!("/dist/{id}/{id}.glb")));
                }
                if let Ok(text) = fs::read_to_string(out_dir.join("atlas.json")) {
                    if let Ok(atlas) = parse_json(&text) {
                        if let Some(st) = atlas.get("stats") {
                            row.insert("stats", st.clone());
                        }
                        if let Some(an) = atlas.get("animations") {
                            row.insert("animations", an.clone());
                        }
                        if let Some(fs_list) = atlas.get("files") {
                            row.insert("files", fs_list.clone());
                        }
                    }
                }
            }
            items.push(row);
        }
    }
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("assets", Value::Seq(items));
    json_ok(out)
}

pub(super) fn api_get_asset(id: &str, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    let path = match resolve_blueprint_path(id, &assets_dir) {
        Ok(p) => p,
        Err(e) => return json_err(404, e),
    };
    let raw_yaml = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => return json_err(500, e.to_string()),
    };
    let (bp, _) = match load_blueprint(id, &assets_dir) {
        Ok(v) => v,
        Err(e) => return json_err(400, e),
    };
    let model = match compile_blueprint(&bp) {
        Ok(m) => m,
        Err(e) => return json_err(400, e),
    };

    let out_dir = dist_dir.join(id);
    let mut files = Vec::new();
    if let Ok(rd) = fs::read_dir(&out_dir) {
        let mut names: Vec<String> = rd.flatten().filter_map(|e| e.file_name().into_string().ok()).collect();
        names.sort();
        for n in names {
            files.push(Value::Str(n));
        }
    }

    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("id", Value::Str(id.to_string()));
    out.insert("path", Value::Str(path.to_string_lossy().into_owned()));
    out.insert("yaml", Value::Str(raw_yaml));
    out.insert("blueprint", bp);
    out.insert("ir", model.to_ir_value());
    out.insert("dist_files", Value::Seq(files));
    json_ok(out)
}

pub(super) fn api_save_asset(id: &str, req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = match parse_json(&body_str) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("Invalid JSON: {e}")),
    };
    let yaml_text = payload.get_str("yaml", "");
    let raw = match parse_yaml(&yaml_text) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("YAML parse error: {e}")),
    };
    let assets_dir = state.lock().unwrap().assets_dir.clone();
    let resolved = match resolve_inline_blueprint(&raw, &assets_dir) {
        Ok(v) => v,
        Err(e) => return json_err(400, e),
    };
    let errs = validate_blueprint(&resolved);
    if !errs.is_empty() {
        return json_err(400, errs.join("; "));
    }
    let model = match compile_blueprint(&resolved) {
        Ok(m) => m,
        Err(e) => return json_err(400, e),
    };
    let dest = resolve_blueprint_path(id, &assets_dir).unwrap_or_else(|_| {
        let cat = resolved.get_str("category", "custom");
        assets_dir.join(category_subdir(&cat)).join(format!("{id}.yaml"))
    });
    if let Err(e) = fs::write(&dest, &yaml_text) {
        return json_err(500, format!("Save failed: {e}"));
    }
    state.lock().unwrap().log("INFO", "assets", format!("Saved blueprint '{id}' -> {}", dest.display()));

    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("path", Value::Str(dest.to_string_lossy().into_owned()));
    out.insert("ir", model.to_ir_value());
    json_ok(out)
}

pub(super) fn api_create_asset(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = match parse_json(&body_str) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("Invalid JSON: {e}")),
    };
    let id = payload.get_str("id", "").trim().to_string();
    let name = payload.get_str("name", &id);
    let category = payload.get_str("category", "character").to_lowercase();
    let template = payload.get("template").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
    let dye = payload.get("dye").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
    let build_now = payload.get_bool("build_now", true);

    let bp = match scaffold_blueprint(&category, &id, &name, template, dye) {
        Ok(v) => v,
        Err(e) => return json_err(400, e),
    };
    let errs = validate_blueprint(&bp);
    if !errs.is_empty() {
        return json_err(400, errs.join("; "));
    }

    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    let dest = assets_dir.join(category_subdir(&category)).join(format!("{id}.yaml"));
    if let Err(e) = save_blueprint(&bp, &dest) {
        return json_err(500, e);
    }

    let resolved = match resolve_inline_blueprint(&bp, &assets_dir) {
        Ok(v) => v,
        Err(e) => return json_err(400, e),
    };
    let model = match compile_blueprint(&resolved) {
        Ok(m) => m,
        Err(e) => return json_err(400, e),
    };

    let mut rep_val = Value::Null;
    if build_now {
        if let Ok(rep) = build_asset_pack(&model, &dist_dir, &BuildConfig::default()) {
            let _ = generate_acceptance_report(&dist_dir);
            rep_val = rep.to_value();
        }
    }
    state.lock().unwrap().log("INFO", "assets", format!("Created new {category} asset '{id}' ({name})"));

    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("id", Value::Str(id));
    out.insert("path", Value::Str(dest.to_string_lossy().into_owned()));
    out.insert("yaml", Value::Str(bp.to_yaml()));
    out.insert("ir", model.to_ir_value());
    out.insert("build_report", rep_val);
    json_ok(out)
}

pub(super) fn api_clone_asset(src_id: &str, req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = parse_json(&body_str).unwrap_or_else(|_| Value::empty_map());
    let new_id = payload.get_str("id", &format!("{src_id}_copy"));
    let new_name = payload.get_str("name", "");
    let dye = payload.get("dye").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(|s| s.to_string());
    let build_now = payload.get_bool("build_now", true);

    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    let (mut bp, _) = match load_blueprint(src_id, &assets_dir) {
        Ok(v) => v,
        Err(e) => return json_err(404, e),
    };
    let cat = bp.get_str("category", "character");
    bp.insert("id", Value::Str(new_id.clone()));
    if !new_name.is_empty() {
        bp.insert("name", Value::Str(new_name));
    }
    if let Some(d) = dye {
        bp.insert("dye_preset", Value::Str(d));
        if let Some(Value::Map(pal)) = bp.get_mut("palette") {
            pal.retain(|(k, _)| !matches!(k.as_str(), "primary" | "secondary" | "accent" | "ribbon" | "boots" | "weapon_glow"));
        }
    }
    let errs = validate_blueprint(&bp);
    if !errs.is_empty() {
        return json_err(400, errs.join("; "));
    }
    let dest = assets_dir.join(category_subdir(&cat)).join(format!("{new_id}.yaml"));
    if let Err(e) = save_blueprint(&bp, &dest) {
        return json_err(500, e);
    }
    let resolved = resolve_inline_blueprint(&bp, &assets_dir).unwrap_or(bp.clone());
    let model = match compile_blueprint(&resolved) {
        Ok(m) => m,
        Err(e) => return json_err(400, e),
    };
    if build_now {
        let _ = build_asset_pack(&model, &dist_dir, &BuildConfig::default());
        let _ = generate_acceptance_report(&dist_dir);
    }
    state.lock().unwrap().log("INFO", "assets", format!("Cloned '{src_id}' -> '{new_id}'"));

    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("id", Value::Str(new_id));
    out.insert("ir", model.to_ir_value());
    json_ok(out)
}

pub(super) fn api_delete_asset(id: &str, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    let path = match resolve_blueprint_path(id, &assets_dir) {
        Ok(p) => p,
        Err(e) => return json_err(404, e),
    };
    if let Err(e) = fs::remove_file(&path) {
        return json_err(500, format!("Delete failed: {e}"));
    }
    let out_dir = dist_dir.join(id);
    if out_dir.is_dir() {
        let _ = fs::remove_dir_all(&out_dir);
    }
    let _ = generate_acceptance_report(&dist_dir);
    state.lock().unwrap().log("WARN", "assets", format!("Deleted blueprint '{id}'"));

    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("deleted", Value::Str(id.to_string()));
    json_ok(out)
}
