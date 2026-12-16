//! Guofeng Micro-Gauges for Summoned Beast Growth & Speed Decisions:
//! - 3-Factor Tiangan Rating Breakdown Bar (`天资 + 技能数 + 技能等级` + `戊/丁/丙/乙/甲` anchor ticks)
//! - Continuous Aptitude Mercury-Jade Track (`[min .. max]` + top 20% luminous band + percentile)
//! - Hero-Pet Speed Tuning Safety Bar (`龟速 / 乱敏警戒 / 黄金配速 / 极速先手`)

use game_data::{Grade, PetRatingFormulaConfig};
use shared_proto::PetRatingBreakdown;

use crate::ui::typography::{font_body, rich_caption, rich_numeric_in};
use crate::ui::ui_theme::{
    grade_color, BORDER_GOLD, BORDER_SUBTLE, GOLD_HI, JADE_HI, SAFE_HI, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

/// Immutable descriptor for rendering the 3-factor Tiangan rating breakdown gauge.
#[derive(Debug, Clone, Copy)]
pub struct RatingGaugeSpec<'a> {
    pub breakdown: &'a PetRatingBreakdown,
    pub grade: Grade,
    pub next_grade: Option<Grade>,
    pub points_to_next: u16,
    pub formula: &'a PetRatingFormulaConfig,
}

/// Paint a layered 3-factor Tiangan rating stacked jade bar with grade milestone ticks.
pub fn paint_rating_breakdown_gauge(
    ui: &mut egui::Ui,
    width: f32,
    spec: RatingGaugeSpec<'_>,
) -> egui::Response {
    let bd = spec.breakdown;
    let max_score = 300.0_f32;
    let col_apt = JADE_HI;
    let col_cnt = egui::Color32::from_rgb(176, 132, 248);
    let col_tier = GOLD_HI;

    let mut frame_resp = None;
    let inner = ui.vertical(|ui| {
        ui.set_width(width);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!("{}品灵兽", spec.grade.zh_name()))
                    .size(11.5)
                    .strong()
                    .color(grade_color(spec.grade)),
            );
            ui.label(rich_numeric_in(ui.ctx(), format!("{} / 300", bd.total_score), 11.5, GOLD_HI));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(ng) = spec.next_grade {
                    ui.label(
                        rich_caption(format!("距{}品差 {} 分", ng.zh_name(), spec.points_to_next))
                            .size(10.0)
                            .color(grade_color(ng)),
                    );
                } else {
                    ui.label(rich_caption("已臻甲品巅峰").size(10.0).color(GOLD_HI));
                }
            });
        });

        ui.add_space(3.0);
        let bar_h = 12.0;
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, bar_h + 13.0), egui::Sense::hover());
        let p = ui.painter();
        let track = egui::Rect::from_min_size(rect.min, egui::vec2(width, bar_h));
        p.rect_filled(track, 5.0, egui::Color32::from_rgba_unmultiplied(12, 20, 32, 220));

        let w_apt = (bd.aptitude_score as f32 / max_score).clamp(0.0, 1.0) * width;
        let w_cnt = (bd.skill_count_score as f32 / max_score).clamp(0.0, 1.0) * width;
        let w_tier = (bd.skill_tier_score as f32 / max_score).clamp(0.0, 1.0) * width;

        let mut cur_x = track.min.x;
        for &(seg_w, seg_col) in &[(w_apt, col_apt), (w_cnt, col_cnt), (w_tier, col_tier)] {
            let clamped = seg_w.min((track.max.x - cur_x).max(0.0));
            if clamped > 0.8 {
                let seg_r = egui::Rect::from_min_max(
                    egui::pos2(cur_x, track.min.y + 1.0),
                    egui::pos2(cur_x + clamped, track.max.y - 1.0),
                );
                p.rect_filled(seg_r, 3.0, seg_col.linear_multiply(0.90));
                let sheen = egui::Rect::from_min_max(
                    seg_r.min,
                    egui::pos2(seg_r.max.x, seg_r.min.y + 3.0),
                );
                p.rect_filled(sheen, 2.0, egui::Color32::from_rgba_unmultiplied(255, 252, 240, 56));
                cur_x += clamped;
            }
        }
        p.rect_stroke(track, 5.0, egui::Stroke::new(0.9, BORDER_GOLD.linear_multiply(0.65)), egui::StrokeKind::Inside);

        let ticks = [
            (spec.formula.threshold_ding, "丁", grade_color(Grade::Ding)),
            (spec.formula.threshold_bing, "丙", grade_color(Grade::Bing)),
            (spec.formula.threshold_yi, "乙", grade_color(Grade::Yi)),
            (spec.formula.threshold_jia, "甲", grade_color(Grade::Jia)),
        ];
        for (thr, lbl, col) in ticks {
            let x = track.min.x + (thr as f32 / max_score).clamp(0.0, 1.0) * width;
            p.line_segment(
                [egui::pos2(x, track.min.y), egui::pos2(x, track.max.y + 2.0)],
                egui::Stroke::new(1.0, col.linear_multiply(0.85)),
            );
            p.text(
                egui::pos2(x, track.max.y + 7.5),
                egui::Align2::CENTER_CENTER,
                lbl,
                font_body(8.8),
                col.linear_multiply(0.90),
            );
        }

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (lbl, val, col) in [
                ("天资", bd.aptitude_score, col_apt),
                ("技数", bd.skill_count_score, col_cnt),
                ("技阶", bd.skill_tier_score, col_tier),
            ] {
                ui.label(
                    egui::RichText::new(format!("[{lbl} {val}]"))
                        .font(super::font_numeric_in(ui.ctx(), 9.5))
                        .color(col),
                );
            }
        });
        frame_resp = Some(resp);
    });

    let resp = frame_resp.unwrap_or(inner.response);
    resp.on_hover_text(format!(
        "三因子天干评分构成：\n· 天资分：{}（上限 100）\n· 技能数分：{}（上限 90）\n· 技能等级分：{}（上限 110）\n· 综合总分：{} / 300（丁75 / 丙120 / 乙165 / 甲235）",
        bd.aptitude_score, bd.skill_count_score, bd.skill_tier_score, bd.total_score
    ))
}

