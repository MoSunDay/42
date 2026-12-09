//! Declarative CUI Guofeng Audio & Music Synthesis Engine (100% Pure Rust, Zero Samples).
//!
//! Manages declarative YAML audio blueprints in `assets/audio/`, physical-modeling synthesis,
//! 44.1kHz 16-bit stereo RIFF/WAVE encoding, variant generation, and `dist/audio/<id>/audio.json` export.

pub use xianforge_core::audio::{composer, instruments, ALL_INSTRUMENTS, ALL_SCALES};

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use rayon::prelude::*;

use crate::core::data::{parse_yaml, Value};
use crate::render::manifest::generate_assets_manifest;

pub use composer::{synthesize_audio_blueprint, AudioBuffer};
pub use instruments::{render_instrument_note, NoteParams, SAMPLE_RATE};


#[derive(Debug, Clone)]
pub struct AudioBuildReport {
    pub audio_id: String,
    pub name: String,
    pub kind: String,
    pub duration_sec: f32,
    pub peak_db: f32,
    pub rms_db: f32,
    pub loop_seam_diff: f32,
    pub variants: Vec<String>,
    pub out_dir: PathBuf,
    pub duration_ms: u64,
}

impl AudioBuildReport {
    pub fn to_value(&self) -> Value {
        let mut m = Value::empty_map();
        m.insert("audio_id", Value::Str(self.audio_id.clone()));
        m.insert("name", Value::Str(self.name.clone()));
        m.insert("kind", Value::Str(self.kind.clone()));
        m.insert("duration_sec", Value::Float(((self.duration_sec as f64) * 1000.0).round() / 1000.0));
        m.insert("peak_db", Value::Float(((self.peak_db as f64) * 100.0).round() / 100.0));
        m.insert("rms_db", Value::Float(((self.rms_db as f64) * 100.0).round() / 100.0));
        m.insert("loop_seam_diff", Value::Float(((self.loop_seam_diff as f64) * 10000.0).round() / 10000.0));
        m.insert("variants", Value::Seq(self.variants.iter().cloned().map(Value::Str).collect()));
        m.insert("out_dir", Value::Str(self.out_dir.to_string_lossy().into_owned()));
        m.insert("duration_ms", Value::Int(self.duration_ms as i64));
        m
    }
}

pub fn audio_options_catalog() -> Value {
    let mut m = Value::empty_map();
    let list = |arr: &[&str]| Value::Seq(arr.iter().map(|s| Value::Str((*s).into())).collect());
    m.insert("instruments", list(ALL_INSTRUMENTS));
    m.insert("scales", list(ALL_SCALES));
    m.insert("kinds", list(&["bgm", "sfx"]));
    m.insert("sfx_layer_types", list(&["sweep", "noise_burst", "wind_whoosh", "bell_modal", "pluck", "impact", "chime_arp"]));
    m
}

pub fn discover_audio_blueprints(assets_dir: &Path) -> BTreeMap<String, PathBuf> {
    let mut out = BTreeMap::new();
    let root = assets_dir.join("audio");
    if !root.is_dir() {
        return out;
    }
    collect_audio(&root, &mut out);
    out
}

fn collect_audio(dir: &Path, out: &mut BTreeMap<String, PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return; };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            collect_audio(&p, out);
            continue;
        }
        let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
        if !matches!(ext.as_str(), "yaml" | "yml" | "json") {
            continue;
        }
        if let Ok(text) = fs::read_to_string(&p) {
            if let Ok(val) = parse_yaml(&text) {
                if let Some(id) = val.get("id").and_then(|v| v.as_str()) {
                    if val.get("audio").is_some() || val.get_str("category", "") == "audio" {
                        out.insert(id.to_string(), p);
                    }
                }
            }
        }
    }
}

pub fn resolve_audio_path(target: &str, assets_dir: &Path) -> Result<PathBuf, String> {
    let p = PathBuf::from(target);
    if p.is_file() {
        return Ok(p);
    }
    let rel = assets_dir.join("audio").join(target);
    if rel.is_file() {
        return Ok(rel);
    }
    let catalog = discover_audio_blueprints(assets_dir);
    if let Some(found) = catalog.get(target) {
        return Ok(found.clone());
    }
    for (aid, path) in catalog {
        if aid == target || path.file_stem().and_then(|s| s.to_str()) == Some(target) {
            return Ok(path);
        }
    }
    Err(format!("Audio blueprint not found: '{target}' in {}/audio", assets_dir.display()))
}

