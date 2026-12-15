//! CUI asset catalog, validation, inspection, and blueprint CRUD commands.

use std::collections::BTreeMap;
use std::fs;

use crate::builders::compile_blueprint;
use crate::core::blueprint::{
    category_subdir, discover_blueprints, dye_presets_value, load_blueprint, options_catalog,
    resolve_blueprint_path, save_blueprint, scaffold_blueprint, validate_blueprint,
};
use crate::core::data::Value;
use crate::core::palette::dye_presets;

use super::{CuiContext, CuiResult};

pub(super) fn cmd_list(ctx: &CuiContext, args: &[String]) -> CuiResult {
    let filter_cat = args.first().map(|s| s.to_lowercase());
    let catalog = discover_blueprints(&ctx.assets_dir);
    let mut lines = Vec::new();
    let mut arr = Vec::new();
    for (id, path) in &catalog {
        let target = path.to_string_lossy();
        if let Ok((bp, _)) = load_blueprint(&target, &ctx.assets_dir) {
            let cat = bp.get_str("category", "unknown");
            if let Some(ref fc) = filter_cat {
                if &cat != fc {
                    continue;
                }
            }
            let name = bp.get_str("name", id);
            let built = ctx.dist_dir.join(id).join("atlas.json").exists();
            let mark = if built { "✓" } else { "·" };
            lines.push(format!("  [{mark}] {id:<24} {cat:<10} {name}"));
            let mut item = Value::empty_map();
            item.insert("id", Value::Str(id.clone()));
            item.insert("name", Value::Str(name));
            item.insert("category", Value::Str(cat));
            item.insert("built", Value::Bool(built));
            item.insert("path", Value::Str(path.to_string_lossy().into_owned()));
            arr.push(item);
        }
    }
    let header = format!("Found {} blueprint(s):", arr.len());
    let out = if lines.is_empty() {
        header
    } else {
        format!("{header}\n{}", lines.join("\n"))
    };
    CuiResult::ok(out, Value::Seq(arr))
}

pub(super) fn cmd_presets() -> CuiResult {
    let presets = dye_presets();
    let mut lines = vec!["Available Guofeng Dye Presets:".to_string()];
    for (name, map) in &presets {
        let pri = map.get("primary").map(|s| s.as_str()).unwrap_or("");
        let sec = map.get("secondary").map(|s| s.as_str()).unwrap_or("");
        let acc = map.get("accent").map(|s| s.as_str()).unwrap_or("");
        lines.push(format!("  - {name:<10} primary={pri} secondary={sec} accent={acc}"));
    }
    let mut data = Value::empty_map();
    data.insert("dye_presets", dye_presets_value());
    data.insert("options", options_catalog());
    CuiResult::ok(lines.join("\n"), data)
}

pub(super) fn cmd_use(ctx: &mut CuiContext, args: &[String]) -> CuiResult {
    let Some(target) = args.first() else {
        return CuiResult::err("Usage: use <asset_id>");
    };
    if let Err(e) = ctx.select_asset(target) {
        return CuiResult::err(e);
    }
    ctx.compile_active_result(format!(
        "Selected active blueprint '{}'",
        ctx.active_id.as_deref().unwrap_or("")
    ))
}

