//! Automated Dual Visual + Audio Quality Gate (`xianforge audit` -> `dist/audit_report.json`).
//!
//! Verifies EVERY built visual asset (atlas.json, non-empty PNG coverage, sprite sheet integrity,
//! border-clipping warnings, GLB magic/version header) AND EVERY built audio asset (audio.json,
//! RIFF/WAVE header, Peak < -0.5 dBFS zero-clipping, RMS non-silence, BGM loop seam < 0.02).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use xianforge_core::audio::synthesize_audio_blueprint;
use xianforge_core::skill_icons::{
    render_skill_icon_rgba, render_status_icon_rgba, ALL_SKILL_AND_PASSIVE_ICON_IDS,
    ALL_STATUS_ICON_IDS,
};

use crate::builders::compile_blueprint;
use crate::core::blueprint::load_blueprint;
use crate::core::data::{parse_json, parse_yaml, Value};
use crate::render::physics_audit::{audit_blueprint_3d_physics, audit_sheet_cell_borders};
use crate::render::vfx_studio::SKILL_VFX_TABLE;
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
    pub item_binding_total: usize,
    pub item_binding_passed: usize,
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
        m.insert("item_binding_total", Value::Int(self.item_binding_total as i64));
        m.insert("item_binding_passed", Value::Int(self.item_binding_passed as i64));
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
    let mut item_binding_total = 0usize;
    let mut item_binding_passed = 0usize;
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
        let mut clipped_cells_total = 0usize;
        let assets_dir = dist_dir.parent().map(|p| p.join("assets"));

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

        // Check every animation sprite sheet referenced in atlas.json (+ per-cell 8-dir border clipping)
        let frame_sz = atlas.get_i64("frame_size", 0).max(0) as u32;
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
                            if matches!(cat.as_str(), "character" | "creature" | "mount") && frame_sz >= 32 {
                                let (clipped, worst) = audit_sheet_cell_borders(&img, frame_sz, frame_sz);
                                clipped_cells_total += clipped;
                                if clipped > 0 && aname == "dead" && worst > 0.36 {
                                    errs.push(format!("Sheet '{sh}' has {clipped} severely clipped dead cells (worst={:.0}%)", worst * 100.0));
                                } else if clipped > 0 {
                                    warns.push(format!("Sheet '{sh}' has {clipped} border-clipped cells (worst={:.0}%)", worst * 100.0));
                                }
                            }
                        }
                        Err(e) => errs.push(format!("Corrupt sheet '{sh}': {e}")),
                    }
                }
            }
        }

        // Automated 3D physical pose gate (grounded dead, centered shadow, flat weapon, revive continuity, 5-face rig)
        let mut phys_tag = "";
        if let Some(ref adir) = assets_dir {
            let phys = audit_blueprint_3d_physics(fname, &cat, adir);
            if phys.checked {
                phys_tag = if phys.errors.is_empty() { " phys=PASS" } else { " phys=FAIL" };
                errs.extend(phys.errors);
                warns.extend(phys.warnings);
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
            metrics: format!("cat={cat} cov={coverage_pct:.1}% sheets={sheets_checked} clip={clipped_cells_total}{phys_tag}"),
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
        let mut loaded_maps: Vec<crate::maps::MapData> = Vec::new();
        for mdir in mdirs {
            let mid = mdir.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let mp = mdir.join("map.json");
            if !mp.is_file() {
                continue;
            }
            map_total += 1;
            let mut errs = Vec::new();
            let mut metrics = String::new();
            for req_png in ["preview.png", "minimap.png", "collision.png"] {
                let p = mdir.join(req_png);
                if !p.is_file() {
                    errs.push(format!("Missing {req_png}"));
                } else if let Err(e) = RgbaImage::load_png(&p) {
                    errs.push(format!("Corrupt {req_png}: {e}"));
                }
            }
            match fs::read_to_string(&mp).and_then(|t| parse_json(&t).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))) {
                Ok(v) => {
                    match crate::maps::MapData::from_value(&v) {
                        Ok(md) => {
                            let c = crate::maps::analyze_map_connectivity(&md);
                            metrics = format!(
                                "{}x{} walk={}/{} ({:.1}%) islands={} props={} regions={}",
                                md.width,
                                md.height,
                                c.walkable_cells,
                                c.total_cells,
                                c.walkable_pct,
                                c.islands,
                                md.props.len(),
                                md.regions.len()
                            );
                            errs.extend(c.errors);
                            errs.extend(md.validate_map_details());
                            if c.islands != 1 {
                                errs.push(format!("Expected 1 connected walkable island, found {}", c.islands));
                            }
                            if visual_total > 0 {
                                for prop in &md.props {
                                    let atlas = dist_dir.join(&prop.asset_id).join("atlas.json");
                                    if !atlas.is_file() {
                                        errs.push(format!("Prop '{}' references unbuilt asset '{}'", prop.label, prop.asset_id));
                                    }
                                }
                            }
                            loaded_maps.push(md);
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
        if loaded_maps.len() > 1 && loaded_maps.iter().any(|m| m.id == "map_changan_city") {
            let map_refs: Vec<&crate::maps::MapData> = loaded_maps.iter().collect();
            let topo_errs = crate::maps::validate_world_portal_graph(&map_refs, "map_changan_city");
            let topo_ok = topo_errs.is_empty();
            map_total += 1;
            if topo_ok {
                map_passed += 1;
            }
            items.push(AuditItemResult {
                id: "world_portal_topology".into(),
                modality: "map".into(),
                ok: topo_ok,
                metrics: format!("maps={} hub=map_changan_city bidirectional=true", loaded_maps.len()),
                errors: topo_errs,
                warnings: Vec::new(),
            });
        }
    }

    // 4. Skill VFX + Procedural Icons + Combat SFX Launch Gate (34 VFX + 52 Icons + 30 SFX)
    if let Some(assets_dir) = dist_dir.parent().map(|p| p.join("assets")) {
        if assets_dir.join("vfx").is_dir() {
            visual_total += 1;
            let mut errs = Vec::new();
            let mut vfx_ids_seen = HashSet::new();
            let mut checked_vfx = 0usize;
            let mut checked_sfx = HashSet::new();

            for meta in SKILL_VFX_TABLE {
                if !vfx_ids_seen.insert(meta.vfx_id) {
                    errs.push(format!("Duplicate VFX ID '{}' in SKILL_VFX_TABLE", meta.vfx_id));
                }
                match load_blueprint(meta.vfx_id, &assets_dir) {
                    Ok((bp, _)) => {
                        let frames = bp
                            .get("vfx")
                            .and_then(|v| v.get("frames"))
                            .and_then(|v| v.as_i64())
                            .or_else(|| {
                                bp.get("animations")
                                    .and_then(|a| a.get("play"))
                                    .and_then(|p| p.get("frames"))
                                    .and_then(|v| v.as_i64())
                            })
                            .unwrap_or(0);
                        if frames < 16 {
                            errs.push(format!("VFX '{}' frames={frames} < 16 minimum", meta.vfx_id));
                        }
                        match compile_blueprint(&bp) {
                            Ok(m) => {
                                if m.triangle_count() == 0 {
                                    errs.push(format!("VFX '{}' compiled with 0 triangles", meta.vfx_id));
                                } else {
                                    checked_vfx += 1;
                                }
                            }
                            Err(e) => errs.push(format!("VFX '{}' compile error: {e}", meta.vfx_id)),
                        }
                    }
                    Err(e) => errs.push(format!("Missing VFX '{}': {e}", meta.vfx_id)),
                }

                // Verify mapped combat SFX exists and synthesizes cleanly (non-silent, non-clipping)
                if checked_sfx.insert(meta.sfx_id) {
                    let sfx_path = assets_dir.join("audio").join("sfx").join(format!("{}.yaml", meta.sfx_id));
                    if !sfx_path.is_file() {
                        errs.push(format!("Missing mapped SFX '{}' for '{}'", meta.sfx_id, meta.vfx_id));
                    } else if let Ok(txt) = fs::read_to_string(&sfx_path) {
                        match parse_yaml(&txt).and_then(|v| synthesize_audio_blueprint(&v, 0)) {
                            Ok(buf) => {
                                let peak = buf.peak_db;
                                let rms = buf.rms_db;
                                if peak >= -0.4 {
                                    errs.push(format!("SFX '{}' clipping risk peak={peak:.2} dBFS", meta.sfx_id));
                                }
                                if rms < -45.0 {
                                    errs.push(format!("SFX '{}' too quiet rms={rms:.2} dBFS", meta.sfx_id));
                                }
                            }
                            Err(e) => errs.push(format!("SFX '{}' synth failed: {e}", meta.sfx_id)),
                        }
                    }
                }
            }

            // Verify all 30 procedural skill/passive icons + 22 status micro-icons (non-blank + unique)
            let mut icon_hashes = HashSet::new();
            for &id in ALL_SKILL_AND_PASSIVE_ICON_IDS {
                let img = render_skill_icon_rgba(id, 64);
                if img.non_transparent_pixels() < 2_500 {
                    errs.push(format!("Skill icon '{id}' blank or under-filled"));
                }
                let mut h: u64 = 0xcbf29ce484222325;
                for &b in &img.data {
                    h ^= b as u64;
                    h = h.wrapping_mul(0x100000001b3);
                }
                if !icon_hashes.insert(h) {
                    errs.push(format!("Skill icon '{id}' collided with another icon"));
                }
            }
            let mut status_hashes = HashSet::new();
            for &st in ALL_STATUS_ICON_IDS {
                let img = render_status_icon_rgba(st, 32);
                if img.non_transparent_pixels() < 600 {
                    errs.push(format!("Status icon '{st}' blank or under-filled"));
                }
                let mut h: u64 = 0xcbf29ce484222325;
                for &b in &img.data {
                    h ^= b as u64;
                    h = h.wrapping_mul(0x100000001b3);
                }
                if !status_hashes.insert(h) {
                    errs.push(format!("Status icon '{st}' collided with another status icon"));
                }
            }

            let gate_ok = errs.is_empty();
            if gate_ok {
                visual_passed += 1;
            }
            items.push(AuditItemResult {
                id: "skill_vfx_icons_audio_gate".into(),
                modality: "visual".into(),
                ok: gate_ok,
                metrics: format!(
                    "vfx={}/{} icons={}+{} sfx={} min_frames>=16 zero_reuse=true",
                    checked_vfx,
                    SKILL_VFX_TABLE.len(),
                    ALL_SKILL_AND_PASSIVE_ICON_IDS.len(),
                    ALL_STATUS_ICON_IDS.len(),
                    checked_sfx.len(),
                ),
                errors: errs,
                warnings: Vec::new(),
            });

            // 5. XianEquip 3D Paper-Doll & Anti-Clipping Quality Gate (4 plain heroes × 36 styles × 6-slot + burn combos)
            visual_total += 1;
            let pd_item = crate::render::paperdoll_audit::run_paperdoll_quality_gate(&assets_dir);
            if pd_item.ok {
                visual_passed += 1;
            }
            warnings_count += pd_item.warnings.len();
            items.push(pd_item);

            // 5b. XianMotion Cross-Repo Coverage, Zero Color-Clone, Zero Dead Param & Zero SFX Drift Gate
            visual_total += 1;
            let xm_item = crate::render::motion_audit::run_xianmotion_cross_repo_gate(&assets_dir);
            if xm_item.ok {
                visual_passed += 1;
            }
            warnings_count += xm_item.warnings.len();
            items.push(xm_item);
        }

        // 6. XianItem Cross-Crate ItemBinding 4th Modality Gate (ItemCatalog <-> assets/items <-> game-client <-> WASM budget)
        if assets_dir.join("items").is_dir() {
            if let Some(repo_root) = dist_dir.parent() {
                for ib_item in crate::render::item_binding_audit::run_item_binding_audit(repo_root, &assets_dir) {
                    item_binding_total += 1;
                    if ib_item.ok {
                        item_binding_passed += 1;
                    }
                    warnings_count += ib_item.warnings.len();
                    items.push(ib_item);
                }
            }
        }
    }

    let ok = visual_passed == visual_total
        && audio_passed == audio_total
        && map_passed == map_total
        && item_binding_passed == item_binding_total;
    let report_path = dist_dir.join("audit_report.json");
    let rep = AuditReport {
        ok,
        visual_total,
        visual_passed,
        audio_total,
        audio_passed,
        map_total,
        map_passed,
        item_binding_total,
        item_binding_passed,
        warnings_count,
        duration_ms: t0.elapsed().as_millis() as u64,
        report_path: report_path.clone(),
        items,
    };
    fs::write(&report_path, rep.to_value().to_json_pretty() + "\n").map_err(|e| e.to_string())?;
    Ok(rep)
}
