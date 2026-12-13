//! REST API handlers for live asset compilation, structured AST mutation, dyeing, and mesh import.

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use crate::builders::compile_blueprint;
use xianforge_core::core::anim_events::{anim_events_to_value, parse_anim_events};
use crate::core::blueprint::{
    resolve_blueprint_path, resolve_inline_blueprint, save_blueprint, validate_blueprint,
};
use crate::core::data::{parse_json, parse_yaml, Value};
use crate::core::palette::dye_presets;
use crate::render::exporter::{build_asset_pack, refresh_showcase_from_dist, BuildConfig};
use crate::render::manifest::generate_assets_manifest;

use super::http::{decode_base64, json_err, json_ok, HttpRequest};
use super::ConsoleState;

pub(super) fn api_compile_inline(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = match parse_json(&body_str) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("Invalid JSON body: {e}")),
    };
    let yaml_text = payload.get_str("yaml", "");
    let raw = match parse_yaml(&yaml_text) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("YAML parse error: {e}")),
    };
    let assets_dir = state.lock().unwrap().assets_dir.clone();
    let resolved = match resolve_inline_blueprint(&raw, &assets_dir) {
        Ok(v) => v,
        Err(e) => return json_err(400, e),
    };
    let errs = validate_blueprint(&resolved);
    if !errs.is_empty() {
        return json_err(400, errs.join("; "));
    }
    let model = match compile_blueprint(&resolved) {
        Ok(m) => m,
        Err(e) => return json_err(400, e),
    };
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("ir", model.to_ir_value());
    out.insert("stats", model.stats_value());
    out.insert("blueprint", resolved);
    json_ok(out)
}

/// Lossless structured model edit endpoint: applies part_edits / bone_edits / extra_parts mutations
/// directly inside Rust's YAML AST and returns the updated YAML + freshly compiled 3D IR in ~3ms!
pub(super) fn api_mutate_inline(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = match parse_json(&body_str) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("Invalid JSON body: {e}")),
    };
    let yaml_text = payload.get_str("yaml", "");
    let mut raw = match parse_yaml(&yaml_text) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("YAML parse error: {e}")),
    };
    let action = payload.get_str("action", "");

    match action.as_str() {
        "set_part_edit" => {
            let pname = payload.get_str("part", "");
            if pname.is_empty() {
                return json_err(400, "Missing 'part'");
            }
            let Some(edit_obj) = payload.get("edit").cloned() else {
                return json_err(400, "Missing 'edit'");
            };
            let _ = raw.set_path(&format!("part_edits.{pname}"), edit_obj.clone());
            // Optional symmetric mirror (e.g. pauldron_l <-> pauldron_r, eye_iris_l <-> eye_iris_r)
            if payload.get_bool("mirror", false) {
                if let Some(twin) = mirror_part_name(&pname) {
                    let _ = raw.set_path(&format!("part_edits.{twin}"), mirror_transform_edit(edit_obj));
                }
            }
        }
        "reset_part_edit" => {
            let pname = payload.get_str("part", "");
            if let Some(Value::Map(pe)) = raw.get_mut("part_edits") {
                pe.retain(|(k, _)| k != &pname);
                if payload.get_bool("mirror", false) {
                    if let Some(twin) = mirror_part_name(&pname) {
                        pe.retain(|(k, _)| k != &twin);
                    }
                }
            }
            if raw.get("part_edits").and_then(|v| v.as_map()).map(|m| m.is_empty()).unwrap_or(false) {
                raw.remove("part_edits");
            }
        }
        "set_bone_edit" => {
            let bname = payload.get_str("bone", "");
            if bname.is_empty() {
                return json_err(400, "Missing 'bone'");
            }
            let Some(edit_obj) = payload.get("edit").cloned() else {
                return json_err(400, "Missing 'edit'");
            };
            let _ = raw.set_path(&format!("bone_edits.{bname}"), edit_obj.clone());
            if payload.get_bool("mirror", false) {
                if let Some(twin) = mirror_part_name(&bname) {
                    let _ = raw.set_path(&format!("bone_edits.{twin}"), mirror_transform_edit(edit_obj));
                }
            }
        }
        "reset_bone_edit" => {
            let bname = payload.get_str("bone", "");
            if let Some(Value::Map(be)) = raw.get_mut("bone_edits") {
                be.retain(|(k, _)| k != &bname);
            }
            if raw.get("bone_edits").and_then(|v| v.as_map()).map(|m| m.is_empty()).unwrap_or(false) {
                raw.remove("bone_edits");
            }
        }
        "add_extra_part" => {
            let Some(part_spec) = payload.get("spec").cloned() else {
                return json_err(400, "Missing 'spec'");
            };
            if let Some(Value::Seq(list)) = raw.get_mut("extra_parts") {
                list.push(part_spec);
            } else {
                raw.insert("extra_parts", Value::Seq(vec![part_spec]));
            }
        }
        "remove_extra_part" => {
            let pname = payload.get_str("name", "");
            if let Some(Value::Seq(list)) = raw.get_mut("extra_parts") {
                list.retain(|v| v.get_str("name", "") != pname);
            }
            if raw.get("extra_parts").and_then(|v| v.as_seq()).map(|s| s.is_empty()).unwrap_or(false) {
                raw.remove("extra_parts");
            }
        }
        "reset_all_edits" => {
            raw.remove("part_edits");
            raw.remove("bone_edits");
        }
        "set_fields" => {
            if let Some(fields) = payload.get("fields").and_then(|v| v.as_map()) {
                for (k, v) in fields {
                    let _ = raw.set_path(k, v.clone());
                }
            }
        }
        "set_anim_events" => {
            let clip = payload.get_str("clip", "");
            if clip.is_empty() {
                return json_err(400, "Missing 'clip'");
            }
            let Some(events_val) = payload.get("events") else {
                return json_err(400, "Missing 'events'");
            };
            let parsed = match parse_anim_events(events_val) {
                Ok(ev) => ev,
                Err(e) => return json_err(400, format!("Invalid anim events: {e}")),
            };
            let _ = raw.set_path(&format!("anim_overrides.{clip}.events"), anim_events_to_value(&parsed));
        }
        "set_anim_keyframe" => {
            let clip = payload.get_str("clip", "");
            let bname = payload.get_str("bone", "");
            let frame = payload.get_i64("frame", -1);
            if clip.is_empty() || bname.is_empty() || frame < 0 {
                return json_err(400, "Missing 'clip', 'bone', or valid 'frame'");
            }
            let Some(edit_obj) = payload.get("edit").cloned() else {
                return json_err(400, "Missing 'edit'");
            };
            let _ = raw.set_path(&format!("anim_overrides.{clip}.keyframes.{frame}.{bname}"), edit_obj.clone());
            if payload.get_bool("mirror", false) {
                if let Some(twin) = mirror_part_name(&bname) {
                    let _ = raw.set_path(
                        &format!("anim_overrides.{clip}.keyframes.{frame}.{twin}"),
                        mirror_transform_edit(edit_obj),
                    );
                }
            }
        }
        "reset_anim_overrides" => {
            let clip = payload.get_str("clip", "");
            if clip.is_empty() {
                raw.remove("anim_overrides");
            } else if let Some(Value::Map(ov)) = raw.get_mut("anim_overrides") {
                ov.retain(|(k, _)| k != &clip);
                if ov.is_empty() {
                    raw.remove("anim_overrides");
                }
            }
        }
        _ => return json_err(400, format!("Unsupported mutate action '{action}'")),
    }

    let assets_dir = state.lock().unwrap().assets_dir.clone();
    let resolved = match resolve_inline_blueprint(&raw, &assets_dir) {
        Ok(v) => v,
        Err(e) => return json_err(400, e),
    };
    let model = match compile_blueprint(&resolved) {
        Ok(m) => m,
        Err(e) => return json_err(400, e),
    };

    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("yaml", Value::Str(raw.to_yaml()));
    out.insert("blueprint", resolved);
    out.insert("ir", model.to_ir_value());
    out.insert("stats", model.stats_value());
    json_ok(out)
}

