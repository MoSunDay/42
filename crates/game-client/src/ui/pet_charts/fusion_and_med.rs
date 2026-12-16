//! Guofeng Pet Fusion Odds / Aptitude Distribution Chart, Icon-Backed Skill Pool Matrix,
//! and Battle Medicine Resistance Step-Decay Bar Chart (`100% -> 100% -> 75% -> 50% -> 25% -> 0%`).

use game_data::{Grade, PetSkillTier};

use crate::ui::typography::{font_body, rich_caption, rich_heading_in, rich_numeric_in};
use crate::ui::ui_pet_subtabs::skill_tier_color;
use crate::ui::ui_theme::{
    grade_color, BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI, GOLD_HI, JADE_HI,
    PVP_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

/// Immutable inputs for rendering the Fusion 65/35 Lineage & Aptitude Range distribution chart.
#[derive(Debug, Clone)]
pub struct FusionOddsSpec<'a> {
    pub main_name: &'a str,
    pub sub_name: &'a str,
    pub main_apt: u16,
    pub sub_apt: u16,
    pub main_chance_pct: u8,
    pub sub_chance_pct: u8,
    pub aptitude_min: u16,
    pub aptitude_max: u16,
    pub min_grade: Grade,
    pub max_grade: Grade,
}

/// One candidate skill entry inside the Fusion Skill Pool matrix.
#[derive(Debug, Clone)]
pub struct FusionSkillChip {
    pub skill_id: String,
    pub name: String,
    pub tier: PetSkillTier,
    pub is_overlapping: bool,
    pub description: String,
}

/// Paint dual-arc 65%/35% archetype inheritance bar + aptitude triangular expectation distribution band.
pub fn paint_fusion_odds_chart(ui: &mut egui::Ui, width: f32, spec: &FusionOddsSpec<'_>) {
    ui.vertical(|ui| {
        ui.set_width(width);
        ui.horizontal(|ui| {
            ui.label(rich_caption("造型继承概率").size(10.5));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "预期品阶：{} ~ {}",
                        spec.min_grade.zh_title(),
                        spec.max_grade.zh_title()
                    ))
                    .size(10.5)
                    .strong()
                    .color(grade_color(spec.max_grade)),
                );
            });
        });

        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 18.0), egui::Sense::hover());
        let p = ui.painter();
        let split_x = rect.min.x + width * (spec.main_chance_pct as f32 / 100.0).clamp(0.15, 0.85);
        let left_r = egui::Rect::from_min_max(rect.min, egui::pos2(split_x - 1.0, rect.max.y));
        let right_r = egui::Rect::from_min_max(egui::pos2(split_x + 1.0, rect.min.y), rect.max);

        p.rect_filled(left_r, 4.0, egui::Color32::from_rgba_unmultiplied(168, 122, 42, 205));
        p.rect_filled(right_r, 4.0, egui::Color32::from_rgba_unmultiplied(40, 128, 120, 205));
        p.rect_stroke(rect, 4.0, egui::Stroke::new(0.9, BORDER_GOLD.linear_multiply(0.7)), egui::StrokeKind::Inside);

        p.text(
            left_r.center(),
            egui::Align2::CENTER_CENTER,
            format!("主·{} {}%", spec.main_name, spec.main_chance_pct),
            font_body(10.0),
            GOLD_HI,
        );
        p.text(
            right_r.center(),
            egui::Align2::CENTER_CENTER,
            format!("副·{} {}%", spec.sub_name, spec.sub_chance_pct),
            font_body(10.0),
            JADE_HI,
        );

        ui.add_space(6.0);
        let mean_apt = ((spec.main_apt as f32 + spec.sub_apt as f32) * 0.5).round() as u16;
        ui.horizontal(|ui| {
            ui.label(rich_caption("合宠资质期望带").size(10.5));
            ui.label(rich_numeric_in(
                ui.ctx(),
                format!("[{} ~ {}]", spec.aptitude_min, spec.aptitude_max),
                11.0,
                GOLD_HI,
            ));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(rich_caption(format!("均值基准 {mean_apt}（-8% ~ +12%）")).size(9.5));
            });
        });

        let (ar, _) = ui.allocate_exact_size(egui::vec2(width, 22.0), egui::Sense::hover());
        let p = ui.painter();
        let track = egui::Rect::from_min_size(ar.min + egui::vec2(0.0, 6.0), egui::vec2(width, 8.0));
        p.rect_filled(track, 4.0, egui::Color32::from_rgba_unmultiplied(12, 20, 32, 220));
        let to_x = |v: u16| track.min.x + ((v as f32 - 58.0) / (130.0 - 58.0)).clamp(0.0, 1.0) * width;

        let x_lo = to_x(spec.aptitude_min);
        let x_hi = to_x(spec.aptitude_max);
        let x_mid = to_x(mean_apt);
        let bell = vec![
            egui::pos2(x_lo, track.min.y),
            egui::pos2(x_mid, ar.min.y),
            egui::pos2(x_hi, track.min.y),
        ];
        p.add(egui::Shape::convex_polygon(
            bell,
            egui::Color32::from_rgba_unmultiplied(244, 198, 92, 68),
            egui::Stroke::new(0.9, GOLD_HI.linear_multiply(0.8)),
        ));
        let band = egui::Rect::from_min_max(egui::pos2(x_lo, track.min.y + 1.0), egui::pos2(x_hi, track.max.y - 1.0));
        p.rect_filled(band, 3.0, egui::Color32::from_rgba_unmultiplied(78, 212, 178, 200));
        p.rect_stroke(track, 4.0, egui::Stroke::new(0.8, BORDER_SUBTLE), egui::StrokeKind::Inside);

        for &(apt, col) in &[(spec.main_apt, GOLD_HI), (spec.sub_apt, JADE_HI)] {
            let mx = to_x(apt);
            p.circle_filled(egui::pos2(mx, track.center().y), 3.4, col);
        }
        p.text(
            egui::pos2(x_lo, track.max.y + 5.0),
            egui::Align2::CENTER_CENTER,
            format!("{}", spec.aptitude_min),
            super::font_numeric_in(ui.ctx(), 8.5),
            TEXT_SECONDARY,
        );
        p.text(
            egui::pos2(x_hi, track.max.y + 5.0),
            egui::Align2::CENTER_CENTER,
            format!("{}", spec.aptitude_max),
            super::font_numeric_in(ui.ctx(), 8.5),
            GOLD_HI,
        );
    });
}

