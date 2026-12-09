//! Pure Rust Multi-Threaded HTTP/1.1 Web Console Management Platform Server (zero external HTTP deps).

use std::collections::VecDeque;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::audio::{
    audio_options_catalog, build_all_audio, build_audio_asset, discover_audio_blueprints,
    encode_wav_stereo, load_audio_blueprint, render_instrument_note, resolve_audio_path,
    save_audio_blueprint, save_wav_stereo, scaffold_audio_blueprint, synthesize_audio_blueprint,
    validate_audio_blueprint, AudioBuffer, NoteParams, SAMPLE_RATE,
};
use crate::builders::compile_blueprint;
use crate::core::blueprint::{
    category_subdir, discover_blueprints, dye_presets_value, load_blueprint, options_catalog,
    resolve_blueprint_path, resolve_inline_blueprint, save_blueprint, scaffold_blueprint,
    validate_blueprint,
};
use crate::core::cache::{compute_blueprint_build_hash, BuildCache};
use crate::core::data::{parse_json, parse_yaml, Value};
use crate::core::palette::dye_presets;
use crate::cui::{run_batch_manifest, CuiContext};
use crate::maps::{
    analyze_map_connectivity, build_all_maps, build_map_asset, discover_maps, find_walkable_path,
    load_map, resolve_map_path, save_map, scaffold_map, terrain_palette_value, MapData,
};
use crate::render::audit::run_full_quality_audit;
use crate::render::exporter::{
    build_asset_pack, generate_acceptance_report, refresh_showcase_from_dist, BuildConfig,
};
use crate::render::manifest::{export_engine_pack, generate_assets_manifest};
use crate::render::ui_gen::build_xianmeng_ui_kit;

#[derive(Debug, Clone)]
pub struct JobRecord {
    pub job_id: String,
    pub kind: String,
    pub target: String,
    pub status: String, // "running" | "done" | "failed"
    pub started_unix: u64,
    pub duration_ms: u64,
    pub completed: usize,
    pub total: usize,
    pub current_asset: String,
    pub summary: String,
    pub error: Option<String>,
}

impl JobRecord {
    pub fn to_value(&self) -> Value {
        let mut m = Value::empty_map();
        m.insert("job_id", Value::Str(self.job_id.clone()));
        m.insert("kind", Value::Str(self.kind.clone()));
        m.insert("target", Value::Str(self.target.clone()));
        m.insert("status", Value::Str(self.status.clone()));
        m.insert("started_unix", Value::Int(self.started_unix as i64));
        m.insert("duration_ms", Value::Int(self.duration_ms as i64));
        m.insert("completed", Value::Int(self.completed as i64));
        m.insert("total", Value::Int(self.total as i64));
        m.insert("current_asset", Value::Str(self.current_asset.clone()));
        m.insert("summary", Value::Str(self.summary.clone()));
        m.insert("error", self.error.as_ref().map(|s| Value::Str(s.clone())).unwrap_or(Value::Null));
        m
    }
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub ts_unix: u64,
    pub level: String,
    pub source: String,
    pub message: String,
}

impl LogEntry {
    pub fn to_value(&self) -> Value {
        let mut m = Value::empty_map();
        m.insert("ts_unix", Value::Int(self.ts_unix as i64));
        m.insert("level", Value::Str(self.level.clone()));
        m.insert("source", Value::Str(self.source.clone()));
        m.insert("message", Value::Str(self.message.clone()));
        m
    }
}

pub struct ConsoleState {
    pub started_at: Instant,
    pub assets_dir: PathBuf,
    pub dist_dir: PathBuf,
    pub web_dir: PathBuf,
    pub jobs: Vec<JobRecord>,
    pub logs: VecDeque<LogEntry>,
    pub cui: CuiContext,
    pub next_job_seq: u64,
}

impl ConsoleState {
    pub fn new(root: &Path) -> Self {
        let assets_dir = root.join("assets");
        let dist_dir = root.join("dist");
        let web_dir = root.join("web");
        let mut st = Self {
            started_at: Instant::now(),
            assets_dir: assets_dir.clone(),
            dist_dir: dist_dir.clone(),
            web_dir,
            jobs: Vec::new(),
            logs: VecDeque::with_capacity(256),
            cui: CuiContext::new(assets_dir, dist_dir),
            next_job_seq: 1,
        };
        st.log("INFO", "server", "XianForge Pure Rust Console Platform initialized");
        st
    }

    pub fn log(&mut self, level: &str, source: &str, msg: impl Into<String>) {
        if self.logs.len() >= 250 {
            self.logs.pop_front();
        }
        self.logs.push_back(LogEntry {
            ts_unix: now_unix(),
            level: level.to_string(),
            source: source.to_string(),
            message: msg.into(),
        });
    }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn serve_console(root: &Path, host: &str, port: u16) -> Result<(), String> {
    let addr = format!("{host}:{port}");
    let listener = TcpListener::bind(&addr).map_err(|e| format!("Failed to bind {addr}: {e}"))?;
    let state = Arc::new(Mutex::new(ConsoleState::new(root)));

    println!("==================================================================");
    println!("  XianForge 2.0 — Pure Rust Asset Modeling & Console Platform");
    println!("  Console URL : http://{addr}/");
    println!("  Report URL  : http://{addr}/report");
    println!("  Rayon Cores : {}", rayon::current_num_threads());
    println!("  Press Ctrl+C to stop server");
    println!("==================================================================");

    for incoming in listener.incoming() {
        let Ok(stream) = incoming else { continue; };
        let st = Arc::clone(&state);
        thread::spawn(move || {
            let _ = handle_connection(stream, st);
        });
    }
    Ok(())
}

pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub query: String,
    pub range: Option<String>,
    pub body: Vec<u8>,
}

pub fn parse_byte_range(header: &str, total: usize) -> Option<(usize, usize)> {
    if total == 0 {
        return None;
    }
    let spec = header.trim().strip_prefix("bytes=")?;
    let first = spec.split(',').next()?.trim();
    let (s_part, e_part) = first.split_once('-')?;
    if s_part.is_empty() {
        // Suffix byte range: bytes=-500
        let suffix: usize = e_part.trim().parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total.saturating_sub(suffix);
        return Some((start, total - 1));
    }
    let start: usize = s_part.trim().parse().ok()?;
    if start >= total {
        return None;
    }
    let end = if e_part.trim().is_empty() {
        total - 1
    } else {
        e_part.trim().parse::<usize>().ok()?.min(total - 1)
    };
    if end < start {
        return None;
    }
    Some((start, end))
}

