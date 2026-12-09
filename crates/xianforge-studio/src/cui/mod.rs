//! Unified Pure Rust CUI Command Processor (drives CLI, Interactive REPL, .cui scripts, and Web Terminal).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::audio::{
    audio_options_catalog, build_all_audio, build_audio_asset, discover_audio_blueprints,
    load_audio_blueprint, save_audio_blueprint, scaffold_audio_blueprint, validate_audio_blueprint,
    ALL_INSTRUMENTS, ALL_SCALES,
};
use crate::builders::compile_blueprint;
use crate::core::blueprint::{
    category_subdir, discover_blueprints, dye_presets_value, load_blueprint, options_catalog,
    resolve_blueprint_path, resolve_inline_blueprint, save_blueprint, scaffold_blueprint,
    validate_blueprint,
};
use crate::core::cache::{compute_blueprint_build_hash, BuildCache};
use crate::core::data::{parse_cli_value, parse_yaml, Value};
use crate::core::palette::dye_presets;
use crate::maps::{
    analyze_map_connectivity, build_all_maps, build_map_asset, discover_maps, load_map,
    resolve_map_path, save_map, scaffold_map, terrain_palette_value,
};
use crate::render::audit::run_full_quality_audit;
use crate::render::exporter::{
    build_asset_pack, generate_acceptance_report, generate_showcase_grid, refresh_showcase_from_dist,
    BuildConfig, BuildReport,
};
use crate::render::RgbaImage;
use crate::render::glb::{export_glb, export_obj};
use crate::render::manifest::{export_engine_pack, generate_assets_manifest};
use crate::render::ui_gen::build_xianmeng_ui_kit;
use crate::render::rasterizer::{
    compute_camera_framing, render_ansi_preview, render_model_frame, RenderOptions,
};

#[derive(Debug, Clone)]
pub struct CuiResult {
    pub ok: bool,
    pub output: String,
    pub data: Value,
    pub active_id: Option<String>,
    pub mutated_yaml: Option<String>,
    pub compiled_ir: Option<Value>,
}

impl CuiResult {
    pub fn ok(output: impl Into<String>, data: Value) -> Self {
        Self {
            ok: true,
            output: output.into(),
            data,
            active_id: None,
            mutated_yaml: None,
            compiled_ir: None,
        }
    }