/// Paint icon-backed Fusion Candidate Skill Pool with overlap & special-skill highlight badges.
pub fn paint_fusion_skill_pool_grid<F>(
    ui: &mut egui::Ui,
    chips: &[FusionSkillChip],
    overlap_count: usize,
    mut skill_icon: F,
) where
    F: FnMut(&egui::Context, &str, u32) -> Option<egui::TextureId>,
{
    ui.horizontal(|ui| {
        ui.label(rich_heading_in(
            ui.ctx(),
            format!("候选技能池（{} 技 · 上限 9 技 / 2 特技）", chips.len()),
            11.5,
            GOLD_HI,
        ));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if overlap_count > 0 {
                ui.colored_label(EMBER_HI, format!("重叠族 {overlap_count} 项（高阶自动覆盖去重）"));
            } else {
                ui.colored_label(SAFE_HI, "零重叠 · 满池最大化");
            }
        });
    });
    ui.add_space(4.0);

    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(5.0, 5.0);
        for chip in chips {
            let tier_col = skill_tier_color(chip.tier);
            let stroke_col = if chip.is_overlapping { EMBER_HI } else { tier_col.linear_multiply(0.85) };
            let resp = egui::Frame::new()
                .fill(BG_CARD)
                .stroke(egui::Stroke::new(if chip.tier == PetSkillTier::Special { 1.3 } else { 0.9 }, stroke_col))
                .corner_radius(5.0)
                .inner_margin(egui::Margin::symmetric(5, 3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
                        if let Some(tid) = skill_icon(ui.ctx(), &chip.skill_id, 48) {
                            ui.painter().image(tid, ir, uv, egui::Color32::WHITE);
                        } else {
                            ui.painter().rect_filled(ir, 3.0, BG_INSET);
                            ui.painter().rect_stroke(ir, 3.0, egui::Stroke::new(0.8, tier_col), egui::StrokeKind::Inside);
                        }
                        ui.label(egui::RichText::new(&chip.name).size(10.5).color(tier_col));
                        if chip.is_overlapping {
                            ui.label(egui::RichText::new("去重").size(9.0).color(EMBER_HI));
                        }
                    });
                })
                .response;
            resp.on_hover_text(&chip.description);
        }
    });
}

