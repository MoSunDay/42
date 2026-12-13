//! CUI `vfx` subcommand group (skill VFX catalog, ANSI preview, live parameter tuning, icon export).

use crate::builders::compile_blueprint;
use crate::core::blueprint::load_blueprint;
use crate::core::data::{parse_cli_value, Value};
use crate::render::rasterizer::{
    compute_camera_framing, render_ansi_preview, render_model_frame, RenderOptions,
};
use crate::render::vfx_studio::{
    export_all_skill_and_status_icons, list_skill_vfx_catalog, lookup_vfx_meta, tune_vfx_blueprint,
};

use super::{CuiContext, CuiResult};

pub(super) fn execute_vfx_command(ctx: &mut CuiContext, args: &[String]) -> CuiResult {
    let sub = args.first().map(|s| s.to_lowercase()).unwrap_or_else(|| "list-skills".into());
    let rest = if args.len() > 1 { &args[1..] } else { &[] };

    match sub.as_str() {
        "list-skills" | "list" | "ls" => {
            let data = list_skill_vfx_catalog(&ctx.assets_dir, &ctx.dist_dir);
            let mut lines = vec![format!(
                "XianForge Skill VFX Workbench ({} VFX blueprints, {} procedural icons):",
                data.get_i64("count", 0),
                data.get_i64("icon_count", 52)
            )];
            if let Some(Value::Seq(items)) = data.get("skills") {
                for it in items {
                    let mark = if it.get_bool("built", false) { "✓" } else { "·" };
                    lines.push(format!(
                        "  [{mark}] {:<26} {:<6} {:<10} {}f  {} / {}  sfx={}",
                        it.get_str("id", ""),
                        it.get_str("school_cn", ""),
                        it.get_str("skill_name", ""),
                        it.get_i64("frames", 18),
                        it.get_str("primary_color", ""),
                        it.get_str("secondary_color", ""),
                        it.get_str("sfx_id", ""),
                    ));
                }
            }
            CuiResult::ok(lines.join("\n"), data)
        }

        "preview" => {
            let Some(target) = rest.first() else {
                return CuiResult::err("Usage: vfx preview <vfx_or_skill_id> [--frame N]");
            };
            let vfx_id = lookup_vfx_meta(target).map(|m| m.vfx_id).unwrap_or(target.as_str());
            let mut frame_idx = 4usize;
            for i in 1..rest.len() {
                if rest[i] == "--frame" {
                    if let Some(n) = rest.get(i + 1).and_then(|s| s.parse::<usize>().ok()) {
                        frame_idx = n;
                    }
                }
            }
            let (bp, _) = match load_blueprint(vfx_id, &ctx.assets_dir) {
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
                Some("play"),
                frame_idx,
                framing,
                RenderOptions {
                    width: 128,
                    height: 128,
                    yaw_deg: 0.0,
                    pitch_deg: 24.0,
                    ssaa: 1,
                    outline_px: 0.0,
                    shadow: false,
                    bloom: true,
                },
            );
            let ansi = render_ansi_preview(&img, 44);
            let summary = format!(
                "VFX Preview '{}' (frame {}, {} tris, {} verts):\n{ansi}",
                vfx_id,
                frame_idx,
                model.triangle_count(),
                model.vertex_count()
            );
            CuiResult::ok(summary, model.to_ir_value())
        }

        "tune" => {
            if rest.len() < 3 {
                return CuiResult::err(
                    "Usage: vfx tune <vfx_or_skill_id> <primary_color|secondary_color|accent_color|frames|duration|scale|glow_intensity|particle_density|shake_amp> <value> [--save]",
                );
            }
            let target = &rest[0];
            let key = &rest[1];
            let val_str = &rest[2];
            let save_yaml = rest.iter().any(|a| a == "--save");
            let mut updates = Value::empty_map();
            updates.insert(key.as_str(), parse_cli_value(val_str));
            match tune_vfx_blueprint(&ctx.assets_dir, target, &updates, save_yaml) {
                Ok(res) => CuiResult::ok(
                    format!(
                        "Tuned '{}' ({}={}) -> {} tris (saved={})",
                        res.get_str("id", target),
                        key,
                        val_str,
                        res.get_i64("triangles", 0),
                        save_yaml
                    ),
                    res,
                ),
                Err(e) => CuiResult::err(e),
            }
        }

        "export-icons" => match export_all_skill_and_status_icons(&ctx.dist_dir) {
            Ok(res) => CuiResult::ok(
                format!(
                    "Exported {} procedural Guofeng icons ({} skills/passives + {} statuses + contact sheet) -> {}",
                    res.get_i64("total_icons", 52),
                    res.get_i64("skill_icons", 30),
                    res.get_i64("status_icons", 22),
                    res.get_str("out_dir", "dist/skill_icons")
                ),
                res,
            ),
            Err(e) => CuiResult::err(e),
        },

        _ => CuiResult::err(format!(
            "Unknown vfx subcommand '{sub}'. Use: vfx list-skills|preview|tune|export-icons"
        )),
    }
}