fn handle_connection(mut stream: TcpStream, state: Arc<Mutex<ConsoleState>>) -> Result<(), String> {
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(15)));
    let req = match read_http_request(&mut stream) {
        Ok(Some(r)) => r,
        _ => return Ok(()),
    };

    let (status, content_type, body) = route_request(&req, &state);
    let is_head = req.method == "HEAD";
    if status == 200 && !is_head {
        if let Some(ref rh) = req.range {
            if let Some((start, end)) = parse_byte_range(rh, body.len()) {
                write_http_response_full(
                    &mut stream,
                    206,
                    content_type,
                    &body[start..=end],
                    Some(format!("bytes {start}-{end}/{}", body.len())),
                    false,
                );
                return Ok(());
            } else {
                write_http_response_full(
                    &mut stream,
                    416,
                    "text/plain",
                    &[],
                    Some(format!("bytes */{}", body.len())),
                    false,
                );
                return Ok(());
            }
        }
    }
    write_http_response_full(&mut stream, status, content_type, &body, None, is_head);
    Ok(())
}

fn read_http_request(stream: &mut TcpStream) -> Result<Option<HttpRequest>, String> {
    let mut reader = BufReader::new(stream);
    let mut first_line = String::new();
    let n = reader.read_line(&mut first_line).map_err(|e| e.to_string())?;
    if n == 0 {
        return Ok(None);
    }
    let parts: Vec<&str> = first_line.trim().split_whitespace().collect();
    if parts.len() < 2 {
        return Ok(None);
    }
    let method = parts[0].to_uppercase();
    let raw_target = parts[1];
    let (raw_path, query) = match raw_target.split_once('?') {
        Some((p, q)) => (p, q.to_string()),
        None => (raw_target, String::new()),
    };
    let path = url_decode(raw_path);

    let mut content_len = 0usize;
    let mut range: Option<String> = None;
    loop {
        let mut line = String::new();
        let read_n = reader.read_line(&mut line).map_err(|e| e.to_string())?;
        if read_n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse().unwrap_or(0);
            } else if k.trim().eq_ignore_ascii_case("range") {
                range = Some(v.trim().to_string());
            }
        }
    }

    let mut body = vec![0u8; content_len.min(16 * 1024 * 1024)];
    if !body.is_empty() {
        reader.read_exact(&mut body).map_err(|e| e.to_string())?;
    }
    Ok(Some(HttpRequest { method, path, query, range, body }))
}

fn write_http_response_full(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
    content_range: Option<String>,
    head_only: bool,
) {
    let reason = match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        206 => "Partial Content",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        416 => "Range Not Satisfiable",
        _ => "Internal Server Error",
    };
    let range_hdr = match content_range {
        Some(cr) => format!("Content-Range: {cr}\r\n"),
        None => String::new(),
    };
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\n{range_hdr}Cache-Control: no-cache\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, DELETE, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, Range\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    if !head_only && !body.is_empty() {
        let _ = stream.write_all(body);
    }
    let _ = stream.flush();
}

fn json_ok(v: Value) -> (u16, &'static str, Vec<u8>) {
    (200, "application/json; charset=utf-8", v.to_json_compact().into_bytes())
}

fn json_err(status: u16, msg: impl Into<String>) -> (u16, &'static str, Vec<u8>) {
    let mut m = Value::empty_map();
    m.insert("ok", Value::Bool(false));
    m.insert("error", Value::Str(msg.into()));
    (status, "application/json; charset=utf-8", m.to_json_compact().into_bytes())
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
            let web_dir = state.lock().unwrap().web_dir.clone();
            let mut resp = serve_file(&web_dir.join("index.html"));
            if resp.0 == 200 {
                if let Ok(mut html) = String::from_utf8(resp.2.clone()) {
                    let (_, _, ov_bytes) = api_overview(state);
                    let (_, _, al_bytes) = api_list_assets(state);
                    let (_, _, aud_bytes) = api_list_audio(state);
                    let (_, _, maps_bytes) = api_list_maps(state);
                    let ov_s = String::from_utf8_lossy(&ov_bytes);
                    let al_s = String::from_utf8_lossy(&al_bytes);
                    let aud_s = String::from_utf8_lossy(&aud_bytes);
                    let maps_s = String::from_utf8_lossy(&maps_bytes);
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
                        "<script>window.__XIANFORGE_BOOT__={{overview:{ov_s},assets:{al_s},audio:{aud_s},audio_first:{first_aud_s},maps:{maps_s},map_first:{first_map_s}}};</script>\n</head>"
                    );
                    html = html.replacen("</head>", &boot, 1);
                    resp.2 = html.into_bytes();
                }
            }
            return resp;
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
        ("POST", "/api/asset") => api_create_asset(req, state),
        ("POST", "/api/compile") => api_compile_inline(req, state),
        ("POST", "/api/mutate") => api_mutate_inline(req, state),
        ("POST", "/api/import-mesh") => api_import_external_mesh(req, state),
        ("POST", "/api/cui") => api_exec_cui(req, state),
        ("POST", "/api/batch") => api_start_batch(req, state),
        ("POST", "/api/validate") => api_validate_all(state),
        ("POST", "/api/report") => api_rebuild_report(state),
        ("GET", "/api/manifest") => {
            let dist_dir = state.lock().unwrap().dist_dir.clone();
            match generate_assets_manifest(&dist_dir) {
                Ok((_, m)) => json_ok(m),
                Err(e) => json_err(500, e),
            }
        }
        ("POST", "/api/export-pack") => {
            let body_str = String::from_utf8_lossy(&req.body);
            let payload = parse_json(&body_str).unwrap_or_else(|_| Value::empty_map());
            let target = payload.get_str("target", "game-client");
            let include_3d = payload.get_bool("include_3d", false);
            let dist_dir = state.lock().unwrap().dist_dir.clone();
            let dest = dist_dir.join("export_packs").join(&target);
            match export_engine_pack(&dist_dir, &dest, &target, include_3d) {
                Ok(s) => {
                    state.lock().unwrap().log("INFO", "export", format!("Exported '{target}' pack ({} visual, {} audio, {} files)", s.visual_count, s.audio_count, s.copied_files));
                    let mut out = Value::empty_map();
                    out.insert("ok", Value::Bool(true));
                    out.insert("summary", s.to_value());
                    json_ok(out)
                }
                Err(e) => json_err(500, e),
            }
        }
        ("GET", "/api/audio") => api_list_audio(state),
        ("POST", "/api/audio/new") => api_create_audio(req, state),
        ("POST", "/api/audio/render") => api_render_audio_inline(req, state),
        ("POST", "/api/audio/batch") => api_batch_audio(state),
        ("POST", "/api/audio/note") => api_audition_instrument_note(req),
        ("GET", "/api/maps") => api_list_maps(state),
        ("POST", "/api/map/new") => api_create_map(req, state),
        ("POST", "/api/map/batch") => api_batch_maps(state),
        ("POST", "/api/map/path") => api_test_map_path(req),
        ("POST", "/api/ui/build") => {
            let dist_dir = state.lock().unwrap().dist_dir.clone();
            match build_xianmeng_ui_kit(&dist_dir) {
                Ok(rep) => {
                    state.lock().unwrap().log("INFO", "ui", format!("Built Guofeng UI 9-Slice kit ({} files, {}ms)", rep.files.len(), rep.duration_ms));
                    let mut out = Value::empty_map();
                    out.insert("ok", Value::Bool(true));
                    out.insert("report", rep.to_value());
                    json_ok(out)
                }
                Err(e) => json_err(500, e),
            }
        }
        ("POST", "/api/audit") | ("GET", "/api/audit") => {
            let dist_dir = state.lock().unwrap().dist_dir.clone();
            match run_full_quality_audit(&dist_dir) {
                Ok(rep) => {
                    state.lock().unwrap().log(
                        if rep.ok { "INFO" } else { "WARN" },
                        "audit",
                        format!("Audit {}: visual {}/{}, audio {}/{} ({}ms)", if rep.ok { "PASS" } else { "FAIL" }, rep.visual_passed, rep.visual_total, rep.audio_passed, rep.audio_total, rep.duration_ms),
                    );
                    json_ok(rep.to_value())
                }
                Err(e) => json_err(500, e),
            }
        }
        ("GET", "/api/jobs") => {
            let st = state.lock().unwrap();
            let mut m = Value::empty_map();
            m.insert("ok", Value::Bool(true));
            m.insert("jobs", Value::Seq(st.jobs.iter().rev().map(|j| j.to_value()).collect()));
            json_ok(m)
        }
        ("GET", "/api/logs") => {
            let st = state.lock().unwrap();
            let mut m = Value::empty_map();
            m.insert("ok", Value::Bool(true));
            m.insert("logs", Value::Seq(st.logs.iter().rev().map(|l| l.to_value()).collect()));
            json_ok(m)
        }
        _ => {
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
    }
}

