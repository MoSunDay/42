//! CUI `ui` subcommand group: `xianforge ui list|check|inspect|new|render|kit`.
//!
//! Manages declarative pure-text Guofeng UI blueprints (`assets/ui/*.yaml`) compiled through
//! `xianforge-core`'s deterministic procedural UI engine (zero static PNG bloat).

use std::fs;
use std::path::{Path, PathBuf};

use xianforge_core::{
    parse_ui_blueprint_yaml, render_ui_blueprint, scaffold_ui_blueprint_yaml,
    validate_ui_blueprint, UiAssetBlueprint, UiAssetKind, UiGlyphKind,
};

use crate::core::data::Value;

use super::{cmd_build, CuiContext, CuiResult};

const MAX_DECLARATIVE_UI_BYTES: usize = 16 * 1024;

const REQUIRED_AUTH_CREATOR_UI_IDS: &[&str] = &[
    "ui_login_plaque_banner",
    "ui_login_card_frame",
    "ui_creator_rail_frame",
    "ui_creator_bar_frame",
    "ui_input_slot_9slice",
    "ui_input_slot_focus_9slice",
    "ui_btn_cta_gold_9slice",
    "ui_btn_cta_gold_hover_9slice",
    "ui_btn_jade_9slice",
    "ui_btn_chip_active_9slice",
    "ui_divider_cloud",
    "ui_emblem_sword_crest",
    "ui_emblem_dice",
    "ui_emblem_reset",
    "ui_emblem_rotate",
    "ui_emblem_gender_male",
    "ui_emblem_gender_female",
    "ui_emblem_back",
    "ui_emblem_lotus",
];

pub(super) fn execute_ui_command(ctx: &mut CuiContext, args: &[String]) -> CuiResult {
    let Some(sub) = args.first().map(|s| s.to_lowercase()) else {
        return cmd_build::cmd_ui(ctx);
    };
    let rest = &args[1..];
    match sub.as_str() {
        "list" | "ls" => cmd_ui_list(ctx, rest),
        "check" | "validate" | "audit" => cmd_ui_check(ctx),
        "inspect" | "info" => cmd_ui_inspect(ctx, rest),
        "new" | "create" | "scaffold" => cmd_ui_scaffold(ctx, rest),
        "render" | "build" => cmd_ui_render(ctx, rest),
        "kit" => cmd_build::cmd_ui(ctx),
        _ => CuiResult::err(format!(
            "Unknown ui subcommand '{sub}'. Use: ui list|check|inspect|new|render|kit"
        )),
    }
}

fn discover_ui_yaml_files(assets_dir: &Path) -> Vec<PathBuf> {
    let ui_dir = assets_dir.join("ui");
    let Ok(rd) = fs::read_dir(&ui_dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("yaml"))
        .collect();
    files.sort();
    files
}

fn load_all_ui_blueprints(assets_dir: &Path) -> Result<Vec<(PathBuf, usize, UiAssetBlueprint)>, String> {
    let mut out = Vec::new();
    for path in discover_ui_yaml_files(assets_dir) {
        let text = fs::read_to_string(&path)
            .map_err(|e| format!("Read {}: {e}", path.display()))?;
        let bp = parse_ui_blueprint_yaml(&text)
            .map_err(|e| format!("Parse {}: {e}", path.display()))?;
        out.push((path, text.len(), bp));
    }
    Ok(out)
}

fn cmd_ui_list(ctx: &CuiContext, args: &[String]) -> CuiResult {
    let screen_filter = args.first().map(|s| s.to_lowercase());
    let items = match load_all_ui_blueprints(&ctx.assets_dir) {
        Ok(v) => v,
        Err(e) => return CuiResult::err(e),
    };
    let mut lines = vec!["Declarative Pure-Text UI Blueprints (assets/ui/*.yaml):".to_string()];
    let mut rows = Vec::new();
    let mut total_bytes = 0usize;
    for (_path, bytes, bp) in &items {
        if screen_filter
            .as_deref()
            .is_some_and(|f| f != "all" && bp.screen != f)
        {
            continue;
        }
        total_bytes += *bytes;
        lines.push(format!(
            "  {:<30} {:<8} {:<16} {:>3}x{:<3} slice={:?} {:>4} B  {}",
            bp.id,
            bp.screen,
            bp.kind.as_str(),
            bp.width,
            bp.height,
            bp.slice_9,
            bytes,
            bp.name
        ));
        let mut m = Value::empty_map();
        m.insert("id", Value::Str(bp.id.clone()));
        m.insert("screen", Value::Str(bp.screen.clone()));
        m.insert("kind", Value::Str(bp.kind.as_str().into()));
        m.insert("width", Value::Int(bp.width as i64));
        m.insert("height", Value::Int(bp.height as i64));
        m.insert("raw_bytes", Value::Int(*bytes as i64));
        rows.push(m);
    }
    lines.push(format!(
        "Total: {} declarative UI blueprints ({} B raw / {:.2} KiB, 0 static PNGs)",
        rows.len(),
        total_bytes,
        total_bytes as f64 / 1024.0
    ));
    let mut data = Value::empty_map();
    data.insert("count", Value::Int(rows.len() as i64));
    data.insert("total_raw_bytes", Value::Int(total_bytes as i64));
    data.insert("items", Value::Seq(rows));
    CuiResult::ok(lines.join("\n"), data)
}

