//! Multi-Format Game Asset Pack Exporter (Sprite Sheets, GIFs, HUD Portraits, Luxury Rarity Icons,
//! Turnarounds, Contact Sheets, Atlas JSON, GLB/OBJ, 30-in-1 Showcase, and HTML Acceptance Report).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use rayon::prelude::*;

use crate::core::data::Value;
use crate::core::ir::AssetModel;
use crate::core::palette::{hex_to_rgb, rarity_palette};

use super::glb::{export_glb, export_obj};
use super::rasterizer::{
    compute_camera_framing, compute_portrait_framing, render_model_frame, RenderOptions,
};
use super::{save_animated_gif_with_hold, RgbaImage};

pub const DIRS_8: &[(&str, f32)] = &[
    ("S", 0.0),
    ("SW", -45.0),
    ("W", -90.0),
    ("NW", -135.0),
    ("N", 180.0),
    ("NE", 135.0),
    ("E", 90.0),
    ("SE", 45.0),
];

pub const DIRS_4: &[(&str, f32)] = &[("S", 0.0), ("W", -90.0), ("N", 180.0), ("E", 90.0)];

#[derive(Debug, Clone)]
pub struct BuildConfig {
    pub frame_size: Option<u32>,
    pub directions: Option<usize>,
    pub animations: Option<Vec<String>>,
    pub ssaa: Option<u32>,
    pub export_3d: bool,
}

