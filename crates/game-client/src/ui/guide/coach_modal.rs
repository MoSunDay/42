//! Pure-Rust `egui 0.36` graduation AI Coach replay modal (`XianArena Coach`):
//! Vector win-probability polyline across turns, color-coded decision grades (`Optimal` jade,
//! `Good` pale-jade, `Mistake` amber-gold, `Blunder` cinnabar), clickable turn inspection, and
//! one-click chapter review jump (`ReplayGuideChapter`).

use shared_proto::{
    ClientMsg, GuideBattleCoachSummary, GuideClientMsg, GuideCoachTurnSummary,
    WireGuideDecisionGrade,
};

use crate::catalog::AssetCatalog;
use crate::ui::ui_skin::{paint_inline_emblem, paint_skinned_divider, skinned_button, UiSkinCache};
use crate::ui::ui_theme::{
    BORDER_GOLD, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

use super::GuideClientState;

/// Pure color & Chinese badge mapping for each `WireGuideDecisionGrade`.
pub fn coach_grade_style(grade: WireGuideDecisionGrade) -> (egui::Color32, &'static str) {
    match grade {
        WireGuideDecisionGrade::Optimal => (JADE_HI, "妙手 · 最优"),
        WireGuideDecisionGrade::Good => (SAFE_HI, "稳健 · 良好"),
        WireGuideDecisionGrade::Mistake => (GOLD_HI, "缓手 · 偏误"),
        WireGuideDecisionGrade::Blunder => (PVP_HI, "失着 · 漏招"),
    }
}

/// Pure heuristic mapping a turn's Chinese attribution back to the most relevant guide chapter.
pub fn infer_review_chapter_for_turn(turn: &GuideCoachTurnSummary) -> (&'static str, &'static str) {
    let text = format!("{} {} {}", turn.player_action_zh, turn.oracle_action_zh, turn.attribution_zh);
    if text.contains("法器") || text.contains("丹药") || text.contains("抗药") {
        ("ch5", "第 5 章 · 仙器玄丹")
    } else if text.contains("灵兽") || text.contains("召唤") || text.contains("配速") {
        ("ch4", "第 4 章 · 万灵归心")
    } else if text.contains("阵法") || text.contains("标记") || text.contains("集火") {
        ("ch6", "第 6 章 · 结阵问道")
    } else if text.contains("战意") {
        ("ch5", "第 5 章 · 仙器玄丹")
    } else if text.contains("宝石") || text.contains("点化") || text.contains("装备") {
        ("ch3", "第 3 章 · 神兵百炼")
    } else {
        ("ch1", "第 1 章 · 初入仙途")
    }
}

/// Render the XianArena AI Coach graduation replay modal when `state.coach_modal_open` is active.
pub fn show_guide_coach_modal(
    ctx: &egui::Context,
    state: &mut GuideClientState,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
) -> bool {
    if !state.coach_modal_open {
        return false;
    }
    let Some(summary) = state.last_coach_summary.clone() else {
        return false;
    };

    let mut open = state.coach_modal_open;
    let mut replay_req: Option<String> = None;

    egui::Window::new("XianArena AI 教练复盘 · 5v5 毕业演武战报")
        .id(egui::Id::new("xm_xianguide_coach_modal"))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .collapsible(false)
        .resizable(false)
        .default_width(640.0)
        .open(&mut open)
        .show(ctx, |ui| {
            ui.set_width(616.0);
            // Header metrics bar
            ui.horizontal(|ui| {
                paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 18.0);
                let result_txt = if summary.won { "演武告捷" } else { "惜败复盘" };
                let result_col = if summary.won { JADE_HI } else { PVP_HI };
                ui.label(egui::RichText::new(result_txt).size(15.0).strong().color(result_col));
                ui.label(
                    egui::RichText::new(format!(
                        "决策契合度 {:.1}%  |  失着 {} 回合  |  共 {} 回合",
                        summary.overall_accuracy_bps as f32 / 100.0,
                        summary.blunder_count,
                        summary.turns.len()
                    ))
                    .size(12.0)
                    .color(GOLD_HI),
                );
            });
            ui.label(
                egui::RichText::new(&summary.summary_zh)
                    .size(12.0)
                    .color(TEXT_PRIMARY),
            );
            ui.add_space(6.0);

            // Vector win-probability curve chart
            paint_win_prob_chart(ui, &summary, &mut state.selected_coach_turn_idx);
            ui.add_space(6.0);

            // Clickable turn selector strip
            if !summary.turns.is_empty() {
                if state.selected_coach_turn_idx >= summary.turns.len() {
                    state.selected_coach_turn_idx = 0;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new("回合切换：").size(11.5).color(TEXT_SECONDARY));
                    for (idx, t) in summary.turns.iter().enumerate() {
                        let (col, _) = coach_grade_style(t.grade);
                        let sel = idx == state.selected_coach_turn_idx;
                        let lbl = egui::RichText::new(format!("第{}回合", t.turn))
                            .size(11.0)
                            .color(if sel { GOLD_HI } else { col });
                        if ui.selectable_label(sel, lbl).clicked() {
                            state.selected_coach_turn_idx = idx;
                        }
                    }
                });

                ui.add_space(4.0);
                paint_skinned_divider(ui, skin, catalog, 608.0);
                ui.add_space(4.0);

                // Selected turn attribution & recommendation detail card
                let t = &summary.turns[state.selected_coach_turn_idx];
                let (grade_col, grade_lbl) = coach_grade_style(t.grade);
                let (chap_id, chap_label) = infer_review_chapter_for_turn(t);

                egui::Frame::NONE
                    .fill(egui::Color32::from_rgba_unmultiplied(16, 24, 32, 224))
                    .stroke(egui::Stroke::new(1.2, BORDER_GOLD))
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("第 {} 回合 · {grade_lbl}", t.turn))
                                    .size(13.0)
                                    .strong()
                                    .color(grade_col),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "胜率 {:.1}% -> {:.1}% (ΔV {:+.1}%)",
                                    t.win_prob_before_bps as f32 / 100.0,
                                    t.win_prob_after_bps as f32 / 100.0,
                                    t.regret_delta_bps as f32 / 100.0
                                ))
                                .size(11.5)
                                .color(TEXT_SECONDARY),
                            );
                        });
                        ui.add_space(3.0);
                        ui.label(
                            egui::RichText::new(format!("当时决策：{}", t.player_action_zh))
                                .size(12.0)
                                .color(TEXT_PRIMARY),
                        );
                        ui.label(
                            egui::RichText::new(format!("教练推荐：{}", t.oracle_action_zh))
                                .size(12.0)
                                .color(JADE_HI),
                        );
                        ui.label(
                            egui::RichText::new(format!("机制归因：{}", t.attribution_zh))
                                .size(11.5)
                                .color(GOLD_HI),
                        );
                        ui.add_space(6.0);
                        let rev = skinned_button(
                            ui,
                            skin,
                            catalog,
                            "ui_btn_jade_9slice",
                            None,
                            Some("ui_emblem_lotus"),
                            format!("重温对应章节：{chap_label}").as_str(),
                            egui::vec2(228.0, 26.0),
                            JADE_HI,
                            11.5,
                            true,
                        );
                        if rev.clicked() {
                            replay_req = Some(chap_id.to_string());
                        }
                    });
            }
        });

    if let Some(chapter_id) = replay_req {
        outbound.push(ClientMsg::Guide(GuideClientMsg::ReplayGuideChapter {
            chapter_id,
        }));
        open = false;
    }
    state.coach_modal_open = open;
    true
}

