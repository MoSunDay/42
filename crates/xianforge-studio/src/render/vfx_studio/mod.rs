//! XianForge Studio 「⚡ 技能特效工坊」 Backend Engine:
//! - Full 34-VFX Skill/Passive/Status Catalog with 4-stage choreography metadata
//! - Real-time parameter tuning & YAML write-back (palette / frames / glow / scale / particle / shake)
//! - On-demand in-memory PNG encoding for all 30 skill/passive icons + 22 status micro-icons
//! - One-click batch export of all 52 procedural icons + contact sheet PNG to `dist/skill_icons/`

mod catalog;
pub mod pet_icons_export;
#[cfg(test)]
mod tests;

pub use catalog::{lookup_vfx_meta, SkillVfxMeta, SKILL_VFX_TABLE};
pub use pet_icons_export::export_all_pet_skill_icons;

use std::fs;
use std::path::Path;

use xianforge_core::audio::resolve_three_beat_audio;
use xianforge_core::core::motion_spec::{default_motion_spec_for_vfx, parse_combat_motion_spec};
use xianforge_core::skill_icons::{
    render_skill_icon_rgba, render_status_icon_rgba, ALL_SKILL_AND_PASSIVE_ICON_IDS,
    ALL_STATUS_ICON_IDS,
};

use crate::builders::compile_blueprint;
use crate::core::blueprint::{discover_blueprints, load_blueprint, resolve_blueprint_path, save_blueprint};
use crate::core::data::{parse_yaml, Value};
use crate::render::RgbaImage;

/// Encode any in-memory `RgbaImage` directly to PNG bytes (zero temp files!).
pub fn encode_png_rgba(img: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut buf = Vec::with_capacity((img.width * img.height) as usize);
    {
        let mut encoder = png::Encoder::new(&mut buf, img.width, img.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("PNG header encode error: {e}"))?;
        writer
            .write_image_data(&img.data)
            .map_err(|e| format!("PNG data encode error: {e}"))?;
    }
    Ok(buf)
}

/// Render any skill/passive/status/vfx icon directly to PNG bytes in memory.
pub fn render_icon_png_by_id(raw_id: &str, size: u32) -> Result<Vec<u8>, String> {
    let clean = raw_id.trim_end_matches(".png");
    let mapped = lookup_vfx_meta(clean).map(|m| m.skill_id).unwrap_or(clean);
    let img = if ALL_STATUS_ICON_IDS.contains(&mapped)
        && !ALL_SKILL_AND_PASSIVE_ICON_IDS.contains(&mapped)
    {
        render_status_icon_rgba(mapped, size.clamp(16, 128))
    } else {
        render_skill_icon_rgba(mapped, size.clamp(24, 256))
    };
    encode_png_rgba(&img)
}

/// List all 34 skill/passive/status VFX blueprints enriched with school, palette, timing & icon metadata.
pub fn list_skill_vfx_catalog(assets_dir: &Path, dist_dir: &Path) -> Value {
    let discovered = discover_blueprints(assets_dir);
    let mut items = Vec::new();

    for meta in SKILL_VFX_TABLE {
        if let Ok((bp, path)) = load_blueprint(meta.vfx_id, assets_dir) {
            items.push(build_vfx_entry_value(meta, &bp, &path, dist_dir));
        }
    }
    // Include any additional user-created `vfx_*` blueprints not in the static table
    for (id, path) in &discovered {
        if SKILL_VFX_TABLE.iter().any(|m| m.vfx_id == id.as_str()) {
            continue;
        }
        if let Ok((bp, _)) = load_blueprint(id, assets_dir) {
            if bp.get_str("category", "") == "vfx" {
                let fallback = SkillVfxMeta {
                    vfx_id: "",
                    school: "custom",
                    school_cn: "自定义特效",
                    skill_id: "",
                    skill_name: "",
                    sfx_id: "sfx_buff_shield",
                    stages: ["蓄势", "弹道", "爆发", "余韵"],
                };
                let mut v = build_vfx_entry_value(&fallback, &bp, path, dist_dir);
                v.insert("id", Value::Str(id.clone()));
                v.insert("skill_id", Value::Str(id.clone()));
                v.insert("skill_name", Value::Str(bp.get_str("name", id)));
                items.push(v);
            }
        }
    }

    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("count", Value::Int(items.len() as i64));
    out.insert("skills", Value::Seq(items));
    out.insert("icon_count", Value::Int((ALL_SKILL_AND_PASSIVE_ICON_IDS.len() + ALL_STATUS_ICON_IDS.len()) as i64));
    out
}

