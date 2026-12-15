//! Pure-Functional Hand-Painted Kyushu Mountain & River Scroll Map Canvas (`九州山河舆图`).

use game_data::MapSpec;

use crate::ui::ui_theme::{
    BORDER_GOLD, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

/// Geographic Kyushu coordinates (`0..1` normalized) for canonical 10 world maps (`M01`..`M10`).
fn kyushu_node_norm(map_id: &str, fallback_idx: usize) -> (f32, f32) {
    match map_id {
        "M01" => (0.48, 0.49), // 天京仙城 (Central Capital)
        "M02" => (0.68, 0.35), // 青丘灵林 (NE Spirit Woods)
        "M03" => (0.64, 0.73), // 百草灵谷 (SE Herb Valley)
        "M04" => (0.29, 0.69), // 墨竹山庄 (SW Ink Bamboo)
        "M05" => (0.86, 0.56), // 沧澜水府 (East Azure Sea)
        "M06" => (0.44, 0.22), // 苍莽剑冢 (North Sword Tomb)
        "M07" => (0.81, 0.20), // 雷泽古墟 (NE Thunder Ruins)
        "M08" => (0.17, 0.20), // 昆仑冰原 (NW Kunlun Snow)
        "M09" => (0.16, 0.48), // 赤焰火山 (West Volcano)
        "M10" => (0.46, 0.85), // 幽冥裂谷 (South Nether Rift)
        _ => {
            let col = (fallback_idx % 4) as f32;
            let row = (fallback_idx / 4) as f32;
            (0.18 + col * 0.22, 0.24 + row * 0.26)
        }
    }
}

const KYUSHU_ROUTES: &[(&str, &str)] = &[
    ("M01", "M02"), ("M01", "M03"), ("M01", "M04"), ("M01", "M06"), ("M01", "M09"),
    ("M02", "M05"), ("M02", "M07"), ("M03", "M05"), ("M03", "M10"), ("M04", "M09"),
    ("M04", "M10"), ("M06", "M08"), ("M06", "M07"), ("M08", "M09"),
];

/// Hand-painted Kyushu Mountain & River Scroll Map Canvas.
/// Returns `Some((map_id, double_clicked))` when a territory medallion is clicked.
pub fn paint_kyushu_map_canvas(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    maps: &[MapSpec],
    active_map_id: &str,
    selected_map_id: &str,
) -> Option<(String, bool)> {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let p = ui.painter();
    let t = ui.ctx().input(|i| i.time) as f32;

    // 1. Aged mineral-jade & parchment ink-wash canvas base
    p.rect_filled(rect, 8.0, egui::Color32::from_rgb(17, 26, 36));
    // Subtle eastern azure sea wash (right side) & western highland ochre wash
    let sea_r = egui::Rect::from_min_max(egui::pos2(rect.min.x + rect.width() * 0.72, rect.min.y), rect.max);
    p.rect_filled(sea_r, 8.0, egui::Color32::from_rgba_unmultiplied(24, 66, 86, 62));
    let west_r = egui::Rect::from_min_max(rect.min, egui::pos2(rect.min.x + rect.width() * 0.34, rect.max.y));
    p.rect_filled(west_r, 8.0, egui::Color32::from_rgba_unmultiplied(64, 42, 30, 42));

    // 2. Layered Guofeng ink-wash mountain ridges (Kunlun NW, Sword Tomb N, Volcano W)
    let to_pt = |nx: f32, ny: f32| egui::pos2(rect.min.x + nx * rect.width(), rect.min.y + ny * rect.height());
    for &(ridge, col) in &[
        (&[(0.04, 0.32), (0.14, 0.11), (0.24, 0.28), (0.33, 0.14), (0.43, 0.29)][..], egui::Color32::from_rgba_unmultiplied(110, 146, 168, 38)),
        (&[(0.04, 0.62), (0.12, 0.42), (0.22, 0.56), (0.30, 0.46)][..], egui::Color32::from_rgba_unmultiplied(166, 88, 66, 36)),
        (&[(0.52, 0.30), (0.64, 0.18), (0.76, 0.28), (0.86, 0.14), (0.95, 0.26)][..], egui::Color32::from_rgba_unmultiplied(64, 128, 118, 34)),
    ] {
        let pts: Vec<egui::Pos2> = ridge.iter().map(|&(x, y)| to_pt(x, y)).collect();
        p.add(egui::Shape::line(pts, egui::Stroke::new(2.2, col)));
    }

    // 3. Winding celadon ink river flowing from Kunlun -> Tianjing -> Canglan Sea
    let river: Vec<egui::Pos2> = [(0.19, 0.28), (0.32, 0.40), (0.47, 0.54), (0.62, 0.62), (0.78, 0.58), (0.95, 0.53)]
        .iter()
        .map(|&(x, y)| to_pt(x, y))
        .collect();
    p.add(egui::Shape::line(river.clone(), egui::Stroke::new(6.0, egui::Color32::from_rgba_unmultiplied(44, 124, 134, 38))));
    p.add(egui::Shape::line(river, egui::Stroke::new(1.5, JADE_HI.linear_multiply(0.38))));

    // 4. Compass & scroll watermark calligraphy
    p.text(
        to_pt(0.92, 0.10),
        egui::Align2::CENTER_CENTER,
        "北",
        egui::FontId::proportional(13.0),
        GOLD_HI.linear_multiply(0.62),
    );
    p.text(
        to_pt(0.11, 0.90),
        egui::Align2::LEFT_CENTER,
        "九州山河舆图 · 青域安澜 / 赤域争锋",
        egui::FontId::proportional(10.5),
        TEXT_SECONDARY.linear_multiply(0.75),
    );

    // Build position lookup for route lines
    let positions: Vec<(&MapSpec, egui::Pos2)> = maps
        .iter()
        .enumerate()
        .map(|(idx, m)| {
            let (nx, ny) = kyushu_node_norm(&m.id, idx);
            (m, to_pt(nx, ny))
        })
        .collect();

    // 5. Silk-road route lines between neighboring realms
    for &(a, b) in KYUSHU_ROUTES {
        if let (Some((_, pa)), Some((_, pb))) = (
            positions.iter().find(|(m, _)| m.id == a),
            positions.iter().find(|(m, _)| m.id == b),
        ) {
            p.line_segment([*pa, *pb], egui::Stroke::new(1.1, BORDER_GOLD.linear_multiply(0.28)));
        }
    }

    // 6. Interactive territory medallions (safe jade halo vs PVP crimson halo)
    let mut clicked_out: Option<(String, bool)> = None;
    for &(m, pos) in &positions {
        let is_here = m.id == active_map_id;
        let is_sel = m.id == selected_map_id;
        let zone_col = if m.is_pvp { PVP_HI } else { SAFE_HI };
        let node_r = if m.is_main_city { 13.0 } else { 10.5 };

        // Territorial aura halo
        p.circle_filled(pos, node_r + 8.0, egui::Color32::from_rgba_unmultiplied(zone_col.r(), zone_col.g(), zone_col.b(), if is_sel { 44 } else { 22 }));
        if is_here {
            let pulse = 0.5 + 0.5 * (t * 3.2).sin();
            p.circle_stroke(pos, node_r + 3.5 + pulse * 4.5, egui::Stroke::new(1.5, GOLD_HI.linear_multiply(0.45 + 0.45 * pulse)));
        }
        let hit_rect = egui::Rect::from_center_size(pos, egui::vec2(node_r * 2.6, node_r * 2.6));
        let resp = ui.interact(hit_rect, ui.id().with("kyushu_node").with(&m.id), egui::Sense::click());
        let hovered = resp.hovered();

        p.circle_filled(pos, node_r, egui::Color32::from_rgb(16, 23, 35));
        p.circle_filled(pos, node_r - 3.0, egui::Color32::from_rgba_unmultiplied(zone_col.r(), zone_col.g(), zone_col.b(), if is_sel || hovered { 185 } else { 115 }));
        p.circle_stroke(
            pos,
            node_r,
            egui::Stroke::new(if is_sel || is_here { 2.0 } else { 1.1 }, if is_sel || is_here { GOLD_HI } else { zone_col }),
        );
        p.text(
            pos,
            egui::Align2::CENTER_CENTER,
            if m.is_main_city { "城" } else if m.is_pvp { "战" } else { "安" },
            egui::FontId::proportional(9.5),
            egui::Color32::from_rgb(248, 244, 230),
        );

        // Name plaque directly beneath medallion
        let label_pos = pos + egui::vec2(0.0, node_r + 9.5);
        let tag_r = egui::Rect::from_center_size(label_pos, egui::vec2(64.0, 15.0));
        p.rect_filled(tag_r, 3.0, egui::Color32::from_rgba_unmultiplied(11, 16, 26, if is_sel { 228 } else { 186 }));
        if is_sel {
            p.rect_stroke(tag_r, 3.0, egui::Stroke::new(0.8, GOLD_HI.linear_multiply(0.8)), egui::StrokeKind::Inside);
        }
        p.text(
            label_pos,
            egui::Align2::CENTER_CENTER,
            &m.name,
            egui::FontId::proportional(10.0),
            if is_here || is_sel { GOLD_HI } else { TEXT_PRIMARY },
        );

        if resp.double_clicked() {
            clicked_out = Some((m.id.clone(), true));
        } else if resp.clicked() {
            clicked_out = Some((m.id.clone(), false));
        }
        resp.on_hover_text(format!(
            "{} [{}]\n{} · 单击查看详情，双击即刻传送",
            m.name,
            m.id,
            if m.is_pvp { "赤域开放 PVP 可争夺领地" } else { "青域安全灵境" }
        ));
    }

    p.rect_stroke(rect, 8.0, egui::Stroke::new(1.1, BORDER_GOLD.linear_multiply(0.75)), egui::StrokeKind::Inside);
    clicked_out
}
