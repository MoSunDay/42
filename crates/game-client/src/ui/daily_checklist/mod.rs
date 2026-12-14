//! Pure-Rust Native + WASM `egui 0.36` Daily Activity Control Checklist (`日常清单`).
//!
//! - Compact entry capsule anchored directly beneath the top-left character avatar frame.
//! - Modal window inspecting today's unfinished and completed daily activities with one-click navigation.

pub mod model;

pub use model::{
    activity_dialogue_kind, build_daily_checklist, build_daily_quick_action, DailyChecklistFilter,
    DailyChecklistRow, DailyChecklistSummary,
};

use game_data::GameData;
use shared_proto::{CharSnapshot, ClientMsg};

use crate::assets::catalog::AssetCatalog;
use crate::ui::daily_checklist::model::{build_hover_preview, format_allowed_maps_brief};
use crate::ui::ui_skin::{show_skinned_panel, skinned_button, UiSkinCache};
use crate::ui::ui_theme::{
    render_stat_bar, BG_CARD, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI, GOLD_HI, JADE_HI, PVP_HI,
    SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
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
                "ui_creator_rail_frame",
                egui::Margin::symmetric(10, 6),
                |ui, skin| {
                    ui.set_width(276.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("日常清单").size(12.0).strong().color(GOLD_HI));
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
                            let lbl = if *open { "收起" } else { "查看" };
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

/// Render the centered Daily Checklist control modal showing today's unfinished and completed dailies.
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
    if !*open {
        return;
    }
    let summary = build_daily_checklist(data, snap);
    let mut keep_open = *open;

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
                    ui.set_width(660.0);
                    ui.set_max_height(500.0);
                    render_modal_header(ui, &summary, filter, catalog, skin, &mut keep_open);
                    ui.add_space(6.0);

                    let visible: Vec<&DailyChecklistRow> = summary
                        .rows
                        .iter()
                        .filter(|r| *filter == DailyChecklistFilter::All || !r.is_done)
                        .collect();

                    if visible.is_empty() {
                        render_all_clear_card(ui);
                    } else {
                        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                            for row in visible {
                                render_activity_row(
                                    ui,
                                    row,
                                    data,
                                    active_map_id,
                                    catalog,
                                    skin,
                                    outbound,
                                    &mut keep_open,
                                );
                                ui.add_space(5.0);
                            }
                        });
                    }
                },
            );
        });
    *open = keep_open;
}

fn render_modal_header(
    ui: &mut egui::Ui,
    summary: &DailyChecklistSummary,
    filter: &mut DailyChecklistFilter,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    keep_open: &mut bool,
) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("仙盟斩道 · 每日日常清单").size(16.0).strong().color(GOLD_HI));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if skinned_button(
                ui, skin, catalog, "ui_btn_jade_9slice", None, None,
                "关闭", egui::vec2(52.0, 24.0), TEXT_PRIMARY, 11.0, true,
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
                    "今日未做 {}/{} 项 · 剩余总次数 {}/{}",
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
            if ui
                .selectable_label(
                    *filter == DailyChecklistFilter::All,
                    format!("全部日常 ({})", summary.total_activities),
                )
                .clicked()
            {
                *filter = DailyChecklistFilter::All;
            }
            if ui
                .selectable_label(
                    *filter == DailyChecklistFilter::PendingOnly,
                    format!("仅看未做 ({})", summary.pending_activities),
                )
                .clicked()
            {
                *filter = DailyChecklistFilter::PendingOnly;
            }
        });
    });
    ui.add_space(4.0);
    render_stat_bar(
        ui,
        "今日进度",
        summary.completed_activities as u32,
        summary.total_activities.max(1) as u32,
        SAFE_HI,
        636.0,
    );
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
                    egui::RichText::new("今日全部日常已全部完成！可切换至「全部日常」查看完整配额。")
                        .size(13.0)
                        .strong()
                        .color(SAFE_HI),
                );
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn render_activity_row(
    ui: &mut egui::Ui,
    row: &DailyChecklistRow,
    data: &GameData,
    active_map_id: &str,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
    keep_open: &mut bool,
) {
    let border_col = if row.is_done { BORDER_SUBTLE } else { BORDER_GOLD.linear_multiply(0.85) };
    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(egui::Stroke::new(1.0, border_col))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (tag, col) = if row.is_done { ("[已完成]", SAFE_HI) } else { ("[未完成]", EMBER_HI) };
                ui.label(egui::RichText::new(tag).size(11.0).strong().color(col));
                ui.label(
                    egui::RichText::new(&row.name)
                        .size(13.0)
                        .strong()
                        .color(if row.is_done { TEXT_SECONDARY } else { GOLD_HI }),
                );
                let (z_tag, z_col) = if row.pvp_maps_only { ("[PVP]", PVP_HI) } else { ("[安全]", JADE_HI) };
                ui.label(egui::RichText::new(z_tag).size(10.0).color(z_col));
                let party_txt = if row.min_party_size <= 1 {
                    format!("1~{}人", row.max_party_size)
                } else {
                    format!("{}~{}人组队", row.min_party_size, row.max_party_size)
                };
                ui.label(egui::RichText::new(party_txt).size(10.0).color(TEXT_SECONDARY));

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !row.is_done {
                        let (btn_lbl, msg) = build_daily_quick_action(row, active_map_id);
                        if skinned_button(
                            ui, skin, catalog, "ui_btn_jade_9slice", None, None,
                            &btn_lbl, egui::vec2(78.0, 22.0), GOLD_HI, 10.5, true,
                        )
                        .clicked()
                        {
                            outbound.push(msg);
                            *keep_open = false;
                        }
                    }
                    let quota_txt = if row.extra_banked > 0 {
                        format!("剩余 {}/{} 次（含存{}）", row.remaining_today, row.daily_limit, row.extra_banked)
                    } else {
                        format!("剩余 {}/{} 次", row.remaining_today, row.daily_limit)
                    };
                    ui.label(
                        egui::RichText::new(quota_txt)
                            .size(11.0)
                            .strong()
                            .color(if row.is_done { SAFE_HI } else { TEXT_PRIMARY }),
                    );
                });
            });
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(format!(
                    "开放地图：{}  ·  {}",
                    format_allowed_maps_brief(data, &row.allowed_maps),
                    row.description
                ))
                .size(10.5)
                .color(TEXT_SECONDARY),
            );
        });
}