fn api_overview(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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
    let mut by_cat: std::collections::BTreeMap<String, i64> = std::collections::BTreeMap::new();
    let mut built_count = 0i64;
    let mut total_tris = 0i64;
    let mut total_verts = 0i64;

    for id in catalog.keys() {
        if let Ok((bp, _)) = load_blueprint(id, &assets_dir) {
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

fn api_list_assets(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    let catalog = discover_blueprints(&assets_dir);
    let mut items = Vec::with_capacity(catalog.len());
    for (id, path) in &catalog {
        if let Ok((bp, _)) = load_blueprint(id, &assets_dir) {
            let mut row = Value::empty_map();
            row.insert("id", Value::Str(id.clone()));
            row.insert("name", Value::Str(bp.get_str("name", id)));
            row.insert("category", Value::Str(bp.get_str("category", "item")));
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

fn api_get_asset(id: &str, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

fn api_compile_inline(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = match parse_json(&body_str) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("Invalid JSON body: {e}")),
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
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("ir", model.to_ir_value());
    out.insert("stats", model.stats_value());
    out.insert("blueprint", resolved);
    json_ok(out)
}

/// Lossless structured model edit endpoint: applies part_edits / bone_edits / extra_parts mutations
/// directly inside Rust's YAML AST and returns the updated YAML + freshly compiled 3D IR in ~3ms!
fn api_mutate_inline(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = match parse_json(&body_str) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("Invalid JSON body: {e}")),
    };
    let yaml_text = payload.get_str("yaml", "");
    let mut raw = match parse_yaml(&yaml_text) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("YAML parse error: {e}")),
    };
    let action = payload.get_str("action", "");

    match action.as_str() {
        "set_part_edit" => {
            let pname = payload.get_str("part", "");
            if pname.is_empty() {
                return json_err(400, "Missing 'part'");
            }
            let Some(edit_obj) = payload.get("edit").cloned() else {
                return json_err(400, "Missing 'edit'");
            };
            let _ = raw.set_path(&format!("part_edits.{pname}"), edit_obj.clone());
            // Optional symmetric mirror (e.g. pauldron_l <-> pauldron_r, eye_iris_l <-> eye_iris_r)
            if payload.get_bool("mirror", false) {
                if let Some(twin) = mirror_part_name(&pname) {
                    let mut m_edit = edit_obj;
                    if let Some(Value::Seq(pos)) = m_edit.get_mut("pos") {
                        if let Some(x) = pos.first().and_then(|v| v.as_f64()) {
                            pos[0] = Value::Float(-x);
                        }
                    }
                    if let Some(Value::Seq(rot)) = m_edit.get_mut("rot") {
                        if rot.len() >= 3 {
                            if let Some(ry) = rot[1].as_f64() { rot[1] = Value::Float(-ry); }
                            if let Some(rz) = rot[2].as_f64() { rot[2] = Value::Float(-rz); }
                        }
                    }
                    let _ = raw.set_path(&format!("part_edits.{twin}"), m_edit);
                }
            }
        }
        "reset_part_edit" => {
            let pname = payload.get_str("part", "");
            if let Some(Value::Map(pe)) = raw.get_mut("part_edits") {
                pe.retain(|(k, _)| k != &pname);
                if payload.get_bool("mirror", false) {
                    if let Some(twin) = mirror_part_name(&pname) {
                        pe.retain(|(k, _)| k != &twin);
                    }
                }
            }
            if raw.get("part_edits").and_then(|v| v.as_map()).map(|m| m.is_empty()).unwrap_or(false) {
                raw.remove("part_edits");
            }
        }
        "set_bone_edit" => {
            let bname = payload.get_str("bone", "");
            if bname.is_empty() {
                return json_err(400, "Missing 'bone'");
            }
            let Some(edit_obj) = payload.get("edit").cloned() else {
                return json_err(400, "Missing 'edit'");
            };
            let _ = raw.set_path(&format!("bone_edits.{bname}"), edit_obj.clone());
            if payload.get_bool("mirror", false) {
                if let Some(twin) = mirror_part_name(&bname) {
                    let mut m_edit = edit_obj;
                    if let Some(Value::Seq(pos)) = m_edit.get_mut("pos") {
                        if let Some(x) = pos.first().and_then(|v| v.as_f64()) {
                            pos[0] = Value::Float(-x);
                        }
                    }
                    if let Some(Value::Seq(rot)) = m_edit.get_mut("rot") {
                        if rot.len() >= 3 {
                            if let Some(ry) = rot[1].as_f64() { rot[1] = Value::Float(-ry); }
                            if let Some(rz) = rot[2].as_f64() { rot[2] = Value::Float(-rz); }
                        }
                    }
                    let _ = raw.set_path(&format!("bone_edits.{twin}"), m_edit);
                }
            }
        }
        "reset_bone_edit" => {
            let bname = payload.get_str("bone", "");
            if let Some(Value::Map(be)) = raw.get_mut("bone_edits") {
                be.retain(|(k, _)| k != &bname);
            }
            if raw.get("bone_edits").and_then(|v| v.as_map()).map(|m| m.is_empty()).unwrap_or(false) {
                raw.remove("bone_edits");
            }
        }
        "add_extra_part" => {
            let Some(part_spec) = payload.get("spec").cloned() else {
                return json_err(400, "Missing 'spec'");
            };
            if let Some(Value::Seq(list)) = raw.get_mut("extra_parts") {
                list.push(part_spec);
            } else {
                raw.insert("extra_parts", Value::Seq(vec![part_spec]));
            }
        }
        "remove_extra_part" => {
            let pname = payload.get_str("name", "");
            if let Some(Value::Seq(list)) = raw.get_mut("extra_parts") {
                list.retain(|v| v.get_str("name", "") != pname);
            }
            if raw.get("extra_parts").and_then(|v| v.as_seq()).map(|s| s.is_empty()).unwrap_or(false) {
                raw.remove("extra_parts");
            }
        }
        "reset_all_edits" => {
            raw.remove("part_edits");
            raw.remove("bone_edits");
        }
        "set_fields" => {
            if let Some(fields) = payload.get("fields").and_then(|v| v.as_map()) {
                for (k, v) in fields {
                    let _ = raw.set_path(k, v.clone());
                }
            }
        }
        _ => return json_err(400, format!("Unsupported mutate action '{action}'")),
    }

    let assets_dir = state.lock().unwrap().assets_dir.clone();
    let resolved = match resolve_inline_blueprint(&raw, &assets_dir) {
        Ok(v) => v,
        Err(e) => return json_err(400, e),
    };
    let model = match compile_blueprint(&resolved) {
        Ok(m) => m,
        Err(e) => return json_err(400, e),
    };

    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("yaml", Value::Str(raw.to_yaml()));
    out.insert("blueprint", resolved);
    out.insert("ir", model.to_ir_value());
    out.insert("stats", model.stats_value());
    json_ok(out)
}

fn mirror_part_name(name: &str) -> Option<String> {
    if let Some(base) = name.strip_suffix("_l") {
        return Some(format!("{base}_r"));
    }
    if let Some(base) = name.strip_suffix("_r") {
        return Some(format!("{base}_l"));
    }
    if name.contains("_l_") {
        return Some(name.replacen("_l_", "_r_", 1));
    }
    if name.contains("_r_") {
        return Some(name.replacen("_r_", "_l_", 1));
    }
    if let Some(base) = name.strip_suffix("_fl") {
        return Some(format!("{base}_fr"));
    }
    if let Some(base) = name.strip_suffix("_fr") {
        return Some(format!("{base}_fl"));
    }
    if let Some(base) = name.strip_suffix("_bl") {
        return Some(format!("{base}_br"));
    }
    if let Some(base) = name.strip_suffix("_br") {
        return Some(format!("{base}_bl"));
    }
    None
}

fn api_save_asset(id: &str, req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

fn api_create_asset(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

fn api_clone_asset(src_id: &str, req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

fn api_delete_asset(id: &str, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

fn api_dye_asset(id: &str, req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = parse_json(&body_str).unwrap_or_else(|_| Value::empty_map());
    let preset = payload.get_str("preset", "qingyun").to_lowercase();
    let save_flag = payload.get_bool("save", false);
    if !dye_presets().contains_key(&preset) {
        return json_err(400, format!("Unknown dye preset '{preset}'"));
    }
    let assets_dir = state.lock().unwrap().assets_dir.clone();
    let path = match resolve_blueprint_path(id, &assets_dir) {
        Ok(p) => p,
        Err(e) => return json_err(404, e),
    };
    let raw_txt = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => return json_err(500, e.to_string()),
    };
    let mut raw = match parse_yaml(&raw_txt) {
        Ok(v) => v,
        Err(e) => return json_err(400, e),
    };
    raw.insert("dye_preset", Value::Str(preset.clone()));
    if let Some(Value::Map(pal)) = raw.get_mut("palette") {
        pal.retain(|(k, _)| !matches!(k.as_str(), "primary" | "secondary" | "accent" | "ribbon" | "boots" | "weapon_glow"));
    }
    if save_flag {
        let _ = save_blueprint(&raw, &path);
    }
    let resolved = match resolve_inline_blueprint(&raw, &assets_dir) {
        Ok(v) => v,
        Err(e) => return json_err(400, e),
    };
    let model = match compile_blueprint(&resolved) {
        Ok(m) => m,
        Err(e) => return json_err(400, e),
    };
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("preset", Value::Str(preset));
    out.insert("yaml", Value::Str(raw.to_yaml()));
    out.insert("ir", model.to_ir_value());
    json_ok(out)
}

fn api_build_asset(id: &str, req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = parse_json(&body_str).unwrap_or_else(|_| Value::empty_map());
    let (assets_dir, dist_dir, job_id) = {
        let mut st = state.lock().unwrap();
        let jid = format!("job-{:04}", st.next_job_seq);
        st.next_job_seq += 1;
        st.jobs.push(JobRecord {
            job_id: jid.clone(),
            kind: "single_build".into(),
            target: id.to_string(),
            status: "running".into(),
            started_unix: now_unix(),
            duration_ms: 0,
            completed: 0,
            total: 1,
            current_asset: id.to_string(),
            summary: format!("Building {id}..."),
            error: None,
        });
        st.log("INFO", "build", format!("[{jid}] Starting Rust 2.5D build for '{id}'"));
        (st.assets_dir.clone(), st.dist_dir.clone(), jid)
    };

    let t0 = Instant::now();
    let res = (|| -> Result<crate::render::exporter::BuildReport, String> {
        let bp = if let Some(yaml_s) = payload.get("yaml").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
            let raw = parse_yaml(yaml_s)?;
            resolve_inline_blueprint(&raw, &assets_dir)?
        } else {
            load_blueprint(id, &assets_dir)?.0
        };
        let model = compile_blueprint(&bp)?;
        let cfg = BuildConfig {
            frame_size: payload.get("frame_size").and_then(|v| v.as_i64()).map(|x| x as u32),
            directions: payload.get("directions").and_then(|v| v.as_i64()).map(|x| x as usize),
            animations: payload.get_string_list("animations"),
            ssaa: payload.get("ssaa").and_then(|v| v.as_i64()).map(|x| x as u32),
            export_3d: payload.get_bool("export_3d", true),
        };
        let rep = build_asset_pack(&model, &dist_dir, &cfg)?;
        let hash = compute_blueprint_build_hash(&bp, cfg.frame_size, cfg.directions, cfg.animations.as_deref(), cfg.ssaa, cfg.export_3d);
        let mut cache = BuildCache::load(&dist_dir);
        cache.record(&rep.asset_id, hash, rep.total_frames, rep.triangles, rep.vertices, rep.files.clone());
        let _ = cache.save(&dist_dir);
        let _ = refresh_showcase_from_dist(&dist_dir);
        Ok(rep)
    })();

    let elapsed = t0.elapsed().as_millis() as u64;
    let mut st = state.lock().unwrap();
    match res {
        Ok(rep) => {
            let summary = format!("{} frames, {} files in {}ms", rep.total_frames, rep.files.len(), elapsed);
            if let Some(j) = st.jobs.iter_mut().find(|j| j.job_id == job_id) {
                j.status = "done".into();
                j.duration_ms = elapsed;
                j.completed = 1;
                j.summary = summary.clone();
            }
            st.log("INFO", "build", format!("[{job_id}] Finished '{id}': {summary}"));
            let mut out = Value::empty_map();
            out.insert("ok", Value::Bool(true));
            out.insert("job_id", Value::Str(job_id));
            out.insert("report", rep.to_value());
            json_ok(out)
        }
        Err(e) => {
            if let Some(j) = st.jobs.iter_mut().find(|j| j.job_id == job_id) {
                j.status = "failed".into();
                j.duration_ms = elapsed;
                j.error = Some(e.clone());
                j.summary = format!("Failed: {e}");
            }
            st.log("ERROR", "build", format!("[{job_id}] Failed '{id}': {e}"));
            json_err(400, e)
        }
    }
}

fn api_start_batch(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = parse_json(&body_str).unwrap_or_else(|_| Value::empty_map());
    let force = payload.get_bool("force", false);
    let (assets_dir, dist_dir, job_id) = {
        let mut st = state.lock().unwrap();
        if let Some(running) = st.jobs.iter().find(|j| j.kind == "batch_build" && j.status == "running") {
            let mut m = Value::empty_map();
            m.insert("ok", Value::Bool(true));
            m.insert("job_id", Value::Str(running.job_id.clone()));
            m.insert("already_running", Value::Bool(true));
            return json_ok(m);
        }
        let jid = format!("batch-{:04}", st.next_job_seq);
        st.next_job_seq += 1;
        st.jobs.push(JobRecord {
            job_id: jid.clone(),
            kind: "batch_build".into(),
            target: "batch_starter_pack.yaml".into(),
            status: "running".into(),
            started_unix: now_unix(),
            duration_ms: 0,
            completed: 0,
            total: 30,
            current_asset: "starting...".into(),
            summary: if force { "Running forced full batch build..." } else { "Running incremental Rayon batch build..." }.into(),
            error: None,
        });
        st.log("INFO", "batch", format!("[{jid}] Started background batch build (force={force})"));
        (st.assets_dir.clone(), st.dist_dir.clone(), jid)
    };

    let st_bg = Arc::clone(state);
    let jid_bg = job_id.clone();
    thread::spawn(move || {
        let manifest = assets_dir.join("batch_starter_pack.yaml");
        let res = run_batch_manifest(&manifest, &assets_dir, &dist_dir, force, |done, total, cur| {
            let mut st = st_bg.lock().unwrap();
            if let Some(j) = st.jobs.iter_mut().find(|j| j.job_id == jid_bg) {
                j.completed = done;
                j.total = total;
                j.current_asset = cur.to_string();
                j.summary = format!("Processing {done}/{total}: {cur}");
            }
        });
        let mut st = st_bg.lock().unwrap();
        match res {
            Ok(bs) => {
                let frames: usize = bs.reports.iter().map(|r| r.total_frames).sum();
                let summary = format!(
                    "Done: {} assets ({} rebuilt, {} cached, {frames} frames) in {:.2}s",
                    bs.reports.len(),
                    bs.rebuilt,
                    bs.cached,
                    bs.duration_ms as f64 / 1000.0
                );
                if let Some(j) = st.jobs.iter_mut().find(|j| j.job_id == jid_bg) {
                    j.status = "done".into();
                    j.completed = bs.reports.len();
                    j.total = bs.reports.len();
                    j.duration_ms = bs.duration_ms;
                    j.current_asset = "completed".into();
                    j.summary = summary.clone();
                }
                st.log("INFO", "batch", format!("[{jid_bg}] {summary}"));
            }
            Err(e) => {
                if let Some(j) = st.jobs.iter_mut().find(|j| j.job_id == jid_bg) {
                    j.status = "failed".into();
                    j.error = Some(e.clone());
                    j.summary = format!("Batch failed: {e}");
                }
                st.log("ERROR", "batch", format!("[{jid_bg}] Failed: {e}"));
            }
        }
    });

    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("job_id", Value::Str(job_id));
    json_ok(out)
}

fn api_validate_all(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let mut st = state.lock().unwrap();
    let res = st.cui.execute_line("validate all");
    st.log(if res.ok { "INFO" } else { "WARN" }, "validate", format!("Validated all blueprints (ok={})", res.ok));
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(res.ok));
    out.insert("output", Value::Str(res.output));
    out.insert("data", res.data);
    json_ok(out)
}

fn api_rebuild_report(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let dist_dir = state.lock().unwrap().dist_dir.clone();
    match generate_acceptance_report(&dist_dir) {
        Ok(p) => {
            state.lock().unwrap().log("INFO", "report", format!("Regenerated {}", p.display()));
            let mut out = Value::empty_map();
            out.insert("ok", Value::Bool(true));
            out.insert("report_url", Value::Str("/report".into()));
            json_ok(out)
        }
        Err(e) => json_err(500, e),
    }
}

fn api_exec_cui(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = match parse_json(&body_str) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("Invalid JSON: {e}")),
    };
    let command = payload.get_str("command", "");
    let active_hint = payload.get("active_id").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(|s| s.to_string());
    let inline_yaml = payload.get("yaml").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()).map(|s| s.to_string());

    let mut st = state.lock().unwrap();
    if let Some(aid) = active_hint {
        if st.cui.active_id.as_deref() != Some(aid.as_str()) {
            let _ = st.cui.select_asset(&aid);
        }
    }
    if let Some(ytxt) = inline_yaml {
        if let Ok(parsed) = parse_yaml(&ytxt) {
            st.cui.active_raw = Some(parsed);
        }
    }
    let res = st.cui.execute_line(&command);
    st.log(if res.ok { "INFO" } else { "WARN" }, "cui", format!("$ {command}"));

    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(res.ok));
    out.insert("output", Value::Str(res.output));
    out.insert("data", res.data);
    out.insert("active_id", res.active_id.map(Value::Str).unwrap_or(Value::Null));
    out.insert("yaml", res.mutated_yaml.map(Value::Str).unwrap_or(Value::Null));
    out.insert("ir", res.compiled_ir.unwrap_or(Value::Null));
    json_ok(out)
}

