//! CUI live blueprint mutation, part/bone editing, undo/redo history, and external mesh import commands.

use std::fs;
use std::path::PathBuf;

use crate::core::blueprint::{resolve_blueprint_path, save_blueprint};
use crate::core::data::{parse_cli_value, Value};
use crate::core::palette::dye_presets;

use super::{parse_vec3_arg, CuiContext, CuiResult};

pub(super) fn cmd_set(ctx: &mut CuiContext, args: &[String]) -> CuiResult {
    // Supports BOTH `set k=v k2=v2 ...`, `set <dotted.key> <val>`, and `set <asset_id> <dotted.key> <val>`
    let has_kv = args.iter().any(|a| a.contains('='));
    if has_kv {
        let mut start_idx = 0usize;
        let mut auto_save = false;
        if !args.is_empty() && !args[0].contains('=') && resolve_blueprint_path(&args[0], &ctx.assets_dir).is_ok() {
            if let Err(e) = ctx.select_asset(&args[0]) {
                return CuiResult::err(e);
            }
            start_idx = 1;
            auto_save = true;
        }
        let Some(cur) = ctx.active_raw.clone() else {
            return CuiResult::err("No active blueprint selected. Run 'use <id>' first.");
        };
        ctx.undo_stack.push(cur.clone());
        ctx.redo_stack.clear();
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
        ctx.active_raw = Some(next.clone());
        if auto_save {
            if let Some(p) = &ctx.active_path {
                let _ = save_blueprint(&next, p);
            }
        }
        return ctx.compile_active_result(format!("Set {}", summary.join(", ")));
    }
    let (key, val_str, auto_save) = if args.len() >= 3 && resolve_blueprint_path(&args[0], &ctx.assets_dir).is_ok() {
        if let Err(e) = ctx.select_asset(&args[0]) {
            return CuiResult::err(e);
        }
        (args[1].as_str(), args[2..].join(" "), true)
    } else if args.len() >= 2 {
        (args[0].as_str(), args[1..].join(" "), false)
    } else {
        return CuiResult::err("Usage: set [asset_id] <dotted.key> <value> | set key=val ...");
    };
    let Some(cur) = ctx.active_raw.clone() else {
        return CuiResult::err("No active blueprint selected. Run 'use <id>' or 'set <id> <key> <val>'");
    };
    ctx.undo_stack.push(cur.clone());
    ctx.redo_stack.clear();
    let mut next = cur;
    let parsed = parse_cli_value(&val_str);
    if let Err(e) = next.set_path(key, parsed) {
        return CuiResult::err(e);
    }
    ctx.active_raw = Some(next.clone());
    if auto_save {
        if let Some(p) = &ctx.active_path {
            let _ = save_blueprint(&next, p);
        }
    }
    ctx.compile_active_result(format!("Set {key} = {val_str}"))
}

