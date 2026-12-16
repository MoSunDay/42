//! Right-side Character Guide (`右边人物指引`) Daily Activity Tracker card renderer.

use game_data::GameData;
use shared_proto::CharSnapshot;

use crate::assets::catalog::AssetCatalog;
use crate::ui::daily_checklist::model::{build_daily_checklist, DailyChecklistRow};
use crate::ui::ui_skin::{paint_inline_emblem, show_skinned_panel, UiSkinCache};
use crate::ui::ui_theme::{
    BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI,
    TEXT_PRIMARY, TEXT_SECONDARY,
};

pub use super::auto_nav_model::*;
use super::GuideUiAction;

/// Render the Right-Side Daily Character Guide card (always available on right HUD stack).
#[allow(clippy::too_many_arguments)]
pub fn show_right_daily_guide_card(
    ctx: &egui::Context,
    tracker: &mut DailyGuideTrackerState,
    game_data: &GameData,
    char_snap: &CharSnapshot,
    npc_talks_today: (u8, u8),
    has_active_newbie_guide: bool,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    actions: &mut Vec<GuideUiAction>,
) {
    let summary = build_daily_checklist(game_data, char_snap);
    let right_y = crate::ui::ui_world_hud::right_hud_stack_bottom(ctx);

    egui::Area::new(egui::Id::new("xm_right_daily_guide_card"))
        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, right_y))
        .interactable(true)
        .show(ctx, |ui| {
            ui.set_max_width(276.0);
            show_skinned_panel(
                ui,
                skin,
                catalog,
                "ui_skin_ink_mist",
                egui::Margin::symmetric(11, 9),
                |ui, skin| {
                    ui.set_width(256.0);
                    ui.horizontal(|ui| {
                        paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 14.0);
                        ui.label(egui::RichText::new("人物指引").size(12.5).strong().color(GOLD_HI));
                        ui.label(
                            egui::RichText::new(format!(
                                "日常 {}/{}",
                                summary.completed_activities, summary.total_activities
                            ))
                            .size(10.5)
                            .color(JADE_HI),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .small_button(if tracker.daily_collapsed { "展开" } else { "折叠" })
                                .clicked()
                            {
                                tracker.daily_collapsed = !tracker.daily_collapsed;
                            }
                            if has_active_newbie_guide && ui.small_button("青莲").clicked() {
                                tracker.active_tab = RightGuideTab::NewbieGuide;
                                tracker.user_chose_tab = true;
                            }
                        });
                    });

                    if tracker.daily_collapsed {
                        return;
                    }

                    if let Some(nav) = tracker.active_auto_nav.clone() {
                        ui.add_space(4.0);
                        egui::Frame::new()
                            .fill(egui::Color32::from_rgba_unmultiplied(18, 44, 42, 220))
                            .stroke(egui::Stroke::new(1.0, JADE_HI))
                            .corner_radius(egui::CornerRadius::same(4))
                            .inner_margin(egui::Margin::symmetric(7, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "自动导航中：{} ({},{})",
                                            nav.npc_label, nav.tile_x, nav.tile_y
                                        ))
                                        .size(10.0)
                                        .strong()
                                        .color(SAFE_HI),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.small_button("取消").clicked() {
                                                tracker.active_auto_nav = None;
                                            }
                                        },
                                    );
                                });
                            });
                    }

                    ui.add_space(5.0);
                    if let Some(active_row) =
                        pick_active_daily_row(&summary.rows, tracker.pinned_activity_id.as_deref())
                    {
                        render_clickable_daily_guide_block(ui, active_row, game_data, tracker, actions);
                    }

                    let others: Vec<&DailyChecklistRow> = summary
                        .rows
                        .iter()
                        .filter(|r| !r.is_done)
                        .take(4)
                        .collect();
                    if others.len() > 1 {
                        ui.add_space(5.0);
                        ui.label(
                            egui::RichText::new("待办日常（点击指引信息自动导航）")
                                .size(9.8)
                                .color(TEXT_SECONDARY),
                        );
                        for row in others {
                            let is_cur = tracker.pinned_activity_id.as_deref()
                                == Some(row.activity_id.as_str());
                            let map_zh = row
                                .guide
                                .as_ref()
                                .and_then(|g| game_data.map(&g.target_map_id))
                                .map(|m| m.name.as_str())
                                .unwrap_or(&row.primary_map_id);
                            let line = format!(
                                "{} · {}（余{}/{} · {}）",
                                if row.pvp_maps_only { "[战]" } else { "[安]" },
                                row.name,
                                row.remaining_today,
                                row.daily_limit,
                                map_zh
                            );
                            let resp = ui
                                .add(
                                    egui::Label::new(
                                        egui::RichText::new(line)
                                            .size(10.4)
                                            .color(if is_cur { GOLD_HI } else { TEXT_PRIMARY }),
                                    )
                                    .sense(egui::Sense::click()),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text("点击立即切换追踪并自动导航至指引 NPC");
                            if resp.clicked() {
                                tracker.pinned_activity_id = Some(row.activity_id.clone());
                                if let Some(target) =
                                    resolve_daily_auto_nav_target(game_data, &row.activity_id)
                                {
                                    tracker.active_auto_nav = Some(target.clone());
                                    actions.push(GuideUiAction::AutoNavigate(target));
                                }
                            }
                        }
                    }

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let talk_resp = ui
                            .small_button(format!(
                                "道友结交 {}/{}",
                                npc_talks_today.0,
                                npc_talks_today.1.max(10)
                            ))
                            .on_hover_text("每日可结交 10 名安全区 NPC（触发奇遇/PK/邀请入队）");
                        super::register_ui_anchor(ui.ctx(), "hud.btn_npc_roster", talk_resp.rect);
                        if talk_resp.clicked() {
                            actions.push(GuideUiAction::OpenNpcRoster);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("全部日常").clicked() {
                                actions.push(GuideUiAction::OpenDailyChecklist);
                            }
                        });
                    });
                },
            );
        });
}