fn api_list_audio(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    let catalog = discover_audio_blueprints(&assets_dir);
    let mut items = Vec::with_capacity(catalog.len());
    for (id, path) in &catalog {
        if let Ok((bp, _)) = load_audio_blueprint(id, &assets_dir) {
            let kind = bp.get_path("audio.kind").and_then(|v| v.as_str()).unwrap_or("bgm").to_string();
            let mut row = Value::empty_map();
            row.insert("id", Value::Str(id.clone()));
            row.insert("name", Value::Str(bp.get_str("name", id)));
            row.insert("kind", Value::Str(kind.clone()));
            row.insert("path", Value::Str(path.to_string_lossy().into_owned()));
            if let Some(tags) = bp.get("tags") {
                row.insert("tags", tags.clone());
            }
            if let Some(maps) = bp.get("maps") {
                row.insert("maps", maps.clone());
            }
            if kind == "bgm" {
                row.insert("bpm", Value::Float(bp.get_path("audio.bpm").and_then(|v| v.as_f64()).unwrap_or(92.0)));
                row.insert("scale", Value::Str(bp.get_path("audio.scale").and_then(|v| v.as_str()).unwrap_or("pentatonic_gong").into()));
            }
            let meta_p = dist_dir.join("audio").join(id).join("audio.json");
            let built = meta_p.is_file();
            row.insert("built", Value::Bool(built));
            if built {
                row.insert("wav_url", Value::Str(format!("/dist/audio/{id}/{id}.wav")));
                if let Ok(txt) = fs::read_to_string(&meta_p) {
                    if let Ok(meta) = parse_json(&txt) {
                        row.insert("duration_sec", meta.get("duration_sec").cloned().unwrap_or(Value::Float(0.0)));
                        row.insert("peak_db", meta.get("peak_db").cloned().unwrap_or(Value::Float(-3.5)));
                        row.insert("rms_db", meta.get("rms_db").cloned().unwrap_or(Value::Float(-16.0)));
                        row.insert("loop_seam_diff", meta.get("loop_seam_diff").cloned().unwrap_or(Value::Float(0.0)));
                        if let Some(vars) = meta.get("variants") {
                            row.insert("variants", vars.clone());
                        }
                    }
                }
            }
            items.push(row);
        }
    }
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("audio", Value::Seq(items));
    out.insert("options", audio_options_catalog());
    json_ok(out)
}

