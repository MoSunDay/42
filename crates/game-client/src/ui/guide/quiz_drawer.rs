//! Guofeng "原理锦囊 · 反事实理解小测" interactive drawer rendered in pure Rust `egui 0.36`.
//! Displays grounded chapter principle comparison tables and interactive counterfactual quizzes
//! with millisecond latency capture, cinnabar wrong-answer explanations, and jade pass seals.

use game_data::{GameData, QuizCardSpec};
use shared_proto::{ClientMsg, GuideClientMsg};

use crate::catalog::AssetCatalog;
use crate::ui::ui_skin::{
    paint_inline_emblem, paint_skinned_divider, skinned_button, UiSkinCache,
};
use crate::ui::ui_theme::{
    BORDER_GOLD, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

use super::{
    active_step_spec, build_ack_tip_msg, resolve_principle_card, GuideClientState,
};

/// Build a `SubmitGuideQuiz` wire message carrying selected option & millisecond answer latency.
pub fn build_submit_quiz_msg(
    state: &GuideClientState,
    step_id: &str,
    quiz_id: &str,
    option_idx: u8,
) -> ClientMsg {
    let latency_ms = (state.quiz_elapsed_secs.max(0.05) * 1_000.0).round() as u64;
    ClientMsg::Guide(GuideClientMsg::SubmitGuideQuiz {
        step_id: step_id.to_string(),
        quiz_id: quiz_id.to_string(),
        option_idx,
        latency_ms,
    })
}

/// Render the Guofeng Principle & Counterfactual Quiz Drawer whenever `principle_drawer_open`
/// or `quiz_modal_open` is active. Returns `true` if drawn this frame.
pub fn show_guide_quiz_drawer(
    ctx: &egui::Context,
    state: &mut GuideClientState,
    game_data: &GameData,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
) -> bool {
    if !state.quiz_modal_open && !state.principle_drawer_open {
        return false;
    }
    let Some(snap) = state.snapshot.clone() else {
        return false;
    };
    let Some(step) = active_step_spec(game_data, &snap) else {
        return false;
    };

    let card_opt = resolve_principle_card(game_data, &step.id);
    let mut still_open = state.quiz_modal_open || state.principle_drawer_open;
    let title = if step.quiz_card.is_some() {
        format!("青莲锦囊 · 原理对照与理解小测 ({})", step.title)
    } else {
        format!("青莲锦囊 · 底层机制速查 ({})", step.title)
    };

    egui::Window::new(title)
        .id(egui::Id::new("xm_xianguide_quiz_drawer"))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .collapsible(false)
        .resizable(false)
        .default_width(540.0)
        .open(&mut still_open)
        .show(ctx, |ui| {
            ui.set_width(520.0);
            // 1. Grounded Principle Comparison Card
            if let Some(card) = &card_opt {
                ui.horizontal(|ui| {
                    paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 16.0);
                    ui.label(
                        egui::RichText::new(&card.headline_zh)
                            .size(14.0)
                            .strong()
                            .color(GOLD_HI),
                    );
                });
                ui.add_space(4.0);
                egui::Frame::NONE
                    .fill(egui::Color32::from_rgba_unmultiplied(16, 26, 34, 215))
                    .stroke(egui::Stroke::new(1.0, BORDER_GOLD))
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        for row in &card.rows {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    egui::RichText::new(format!("【{}】", row.label_zh))
                                        .size(12.0)
                                        .strong()
                                        .color(if row.highlight { GOLD_HI } else { JADE_HI }),
                                );
                                ui.label(
                                    egui::RichText::new(&row.value_zh)
                                        .size(12.0)
                                        .color(TEXT_PRIMARY),
                                );
                            });
                            ui.add_space(2.0);
                        }
                    });
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(format!("核心口诀：{}", card.takeaway_zh))
                        .size(12.0)
                        .color(SAFE_HI),
                );
            } else {
                ui.label(
                    egui::RichText::new(&step.why_it_matters_zh)
                        .size(12.0)
                        .color(TEXT_PRIMARY),
                );
            }

            // 2. Interactive Counterfactual Comprehension Quiz (when step declares quiz_card)
            if let Some(quiz) = &step.quiz_card {
                ui.add_space(6.0);
                paint_skinned_divider(ui, skin, catalog, 512.0);
                ui.add_space(6.0);
                render_counterfactual_quiz_section(
                    ui,
                    state,
                    &step.id,
                    quiz,
                    catalog,
                    skin,
                    outbound,
                );
            } else {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if step.id == "ch3_05_enlightenment_and_burn" {
                        if ui.button("已读懂装备燃烧 (+10%) 与续燃灵药 ✓").clicked() {
                            outbound.push(build_ack_tip_msg(
                                state,
                                "ch3_05_enlightenment_and_burn:burn_rules",
                            ));
                        }
                        if ui.button("已体验交易行 3D 试穿 ✓").clicked() {
                            outbound.push(build_ack_tip_msg(
                                state,
                                "ch3_05_enlightenment_and_burn:market_tryon",
                            ));
                        }
                    } else if ui.button("合上锦囊，返回操作").clicked() {
                        state.principle_drawer_open = false;
                        state.quiz_modal_open = false;
                    }
                });
            }
        });

    if !still_open {
        state.principle_drawer_open = false;
        state.quiz_modal_open = false;
    }
    true
}