pub fn load_audio_blueprint(target: &str, assets_dir: &Path) -> Result<(Value, PathBuf), String> {
    let path = resolve_audio_path(target, assets_dir)?;
    let text = fs::read_to_string(&path).map_err(|e| format!("Read {}: {e}", path.display()))?;
    let val = parse_yaml(&text)?;
    Ok((val, path))
}

pub fn save_audio_blueprint(bp: &Value, dest: &Path) -> Result<(), String> {
    if let Some(p) = dest.parent() {
        fs::create_dir_all(p).map_err(|e| format!("mkdir {}: {e}", p.display()))?;
    }
    fs::write(dest, bp.to_yaml()).map_err(|e| format!("write {}: {e}", dest.display()))
}

pub fn validate_audio_blueprint(bp: &Value) -> Vec<String> {
    let mut errs = Vec::new();
    let id = bp.get_str("id", "");
    if id.is_empty() {
        errs.push("Missing 'id'".into());
    }
    let Some(audio) = bp.get("audio") else {
        errs.push("Missing 'audio' section".into());
        return errs;
    };
    let kind = audio.get_str("kind", "");
    if !matches!(kind.as_str(), "bgm" | "sfx") {
        errs.push(format!("Invalid audio.kind '{kind}' (must be 'bgm' or 'sfx')"));
    }
    if kind == "bgm" {
        let bpm = audio.get_f32("bpm", 0.0);
        if !(30.0..=240.0).contains(&bpm) {
            errs.push(format!("bgm bpm={bpm} out of range [30..240]"));
        }
        let tracks = audio.get("tracks").and_then(|v| v.as_seq()).map(|s| s.len()).unwrap_or(0);
        if tracks == 0 {
            errs.push("bgm must define at least 1 track in audio.tracks".into());
        }
    } else if kind == "sfx" {
        let dur = audio.get_f32("duration", 0.0);
        if !(0.05..=10.0).contains(&dur) {
            errs.push(format!("sfx duration={dur} out of range [0.05..10.0]"));
        }
        let layers = audio.get("layers").and_then(|v| v.as_seq()).map(|s| s.len()).unwrap_or(0);
        if layers == 0 {
            errs.push("sfx must define at least 1 layer in audio.layers".into());
        }
    }
    errs
}

