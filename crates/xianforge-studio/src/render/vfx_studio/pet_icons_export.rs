//! XianForge Studio Batch Exporter for all 86 Summoned Beast Procedural SDF Skill Badges.
//!
//! Exports 86 individual 128×128 PNG icons into `dist/skill_icons/pet/` plus a crisp
//! 10-column Guofeng contact sheet `dist/skill_icons/pet_skill_icons_contact_sheet.png`.

use std::fs;
use std::path::Path;

use xianforge_core::skill_icons::{render_pet_skill_icon_rgba, ALL_PET_SKILL_ICON_IDS};

use crate::core::data::Value;
use crate::render::RgbaImage;

/// Batch-render and save all 86 Summoned Beast skill badges + unified contact sheet PNG.
pub fn export_all_pet_skill_icons(dist_dir: &Path) -> Result<Value, String> {
    let out_dir = dist_dir.join("skill_icons");
    let pet_dir = out_dir.join("pet");
    fs::create_dir_all(&pet_dir).map_err(|e| format!("mkdir {}: {e}", pet_dir.display()))?;

    let cell = 128u32;
    let pad = 12u32;
    let cols = 10u32;
    let mut rendered = Vec::with_capacity(ALL_PET_SKILL_ICON_IDS.len());
    let mut files = Vec::with_capacity(ALL_PET_SKILL_ICON_IDS.len());

    for &id in ALL_PET_SKILL_ICON_IDS {
        let img = render_pet_skill_icon_rgba(id, cell);
        let fname = format!("pet/{id}.png");
        img.save_png(&out_dir.join(&fname))?;
        files.push(Value::Str(fname));
        rendered.push(img);
    }

    let rows = (rendered.len() as u32).div_ceil(cols);
    let w = cols * (cell + pad) + pad;
    let h = rows * (cell + pad) + pad;
    let mut sheet = RgbaImage::filled(w, h, [14, 18, 28, 255]);
    for (i, img) in rendered.iter().enumerate() {
        let cx = (i as u32) % cols;
        let cy = (i as u32) / cols;
        sheet.blit(img, (pad + cx * (cell + pad)) as i32, (pad + cy * (cell + pad)) as i32);
    }
    let sheet_path = out_dir.join("pet_skill_icons_contact_sheet.png");
    sheet.save_png(&sheet_path)?;

    let mut out = Value::empty_map();
    out.insert("ok", Value::Bool(true));
    out.insert("pet_skill_icons", Value::Int(rendered.len() as i64));
    out.insert(
        "pet_sheet_url",
        Value::Str("/dist/skill_icons/pet_skill_icons_contact_sheet.png".into()),
    );
    out.insert("files", Value::Seq(files));
    Ok(out)
}