fn cmd_ui_check(ctx: &CuiContext) -> CuiResult {
    let items = match load_all_ui_blueprints(&ctx.assets_dir) {
        Ok(v) => v,
        Err(e) => return CuiResult::err(e),
    };
    let mut errors = Vec::new();
    let mut ids = std::collections::BTreeSet::new();
    let mut total_bytes = 0usize;
    for (_path, bytes, bp) in &items {
        total_bytes += *bytes;
        ids.insert(bp.id.clone());
        errors.extend(validate_ui_blueprint(bp));
        let rendered = render_ui_blueprint(bp);
        let vis = rendered.image.data.as_chunks::<4>().0.iter().filter(|p| p[3] > 20).count();
        if vis < 24 {
            errors.push(format!("{}: rendered output has too few visible pixels ({vis})", bp.id));
        }
    }
    for req in REQUIRED_AUTH_CREATOR_UI_IDS {
        if !ids.contains(*req) {
            errors.push(format!("missing required Login/CreateChar UI blueprint '{req}'"));
        }
    }
    if total_bytes > MAX_DECLARATIVE_UI_BYTES {
        errors.push(format!(
            "total declarative UI YAML bytes ({total_bytes} B) exceeded budget ({MAX_DECLARATIVE_UI_BYTES} B)"
        ));
    }
    let mut data = Value::empty_map();
    data.insert("ok", Value::Bool(errors.is_empty()));
    data.insert("count", Value::Int(items.len() as i64));
    data.insert("total_raw_bytes", Value::Int(total_bytes as i64));
    if errors.is_empty() {
        CuiResult::ok(
            format!(
                "✓ Declarative UI Check PASS: {} blueprints validated & rendered ({} B raw / {:.2} KiB <= 16 KiB, 100% Login & CreateChar coverage)",
                items.len(),
                total_bytes,
                total_bytes as f64 / 1024.0
            ),
            data,
        )
    } else {
        let mut r = CuiResult::err(format!(
            "Declarative UI Check FAILED ({} errors):\n  - {}",
            errors.len(),
            errors.join("\n  - ")
        ));
        r.data = data;
        r
    }
}

fn cmd_ui_inspect(ctx: &CuiContext, args: &[String]) -> CuiResult {
    let Some(target) = args.first() else {
        return CuiResult::err("Usage: ui inspect <ui_blueprint_id>");
    };
    let path = ctx.assets_dir.join("ui").join(format!("{target}.yaml"));
    let text = match fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => return CuiResult::err(format!("Read {}: {e}", path.display())),
    };
    let bp = match parse_ui_blueprint_yaml(&text) {
        Ok(b) => b,
        Err(e) => return CuiResult::err(e),
    };
    let rendered = render_ui_blueprint(&bp);
    let vis = rendered.image.data.as_chunks::<4>().0.iter().filter(|p| p[3] > 20).count();
    let total = (rendered.image.width * rendered.image.height) as usize;
    let mut data = Value::empty_map();
    data.insert("id", Value::Str(bp.id.clone()));
    data.insert("kind", Value::Str(bp.kind.as_str().into()));
    data.insert("raw_bytes", Value::Int(text.len() as i64));
    data.insert("visible_pixels", Value::Int(vis as i64));
    CuiResult::ok(
        format!(
            "UI Blueprint '{}' ({})\n  screen={} kind={} size={}x{} slice_9={:?} raw={} B\n  palette: top={} bot={} border={} hi={} accent={}\n  rendered: {vis}/{total} visible pixels",
            bp.id, bp.name, bp.screen, bp.kind.as_str(), bp.width, bp.height, bp.slice_9, text.len(),
            bp.palette.bg_top, bp.palette.bg_bot, bp.palette.border, bp.palette.highlight, bp.palette.accent
        ),
        data,
    )
}

