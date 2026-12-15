//! HTTP request router for static frontend SSR/assets, dist files, and REST API endpoints.

use std::sync::{Arc, Mutex};

use crate::audio::discover_audio_blueprints;
use crate::maps::discover_maps;
use crate::render::exporter::generate_acceptance_report;

use super::api_assets::{
    api_clone_asset, api_create_asset, api_delete_asset, api_get_asset, api_list_assets,
    api_overview, api_save_asset,
};
use super::api_assets_edit::{
    api_compile_inline, api_dye_asset, api_import_external_mesh, api_mutate_inline,
};
use super::api_audio::{
    api_audio_wav, api_audition_instrument_note, api_batch_audio, api_create_audio,
    api_delete_audio, api_get_audio, api_list_audio, api_render_audio_inline, api_save_audio,
};
use super::api_items::{
    api_items_catalog, api_items_check, api_items_manifest, api_items_preview_icon,
    api_items_scaffold,
};
use super::api_maps::{
    api_batch_maps, api_create_map, api_delete_map, api_get_map, api_list_maps, api_save_map,
    api_test_map_path,
};
use super::api_ops::{
    api_graph_inspect, api_hot_reload_poll, api_preview_biomes, api_preview_wysiwyg,
    api_audit, api_build_asset, api_exec_cui, api_export_pack, api_jobs, api_logs, api_manifest,
    api_rebuild_report, api_start_batch, api_ui_build, api_validate_all, api_vfx_actors,
    api_vfx_export_icons, api_vfx_icon, api_vfx_skills, api_vfx_tune,
};
use super::api_paperdoll::{api_paperdoll_catalog, api_paperdoll_compose, api_paperdoll_render};
use super::http::{expand_html_includes, json_err, serve_file, serve_safe_subpath, HttpRequest};
use super::ConsoleState;

fn serve_console_index(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let web_dir = state.lock().unwrap().web_dir.clone();
    let mut resp = serve_file(&web_dir.join("index.html"));
    if resp.0 == 200 {
        if let Ok(raw_html) = String::from_utf8(resp.2.clone()) {
            let mut html = expand_html_includes(&web_dir, &raw_html);
            let (_, _, ov_bytes) = api_overview(state);
            let (_, _, al_bytes) = api_list_assets(state);
            let (_, _, aud_bytes) = api_list_audio(state);
            let (_, _, maps_bytes) = api_list_maps(state);
            let (_, _, items_bytes) = api_items_catalog(state);
            let ov_s = String::from_utf8_lossy(&ov_bytes);
            let al_s = String::from_utf8_lossy(&al_bytes);
            let aud_s = String::from_utf8_lossy(&aud_bytes);
            let maps_s = String::from_utf8_lossy(&maps_bytes);
            let items_s = String::from_utf8_lossy(&items_bytes);
            // Also include first audio & first map detail for 0ms SSR hydration
            let (first_aud_s, first_map_s) = {
                let assets_dir = state.lock().unwrap().assets_dir.clone();
                let fa = if let Some(first_id) = discover_audio_blueprints(&assets_dir).keys().next().cloned() {
                    let (_, _, b) = api_get_audio(&first_id, state);
                    String::from_utf8_lossy(&b).into_owned()
                } else {
                    "null".into()
                };
                let fm = if let Some(first_mid) = discover_maps(&assets_dir).keys().next().cloned() {
                    let (_, _, b) = api_get_map(&first_mid, state);
                    String::from_utf8_lossy(&b).into_owned()
                } else {
                    "null".into()
                };
                (fa, fm)
            };
            let boot = format!(
                "<script>window.__XIANFORGE_BOOT__={{overview:{ov_s},assets:{al_s},items_catalog:{items_s},audio:{aud_s},audio_first:{first_aud_s},maps:{maps_s},map_first:{first_map_s}}};</script>\n</head>"
            );
            html = html.replacen("</head>", &boot, 1);
            resp.2 = html.into_bytes();
        }
    }
    resp
}

