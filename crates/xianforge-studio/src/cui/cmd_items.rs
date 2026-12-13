//! CUI `item` subcommand group: `xianforge item check|scaffold|list|sync`.
//!
//! Bridges `game-data::ItemCatalog` (210 canonical items across 10 categories) with
//! `assets/items/*.yaml` pure-text 3D blueprints.

use crate::core::data::Value;
use crate::render::item_scaffold::{scaffold_item_from_def_id, sync_item_blueprints};
use crate::render::item_workshop::{build_item_workshop_catalog, check_item_bindings};

use super::{CuiContext, CuiResult};

pub(super) fn execute_item_command(ctx: &mut CuiContext, args: &[String]) -> CuiResult {
    let sub = args.first().map(|s| s.to_lowercase()).unwrap_or_else(|| "check".into());
    let rest = if args.len() > 1 { &args[1..] } else { &[] };

    match sub.as_str() {
        "check" | "audit" | "validate" => cmd_item_check(ctx),
        "scaffold" | "new" => cmd_item_scaffold(ctx, rest),
        "list" | "ls" => cmd_item_list(ctx, rest),
        "sync" => cmd_item_sync(ctx, rest),
        _ => CuiResult::err(format!(
            "Unknown item subcommand '{sub}'. Use: item check|scaffold|list|sync"
        )),
    }
}

fn cmd_item_check(ctx: &CuiContext) -> CuiResult {
    match check_item_bindings(&ctx.assets_dir) {
        Ok(rep) => {
            let mut data = Value::empty_map();
            data.insert("ok", Value::Bool(rep.ok()));
            data.insert("total_items", Value::Int(rep.total_items as i64));
            data.insert("total_blueprints", Value::Int(rep.total_blueprints as i64));
            data.insert("covered_items", Value::Int(rep.covered_items as i64));
            data.insert("missing_count", Value::Int(rep.missing_blueprints.len() as i64));
            data.insert("orphan_count", Value::Int(rep.orphan_blueprints.len() as i64));
            data.insert("out_of_sync_count", Value::Int(rep.out_of_sync.len() as i64));
            if rep.ok() {
                CuiResult::ok(
                    format!(
                        "✓ ItemBinding Check PASS: {}/{} ItemDefs covered by {} blueprints (0 missing, 0 orphans, 0 metadata drift)",
                        rep.covered_items, rep.total_items, rep.total_blueprints
                    ),
                    data,
                )
            } else {
                let mut r = CuiResult::err(format!(
                    "ItemBinding Check FAILED ({} errors):\n  - {}",
                    rep.errors.len(),
                    rep.errors.join("\n  - ")
                ));
                r.data = data;
                r
            }
        }
        Err(e) => CuiResult::err(e),
    }
}

fn cmd_item_scaffold(ctx: &mut CuiContext, args: &[String]) -> CuiResult {
    let Some(item_def_id) = args.first() else {
        return CuiResult::err(
            "Usage: item scaffold <item_def_id> [--asset ID] [--type TYPE] [--name NAME] [--cat CAT] [--sub SUB] [--overwrite] [--dry-run]",
        );
    };
    let mut asset_id: Option<&str> = None;
    let mut item_type: Option<&str> = None;
    let mut name: Option<&str> = None;
    let mut cat: Option<&str> = None;
    let mut sub: Option<&str> = None;
    let mut overwrite = false;
    let mut dry_run = false;

    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--asset" if i + 1 < args.len() => { asset_id = Some(&args[i + 1]); i += 2; }
            "--type" if i + 1 < args.len() => { item_type = Some(&args[i + 1]); i += 2; }
            "--name" if i + 1 < args.len() => { name = Some(&args[i + 1]); i += 2; }
            "--cat" | "--category" if i + 1 < args.len() => { cat = Some(&args[i + 1]); i += 2; }
            "--sub" | "--sub-category" if i + 1 < args.len() => { sub = Some(&args[i + 1]); i += 2; }
            "--overwrite" => { overwrite = true; i += 1; }
            "--dry-run" => { dry_run = true; i += 1; }
            _ => i += 1,
        }
    }

    match scaffold_item_from_def_id(
        &ctx.assets_dir,
        item_def_id,
        asset_id,
        item_type,
        name,
        cat,
        sub,
        overwrite,
        dry_run,
    ) {
        Ok((id, path, yaml, model)) => {
            if !dry_run {
                let _ = ctx.select_asset(&id);
            }
            let mut out = Value::empty_map();
            out.insert("id", Value::Str(id.clone()));
            out.insert("item_def_id", Value::Str(item_def_id.clone()));
            out.insert("path", Value::Str(path.to_string_lossy().into_owned()));
            out.insert("dry_run", Value::Bool(dry_run));
            let mut r = CuiResult::ok(
                format!(
                    "✓ Scaffolded item blueprint '{}' for '{}' -> {} ({} verts, {} tris, dry_run={})",
                    id,
                    item_def_id,
                    path.display(),
                    model.vertex_count(),
                    model.triangle_count(),
                    dry_run
                ),
                out,
            );
            r.active_id = Some(id);
            r.mutated_yaml = Some(yaml);
            r.compiled_ir = Some(model.to_ir_value());
            r
        }
        Err(e) => CuiResult::err(e),
    }
}

fn cmd_item_list(ctx: &CuiContext, args: &[String]) -> CuiResult {
    let cat_filter = args.first().map(|s| s.to_lowercase());
    let sub_filter = args.get(1).map(|s| s.to_lowercase());
    match build_item_workshop_catalog(&ctx.assets_dir, &ctx.dist_dir) {
        Ok(data) => {
            let mut lines = vec!["XianForge Item Asset Workshop Catalog:".to_string()];
            if let Some(Value::Seq(items)) = data.get("items") {
                for it in items {
                    let c = it.get_str("category", "");
                    let sc = it.get_str("sub_category", "");
                    if cat_filter.as_deref().is_some_and(|f| f != "all" && f != c) {
                        continue;
                    }
                    if sub_filter.as_deref().is_some_and(|f| f != "all" && f != sc) {
                        continue;
                    }
                    let mark = if it.get_bool("blueprint_synced", false) { "✓" } else { "!" };
                    lines.push(format!(
                        "  [{mark}] {:<32} {:<13}/{:<16} -> {:<28} ({})",
                        it.get_str("id", ""),
                        c,
                        sc,
                        it.get_str("icon_asset_id", ""),
                        it.get_str("name", ""),
                    ));
                }
            }
            CuiResult::ok(lines.join("\n"), data)
        }
        Err(e) => CuiResult::err(e),
    }
}

fn cmd_item_sync(ctx: &CuiContext, args: &[String]) -> CuiResult {
    let write = args.iter().any(|a| a == "--write");
    match sync_item_blueprints(&ctx.assets_dir, write) {
        Ok((total, changed)) => {
            let mut data = Value::empty_map();
            data.insert("total_blueprints", Value::Int(total as i64));
            data.insert("changed_count", Value::Int(changed.len() as i64));
            data.insert("changed", Value::Seq(changed.iter().cloned().map(Value::Str).collect()));
            data.insert("written", Value::Bool(write));
            if changed.is_empty() {
                CuiResult::ok(format!("✓ All {total} item blueprints are already synced with ItemCatalog."), data)
            } else {
                CuiResult::ok(
                    format!(
                        "{} {} / {} blueprints: {}",
                        if write { "Synced" } else { "Out-of-sync (run with --write to fix)" },
                        changed.len(),
                        total,
                        changed.join(", ")
                    ),
                    data,
                )
            }
        }
        Err(e) => CuiResult::err(e),
    }
}
