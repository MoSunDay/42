//! Studio disk exporter for the procedural Guofeng UI Kit (delegates generation to `xianforge-core`).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::core::data::Value;
use crate::core::palette::hex_to_rgb;
use crate::render::manifest::generate_assets_manifest;
use crate::render::RgbaImage;

pub use xianforge_core::ui_gen::{generate_xianmeng_ui_components, ui_slices_metadata};

#[derive(Debug, Clone)]
pub struct UiKitReport {
    pub out_dir: PathBuf,
    pub files: Vec<String>,
    pub slices_path: PathBuf,
    pub duration_ms: u64,
}

impl UiKitReport {
    pub fn to_value(&self) -> Value {
        let mut m = Value::empty_map();
        m.insert("out_dir", Value::Str(self.out_dir.to_string_lossy().into_owned()));
        m.insert("count", Value::Int(self.files.len() as i64));
        m.insert("files", Value::Seq(self.files.iter().cloned().map(Value::Str).collect()));
        m.insert("slices_path", Value::Str(self.slices_path.to_string_lossy().into_owned()));
        m.insert("duration_ms", Value::Int(self.duration_ms as i64));
        m
    }
}

pub fn build_xianmeng_ui_kit(dist_dir: &Path) -> Result<UiKitReport, String> {
    let t0 = Instant::now();
    let kit_id = "ui_xianmeng_kit";
    let out_dir = dist_dir.join(kit_id);
    fs::create_dir_all(&out_dir).map_err(|e| format!("mkdir {}: {e}", out_dir.display()))?;

    let components = generate_xianmeng_ui_components();
    let mut files = Vec::new();
    for c in &components {
        c.image.save_png(&out_dir.join(&c.filename))?;
        files.push(c.filename.clone());
    }

    let cols = 8u32;
    let rows = (components.len() as u32).div_ceil(cols);
    let cell = 120u32;
    let mut sheet = RgbaImage::new(cols * cell + 24, rows * cell + 24);
    sheet.fill_vertical_gradient(hex_to_rgb("#1B2338"), hex_to_rgb("#0D1220"), None);
    for (idx, c) in components.iter().enumerate() {
        let img = &c.image;
        let r = (idx as u32) / cols;
        let col = (idx as u32) % cols;
        let scale = ((cell - 16) as f32 / img.width.max(img.height).max(1) as f32).min(1.0);
        let tw = ((img.width as f32 * scale).round() as u32).max(8);
        let th = ((img.height as f32 * scale).round() as u32).max(8);
        let scaled = img.resize_smooth(tw, th);
        let ox = 12 + col * cell + (cell - tw) / 2;
        let oy = 12 + r * cell + (cell - th) / 2;
        sheet.blit(&scaled, ox as i32, oy as i32);
    }
    sheet.save_png(&out_dir.join("preview.png"))?;
    files.push("preview.png".into());

    let slice_doc = ui_slices_metadata(&components);
    let slices_path = out_dir.join("ui_slices.json");
    fs::write(&slices_path, slice_doc.to_json_pretty() + "
").map_err(|e| e.to_string())?;
    files.push("ui_slices.json".into());

    let mut atlas = Value::empty_map();
    atlas.insert("asset_id", Value::Str(kit_id.into()));
    atlas.insert("name", Value::Str("仙盟斩道 · 国风 UI 9-Slice 套件".into()));
    atlas.insert("category", Value::Str("ui".into()));
    atlas.insert("rarity", Value::Str("grade_s".into()));
    atlas.insert("frame_size", Value::Int(512));
    atlas.insert("animations", Value::empty_map());
    atlas.insert("ui_slices", Value::Str("ui_slices.json".into()));
    atlas.insert("components_count", Value::Int(components.len() as i64));
    fs::write(out_dir.join("atlas.json"), atlas.to_json_pretty() + "
").map_err(|e| e.to_string())?;
    files.push("atlas.json".into());

    let _ = generate_assets_manifest(dist_dir);

    Ok(UiKitReport {
        out_dir,
        files,
        slices_path,
        duration_ms: t0.elapsed().as_millis() as u64,
    })
}
