//! Pure-Rust `egui 0.36` Equipment-Specific Procedural 3D Icon Helpers.
//!
//! Renders any of the 312 equipment pieces directly by `appearance_id` (`app_*`) with exact
//! silhouette, palette, five-tier quality frame, `+10%` burn flame trim, and bound padlock seal
//! — completely eliminating generic slot placeholders and `item_spirit_crystal` fallbacks.

use game_data::Grade;

use crate::assets::catalog::AssetCatalog;
use crate::atlas::render_procedural_icon;
use crate::rendering::item_icon_overlay::{composite_item_icon_badges, ItemIconBadgeSpec};
use crate::ui::item_icon_cache::{paint_icon_texture_rect, ItemIconCache};

/// Rasterize (once) and return the cached `egui::TextureId` for a specific 3D equipment `appearance_id`.
#[allow(clippy::too_many_arguments)]
pub fn ensure_equipment_icon(
    cache: &mut ItemIconCache,
    ctx: &egui::Context,
    catalog: &AssetCatalog,
    appearance_id: &str,
    grade: Grade,
    burn_active: bool,
    bound: bool,
    size: u32,
) -> Option<egui::TextureId> {
    let px = size.clamp(32, 256);
    let key = format!(
        "equip:{}:{:?}:burn{}:b{}:{}",
        appearance_id,
        grade,
        u8::from(burn_active),
        u8::from(bound),
        px
    );
    if let Some(tid) = cache.get_texture_id(&key) {
        return Some(tid);
    }
    let model = catalog
        .compile_equipment_icon(appearance_id, grade, burn_active)
        .or_else(|_| catalog.compile_visual_with_grade(appearance_id, grade))
        .ok()?;
    let mut rgba = render_procedural_icon(&model, grade, burn_active, px);
    if bound {
        composite_item_icon_badges(
            &mut rgba,
            ItemIconBadgeSpec {
                gem_level: None,
                bound: true,
            },
        );
    }
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width as usize, rgba.height as usize],
        &rgba.data,
    );
    Some(cache.insert_texture(ctx, key, image))
}

/// Paint a crisp procedural 3D equipment icon tile (`appearance_id` + `grade` + `burn_active` + `bound`).
#[allow(clippy::too_many_arguments)]
pub fn paint_equipment_icon(
    ui: &mut egui::Ui,
    cache: Option<&mut ItemIconCache>,
    catalog: Option<&AssetCatalog>,
    appearance_id: &str,
    grade: Grade,
    burn_active: bool,
    bound: bool,
    display_px: f32,
) -> egui::Response {
    let size = egui::vec2(display_px, display_px);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let tex_id = match (cache, catalog) {
        (Some(c), Some(cat)) => ensure_equipment_icon(
            c,
            ui.ctx(),
            cat,
            appearance_id,
            grade,
            burn_active,
            bound,
            (display_px * 2.0) as u32,
        ),
        _ => None,
    };
    paint_icon_texture_rect(ui, rect, tex_id, grade, display_px);
    resp
}

/// Format tooltip domain metadata lines for an equipment item (slot, set, and 4-weapon class).
pub fn format_equipment_domain_lines(
    slot: game_data::EquipSlot,
    appearance_id: &str,
    data: &game_data::GameData,
) -> Vec<String> {
    let slot_zh = data.equip_slot_spec(slot).map(|s| s.name.as_str()).unwrap_or("装备");
    let set_info = data
        .equipment_appearance(appearance_id)
        .map(|a| {
            let sname = if a.set_name.is_empty() { a.style_tag.as_str() } else { a.set_name.as_str() };
            match a.weapon_type {
                Some(wt) => format!("所属套装：{sname} · 武器类型：{}", wt.zh_name()),
                None => format!("所属套装：{sname}（6件套外观）"),
            }
        })
        .unwrap_or_else(|| "仙门专属3D装备外观".into());
    vec![
        format!("装备部位：{slot_zh}｜{set_info}"),
        "无等级定值品阶；7~10级宝石激潜，燃烧+10%全属性".into(),
    ]
}
