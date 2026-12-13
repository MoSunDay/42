//! CUI build, batch, 3D/pack export, ANSI preview, report, UI kit, and dual-modal audit commands.

use std::path::PathBuf;

use crate::builders::compile_blueprint;
use crate::core::blueprint::{load_blueprint, resolve_inline_blueprint};
use crate::core::cache::{compute_blueprint_build_hash, BuildCache};
use crate::core::data::Value;
use crate::render::audit::run_full_quality_audit;
use crate::render::exporter::{
    build_asset_pack, generate_acceptance_report, refresh_showcase_from_dist, BuildConfig,
};
use crate::render::glb::{export_glb, export_obj};
use crate::render::manifest::{export_engine_pack, generate_assets_manifest};
use crate::render::rasterizer::{
    compute_camera_framing, render_ansi_preview, render_model_frame, RenderOptions,
};
use crate::render::ui_gen::build_xianmeng_ui_kit;

use super::batch::run_batch_manifest;
use super::{CuiContext, CuiResult};

pub(super) fn cmd_build(ctx: &CuiContext, args: &[String]) -> CuiResult {
    let mut target = ctx.active_id.clone();
    let mut cfg = BuildConfig::default();
    let mut force = false;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--size" | "-s" if i + 1 < args.len() => {
                cfg.frame_size = args[i + 1].parse().ok();
                i += 2;
            }
            "--dirs" | "-d" if i + 1 < args.len() => {
                cfg.directions = args[i + 1].parse().ok();
                i += 2;
            }
            "--ssaa" if i + 1 < args.len() => {
                cfg.ssaa = args[i + 1].parse().ok();
                i += 2;
            }
            "--no-3d" => {
                cfg.export_3d = false;
                i += 1;
            }
            "--force" | "-f" => {
                force = true;
                i += 1;
            }
            other if !other.starts_with('-') && i == 0 => {
                target = Some(other.to_string());
                i += 1;
            }
            _ => i += 1,
        }
    }
    let Some(tid) = target else {
        return CuiResult::err("Usage: build <asset_id> [--size 160] [--dirs 8] [--ssaa 2] [--force]");
    };
    let bp = match ctx.active_raw.as_ref() {
        Some(raw) if ctx.active_id.as_deref() == Some(tid.as_str()) => {
            match resolve_inline_blueprint(raw, &ctx.assets_dir) {
                Ok(v) => v,
                Err(e) => return CuiResult::err(e),
            }
        }
        _ => match load_blueprint(&tid, &ctx.assets_dir) {
            Ok((v, _)) => v,
            Err(e) => return CuiResult::err(e),
        },
    };
    let aid = bp.get_str("id", &tid);
    let hash = compute_blueprint_build_hash(
        &bp,
        cfg.frame_size,
        cfg.directions,
        cfg.animations.as_deref(),
        cfg.ssaa,
        cfg.export_3d,
    );
    let mut cache = BuildCache::load(&ctx.dist_dir);
    if !force && cache.is_valid_hit(&aid, &hash, &ctx.dist_dir) {
        let e = cache.entries.get(&aid).unwrap();
        let mut m = Value::empty_map();
        m.insert("asset_id", Value::Str(aid.clone()));
        m.insert("cached", Value::Bool(true));
        m.insert("total_frames", Value::Int(e.total_frames as i64));
        return CuiResult::ok(
            format!("Cache hit for '{aid}' (0ms — unchanged blueprint, use --force to rebuild)"),
            m,
        );
    }
    let model = match compile_blueprint(&bp) {
        Ok(m) => m,
        Err(e) => return CuiResult::err(e),
    };
    match build_asset_pack(&model, &ctx.dist_dir, &cfg) {
        Ok(rep) => {
            cache.record(&rep.asset_id, hash, rep.total_frames, rep.triangles, rep.vertices, rep.files.clone());
            let _ = cache.save(&ctx.dist_dir);
            let _ = refresh_showcase_from_dist(&ctx.dist_dir);
            let msg = format!(
                "Built '{}' ({}) in {}ms — {} frames, {} tris, {} files -> {} (showcase + report refreshed)",
                rep.asset_id,
                rep.name,
                rep.duration_ms,
                rep.total_frames,
                rep.triangles,
                rep.files.len(),
                rep.out_dir.display()
            );
            CuiResult::ok(msg, rep.to_value())
        }
        Err(e) => CuiResult::err(e),
    }
}

