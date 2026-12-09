//! Automated Dual Visual + Audio Quality Gate (`xianforge audit` -> `dist/audit_report.json`).
//!
//! Verifies EVERY built visual asset (atlas.json, non-empty PNG coverage, sprite sheet integrity,
//! border-clipping warnings, GLB magic/version header) AND EVERY built audio asset (audio.json,
//! RIFF/WAVE header, Peak < -0.5 dBFS zero-clipping, RMS non-silence, BGM loop seam < 0.02).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::core::data::{parse_json, Value};
use crate::render::RgbaImage;

#[derive(Debug, Clone)]
pub struct AuditItemResult {
    pub id: String,
    pub modality: String, // "visual" | "audio"
    pub ok: bool,
    pub metrics: String,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl AuditItemResult {
    pub fn to_value(&self) -> Value {
        let mut m = Value::empty_map();
        m.insert("id", Value::Str(self.id.clone()));
        m.insert("modality", Value::Str(self.modality.clone()));
        m.insert("ok", Value::Bool(self.ok));
        m.insert("metrics", Value::Str(self.metrics.clone()));
        m.insert("errors", Value::Seq(self.errors.iter().cloned().map(Value::Str).collect()));
        m.insert("warnings", Value::Seq(self.warnings.iter().cloned().map(Value::Str).collect()));
        m
    }
}

#[derive(Debug, Clone)]
pub struct AuditReport {
    pub ok: bool,
    pub visual_total: usize,
    pub visual_passed: usize,
    pub audio_total: usize,
    pub audio_passed: usize,
    pub map_total: usize,
    pub map_passed: usize,
    pub warnings_count: usize,
    pub duration_ms: u64,
    pub report_path: PathBuf,
    pub items: Vec<AuditItemResult>,
}

impl AuditReport {
    pub fn to_value(&self) -> Value {
        let mut m = Value::empty_map();
        m.insert("ok", Value::Bool(self.ok));
        m.insert("visual_total", Value::Int(self.visual_total as i64));
        m.insert("visual_passed", Value::Int(self.visual_passed as i64));
        m.insert("audio_total", Value::Int(self.audio_total as i64));
        m.insert("audio_passed", Value::Int(self.audio_passed as i64));
        m.insert("map_total", Value::Int(self.map_total as i64));
        m.insert("map_passed", Value::Int(self.map_passed as i64));
        m.insert("warnings_count", Value::Int(self.warnings_count as i64));
        m.insert("duration_ms", Value::Int(self.duration_ms as i64));
        m.insert("report_path", Value::Str(self.report_path.to_string_lossy().into_owned()));
        m.insert("items", Value::Seq(self.items.iter().map(|i| i.to_value()).collect()));
        m
    }
}

pub fn run_full_quality_audit(dist_dir: &Path) -> Result<AuditReport, String> {
    let t0 = Instant::now();
    let mut items = Vec::new();
    let mut visual_total = 0usize;
    let mut visual_passed = 0usize;
    let mut audio_total = 0usize;
    let mut audio_passed = 0usize;
    let mut map_total = 0usize;
    let mut map_passed = 0usize;
    let mut warnings_count = 0usize;

    // 1. Audit Visual Assets
    let mut dirs: Vec<PathBuf> = fs::read_dir(dist_dir)
        .map_err(|e| format!("read_dir {}: {e}", dist_dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();

    for dir in dirs {
        let fname = dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if fname == "audio" || fname == "maps" || fname == "export_packs" || fname.starts_with('.') {
            continue;
        }
        let atlas_p = dir.join("atlas.json");
        if !atlas_p.is_file() {
            continue;
        }
        visual_total += 1;
        let mut errs = Vec::new();
        let mut warns = Vec::new();
        let mut coverage_pct = 0.0f32;
        let mut sheets_checked = 0usize;

        let atlas = match fs::read_to_string(&atlas_p).and_then(|t| parse_json(&t).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))) {
            Ok(v) => v,
            Err(e) => {
                errs.push(format!("Invalid atlas.json: {e}"));
                Value::empty_map()
            }
        };
        let cat = atlas.get_str("category", "item");

        // Check preview.png non-empty pixel coverage & border clipping
        let prev_p = dir.join("preview.png");
        if prev_p.is_file() {
            match RgbaImage::load_png(&prev_p) {
                Ok(img) => {
                    let total_px = (img.width * img.height).max(1) as f32;
                    let non_tr = img.non_transparent_pixels() as f32;
                    coverage_pct = (non_tr / total_px) * 100.0;
                    if coverage_pct < 1.5 {
                        errs.push(format!("preview.png nearly empty ({coverage_pct:.2}% coverage)"));
                    }
                    // Border clipping check (skip for full-bleed UI contact sheet / tile_ground)
                    if cat != "ui" && cat != "scene" {
                        let mut border_hits = 0u32;
                        for x in 0..img.width {
                            if img.get_pixel(x, 0)[3] > 200 { border_hits += 1; }
                            if img.get_pixel(x, img.height - 1)[3] > 200 { border_hits += 1; }
                        }
                        for y in 0..img.height {
                            if img.get_pixel(0, y)[3] > 200 { border_hits += 1; }
                            if img.get_pixel(img.width - 1, y)[3] > 200 { border_hits += 1; }
                        }
                        if border_hits > img.width / 2 {
                            warns.push(format!("High border pixel touch ({border_hits} px) — check camera framing"));
                        }
                    }
                }
                Err(e) => errs.push(format!("Corrupt preview.png: {e}")),
            }
        } else {
            errs.push("Missing preview.png".into());
        }

        // Check every animation sprite sheet referenced in atlas.json
        if let Some(amap) = atlas.get("animations").and_then(|v| v.as_map()) {
            for (aname, av) in amap {
                let sh = av.get_str("sheet", "");
                if sh.is_empty() {
                    continue;
                }
                let sp = dir.join(&sh);
                if !sp.is_file() {
                    errs.push(format!("Missing sheet '{sh}' for anim '{aname}'"));
                } else {
                    match RgbaImage::load_png(&sp) {
                        Ok(img) => {
                            sheets_checked += 1;
                            if img.non_transparent_pixels() < 100 {
                                errs.push(format!("Sheet '{sh}' appears empty"));
                            }
                        }
                        Err(e) => errs.push(format!("Corrupt sheet '{sh}': {e}")),
                    }
                }
            }
        }

        // Check GLB magic header if exported
        let glb_p = dir.join(format!("{fname}.glb"));
        if glb_p.is_file() {
            if let Ok(b) = fs::read(&glb_p) {
                if b.len() < 20 || &b[0..4] != b"glTF" || u32::from_le_bytes([b[4], b[5], b[6], b[7]]) != 2 {
                    errs.push("Invalid binary glTF 2.0 header".into());
                }
            }
        }

        // Check ui_slices.json for UI kit
        if cat == "ui" {
            let sp = dir.join("ui_slices.json");
            if !sp.is_file() {
                errs.push("UI kit missing ui_slices.json".into());
            }
        }

        let ok = errs.is_empty();
        if ok {
            visual_passed += 1;
        }
        warnings_count += warns.len();
        items.push(AuditItemResult {
            id: fname.to_string(),
            modality: "visual".into(),
            ok,
            metrics: format!("cat={cat} cov={coverage_pct:.1}% sheets={sheets_checked}"),
            errors: errs,
            warnings: warns,
        });
    }

    // 2. Audit Audio Assets
    let audio_root = dist_dir.join("audio");
    if audio_root.is_dir() {
        let mut adirs: Vec<PathBuf> = fs::read_dir(&audio_root)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        adirs.sort();

        for adir in adirs {
            let aid = adir.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let meta_p = adir.join("audio.json");
            if !meta_p.is_file() {
                continue;
            }
            audio_total += 1;
            let mut errs = Vec::new();
            let warns: Vec<String> = Vec::new();
            let mut kind = "bgm".to_string();
            let mut peak_db = 0.0f32;
            let mut rms_db = -99.0f32;
            let mut seam = 0.0f32;

            match fs::read_to_string(&meta_p).and_then(|t| parse_json(&t).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))) {
                Ok(meta) => {
                    kind = meta.get_str("kind", "bgm");
                    peak_db = meta.get_f32("peak_db", 0.0);
                    rms_db = meta.get_f32("rms_db", -99.0);
                    seam = meta.get_f32("loop_seam_diff", 0.0);
                    let wav_name = meta.get_str("wav", &format!("{aid}.wav"));
                    let wav_p = adir.join(&wav_name);
                    if !wav_p.is_file() {
                        errs.push(format!("Missing WAV '{wav_name}'"));
                    } else if let Ok(bytes) = fs::read(&wav_p) {
                        if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
                            errs.push(format!("Invalid RIFF/WAVE header in '{wav_name}'"));
                        }
                    }
                    if peak_db >= -0.5 {
                        errs.push(format!("Audio clipping risk: peak_db={peak_db:.2} >= -0.5 dBFS"));
                    }
                    if rms_db < -45.0 {
                        errs.push(format!("Audio near-silent: rms_db={rms_db:.2} < -45 dBFS"));
                    }
                    if kind == "bgm" && seam > 0.02 {
                        errs.push(format!("BGM loop seam discontinuity too large: {seam:.4} > 0.02"));
                    }
                }
                Err(e) => errs.push(format!("Invalid audio.json: {e}")),
            }