pub fn scaffold_audio_blueprint(
    kind: &str,
    id: &str,
    name: &str,
    scale: Option<&str>,
    bpm: Option<f32>,
) -> Result<Value, String> {
    let mut root = Value::empty_map();
    root.insert("id", Value::Str(id.to_string()));
    root.insert("name", Value::Str(name.to_string()));
    root.insert("category", Value::Str("audio".into()));

    let mut audio = Value::empty_map();
    match kind.to_lowercase().as_str() {
        "bgm" => {
            root.insert("tags", Value::Seq(vec![Value::Str("bgm".into()), Value::Str("xianxia".into())]));
            audio.insert("kind", Value::Str("bgm".into()));
            audio.insert("bpm", Value::Float(bpm.unwrap_or(92.0) as f64));
            audio.insert("beats_per_bar", Value::Int(4));
            audio.insert("bars", Value::Int(8));
            audio.insert("root_midi", Value::Int(62));
            audio.insert("scale", Value::Str(scale.unwrap_or("pentatonic_gong").into()));
            audio.insert("loop", Value::Bool(true));
            audio.insert("reverb", Value::Float(0.32));
            audio.insert("reverb_room", Value::Float(0.74));
            audio.insert("master_gain", Value::Float(0.90));
            audio.insert("seed", Value::Int(2026));

            let mut t1 = Value::empty_map();
            t1.insert("name", Value::Str("主奏古筝".into()));
            t1.insert("instrument", Value::Str("guzheng".into()));
            t1.insert("volume", Value::Float(0.82));
            t1.insert("pan", Value::Float(-0.22));
            t1.insert("octave", Value::Int(0));
            t1.insert("brightness", Value::Float(0.74));
            t1.insert("pattern", Value::Str("1 2 3 5 6 5 3 2 | 1 - 5 3 2 1 - 0 | 3 5 6 +1 6 5 3 5 | 2 - 3 2 1 - 0 0".into()));

            let mut t2 = Value::empty_map();
            t2.insert("name", Value::Str("仙笛和声".into()));
            t2.insert("instrument", Value::Str("dizi".into()));
            t2.insert("volume", Value::Float(0.54));
            t2.insert("pan", Value::Float(0.28));
            t2.insert("octave", Value::Int(1));
            t2.insert("vibrato", Value::Float(0.55));
            t2.insert("pattern", Value::Str("5 - - 3 | 1 - - 0 | 6 - 5 3 | 2 - 1 -".into()));

            let mut t3 = Value::empty_map();
            t3.insert("name", Value::Str("古琴低音".into()));
            t3.insert("instrument", Value::Str("guqin".into()));
            t3.insert("volume", Value::Float(0.58));
            t3.insert("pan", Value::Float(0.0));
            t3.insert("octave", Value::Int(-1));
            t3.insert("pattern", Value::Str("1 - - - | 5 - - - | 6 - - - | 5 - 1 -".into()));

            audio.insert("tracks", Value::Seq(vec![t1, t2, t3]));
        }
        "sfx" => {
            root.insert("tags", Value::Seq(vec![Value::Str("sfx".into()), Value::Str("combat".into())]));
            audio.insert("kind", Value::Str("sfx".into()));
            audio.insert("duration", Value::Float(0.65));
            audio.insert("reverb", Value::Float(0.18));
            audio.insert("master_gain", Value::Float(0.92));
            audio.insert("seed", Value::Int(42));

            let mut l1 = Value::empty_map();
            l1.insert("type", Value::Str("wind_whoosh".into()));
            l1.insert("cutoff_hz", Value::Float(2400.0));
            l1.insert("duration", Value::Float(0.28));
            l1.insert("gain", Value::Float(0.70));

            let mut l2 = Value::empty_map();
            l2.insert("type", Value::Str("bell_modal".into()));
            l2.insert("base_hz", Value::Float(920.0));
            l2.insert("delay", Value::Float(0.05));
            l2.insert("duration", Value::Float(0.55));
            l2.insert("gain", Value::Float(0.65));

            audio.insert("layers", Value::Seq(vec![l1, l2]));
        }
        other => return Err(format!("Unsupported audio scaffold kind '{other}' (use 'bgm' or 'sfx')")),
    }
    root.insert("audio", audio);
    Ok(root)
}

/// Encode stereo 44.1kHz 16-bit PCM into a standard RIFF/WAVE binary byte buffer.
pub fn encode_wav_stereo(buf: &AudioBuffer) -> Vec<u8> {
    let n_frames = buf.left.len().min(buf.right.len());
    let num_channels: u16 = 2;
    let bits_per_sample: u16 = 16;
    let byte_rate: u32 = buf.sample_rate * num_channels as u32 * (bits_per_sample as u32 / 8);
    let block_align: u16 = num_channels * (bits_per_sample / 8);
    let data_bytes: u32 = (n_frames as u32) * (block_align as u32);
    let riff_size: u32 = 36 + data_bytes;

    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&num_channels.to_le_bytes());
    out.extend_from_slice(&buf.sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits_per_sample.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());

    for i in 0..n_frames {
        let sl = (buf.left[i].clamp(-1.0, 1.0) * 32767.0).round() as i16;
        let sr = (buf.right[i].clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&sl.to_le_bytes());
        out.extend_from_slice(&sr.to_le_bytes());
    }
    out
}

pub fn save_wav_stereo(buf: &AudioBuffer, path: &Path) -> Result<(), String> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p).map_err(|e| format!("mkdir {}: {e}", p.display()))?;
    }
    let bytes = encode_wav_stereo(buf);
    fs::write(path, bytes).map_err(|e| format!("write {}: {e}", path.display()))
}