pub(super) fn cmd_validate(ctx: &CuiContext, args: &[String]) -> CuiResult {
    if args.iter().any(|a| a == "--strict-graphs") {
        let (passed, errors, data) = crate::server::hot_reload::validate_all_declarative_graphs(&ctx.assets_dir);
        let summary = if errors.is_empty() {
            format!("Strict declarative graph validation PASSED: {passed} graphs verified (0 errors)")
        } else {
            format!("Strict declarative graph validation FAILED: {passed} passed, {} failed
  {}", errors.len(), errors.join("
  "))
        };
        let mut r = CuiResult::ok(summary, data);
        r.ok = errors.is_empty();
        return r;
    }
    let target = args.first().map(|s| s.as_str()).unwrap_or("all");
    let targets: Vec<(String, String)> = if target == "all" {
        discover_blueprints(&ctx.assets_dir)
            .into_iter()
            .map(|(id, p)| (id, p.to_string_lossy().into_owned()))
            .collect()
    } else {
        vec![(target.to_string(), target.to_string())]
    };
    let mut ok_count = 0usize;
    let mut err_count = 0usize;
    let mut lines = Vec::new();
    let mut details = Vec::new();
    for (id, load_target) in targets {
        let mut row = Value::empty_map();
        row.insert("id", Value::Str(id.clone()));
        match load_blueprint(&load_target, &ctx.assets_dir) {
            Ok((bp, _)) => {
                let errs = validate_blueprint(&bp);
                if !errs.is_empty() {
                    err_count += 1;
                    lines.push(format!("  [FAIL] {id}: {}", errs.join("; ")));
                    row.insert("ok", Value::Bool(false));
                    row.insert("errors", Value::Seq(errs.into_iter().map(Value::Str).collect()));
                } else {
                    match compile_blueprint(&bp) {
                        Ok(m) => {
                            ok_count += 1;
                            lines.push(format!(
                                "  [PASS] {id:<24} {:<10} {:>4} tris  {:>3} parts  {:>2} bones",
                                m.category,
                                m.triangle_count(),
                                m.parts.len(),
                                m.bones.len()
                            ));
                            row.insert("ok", Value::Bool(true));
                            row.insert("triangles", Value::Int(m.triangle_count() as i64));
                            row.insert("parts", Value::Int(m.parts.len() as i64));
                        }
                        Err(e) => {
                            err_count += 1;
                            lines.push(format!("  [FAIL] {id}: compile error: {e}"));
                            row.insert("ok", Value::Bool(false));
                            row.insert("errors", Value::Seq(vec![Value::Str(e)]));
                        }
                    }
                }
            }
            Err(e) => {
                err_count += 1;
                lines.push(format!("  [FAIL] {id}: {e}"));
                row.insert("ok", Value::Bool(false));
                row.insert("errors", Value::Seq(vec![Value::Str(e)]));
            }
        }
        details.push(row);
    }
    let summary = format!("Validation complete: {ok_count} passed, {err_count} failed\n{}", lines.join("\n"));
    let mut data = Value::empty_map();
    data.insert("passed", Value::Int(ok_count as i64));
    data.insert("failed", Value::Int(err_count as i64));
    data.insert("results", Value::Seq(details));
    let mut r = CuiResult::ok(summary, data);
    r.ok = err_count == 0;
    r
}

pub(super) fn cmd_inspect(ctx: &CuiContext, args: &[String]) -> CuiResult {
    let target = args.first().map(|s| s.as_str()).or(ctx.active_id.as_deref());
    let Some(tid) = target else {
        return CuiResult::err("Usage: inspect <asset_id> (or select one with 'use <id>')");
    };
    match load_blueprint(tid, &ctx.assets_dir) {
        Ok((bp, path)) => match compile_blueprint(&bp) {
            Ok(m) => {
                let stats = m.stats_value();
                let anim_keys: Vec<String> = m.animations.keys().cloned().collect();
                let out = format!(
                    "Asset: {} ({})\n  Category : {}\n  File     : {}\n  Geometry : {} verts, {} tris, {} parts, {} bones\n  Anims    : {}",
                    m.name,
                    m.asset_id,
                    m.category,
                    path.display(),
                    m.vertex_count(),
                    m.triangle_count(),
                    m.parts.len(),
                    m.bones.len(),
                    anim_keys.join(", ")
                );
                let mut r = CuiResult::ok(out, stats);
                r.active_id = Some(m.asset_id.clone());
                r.compiled_ir = Some(m.to_ir_value());
                r
            }
            Err(e) => CuiResult::err(e),
        },
        Err(e) => CuiResult::err(e),
    }
}

pub(super) fn cmd_new(ctx: &mut CuiContext, args: &[String]) -> CuiResult {
    if args.len() < 2 {
        return CuiResult::err("Usage: new <category> <id> [name] [--template T] [--dye D]");
    }
    let cat = args[0].to_lowercase();
    let aid = args[1].clone();
    let mut name = aid.clone();
    let mut template: Option<String> = None;
    let mut dye: Option<String> = None;
    let mut i = 2usize;
    while i < args.len() {
        match args[i].as_str() {
            "--template" | "-t" if i + 1 < args.len() => {
                template = Some(args[i + 1].clone());
                i += 2;
            }
            "--dye" | "-d" if i + 1 < args.len() => {
                dye = Some(args[i + 1].clone());
                i += 2;
            }
            other if !other.starts_with("--") && i == 2 => {
                name = other.to_string();
                i += 1;
            }
            _ => i += 1,
        }
    }
    let bp = match scaffold_blueprint(&cat, &aid, &name, template.as_deref(), dye.as_deref()) {
        Ok(v) => v,
        Err(e) => return CuiResult::err(e),
    };
    let dest = ctx.assets_dir.join(category_subdir(&cat)).join(format!("{aid}.yaml"));
    if let Err(e) = save_blueprint(&bp, &dest) {
        return CuiResult::err(e);
    }
    ctx.active_id = Some(aid.clone());
    ctx.active_path = Some(dest.clone());
    ctx.active_raw = Some(bp);
    ctx.undo_stack.clear();
    ctx.redo_stack.clear();
    ctx.compile_active_result(format!("Created new {cat} blueprint '{aid}' at {}", dest.display()))
}

pub(super) fn cmd_clone(ctx: &mut CuiContext, args: &[String]) -> CuiResult {
    if args.len() < 2 {
        return CuiResult::err("Usage: clone <src_id> <new_id> [name] [--dye D]");
    }
    let src = &args[0];
    let new_id = &args[1];
    let mut new_name: Option<String> = None;
    let mut dye: Option<String> = None;
    let mut i = 2usize;
    while i < args.len() {
        match args[i].as_str() {
            "--dye" | "-d" if i + 1 < args.len() => {
                dye = Some(args[i + 1].clone());
                i += 2;
            }
            other if !other.starts_with("--") && new_name.is_none() => {
                new_name = Some(other.to_string());
                i += 1;
            }
            _ => i += 1,
        }
    }
    let (mut bp, _) = match load_blueprint(src, &ctx.assets_dir) {
        Ok(v) => v,
        Err(e) => return CuiResult::err(e),
    };
    let cat = bp.get_str("category", "character");
    let nm = new_name.unwrap_or_else(|| format!("{} (变体)", bp.get_str("name", new_id)));
    bp.insert("id", Value::Str(new_id.clone()));
    bp.insert("name", Value::Str(nm));
    if let Some(d) = dye {
        bp.insert("dye_preset", Value::Str(d));
    }
    let dest = ctx.assets_dir.join(category_subdir(&cat)).join(format!("{new_id}.yaml"));
    if let Err(e) = save_blueprint(&bp, &dest) {
        return CuiResult::err(e);
    }
    ctx.active_id = Some(new_id.clone());
    ctx.active_path = Some(dest.clone());
    ctx.active_raw = Some(bp);
    ctx.compile_active_result(format!("Cloned '{src}' -> '{new_id}' at {}", dest.display()))
}

pub(super) fn cmd_save(ctx: &mut CuiContext) -> CuiResult {
    let Some(raw) = &ctx.active_raw else {
        return CuiResult::err("No active blueprint in memory to save.");
    };
    let dest = if let Some(p) = &ctx.active_path {
        p.clone()
    } else {
        let cat = raw.get_str("category", "custom");
        let aid = raw.get_str("id", "unnamed");
        ctx.assets_dir.join(category_subdir(&cat)).join(format!("{aid}.yaml"))
    };
    if let Err(e) = save_blueprint(raw, &dest) {
        return CuiResult::err(e);
    }
    ctx.active_path = Some(dest.clone());
    ctx.compile_active_result(format!("Saved blueprint to {}", dest.display()))
}

pub(super) fn cmd_delete(ctx: &mut CuiContext, args: &[String]) -> CuiResult {
    let Some(target) = args.first() else {
        return CuiResult::err("Usage: delete <asset_id>");
    };
    let path = match resolve_blueprint_path(target, &ctx.assets_dir) {
        Ok(p) => p,
        Err(e) => return CuiResult::err(e),
    };
    if let Err(e) = fs::remove_file(&path) {
        return CuiResult::err(format!("Remove {}: {e}", path.display()));
    }
    let out_dir = ctx.dist_dir.join(target);
    if out_dir.is_dir() {
        let _ = fs::remove_dir_all(&out_dir);
    }
    if ctx.active_id.as_deref() == Some(target.as_str()) {
        ctx.active_id = None;
        ctx.active_path = None;
        ctx.active_raw = None;
    }
    CuiResult::ok(format!("Deleted blueprint '{target}' and its dist output"), Value::Null)
}

pub(super) fn cmd_stats(ctx: &CuiContext) -> CuiResult {
    let catalog = discover_blueprints(&ctx.assets_dir);
    let mut by_cat: BTreeMap<String, usize> = BTreeMap::new();
    let mut built = 0usize;
    for id in catalog.keys() {
        if let Ok((bp, _)) = load_blueprint(id, &ctx.assets_dir) {
            *by_cat.entry(bp.get_str("category", "other")).or_insert(0) += 1;
        }
        if ctx.dist_dir.join(id).join("atlas.json").exists() {
            built += 1;
        }
    }
    let mut lines = vec![format!("XianForge Rust Engine — {} blueprints ({built} built)", catalog.len())];
    let mut m = Value::empty_map();
    m.insert("total_blueprints", Value::Int(catalog.len() as i64));
    m.insert("built_assets", Value::Int(built as i64));
    let mut cm = Value::empty_map();
    for (c, n) in &by_cat {
        lines.push(format!("  - {c:<10}: {n}"));
        cm.insert(c.clone(), Value::Int(*n as i64));
    }
    m.insert("by_category", cm);
    CuiResult::ok(lines.join("\n"), m)
}
