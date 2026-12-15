//! REST API handlers for builds, batch jobs, CUI execution, VFX studio, UI kit, audit, and pack export.

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use crate::builders::compile_blueprint;
use crate::core::blueprint::{load_blueprint, resolve_inline_blueprint};
use crate::core::cache::{compute_blueprint_build_hash, BuildCache};
use crate::core::data::{parse_json, parse_yaml, Value};
use crate::cui::run_batch_manifest;
use crate::render::audit::run_full_quality_audit;
use crate::render::exporter::{
    build_asset_pack, generate_acceptance_report, refresh_showcase_from_dist, BuildConfig,
};
use crate::render::manifest::{export_engine_pack, generate_assets_manifest};
use crate::render::ui_gen::build_xianmeng_ui_kit;
use crate::render::vfx_studio::{
    export_all_skill_and_status_icons, list_dojo_actors, list_skill_vfx_catalog,
    render_icon_png_by_id, tune_vfx_blueprint,
};

use super::http::{json_err, json_ok, HttpRequest};
use super::{now_unix, ConsoleState, JobRecord};

pub(super) fn api_build_asset(id: &str, req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

pub(super) fn api_start_batch(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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
                    bs.reports.len(), bs.rebuilt, bs.cached, bs.duration_ms as f64 / 1000.0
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

pub(super) fn api_validate_all(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let mut st = state.lock().unwrap();
    let res = st.cui.execute_line("validate all");
    st.log(if res.ok { "INFO" } else { "WARN" }, "validate", format!("Validated all blueprints (ok={})", res.ok));
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(res.ok));
    out.insert("output", Value::Str(res.output));
    out.insert("data", res.data);
    json_ok(out)
}

pub(super) fn api_rebuild_report(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

pub(super) fn api_exec_cui(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

pub(super) fn api_manifest(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let dist_dir = state.lock().unwrap().dist_dir.clone();
    match generate_assets_manifest(&dist_dir) {
        Ok((_, m)) => json_ok(m),
        Err(e) => json_err(500, e),
    }
}

pub(super) fn api_export_pack(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

pub(super) fn api_vfx_skills(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    json_ok(list_skill_vfx_catalog(&assets_dir, &dist_dir))
}

pub(super) fn api_vfx_actors(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let assets_dir = state.lock().unwrap().assets_dir.clone();
    json_ok(list_dojo_actors(&assets_dir))
}

pub(super) fn api_vfx_tune(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = match parse_json(&body_str) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("Invalid JSON: {e}")),
    };
    let vfx_id = payload.get_str("id", "");
    if vfx_id.is_empty() {
        return json_err(400, "Missing 'id' field");
    }
    let save_yaml = payload.get_bool("save", false);
    let assets_dir = state.lock().unwrap().assets_dir.clone();
    match tune_vfx_blueprint(&assets_dir, &vfx_id, &payload, save_yaml) {
        Ok(res) => {
            state.lock().unwrap().log("INFO", "vfx", format!("Tuned VFX '{vfx_id}' (saved={save_yaml})"));
            json_ok(res)
        }
        Err(e) => json_err(400, e),
    }
}

pub(super) fn api_vfx_export_icons(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let dist_dir = state.lock().unwrap().dist_dir.clone();
    match export_all_skill_and_status_icons(&dist_dir) {
        Ok(res) => {
            state.lock().unwrap().log(
                "INFO",
                "vfx",
                format!("Exported {} procedural skill & status icons PNGs", res.get_i64("total_icons", 52)),
            );
            json_ok(res)
        }
        Err(e) => json_err(500, e),
    }
}

pub(super) fn api_vfx_icon(icon_name: &str) -> (u16, &'static str, Vec<u8>) {
    match render_icon_png_by_id(icon_name, 96) {
        Ok(bytes) => (200, "image/png", bytes),
        Err(e) => json_err(400, e),
    }
}

pub(super) fn api_ui_build(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

pub(super) fn api_audit(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

pub(super) fn api_jobs(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let st = state.lock().unwrap();
    let mut m = Value::empty_map();
    m.insert("ok", Value::Bool(true));
    m.insert("jobs", Value::Seq(st.jobs.iter().rev().map(|j| j.to_value()).collect()));
    json_ok(m)
}

pub(super) fn api_logs(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let st = state.lock().unwrap();
    let mut m = Value::empty_map();
    m.insert("ok", Value::Bool(true));
    m.insert("logs", Value::Seq(st.logs.iter().rev().map(|l| l.to_value()).collect()));
    json_ok(m)
}

pub(super) fn api_preview_biomes() -> (u16, &'static str, Vec<u8>) {
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("biomes", crate::render::wysiwyg_preview::list_preview_biome_presets());
    json_ok(out)
}

pub(super) fn api_preview_wysiwyg(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let body = match xianforge_core::parse_json(&String::from_utf8_lossy(&req.body)) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("Invalid JSON body: {e}")),
    };
    let assets_dir = state.lock().unwrap().assets_dir.clone();
    let bp = if let Some(yaml) = body.get("yaml").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
        match xianforge_core::parse_yaml(yaml) {
            Ok(v) => v,
            Err(e) => return json_err(400, format!("Invalid YAML: {e}")),
        }
    } else {
        let id = body.get_str("id", "hero_jianxiake");
        match crate::core::blueprint::load_blueprint(&id, &assets_dir) {
            Ok((v, _)) => v,
            Err(e) => return json_err(404, e),
        }
    };
    let resolved = crate::core::blueprint::resolve_inline_blueprint(&bp, &assets_dir).unwrap_or(bp);
    let model = match crate::builders::compile_blueprint(&resolved) {
        Ok(m) => m,
        Err(e) => return json_err(400, e),
    };
    let p_req = crate::render::wysiwyg_preview::WysiwygPreviewRequest {
        biome_id: body.get_str("biome", "M01"),
        channel: crate::render::wysiwyg_preview::PreviewChannel::parse(&body.get_str("channel", "final")),
        yaw_deg: body.get_f32("yaw_deg", 28.0),
        pitch_deg: body.get_f32("pitch_deg", 18.0),
        width: body.get_i64("width", 320).clamp(64, 1024) as u32,
        height: body.get_i64("height", 320).clamp(64, 1024) as u32,
    };
    let img = if body.get_bool("turntable", false) {
        crate::render::wysiwyg_preview::render_turntable_strip(&model, &p_req, 4)
    } else {
        crate::render::wysiwyg_preview::render_model_wysiwyg_preview(&model, &p_req)
    };
    match img.to_png_bytes() {
        Ok(bytes) => (200, "image/png", bytes),
        Err(e) => json_err(500, e),
    }
}

pub(super) fn api_graph_inspect(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let body = match xianforge_core::parse_json(&String::from_utf8_lossy(&req.body)) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("Invalid JSON body: {e}")),
    };
    let yaml_text = if let Some(y) = body.get("yaml").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
        y.to_string()
    } else {
        let id = body.get_str("id", "");
        let assets_dir = state.lock().unwrap().assets_dir.clone();
        let path = match crate::core::blueprint::resolve_blueprint_path(&id, &assets_dir) {
            Ok(p) => p,
            Err(e) => return json_err(404, e),
        };
        match std::fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) => return json_err(500, format!("Read failed: {e}")),
        }
    };
    match crate::render::wysiwyg_preview::inspect_declarative_graph_yaml(&yaml_text) {
        Ok(v) => json_ok(v),
        Err(e) => json_err(400, e),
    }
}

pub(super) fn api_hot_reload_poll(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let since: u64 = req
        .path
        .split('?')
        .nth(1)
        .and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("since=")))
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    let mut st = state.lock().unwrap();
    let dir = st.assets_dir.clone();
    let _ = st.hot_watcher.poll_changes(&dir);
    let events = st.hot_watcher.events_since(since);
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("events", Value::Seq(events.iter().map(super::hot_reload::HotReloadEvent::to_value).collect()));
    json_ok(out)
}
