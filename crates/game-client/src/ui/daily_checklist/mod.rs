//! Pure-Rust Native + WASM `egui 0.36` Daily Activity Control & Guidance Hub (`日常清单与指引`).

pub mod detail_pane;
pub mod model;

pub use model::{
    activity_dialogue_kind, build_daily_auto_nav_action, build_daily_checklist,
    build_daily_quick_action, matches_daily_filter, DailyChecklistFilter, DailyChecklistRow,
    DailyChecklistSummary, DailyUiAction,
};

use game_data::GameData;
use shared_proto::{CharSnapshot, ClientMsg};

use crate::assets::catalog::AssetCatalog;
use crate::ui::daily_checklist::detail_pane::render_daily_detail_pane;
use crate::ui::daily_checklist::model::build_hover_preview;
use crate::ui::ui_skin::{show_skinned_panel, skinned_button, UiSkinCache};
use crate::ui::ui_theme::{
    render_stat_bar, BG_CARD, BG_INSET, BORDER_SUBTLE, EMBER_HI, GOLD_HI, JADE_HI,
    PVP_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

/// Render the compact Daily Checklist entry capsule directly below the top-left character avatar frame.
pub fn render_daily_checklist_entry(
    ctx: &egui::Context,
    open: &mut bool,
    anchor_top_y: f32,
    data: &GameData,
    snap: &CharSnapshot,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
) -> egui::Rect {
    let summary = build_daily_checklist(data, snap);
    let hover_tip = build_hover_preview(&summary);

    let area_resp = egui::Area::new(egui::Id::new("xm_rust_daily_checklist_entry"))
        .anchor(egui::Align2::LEFT_TOP, egui::vec2(12.0, anchor_top_y))
        .show(ctx, |ui| {
            show_skinned_panel(
                ui,
                skin,
                catalog,
                "ui_skin_ink_mist",
                egui::Margin::symmetric(10, 6),
                |ui, skin| {
                    ui.set_width(276.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("日常指引").size(12.0).strong().color(GOLD_HI));
                        if summary.pending_activities > 0 {
                            ui.label(
                                egui::RichText::new(format!(
                                    "待做 {}/{} · 余{}次",
                                    summary.pending_activities,
                                    summary.total_activities,
                                    summary.total_remaining_runs
                                ))
                                .size(10.5)
                                .strong()
                                .color(EMBER_HI),
                            );
                        } else {
                            ui.label(
                                egui::RichText::new(format!(
                                    "今日全清 {}/{}",
                                    summary.total_activities, summary.total_activities
                                ))
                                .size(10.5)
                                .strong()
                                .color(SAFE_HI),
                            );
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let lbl = if *open { "收起" } else { "展开" };
                            let btn = skinned_button(
                                ui,
                                skin,
                                catalog,
                                "ui_btn_jade_9slice",
                                None,
                                None,
                                lbl,
                                egui::vec2(44.0, 22.0),
                                TEXT_PRIMARY,
                                10.5,
                                true,
                            )
                            .on_hover_text(&hover_tip);
                            crate::ui::guide::register_ui_anchor(ui.ctx(), "hud.btn_daily", btn.rect);
                            if btn.clicked() {
                                *open = !*open;
                            }
                        });
                    });
                },
            );
        });
    let rect = area_resp.response.rect;
    area_resp.response.on_hover_text(hover_tip);
    rect
}

/// Backward-compatible wrapper preserving existing callers & tests.
#[allow(clippy::too_many_arguments)]
pub fn show_daily_checklist_window(
    ctx: &egui::Context,
    open: &mut bool,
    filter: &mut DailyChecklistFilter,
    data: &GameData,
    snap: &CharSnapshot,
    active_map_id: &str,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
) {
    let mut selected = None;
    let mut actions = Vec::new();
    show_daily_checklist_window_ex(
        ctx,
        open,
        filter,
        &mut selected,
        None,
        (0, 10),
        data,
        snap,
        active_map_id,
        catalog,
        skin,
        outbound,
        &mut actions,
    );
}