pub(super) fn cmd_batch(ctx: &CuiContext, args: &[String]) -> CuiResult {
    let mut force = false;
    let mut manifest = ctx.assets_dir.join("batch_starter_pack.yaml");
    for a in args {
        if a == "--force" || a == "-f" {
            force = true;
        } else if !a.starts_with('-') {
            manifest = PathBuf::from(a);
        }
    }
    match run_batch_manifest(&manifest, &ctx.assets_dir, &ctx.dist_dir, force, |_, _, _| {}) {
        Ok(bs) => {
            let total_frames: usize = bs.reports.iter().map(|r| r.total_frames).sum();
            let msg = format!(
                "Batch complete: {} assets ({} rebuilt, {} cached), {} rendered frames in {:.2}s",
                bs.reports.len(),
                bs.rebuilt,
                bs.cached,
                total_frames,
                bs.duration_ms as f64 / 1000.0
            );
            let mut data = Value::empty_map();
            data.insert("count", Value::Int(bs.reports.len() as i64));
            data.insert("rebuilt", Value::Int(bs.rebuilt as i64));
            data.insert("cached", Value::Int(bs.cached as i64));
            data.insert("total_frames", Value::Int(total_frames as i64));
            data.insert("duration_ms", Value::Int(bs.duration_ms as i64));
            data.insert("reports", Value::Seq(bs.reports.iter().map(|r| r.to_value()).collect()));
            CuiResult::ok(msg, data)
        }
        Err(e) => CuiResult::err(e),
    }
}

pub(super) fn cmd_export_3d(ctx: &CuiContext, args: &[String]) -> CuiResult {
    let target = args.first().map(|s| s.as_str()).or(ctx.active_id.as_deref());
    let Some(tid) = target else {
        return CuiResult::err("Usage: export-3d <asset_id>");
    };
    let (bp, _) = match load_blueprint(tid, &ctx.assets_dir) {
        Ok(v) => v,
        Err(e) => return CuiResult::err(e),
    };
    let model = match compile_blueprint(&bp) {
        Ok(m) => m,
        Err(e) => return CuiResult::err(e),
    };
    let out_dir = ctx.dist_dir.join(&model.asset_id);
    let glb_p = out_dir.join(format!("{}.glb", model.asset_id));
    let obj_p = out_dir.join(format!("{}.obj", model.asset_id));
    if let Err(e) = export_glb(&model, &glb_p, None, 0) {
        return CuiResult::err(e);
    }
    if let Err(e) = export_obj(&model, &obj_p, None, 0) {
        return CuiResult::err(e);
    }
    CuiResult::ok(
        format!("Exported 3D meshes:\n  GLB: {}\n  OBJ: {}", glb_p.display(), obj_p.display()),
        Value::Null,
    )
}

pub(super) fn cmd_preview(ctx: &CuiContext, args: &[String]) -> CuiResult {
    let mut target = ctx.active_id.clone();
    let mut yaw = 14.0f32;
    let mut cols = 42u32;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--yaw" if i + 1 < args.len() => {
                yaw = args[i + 1].parse().unwrap_or(14.0);
                i += 2;
            }
            "--cols" if i + 1 < args.len() => {
                cols = args[i + 1].parse().unwrap_or(42);
                i += 2;
            }
            other if !other.starts_with('-') && i == 0 => {
                target = Some(other.to_string());
                i += 1;
            }
            _ => i += 1,
        }
    }
    let Some(tid) = target else {
        return CuiResult::err("Usage: preview <asset_id> [--yaw 15] [--cols 42]");
    };
    let (bp, _) = match load_blueprint(&tid, &ctx.assets_dir) {
        Ok(v) => v,
        Err(e) => return CuiResult::err(e),
    };
    let model = match compile_blueprint(&bp) {
        Ok(m) => m,
        Err(e) => return CuiResult::err(e),
    };
    let framing = compute_camera_framing(&model, 24.0);
    let img = render_model_frame(
        &model,
        Some("idle"),
        0,
        framing,
        RenderOptions {
            width: 128,
            height: 128,
            yaw_deg: yaw,
            pitch_deg: 24.0,
            ssaa: 1,
            outline_px: 1.0,
            shadow: true,
            bloom: true,
        },
    );
    CuiResult::ok(render_ansi_preview(&img, cols), Value::Null)
}