fn build_vfx_entry_value(meta: &SkillVfxMeta, bp: &Value, path: &Path, dist_dir: &Path) -> Value {
    let id = if meta.vfx_id.is_empty() {
        bp.get_str("id", "vfx_custom")
    } else {
        meta.vfx_id.to_string()
    };
    let pal = bp.get("palette");
    let primary = pal.and_then(|p| p.get("primary")).and_then(|v| v.as_str()).unwrap_or("#f5c964");
    let secondary = pal.and_then(|p| p.get("secondary")).and_then(|v| v.as_str()).unwrap_or("#60a5fa");
    let accent = pal.and_then(|p| p.get("accent")).and_then(|v| v.as_str()).unwrap_or("#fff8e1");
    let vfx_obj = bp.get("vfx");
    let frames = vfx_obj
        .and_then(|v| v.get("frames"))
        .and_then(|v| v.as_i64())
        .or_else(|| bp.get("animations").and_then(|a| a.get("play")).and_then(|p| p.get("frames")).and_then(|v| v.as_i64()))
        .unwrap_or(18);
    let duration = vfx_obj.and_then(|v| v.get("duration")).and_then(|v| v.as_f64()).unwrap_or(0.68);
    let scale = vfx_obj.and_then(|v| v.get("scale")).and_then(|v| v.as_f64()).unwrap_or(1.0);
    let glow_intensity = vfx_obj.and_then(|v| v.get("glow_intensity")).and_then(|v| v.as_f64()).unwrap_or(1.25);
    let particle_density = vfx_obj.and_then(|v| v.get("particle_density")).and_then(|v| v.as_f64()).unwrap_or(1.0);
    let shake_amp = vfx_obj.and_then(|v| v.get("shake_amp")).and_then(|v| v.as_f64()).unwrap_or(0.08);
    let built = dist_dir.join(&id).join("atlas.json").is_file();
    let vfx_type = vfx_obj.and_then(|v| v.get("type")).and_then(|v| v.as_str()).unwrap_or("generic");
    let def_ms = default_motion_spec_for_vfx(&id, vfx_type);
    let ms = parse_combat_motion_spec(bp).unwrap_or_else(|_| def_ms.clone());
    let plan = resolve_three_beat_audio(&id, None, false, None, false);
    let canonical_sfx = if meta.vfx_id.is_empty() { plan.impact_sfx } else { meta.canonical_sfx_id() };
    let windup_sfx = ms.audio.windup_sfx.as_deref().unwrap_or(plan.windup_sfx);
    let impact_sfx = ms.audio.impact_sfx.as_deref().unwrap_or(canonical_sfx);
    let tail_sfx = ms.audio.tail_sfx.as_deref().or(plan.tail_sfx).unwrap_or("");
    let hit_frame_offset = bp
        .get_path("motion.hit_frame_offset_sec")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);

    let mut m = Value::empty_map();
    m.insert("id", Value::Str(id.clone()));
    m.insert("name", Value::Str(bp.get_str("name", &id)));
    m.insert("school", Value::Str(meta.school.to_string()));
    m.insert("school_cn", Value::Str(meta.school_cn.to_string()));
    m.insert("skill_id", Value::Str(meta.skill_id.to_string()));
    m.insert("skill_name", Value::Str(meta.skill_name.to_string()));
    m.insert("sfx_id", Value::Str(impact_sfx.to_string()));
    m.insert("windup_sfx", Value::Str(windup_sfx.to_string()));
    m.insert("impact_sfx", Value::Str(impact_sfx.to_string()));
    m.insert("tail_sfx", Value::Str(tail_sfx.to_string()));
    m.insert("icon_url", Value::Str(format!("/api/vfx/icon/{}.png", if meta.skill_id.is_empty() { id.as_str() } else { meta.skill_id })));
    m.insert("primary_color", Value::Str(primary.to_string()));
    m.insert("secondary_color", Value::Str(secondary.to_string()));
    m.insert("accent_color", Value::Str(accent.to_string()));
    m.insert("frames", Value::Int(frames));
    m.insert("duration", Value::Float(duration));
    m.insert("scale", Value::Float(scale));
    m.insert("glow_intensity", Value::Float(glow_intensity));
    m.insert("particle_density", Value::Float(particle_density));
    m.insert("shake_amp", Value::Float(shake_amp));
    m.insert("hitstop_ms", Value::Int(ms.feel.hitstop_ms as i64));
    m.insert("hit_frame_offset_sec", Value::Float(hit_frame_offset));
    m.insert("anticipation_sec", Value::Float(ms.anticipation.duration_sec.max(def_ms.anticipation.duration_sec * 0.25) as f64));
    m.insert("travel_sec", Value::Float(ms.travel.duration_sec as f64));
    m.insert("impact_sec", Value::Float(ms.impact.duration_sec as f64));
    m.insert("afterglow_sec", Value::Float(ms.afterglow.duration_sec as f64));
    m.insert("zoom_punch_pct", Value::Float(ms.feel.zoom_punch_pct as f64));
    m.insert("camera_roll_deg", Value::Float(ms.feel.camera_roll_deg as f64));
    m.insert("reaction_tier", Value::Str(ms.feel.reaction_tier.as_str().to_string()));
    m.insert("built", Value::Bool(built));
    m.insert("path", Value::Str(path.to_string_lossy().into_owned()));
    m.insert(
        "stages",
        Value::Seq(meta.stages.iter().map(|s| Value::Str((*s).to_string())).collect()),
    );
    m
}