fn cmd_ui_scaffold(ctx: &CuiContext, args: &[String]) -> CuiResult {
    let Some(id) = args.first() else {
        return CuiResult::err(
            "Usage: ui new <id> [--kind panel_9slice|plaque_banner|button_9slice|input_9slice|divider_ornament|emblem_icon] [--screen login|create|shared] [--name NAME] [--glyph G] [--overwrite]",
        );
    };
    let mut kind = UiAssetKind::Panel9Slice;
    let mut screen = "shared".to_string();
    let mut name = id.clone();
    let mut glyph = UiGlyphKind::None;
    let mut overwrite = false;
    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--kind" if i + 1 < args.len() => {
                match UiAssetKind::from_str_id(&args[i + 1]) {
                    Ok(k) => kind = k,
                    Err(e) => return CuiResult::err(e),
                }
                i += 2;
            }
            "--screen" if i + 1 < args.len() => { screen = args[i + 1].clone(); i += 2; }
            "--name" if i + 1 < args.len() => { name = args[i + 1].clone(); i += 2; }
            "--glyph" if i + 1 < args.len() => {
                match UiGlyphKind::from_str_id(&args[i + 1]) {
                    Ok(g) => glyph = g,
                    Err(e) => return CuiResult::err(e),
                }
                i += 2;
            }
            "--overwrite" => { overwrite = true; i += 1; }
            _ => i += 1,
        }
    }
    let dir = ctx.assets_dir.join("ui");
    if let Err(e) = fs::create_dir_all(&dir) {
        return CuiResult::err(format!("mkdir {}: {e}", dir.display()));
    }
    let out_path = dir.join(format!("{id}.yaml"));
    if out_path.exists() && !overwrite {
        return CuiResult::err(format!("{} already exists (pass --overwrite to replace)", out_path.display()));
    }
    let yaml = scaffold_ui_blueprint_yaml(id, &name, &screen, kind, glyph);
    if let Err(e) = fs::write(&out_path, &yaml) {
        return CuiResult::err(format!("write {}: {e}", out_path.display()));
    }
    let mut data = Value::empty_map();
    data.insert("id", Value::Str(id.clone()));
    data.insert("path", Value::Str(out_path.to_string_lossy().into_owned()));
    let mut res = CuiResult::ok(
        format!("✓ Created declarative UI blueprint '{id}' ({}) -> {}", kind.as_str(), out_path.display()),
        data,
    );
    res.mutated_yaml = Some(yaml);
    res
}

fn cmd_ui_render(ctx: &CuiContext, args: &[String]) -> CuiResult {
    let target = args.first().map(String::as_str).unwrap_or("all");
    let mut out_dir = ctx.dist_dir.join("ui_declarative");
    let mut i = 1usize;
    while i < args.len() {
        if args[i] == "--out" && i + 1 < args.len() {
            out_dir = PathBuf::from(&args[i + 1]);
            i += 2;
        } else {
            i += 1;
        }
    }
    if let Err(e) = fs::create_dir_all(&out_dir) {
        return CuiResult::err(format!("mkdir {}: {e}", out_dir.display()));
    }
    let items = match load_all_ui_blueprints(&ctx.assets_dir) {
        Ok(v) => v,
        Err(e) => return CuiResult::err(e),
    };
    let mut rendered_files = Vec::new();
    for (_path, _bytes, bp) in &items {
        if target != "all" && bp.id != target {
            continue;
        }
        let rendered = render_ui_blueprint(bp);
        let png_path = out_dir.join(format!("{}.png", bp.id));
        if let Err(e) = rendered.image.save_png(&png_path) {
            return CuiResult::err(format!("save {}: {e}", png_path.display()));
        }
        rendered_files.push(format!("{}.png", bp.id));
    }
    if rendered_files.is_empty() {
        return CuiResult::err(format!("No declarative UI blueprint matched '{target}'"));
    }
    let mut data = Value::empty_map();
    data.insert("out_dir", Value::Str(out_dir.to_string_lossy().into_owned()));
    data.insert("count", Value::Int(rendered_files.len() as i64));
    CuiResult::ok(
        format!("✓ Rendered {} declarative UI asset(s) via xianforge-core -> {}", rendered_files.len(), out_dir.display()),
        data,
    )
}