fn render_counterfactual_quiz_section(
    ui: &mut egui::Ui,
    state: &mut GuideClientState,
    step_id: &str,
    quiz: &QuizCardSpec,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
) {
    ui.label(
        egui::RichText::new("反事实机制校验（答错可即时看解析重试，绝不毁装）")
            .size(12.5)
            .strong()
            .color(GOLD_HI),
    );
    ui.add_space(3.0);
    ui.label(
        egui::RichText::new(format!("问题：{}", quiz.question_zh))
            .size(12.5)
            .color(TEXT_PRIMARY),
    );
    ui.label(
        egui::RichText::new(format!("反事实追问：{}", quiz.counterfactual_prompt_zh))
            .size(11.5)
            .color(JADE_HI),
    );
    ui.add_space(5.0);

    for (idx, opt_text) in quiz.options_zh.iter().enumerate() {
        let opt_u8 = idx as u8;
        let selected = state.selected_quiz_option == Some(opt_u8);
        let prefix = match idx {
            0 => "A.",
            1 => "B.",
            2 => "C.",
            _ => "D.",
        };
        let btn_col = if selected { GOLD_HI } else { TEXT_PRIMARY };
        let frame_stroke = if selected { GOLD_HI } else { BORDER_GOLD };
        egui::Frame::NONE
            .fill(if selected {
                egui::Color32::from_rgba_unmultiplied(36, 54, 62, 230)
            } else {
                egui::Color32::from_rgba_unmultiplied(18, 26, 34, 180)
            })
            .stroke(egui::Stroke::new(if selected { 1.6 } else { 1.0 }, frame_stroke))
            .corner_radius(5.0)
            .inner_margin(egui::Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.set_width(496.0);
                if ui
                    .selectable_label(
                        selected,
                        egui::RichText::new(format!("{prefix} {opt_text}"))
                            .size(12.0)
                            .color(btn_col),
                    )
                    .clicked()
                {
                    state.selected_quiz_option = Some(opt_u8);
                }
            });
        ui.add_space(3.0);
    }

    // Wrong-answer cinnabar解析 vs Correct-answer jade verification seal
    if let Some((correct, explanation)) = &state.last_quiz_feedback {
        ui.add_space(4.0);
        let (stroke_col, badge_txt, badge_col) = if *correct {
            (JADE_HI, "「青玉印章 · 理解校验通过 ✓」", JADE_HI)
        } else {
            (PVP_HI, "「误区警示 · 请阅读正确因果后重试」", PVP_HI)
        };
        egui::Frame::NONE
            .fill(egui::Color32::from_rgba_unmultiplied(20, 24, 30, 230))
            .stroke(egui::Stroke::new(1.5, stroke_col))
            .corner_radius(5.0)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.label(egui::RichText::new(badge_txt).size(12.5).strong().color(badge_col));
                ui.label(egui::RichText::new(explanation).size(11.5).color(TEXT_PRIMARY));
            });
    }

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let can_submit = state.selected_quiz_option.is_some();
        let submit = skinned_button(
            ui,
            skin,
            catalog,
            "ui_btn_cta_gold_9slice",
            Some("ui_btn_cta_gold_hover_9slice"),
            Some("ui_emblem_lotus"),
            "提交校验答案",
            egui::vec2(148.0, 28.0),
            if can_submit { GOLD_HI } else { TEXT_SECONDARY },
            12.0,
            can_submit,
        );
        if can_submit && submit.clicked() {
            if let Some(opt_idx) = state.selected_quiz_option {
                outbound.push(build_submit_quiz_msg(state, step_id, &quiz.quiz_id, opt_idx));
            }
        }
        if state.last_quiz_feedback.as_ref().is_some_and(|(ok, _)| *ok)
            && ui.button("继续下一步").clicked()
        {
            state.quiz_modal_open = false;
            state.principle_drawer_open = false;
        }
    });
}