fn mirror_transform_edit(mut m_edit: Value) -> Value {
    if let Some(Value::Seq(pos)) = m_edit.get_mut("pos") {
        if let Some(x) = pos.first().and_then(|v| v.as_f64()) {
            pos[0] = Value::Float(-x);
        }
    }
    if let Some(Value::Seq(rot)) = m_edit.get_mut("rot") {
        if rot.len() >= 3 {
            if let Some(ry) = rot[1].as_f64() {
                rot[1] = Value::Float(-ry);
            }
            if let Some(rz) = rot[2].as_f64() {
                rot[2] = Value::Float(-rz);
            }
        }
    }
    m_edit
}

fn mirror_part_name(name: &str) -> Option<String> {
    if let Some(base) = name.strip_suffix("_l") {
        return Some(format!("{base}_r"));
    }
    if let Some(base) = name.strip_suffix("_r") {
        return Some(format!("{base}_l"));
    }
    if name.contains("_l_") {
        return Some(name.replacen("_l_", "_r_", 1));
    }
    if name.contains("_r_") {
        return Some(name.replacen("_r_", "_l_", 1));
    }
    if let Some(base) = name.strip_suffix("_fl") {
        return Some(format!("{base}_fr"));
    }
    if let Some(base) = name.strip_suffix("_fr") {
        return Some(format!("{base}_fl"));
    }
    if let Some(base) = name.strip_suffix("_bl") {
        return Some(format!("{base}_br"));
    }
    if let Some(base) = name.strip_suffix("_br") {
        return Some(format!("{base}_bl"));
    }
    None
}

