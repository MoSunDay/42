//! Parallel incremental batch manifest runner with SHA-256 build caching.

use std::fs;
use std::path::Path;
use std::time::Instant;

use crate::builders::compile_blueprint;
use crate::core::blueprint::load_blueprint;
use crate::core::cache::{compute_blueprint_build_hash, BuildCache};
use crate::core::data::{parse_yaml, Value};
use crate::render::exporter::{
    build_asset_pack, generate_acceptance_report, generate_showcase_grid, BuildConfig, BuildReport,
};
use crate::render::manifest::generate_assets_manifest;
use crate::render::rasterizer::{compute_camera_framing, render_model_frame, RenderOptions};
use crate::render::RgbaImage;

#[derive(Debug, Clone)]
pub struct BatchSummary {
    pub reports: Vec<BuildReport>,
    pub rebuilt: usize,
    pub cached: usize,
    pub duration_ms: u64,
}

/// Execute a batch YAML manifest with SHA-256 incremental build caching (skips unchanged assets!).
pub fn run_batch_manifest<F>(
    manifest_path: &Path,
    assets_dir: &Path,
    dist_dir: &Path,
    force: bool,
    mut on_progress: F,
) -> Result<BatchSummary, String>
where
    F: FnMut(usize, usize, &str),
{
    let t0 = Instant::now();
    let text = fs::read_to_string(manifest_path)
        .map_err(|e| format!("Read manifest {}: {e}", manifest_path.display()))?;
    let manifest = parse_yaml(&text)?;
    let defaults = manifest.get("defaults").cloned().unwrap_or_else(Value::empty_map);
    let def_ssaa = defaults.get_i64("ssaa", 2) as u32;
    let def_3d = defaults.get_bool("export_3d", true);

    let entries = manifest
        .get("assets")
        .and_then(|v| v.as_seq())
        .ok_or_else(|| "Manifest missing 'assets' sequence".to_string())?;

    let total = entries.len();
    let mut cache = BuildCache::load(dist_dir);
    let mut reports = Vec::with_capacity(total);
    let mut showcase_items = Vec::with_capacity(total);
    let mut rebuilt = 0usize;
    let mut cached = 0usize;

    for (idx, entry) in entries.iter().enumerate() {
        let aid = entry.get_str("asset", "");
        if aid.is_empty() {
            continue;
        }
        on_progress(idx, total, &aid);
        let (bp, _) = load_blueprint(&aid, assets_dir)?;
        let cfg = BuildConfig {
            frame_size: entry.get("frame_size").and_then(|v| v.as_i64()).map(|x| x as u32),
            directions: entry.get("directions").and_then(|v| v.as_i64()).map(|x| x as usize),
            animations: entry.get_string_list("animations"),
            ssaa: Some(entry.get_i64("ssaa", def_ssaa as i64) as u32),
            export_3d: entry.get_bool("export_3d", def_3d),
        };
        let hash = compute_blueprint_build_hash(
            &bp,
            cfg.frame_size,
            cfg.directions,
            cfg.animations.as_deref(),
            cfg.ssaa,
            cfg.export_3d,
        );

        if !force && cache.is_valid_hit(&aid, &hash, dist_dir) {
            cached += 1;
            let ce = cache.entries.get(&aid).unwrap();
            let cat = bp.get_str("category", "item");
            let name = bp.get_str("name", &aid);
            reports.push(BuildReport {
                asset_id: aid.clone(),
                name: name.clone(),
                category: cat.clone(),
                out_dir: dist_dir.join(&aid),
                duration_ms: 0,
                total_frames: ce.total_frames,
                triangles: ce.triangles,
                vertices: ce.vertices,
                files: ce.files.clone(),
            });
            if let Ok(sc_img) = RgbaImage::load_png(&dist_dir.join(&aid).join("preview.png")) {
                showcase_items.push((aid.clone(), cat, name, sc_img));
            }
            on_progress(idx + 1, total, &aid);
            continue;
        }

        rebuilt += 1;
        let model = compile_blueprint(&bp)?;
        let rep = build_asset_pack(&model, dist_dir, &cfg)?;
        cache.record(&rep.asset_id, hash, rep.total_frames, rep.triangles, rep.vertices, rep.files.clone());

        let framing = compute_camera_framing(&model, 24.0);
        let yaw = match model.category.as_str() {
            "item" => 18.0,
            "scene" => 26.0,
            _ => 10.0,
        };
        let sc_img = render_model_frame(
            &model,
            Some(if model.category == "vfx" { "play" } else { "idle" }),
            if model.category == "vfx" { 3 } else { 0 },
            framing,
            RenderOptions {
                width: 160,
                height: 160,
                yaw_deg: yaw,
                pitch_deg: if model.category == "item" { 20.0 } else { 24.0 },
                ssaa: 2,
                outline_px: if model.category == "vfx" { 0.0 } else { 1.1 },
                shadow: !matches!(model.category.as_str(), "vfx" | "item") && model.scene_type != "tile_ground",
                bloom: true,
            },
        );
        showcase_items.push((model.asset_id.clone(), model.category.clone(), model.name.clone(), sc_img));
        reports.push(rep);
        on_progress(idx + 1, total, &aid);
    }

    let _ = cache.save(dist_dir);
    let need_index = rebuilt > 0
        || !dist_dir.join("starter_pack_showcase.png").is_file()
        || !dist_dir.join("acceptance_report.html").is_file();
    if need_index {
        if !showcase_items.is_empty() {
            let _ = generate_showcase_grid(dist_dir, &showcase_items);
        }
        let _ = generate_acceptance_report(dist_dir);
    }
    let _ = generate_assets_manifest(dist_dir);

    Ok(BatchSummary {
        reports,
        rebuilt,
        cached,
        duration_ms: t0.elapsed().as_millis() as u64,
    })
}