/// Build an audio blueprint to `dist/audio/<id>/` (primary `.wav` + optional SFX variants + `audio.json`).
pub fn build_audio_asset(
    bp: &Value,
    dist_dir: &Path,
    variants: usize,
) -> Result<AudioBuildReport, String> {
    let t0 = Instant::now();
    let errs = validate_audio_blueprint(bp);
    if !errs.is_empty() {
        return Err(format!("Validation failed: {}", errs.join("; ")));
    }
    let audio_id = bp.get_str("id", "unnamed_audio");
    let name = bp.get_str("name", &audio_id);
    let audio_sec = bp.get("audio").unwrap();
    let kind = audio_sec.get_str("kind", "bgm").to_lowercase();
    let loop_flag = kind == "bgm" && audio_sec.get_bool("loop", true);

    let out_dir = dist_dir.join("audio").join(&audio_id);
    fs::create_dir_all(&out_dir).map_err(|e| format!("mkdir {}: {e}", out_dir.display()))?;

    let primary = synthesize_audio_blueprint(bp, 0)?;
    let wav_name = format!("{audio_id}.wav");
    save_wav_stereo(&primary, &out_dir.join(&wav_name))?;

    let mut variant_files = Vec::new();
    let num_vars = if kind == "sfx" { variants.max(1) } else { 1 };
    for v in 1..num_vars {
        let vbuf = synthesize_audio_blueprint(bp, v as u64)?;
        let vname = format!("{audio_id}_v{v}.wav");
        save_wav_stereo(&vbuf, &out_dir.join(&vname))?;
        variant_files.push(vname);
    }

    let waveform = primary.waveform_preview(180);
    let mut meta = Value::empty_map();
    meta.insert("audio_id", Value::Str(audio_id.clone()));
    meta.insert("name", Value::Str(name.clone()));
    meta.insert("kind", Value::Str(kind.clone()));
    meta.insert("wav", Value::Str(wav_name));
    meta.insert("variants", Value::Seq(variant_files.iter().cloned().map(Value::Str).collect()));
    meta.insert("sample_rate", Value::Int(primary.sample_rate as i64));
    meta.insert("channels", Value::Int(2));
    meta.insert("loop", Value::Bool(loop_flag));
    meta.insert("duration_sec", Value::Float(((primary.duration_sec() as f64) * 1000.0).round() / 1000.0));
    meta.insert("peak_db", Value::Float(((primary.peak_db as f64) * 100.0).round() / 100.0));
    meta.insert("rms_db", Value::Float(((primary.rms_db as f64) * 100.0).round() / 100.0));
    meta.insert("loop_seam_diff", Value::Float(((primary.loop_seam_diff as f64) * 10000.0).round() / 10000.0));
    if kind == "bgm" {
        meta.insert("bpm", Value::Float(audio_sec.get_f32("bpm", 96.0) as f64));
        meta.insert("scale", Value::Str(audio_sec.get_str("scale", "pentatonic_gong")));
        meta.insert("bars", Value::Int(audio_sec.get_i64("bars", 8)));
        meta.insert("loop_start_sec", Value::Float(0.0));
        meta.insert("loop_end_sec", Value::Float(((primary.duration_sec() as f64) * 1000.0).round() / 1000.0));
    }
    if let Some(tags) = bp.get("tags") {
        meta.insert("tags", tags.clone());
    }
    if let Some(maps) = bp.get("maps") {
        meta.insert("maps", maps.clone());
    }
    meta.insert("waveform", Value::Seq(waveform.into_iter().map(|x| Value::Float(x as f64)).collect()));

    fs::write(out_dir.join("audio.json"), meta.to_json_pretty() + "\n")
        .map_err(|e| format!("write audio.json: {e}"))?;

    Ok(AudioBuildReport {
        audio_id,
        name,
        kind,
        duration_sec: primary.duration_sec(),
        peak_db: primary.peak_db,
        rms_db: primary.rms_db,
        loop_seam_diff: primary.loop_seam_diff,
        variants: variant_files,
        out_dir,
        duration_ms: t0.elapsed().as_millis() as u64,
    })
}

/// Parallel batch-synthesize all declarative audio blueprints in `assets/audio/` and refresh `assets_manifest.json`.
pub fn build_all_audio(
    assets_dir: &Path,
    dist_dir: &Path,
    sfx_variants: usize,
) -> Result<Vec<AudioBuildReport>, String> {
    let catalog = discover_audio_blueprints(assets_dir);
    let items: Vec<(String, PathBuf)> = catalog.into_iter().collect();
    let results: Result<Vec<AudioBuildReport>, String> = items
        .par_iter()
        .map(|(id, _)| {
            let (bp, _) = load_audio_blueprint(id, assets_dir)?;
            let vars = bp
                .get("audio")
                .and_then(|a| a.get("variants"))
                .and_then(|v| v.as_i64())
                .map(|n| n as usize)
                .unwrap_or(sfx_variants);
            build_audio_asset(&bp, dist_dir, vars)
        })
        .collect();
    let reports = results?;
    let _ = generate_assets_manifest(dist_dir);
    Ok(reports)
}