fn api_get_audio(id: &str, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    let (bp, path) = match load_audio_blueprint(id, &assets_dir) {
        Ok(v) => v,
        Err(e) => return json_err(404, e),
    };
    let raw_yaml = fs::read_to_string(&path).unwrap_or_else(|_| bp.to_yaml());
    let meta_p = dist_dir.join("audio").join(id).join("audio.json");
    let meta = fs::read_to_string(&meta_p)
        .ok()
        .and_then(|t| parse_json(&t).ok())
        .unwrap_or(Value::Null);

    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("id", Value::Str(id.to_string()));
    out.insert("yaml", Value::Str(raw_yaml));
    out.insert("blueprint", bp);
    out.insert("meta", meta);
    out.insert("wav_url", Value::Str(format!("/dist/audio/{id}/{id}.wav")));
    out.insert("options", audio_options_catalog());
    json_ok(out)
}

fn api_create_audio(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = match parse_json(&body_str) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("Invalid JSON: {e}")),
    };
    let kind = payload.get_str("kind", "bgm").to_lowercase();
    let id = payload.get_str("id", "");
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return json_err(400, "Invalid audio id (use letters, digits, '_' or '-')");
    }
    let name = payload.get_str("name", &id);
    let scale = payload.get("scale").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
    let bpm = payload.get("bpm").and_then(|v| v.as_f64()).map(|v| v as f32);
    let bp = match scaffold_audio_blueprint(&kind, &id, &name, scale, bpm) {
        Ok(v) => v,
        Err(e) => return json_err(400, e),
    };
    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    let sub = if kind == "sfx" { "sfx" } else { "bgm" };
    let dest = assets_dir.join("audio").join(sub).join(format!("{id}.yaml"));
    if let Err(e) = save_audio_blueprint(&bp, &dest) {
        return json_err(500, e);
    }
    let vars = if kind == "sfx" { 3 } else { 1 };
    let rep = match build_audio_asset(&bp, &dist_dir, vars) {
        Ok(r) => r,
        Err(e) => return json_err(500, e),
    };
    let _ = generate_assets_manifest(&dist_dir);
    state.lock().unwrap().log("INFO", "audio", format!("Created & synthesized {kind} audio '{id}' ({:.2}s)", rep.duration_sec));
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("id", Value::Str(id));
    out.insert("yaml", Value::Str(bp.to_yaml()));
    out.insert("report", rep.to_value());
    json_ok(out)
}