/// Paint Battle Medicine Resistance Step-Decay Bar Chart (`100 / 100 / 75 / 50 / 25 / 0%`).
pub fn paint_medicine_resistance_chart(ui: &mut egui::Ui, width: f32, used_in_battle: Option<u8>) {
    egui::Frame::new()
        .fill(BG_INSET)
        .stroke(egui::Stroke::new(0.9, BORDER_GOLD.linear_multiply(0.45)))
        .corner_radius(7.0)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width((width - 20.0).max(200.0));
            ui.horizontal(|ui| {
                ui.label(rich_heading_in(ui.ctx(), "同回合阶梯药抗衰减曲线", 12.0, GOLD_HI));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let quota = used_in_battle
                        .map(|u| format!("本场已服 {u}/10 次"))
                        .unwrap_or_else(|| "单场上限 10 次 · 合理错峰喂药".into());
                    ui.label(rich_caption(quota).size(10.0));
                });
            });
            ui.add_space(5.0);

            let chart_w = (width - 24.0).max(180.0);
            let chart_h = 74.0;
            let (rect, _) = ui.allocate_exact_size(egui::vec2(chart_w, chart_h), egui::Sense::hover());
            let p = ui.painter();

            let steps: [(&str, f32, egui::Color32); 6] = [
                ("第1次", 1.00, SAFE_HI),
                ("第2次", 1.00, JADE_HI),
                ("第3次", 0.75, GOLD_HI),
                ("第4次", 0.50, egui::Color32::from_rgb(242, 162, 68)),
                ("第5次", 0.25, EMBER_HI),
                ("第6+次", 0.04, PVP_HI),
            ];
            let plot_top = rect.min.y + 12.0;
            let plot_bot = rect.max.y - 16.0;
            let plot_h = (plot_bot - plot_top).max(24.0);

            let y50 = plot_bot - plot_h * 0.5;
            p.line_segment(
                [egui::pos2(rect.min.x, y50), egui::pos2(rect.max.x, y50)],
                egui::Stroke::new(0.8, BORDER_SUBTLE.linear_multiply(0.65)),
            );
            p.line_segment(
                [egui::pos2(rect.min.x, plot_bot), egui::pos2(rect.max.x, plot_bot)],
                egui::Stroke::new(0.9, BORDER_GOLD.linear_multiply(0.5)),
            );

            let col_w = chart_w / steps.len() as f32;
            let bar_w = (col_w * 0.56).clamp(24.0, 56.0);
            for (i, &(lbl, ratio, col)) in steps.iter().enumerate() {
                let cx = rect.min.x + col_w * (i as f32 + 0.5);
                let bh = (plot_h * ratio).max(3.0);
                let br = egui::Rect::from_min_max(
                    egui::pos2(cx - bar_w * 0.5, plot_bot - bh),
                    egui::pos2(cx + bar_w * 0.5, plot_bot),
                );
                p.rect_filled(br, 3.5, col.linear_multiply(0.86));
                p.rect_stroke(br, 3.5, egui::Stroke::new(0.9, col), egui::StrokeKind::Inside);

                let pct_txt = if i == 5 { "0%".into() } else { format!("{}%", (ratio * 100.0) as u32) };
                p.text(
                    egui::pos2(cx, br.min.y - 7.0),
                    egui::Align2::CENTER_CENTER,
                    pct_txt,
                    super::font_numeric_in(ui.ctx(), 9.5),
                    if i == 5 { PVP_HI } else { TEXT_PRIMARY },
                );
                p.text(
                    egui::pos2(cx, plot_bot + 8.5),
                    egui::Align2::CENTER_CENTER,
                    lbl,
                    font_body(9.5),
                    TEXT_SECONDARY,
                );
            }
        });
}