            let ok = errs.is_empty();
            if ok {
                audio_passed += 1;
            }
            warnings_count += warns.len();
            items.push(AuditItemResult {
                id: aid.to_string(),
                modality: "audio".into(),
                ok,
                metrics: format!("kind={kind} peak={peak_db:.2}dB rms={rms_db:.2}dB seam={seam:.4}"),
                errors: errs,
                warnings: warns,
            });
        }
    }

    // 3. Audit 2.5D Tile & Walkability Maps (`dist/maps/<id>/`)
    let maps_root = dist_dir.join("maps");
    if maps_root.is_dir() {
        let mut mdirs: Vec<PathBuf> = fs::read_dir(&maps_root)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        mdirs.sort();
        for mdir in mdirs {
            let mid = mdir.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let mp = mdir.join("map.json");
            if !mp.is_file() {
                continue;
            }
            map_total += 1;
            let mut errs = Vec::new();
            let mut metrics = String::new();
            if !mdir.join("preview.png").is_file() {
                errs.push("Missing preview.png".into());
            }
            if !mdir.join("collision.png").is_file() {
                errs.push("Missing collision.png".into());
            }
            match fs::read_to_string(&mp).and_then(|t| parse_json(&t).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))) {
                Ok(v) => {
                    match crate::maps::MapData::from_value(&v) {
                        Ok(md) => {
                            let c = crate::maps::analyze_map_connectivity(&md);
                            metrics = format!("{}x{} walk={}/{} ({:.1}%) islands={}", md.width, md.height, c.walkable_cells, c.total_cells, c.walkable_pct, c.islands);
                            errs.extend(c.errors);
                        }
                        Err(e) => errs.push(format!("Invalid map schema: {e}")),
                    }
                }
                Err(e) => errs.push(format!("Invalid map.json: {e}")),
            }
            let ok = errs.is_empty();
            if ok {
                map_passed += 1;
            }
            items.push(AuditItemResult {
                id: mid.to_string(),
                modality: "map".into(),
                ok,
                metrics,
                errors: errs,
                warnings: Vec::new(),
            });
        }
    }

    let ok = visual_passed == visual_total && audio_passed == audio_total && map_passed == map_total;
    let report_path = dist_dir.join("audit_report.json");
    let rep = AuditReport {
        ok,
        visual_total,
        visual_passed,
        audio_total,
        audio_passed,
        map_total,
        map_passed,
        warnings_count,
        duration_ms: t0.elapsed().as_millis() as u64,
        report_path: report_path.clone(),
        items,
    };
    fs::write(&report_path, rep.to_value().to_json_pretty() + "\n").map_err(|e| e.to_string())?;
    Ok(rep)
}