/// Paint continuous aptitude mercury-jade meter showing `[min..max]`, elite zone & percentile.
pub fn paint_aptitude_range_meter(
    ui: &mut egui::Ui,
    width: f32,
    aptitude: u16,
    range: (u16, u16),
    grade: Grade,
) -> egui::Response {
    let lo = range.0.min(aptitude);
    let hi = range.1.max(aptitude).max(lo + 1);
    let frac = ((aptitude - lo) as f32 / (hi - lo) as f32).clamp(0.0, 1.0);
    let pct = (frac * 100.0).round() as u32;
    let top_tag = if pct >= 85 {
        ("极品天资", GOLD_HI)
    } else if pct >= 60 {
        ("上乘灵脉", JADE_HI)
    } else {
        ("可洗炼进阶", TEXT_SECONDARY)
    };

    ui.vertical(|ui| {
        ui.set_width(width);
        ui.horizontal(|ui| {
            ui.label(rich_caption("连续天资").size(10.5));
            ui.label(rich_numeric_in(ui.ctx(), format!("{aptitude}"), 11.5, grade_color(grade)));
            ui.label(rich_caption(format!("[{lo}~{hi}]")).size(9.5));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new(format!("{} · {}%", top_tag.0, pct)).size(9.8).color(top_tag.1));
            });
        });
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 10.0), egui::Sense::hover());
        let p = ui.painter();
        let track = egui::Rect::from_min_size(rect.min + egui::vec2(0.0, 2.0), egui::vec2(width, 6.0));
        p.rect_filled(track, 3.0, egui::Color32::from_rgba_unmultiplied(14, 24, 38, 220));
        let elite = egui::Rect::from_min_max(
            egui::pos2(track.min.x + width * 0.80, track.min.y),
            track.max,
        );
        p.rect_filled(elite, 2.0, egui::Color32::from_rgba_unmultiplied(246, 200, 92, 46));
        let fill = egui::Rect::from_min_max(
            track.min,
            egui::pos2(track.min.x + width * frac, track.max.y),
        );
        p.rect_filled(fill, 3.0, grade_color(grade));
        p.rect_stroke(track, 3.0, egui::Stroke::new(0.7, BORDER_SUBTLE), egui::StrokeKind::Inside);

        let cx = track.min.x + width * frac;
        let cy = track.center().y;
        let d = 4.6;
        let diamond = vec![
            egui::pos2(cx, cy - d),
            egui::pos2(cx + d, cy),
            egui::pos2(cx, cy + d),
            egui::pos2(cx - d, cy),
        ];
        p.add(egui::Shape::convex_polygon(diamond, GOLD_HI, egui::Stroke::new(0.8, TEXT_PRIMARY)));
        resp
    })
    .inner
}