fn api_render_audio_inline(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = match parse_json(&body_str) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("Invalid JSON: {e}")),
    };
    let yaml_text = payload.get_str("yaml", "");
    if yaml_text.trim().is_empty() {
        return json_err(400, "Missing 'yaml' content");
    }
    let bp = match parse_yaml(&yaml_text) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("YAML parse error: {e}")),
    };
    let errs = validate_audio_blueprint(&bp);
    if !errs.is_empty() {
        return json_err(400, errs.join("; "));
    }
    let t0 = Instant::now();
    let buf = match synthesize_audio_blueprint(&bp, 0) {
        Ok(b) => b,
        Err(e) => return json_err(400, e),
    };
    let dist_dir = state.lock().unwrap().dist_dir.clone();
    let preview_path = dist_dir.join("audio").join("_live_preview.wav");
    if let Err(e) = save_wav_stereo(&buf, &preview_path) {
        return json_err(500, e);
    }
    let wf = buf.waveform_preview(180);
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("wav_url", Value::Str(format!("/dist/audio/_live_preview.wav?t={}", now_unix() * 1000 + (t0.elapsed().as_millis() as u64 % 1000))));
    out.insert("duration_sec", Value::Float(((buf.duration_sec() as f64) * 1000.0).round() / 1000.0));
    out.insert("peak_db", Value::Float(((buf.peak_db as f64) * 100.0).round() / 100.0));
    out.insert("rms_db", Value::Float(((buf.rms_db as f64) * 100.0).round() / 100.0));
    out.insert("loop_seam_diff", Value::Float(((buf.loop_seam_diff as f64) * 10000.0).round() / 10000.0));
    out.insert("render_ms", Value::Int(t0.elapsed().as_millis() as i64));
    out.insert("waveform", Value::Seq(wf.into_iter().map(|x| Value::Float(x as f64)).collect()));
    out.insert("blueprint", bp);
    json_ok(out)
}

