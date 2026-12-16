//! Right-hand structured Guidance Detail Pane inside the upgraded Daily Checklist Hub.

use game_data::GameData;
use shared_proto::ClientMsg;

use crate::assets::catalog::AssetCatalog;
use crate::ui::daily_checklist::model::{
    build_daily_auto_nav_action, build_daily_quick_action, format_allowed_maps_brief,
    DailyChecklistRow, DailyUiAction,
};
use crate::ui::ui_skin::{skinned_button, UiSkinCache};
use crate::ui::ui_theme::{
    BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI,
    TEXT_PRIMARY, TEXT_SECONDARY,
};

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_daily_detail_pane(
    ui: &mut egui::Ui,
    row: &DailyChecklistRow,
    data: &GameData,
    active_map_id: &str,
    tracked_activity_id: Option<&str>,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
    daily_actions: &mut Vec<DailyUiAction>,
    keep_open: &mut bool,
) {
    let is_tracked = tracked_activity_id == Some(row.activity_id.as_str());
    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(egui::Stroke::new(1.1, BORDER_GOLD.linear_multiply(0.85)))
        .corner_radius(egui::CornerRadius::same(7))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_min_height(344.0);
            // Title & badges
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(&row.name).size(15.5).strong().color(GOLD_HI));
                let (zone_lbl, zone_col) = if row.pvp_maps_only {
                    ("开放战区 PVP", PVP_HI)
                } else {
                    ("安全区友好", SAFE_HI)
                };
                pill_tag(ui, zone_lbl, zone_col);
                let party_lbl = if row.min_party_size <= 1 {
                    format!("1~{}人可战", row.max_party_size)
                } else {
                    format!("{}~{}人组队", row.min_party_size, row.max_party_size)
                };
                pill_tag(ui, &party_lbl, JADE_HI);
                if row.dialogue_kind.is_some() {
                    pill_tag(ui, "支持 1★戊-~7★甲+ 选星", GOLD_HI);
                }
            });

            if let Some(guide) = &row.guide {
                ui.add_space(3.0);
                ui.label(egui::RichText::new(&guide.tagline).size(11.5).color(TEXT_PRIMARY));
                ui.add_space(5.0);

                // Core reward chips
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new("核心产出：").size(10.5).color(TEXT_SECONDARY));
                    for tag in &guide.reward_tags {
                        pill_tag(ui, tag, EMBER_HI);
                    }
                });
                ui.add_space(6.0);

                // Guide NPC card (clickable to auto-navigate!)
                let npc_name = row.guide_npc_name.as_deref().unwrap_or("日常指引使");
                let map_zh = data
                    .map(&guide.target_map_id)
                    .map(|m| m.name.as_str())
                    .unwrap_or(&guide.target_map_id);
                egui::Frame::new()
                    .fill(BG_INSET)
                    .stroke(egui::Stroke::new(1.0, JADE_HI.linear_multiply(0.65)))
                    .corner_radius(egui::CornerRadius::same(5))
                    .inner_margin(egui::Margin::symmetric(9, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "指引使者：{} · {} ({},{})",
                                    npc_name, map_zh, guide.target_x, guide.target_y
                                ))
                                .size(11.5)
                                .strong()
                                .color(JADE_HI),
                            );
                        });
                        ui.label(
                            egui::RichText::new(format!("开放地图：{}", format_allowed_maps_brief(data, &row.allowed_maps)))
                                .size(10.0)
                                .color(TEXT_SECONDARY),
                        );
                    });

                ui.add_space(6.0);
                ui.label(egui::RichText::new("玩法指引步骤").size(11.5).strong().color(GOLD_HI));
                ui.add_space(2.0);
                for (i, step) in guide.steps.iter().enumerate() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(format!("{}. {}", i + 1, step.title))
                                .size(11.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.label(egui::RichText::new(&step.detail).size(10.5).color(TEXT_SECONDARY));
                    });
                }

                ui.add_space(5.0);
                egui::Frame::new()
                    .fill(BG_INSET)
                    .stroke(egui::Stroke::new(0.8, BORDER_SUBTLE))
                    .corner_radius(egui::CornerRadius::same(5))
                    .inner_margin(egui::Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(format!("组队贴士：{}", guide.party_tip))
                                .size(10.2)
                                .color(SAFE_HI),
                        );
                        ui.label(
                            egui::RichText::new(format!("机制要点：{}", guide.mechanic_tip))
                                .size(10.2)
                                .color(TEXT_SECONDARY),
                        );
                    });
            } else {
                ui.add_space(6.0);
                ui.label(egui::RichText::new(&row.description).size(11.5).color(TEXT_SECONDARY));
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                // CTA 1: Auto-Navigate directly to Guide NPC (cross-map + A* walk)
                if let Some(nav_act) = build_daily_auto_nav_action(row) {
                    let nav_btn = skinned_button(
                        ui,
                        skin,
                        catalog,
                        "ui_btn_cta_gold_9slice",
                        Some("ui_btn_cta_gold_hover_9slice"),
                        Some("ui_emblem_sword_crest"),
                        "自动导航前往",
                        egui::vec2(128.0, 28.0),
                        GOLD_HI,
                        11.5,
                        true,
                    );
                    crate::ui::guide::register_ui_anchor(ui.ctx(), "daily.btn_auto_nav", nav_btn.rect);
                    if nav_btn.clicked() { 
                        daily_actions.push(DailyUiAction::TrackDaily(row.activity_id.clone()));
                        daily_actions.push(nav_act);
                        *keep_open = false;
                    }
                }
                // CTA 2: Pin to Right-Side Character Guide (`右边人物指引`)
                let track_lbl = if is_tracked { "已固定右侧指引" } else { "固定右侧指引" };
                if skinned_button(
                    ui,
                    skin,
                    catalog,
                    "ui_btn_jade_9slice",
                    None,
                    None,
                    track_lbl,
                    egui::vec2(116.0, 28.0),
                    if is_tracked { SAFE_HI } else { TEXT_PRIMARY },
                    11.0,
                    true,
                )
                .clicked()
                {
                    daily_actions.push(DailyUiAction::TrackDaily(row.activity_id.clone()));
                }
                // CTA 3: Quick direct launch if unfinished
                if !row.is_done {
                    let (btn_lbl, msg) = build_daily_quick_action(row, active_map_id);
                    if skinned_button(
                        ui,
                        skin,
                        catalog,
                        "ui_btn_jade_9slice",
                        None,
                        None,
                        &btn_lbl,
                        egui::vec2(88.0, 28.0),
                        JADE_HI,
                        11.0,
                        true,
                    )
                    .clicked()
                    {
                        outbound.push(msg);
                        *keep_open = false;
                    }
                }
            });
        });
}

fn pill_tag(ui: &mut egui::Ui, label: &str, col: egui::Color32) {
    egui::Frame::new()
        .fill(egui::Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 26))
        .stroke(egui::Stroke::new(0.8, col.linear_multiply(0.75)))
        .corner_radius(egui::CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(label).size(9.8).strong().color(col));
        });
}
