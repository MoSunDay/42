//! Unified Pure Rust CUI Command Processor (drives CLI, Interactive REPL, .cui scripts, and Web Terminal).

mod batch;
mod cmd_assets;
mod cmd_audio;
mod cmd_build;
mod cmd_edit;
mod cmd_items;
mod cmd_map;
mod cmd_ui;
mod cmd_vfx;

use std::fs;
use std::path::{Path, PathBuf};

use crate::builders::compile_blueprint;
use crate::core::blueprint::{resolve_blueprint_path, resolve_inline_blueprint};
use crate::core::data::{parse_yaml, Value};

#[allow(unused_imports)]
pub use batch::{run_batch_manifest, BatchSummary};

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
            "list" | "ls" => cmd_assets::cmd_list(self, args),
            "presets" => cmd_assets::cmd_presets(),
            "use" | "open" | "select" => cmd_assets::cmd_use(self, args),
            "validate" => cmd_assets::cmd_validate(self, args),
            "inspect" | "info" => cmd_assets::cmd_inspect(self, args),
            "new" | "create" => cmd_assets::cmd_new(self, args),
            "clone" | "fork" => cmd_assets::cmd_clone(self, args),
            "set" => cmd_edit::cmd_set(self, args),
            "dye" => cmd_edit::cmd_dye(self, args),
            "tier" => cmd_edit::cmd_tier(self, args),
            "add-part" | "add_part" => cmd_edit::cmd_add_part(self, args),
            "scale-part" | "scale_part" => cmd_edit::cmd_scale_part(self, args),
            "move-part" | "move_part" => cmd_edit::cmd_move_part(self, args),
            "rot-part" | "rot_part" => cmd_edit::cmd_rot_part(self, args),
            "hide-part" | "hide_part" | "show-part" | "show_part" => {
                cmd_edit::cmd_toggle_part_visibility(self, args, cmd.starts_with("hide"))
            }
            "scale-bone" | "scale_bone" => cmd_edit::cmd_scale_bone(self, args),
            "reset-edits" | "reset_edits" => cmd_edit::cmd_reset_edits(self),
            "undo" => cmd_edit::cmd_undo(self),
            "redo" => cmd_edit::cmd_redo(self),
            "save" => cmd_assets::cmd_save(self),
            "delete" | "rm" => cmd_assets::cmd_delete(self, args),
            "build" => cmd_build::cmd_build(self, args),
            "batch" => cmd_build::cmd_batch(self, args),
            "export-3d" | "export-glb" => cmd_build::cmd_export_3d(self, args),
            "preview" => cmd_build::cmd_preview(self, args),
            "report" => cmd_build::cmd_report(self),
            "manifest" => cmd_build::cmd_manifest(self),
            "export-pack" | "export_pack" => cmd_build::cmd_export_pack(self, args),
            "audio" => cmd_audio::execute_audio_command(self, args),
            "item" | "items" => cmd_items::execute_item_command(self, args),
            "map" => cmd_map::execute_map_command(self, args),
            "vfx" => cmd_vfx::execute_vfx_command(self, args),
            "ui" => cmd_ui::execute_ui_command(self, args),
            "audit" => cmd_build::cmd_audit(self),
            "import-mesh" | "import_mesh" => cmd_edit::cmd_import_mesh(self, args),
            "stats" => cmd_assets::cmd_stats(self),
            _ => CuiResult::err(format!("Unknown CUI command '{cmd}'. Type 'help' to list commands.")),
        }
    }

    pub(super) fn compile_active_result(&self, msg: String) -> CuiResult {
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
        "  tier [id] <C|B|A|S> [ignited|off]      Switch weapon C/B/A/S 3D visual tier & Lv7+ potential flame aura",
        "  add-part <name> <prim> [bone] [color]  Append procedural 3D primitive to active model",
        "  undo / redo / save                     Session history & save YAML to disk",
        "  delete <id>                            Delete blueprint & exported dist folder",
        "  build [id] [--size N] [--dirs 1|4|8]   Render 2.5D Sprite Sheets, GIFs, Portraits & GLB",
        "  batch [manifest.yaml]                  Parallel batch-build starter pack + showcase + report",
        "  export-3d [id]                         Export binary glTF 2.0 (.glb) & Wavefront (.obj)",
        "  export-pack [--target game-client]     Export runtime pack + assets_manifest.json + SHA256SUMS",
        "  import-mesh <file.obj|.glb> <id> [name] Import external 3D mesh into Guofeng Cel-Shader pipeline",
        "  audio list|instruments|new|validate|build|batch  Declarative pure-Rust Guofeng BGM & SFX engine",
        "  item check|scaffold|list|sync          Item Asset Workshop (ItemCatalog <-> assets/items/*.yaml sync)",
        "  map list|new|validate|build|batch      2.5D tile map & walkable/blocked collision grid builder",
        "  vfx list-skills|preview|tune|export-icons  Skill VFX Workbench (34 VFX tuning + 52 icon PNG export)",
        "  ui list|check|inspect|new|render|kit   Declarative pure-text UI assets (assets/ui/*.yaml) + 9-Slice renderer",
        "  audit                                  Run automated Visual + Audio dual-modal quality gate -> audit_report.json",
        "  preview [id] [--yaw DEG]               ANSI true-color terminal preview",
        "  report / stats                         Regenerate HTML report or display project stats",
    ]
    .join("\n")
}
