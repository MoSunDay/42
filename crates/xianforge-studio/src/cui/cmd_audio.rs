//! CUI `audio` subcommand group (declarative Guofeng BGM & SFX catalog, scaffolding, validation, build).

use std::fs;
use std::time::Instant;

use crate::audio::{
    audio_options_catalog, build_all_audio, build_audio_asset, discover_audio_blueprints,
    load_audio_blueprint, resolve_audio_path, save_audio_blueprint, scaffold_audio_blueprint,
    validate_audio_blueprint, ALL_INSTRUMENTS, ALL_SCALES,
};
use crate::core::data::Value;
use crate::render::manifest::generate_assets_manifest;

use super::{CuiContext, CuiResult};

pub(super) fn execute_audio_command(ctx: &mut CuiContext, args: &[String]) -> CuiResult {
    let sub = args.first().map(|s| s.to_lowercase()).unwrap_or_else(|| "list".into());
    let rest = if args.is_empty() { &[] } else { &args[1..] };
    match sub.as_str() {
        "list" | "ls" => {
            let filter = rest.first().map(|s| s.to_lowercase());
            let cat = discover_audio_blueprints(&ctx.assets_dir);
            let mut lines = Vec::new();
            let mut arr = Vec::new();
            for (id, path) in &cat {
                if let Ok((bp, _)) = load_audio_blueprint(id, &ctx.assets_dir) {
                    let kind = bp.get_path("audio.kind").and_then(|v| v.as_str()).unwrap_or("bgm").to_string();
                    if let Some(ref f) = filter {
                        if &kind != f {
                            continue;
                        }
                    }
                    let name = bp.get_str("name", id);
                    let built = ctx.dist_dir.join("audio").join(id).join("audio.json").is_file();
                    let mark = if built { "✓" } else { "·" };
                    lines.push(format!("  [{mark}] {id:<28} {kind:<5} {name}"));
                    let mut item = Value::empty_map();
                    item.insert("id", Value::Str(id.clone()));
                    item.insert("name", Value::Str(name));
                    item.insert("kind", Value::Str(kind));
                    item.insert("built", Value::Bool(built));
                    item.insert("path", Value::Str(path.to_string_lossy().into_owned()));
                    arr.push(item);
                }
            }
            let header = format!("Found {} declarative audio blueprint(s):", arr.len());
            let out = if lines.is_empty() { header } else { format!("{header}\n{}", lines.join("\n")) };
            CuiResult::ok(out, Value::Seq(arr))
        }

        "instruments" | "scales" | "options" => {
            let out = format!(
                "Pure Rust Physical-Modeling Guofeng Instruments ({}):\n  {}\nSupported Scales ({}):\n  {}",
                ALL_INSTRUMENTS.len(),
                ALL_INSTRUMENTS.join(", "),
                ALL_SCALES.len(),
                ALL_SCALES.join(", ")
            );
            CuiResult::ok(out, audio_options_catalog())
        }

        "new" | "create" => {
            if rest.len() < 2 {
                return CuiResult::err("Usage: audio new <bgm|sfx> <id> [name] [--scale pentatonic_gong] [--bpm 92]");
            }
            let kind = rest[0].to_lowercase();
            let id = rest[1].clone();
            let mut name = id.clone();
            let mut scale: Option<String> = None;
            let mut bpm: Option<f32> = None;
            let mut i = 2usize;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--scale" | "-s" if i + 1 < rest.len() => {
                        scale = Some(rest[i + 1].clone());
                        i += 2;
                    }
                    "--bpm" if i + 1 < rest.len() => {
                        bpm = rest[i + 1].parse().ok();
                        i += 2;
                    }
                    other if !other.starts_with('-') && i == 2 => {
                        name = other.to_string();
                        i += 1;
                    }
                    _ => i += 1,
                }
            }
            let bp = match scaffold_audio_blueprint(&kind, &id, &name, scale.as_deref(), bpm) {
                Ok(v) => v,
                Err(e) => return CuiResult::err(e),
            };
            let sub_dir = if kind == "sfx" { "sfx" } else { "bgm" };
            let dest = ctx.assets_dir.join("audio").join(sub_dir).join(format!("{id}.yaml"));
            if let Err(e) = save_audio_blueprint(&bp, &dest) {
                return CuiResult::err(e);
            }
            let mut r = CuiResult::ok(
                format!("Created declarative {kind} audio blueprint '{id}' at {}", dest.display()),
                bp.clone(),
            );
            r.mutated_yaml = Some(bp.to_yaml());
            r
        }

        "validate" => {
            let target = rest.first().map(|s| s.as_str()).unwrap_or("all");
            let ids: Vec<String> = if target == "all" {
                discover_audio_blueprints(&ctx.assets_dir).into_keys().collect()
            } else {
                vec![target.to_string()]
            };
            let mut passed = 0usize;
            let mut failed = 0usize;
            let mut lines = Vec::new();
            for id in ids {
                match load_audio_blueprint(&id, &ctx.assets_dir) {
                    Ok((bp, _)) => {
                        let errs = validate_audio_blueprint(&bp);
                        if errs.is_empty() {
                            passed += 1;
                            let kind = bp.get_path("audio.kind").and_then(|v| v.as_str()).unwrap_or("bgm");
                            lines.push(format!("  [PASS] {id:<28} {kind}"));
                        } else {
                            failed += 1;
                            lines.push(format!("  [FAIL] {id}: {}", errs.join("; ")));
                        }
                    }
                    Err(e) => {
                        failed += 1;
                        lines.push(format!("  [FAIL] {id}: {e}"));
                    }
                }
            }
            let mut d = Value::empty_map();
            d.insert("passed", Value::Int(passed as i64));
            d.insert("failed", Value::Int(failed as i64));
            let mut r = CuiResult::ok(
                format!("Audio validation: {passed} passed, {failed} failed\n{}", lines.join("\n")),
                d,
            );
            r.ok = failed == 0;
            r
        }

        "build" => {
            let Some(target) = rest.first() else {
                return CuiResult::err("Usage: audio build <audio_id> [--variants N]");
            };
            let mut variants: Option<usize> = None;
            let mut i = 1usize;
            while i < rest.len() {
                if matches!(rest[i].as_str(), "--variants" | "-v") && i + 1 < rest.len() {
                    variants = rest[i + 1].parse().ok();
                    i += 2;
                } else {
                    i += 1;
                }
            }
            let (bp, _) = match load_audio_blueprint(target, &ctx.assets_dir) {
                Ok(v) => v,
                Err(e) => return CuiResult::err(e),
            };
            let num_vars = variants.unwrap_or_else(|| {
                bp.get_path("audio.variants").and_then(|v| v.as_i64()).map(|n| n as usize).unwrap_or(1)
            });
            match build_audio_asset(&bp, &ctx.dist_dir, num_vars) {
                Ok(rep) => {
                    let _ = generate_assets_manifest(&ctx.dist_dir);
                    let msg = format!(
                        "Synthesized '{}' ({}, {:.2}s) in {}ms — Peak {:.2} dBFS, RMS {:.2} dBFS, Seam {:.4}, {} variant(s) -> {}",
                        rep.audio_id,
                        rep.kind,
                        rep.duration_sec,
                        rep.duration_ms,
                        rep.peak_db,
                        rep.rms_db,
                        rep.loop_seam_diff,
                        rep.variants.len() + 1,
                        rep.out_dir.display()
                    );
                    CuiResult::ok(msg, rep.to_value())
                }
                Err(e) => CuiResult::err(e),
            }
        }

        "batch" => {
            let mut sfx_vars = 3usize;
            let mut i = 0usize;
            while i < rest.len() {
                if matches!(rest[i].as_str(), "--variants" | "-v") && i + 1 < rest.len() {
                    sfx_vars = rest[i + 1].parse().unwrap_or(3);
                    i += 2;
                } else {
                    i += 1;
                }
            }
            let t0 = Instant::now();
            match build_all_audio(&ctx.assets_dir, &ctx.dist_dir, sfx_vars) {
                Ok(reps) => {
                    let bgms = reps.iter().filter(|r| r.kind == "bgm").count();
                    let sfxs = reps.iter().filter(|r| r.kind == "sfx").count();
                    let total_wavs: usize = reps.iter().map(|r| 1 + r.variants.len()).sum();
                    let msg = format!(
                        "Audio batch complete: {} assets ({bgms} BGM, {sfxs} SFX, {total_wavs} WAV files) synthesized in {:.2}s & indexed in assets_manifest.json",
                        reps.len(),
                        t0.elapsed().as_secs_f64()
                    );
                    let mut d = Value::empty_map();
                    d.insert("count", Value::Int(reps.len() as i64));
                    d.insert("bgm_count", Value::Int(bgms as i64));
                    d.insert("sfx_count", Value::Int(sfxs as i64));
                    d.insert("total_wavs", Value::Int(total_wavs as i64));
                    d.insert("reports", Value::Seq(reps.iter().map(|r| r.to_value()).collect()));
                    CuiResult::ok(msg, d)
                }
                Err(e) => CuiResult::err(e),
            }
        }

        "delete" | "rm" => {
            let Some(target) = rest.first() else {
                return CuiResult::err("Usage: audio delete <audio_id>");
            };
            let path = match resolve_audio_path(target, &ctx.assets_dir) {
                Ok(p) => p,
                Err(e) => return CuiResult::err(e),
            };
            let _ = fs::remove_file(&path);
            let out_dir = ctx.dist_dir.join("audio").join(target);
            if out_dir.is_dir() {
                let _ = fs::remove_dir_all(&out_dir);
            }
            let _ = generate_assets_manifest(&ctx.dist_dir);
            CuiResult::ok(format!("Deleted audio blueprint '{target}'"), Value::Null)
        }

        _ => CuiResult::err(format!(
            "Unknown audio subcommand '{sub}'. Use: audio list|instruments|new|validate|build|batch|delete"
        )),
    }
}