pub(super) fn cmd_report(ctx: &CuiContext) -> CuiResult {
    match generate_acceptance_report(&ctx.dist_dir) {
        Ok(p) => {
            let _ = generate_assets_manifest(&ctx.dist_dir);
            CuiResult::ok(
                format!("Generated HTML acceptance report & assets_manifest.json: {}", p.display()),
                Value::Null,
            )
        }
        Err(e) => CuiResult::err(e),
    }
}

pub(super) fn cmd_manifest(ctx: &CuiContext) -> CuiResult {
    match generate_assets_manifest(&ctx.dist_dir) {
        Ok((p, m)) => {
            let vis = m.get_path("counts.visual").and_then(|v| v.as_i64()).unwrap_or(0);
            let aud = m.get_path("counts.audio").and_then(|v| v.as_i64()).unwrap_or(0);
            CuiResult::ok(format!("Generated {} ({vis} visual, {aud} audio)", p.display()), m)
        }
        Err(e) => CuiResult::err(e),
    }
}

pub(super) fn cmd_export_pack(ctx: &CuiContext, args: &[String]) -> CuiResult {
    let mut target = "game-client".to_string();
    let mut out_dir: Option<PathBuf> = None;
    let mut include_3d = false;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--target" | "-t" if i + 1 < args.len() => {
                target = args[i + 1].to_lowercase();
                i += 2;
            }
            "--out" | "-o" if i + 1 < args.len() => {
                out_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--with-3d" => {
                include_3d = true;
                i += 1;
            }
            _ => i += 1,
        }
    }
    let dest = out_dir.unwrap_or_else(|| ctx.dist_dir.join("export_packs").join(&target));
    match export_engine_pack(&ctx.dist_dir, &dest, &target, include_3d) {
        Ok(s) => {
            let mb = s.total_bytes as f64 / (1024.0 * 1024.0);
            let msg = format!(
                "Exported '{target}' asset pack -> {} ({} visual, {} audio, {} files, {:.2} MB, SHA256SUMS.txt verified)",
                s.out_dir.display(),
                s.visual_count,
                s.audio_count,
                s.copied_files,
                mb
            );
            CuiResult::ok(msg, s.to_value())
        }
        Err(e) => CuiResult::err(e),
    }
}

pub(super) fn cmd_ui(ctx: &CuiContext) -> CuiResult {
    match build_xianmeng_ui_kit(&ctx.dist_dir) {
        Ok(rep) => {
            let msg = format!(
                "Built Guofeng UI 9-Slice Kit ({} files, ui_slices.json) in {}ms -> {}",
                rep.files.len(),
                rep.duration_ms,
                rep.out_dir.display()
            );
            CuiResult::ok(msg, rep.to_value())
        }
        Err(e) => CuiResult::err(e),
    }
}

pub(super) fn cmd_audit(ctx: &CuiContext) -> CuiResult {
    match run_full_quality_audit(&ctx.dist_dir) {
        Ok(rep) => {
            let mut lines = vec![format!(
                "4-Modal Audit {}: Visual {}/{} PASS | Audio {}/{} PASS | Map {}/{} PASS | ItemBinding {}/{} PASS | {} warnings ({}ms) -> {}",
                if rep.ok { "PASSED" } else { "FAILED" },
                rep.visual_passed,
                rep.visual_total,
                rep.audio_passed,
                rep.audio_total,
                rep.map_passed,
                rep.map_total,
                rep.item_binding_passed,
                rep.item_binding_total,
                rep.warnings_count,
                rep.duration_ms,
                rep.report_path.display()
            )];
            for it in &rep.items {
                if !it.ok || !it.warnings.is_empty() {
                    lines.push(format!(
                        "  [{}] ({}) {} — {} {}",
                        if it.ok { "WARN" } else { "FAIL" },
                        it.modality,
                        it.id,
                        it.errors.join("; "),
                        it.warnings.join("; ")
                    ));
                }
            }
            let mut r = CuiResult::ok(lines.join("\n"), rep.to_value());
            r.ok = rep.ok;
            r
        }
        Err(e) => CuiResult::err(e),
    }
}