/// Full-featured master-detail Daily Activity & Guidance Hub with NPC bond counter,
/// per-activity step guidance, pin-to-right-tracker, and one-click auto-navigation.
#[allow(clippy::too_many_arguments)]
pub fn show_daily_checklist_window_ex(
    ctx: &egui::Context,
    open: &mut bool,
    filter: &mut DailyChecklistFilter,
    selected_activity_id: &mut Option<String>,
    tracked_activity_id: Option<&str>,
    npc_talks_today: (u8, u8),
    data: &GameData,
    snap: &CharSnapshot,
    active_map_id: &str,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
    daily_actions: &mut Vec<DailyUiAction>,
) {
    if !*open {
        return;
    }
    let summary = build_daily_checklist(data, snap);
    let mut keep_open = *open;

    let visible: Vec<&DailyChecklistRow> = summary
        .rows
        .iter()
        .filter(|r| matches_daily_filter(r, *filter))
        .collect();

    // Keep selection valid
    let sel_id = selected_activity_id
        .as_deref()
        .filter(|id| visible.iter().any(|r| r.activity_id == *id))
        .or_else(|| {
            tracked_activity_id.filter(|id| visible.iter().any(|r| r.activity_id == *id))
        })
        .or_else(|| visible.first().map(|r| r.activity_id.as_str()))
        .map(str::to_string);
    if sel_id.is_some() {
        *selected_activity_id = sel_id.clone();
    }

    egui::Area::new(egui::Id::new("xm_rust_daily_checklist_modal"))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            show_skinned_panel(
                ui,
                skin,
                catalog,
                "ui_modal_paper_frame",
                egui::Margin::symmetric(16, 14),
                |ui, skin| {
                    ui.set_width(776.0);
                    ui.set_max_height(520.0);
                    render_modal_header(
                        ui,
                        &summary,
                        filter,
                        npc_talks_today,
                        catalog,
                        skin,
                        daily_actions,
                        &mut keep_open,
                    );
                    ui.add_space(8.0);

                    if visible.is_empty() {
                        render_all_clear_card(ui);
                    } else {
                        ui.horizontal_top(|ui| {
                            // Left rail: compact activity list
                            ui.vertical(|ui| {
                                ui.set_width(292.0);
                                egui::ScrollArea::vertical()
                                    .id_salt("daily_left_list")
                                    .max_height(366.0)
                                    .show(ui, |ui| {
                                        for row in &visible {
                                            let is_sel =
                                                selected_activity_id.as_deref() == Some(row.activity_id.as_str());
                                            let is_tracked =
                                                tracked_activity_id == Some(row.activity_id.as_str());
                                            if render_compact_activity_tile(ui, row, is_sel, is_tracked) {
                                                *selected_activity_id = Some(row.activity_id.clone());
                                            }
                                            ui.add_space(5.0);
                                        }
                                    });
                            });

                            ui.add_space(8.0);

                            // Right column: rich step-by-step guidance & auto-navigation detail pane
                            ui.vertical(|ui| {
                                ui.set_width(452.0);
                                if let Some(active_row) = visible
                                    .iter()
                                    .find(|r| selected_activity_id.as_deref() == Some(r.activity_id.as_str()))
                                    .or_else(|| visible.first())
                                {
                                    render_daily_detail_pane(
                                        ui,
                                        active_row,
                                        data,
                                        active_map_id,
                                        tracked_activity_id,
                                        catalog,
                                        skin,
                                        outbound,
                                        daily_actions,
                                        &mut keep_open,
                                    );
                                }
                            });
                        });
                    }
                },
            );
        });
    *open = keep_open;
}

