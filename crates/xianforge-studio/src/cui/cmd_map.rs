//! CUI `map` subcommand group (2.5D tile maps, connectivity/topology checks, scaffolding, build).

use std::fs;

use crate::core::data::Value;
use crate::maps::{
    analyze_map_connectivity, build_all_maps, build_map_asset, discover_maps, load_map,
    resolve_map_path, save_map, scaffold_map, terrain_palette_value, validate_world_portal_graph,
};
use crate::render::manifest::generate_assets_manifest;

use super::{CuiContext, CuiResult};

pub(super) fn execute_map_command(ctx: &mut CuiContext, args: &[String]) -> CuiResult {
    let sub = args.first().map(|s| s.to_lowercase()).unwrap_or_else(|| "list".into());
    let rest = if args.is_empty() { &[] } else { &args[1..] };
    match sub.as_str() {
        "list" | "ls" => {
            let cat = discover_maps(&ctx.assets_dir);
            let mut lines = Vec::new();
            let mut arr = Vec::new();
            for (id, path) in &cat {
                if let Ok((m, _)) = load_map(id, &ctx.assets_dir) {
                    let c = analyze_map_connectivity(&m);
                    let built = ctx.dist_dir.join("maps").join(id).join("map.json").is_file();
                    let mark = if built { "✓" } else { "·" };
                    lines.push(format!(
                        "  [{mark}] {id:<24} {:>2}x{:<2} {:<9} 可走 {}/{} ({:.0}%) {}",
                        m.width, m.height, m.zone_type, c.walkable_cells, c.total_cells, c.walkable_pct, m.name
                    ));
                    let mut item = Value::empty_map();
                    item.insert("id", Value::Str(id.clone()));
                    item.insert("name", Value::Str(m.name));
                    item.insert("width", Value::Int(m.width as i64));
                    item.insert("height", Value::Int(m.height as i64));
                    item.insert("zone_type", Value::Str(m.zone_type));
                    item.insert("built", Value::Bool(built));
                    item.insert("path", Value::Str(path.to_string_lossy().into_owned()));
                    arr.push(item);
                }
            }
            let header = format!("Found {} 2.5D tile map(s):", arr.len());
            let out = if lines.is_empty() { header } else { format!("{header}\n{}", lines.join("\n")) };
            CuiResult::ok(out, Value::Seq(arr))
        }

        "new" | "create" => {
            let Some(id) = rest.first() else {
                return CuiResult::err("Usage: map new <map_id> [name] [--w 24] [--h 18] [--zone safe|pvp] [--tile 1]");
            };
            let mut name = id.clone();
            let mut w = 22usize;
            let mut h = 16usize;
            let mut zone = "safe".to_string();
            let mut tile = 1u8;
            let mut bgm = "bgm_changan_city".to_string();
            let mut i = 1usize;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--w" | "-w" if i + 1 < rest.len() => { w = rest[i + 1].parse().unwrap_or(22); i += 2; }
                    "--h" | "-h" if i + 1 < rest.len() => { h = rest[i + 1].parse().unwrap_or(16); i += 2; }
                    "--zone" | "-z" if i + 1 < rest.len() => { zone = rest[i + 1].clone(); i += 2; }
                    "--tile" | "-t" if i + 1 < rest.len() => { tile = rest[i + 1].parse().unwrap_or(1); i += 2; }
                    "--bgm" if i + 1 < rest.len() => { bgm = rest[i + 1].clone(); i += 2; }
                    other if !other.starts_with('-') && i == 1 => { name = other.to_string(); i += 1; }
                    _ => i += 1,
                }
            }
            let m = scaffold_map(id, &name, w, h, &zone, tile, &bgm);
            let dest = match save_map(&m, &ctx.assets_dir) {
                Ok(p) => p,
                Err(e) => return CuiResult::err(e),
            };
            let _ = build_map_asset(&m, &ctx.dist_dir);
            CuiResult::ok(format!("Created & built map '{id}' ({w}x{h}) -> {}", dest.display()), m.to_value())
        }

        "validate" => {
            let target = rest.first().map(|s| s.as_str()).unwrap_or("all");
            let ids: Vec<String> = if target == "all" {
                discover_maps(&ctx.assets_dir).into_keys().collect()
            } else {
                vec![target.to_string()]
            };
            let mut passed = 0usize;
            let mut failed = 0usize;
            let mut lines = Vec::new();
            for id in ids {
                match load_map(&id, &ctx.assets_dir) {
                    Ok((m, _)) => {
                        let c = analyze_map_connectivity(&m);
                        let mut all_errs = c.errors.clone();
                        all_errs.extend(m.validate_map_details());
                        if all_errs.is_empty() {
                            passed += 1;
                            lines.push(format!("  [PASS] {id:<24} {}x{} walkable={}/{} ({:.1}%) islands={}", m.width, m.height, c.walkable_cells, c.total_cells, c.walkable_pct, c.islands));
                        } else {
                            failed += 1;
                            lines.push(format!("  [FAIL] {id}: {}", all_errs.join("; ")));
                        }
                    }
                    Err(e) => {
                        failed += 1;
                        lines.push(format!("  [FAIL] {id}: {e}"));
                    }
                }
            }
            let mut r = CuiResult::ok(format!("Map validation: {passed} passed, {failed} failed\n{}", lines.join("\n")), Value::Null);
            r.ok = failed == 0;
            r
        }

        "inspect" => {
            let Some(target) = rest.first() else {
                return CuiResult::err("Usage: map inspect <map_id>");
            };
            let (m, path) = match load_map(target, &ctx.assets_dir) {
                Ok(v) => v,
                Err(e) => return CuiResult::err(e),
            };
            let c = analyze_map_connectivity(&m);
            let mut min_e = 255u8;
            let mut max_e = 0u8;
            for row in &m.elevation {
                for &e in row {
                    min_e = min_e.min(e);
                    max_e = max_e.max(e);
                }
            }
            let msg = format!(
                "Map '{}' (v{}) — {}\n  Path: {}\n  Size: {}x{} | Zone: {} | BGM: {} | Weather: {}\n  Elevation: {}..{} | Walkable: {}/{} ({:.1}%) | Islands: {}\n  Props: {} | Decals: {} | Regions: {} | Markers: {}\n  Errors: {}",
                m.id,
                m.schema_version,
                m.name,
                path.display(),
                m.width,
                m.height,
                m.zone_type,
                m.bgm,
                m.atmosphere.weather,
                min_e,
                max_e,
                c.walkable_cells,
                c.total_cells,
                c.walkable_pct,
                c.islands,
                m.props.len(),
                m.decals.len(),
                m.regions.len(),
                m.markers.len(),
                if c.errors.is_empty() { "none".to_string() } else { c.errors.join("; ") }
            );
            CuiResult::ok(msg, m.to_value())
        }

        "topology" => {
            let cat = discover_maps(&ctx.assets_dir);
            let mut loaded = Vec::new();
            for id in cat.keys() {
                if let Ok((m, _)) = load_map(id, &ctx.assets_dir) {
                    loaded.push(m);
                }
            }
            let refs: Vec<&_> = loaded.iter().collect();
            let errs = validate_world_portal_graph(&refs, "map_changan_city");
            let mut lines = Vec::new();
            for m in &loaded {
                let targets: Vec<String> = m
                    .markers
                    .iter()
                    .filter(|k| k.kind == "portal" && !k.target_map.is_empty())
                    .map(|k| k.target_map.clone())
                    .collect();
                lines.push(format!("  {:<22} ({:<4}) -> [{}]", m.id, m.zone_type, targets.join(", ")));
            }
            let summary = if errs.is_empty() {
                format!("World Portal Topology PASS ({} maps, 100% bidirectional & hub-reachable):\n{}", loaded.len(), lines.join("\n"))
            } else {
                format!("World Portal Topology FAILED ({} errors):\n{}\nErrors:\n  - {}", errs.len(), lines.join("\n"), errs.join("\n  - "))
            };
            let mut r = CuiResult::ok(summary, Value::Seq(errs.iter().cloned().map(Value::Str).collect()));
            r.ok = errs.is_empty();
            r
        }

        "build" => {
            let target = rest.first().map(|s| s.as_str()).unwrap_or("all");
            if target == "all" {
                return match build_all_maps(&ctx.assets_dir, &ctx.dist_dir) {
                    Ok(reps) => CuiResult::ok(
                        format!("Built all {} 2.5D v2 map(s) (preview.png + minimap.png + collision.png + map.json)", reps.len()),
                        Value::Seq(reps.iter().map(|r| r.to_value()).collect()),
                    ),
                    Err(e) => CuiResult::err(e),
                };
            }
            let (m, _) = match load_map(target, &ctx.assets_dir) {
                Ok(v) => v,
                Err(e) => return CuiResult::err(e),
            };
            match build_map_asset(&m, &ctx.dist_dir) {
                Ok(rep) => CuiResult::ok(
                    format!(
                        "Built map '{}' ({}x{}) in {}ms — walkable {} / blocked {} -> {}",
                        rep.map_id, rep.width, rep.height, rep.duration_ms, rep.walkable_cells, rep.blocked_cells, rep.out_dir.display()
                    ),
                    rep.to_value(),
                ),
                Err(e) => CuiResult::err(e),
            }
        }

        "batch" => match build_all_maps(&ctx.assets_dir, &ctx.dist_dir) {
            Ok(reps) => CuiResult::ok(
                format!("Built {} 2.5D tile map(s) & updated assets_manifest.json", reps.len()),
                Value::Seq(reps.iter().map(|r| r.to_value()).collect()),
            ),
            Err(e) => CuiResult::err(e),
        },

        "terrains" => CuiResult::ok("Built-in 2.5D terrain palette (0..15)", terrain_palette_value()),

        "delete" | "rm" => {
            let Some(target) = rest.first() else {
                return CuiResult::err("Usage: map delete <map_id>");
            };
            let Ok(p) = resolve_map_path(target, &ctx.assets_dir) else {
                return CuiResult::err(format!("Map '{target}' not found"));
            };
            let _ = fs::remove_file(&p);
            let _ = fs::remove_dir_all(ctx.dist_dir.join("maps").join(target));
            let _ = generate_assets_manifest(&ctx.dist_dir);
            CuiResult::ok(format!("Deleted map '{target}'"), Value::Null)
        }

        _ => CuiResult::err(format!(
            "Unknown map subcommand '{sub}'. Use: map list|inspect|topology|new|validate|build|batch|terrains|delete"
        )),
    }
}