fn api_save_audio(id: &str, req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = match parse_json(&body_str) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("Invalid JSON: {e}")),
    };
    let yaml_text = payload.get_str("yaml", "");
    let bp = match parse_yaml(&yaml_text) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("YAML parse error: {e}")),
    };
    let errs = validate_audio_blueprint(&bp);
    if !errs.is_empty() {
        return json_err(400, errs.join("; "));
    }
    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    let kind = bp.get_path("audio.kind").and_then(|v| v.as_str()).unwrap_or("bgm");
    let dest = resolve_audio_path(id, &assets_dir)
        .unwrap_or_else(|_| assets_dir.join("audio").join(if kind == "sfx" { "sfx" } else { "bgm" }).join(format!("{id}.yaml")));
    if let Some(p) = dest.parent() {
        let _ = fs::create_dir_all(p);
    }
    if let Err(e) = fs::write(&dest, &yaml_text) {
        return json_err(500, format!("Write {}: {e}", dest.display()));
    }
    let vars = bp.get_path("audio.variants").and_then(|v| v.as_i64()).map(|n| n as usize).unwrap_or(if kind == "sfx" { 3 } else { 1 });
    let rep = match build_audio_asset(&bp, &dist_dir, vars) {
        Ok(r) => r,
        Err(e) => return json_err(500, e),
    };
    let _ = generate_assets_manifest(&dist_dir);
    state.lock().unwrap().log("INFO", "audio", format!("Saved & rebuilt audio '{id}' ({:.2}s, {}ms)", rep.duration_sec, rep.duration_ms));
    let meta = fs::read_to_string(dist_dir.join("audio").join(id).join("audio.json"))
        .ok()
        .and_then(|t| parse_json(&t).ok())
        .unwrap_or(Value::Null);
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("id", Value::Str(id.to_string()));
    out.insert("report", rep.to_value());
    out.insert("meta", meta);
    out.insert("wav_url", Value::Str(format!("/dist/audio/{id}/{id}.wav?t={}", now_unix())));
    json_ok(out)
}

fn api_batch_audio(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    let t0 = Instant::now();
    match build_all_audio(&assets_dir, &dist_dir, 3) {
        Ok(reps) => {
            let total_wavs: usize = reps.iter().map(|r| 1 + r.variants.len()).sum();
            state.lock().unwrap().log("INFO", "audio", format!("Batch synthesized {} audio blueprints ({total_wavs} WAVs) in {}ms", reps.len(), t0.elapsed().as_millis()));
            let mut out = Value::empty_map();
            out.insert("ok", Value::Bool(true));
            out.insert("count", Value::Int(reps.len() as i64));
            out.insert("total_wavs", Value::Int(total_wavs as i64));
            out.insert("duration_ms", Value::Int(t0.elapsed().as_millis() as i64));
            json_ok(out)
        }
        Err(e) => json_err(500, e),
    }
}

fn api_delete_audio(id: &str, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    let Ok(path) = resolve_audio_path(id, &assets_dir) else {
        return json_err(404, format!("Audio '{id}' not found"));
    };
    let _ = fs::remove_file(&path);
    let _ = fs::remove_dir_all(dist_dir.join("audio").join(id));
    let _ = generate_assets_manifest(&dist_dir);
    state.lock().unwrap().log("INFO", "audio", format!("Deleted audio '{id}'"));
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    json_ok(out)
}

