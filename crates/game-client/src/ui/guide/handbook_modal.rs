//! Pure-Rust `egui 0.36` "问道手册" 8-chapter × 28-step panorama modal:
//! Shows per-chapter completion progress, per-step 4-state status badges, one-click chapter
//! replay (`ReplayGuideChapter`), and mandatory 2-step veteran skip confirmation (`SkipNewbieGuide`).

use game_data::{GameData, GuideChapterSpec, GuideStepSpec};
use shared_proto::{
    ClientMsg, GuideClientMsg, GuideProgressSnapshot, WireGuideMode, WireGuideStepStatus,
};

use crate::catalog::AssetCatalog;
use crate::ui::ui_skin::{paint_inline_emblem, paint_skinned_divider, skinned_button, UiSkinCache};
use crate::ui::ui_theme::{
    BORDER_GOLD, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

use super::GuideClientState;

/// Pure summary entry for one chapter inside the 8-chapter handbook index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandbookChapterSummary {
    pub chapter_id: String,
    pub order: u32,
    pub title_zh: String,
    pub completed_steps: usize,
    pub total_steps: usize,
    pub is_completed: bool,
}

/// Pure function computing all 8 chapter completion summaries from `GameData` + snapshot.
pub fn compute_handbook_chapter_summaries(
    data: &GameData,
    snap: &GuideProgressSnapshot,
) -> Vec<HandbookChapterSummary> {
    data.newbie_guide
        .chapters
        .iter()
        .map(|chap: &GuideChapterSpec| {
            let steps: Vec<&GuideStepSpec> = data
                .newbie_guide
                .steps
                .iter()
                .filter(|s| s.chapter_id == chap.id)
                .collect();
            let completed = steps
                .iter()
                .filter(|s| snap.completed_steps.iter().any(|c| c == &s.id))
                .count();
            let total = steps.len();
            HandbookChapterSummary {
                chapter_id: chap.id.clone(),
                order: chap.order,
                title_zh: chap.title.clone(),
                completed_steps: completed,
                total_steps: total,
                is_completed: total > 0 && completed == total,
            }
        })
        .collect()
}

/// Pure resolver classifying a single guide step into one of the 4 authoritative wire statuses.
pub fn classify_step_status(
    step: &GuideStepSpec,
    snap: &GuideProgressSnapshot,
) -> WireGuideStepStatus {
    if snap.claimed_steps.iter().any(|id| id == &step.id) {
        WireGuideStepStatus::Claimed
    } else if snap.completed_steps.iter().any(|id| id == &step.id) {
        WireGuideStepStatus::CompletedUnclaimed
    } else if snap.current_step_id.as_deref() == Some(step.id.as_str())
        || step
            .prereq_step_ids
            .iter()
            .all(|pre| snap.completed_steps.iter().any(|c| c == pre))
    {
        WireGuideStepStatus::Unlocked
    } else {
        WireGuideStepStatus::Locked
    }
}

/// Pure wire message builders for handbook actions (unit-testable without clicking).
pub fn build_replay_chapter_msg(chapter_id: &str) -> ClientMsg {
    ClientMsg::Guide(GuideClientMsg::ReplayGuideChapter {
        chapter_id: chapter_id.to_string(),
    })
}

pub fn build_confirmed_skip_msg() -> ClientMsg {
    ClientMsg::Guide(GuideClientMsg::SkipNewbieGuide { confirmed: true })
}