fn paint_win_prob_chart(
    ui: &mut egui::Ui,
    summary: &GuideBattleCoachSummary,
    selected_idx: &mut usize,
) {
    let desired = egui::vec2(604.0, 150.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, 6.0, egui::Color32::from_rgba_unmultiplied(12, 20, 28, 230));
    painter.rect_stroke(
        rect,
        6.0,
        egui::Stroke::new(1.0, BORDER_GOLD),
        egui::StrokeKind::Inside,
    );

    let plot = rect.shrink2(egui::vec2(38.0, 18.0));
    // Horizontal reference grid lines (25%, 50%, 75%)
    for (pct, label) in [(0.25f32, "25%"), (0.50, "50%"), (0.75, "75%")] {
        let y = plot.bottom() - pct * plot.height();
        let stroke = egui::Stroke::new(
            if (pct - 0.50).abs() < 0.01 { 1.2 } else { 0.7 },
            egui::Color32::from_rgba_unmultiplied(140, 165, 180, 75),
        );
        painter.line_segment([egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)], stroke);
        painter.text(
            egui::pos2(rect.left() + 6.0, y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(10.0),
            TEXT_SECONDARY,
        );
    }

    let n = summary.turns.len();
    if n == 0 {
        return;
    }

    let mut pts = Vec::with_capacity(n);
    for (i, t) in summary.turns.iter().enumerate() {
        let x_frac = if n == 1 {
            0.5
        } else {
            i as f32 / (n - 1) as f32
        };
        let y_frac = (t.win_prob_after_bps as f32 / 10_000.0).clamp(0.0, 1.0);
        pts.push(egui::pos2(
            plot.left() + x_frac * plot.width(),
            plot.bottom() - y_frac * plot.height(),
        ));
    }

    if pts.len() >= 2 {
        painter.add(egui::Shape::line(
            pts.clone(),
            egui::Stroke::new(2.2, JADE_HI),
        ));
    }

    // Click detection on nearest plotted turn node
    if resp.clicked() {
        if let Some(pointer) = resp.interact_pointer_pos() {
            if let Some((best_idx, _)) = pts
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    a.distance_sq(pointer)
                        .partial_cmp(&b.distance_sq(pointer))
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
            {
                *selected_idx = best_idx;
            }
        }
    }

    for (i, (pt, t)) in pts.iter().zip(summary.turns.iter()).enumerate() {
        let (col, _) = coach_grade_style(t.grade);
        let is_sel = i == *selected_idx;
        if is_sel {
            painter.circle_stroke(*pt, 7.5, egui::Stroke::new(1.8, GOLD_HI));
        }
        painter.circle_filled(*pt, if is_sel { 5.0 } else { 4.0 }, col);
    }
}