/// Paint Hero-Pet Speed Tuning Safety Gauge centered on hero speed (`diff = 0`).
pub fn paint_speed_tuning_gauge(
    ui: &mut egui::Ui,
    width: f32,
    pet_spd: u32,
    hero_spd: u32,
) -> egui::Response {
    let diff = pet_spd as i32 - hero_spd as i32;
    let (verdict, v_col) = super::speed_tuning_verdict(diff);
    let sign = if diff >= 0 { "+" } else { "" };

    ui.vertical(|ui| {
        ui.set_width(width);
        ui.horizontal(|ui| {
            ui.label(rich_caption("人宠配速").size(10.5));
            ui.label(rich_numeric_in(ui.ctx(), format!("速 {pet_spd} ({sign}{diff})"), 10.5, v_col));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new(verdict).size(10.0).strong().color(v_col));
            });
        });

        let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 16.0), egui::Sense::hover());
        let p = ui.painter();
        let bar = egui::Rect::from_min_size(rect.min + egui::vec2(0.0, 2.0), egui::vec2(width, 7.0));
        let to_x = |d: f32| bar.min.x + ((d + 160.0) / 320.0).clamp(0.0, 1.0) * width;
        let zones: &[(f32, f32, egui::Color32)] = &[
            (-160.0, -80.0, egui::Color32::from_rgba_unmultiplied(156, 112, 214, 128)),
            (-80.0, -15.0, egui::Color32::from_rgba_unmultiplied(72, 92, 118, 128)),
            (-15.0, 15.0, egui::Color32::from_rgba_unmultiplied(238, 112, 64, 155)),
            (15.0, 80.0, egui::Color32::from_rgba_unmultiplied(54, 198, 156, 148)),
            (80.0, 160.0, egui::Color32::from_rgba_unmultiplied(78, 178, 236, 148)),
        ];
        for &(a, b, col) in zones {
            let zr = egui::Rect::from_min_max(egui::pos2(to_x(a), bar.min.y), egui::pos2(to_x(b), bar.max.y));
            p.rect_filled(zr, 1.0, col);
        }
        p.rect_stroke(bar, 3.0, egui::Stroke::new(0.8, BORDER_GOLD.linear_multiply(0.55)), egui::StrokeKind::Inside);

        let mid_x = to_x(0.0);
        p.line_segment(
            [egui::pos2(mid_x, bar.min.y - 2.0), egui::pos2(mid_x, bar.max.y + 3.0)],
            egui::Stroke::new(1.2, GOLD_HI),
        );

        let px = to_x(diff as f32);
        p.circle_filled(egui::pos2(px, bar.center().y), 4.0, v_col);
        p.circle_stroke(egui::pos2(px, bar.center().y), 5.0, egui::Stroke::new(0.9, TEXT_PRIMARY));

        for &(val, lbl, col) in &[(-120.0, "龟速", TEXT_SECONDARY), (0.0, "人速", GOLD_HI), (50.0, "配速", SAFE_HI)] {
            p.text(
                egui::pos2(to_x(val), bar.max.y + 5.5),
                egui::Align2::CENTER_CENTER,
                lbl,
                font_body(8.2),
                col,
            );
        }
        resp.on_hover_text(format!(
            "当前灵兽速度 {} vs 主角速度 {}（差值 {sign}{diff}）\n· +15~+80：黄金配速区（稳定先手喂药/解封防乱敏）\n· -15~+15：乱敏警戒区（同回合先后手易波动）\n· <=-80：龟速守尸区（尾速拉人/压尸）",
            pet_spd, hero_spd
        ))
    })
    .inner
}