pub fn route_request(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    if req.method == "OPTIONS" {
        return (204, "text/plain", Vec::new());
    }

    let path = req.path.as_str();
    let _ = &req.query;

    // 1. Static Frontend & Dist Routes
    if req.method == "GET" || req.method == "HEAD" {
        if path == "/" || path == "/index.html" || path == "/studio" || path == "/console" {
            return serve_console_index(state);
        }
        if path == "/report" || path == "/acceptance_report.html" || path == "/gallery.html" {
            let dist_dir = state.lock().unwrap().dist_dir.clone();
            let p = dist_dir.join("acceptance_report.html");
            if !p.exists() {
                let _ = generate_acceptance_report(&dist_dir);
            }
            return serve_file(&p);
        }
        if let Some(rel) = path.strip_prefix("/web/") {
            let web_dir = state.lock().unwrap().web_dir.clone();
            return serve_safe_subpath(&web_dir, rel);
        }
        if let Some(rel) = path.strip_prefix("/dist/") {
            let dist_dir = state.lock().unwrap().dist_dir.clone();
            return serve_safe_subpath(&dist_dir, rel);
        }
    }

    // 2. REST API Routes
    match (req.method.as_str(), path) {
        ("GET", "/api/overview") => api_overview(state),
        ("GET", "/api/assets") => api_list_assets(state),
        ("GET", "/api/items/catalog") => api_items_catalog(state),
        ("GET", "/api/items/manifest") => api_items_manifest(state),
        ("POST", "/api/items/check") | ("GET", "/api/items/check") => api_items_check(state),
        ("POST", "/api/items/scaffold") => api_items_scaffold(req, state),
        ("POST", "/api/items/preview-icon") => api_items_preview_icon(req, state),
        ("POST", "/api/asset") => api_create_asset(req, state),
        ("POST", "/api/compile") => api_compile_inline(req, state),
        ("POST", "/api/mutate") => api_mutate_inline(req, state),
        ("POST", "/api/import-mesh") => api_import_external_mesh(req, state),
        ("POST", "/api/cui") => api_exec_cui(req, state),
        ("POST", "/api/batch") => api_start_batch(req, state),
        ("POST", "/api/validate") => api_validate_all(state),
        ("POST", "/api/report") => api_rebuild_report(state),
        ("GET", "/api/manifest") => api_manifest(state),
        ("POST", "/api/export-pack") => api_export_pack(req, state),
        ("GET", "/api/audio") => api_list_audio(state),
        ("POST", "/api/audio/new") => api_create_audio(req, state),
        ("POST", "/api/audio/render") => api_render_audio_inline(req, state),
        ("POST", "/api/audio/batch") => api_batch_audio(state),
        ("POST", "/api/audio/note") => api_audition_instrument_note(req),
        ("GET", "/api/maps") => api_list_maps(state),
        ("POST", "/api/map/new") => api_create_map(req, state),
        ("POST", "/api/map/batch") => api_batch_maps(state),
        ("POST", "/api/map/path") => api_test_map_path(req),
        ("GET", "/api/vfx/skills") => api_vfx_skills(state),
        ("GET", "/api/vfx/actors") => api_vfx_actors(state),
        ("POST", "/api/vfx/tune") => api_vfx_tune(req, state),
        ("POST", "/api/vfx/export-icons") => api_vfx_export_icons(state),
        ("GET", "/api/paperdoll/catalog") => api_paperdoll_catalog(),
        ("POST", "/api/paperdoll/compose") => api_paperdoll_compose(req, state),
        ("POST", "/api/paperdoll/render") => api_paperdoll_render(req, state),
        ("POST", "/api/ui/build") => api_ui_build(state),
        ("POST", "/api/audit") | ("GET", "/api/audit") => api_audit(state),
        ("GET", "/api/jobs") => api_jobs(state),
        ("GET", "/api/logs") => api_logs(state),
        ("GET", "/api/preview/biomes") => api_preview_biomes(),
        ("POST", "/api/preview/wysiwyg") => api_preview_wysiwyg(req, state),
        ("POST", "/api/graph/inspect") => api_graph_inspect(req, state),
        ("GET", "/api/hot-reload/poll") => api_hot_reload_poll(req, state),
        _ => route_dynamic_or_fallback(req, path, state),
    }
}

fn route_dynamic_or_fallback(
    req: &HttpRequest,
    path: &str,
    state: &Arc<Mutex<ConsoleState>>,
) -> (u16, &'static str, Vec<u8>) {
    if let Some(icon_name) = path.strip_prefix("/api/vfx/icon/") {
        if req.method == "GET" || req.method == "HEAD" {
            return api_vfx_icon(icon_name);
        }
    }
    if let Some(id) = path.strip_prefix("/api/asset/") {
        match req.method.as_str() {
            "GET" => return api_get_asset(id, state),
            "DELETE" => return api_delete_asset(id, state),
            _ => {}
        }
    }
    if let Some(id) = path.strip_prefix("/api/save/") {
        if req.method == "POST" {
            return api_save_asset(id, req, state);
        }
    }
    if let Some(id) = path.strip_prefix("/api/dye/") {
        if req.method == "POST" {
            return api_dye_asset(id, req, state);
        }
    }
    if let Some(id) = path.strip_prefix("/api/clone/") {
        if req.method == "POST" {
            return api_clone_asset(id, req, state);
        }
    }
    if let Some(id) = path.strip_prefix("/api/audio/save/") {
        if req.method == "POST" {
            return api_save_audio(id, req, state);
        }
    }
    if let Some(id) = path.strip_prefix("/api/audio/wav/") {
        if req.method == "GET" || req.method == "HEAD" {
            return api_audio_wav(id, state);
        }
    }
    if let Some(id) = path.strip_prefix("/api/audio/") {
        match req.method.as_str() {
            "GET" => return api_get_audio(id, state),
            "DELETE" => return api_delete_audio(id, state),
            _ => {}
        }
    }
    if let Some(id) = path.strip_prefix("/api/map/save/") {
        if req.method == "POST" {
            return api_save_map(id, req, state);
        }
    }
    if let Some(id) = path.strip_prefix("/api/map/") {
        match req.method.as_str() {
            "GET" => return api_get_map(id, state),
            "DELETE" => return api_delete_map(id, state),
            _ => {}
        }
    }
    if let Some(id) = path.strip_prefix("/api/build/") {
        if req.method == "POST" {
            return api_build_asset(id, req, state);
        }
    }
    // Fallback static lookup inside dist/ for relative report links (e.g. /hero_jianxiake/preview_idle.gif)
    if req.method == "GET" && path.len() > 1 {
        let dist_dir = state.lock().unwrap().dist_dir.clone();
        if let Some(rel) = path.strip_prefix('/') {
            let cand = dist_dir.join(rel);
            if cand.is_file() {
                return serve_safe_subpath(&dist_dir, rel);
            }
        }
    }
    json_err(404, format!("Route not found: {} {}", req.method, path))
}