/// List selectable casters & targets (heroes, bosses, pets/creatures) for the Dual-Actor Dojo stage.
pub fn list_dojo_actors(assets_dir: &Path) -> Value {
    let discovered = discover_blueprints(assets_dir);
    let mut actors = Vec::new();
    for id in discovered.keys() {
        if let Ok((bp, _)) = load_blueprint(id, assets_dir) {
            let cat = bp.get_str("category", "");
            if matches!(cat.as_str(), "character" | "creature" | "pet" | "npc") {
                let mut row = Value::empty_map();
                row.insert("id", Value::Str(id.clone()));
                row.insert("name", Value::Str(bp.get_str("name", id)));
                row.insert("category", Value::Str(cat));
                actors.push(row);
            }
        }
    }
    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("count", Value::Int(actors.len() as i64));
    out.insert("actors", Value::Seq(actors));
    out
}

/// Live-tune VFX blueprint parameters (palette, frames, duration, scale, glow, particles, shake),
/// compile the updated 3D IR immediately, and optionally write back to `assets/vfx/<id>.yaml`.
pub fn tune_vfx_blueprint(
    assets_dir: &Path,
    vfx_or_skill_id: &str,
    updates: &Value,
    save_yaml: bool,
) -> Result<Value, String> {
    let target_id = lookup_vfx_meta(vfx_or_skill_id)
        .map(|m| m.vfx_id)
        .unwrap_or(vfx_or_skill_id);
    let path = resolve_blueprint_path(target_id, assets_dir)?;
    let raw_text = fs::read_to_string(&path).map_err(|e| format!("Read {}: {e}", path.display()))?;
    let mut bp = parse_yaml(&raw_text)?;

    let apply_color = |bp: &mut Value, field: &str, key: &str| -> Result<(), String> {
        if let Some(hex) = updates.get(key).and_then(|v| v.as_str()) {
            let trimmed = hex.trim();
            if trimmed.starts_with('#') && (trimmed.len() == 7 || trimmed.len() == 4) {
                bp.set_path(&format!("palette.{field}"), Value::Str(trimmed.to_string()))?;
            }
        }
        Ok(())
    };
    apply_color(&mut bp, "primary", "primary_color")?;
    apply_color(&mut bp, "secondary", "secondary_color")?;
    apply_color(&mut bp, "accent", "accent_color")?;

    if let Some(frames) = updates.get("frames").and_then(|v| v.as_i64()) {
        let clamped = frames.clamp(12, 32);
        bp.set_path("vfx.frames", Value::Int(clamped))?;
        bp.set_path("animations.play.frames", Value::Int(clamped))?;
    }
    if let Some(dur) = updates.get("duration").and_then(|v| v.as_f64()) {
        let clamped = (dur.clamp(0.25, 2.5) * 100.0).round() / 100.0;
        bp.set_path("vfx.duration", Value::Float(clamped))?;
        bp.set_path("motion.duration_sec", Value::Float(clamped))?;
    }
    if let Some(sc) = updates.get("scale").and_then(|v| v.as_f64()) {
        let clamped = (sc.clamp(0.5, 2.2) * 100.0).round() / 100.0;
        bp.set_path("vfx.scale", Value::Float(clamped))?;
        bp.set_path("motion.scale", Value::Float(clamped))?;
    }
    if let Some(glow) = updates.get("glow_intensity").and_then(|v| v.as_f64()) {
        let clamped = (glow.clamp(0.4, 2.5) * 100.0).round() / 100.0;
        bp.set_path("vfx.glow_intensity", Value::Float(clamped))?;
        bp.set_path("motion.glow_intensity", Value::Float(clamped))?;
    }
    if let Some(pd) = updates.get("particle_density").and_then(|v| v.as_f64()) {
        let clamped = (pd.clamp(0.4, 2.5) * 100.0).round() / 100.0;
        bp.set_path("vfx.particle_density", Value::Float(clamped))?;
        bp.set_path("motion.particle_density", Value::Float(clamped))?;
    }
    if let Some(sh) = updates.get("shake_amp").and_then(|v| v.as_f64()) {
        let clamped = (sh.clamp(0.0, 0.25) * 1000.0).round() / 1000.0;
        bp.set_path("vfx.shake_amp", Value::Float(clamped))?;
        bp.set_path("motion.feel.shake_amp", Value::Float(clamped))?;
    }
    if let Some(hs) = updates.get("hitstop_ms").and_then(|v| v.as_i64()) {
        bp.set_path("motion.feel.hitstop_ms", Value::Int(hs.clamp(0, 140)))?;
    }
    if let Some(off) = updates.get("hit_frame_offset_sec").and_then(|v| v.as_f64()) {
        let clamped = (off.clamp(-0.20, 0.25) * 1000.0).round() / 1000.0;
        bp.set_path("motion.hit_frame_offset_sec", Value::Float(clamped))?;
    }
    for (k, path_k) in [
        ("anticipation_sec", "motion.anticipation.duration_sec"),
        ("travel_sec", "motion.travel.duration_sec"),
        ("impact_sec", "motion.impact.duration_sec"),
        ("afterglow_sec", "motion.afterglow.duration_sec"),
    ] {
        if let Some(val) = updates.get(k).and_then(|v| v.as_f64()) {
            let clamped = (val.clamp(0.06, 1.50) * 100.0).round() / 100.0;
            bp.set_path(path_k, Value::Float(clamped))?;
        }
    }
    for (k, path_k) in [
        ("windup_sfx", "motion.audio.windup_sfx"),
        ("impact_sfx", "motion.audio.impact_sfx"),
        ("tail_sfx", "motion.audio.tail_sfx"),
    ] {
        if let Some(s) = updates.get(k).and_then(|v| v.as_str()) {
            let t = s.trim();
            if !t.is_empty() {
                bp.set_path(path_k, Value::Str(t.to_string()))?;
            }
        }
    }

    let model = compile_blueprint(&bp)?;
    if save_yaml {
        save_blueprint(&bp, &path)?;
    }

    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("id", Value::Str(target_id.to_string()));
    out.insert("saved", Value::Bool(save_yaml));
    out.insert("path", Value::Str(path.to_string_lossy().into_owned()));
    out.insert("triangles", Value::Int(model.triangle_count() as i64));
    out.insert("vertices", Value::Int(model.vertex_count() as i64));
    out.insert("yaml", Value::Str(bp.to_yaml()));
    out.insert("ir", model.to_ir_value());
    Ok(out)
}