fn api_audition_instrument_note(req: &HttpRequest) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = parse_json(&body_str).unwrap_or_else(|_| Value::empty_map());
    let inst = payload.get_str("instrument", "guzheng");
    let hz = payload.get_f32("freq_hz", 587.33).clamp(80.0, 2200.0);
    let dur = payload.get_f32("duration", 0.75).clamp(0.15, 2.0);
    let mono = render_instrument_note(
        &inst,
        NoteParams {
            freq_hz: hz,
            duration_sec: dur,
            velocity: 0.9,
            brightness: 0.78,
            vibrato: 0.52,
            seed: 42,
        },
    );
    let peak = mono.iter().map(|s| s.abs()).fold(0.0f32, f32::max).max(1e-5);
    let scale = 0.85 / peak;
    let l: Vec<f32> = mono.iter().map(|&s| (s * scale).clamp(-0.95, 0.95)).collect();
    let r = l.clone();
    let buf = AudioBuffer {
        sample_rate: SAMPLE_RATE,
        left: l,
        right: r,
        loop_seam_diff: 0.0,
        peak_db: -1.4,
        rms_db: -14.0,
    };
    let wav_bytes = encode_wav_stereo(&buf);
    (200, "audio/wav", wav_bytes)
}

fn api_import_external_mesh(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = match parse_json(&body_str) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("Invalid JSON: {e}")),
    };
    let id = payload.get_str("id", "");
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return json_err(400, "Invalid asset id");
    }
    let filename = payload.get_str("filename", "mesh.glb");
    let ext = Path::new(&filename)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("glb")
        .to_lowercase();
    if !matches!(ext.as_str(), "obj" | "glb") {
        return json_err(400, "Only .obj and .glb files are supported");
    }
    let b64 = payload.get_str("data_base64", "");
    let bytes = match decode_base64(b64.trim()) {
        Ok(b) if !b.is_empty() => b,
        Ok(_) => return json_err(400, "Empty mesh file payload"),
        Err(e) => return json_err(400, format!("Base64 decode error: {e}")),
    };
    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    let mesh_dir = assets_dir.join("meshes");
    let _ = fs::create_dir_all(&mesh_dir);
    let mesh_path = mesh_dir.join(format!("{id}.{ext}"));
    if let Err(e) = fs::write(&mesh_path, &bytes) {
        return json_err(500, format!("Write mesh: {e}"));
    }

    let name = payload.get_str("name", &id);
    let shader = payload.get_str("shader", "cloth");
    let color = payload.get_str("color", "#D8A954");
    let target_h = payload.get_f32("target_height", 1.25).clamp(0.2, 4.0) as f64;

    let mut bp = Value::empty_map();
    bp.insert("id", Value::Str(id.clone()));
    bp.insert("name", Value::Str(name));
    bp.insert("category", Value::Str("external".into()));
    bp.insert("description", Value::Str(format!("导入外部 .{ext} 模型国风化渲染资产")));
    bp.insert("dye_preset", Value::Str("qingyun".into()));
    let mut em = Value::empty_map();
    em.insert("path", Value::Str(format!("assets/meshes/{id}.{ext}")));
    em.insert("target_height", Value::Float(target_h));
    em.insert("shader", Value::Str(shader));
    em.insert("color", Value::Str(color));
    em.insert("outline", Value::Bool(true));
    bp.insert("external_mesh", em);

    let resolved = match resolve_inline_blueprint(&bp, &assets_dir) {
        Ok(v) => v,
        Err(e) => return json_err(400, e),
    };
    let model = match compile_blueprint(&resolved) {
        Ok(m) => m,
        Err(e) => {
            let _ = fs::remove_file(&mesh_path);
            return json_err(400, format!("Mesh parse/compile failed: {e}"));
        }
    };
    let bp_path = assets_dir.join("custom").join(format!("{id}.yaml"));
    if let Err(e) = save_blueprint(&bp, &bp_path) {
        return json_err(500, e);
    }
    let build_now = payload.get_bool("build_now", true);
    let mut rep_val = Value::Null;
    if build_now {
        let mut cfg = BuildConfig::default();
        cfg.ssaa = Some(2);
        if let Ok(rep) = build_asset_pack(&model, &dist_dir, &cfg) {
            let _ = refresh_showcase_from_dist(&dist_dir);
            let _ = generate_assets_manifest(&dist_dir);
            rep_val = rep.to_value();
        }
    }
    state.lock().unwrap().log("INFO", "import", format!("Imported external .{ext} -> '{id}' ({} tris)", model.triangle_count()));
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("id", Value::Str(id));
    out.insert("yaml", Value::Str(bp.to_yaml()));
    out.insert("ir", model.to_ir_value());
    out.insert("report", rep_val);
    json_ok(out)
}

fn api_list_maps(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    let catalog = discover_maps(&assets_dir);
    let mut items = Vec::with_capacity(catalog.len());
    for (id, path) in &catalog {
        if let Ok((m, _)) = load_map(id, &assets_dir) {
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

fn api_get_map(id: &str, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

fn api_create_map(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

fn api_save_map(id: &str, req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

fn api_batch_maps(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

fn api_delete_map(id: &str, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

fn api_test_map_path(req: &HttpRequest) -> (u16, &'static str, Vec<u8>) {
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

fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let val = |c: u8| -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity((clean.len() * 3) / 4);
    let mut buf = 0u32;
    let mut bits = 0u8;
    for b in clean {
        if b == b'=' {
            break;
        }
        let v = val(b).ok_or_else(|| format!("Invalid base64 char '{}'", b as char))?;
        buf = (buf << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

fn serve_safe_subpath(base: &Path, rel: &str) -> (u16, &'static str, Vec<u8>) {
    let mut clean = PathBuf::new();
    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(p) => clean.push(p),
            Component::CurDir => {}
            _ => return json_err(400, "Invalid path traversal"),
        }
    }
    serve_file(&base.join(clean))
}

fn serve_file(path: &Path) -> (u16, &'static str, Vec<u8>) {
    let Ok(bytes) = fs::read(path) else {
        return (404, "text/plain; charset=utf-8", format!("Not found: {}", path.display()).into_bytes());
    };
    let mime = match path.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "application/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "yaml" | "yml" => "text/yaml; charset=utf-8",
        "png" => "image/png",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "glb" => "model/gltf-binary",
        "obj" => "text/plain; charset=utf-8",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    };
    (200, mime, bytes)
}

fn dir_size_bytes(dir: &Path) -> u64 {
    let Ok(rd) = fs::read_dir(dir) else { return 0; };
    let mut total = 0u64;
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            total += dir_size_bytes(&p);
        } else if let Ok(m) = e.metadata() {
            total += m.len();
        }
    }
    total
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(b) = u8::from_str_radix(hex, 16) {
                    out.push(b);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