pub(super) fn api_dye_asset(id: &str, req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = parse_json(&body_str).unwrap_or_else(|_| Value::empty_map());
    let preset = payload.get_str("preset", "qingyun").to_lowercase();
    let save_flag = payload.get_bool("save", false);
    if !dye_presets().contains_key(&preset) {
        return json_err(400, format!("Unknown dye preset '{preset}'"));
    }
    let assets_dir = state.lock().unwrap().assets_dir.clone();
    let path = match resolve_blueprint_path(id, &assets_dir) {
        Ok(p) => p,
        Err(e) => return json_err(404, e),
    };
    let raw_txt = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => return json_err(500, e.to_string()),
    };
    let mut raw = match parse_yaml(&raw_txt) {
        Ok(v) => v,
        Err(e) => return json_err(400, e),
    };
    raw.insert("dye_preset", Value::Str(preset.clone()));
    if let Some(Value::Map(pal)) = raw.get_mut("palette") {
        pal.retain(|(k, _)| !matches!(k.as_str(), "primary" | "secondary" | "accent" | "ribbon" | "boots" | "weapon_glow"));
    }
    if save_flag {
        let _ = save_blueprint(&raw, &path);
    }
    let resolved = match resolve_inline_blueprint(&raw, &assets_dir) {
        Ok(v) => v,
        Err(e) => return json_err(400, e),
    };
    let model = match compile_blueprint(&resolved) {
        Ok(m) => m,
        Err(e) => return json_err(400, e),
    };
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("preset", Value::Str(preset));
    out.insert("yaml", Value::Str(raw.to_yaml()));
    out.insert("ir", model.to_ir_value());
    json_ok(out)
}

pub(super) fn api_import_external_mesh(req: &HttpRequest, state: &Arc<Mutex<ConsoleState>>) -> (u16, &'static str, Vec<u8>) {
    let body_str = String::from_utf8_lossy(&req.body);
    let payload = match parse_json(&body_str) {
        Ok(v) => v,
        Err(e) => return json_err(400, format!("Invalid JSON: {e}")),
    };
    let id = payload.get_str("id", "");
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return json_err(400, "Invalid asset id");
    }
    let filename = payload.get_str("filename", "mesh.glb");
    let ext = Path::new(&filename)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("glb")
        .to_lowercase();
    if !matches!(ext.as_str(), "obj" | "glb") {
        return json_err(400, "Only .obj and .glb files are supported");
    }
    let b64 = payload.get_str("data_base64", "");
    let bytes = match decode_base64(b64.trim()) {
        Ok(b) if !b.is_empty() => b,
        Ok(_) => return json_err(400, "Empty mesh file payload"),
        Err(e) => return json_err(400, format!("Base64 decode error: {e}")),
    };
    let (assets_dir, dist_dir) = {
        let st = state.lock().unwrap();
        (st.assets_dir.clone(), st.dist_dir.clone())
    };
    let mesh_dir = assets_dir.join("meshes");
    let _ = fs::create_dir_all(&mesh_dir);
    let mesh_path = mesh_dir.join(format!("{id}.{ext}"));
    if let Err(e) = fs::write(&mesh_path, &bytes) {
        return json_err(500, format!("Write mesh: {e}"));
    }

    let name = payload.get_str("name", &id);
    let shader = payload.get_str("shader", "cloth");
    let color = payload.get_str("color", "#D8A954");
    let target_h = payload.get_f32("target_height", 1.25).clamp(0.2, 4.0) as f64;

    let mut bp = Value::empty_map();
    bp.insert("id", Value::Str(id.clone()));
    bp.insert("name", Value::Str(name));
    bp.insert("category", Value::Str("external".into()));
    bp.insert("description", Value::Str(format!("导入外部 .{ext} 模型国风化渲染资产")));
    bp.insert("dye_preset", Value::Str("qingyun".into()));
    let mut em = Value::empty_map();
    em.insert("path", Value::Str(format!("assets/meshes/{id}.{ext}")));
    em.insert("target_height", Value::Float(target_h));
    em.insert("shader", Value::Str(shader));
    em.insert("color", Value::Str(color));
    em.insert("outline", Value::Bool(true));
    bp.insert("external_mesh", em);

    let resolved = match resolve_inline_blueprint(&bp, &assets_dir) {
        Ok(v) => v,
        Err(e) => return json_err(400, e),
    };
    let model = match compile_blueprint(&resolved) {
        Ok(m) => m,
        Err(e) => {
            let _ = fs::remove_file(&mesh_path);
            return json_err(400, format!("Mesh parse/compile failed: {e}"));
        }
    };
    let bp_path = assets_dir.join("custom").join(format!("{id}.yaml"));
    if let Err(e) = save_blueprint(&bp, &bp_path) {
        return json_err(500, e);
    }
    let build_now = payload.get_bool("build_now", true);
    let mut rep_val = Value::Null;
    if build_now {
        let cfg = BuildConfig { ssaa: Some(2), ..BuildConfig::default() };
        if let Ok(rep) = build_asset_pack(&model, &dist_dir, &cfg) {
            let _ = refresh_showcase_from_dist(&dist_dir);
            let _ = generate_assets_manifest(&dist_dir);
            rep_val = rep.to_value();
        }
    }
    state.lock().unwrap().log("INFO", "import", format!("Imported external .{ext} -> '{id}' ({} tris)", model.triangle_count()));
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("id", Value::Str(id));
    out.insert("yaml", Value::Str(bp.to_yaml()));
    out.insert("ir", model.to_ir_value());
    out.insert("report", rep_val);
    json_ok(out)
}