#[allow(clippy::too_many_arguments)]
fn render_modal_header(
    ui: &mut egui::Ui,
    summary: &DailyChecklistSummary,
    filter: &mut DailyChecklistFilter,
    npc_talks_today: (u8, u8),
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    daily_actions: &mut Vec<DailyUiAction>,
    keep_open: &mut bool,
) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("仙盟斩道 · 每日日常总览与指引")
                .size(16.0)
                .strong()
                .color(GOLD_HI),
        );
        ui.add_space(10.0);
        if skinned_button(
            ui,
            skin,
            catalog,
            "ui_btn_jade_9slice",
            None,
            None,
            &format!("道友结交 {}/{}", npc_talks_today.0, npc_talks_today.1.max(10)),
            egui::vec2(118.0, 23.0),
            JADE_HI,
            10.5,
            true,
        )
        .on_hover_text("每日可与 10 位安全区拟人化 NPC 结交对话、触发奇遇/PK 并邀约组队")
        .clicked()
        {
            daily_actions.push(DailyUiAction::OpenNpcRoster);
            *keep_open = false;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if skinned_button(
                ui,
                skin,
                catalog,
                "ui_btn_jade_9slice",
                None,
                None,
                "关闭",
                egui::vec2(52.0, 24.0),
                TEXT_PRIMARY,
                11.0,
                true,
            )
            .clicked()
            {
                *keep_open = false;
            }
        });
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let (status_text, status_col) = if summary.pending_activities > 0 {
            (
                format!(
                    "待做 {}/{} 项 · 剩余总次 {}/{}",
                    summary.pending_activities,
                    summary.total_activities,
                    summary.total_remaining_runs,
                    summary.total_daily_runs
                ),
                EMBER_HI,
            )
        } else {
            (
                format!(
                    "今日全部 {} 项日常已清完（{}/{} 次）",
                    summary.total_activities, summary.total_daily_runs, summary.total_daily_runs
                ),
                SAFE_HI,
            )
        };
        ui.label(egui::RichText::new(status_text).size(12.0).strong().color(status_col));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for (f, lbl) in [
                (DailyChecklistFilter::PvpOnly, "PVP战区"),
                (DailyChecklistFilter::SafeOnly, "安全区"),
                (DailyChecklistFilter::All, "全部"),
                (DailyChecklistFilter::PendingOnly, "仅看未做"),
            ] {
                if ui.selectable_label(*filter == f, lbl).clicked() {
                    *filter = f;
                }
            }
        });
    });
    ui.add_space(4.0);
    render_stat_bar(
        ui,
        "今日日常进度",
        summary.completed_activities as u32,
        summary.total_activities.max(1) as u32,
        SAFE_HI,
        752.0,
    );
}

fn render_compact_activity_tile(
    ui: &mut egui::Ui,
    row: &DailyChecklistRow,
    selected: bool,
    tracked: bool,
) -> bool {
    let fill = if selected {
        egui::Color32::from_rgba_unmultiplied(54, 42, 22, 225)
    } else if row.is_done {
        BG_INSET
    } else {
        BG_CARD
    };
    let stroke = if selected {
        GOLD_HI
    } else if tracked {
        JADE_HI
    } else {
        BORDER_SUBTLE
    };
    let frame = egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(if selected { 1.4 } else { 0.9 }, stroke))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(9, 7))
        .show(ui, |ui| {
            ui.set_width(268.0);
            ui.horizontal(|ui| {
                let dot_col = if row.is_done { SAFE_HI } else { EMBER_HI };
                ui.label(egui::RichText::new(if row.is_done { "●" } else { "◆" }).size(10.0).color(dot_col));
                ui.label(
                    egui::RichText::new(&row.name)
                        .size(12.5)
                        .strong()
                        .color(if selected { GOLD_HI } else if row.is_done { TEXT_SECONDARY } else { TEXT_PRIMARY }),
                );
                if tracked {
                    ui.label(egui::RichText::new("[追踪中]").size(9.5).strong().color(JADE_HI));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let q = format!("余 {}/{}", row.remaining_today, row.daily_limit);
                    ui.label(
                        egui::RichText::new(q)
                            .size(10.5)
                            .strong()
                            .color(if row.is_done { SAFE_HI } else { EMBER_HI }),
                    );
                });
            });
            ui.horizontal(|ui| {
                let (z_tag, z_col) = if row.pvp_maps_only { ("[PVP]", PVP_HI) } else { ("[安全]", JADE_HI) };
                ui.label(egui::RichText::new(z_tag).size(9.5).color(z_col));
                let guide_hint = row
                    .guide_npc_name
                    .as_deref()
                    .map(|n| format!("指引：{n}"))
                    .unwrap_or_else(|| "点击查看详情".to_string());
                ui.label(egui::RichText::new(guide_hint).size(9.8).color(TEXT_SECONDARY));
            });
            if !row.mechanic_title.is_empty() {
                ui.label(
                    egui::RichText::new(format!("机制：{}", row.mechanic_title))
                        .size(9.5)
                        .strong()
                        .color(JADE_HI),
                )
                .on_hover_text(&row.mechanic_summary);
            }
        });
    ui.interact(
        frame.response.rect,
        ui.id().with("daily_row_tile").with(&row.activity_id),
        egui::Sense::click(),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .clicked()
}

fn render_all_clear_card(ui: &mut egui::Ui) {
    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(egui::Stroke::new(1.0, SAFE_HI.linear_multiply(0.6)))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(14, 18))
        .show(ui, |ui| {
            ui.centered_and_justified(|ui| {
                ui.label(
                    egui::RichText::new("当前筛选下所有日常已全部完成！可切换至「全部」随时查看各日常指引。")
                        .size(13.0)
                        .strong()
                        .color(SAFE_HI),
                );
            });
        });
}