/// Render the 8-chapter "问道手册" modal whenever `state.handbook_open` is `true`.
pub fn show_guide_handbook_modal(
    ctx: &egui::Context,
    state: &mut GuideClientState,
    game_data: &GameData,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
) -> bool {
    if !state.handbook_open {
        return false;
    }
    let Some(snap) = state.snapshot.clone() else {
        return false;
    };

    let summaries = compute_handbook_chapter_summaries(game_data, &snap);
    if summaries.is_empty() {
        return false;
    }
    if state.selected_handbook_chapter_idx >= summaries.len() {
        state.selected_handbook_chapter_idx = 0;
    }

    let mut open = state.handbook_open;
    let mut close_after_action = false;

    egui::Window::new("问道手册 · 青莲引路全 8 章目录")
        .id(egui::Id::new("xm_xianguide_handbook_modal"))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .collapsible(false)
        .resizable(false)
        .default_width(680.0)
        .open(&mut open)
        .show(ctx, |ui| {
            ui.set_width(656.0);
            // Top summary header
            ui.horizontal(|ui| {
                paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 18.0);
                ui.label(
                    egui::RichText::new(format!(
                        "总进度 {}/{} 步  |  状态：{}",
                        snap.completed_count,
                        snap.total_count,
                        mode_label_zh(snap.mode)
                    ))
                    .size(13.0)
                    .strong()
                    .color(GOLD_HI),
                );
            });
            ui.add_space(4.0);
            paint_skinned_divider(ui, skin, catalog, 648.0);
            ui.add_space(6.0);

            // Split layout: Left 8-chapter list | Right step status cards
            ui.columns(2, |cols| {
                cols[0].set_max_width(210.0);
                egui::ScrollArea::vertical()
                    .id_salt("xm_handbook_chapters")
                    .max_height(310.0)
                    .show(&mut cols[0], |ui| {
                        for (idx, chap) in summaries.iter().enumerate() {
                            let sel = idx == state.selected_handbook_chapter_idx;
                            let badge = if chap.is_completed {
                                "✓"
                            } else if chap.completed_steps > 0 {
                                "…"
                            } else {
                                "·"
                            };
                            let text = format!(
                                "{badge} 第{}章 {} ({}/{})",
                                chap.order, chap.title_zh, chap.completed_steps, chap.total_steps
                            );
                            let col = if sel {
                                GOLD_HI
                            } else if chap.is_completed {
                                JADE_HI
                            } else {
                                TEXT_PRIMARY
                            };
                            if ui
                                .selectable_label(sel, egui::RichText::new(text).size(11.5).color(col))
                                .clicked()
                            {
                                state.selected_handbook_chapter_idx = idx;
                            }
                        }
                    });

                let cur_chap = &summaries[state.selected_handbook_chapter_idx];
                let chap_steps: Vec<&GuideStepSpec> = game_data
                    .newbie_guide
                    .steps
                    .iter()
                    .filter(|s| s.chapter_id == cur_chap.chapter_id)
                    .collect();

                cols[1].horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "第 {} 章 · {}",
                            cur_chap.order, cur_chap.title_zh
                        ))
                        .size(13.5)
                        .strong()
                        .color(GOLD_HI),
                    );
                    let can_replay = cur_chap.completed_steps > 0
                        || matches!(snap.mode, WireGuideMode::Graduated | WireGuideMode::Skipped);
                    if can_replay {
                        let rep = skinned_button(
                            ui,
                            skin,
                            catalog,
                            "ui_btn_jade_9slice",
                            None,
                            None,
                            "一键重温本章",
                            egui::vec2(106.0, 24.0),
                            JADE_HI,
                            11.0,
                            true,
                        );
                        if rep.clicked() {
                            outbound.push(build_replay_chapter_msg(&cur_chap.chapter_id));
                            close_after_action = true;
                        }
                    }
                });
                cols[1].add_space(4.0);

                egui::ScrollArea::vertical()
                    .id_salt("xm_handbook_steps")
                    .max_height(280.0)
                    .show(&mut cols[1], |ui| {
                        for step in chap_steps {
                            let status = classify_step_status(step, &snap);
                            let (badge_txt, badge_col) = status_badge(status);
                            egui::Frame::NONE
                                .fill(egui::Color32::from_rgba_unmultiplied(16, 24, 32, 210))
                                .stroke(egui::Stroke::new(1.0, BORDER_GOLD))
                                .corner_radius(5.0)
                                .inner_margin(egui::Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.set_width(404.0);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(&step.title)
                                                .size(12.0)
                                                .strong()
                                                .color(TEXT_PRIMARY),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    egui::RichText::new(badge_txt)
                                                        .size(11.0)
                                                        .color(badge_col),
                                                );
                                                if status == WireGuideStepStatus::CompletedUnclaimed
                                                    && ui.small_button("领奖").clicked()
                                                {
                                                    outbound.push(ClientMsg::Guide(
                                                        GuideClientMsg::ClaimGuideStepReward {
                                                            step_id: step.id.clone(),
                                                        },
                                                    ));
                                                }
                                            },
                                        );
                                    });
                                    ui.label(
                                        egui::RichText::new(&step.objective_zh)
                                            .size(11.0)
                                            .color(TEXT_SECONDARY),
                                    );
                                });
                            ui.add_space(4.0);
                        }
                    });
            });

            // Footer: Mandatory 2-step veteran skip confirmation bar
            ui.add_space(6.0);
            paint_skinned_divider(ui, skin, catalog, 648.0);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if snap.mode == WireGuideMode::Active {
                    if !state.skip_confirm_armed {
                        if ui.button("我是老玩家 · 跳过新手指引").clicked() {
                            state.skip_confirm_armed = true;
                        }
                    } else {
                        ui.label(
                            egui::RichText::new(
                                "确认跳过？（所有功能保持开放，随时可在问道手册重温章节）",
                            )
                            .size(11.0)
                            .color(PVP_HI),
                        );
                        if ui.button("确认跳过").clicked() {
                            outbound.push(build_confirmed_skip_msg());
                            state.skip_confirm_armed = false;
                            close_after_action = true;
                        }
                        if ui.button("取消").clicked() {
                            state.skip_confirm_armed = false;
                        }
                    }
                } else if snap.mode == WireGuideMode::Skipped {
                    ui.label(
                        egui::RichText::new("当前已跳过主动引导，可选择任意章节重温。")
                            .size(11.5)
                            .color(TEXT_SECONDARY),
                    );
                } else if snap.mode == WireGuideMode::Graduated {
                    ui.label(
                        egui::RichText::new("恭喜道友问道初成！可随时翻阅全 8 章重温机制。")
                            .size(11.5)
                            .color(JADE_HI),
                    );
                }
            });
        });

    if close_after_action {
        open = false;
    }
    if !open {
        state.skip_confirm_armed = false;
    }
    state.handbook_open = open;
    true
}

fn mode_label_zh(mode: WireGuideMode) -> &'static str {
    match mode {
        WireGuideMode::Active => "引导进行中",
        WireGuideMode::OptionalBanner => "老角色可选引导",
        WireGuideMode::Skipped => "已跳过（随时可重温）",
        WireGuideMode::Graduated => "问道初成 · 已出师",
    }
}

fn status_badge(status: WireGuideStepStatus) -> (&'static str, egui::Color32) {
    match status {
        WireGuideStepStatus::Claimed => ("奖励已领 ✓", JADE_HI),
        WireGuideStepStatus::CompletedUnclaimed => ("已完成待领奖", GOLD_HI),
        WireGuideStepStatus::Unlocked => ("进行中", SAFE_HI),
        WireGuideStepStatus::Locked => ("待解锁", TEXT_SECONDARY),
    }
}