impl Default for BuildConfig {
    fn default() -> Self {
        Self {
            frame_size: None,
            directions: None,
            animations: None,
            ssaa: None,
            export_3d: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BuildReport {
    pub asset_id: String,
    pub name: String,
    pub category: String,
    pub out_dir: PathBuf,
    pub duration_ms: u64,
    pub total_frames: usize,
    pub triangles: usize,
    pub vertices: usize,
    pub files: Vec<String>,
}

impl BuildReport {
    pub fn to_value(&self) -> Value {
        let mut m = Value::empty_map();
        m.insert("asset_id", Value::Str(self.asset_id.clone()));
        m.insert("name", Value::Str(self.name.clone()));
        m.insert("category", Value::Str(self.category.clone()));
        m.insert("out_dir", Value::Str(self.out_dir.to_string_lossy().into_owned()));
        m.insert("duration_ms", Value::Int(self.duration_ms as i64));
        m.insert("total_frames", Value::Int(self.total_frames as i64));
        m.insert("triangles", Value::Int(self.triangles as i64));
        m.insert("vertices", Value::Int(self.vertices as i64));
        m.insert("files", Value::Seq(self.files.iter().map(|s| Value::Str(s.clone())).collect()));
        m
    }
}

fn directions_for(count: usize, category: &str) -> Vec<(&'static str, f32)> {
    match count {
        8 => DIRS_8.to_vec(),
        4 => DIRS_4.to_vec(),
        1 => {
            let yaw = match category {
                "item" => 18.0,
                "scene" => 26.0,
                _ => 0.0,
            };
            vec![("S", yaw)]
        }
        _ => DIRS_4.to_vec(),
    }
}

/// Build luxury metallic rarity-framed RPG icon (item) or close-up HUD portrait (character/npc/creature).
pub fn compose_framed_badge(fg: &RgbaImage, size: u32, rarity: &str, is_portrait: bool) -> RgbaImage {
    let rp = rarity_palette(rarity);
    let mut canvas = RgbaImage::new(size, size);
    canvas.fill_vertical_gradient(
        hex_to_rgb(rp.bg_top),
        hex_to_rgb(rp.bg_bot),
        Some(hex_to_rgb(rp.glow)),
    );

    // Subtle inner golden radial frame line
    let b_col = hex_to_rgb(rp.border);
    let b_hi = hex_to_rgb(rp.border_hi);
    let to_u8 = |c: crate::core::math3d::Vec3, a: u8| -> [u8; 4] {
        [(c.x * 255.0) as u8, (c.y * 255.0) as u8, (c.z * 255.0) as u8, a]
    };

    let pad = (size as f32 * if is_portrait { 0.04 } else { 0.10 }).round() as i32;
    let inner_sz = (size as i32 - pad * 2).max(16) as u32;
    let scaled = fg.resize_smooth(inner_sz, inner_sz);
    canvas.blit(&scaled, pad, pad);

    // Multi-layered metallic Guofeng border + corner filigree jewels
    let bw = (size / 36).max(2) as i32;
    canvas.stroke_rect(0, 0, size as i32, size as i32, bw, [16, 14, 22, 255]);
    canvas.stroke_rect(bw, bw, size as i32 - bw * 2, size as i32 - bw * 2, bw, to_u8(b_col, 255));
    canvas.stroke_rect(bw * 2, bw * 2, size as i32 - bw * 4, size as i32 - bw * 4, 1, to_u8(b_hi, 210));

    // Corner filigree accents
    let corner = (size / 9).max(6) as i32;
    let corners = [
        (bw, bw),
        (size as i32 - bw - corner, bw),
        (bw, size as i32 - bw - corner),
        (size as i32 - bw - corner, size as i32 - bw - corner),
    ];
    for (cx, cy) in corners {
        canvas.stroke_rect(cx, cy, corner, corner, 1, to_u8(b_hi, 235));
        canvas.fill_rect(cx + 2, cy + 2, (corner - 4).max(2), (corner - 4).max(2), to_u8(b_col, 190));
    }
    // Ignited Potential Golden-Crimson Flame Border Overlay for 《仙盟斩道》潜能引燃状态!
    let rl = rarity.to_lowercase();
    if rl.contains("ignited") || rl.contains("potential") {
        let s = size as i32;
        for step in (0..s).step_by(6) {
            let wave = (((step as f32 * 0.25).sin() * 0.5 + 0.5) * (size as f32 * 0.06)) as i32 + 2;
            canvas.fill_rect(step, bw, 4, wave, [255, 130, 38, 175]);
            canvas.fill_rect(step, s - bw - wave, 4, wave, [255, 95, 25, 190]);
            canvas.fill_rect(bw, step, wave, 4, [255, 165, 62, 165]);
            canvas.fill_rect(s - bw - wave, step, wave, 4, [255, 165, 62, 165]);
        }
        canvas.stroke_rect(bw, bw, s - bw * 2, s - bw * 2, 2, [255, 236, 150, 240]);
    }
    canvas
}

/// Build the full game-ready asset pack for one compiled `AssetModel`.
pub fn build_asset_pack(model: &AssetModel, dist_root: &Path, cfg: &BuildConfig) -> Result<BuildReport, String> {
    let t0 = Instant::now();
    let out_dir = dist_root.join(&model.asset_id);
    fs::create_dir_all(&out_dir).map_err(|e| format!("mkdir {}: {e}", out_dir.display()))?;

    let rm = &model.render_meta;
    let default_size = match model.category.as_str() {
        "item" => 128,
        "scene" => 192,
        _ => 160,
    };
    let frame_size = cfg.frame_size.unwrap_or_else(|| rm.get_i64("frame_size", default_size) as u32).clamp(32, 512);
    let default_dirs = match model.category.as_str() {
        "character" | "creature" | "mount" => 8,
        "npc" => 4,
        _ => 1,
    };
    let dir_count = cfg.directions.unwrap_or_else(|| rm.get_i64("directions", default_dirs) as usize);
    let pitch_deg = rm.get_f32(
        "pitch_deg",
        match model.category.as_str() {
            "item" => 20.0,
            "vfx" => 28.0,
            _ => 25.0,
        },
    );
    let ssaa = cfg.ssaa.unwrap_or_else(|| rm.get_i64("ssaa", 2) as u32).clamp(1, 3);
    let outline_px = rm.get_f32("outline_px", if model.category == "vfx" { 0.0 } else { 1.1 });
    let shadow = rm.get_bool("shadow", !matches!(model.category.as_str(), "vfx" | "item") && model.scene_type != "tile_ground");

    let dirs = directions_for(dir_count, &model.category);
    let framing = compute_camera_framing(model, pitch_deg);
    let base_opts = RenderOptions {
        width: frame_size,
        height: frame_size,
        yaw_deg: 0.0,
        pitch_deg,
        ssaa,
        outline_px,
        shadow,
        bloom: true,
    };

    let anim_names: Vec<String> = if let Some(req) = &cfg.animations {
        req.iter().filter(|a| model.animations.contains_key(*a)).cloned().collect()
    } else if !model.animations.is_empty() {
        model.animations.keys().cloned().collect()
    } else {
        vec!["idle".to_string()]
    };

    let mut files: Vec<String> = Vec::new();
    let mut atlas_anims = Value::empty_map();
    let mut total_frames = 0usize;
    let mut first_preview_frames: Vec<(String, RgbaImage)> = Vec::new();
    let mut hero_front_img: Option<RgbaImage> = None;

    for anim_name in &anim_names {
        let (n_frames, fps, loop_anim) = model
            .animations
            .get(anim_name)
            .map(|c| (c.frames.max(1), c.fps, c.loop_anim))
            .unwrap_or((1, 6, true));

        // Parallelize rendering all (dir, frame) pairs across Rayon thread pool!
        let jobs: Vec<(usize, usize)> = (0..dirs.len())
            .flat_map(|di| (0..n_frames).map(move |fi| (di, fi)))
            .collect();

        let rendered: Vec<((usize, usize), RgbaImage)> = jobs
            .into_par_iter()
            .map(|(di, fi)| {
                let mut opts = base_opts;
                opts.yaw_deg = dirs[di].1;
                let img = render_model_frame(model, Some(anim_name.as_str()), fi, framing, opts);
                ((di, fi), img)
            })
            .collect();

        let mut grid: Vec<Vec<Option<RgbaImage>>> = vec![vec![None; n_frames]; dirs.len()];
        for ((di, fi), img) in rendered {
            grid[di][fi] = Some(img);
        }

        // Pack Sprite Sheet: rows = directions, cols = frames
        let sheet_w = frame_size * (n_frames as u32);
        let sheet_h = frame_size * (dirs.len() as u32);
        let mut sheet = RgbaImage::new(sheet_w, sheet_h);
        for (di, row) in grid.iter().enumerate() {
            for (fi, slot) in row.iter().enumerate() {
                if let Some(img) = slot {
                    sheet.blit(img, (fi as u32 * frame_size) as i32, (di as u32 * frame_size) as i32);
                }
            }
        }
        let sheet_name = format!("sheet_{anim_name}.png");
        sheet.save_png(&out_dir.join(&sheet_name))?;
        files.push(sheet_name.clone());
        total_frames += dirs.len() * n_frames;

        // Animated GIF for primary South/front direction
        let front_frames: Vec<RgbaImage> = (0..n_frames)
            .filter_map(|fi| grid[0][fi].clone())
            .collect();
        if !front_frames.is_empty() {
            if hero_front_img.is_none() || anim_name == "idle" || anim_name == "play" {
                hero_front_img = Some(front_frames[0].clone());
            }
            let preview_idx = if anim_name == "dead" || anim_name == "victory" {
                front_frames.len() - 1
            } else if anim_name == "attack" || anim_name == "revive" {
                (front_frames.len() * 3 / 8).min(front_frames.len() - 1)
            } else if anim_name == "dodge" {
                (front_frames.len() / 3).min(front_frames.len() - 1)
            } else {
                (front_frames.len() / 2).min(front_frames.len() - 1)
            };
            first_preview_frames.push((anim_name.clone(), front_frames[preview_idx].clone()));
            let gif_name = format!("preview_{anim_name}.gif");
            let hold_last_cs = if anim_name == "dead" || anim_name == "victory" {
                160
            } else if !loop_anim {
                45
            } else {
                0
            };
            save_animated_gif_with_hold(&front_frames, fps, hold_last_cs, &out_dir.join(&gif_name))?;
            files.push(gif_name);
        }

        let mut am = Value::empty_map();
        am.insert("sheet", Value::Str(sheet_name));
        am.insert("frames", Value::Int(n_frames as i64));
        am.insert("fps", Value::Int(fps as i64));
        am.insert("loop", Value::Bool(loop_anim));
        am.insert("frame_width", Value::Int(frame_size as i64));
        am.insert("frame_height", Value::Int(frame_size as i64));
        am.insert("directions", Value::Seq(dirs.iter().map(|(d, _)| Value::Str((*d).into())).collect()));
        am.insert("pivot", Value::Seq(vec![Value::Float(0.5), Value::Float(0.86)]));
        atlas_anims.insert(anim_name.clone(), am);
    }

    // Ensure `preview_idle.gif` always exists for uniform web gallery loading (even for VFX with `play`)
    if !out_dir.join("preview_idle.gif").exists() {
        if let Some(first_anim) = anim_names.first() {
            let src = out_dir.join(format!("preview_{first_anim}.gif"));
            if src.exists() {
                let _ = fs::copy(&src, out_dir.join("preview_idle.gif"));
                files.push("preview_idle.gif".into());
            }
        }
    }

    // Save clean front-view preview PNG (`preview.png`)
    if let Some(front) = &hero_front_img {
        front.save_png(&out_dir.join("preview.png"))?;
        files.push("preview.png".into());
    }

    // Render 8-direction turnaround sheet (for characters, NPCs, creatures, mounts)
    if matches!(model.category.as_str(), "character" | "npc" | "creature" | "mount") {
        let t_sz = frame_size.min(160);
        let t_imgs: Vec<(&str, RgbaImage)> = DIRS_8
            .par_iter()
            .map(|&(label, yaw)| {
                let mut opts = base_opts;
                opts.width = t_sz;
                opts.height = t_sz;
                opts.yaw_deg = yaw;
                (label, render_model_frame(model, Some("idle"), 0, framing, opts))
            })
            .collect();
        let pad = 12u32;
        let label_h = 20u32;
        let cw = (t_sz + pad) * 4 + pad;
        let ch = (t_sz + label_h + pad) * 2 + pad;
        let mut turn = RgbaImage::filled(cw, ch, [18, 22, 34, 255]);
        for (idx, (label, img)) in t_imgs.into_iter().enumerate() {
            let col = (idx % 4) as u32;
            let row = (idx / 4) as u32;
            let x = (pad + col * (t_sz + pad)) as i32;
            let y = (pad + row * (t_sz + label_h + pad)) as i32;
            turn.fill_rect(x, y, t_sz as i32, (t_sz + label_h) as i32, [26, 32, 48, 255]);
            turn.stroke_rect(x, y, t_sz as i32, (t_sz + label_h) as i32, 1, [74, 88, 120, 255]);
            turn.blit(&img, x, y);
            turn.draw_text(x + 6, y + t_sz as i32 + 5, label, 1, [235, 200, 118, 255]);
        }
        turn.save_png(&out_dir.join("turnaround_sheet.png"))?;
        files.push("turnaround_sheet.png".into());
    }

    // Animation contact sheet (all animation states in a clean 1- or 2-row grid)
    if first_preview_frames.len() > 1 {
        let n = first_preview_frames.len() as u32;
        let cols = if n > 7 { n.div_ceil(2) } else { n };
        let rows = n.div_ceil(cols);
        let pad = 10u32;
        let lh = 18u32;
        let mut contact = RgbaImage::filled(
            (frame_size + pad) * cols + pad,
            (frame_size + lh + pad) * rows + pad,
            [18, 22, 34, 255],
        );
        for (idx, (aname, img)) in first_preview_frames.iter().enumerate() {
            let col = idx as u32 % cols;
            let row = idx as u32 / cols;
            let x = (pad + col * (frame_size + pad)) as i32;
            let y = (pad + row * (frame_size + lh + pad)) as i32;
            contact.fill_rect(x, y, frame_size as i32, (frame_size + lh) as i32, [26, 32, 48, 255]);
            contact.stroke_rect(x, y, frame_size as i32, (frame_size + lh) as i32, 1, [74, 88, 120, 255]);
            contact.blit(img, x, y);
            contact.draw_text(x + 6, y + frame_size as i32 + 5, aname, 1, [226, 232, 240, 255]);
        }
        contact.save_png(&out_dir.join("anim_contact_sheet.png"))?;
        files.push("anim_contact_sheet.png".into());
    }

    // Category-specific HUD Portraits (character/npc/creature/mount) or Luxury Rarity Icons (item)
    if matches!(model.category.as_str(), "character" | "npc" | "creature" | "mount") {
        let p_framing = compute_portrait_framing(model);
        let p_opts = RenderOptions {
            width: 256,
            height: 256,
            yaw_deg: 10.0, // Heroic subtle 3/4 portrait angle showing sculpted nose & eyes!
            pitch_deg: 10.0,
            ssaa: 2,
            outline_px: 1.0,
            shadow: false,
            bloom: true,
        };
        let raw_portrait = render_model_frame(model, Some("idle"), 0, p_framing, p_opts);
        let badge_256 = compose_framed_badge(&raw_portrait, 256, "legendary", true);
        let badge_128 = badge_256.resize_smooth(128, 128);
        badge_256.save_png(&out_dir.join("portrait_256.png"))?;
        badge_128.save_png(&out_dir.join("portrait_128.png"))?;
        files.push("portrait_256.png".into());
        files.push("portrait_128.png".into());
    } else if model.category == "item" {
        let raw_item = render_model_frame(
            model,
            Some("idle"),
            0,
            framing,
            RenderOptions {
                width: 192,
                height: 192,
                yaw_deg: 18.0,
                pitch_deg: 20.0,
                ssaa: 2,
                outline_px: 1.1,
                shadow: false,
                bloom: true,
            },
        );
        let icon_128 = compose_framed_badge(&raw_item, 128, &model.rarity, false);
        let icon_64 = icon_128.resize_smooth(64, 64);
        icon_128.save_png(&out_dir.join("icon_128.png"))?;
        icon_64.save_png(&out_dir.join("icon_64.png"))?;
        files.push("icon_128.png".into());
        files.push("icon_64.png".into());
    }

    // Export 3D meshes (.glb + .obj) + WebGL2 JSON IR
    if cfg.export_3d {
        let glb_name = format!("{}.glb", model.asset_id);
        let obj_name = format!("{}.obj", model.asset_id);
        export_glb(model, &out_dir.join(&glb_name), None, 0)?;
        export_obj(model, &out_dir.join(&obj_name), None, 0)?;
        files.push(glb_name);
        files.push(obj_name);
    }

    let ir_json = model.to_ir_value().to_json_compact();
    fs::write(out_dir.join("model_ir.json"), ir_json).map_err(|e| e.to_string())?;
    files.push("model_ir.json".into());

    // Write Engine-Ready `atlas.json`
    let mut atlas = Value::empty_map();
    atlas.insert("generator", Value::Str("XianForge Pure Rust Engine 2.0".into()));
    atlas.insert("asset_id", Value::Str(model.asset_id.clone()));
    atlas.insert("name", Value::Str(model.name.clone()));
    atlas.insert("category", Value::Str(model.category.clone()));
    atlas.insert("rarity", Value::Str(model.rarity.clone()));
    atlas.insert("frame_size", Value::Int(frame_size as i64));
    atlas.insert("pitch_deg", Value::Float(pitch_deg as f64));
    atlas.insert("stats", model.stats_value());
    atlas.insert("animations", atlas_anims);
    atlas.insert("files", Value::Seq(files.iter().map(|s| Value::Str(s.clone())).collect()));
    fs::write(out_dir.join("atlas.json"), atlas.to_json_pretty() + "\n").map_err(|e| e.to_string())?;
    files.push("atlas.json".into());

    Ok(BuildReport {
        asset_id: model.asset_id.clone(),
        name: model.name.clone(),
        category: model.category.clone(),
        out_dir,
        duration_ms: t0.elapsed().as_millis() as u64,
        total_frames,
        triangles: model.triangle_count(),
        vertices: model.vertex_count(),
        files,
    })
}

/// Compose the 30-in-1 visual overview grid `dist/starter_pack_showcase.png`.
pub fn generate_showcase_grid(dist_root: &Path, items: &[(String, String, String, RgbaImage)]) -> Result<PathBuf, String> {
    if items.is_empty() {
        return Err("No items to compose into showcase".into());
    }
    let cols = 6u32;
    let rows = (items.len() as u32).div_ceil(cols);
    let cell_w = 180u32;
    let cell_h = 206u32;
    let pad = 12u32;
    let hdr_h = 46u32;

    let w = cols * (cell_w + pad) + pad;
    let h = hdr_h + rows * (cell_h + pad) + pad;
    let mut canvas = RgbaImage::filled(w, h, [14, 18, 30, 255]);

    canvas.fill_rect(0, 0, w as i32, hdr_h as i32, [22, 28, 44, 255]);
    canvas.fill_rect(0, hdr_h as i32 - 2, w as i32, 2, [212, 168, 84, 255]);
    canvas.draw_text(18, 15, "XIANFORGE RUST 2.0 - FLAGSHIP GUOFENG ASSET SHOWCASE", 2, [242, 212, 134, 255]);

    for (idx, (aid, cat, _name, img)) in items.iter().enumerate() {
        let c = (idx as u32) % cols;
        let r = (idx as u32) / cols;
        let x = (pad + c * (cell_w + pad)) as i32;
        let y = (hdr_h + pad + r * (cell_h + pad)) as i32;

        canvas.fill_rect(x, y, cell_w as i32, cell_h as i32, [24, 30, 46, 255]);
        let border_col = match cat.as_str() {
            "character" => [92, 168, 224, 255],
            "npc" => [226, 178, 82, 255],
            "creature" => [232, 126, 168, 255],
            "mount" => [72, 202, 228, 255],
            "item" => [186, 128, 240, 255],
            "scene" => [82, 194, 148, 255],
            _ => [244, 128, 84, 255],
        };
        canvas.stroke_rect(x, y, cell_w as i32, cell_h as i32, 1, border_col);

        let preview = img.resize_smooth(156, 156);
        canvas.blit(&preview, x + 12, y + 8);

        canvas.fill_rect(x + 1, y + 170, cell_w as i32 - 2, 35, [18, 22, 34, 255]);
        let short_id = if aid.len() > 24 { &aid[..24] } else { aid.as_str() };
        canvas.draw_text(x + 8, y + 177, short_id, 1, [238, 242, 248, 255]);
        canvas.draw_text(x + 8, y + 190, cat, 1, border_col);
    }

    let path = dist_root.join("starter_pack_showcase.png");
    canvas.save_png(&path)?;
    Ok(path)
}

/// Fast local refresh of `starter_pack_showcase.png` & `acceptance_report.html` using existing `preview.png` files (zero 3D re-render!).
pub fn refresh_showcase_from_dist(dist_root: &Path) -> Result<PathBuf, String> {
    let Ok(rd) = fs::read_dir(dist_root) else {
        return Err(format!("dist directory not found: {}", dist_root.display()));
    };
    let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    let cat_rank = |c: &str| match c {
        "character" => 0,
        "npc" => 1,
        "creature" => 2,
        "mount" => 3,
        "item" => 4,
        "scene" => 5,
        "vfx" => 6,
        _ => 7,
    };
    let mut items: Vec<(u8, String, String, String, RgbaImage)> = Vec::new();
    for dir in dirs {
        let atlas_p = dir.join("atlas.json");
        let prev_p = dir.join("preview.png");
        if !atlas_p.is_file() || !prev_p.is_file() {
            continue;
        }
        let Ok(txt) = fs::read_to_string(&atlas_p) else { continue; };
        let Ok(atlas) = crate::core::data::parse_json(&txt) else { continue; };
        let Ok(img) = RgbaImage::load_png(&prev_p) else { continue; };
        let aid = atlas.get_str("asset_id", "");
        let cat = atlas.get_str("category", "item");
        let name = atlas.get_str("name", &aid);
        if !aid.is_empty() {
            items.push((cat_rank(&cat), aid, cat, name, img));
        }
    }
    items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let flat: Vec<(String, String, String, RgbaImage)> = items.into_iter().map(|(_, a, c, n, i)| (a, c, n, i)).collect();
    if !flat.is_empty() {
        let _ = generate_showcase_grid(dist_root, &flat);
    }
    let _ = super::manifest::generate_assets_manifest(dist_root);
    generate_acceptance_report(dist_root)
}

/// Generate standalone static HTML acceptance report (`dist/acceptance_report.html` + `dist/gallery.html`).
pub fn generate_acceptance_report(dist_root: &Path) -> Result<PathBuf, String> {
    let mut cards: Vec<BTreeMap<String, String>> = Vec::new();
    let Ok(rd) = fs::read_dir(dist_root) else {
        return Err(format!("dist directory not found: {}", dist_root.display()));
    };
    let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();

    for dir in dirs {
        let atlas_p = dir.join("atlas.json");
        let Ok(text) = fs::read_to_string(&atlas_p) else { continue; };
        let Ok(atlas) = crate::core::data::parse_json(&text) else { continue; };
        let aid = atlas.get_str("asset_id", "");
        if aid.is_empty() {
            continue;
        }
        let mut row = BTreeMap::new();
        row.insert("id".into(), aid.clone());
        row.insert("name".into(), atlas.get_str("name", &aid));
        row.insert("category".into(), atlas.get_str("category", "item"));
        row.insert("tris".into(), atlas.get_path("stats.triangles").and_then(|v| v.as_i64()).unwrap_or(0).to_string());
        row.insert("verts".into(), atlas.get_path("stats.vertices").and_then(|v| v.as_i64()).unwrap_or(0).to_string());
        row.insert("has_portrait".into(), dir.join("portrait_256.png").exists().to_string());
        row.insert("has_icon".into(), dir.join("icon_128.png").exists().to_string());
        row.insert("has_turnaround".into(), dir.join("turnaround_sheet.png").exists().to_string());
        cards.push(row);
    }

    let mut html_cards = String::new();
    for c in &cards {
        let id = &c["id"];
        let name = &c["name"];
        let cat = &c["category"];
        let badge = if c["has_portrait"] == "true" {
            format!("<img class=\"thumb-badge\" src=\"{id}/portrait_128.png\" alt=\"portrait\">")
        } else if c["has_icon"] == "true" {
            format!("<img class=\"thumb-badge\" src=\"{id}/icon_128.png\" alt=\"icon\">")
        } else {
            String::new()
        };
        html_cards.push_str(&format!(
            r#"<div class="card" data-cat="{cat}">
  <div class="stage">
    <img src="{id}/preview_idle.gif" alt="{name}">
    {badge}
  </div>
  <div class="meta">
    <div class="title">{name} <span class="tag">{cat}</span></div>
    <div class="sub">{id} · {tris} tris</div>
    <div class="links">
      <a href="{id}/atlas.json" target="_blank">atlas.json</a>
      <a href="{id}/{id}.glb" download>GLB 3D</a>
      <a href="/?asset={id}">在工作台打开</a>
    </div>
  </div>
</div>
"#,
            tris = c["tris"]
        ));
    }

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="UTF-8">
<title>XianForge Rust 2.0 — 精品国风素材验收报告</title>
<style>
  body{{margin:0;font-family:-apple-system,BlinkMacSystemFont,"PingFang SC","Microsoft YaHei",sans-serif;background:#0f1320;color:#e8edf5;}}
  header{{padding:22px 28px;background:linear-gradient(135deg,#171e32,#1f2842);border-bottom:2px solid #d4a64a;display:flex;justify-content:space-between;align-items:center;flex-wrap:wrap;gap:12px;}}
  h1{{margin:0;font-size:22px;color:#f5d68a;}}
  .pill{{background:#25304d;border:1px solid #d4a64a66;color:#f5d68a;padding:6px 14px;border-radius:999px;font-size:13px;text-decoration:none;}}
  .grid{{display:grid;grid-template-columns:repeat(auto-fill,minmax(240px,1fr));gap:16px;padding:24px;}}
  .card{{background:#182034;border:1px solid #2f3b59;border-radius:12px;overflow:hidden;}}
  .stage{{position:relative;height:186px;background:radial-gradient(circle,#263250,#121828);display:flex;align-items:center;justify-content:center;}}
  .stage img{{max-height:164px;max-width:164px;image-rendering:auto;}}
  .thumb-badge{{position:absolute;right:8px;bottom:8px;width:54px;height:54px;border-radius:8px;border:1px solid #d4a64a;box-shadow:0 4px 12px #0008;}}
  .meta{{padding:12px 14px;}}
  .title{{font-weight:600;font-size:15px;display:flex;justify-content:space-between;align-items:center;}}
  .tag{{font-size:11px;padding:2px 7px;border-radius:6px;background:#2a3758;color:#9cc2f5;}}
  .sub{{font-size:12px;color:#8fa0bd;margin-top:4px;}}
  .links{{display:flex;gap:10px;margin-top:10px;font-size:12px;}}
  .links a{{color:#f0c66c;text-decoration:none;}}
  .links a:hover{{text-decoration:underline;}}
</style>
</head>
<body>
<header>
  <div>
    <h1>XianForge 纯 Rust 引擎 — 精品国风素材验收报告</h1>
    <div style="font-size:13px;color:#9cb0cf;margin-top:4px;">共导出 {count} 个资产（2.5D Sprite Sheet + 动态 GIF + 头像/图标 + 二进制 glTF 2.0）</div>
  </div>
  <div style="display:flex;gap:10px;">
    <a class="pill" href="starter_pack_showcase.png" target="_blank">查看 30 合 1 总览图</a>
    <a class="pill" href="/">返回 Web 控制台管理台 →</a>
  </div>
</header>
<div class="grid">
{html_cards}
</div>
</body>
</html>"#,
        count = cards.len()
    );

    let report_path = dist_root.join("acceptance_report.html");
    fs::write(&report_path, &html).map_err(|e| e.to_string())?;
    let _ = fs::write(dist_root.join("gallery.html"), &html);
    Ok(report_path)
}
