//! Pure-Rust Appearance Preset Tables & Reusable Declarative Chip/Swatch Widgets
//! for Stage 2 Plain-Robe 3D Wanderer Creator (`ui_face_sculptor.rs`).

use crate::assets::catalog::AssetCatalog;
use crate::ui::ui_skin::{skinned_button, UiSkinCache};
use crate::ui::ui_theme::{BG_CARD, BORDER_SUBTLE, GOLD_HI, TEXT_PRIMARY};

pub(crate) const HAIR_STYLES: &[(&str, &str)] = &[
    ("high_ponytail", "高马尾"),
    ("flowing_long", "披肩青丝"),
    ("twin_buns", "双髻灵姝"),
    ("taoist_bun", "清修道髻"),
    ("side_braid", "侧编垂辫"),
    ("noble_knot", "公子束冠"),
];

pub(crate) const HAIR_COLORS: &[(&str, &str)] = &[
    ("#252130", "玄墨"),
    ("#3B2820", "栗棕"),
    ("#D6DEEC", "霜银"),
    ("#1F3C64", "青黛"),
    ("#6E2C3E", "绛红"),
    ("#B59052", "金茶"),
];

pub(crate) const SKIN_TONES: &[(&str, &str)] = &[
    ("#FDE4D0", "凝脂白"),
    ("#FBD6B9", "温润玉"),
    ("#EBB994", "暖阳麦"),
    ("#D79E76", "古铜色"),
];

pub(crate) const FACE_SHAPES: &[(&str, &str)] = &[
    ("oval", "鹅蛋脸"),
    ("slender", "瓜子脸"),
    ("round", "圆润脸"),
    ("heroic", "英挺脸"),
];

pub(crate) const EYE_STYLES: &[(&str, &str)] = &[
    ("bright", "明眸杏眼"),
    ("sharp", "俊逸剑目"),
    ("gentle", "温婉桃花"),
    ("wise", "含笑眯眸"),
];

pub(crate) const EYE_COLORS: &[(&str, &str)] = &[
    ("#2A568C", "星海蓝"),
    ("#231E26", "点漆墨"),
    ("#8F4A2B", "琉璃琥珀"),
    ("#2A7A62", "苍翠碧玉"),
    ("#6D3B8E", "紫霄灵晶"),
    ("#B8353B", "赤霞朱瞳"),
];

pub(crate) const HUADIAN_STYLES: &[(u8, &str)] = &[
    (0, "素额"),
    (1, "朱砂"),
    (2, "寒梅"),
    (3, "赤莲"),
    (4, "黛月"),
    (5, "丹凤"),
    (6, "剑印"),
    (7, "雷纹"),
    (8, "祥云"),
];

pub(crate) const BROW_STYLES: &[(&str, &str)] = &[
    ("heroic", "剑眉"),
    ("gentle", "柳叶眉"),
    ("stern", "英武眉"),
    ("natural", "自然眉"),
];

pub(crate) const MOUTH_STYLES: &[(&str, &str)] = &[
    ("calm", "恬淡"),
    ("smile", "微笑"),
    ("serious", "沉稳"),
];

pub(crate) const LIP_HUES: &[(u8, &str, &str)] = &[
    (0, "#C2595D", "自然"),
    (1, "#E67385", "桃粉"),
    (2, "#DB4042", "朱砂"),
    (3, "#C25C66", "豆沙"),
    (4, "#A82E47", "绛红"),
];

pub(crate) fn parse_hex_rgb(hex: &str) -> egui::Color32 {
    let h = hex.trim().trim_start_matches('#');
    if h.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&h[0..2], 16),
            u8::from_str_radix(&h[2..4], 16),
            u8::from_str_radix(&h[4..6], 16),
        ) {
            return egui::Color32::from_rgb(r, g, b);
        }
    }
    BG_CARD
}

pub(crate) fn chip_grid(
    ui: &mut egui::Ui,
    skin: &mut UiSkinCache,
    catalog: Option<&AssetCatalog>,
    cols: usize,
    list: &[(&str, &str)],
    active: &str,
) -> Option<String> {
    let mut picked = None;
    let btn_w = ((ui.available_width() - (cols as f32 - 1.0) * 5.0) / cols as f32).max(52.0);
    for row in list.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            for &(id, label) in row {
                let sel = active == id;
                let bg_id = if sel {
                    "ui_btn_chip_active_9slice"
                } else {
                    "ui_input_slot_9slice"
                };
                let resp = skinned_button(
                    ui,
                    skin,
                    catalog,
                    bg_id,
                    None,
                    None,
                    label,
                    egui::vec2(btn_w, 25.0),
                    if sel { GOLD_HI } else { TEXT_PRIMARY },
                    11.5,
                    true,
                );
                if resp.clicked() {
                    picked = Some(id.to_string());
                }
            }
        });
    }
    picked
}

pub(crate) fn swatch_row(
    ui: &mut egui::Ui,
    list: &[(&str, &str)],
    active_hex: &str,
) -> Option<String> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 5.0);
        for &(hex, name) in list {
            let sel = active_hex.eq_ignore_ascii_case(hex);
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(26.0, 22.0), egui::Sense::click());
            ui.painter().rect_filled(rect, 4.0, parse_hex_rgb(hex));
            ui.painter().rect_stroke(
                rect,
                4.0,
                egui::Stroke::new(
                    if sel { 2.0 } else { 1.0 },
                    if sel { GOLD_HI } else { BORDER_SUBTLE },
                ),
                egui::StrokeKind::Inside,
            );
            if resp.on_hover_text(name).clicked() {
                picked = Some(hex.to_string());
            }
        }
    });
    picked
}