fn render_clickable_daily_guide_block(
    ui: &mut egui::Ui,
    row: &DailyChecklistRow,
    game_data: &GameData,
    tracker: &mut DailyGuideTrackerState,
    actions: &mut Vec<GuideUiAction>,
) {
    let nav_target = resolve_daily_auto_nav_target(game_data, &row.activity_id);
    let step_text = row
        .guide
        .as_ref()
        .and_then(|g| g.steps.first())
        .map(|s| format!("指引：{} — {}", s.title, s.detail))
        .unwrap_or_else(|| row.description.clone());
    let dest_hint = row
        .guide
        .as_ref()
        .map(|g| g.nav_label.clone())
        .unwrap_or_else(|| format!("前往 {}", row.primary_map_id));

    let resp = egui::Frame::new()
        .fill(BG_CARD)
        .stroke(egui::Stroke::new(1.05, BORDER_GOLD))
        .corner_radius(egui::CornerRadius::same(5))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(238.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&row.name).size(12.2).strong().color(GOLD_HI));
                let (z, zc) = if row.pvp_maps_only { ("PVP", PVP_HI) } else { ("安全", SAFE_HI) };
                ui.label(egui::RichText::new(z).size(9.5).color(zc));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format!("余 {}/{}", row.remaining_today, row.daily_limit))
                            .size(10.0)
                            .strong()
                            .color(if row.is_done { SAFE_HI } else { EMBER_HI }),
                    );
                });
            });
            ui.add_space(2.0);
            ui.label(egui::RichText::new(&step_text).size(10.4).color(TEXT_PRIMARY));
            ui.add_space(3.0);
            egui::Frame::new()
                .fill(BG_INSET)
                .stroke(egui::Stroke::new(0.8, BORDER_SUBTLE))
                .corner_radius(egui::CornerRadius::same(4))
                .inner_margin(egui::Margin::symmetric(6, 3))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(format!("▶ {dest_hint}（点击自动导航）"))
                            .size(10.0)
                            .strong()
                            .color(JADE_HI),
                    );
                });
        })
    ;
    let card_rect = resp.response.rect;
    super::register_ui_anchor(ui.ctx(), "guide.daily_nav_card", card_rect);
    let resp = ui
        .interact(
            card_rect,
            ui.id().with("daily_guide_click_card").with(&row.activity_id),
            egui::Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("点击此处自动跨图/寻路前往指引 NPC 身边");

    if resp.clicked() {
        if let Some(target) = nav_target {
            tracker.pinned_activity_id = Some(row.activity_id.clone());
            tracker.active_auto_nav = Some(target.clone());
            actions.push(GuideUiAction::AutoNavigate(target));
        }
    }
}