    pub fn err(msg: impl Into<String>) -> Self {
        Self {
            ok: false,
            output: format!("ERROR: {}", msg.into()),
            data: Value::Null,
            active_id: None,
            mutated_yaml: None,
            compiled_ir: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CuiContext {
    pub assets_dir: PathBuf,
    pub dist_dir: PathBuf,
    pub active_id: Option<String>,
    pub active_path: Option<PathBuf>,
    pub active_raw: Option<Value>,
    pub undo_stack: Vec<Value>,
    pub redo_stack: Vec<Value>,
}

impl CuiContext {
    pub fn new(assets_dir: PathBuf, dist_dir: PathBuf) -> Self {
        Self {
            assets_dir,
            dist_dir,
            active_id: None,
            active_path: None,
            active_raw: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn select_asset(&mut self, id_or_path: &str) -> Result<(), String> {
        let path = resolve_blueprint_path(id_or_path, &self.assets_dir)?;
        let text = fs::read_to_string(&path).map_err(|e| format!("Read {}: {e}", path.display()))?;
        let raw = parse_yaml(&text)?;
        let aid = raw.get_str("id", id_or_path);
        self.active_id = Some(aid);
        self.active_path = Some(path);
        self.active_raw = Some(raw);
        self.undo_stack.clear();
        self.redo_stack.clear();
        Ok(())
    }

    pub fn execute_line(&mut self, line: &str) -> CuiResult {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            return CuiResult::ok("", Value::Null);
        }
        let tokens = tokenize_shell(trimmed);
        if tokens.is_empty() {
            return CuiResult::ok("", Value::Null);
        }
        self.execute_tokens(&tokens)
    }

    pub fn execute_script(&mut self, script_path: &Path) -> Result<Vec<(String, CuiResult)>, String> {
        let text = fs::read_to_string(script_path)
            .map_err(|e| format!("Read script {}: {e}", script_path.display()))?;
        let mut results = Vec::new();
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let res = self.execute_line(line);
            let failed = !res.ok;
            results.push((line.to_string(), res));
            if failed {
                break;
            }
        }
        Ok(results)
    }

    pub fn execute_tokens(&mut self, tokens: &[String]) -> CuiResult {
        let cmd = tokens[0].to_lowercase();
        let args = &tokens[1..];

        match cmd.as_str() {
            "help" | "?" => CuiResult::ok(help_text(), Value::Null),

            "list" | "ls" => {
                let filter_cat = args.first().map(|s| s.to_lowercase());
                let catalog = discover_blueprints(&self.assets_dir);
                let mut lines = Vec::new();
                let mut arr = Vec::new();
                for (id, path) in &catalog {
                    if let Ok((bp, _)) = load_blueprint(id, &self.assets_dir) {
                        let cat = bp.get_str("category", "unknown");
                        if let Some(ref fc) = filter_cat {
                            if &cat != fc {
                                continue;
                            }
                        }
                        let name = bp.get_str("name", id);
                        let built = self.dist_dir.join(id).join("atlas.json").exists();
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

            "presets" => {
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

            "use" | "open" | "select" => {
                let Some(target) = args.first() else {
                    return CuiResult::err("Usage: use <asset_id>");
                };
                if let Err(e) = self.select_asset(target) {
                    return CuiResult::err(e);
                }
                self.compile_active_result(format!("Selected active blueprint '{}'", self.active_id.as_deref().unwrap_or("")))
            }

            "validate" => {
                let target = args.first().map(|s| s.as_str()).unwrap_or("all");
                let ids: Vec<String> = if target == "all" {
                    discover_blueprints(&self.assets_dir).into_keys().collect()
                } else {
                    vec![target.to_string()]
                };
                let mut ok_count = 0usize;
                let mut err_count = 0usize;
                let mut lines = Vec::new();
                let mut details = Vec::new();
                for id in ids {
                    let mut row = Value::empty_map();
                    row.insert("id", Value::Str(id.clone()));
                    match load_blueprint(&id, &self.assets_dir) {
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

            "inspect" | "info" => {
                let target = args.first().map(|s| s.as_str()).or(self.active_id.as_deref());
                let Some(tid) = target else {
                    return CuiResult::err("Usage: inspect <asset_id> (or select one with 'use <id>')");
                };
                match load_blueprint(tid, &self.assets_dir) {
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

            "new" | "create" => {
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
                let dest = self.assets_dir.join(category_subdir(&cat)).join(format!("{aid}.yaml"));
                if let Err(e) = save_blueprint(&bp, &dest) {
                    return CuiResult::err(e);
                }
                self.active_id = Some(aid.clone());
                self.active_path = Some(dest.clone());
                self.active_raw = Some(bp);
                self.undo_stack.clear();
                self.redo_stack.clear();
                self.compile_active_result(format!("Created new {cat} blueprint '{aid}' at {}", dest.display()))
            }

            "clone" | "fork" => {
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
                let (mut bp, _) = match load_blueprint(src, &self.assets_dir) {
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
                let dest = self.assets_dir.join(category_subdir(&cat)).join(format!("{new_id}.yaml"));
                if let Err(e) = save_blueprint(&bp, &dest) {
                    return CuiResult::err(e);
                }
                self.active_id = Some(new_id.clone());
                self.active_path = Some(dest.clone());
                self.active_raw = Some(bp);
                self.compile_active_result(format!("Cloned '{src}' -> '{new_id}' at {}", dest.display()))
            }

            "set" => {
                // Supports BOTH `set k=v k2=v2 ...`, `set <dotted.key> <val>`, and `set <asset_id> <dotted.key> <val>`
                let has_kv = args.iter().any(|a| a.contains('='));
                if has_kv {
                    let mut start_idx = 0usize;
                    let mut auto_save = false;
                    if !args.is_empty() && !args[0].contains('=') && resolve_blueprint_path(&args[0], &self.assets_dir).is_ok() {
                        if let Err(e) = self.select_asset(&args[0]) {
                            return CuiResult::err(e);
                        }
                        start_idx = 1;
                        auto_save = true;
                    }
                    let Some(cur) = self.active_raw.clone() else {
                        return CuiResult::err("No active blueprint selected. Run 'use <id>' first.");
                    };
                    self.undo_stack.push(cur.clone());
                    self.redo_stack.clear();
                    let mut next = cur;
                    let mut summary = Vec::new();
                    for tok in &args[start_idx..] {
                        if let Some((k, v)) = tok.split_once('=') {
                            if let Err(e) = next.set_path(k, parse_cli_value(v)) {
                                return CuiResult::err(e);
                            }
                            summary.push(format!("{k}={v}"));
                        }
                    }
                    self.active_raw = Some(next.clone());
                    if auto_save {
                        if let Some(p) = &self.active_path {
                            let _ = save_blueprint(&next, p);
                        }
                    }
                    return self.compile_active_result(format!("Set {}", summary.join(", ")));
                }
                let (key, val_str, auto_save) = if args.len() >= 3 && resolve_blueprint_path(&args[0], &self.assets_dir).is_ok() {
                    if let Err(e) = self.select_asset(&args[0]) {
                        return CuiResult::err(e);
                    }
                    (args[1].as_str(), args[2..].join(" "), true)
                } else if args.len() >= 2 {
                    (args[0].as_str(), args[1..].join(" "), false)
                } else {
                    return CuiResult::err("Usage: set [asset_id] <dotted.key> <value> | set key=val ...");
                };
                let Some(cur) = self.active_raw.clone() else {
                    return CuiResult::err("No active blueprint selected. Run 'use <id>' or 'set <id> <key> <val>'");
                };
                self.undo_stack.push(cur.clone());
                self.redo_stack.clear();
                let mut next = cur;
                let parsed = parse_cli_value(&val_str);
                if let Err(e) = next.set_path(key, parsed) {
                    return CuiResult::err(e);
                }
                self.active_raw = Some(next.clone());
                if auto_save {
                    if let Some(p) = &self.active_path {
                        let _ = save_blueprint(&next, p);
                    }
                }
                self.compile_active_result(format!("Set {key} = {val_str}"))
            }

            "dye" => {
                // Accepts: `dye <preset>` (on active) OR `dye <asset_id> <preset>`
                let (preset, auto_save) = if args.len() >= 2 && resolve_blueprint_path(&args[0], &self.assets_dir).is_ok() {
                    if let Err(e) = self.select_asset(&args[0]) {
                        return CuiResult::err(e);
                    }
                    (args[1].to_lowercase(), true)
                } else if args.len() == 1 {
                    (args[0].to_lowercase(), false)
                } else {
                    return CuiResult::err("Usage: dye [asset_id] <preset_name>");
                };
                let presets = dye_presets();
                if !presets.contains_key(&preset) {
                    let keys: Vec<String> = presets.keys().cloned().collect();
                    return CuiResult::err(format!("Unknown dye preset '{preset}'. Available: {}", keys.join(", ")));
                }
                let Some(cur) = self.active_raw.clone() else {
                    return CuiResult::err("No active blueprint selected. Run 'use <id>' or 'dye <id> <preset>'");
                };
                self.undo_stack.push(cur.clone());
                self.redo_stack.clear();
                let mut next = cur;
                next.insert("dye_preset", Value::Str(preset.clone()));
                // Clear conflicting explicit primary/secondary/accent/ribbon overrides so dye takes immediate effect
                if let Some(Value::Map(pal)) = next.get_mut("palette") {
                    pal.retain(|(k, _)| !matches!(k.as_str(), "primary" | "secondary" | "accent" | "ribbon" | "boots" | "weapon_glow"));
                }
                self.active_raw = Some(next.clone());
                if auto_save {
                    if let Some(p) = &self.active_path {
                        let _ = save_blueprint(&next, p);
                    }
                }
                self.compile_active_result(format!("Applied dye preset '{preset}'"))
            }

            "add-part" | "add_part" => {
                if args.len() < 2 {
                    return CuiResult::err("Usage: add-part <name> <sphere|box|cylinder|torus|crystal> [bone=torso] [color=accent]");
                }
                let Some(cur) = self.active_raw.clone() else {
                    return CuiResult::err("No active blueprint selected. Run 'use <id>' first.");
                };
                self.undo_stack.push(cur.clone());
                self.redo_stack.clear();
                let mut next = cur;
                let mut part = Value::empty_map();
                part.insert("name", Value::Str(args[0].clone()));
                part.insert("primitive", Value::Str(args[1].to_lowercase()));
                part.insert("bone", Value::Str(args.get(2).cloned().unwrap_or_else(|| "torso".into())));
                part.insert("color", Value::Str(args.get(3).cloned().unwrap_or_else(|| "accent".into())));
                part.insert("pos", Value::Seq(vec![Value::Float(0.0), Value::Float(0.28), Value::Float(-0.14)]));

                if let Some(Value::Seq(list)) = next.get_mut("extra_parts") {
                    list.push(part);
                } else {
                    next.insert("extra_parts", Value::Seq(vec![part]));
                }
                self.active_raw = Some(next);
                self.compile_active_result(format!("Added procedural part '{}' ({})", args[0], args[1]))
            }

            "scale-part" | "scale_part" => {
                if args.len() < 2 {
                    return CuiResult::err("Usage: scale-part <part_name> <scale | sx,sy,sz>");
                }
                let Some(cur) = self.active_raw.clone() else {
                    return CuiResult::err("No active blueprint selected. Run 'use <id>' first.");
                };
                let scl = parse_vec3_arg(&args[1], [1.0; 3]);
                self.undo_stack.push(cur.clone());
                self.redo_stack.clear();
                let mut next = cur;
                let key = format!("part_edits.{}.scale", args[0]);
                let _ = next.set_path(&key, Value::Seq(scl.iter().map(|&x| Value::Float(x as f64)).collect()));
                self.active_raw = Some(next);
                self.compile_active_result(format!("Scaled part '{}' to [{:.2}, {:.2}, {:.2}]", args[0], scl[0], scl[1], scl[2]))
            }

            "move-part" | "move_part" => {
                if args.len() < 2 {
                    return CuiResult::err("Usage: move-part <part_name> <dx,dy,dz>");
                }
                let Some(cur) = self.active_raw.clone() else {
                    return CuiResult::err("No active blueprint selected. Run 'use <id>' first.");
                };
                let pos = parse_vec3_arg(&args[1], [0.0; 3]);
                self.undo_stack.push(cur.clone());
                self.redo_stack.clear();
                let mut next = cur;
                let key = format!("part_edits.{}.pos", args[0]);
                let _ = next.set_path(&key, Value::Seq(pos.iter().map(|&x| Value::Float(x as f64)).collect()));
                self.active_raw = Some(next);
                self.compile_active_result(format!("Moved part '{}' by [{:.3}, {:.3}, {:.3}]", args[0], pos[0], pos[1], pos[2]))
            }

            "rot-part" | "rot_part" => {
                if args.len() < 2 {
                    return CuiResult::err("Usage: rot-part <part_name> <rx,ry,rz>");
                }
                let Some(cur) = self.active_raw.clone() else {
                    return CuiResult::err("No active blueprint selected. Run 'use <id>' first.");
                };
                let rot = parse_vec3_arg(&args[1], [0.0; 3]);
                self.undo_stack.push(cur.clone());
                self.redo_stack.clear();
                let mut next = cur;
                let key = format!("part_edits.{}.rot", args[0]);
                let _ = next.set_path(&key, Value::Seq(rot.iter().map(|&x| Value::Float(x as f64)).collect()));
                self.active_raw = Some(next);
                self.compile_active_result(format!("Rotated part '{}' by [{:.1}, {:.1}, {:.1}] deg", args[0], rot[0], rot[1], rot[2]))
            }

            "hide-part" | "hide_part" | "show-part" | "show_part" => {
                let Some(pname) = args.first() else {
                    return CuiResult::err("Usage: hide-part <part_name> | show-part <part_name>");
                };
                let Some(cur) = self.active_raw.clone() else {
                    return CuiResult::err("No active blueprint selected. Run 'use <id>' first.");
                };
                let hide = cmd.starts_with("hide");
                self.undo_stack.push(cur.clone());
                self.redo_stack.clear();
                let mut next = cur;
                let key = format!("part_edits.{pname}.hidden");
                let _ = next.set_path(&key, Value::Bool(hide));
                self.active_raw = Some(next);
                self.compile_active_result(format!("{} part '{}'", if hide { "Hidden" } else { "Shown" }, pname))
            }

            "scale-bone" | "scale_bone" => {
                if args.len() < 2 {
                    return CuiResult::err("Usage: scale-bone <bone_name> <scale | sx,sy,sz>");
                }
                let Some(cur) = self.active_raw.clone() else {
                    return CuiResult::err("No active blueprint selected. Run 'use <id>' first.");
                };
                let scl = parse_vec3_arg(&args[1], [1.0; 3]);
                self.undo_stack.push(cur.clone());
                self.redo_stack.clear();
                let mut next = cur;
                let key = format!("bone_edits.{}.scale", args[0]);
                let _ = next.set_path(&key, Value::Seq(scl.iter().map(|&x| Value::Float(x as f64)).collect()));
                self.active_raw = Some(next);
                self.compile_active_result(format!("Scaled bone '{}' to [{:.2}, {:.2}, {:.2}]", args[0], scl[0], scl[1], scl[2]))
            }

            "reset-edits" | "reset_edits" => {
                let Some(cur) = self.active_raw.clone() else {
                    return CuiResult::err("No active blueprint selected. Run 'use <id>' first.");
                };
                self.undo_stack.push(cur.clone());
                self.redo_stack.clear();
                let mut next = cur;
                next.remove("part_edits");
                next.remove("bone_edits");
                self.active_raw = Some(next);
                self.compile_active_result("Reset all part_edits and bone_edits".into())
            }

            "undo" => {
                let Some(prev) = self.undo_stack.pop() else {
                    return CuiResult::err("Nothing to undo");
                };
                if let Some(cur) = self.active_raw.take() {
                    self.redo_stack.push(cur);
                }
                self.active_raw = Some(prev);
                self.compile_active_result("Undid last change".into())
            }

            "redo" => {
                let Some(next) = self.redo_stack.pop() else {
                    return CuiResult::err("Nothing to redo");
                };
                if let Some(cur) = self.active_raw.take() {
                    self.undo_stack.push(cur);
                }
                self.active_raw = Some(next);
                self.compile_active_result("Redid change".into())
            }

            "save" => {
                let Some(raw) = &self.active_raw else {
                    return CuiResult::err("No active blueprint in memory to save.");
                };
                let dest = if let Some(p) = &self.active_path {
                    p.clone()
                } else {
                    let cat = raw.get_str("category", "custom");
                    let aid = raw.get_str("id", "unnamed");
                    self.assets_dir.join(category_subdir(&cat)).join(format!("{aid}.yaml"))
                };
                if let Err(e) = save_blueprint(raw, &dest) {
                    return CuiResult::err(e);
                }
                self.active_path = Some(dest.clone());
                self.compile_active_result(format!("Saved blueprint to {}", dest.display()))
            }

            "delete" | "rm" => {
                let Some(target) = args.first() else {
                    return CuiResult::err("Usage: delete <asset_id>");
                };
                let path = match resolve_blueprint_path(target, &self.assets_dir) {
                    Ok(p) => p,
                    Err(e) => return CuiResult::err(e),
                };
                if let Err(e) = fs::remove_file(&path) {
                    return CuiResult::err(format!("Remove {}: {e}", path.display()));
                }
                let out_dir = self.dist_dir.join(target);
                if out_dir.is_dir() {
                    let _ = fs::remove_dir_all(&out_dir);
                }
                if self.active_id.as_deref() == Some(target.as_str()) {
                    self.active_id = None;
                    self.active_path = None;
                    self.active_raw = None;
                }
                CuiResult::ok(format!("Deleted blueprint '{target}' and its dist output"), Value::Null)
            }

            "build" => {
                let mut target = self.active_id.clone();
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
                let bp = if self.active_id.as_deref() == Some(tid.as_str()) && self.active_raw.is_some() {
                    match resolve_inline_blueprint(self.active_raw.as_ref().unwrap(), &self.assets_dir) {
                        Ok(v) => v,
                        Err(e) => return CuiResult::err(e),
                    }
                } else {
                    match load_blueprint(&tid, &self.assets_dir) {
                        Ok((v, _)) => v,
                        Err(e) => return CuiResult::err(e),
                    }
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
                let mut cache = BuildCache::load(&self.dist_dir);
                if !force && cache.is_valid_hit(&aid, &hash, &self.dist_dir) {
                    let e = cache.entries.get(&aid).unwrap();
                    let mut m = Value::empty_map();
                    m.insert("asset_id", Value::Str(aid.clone()));
                    m.insert("cached", Value::Bool(true));
                    m.insert("total_frames", Value::Int(e.total_frames as i64));
                    return CuiResult::ok(format!("Cache hit for '{aid}' (0ms — unchanged blueprint, use --force to rebuild)"), m);
                }
                let model = match compile_blueprint(&bp) {
                    Ok(m) => m,
                    Err(e) => return CuiResult::err(e),
                };
                match build_asset_pack(&model, &self.dist_dir, &cfg) {
                    Ok(rep) => {
                        cache.record(&rep.asset_id, hash, rep.total_frames, rep.triangles, rep.vertices, rep.files.clone());
                        let _ = cache.save(&self.dist_dir);
                        let _ = refresh_showcase_from_dist(&self.dist_dir);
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

            "batch" => {
                let mut force = false;
                let mut manifest = self.assets_dir.join("batch_starter_pack.yaml");
                for a in args {
                    if a == "--force" || a == "-f" {
                        force = true;
                    } else if !a.starts_with('-') {
                        manifest = PathBuf::from(a);
                    }
                }
                match run_batch_manifest(&manifest, &self.assets_dir, &self.dist_dir, force, |_, _, _| {}) {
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

            "export-3d" | "export-glb" => {
                let target = args.first().map(|s| s.as_str()).or(self.active_id.as_deref());
                let Some(tid) = target else {
                    return CuiResult::err("Usage: export-3d <asset_id>");
                };
                let (bp, _) = match load_blueprint(tid, &self.assets_dir) {
                    Ok(v) => v,
                    Err(e) => return CuiResult::err(e),
                };
                let model = match compile_blueprint(&bp) {
                    Ok(m) => m,
                    Err(e) => return CuiResult::err(e),
                };
                let out_dir = self.dist_dir.join(&model.asset_id);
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

            "preview" => {
                let mut target = self.active_id.clone();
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
                let (bp, _) = match load_blueprint(&tid, &self.assets_dir) {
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
                    RenderOptions { width: 128, height: 128, yaw_deg: yaw, pitch_deg: 24.0, ssaa: 1, outline_px: 1.0, shadow: true, bloom: true },
                );
                CuiResult::ok(render_ansi_preview(&img, cols), Value::Null)
            }

            "report" => match generate_acceptance_report(&self.dist_dir) {
                Ok(p) => {
                    let _ = generate_assets_manifest(&self.dist_dir);
                    CuiResult::ok(format!("Generated HTML acceptance report & assets_manifest.json: {}", p.display()), Value::Null)
                }
                Err(e) => CuiResult::err(e),
            },

            "manifest" => match generate_assets_manifest(&self.dist_dir) {
                Ok((p, m)) => {
                    let vis = m.get_path("counts.visual").and_then(|v| v.as_i64()).unwrap_or(0);
                    let aud = m.get_path("counts.audio").and_then(|v| v.as_i64()).unwrap_or(0);
                    CuiResult::ok(format!("Generated {} ({vis} visual, {aud} audio)", p.display()), m)
                }
                Err(e) => CuiResult::err(e),
            },

            "export-pack" | "export_pack" => {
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
                let dest = out_dir.unwrap_or_else(|| self.dist_dir.join("export_packs").join(&target));
                match export_engine_pack(&self.dist_dir, &dest, &target, include_3d) {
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

            "audio" => self.execute_audio_command(args),

            "map" => self.execute_map_command(args),

            "ui" => match build_xianmeng_ui_kit(&self.dist_dir) {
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
            },

            "audit" => match run_full_quality_audit(&self.dist_dir) {
                Ok(rep) => {
                    let mut lines = vec![format!(
                        "Dual-Modal Audit {}: Visual {}/{} PASS | Audio {}/{} PASS | Map {}/{} PASS | {} warnings ({}ms) -> {}",
                        if rep.ok { "PASSED" } else { "FAILED" },
                        rep.visual_passed,
                        rep.visual_total,
                        rep.audio_passed,
                        rep.audio_total,
                        rep.map_passed,
                        rep.map_total,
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
            },

            "import-mesh" | "import_mesh" => {
                if args.len() < 2 {
                    return CuiResult::err("Usage: import-mesh <file.obj|file.glb> <asset_id> [name] [--shader cloth|jade|metal] [--color #hex] [--height 1.25]");
                }
                let src = PathBuf::from(&args[0]);
                if !src.is_file() {
                    return CuiResult::err(format!("Mesh file not found: {}", src.display()));
                }
                let aid = args[1].clone();
                let mut name = aid.clone();
                let mut shader = "cloth".to_string();
                let mut color = "primary".to_string();
                let mut height = 1.25f64;
                let mut i = 2usize;
                while i < args.len() {
                    match args[i].as_str() {
                        "--shader" | "-s" if i + 1 < args.len() => { shader = args[i + 1].clone(); i += 2; }
                        "--color" | "-c" if i + 1 < args.len() => { color = args[i + 1].clone(); i += 2; }
                        "--height" | "-h" if i + 1 < args.len() => { height = args[i + 1].parse().unwrap_or(1.25); i += 2; }
                        other if !other.starts_with('-') && i == 2 => { name = other.to_string(); i += 1; }
                        _ => i += 1,
                    }
                }
                let ext = src.extension().and_then(|s| s.to_str()).unwrap_or("glb").to_lowercase();
                let mesh_dir = self.assets_dir.join("meshes");
                let _ = fs::create_dir_all(&mesh_dir);
                let mesh_dst = mesh_dir.join(format!("{aid}.{ext}"));
                if let Err(e) = fs::copy(&src, &mesh_dst) {
                    return CuiResult::err(format!("Copy mesh: {e}"));
                }
                let mut bp = Value::empty_map();
                bp.insert("id", Value::Str(aid.clone()));
                bp.insert("name", Value::Str(name));
                bp.insert("category", Value::Str("external".into()));
                bp.insert("description", Value::Str(format!("导入外部 3D 模型 ({ext}) 国风化资产")));
                bp.insert("dye_preset", Value::Str("qingyun".into()));
                let mut em = Value::empty_map();
                em.insert("path", Value::Str(format!("assets/meshes/{aid}.{ext}")));
                em.insert("target_height", Value::Float(height));
                em.insert("shader", Value::Str(shader));
                em.insert("color", Value::Str(color));
                em.insert("outline", Value::Bool(true));
                bp.insert("external_mesh", em);
                let bp_dst = self.assets_dir.join("custom").join(format!("{aid}.yaml"));
                if let Err(e) = save_blueprint(&bp, &bp_dst) {
                    return CuiResult::err(e);
                }
                self.active_id = Some(aid.clone());
                self.active_path = Some(bp_dst.clone());
                self.active_raw = Some(bp);
                self.compile_active_result(format!("Imported external .{ext} mesh as Guofeng asset '{aid}' -> {}", bp_dst.display()))
            }

            "stats" => {
                let catalog = discover_blueprints(&self.assets_dir);
                let mut by_cat: BTreeMap<String, usize> = BTreeMap::new();
                let mut built = 0usize;
                for id in catalog.keys() {
                    if let Ok((bp, _)) = load_blueprint(id, &self.assets_dir) {
                        *by_cat.entry(bp.get_str("category", "other")).or_insert(0) += 1;
                    }
                    if self.dist_dir.join(id).join("atlas.json").exists() {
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

            _ => CuiResult::err(format!("Unknown CUI command '{cmd}'. Type 'help' to list commands.")),
        }
    }

    fn compile_active_result(&self, msg: String) -> CuiResult {
        let Some(raw) = &self.active_raw else {
            return CuiResult::ok(msg, Value::Null);
        };
        let yaml_str = raw.to_yaml();
        let resolved = match resolve_inline_blueprint(raw, &self.assets_dir) {
            Ok(v) => v,
            Err(e) => return CuiResult::err(e),
        };
        let model = match compile_blueprint(&resolved) {
            Ok(m) => m,
            Err(e) => return CuiResult::err(e),
        };
        let mut r = CuiResult::ok(
            format!("{msg} ({} verts, {} tris)", model.vertex_count(), model.triangle_count()),
            model.stats_value(),
        );
        r.active_id = self.active_id.clone();
        r.mutated_yaml = Some(yaml_str);
        r.compiled_ir = Some(model.to_ir_value());
        r
    }

    fn execute_audio_command(&mut self, args: &[String]) -> CuiResult {
        let sub = args.first().map(|s| s.to_lowercase()).unwrap_or_else(|| "list".into());
        let rest = if args.is_empty() { &[] } else { &args[1..] };
        match sub.as_str() {
            "list" | "ls" => {
                let filter = rest.first().map(|s| s.to_lowercase());
                let cat = discover_audio_blueprints(&self.assets_dir);
                let mut lines = Vec::new();
                let mut arr = Vec::new();
                for (id, path) in &cat {
                    if let Ok((bp, _)) = load_audio_blueprint(id, &self.assets_dir) {
                        let kind = bp.get_path("audio.kind").and_then(|v| v.as_str()).unwrap_or("bgm").to_string();
                        if let Some(ref f) = filter {
                            if &kind != f {
                                continue;
                            }
                        }
                        let name = bp.get_str("name", id);
                        let built = self.dist_dir.join("audio").join(id).join("audio.json").is_file();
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
                let dest = self.assets_dir.join("audio").join(sub_dir).join(format!("{id}.yaml"));
                if let Err(e) = save_audio_blueprint(&bp, &dest) {
                    return CuiResult::err(e);
                }
                let mut r = CuiResult::ok(format!("Created declarative {kind} audio blueprint '{id}' at {}", dest.display()), bp.clone());
                r.mutated_yaml = Some(bp.to_yaml());
                r
            }

            "validate" => {
                let target = rest.first().map(|s| s.as_str()).unwrap_or("all");
                let ids: Vec<String> = if target == "all" {
                    discover_audio_blueprints(&self.assets_dir).into_keys().collect()
                } else {
                    vec![target.to_string()]
                };
                let mut passed = 0usize;
                let mut failed = 0usize;
                let mut lines = Vec::new();
                for id in ids {
                    match load_audio_blueprint(&id, &self.assets_dir) {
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
                let mut r = CuiResult::ok(format!("Audio validation: {passed} passed, {failed} failed\n{}", lines.join("\n")), d);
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
                let (bp, _) = match load_audio_blueprint(target, &self.assets_dir) {
                    Ok(v) => v,
                    Err(e) => return CuiResult::err(e),
                };
                let num_vars = variants.unwrap_or_else(|| {
                    bp.get_path("audio.variants").and_then(|v| v.as_i64()).map(|n| n as usize).unwrap_or(1)
                });
                match build_audio_asset(&bp, &self.dist_dir, num_vars) {
                    Ok(rep) => {
                        let _ = generate_assets_manifest(&self.dist_dir);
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
                match build_all_audio(&self.assets_dir, &self.dist_dir, sfx_vars) {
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
                let path = match crate::audio::resolve_audio_path(target, &self.assets_dir) {
                    Ok(p) => p,
                    Err(e) => return CuiResult::err(e),
                };
                let _ = fs::remove_file(&path);
                let out_dir = self.dist_dir.join("audio").join(target);
                if out_dir.is_dir() {
                    let _ = fs::remove_dir_all(&out_dir);
                }
                let _ = generate_assets_manifest(&self.dist_dir);
                CuiResult::ok(format!("Deleted audio blueprint '{target}'"), Value::Null)
            }

            _ => CuiResult::err(format!("Unknown audio subcommand '{sub}'. Use: audio list|instruments|new|validate|build|batch|delete")),
        }
    }

    fn execute_map_command(&mut self, args: &[String]) -> CuiResult {
        let sub = args.first().map(|s| s.to_lowercase()).unwrap_or_else(|| "list".into());
        let rest = if args.is_empty() { &[] } else { &args[1..] };
        match sub.as_str() {
            "list" | "ls" => {
                let cat = discover_maps(&self.assets_dir);
                let mut lines = Vec::new();
                let mut arr = Vec::new();
                for (id, path) in &cat {
                    if let Ok((m, _)) = load_map(id, &self.assets_dir) {
                        let c = analyze_map_connectivity(&m);
                        let built = self.dist_dir.join("maps").join(id).join("map.json").is_file();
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
                let dest = match save_map(&m, &self.assets_dir) {
                    Ok(p) => p,
                    Err(e) => return CuiResult::err(e),
                };
                let _ = build_map_asset(&m, &self.dist_dir);
                CuiResult::ok(format!("Created & built map '{id}' ({w}x{h}) -> {}", dest.display()), m.to_value())
            }

            "validate" => {
                let target = rest.first().map(|s| s.as_str()).unwrap_or("all");
                let ids: Vec<String> = if target == "all" {
                    discover_maps(&self.assets_dir).into_keys().collect()
                } else {
                    vec![target.to_string()]
                };
                let mut passed = 0usize;
                let mut failed = 0usize;
                let mut lines = Vec::new();
                for id in ids {
                    match load_map(&id, &self.assets_dir) {
                        Ok((m, _)) => {
                            let c = analyze_map_connectivity(&m);
                            if c.errors.is_empty() {
                                passed += 1;
                                lines.push(format!("  [PASS] {id:<24} {}x{} walkable={}/{} ({:.1}%) islands={}", m.width, m.height, c.walkable_cells, c.total_cells, c.walkable_pct, c.islands));
                            } else {
                                failed += 1;
                                lines.push(format!("  [FAIL] {id}: {}", c.errors.join("; ")));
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

            "build" => {
                let Some(target) = rest.first() else {
                    return CuiResult::err("Usage: map build <map_id>");
                };
                let (m, _) = match load_map(target, &self.assets_dir) {
                    Ok(v) => v,
                    Err(e) => return CuiResult::err(e),
                };
                match build_map_asset(&m, &self.dist_dir) {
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

            "batch" => match build_all_maps(&self.assets_dir, &self.dist_dir) {
                Ok(reps) => CuiResult::ok(
                    format!("Built {} 2.5D tile map(s) & updated assets_manifest.json", reps.len()),
                    Value::Seq(reps.iter().map(|r| r.to_value()).collect()),
                ),
                Err(e) => CuiResult::err(e),
            },

            "terrains" => CuiResult::ok("Built-in 2.5D terrain palette (0..7)", terrain_palette_value()),

            "delete" | "rm" => {
                let Some(target) = rest.first() else {
                    return CuiResult::err("Usage: map delete <map_id>");
                };
                let Ok(p) = resolve_map_path(target, &self.assets_dir) else {
                    return CuiResult::err(format!("Map '{target}' not found"));
                };
                let _ = fs::remove_file(&p);
                let _ = fs::remove_dir_all(self.dist_dir.join("maps").join(target));
                let _ = generate_assets_manifest(&self.dist_dir);
                CuiResult::ok(format!("Deleted map '{target}'"), Value::Null)
            }

            _ => CuiResult::err(format!("Unknown map subcommand '{sub}'. Use: map list|new|validate|build|batch|terrains|delete")),
        }
    }
}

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

pub fn parse_vec3_arg(s: &str, def: [f32; 3]) -> [f32; 3] {
    let clean = s.trim().trim_start_matches('[').trim_end_matches(']');
    let nums: Vec<f32> = clean.split(',').filter_map(|p| p.trim().parse::<f32>().ok()).collect();
    if nums.len() == 1 {
        [nums[0], nums[0], nums[0]]
    } else if nums.len() >= 3 {
        [nums[0], nums[1], nums[2]]
    } else {
        def
    }
}

pub fn tokenize_shell(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_sq = false;
    let mut in_dq = false;
    let mut escaped = false;
    for ch in line.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        match ch {
            '\\' if !in_sq => escaped = true,
            '\'' if !in_dq => in_sq = !in_sq,
            '"' if !in_sq => in_dq = !in_dq,
            c if c.is_whitespace() && !in_sq && !in_dq => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn help_text() -> String {
    [
        "XianForge Pure Rust CUI Commands:",
        "  list [category]                        List blueprints (character|npc|creature|item|scene|vfx)",
        "  presets                                Show 8 Guofeng dye presets & generator options",
        "  validate [id|all]                      Validate schema & compile 3D IR",
        "  use <id>                               Select active blueprint in session",
        "  inspect [id]                           Inspect mesh vertices, triangles, bones & animations",
        "  new <cat> <id> [name] [--template T]   Scaffold & save a new parametric blueprint",
        "  clone <src> <new_id> [name] [--dye D]  Clone/fork an existing asset with dye preset",
        "  set [id] <dotted.key> <value>          Live mutate blueprint param (e.g. set weapon.type spear)",
        "  dye [id] <preset>                      Apply dye preset (qingyun|zhuque|xuanwu|cuiyu|taohua|liujin|hanbing|mojia)",
        "  add-part <name> <prim> [bone] [color]  Append procedural 3D primitive to active model",
        "  undo / redo / save                     Session history & save YAML to disk",
        "  delete <id>                            Delete blueprint & exported dist folder",
        "  build [id] [--size N] [--dirs 1|4|8]   Render 2.5D Sprite Sheets, GIFs, Portraits & GLB",
        "  batch [manifest.yaml]                  Parallel batch-build starter pack + showcase + report",
        "  export-3d [id]                         Export binary glTF 2.0 (.glb) & Wavefront (.obj)",
        "  export-pack [--target game-client]     Export runtime pack + assets_manifest.json + SHA256SUMS",
        "  import-mesh <file.obj|.glb> <id> [name] Import external 3D mesh into Guofeng Cel-Shader pipeline",
        "  audio list|instruments|new|validate|build|batch  Declarative pure-Rust Guofeng BGM & SFX engine",
        "  map list|new|validate|build|batch      2.5D tile map & walkable/blocked collision grid builder",
        "  ui                                     Generate XianMeng Guofeng UI Kit PNGs + 9-Slice ui_slices.json",
        "  audit                                  Run automated Visual + Audio dual-modal quality gate -> audit_report.json",
        "  preview [id] [--yaw DEG]               ANSI true-color terminal preview",
        "  report / stats                         Regenerate HTML report or display project stats",
    ]
    .join("\n")
}