pub(super) fn cmd_dye(ctx: &mut CuiContext, args: &[String]) -> CuiResult {
    // Accepts: `dye <preset>` (on active) OR `dye <asset_id> <preset>`
    let (preset, auto_save) = if args.len() >= 2 && resolve_blueprint_path(&args[0], &ctx.assets_dir).is_ok() {
        if let Err(e) = ctx.select_asset(&args[0]) {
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
    let Some(cur) = ctx.active_raw.clone() else {
        return CuiResult::err("No active blueprint selected. Run 'use <id>' or 'dye <id> <preset>'");
    };
    ctx.undo_stack.push(cur.clone());
    ctx.redo_stack.clear();
    let mut next = cur;
    next.insert("dye_preset", Value::Str(preset.clone()));
    // Clear conflicting explicit primary/secondary/accent/ribbon overrides so dye takes immediate effect
    if let Some(Value::Map(pal)) = next.get_mut("palette") {
        pal.retain(|(k, _)| !matches!(k.as_str(), "primary" | "secondary" | "accent" | "ribbon" | "boots" | "weapon_glow"));
    }
    ctx.active_raw = Some(next.clone());
    if auto_save {
        if let Some(p) = &ctx.active_path {
            let _ = save_blueprint(&next, p);
        }
    }
    ctx.compile_active_result(format!("Applied dye preset '{preset}'"))
}

pub(super) fn cmd_tier(ctx: &mut CuiContext, args: &[String]) -> CuiResult {
    // Accepts: `tier <C|B|A|S|1..4> [ignited|off]` OR `tier <asset_id> <tier> [ignited|off]`
    let mut rest: &[String] = args;
    let mut auto_save = false;
    if rest.len() >= 2 && resolve_blueprint_path(&rest[0], &ctx.assets_dir).is_ok() {
        if let Err(e) = ctx.select_asset(&rest[0]) {
            return CuiResult::err(e);
        }
        rest = &rest[1..];
        auto_save = true;
    }
    if rest.is_empty() {
        return CuiResult::err("Usage: tier [asset_id] <C|B|A|S|1|2|3|4> [ignited|off]");
    }
    let tier_num: i64 = match rest[0].trim().to_ascii_uppercase().as_str() {
        "C" | "1" => 1,
        "B" | "2" => 2,
        "A" | "3" => 3,
        "S" | "4" => 4,
        other => return CuiResult::err(format!("Unknown weapon tier '{other}'. Use C/B/A/S or 1..4.")),
    };
    let ignited_opt = rest.get(1).map(|s| matches!(s.to_ascii_lowercase().as_str(), "ignited" | "on" | "true" | "1"));
    let Some(cur) = ctx.active_raw.clone() else {
        return CuiResult::err("No active blueprint selected. Run 'use <id>' or 'tier <id> <C|B|A|S>'");
    };
    ctx.undo_stack.push(cur.clone());
    ctx.redo_stack.clear();
    let mut next = cur;
    let _ = next.set_path("weapon.tier", Value::Int(tier_num));
    if let Some(ig) = ignited_opt {
        let _ = next.set_path("weapon.ignited", Value::Bool(ig));
    }
    ctx.active_raw = Some(next.clone());
    if auto_save {
        if let Some(p) = &ctx.active_path {
            let _ = save_blueprint(&next, p);
        }
    }
    let grade_lbl = xianforge_core::builders::weapon_tiers::tier_grade_label(tier_num as u8);
    let ig_note = match ignited_opt {
        Some(true) => " + Lv7+ 潜能引燃神兵光环",
        Some(false) => " (关闭潜能引燃)",
        None => "",
    };
    ctx.compile_active_result(format!("Applied weapon tier {grade_lbl} (T{tier_num}){ig_note}"))
}

pub(super) fn cmd_add_part(ctx: &mut CuiContext, args: &[String]) -> CuiResult {
    if args.len() < 2 {
        return CuiResult::err("Usage: add-part <name> <sphere|box|cylinder|torus|crystal> [bone=torso] [color=accent]");
    }
    let Some(cur) = ctx.active_raw.clone() else {
        return CuiResult::err("No active blueprint selected. Run 'use <id>' first.");
    };
    ctx.undo_stack.push(cur.clone());
    ctx.redo_stack.clear();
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
    ctx.active_raw = Some(next);
    ctx.compile_active_result(format!("Added procedural part '{}' ({})", args[0], args[1]))
}

pub(super) fn cmd_scale_part(ctx: &mut CuiContext, args: &[String]) -> CuiResult {
    if args.len() < 2 {
        return CuiResult::err("Usage: scale-part <part_name> <scale | sx,sy,sz>");
    }
    let Some(cur) = ctx.active_raw.clone() else {
        return CuiResult::err("No active blueprint selected. Run 'use <id>' first.");
    };
    let scl = parse_vec3_arg(&args[1], [1.0; 3]);
    ctx.undo_stack.push(cur.clone());
    ctx.redo_stack.clear();
    let mut next = cur;
    let key = format!("part_edits.{}.scale", args[0]);
    let _ = next.set_path(&key, Value::Seq(scl.iter().map(|&x| Value::Float(x as f64)).collect()));
    ctx.active_raw = Some(next);
    ctx.compile_active_result(format!("Scaled part '{}' to [{:.2}, {:.2}, {:.2}]", args[0], scl[0], scl[1], scl[2]))
}

pub(super) fn cmd_move_part(ctx: &mut CuiContext, args: &[String]) -> CuiResult {
    if args.len() < 2 {
        return CuiResult::err("Usage: move-part <part_name> <dx,dy,dz>");
    }
    let Some(cur) = ctx.active_raw.clone() else {
        return CuiResult::err("No active blueprint selected. Run 'use <id>' first.");
    };
    let pos = parse_vec3_arg(&args[1], [0.0; 3]);
    ctx.undo_stack.push(cur.clone());
    ctx.redo_stack.clear();
    let mut next = cur;
    let key = format!("part_edits.{}.pos", args[0]);
    let _ = next.set_path(&key, Value::Seq(pos.iter().map(|&x| Value::Float(x as f64)).collect()));
    ctx.active_raw = Some(next);
    ctx.compile_active_result(format!("Moved part '{}' by [{:.3}, {:.3}, {:.3}]", args[0], pos[0], pos[1], pos[2]))
}

pub(super) fn cmd_rot_part(ctx: &mut CuiContext, args: &[String]) -> CuiResult {
    if args.len() < 2 {
        return CuiResult::err("Usage: rot-part <part_name> <rx,ry,rz>");
    }
    let Some(cur) = ctx.active_raw.clone() else {
        return CuiResult::err("No active blueprint selected. Run 'use <id>' first.");
    };
    let rot = parse_vec3_arg(&args[1], [0.0; 3]);
    ctx.undo_stack.push(cur.clone());
    ctx.redo_stack.clear();
    let mut next = cur;
    let key = format!("part_edits.{}.rot", args[0]);
    let _ = next.set_path(&key, Value::Seq(rot.iter().map(|&x| Value::Float(x as f64)).collect()));
    ctx.active_raw = Some(next);
    ctx.compile_active_result(format!("Rotated part '{}' by [{:.1}, {:.1}, {:.1}] deg", args[0], rot[0], rot[1], rot[2]))
}

pub(super) fn cmd_toggle_part_visibility(ctx: &mut CuiContext, args: &[String], hide: bool) -> CuiResult {
    let Some(pname) = args.first() else {
        return CuiResult::err("Usage: hide-part <part_name> | show-part <part_name>");
    };
    let Some(cur) = ctx.active_raw.clone() else {
        return CuiResult::err("No active blueprint selected. Run 'use <id>' first.");
    };
    ctx.undo_stack.push(cur.clone());
    ctx.redo_stack.clear();
    let mut next = cur;
    let key = format!("part_edits.{pname}.hidden");
    let _ = next.set_path(&key, Value::Bool(hide));
    ctx.active_raw = Some(next);
    ctx.compile_active_result(format!("{} part '{}'", if hide { "Hidden" } else { "Shown" }, pname))
}

pub(super) fn cmd_scale_bone(ctx: &mut CuiContext, args: &[String]) -> CuiResult {
    if args.len() < 2 {
        return CuiResult::err("Usage: scale-bone <bone_name> <scale | sx,sy,sz>");
    }
    let Some(cur) = ctx.active_raw.clone() else {
        return CuiResult::err("No active blueprint selected. Run 'use <id>' first.");
    };
    let scl = parse_vec3_arg(&args[1], [1.0; 3]);
    ctx.undo_stack.push(cur.clone());
    ctx.redo_stack.clear();
    let mut next = cur;
    let key = format!("bone_edits.{}.scale", args[0]);
    let _ = next.set_path(&key, Value::Seq(scl.iter().map(|&x| Value::Float(x as f64)).collect()));
    ctx.active_raw = Some(next);
    ctx.compile_active_result(format!("Scaled bone '{}' to [{:.2}, {:.2}, {:.2}]", args[0], scl[0], scl[1], scl[2]))
}

pub(super) fn cmd_reset_edits(ctx: &mut CuiContext) -> CuiResult {
    let Some(cur) = ctx.active_raw.clone() else {
        return CuiResult::err("No active blueprint selected. Run 'use <id>' first.");
    };
    ctx.undo_stack.push(cur.clone());
    ctx.redo_stack.clear();
    let mut next = cur;
    next.remove("part_edits");
    next.remove("bone_edits");
    ctx.active_raw = Some(next);
    ctx.compile_active_result("Reset all part_edits and bone_edits".into())
}

pub(super) fn cmd_undo(ctx: &mut CuiContext) -> CuiResult {
    let Some(prev) = ctx.undo_stack.pop() else {
        return CuiResult::err("Nothing to undo");
    };
    if let Some(cur) = ctx.active_raw.take() {
        ctx.redo_stack.push(cur);
    }
    ctx.active_raw = Some(prev);
    ctx.compile_active_result("Undid last change".into())
}

pub(super) fn cmd_redo(ctx: &mut CuiContext) -> CuiResult {
    let Some(next) = ctx.redo_stack.pop() else {
        return CuiResult::err("Nothing to redo");
    };
    if let Some(cur) = ctx.active_raw.take() {
        ctx.undo_stack.push(cur);
    }
    ctx.active_raw = Some(next);
    ctx.compile_active_result("Redid change".into())
}

pub(super) fn cmd_import_mesh(ctx: &mut CuiContext, args: &[String]) -> CuiResult {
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
    let mesh_dir = ctx.assets_dir.join("meshes");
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
    let bp_dst = ctx.assets_dir.join("custom").join(format!("{aid}.yaml"));
    if let Err(e) = save_blueprint(&bp, &bp_dst) {
        return CuiResult::err(e);
    }
    ctx.active_id = Some(aid.clone());
    ctx.active_path = Some(bp_dst.clone());
    ctx.active_raw = Some(bp);
    ctx.compile_active_result(format!("Imported external .{ext} mesh as Guofeng asset '{aid}' -> {}", bp_dst.display()))
}
