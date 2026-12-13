//! REST API handlers for declarative pure-Rust Guofeng BGM & SFX audio studio.

use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::audio::{
    audio_options_catalog, build_all_audio, build_audio_asset, discover_audio_blueprints,
    encode_wav_stereo, load_audio_blueprint, render_instrument_note, resolve_audio_path,
    save_audio_blueprint, save_wav_stereo, scaffold_audio_blueprint, synthesize_audio_blueprint,
    validate_audio_blueprint, AudioBuffer, NoteParams, SAMPLE_RATE,
};
use crate::core::data::{parse_json, parse_yaml, Value};
use crate::render::manifest::generate_assets_manifest;

use super::http::{json_err, json_ok, HttpRequest};
use super::{now_unix, ConsoleState};

pub(super) fn api_list_audio(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

/// Synthesize any audio blueprint ID directly in-memory to stereo WAV bytes for instant Studio audition.
pub(super) fn api_audio_wav(id: &str, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let assets_dir = state.lock().unwrap().assets_dir.clone();
    let clean_id = id.trim_end_matches(".wav");
    let (bp, _) = match load_audio_blueprint(clean_id, &assets_dir) {
        Ok(v) => v,
        Err(e) => return json_err(404, e),
    };
    let buf = match synthesize_audio_blueprint(&bp, 0) {
        Ok(b) => b,
        Err(e) => return json_err(500, e),
    };
    (200, "audio/wav", encode_wav_stereo(&buf))
}

pub(super) fn api_get_audio(id: &str, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

pub(super) fn api_create_audio(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

pub(super) fn api_render_audio_inline(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

pub(super) fn api_save_audio(id: &str, req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

pub(super) fn api_batch_audio(state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

pub(super) fn api_delete_audio(id: &str, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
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

pub(super) fn api_audition_instrument_note(req: &HttpRequest) -> (u16, &'static str, Vec<u8>) {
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