/// Batch export all 30 procedural skill/passive icons (128x128) + 22 status micro-icons (48x48)
/// plus a combined Guofeng contact sheet PNG into `dist/skill_icons/`.
pub fn export_all_skill_and_status_icons(dist_dir: &Path) -> Result<Value, String> {
    let out_dir = dist_dir.join("skill_icons");
    fs::create_dir_all(&out_dir).map_err(|e| format!("mkdir {}: {e}", out_dir.display()))?;

    let mut files = Vec::new();
    let mut rendered_skills = Vec::with_capacity(ALL_SKILL_AND_PASSIVE_ICON_IDS.len());
    for &id in ALL_SKILL_AND_PASSIVE_ICON_IDS {
        let img = render_skill_icon_rgba(id, 128);
        let fname = format!("{id}.png");
        img.save_png(&out_dir.join(&fname))?;
        files.push(Value::Str(fname));
        rendered_skills.push(img);
    }

    let mut rendered_statuses = Vec::with_capacity(ALL_STATUS_ICON_IDS.len());
    for &st in ALL_STATUS_ICON_IDS {
        let img = render_status_icon_rgba(st, 48);
        let fname = format!("status_{st}.png");
        img.save_png(&out_dir.join(&fname))?;
        files.push(Value::Str(fname));
        rendered_statuses.push(img);
    }

    let cols = 7u32;
    let pad = 10u32;
    let cell = 128u32;
    let skill_rows = (rendered_skills.len() as u32).div_ceil(cols);
    let st_cols = 11u32;
    let st_cell = 48u32;
    let st_rows = (rendered_statuses.len() as u32).div_ceil(st_cols);
    let w = cols * (cell + pad) + pad;
    let h = skill_rows * (cell + pad) + pad * 2 + st_rows * (st_cell + pad) + pad;
    let mut sheet = RgbaImage::filled(w, h, [11, 16, 30, 255]);
    for (i, img) in rendered_skills.iter().enumerate() {
        let cx = (i as u32) % cols;
        let cy = (i as u32) / cols;
        sheet.blit(img, (pad + cx * (cell + pad)) as i32, (pad + cy * (cell + pad)) as i32);
    }
    let st_y0 = skill_rows * (cell + pad) + pad * 2;
    for (i, img) in rendered_statuses.iter().enumerate() {
        let cx = (i as u32) % st_cols;
        let cy = (i as u32) / st_cols;
        sheet.blit(
            img,
            (pad + cx * (st_cell + pad)) as i32,
            (st_y0 + cy * (st_cell + pad)) as i32,
        );
    }
    let sheet_path = out_dir.join("skill_icons_contact_sheet.png");
    sheet.save_png(&sheet_path)?;

    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("skill_icons", Value::Int(rendered_skills.len() as i64));
    out.insert("status_icons", Value::Int(rendered_statuses.len() as i64));
    out.insert("total_icons", Value::Int((rendered_skills.len() + rendered_statuses.len()) as i64));
    out.insert("out_dir", Value::Str(out_dir.to_string_lossy().into_owned()));
    let pet_res = export_all_pet_skill_icons(dist_dir)?;
    out.insert("pet_skill_icons", Value::Int(pet_res.get_i64("pet_skill_icons", 86)));
    out.insert("pet_sheet_url", Value::Str("/dist/skill_icons/pet_skill_icons_contact_sheet.png".into()));
    out.insert("sheet_url", Value::Str("/dist/skill_icons/skill_icons_contact_sheet.png".into()));
    out.insert("files", Value::Seq(files));
    Ok(out)
}
