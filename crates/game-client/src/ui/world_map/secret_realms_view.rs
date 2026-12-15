//! Dedicated 25-Map Secret Realms & Four-Sects Directory Tab (`秘境仙门 · 二十五境`).

use game_data::{ExpansionMapSpec, GameData, MapCategory};

use crate::ui::typography::{rich_caption, rich_heading_in};
use crate::ui::ui_theme::{
    BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY,
};

const SECRET_GROUPS: &[(&str, MapCategory, egui::Color32)] = &[
    ("四大门派仙山", MapCategory::Sect, JADE_HI),
    ("天京坊市与仙盟", MapCategory::Social, GOLD_HI),
    ("万灵栖境 · 灵兽秘境", MapCategory::PetRealm, SAFE_HI),
    ("五岳除魔副本", MapCategory::DungeonFivePeaks, egui::Color32::from_rgb(251, 146, 60)),
    ("太虚秘境 · 肉鸽迷廊", MapCategory::RoguelikeTaixu, egui::Color32::from_rgb(192, 132, 252)),
    ("九重问道古塔", MapCategory::Tower, egui::Color32::from_rgb(253, 224, 71)),
    ("仙盟帮战战场", MapCategory::GuildWar, PVP_HI),
    ("星宿与八卦挑战域", MapCategory::BossDomain, egui::Color32::from_rgb(125, 211, 252)),
];

/// Render the grouped 25-map Secret Realms directory inside the left canvas pane.
/// Returns `Some((map_id, double_clicked))` when a realm card is clicked.
pub fn render_secret_realms_directory(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    data: &GameData,
    active_map_id: &str,
    selected_map_id: &str,
) -> Option<(String, bool)> {
    let mut clicked: Option<(String, bool)> = None;

    egui::Frame::new()
        .fill(BG_INSET)
        .stroke(egui::Stroke::new(1.1, BORDER_GOLD.linear_multiply(0.62)))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_min_size(egui::vec2((size.x - 22.0).max(200.0), (size.y - 18.0).max(200.0)));
            ui.horizontal(|ui| {
                ui.label(rich_heading_in(ui.ctx(), "秘境仙门与宗派总录", 13.5, GOLD_HI));
                ui.label(rich_caption("单击阅览详情，双击立即御剑直达"));
            });
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .max_height((size.y - 46.0).max(160.0))
                .show(ui, |ui| {
                    let card_w = ((size.x - 56.0) * 0.5).clamp(150.0, 290.0);
                    for &(title, cat, accent) in SECRET_GROUPS {
                        let items: Vec<&ExpansionMapSpec> = data
                            .maps
                            .expansion_maps
                            .iter()
                            .filter(|m| m.category == cat)
                            .collect();
                        if items.is_empty() {
                            continue;
                        }
                        ui.label(egui::RichText::new(title).size(11.2).strong().color(accent));
                        ui.add_space(2.0);
                        for row in items.chunks(2) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                for em in row {
                                    let is_here = em.id == active_map_id;
                                    let is_sel = em.id == selected_map_id;
                                    let stroke_col = if is_here || is_sel {
                                        GOLD_HI
                                    } else if em.is_pvp {
                                        PVP_HI.linear_multiply(0.55)
                                    } else {
                                        BORDER_SUBTLE
                                    };
                                    let frame_resp = egui::Frame::new()
                                        .fill(if is_sel { egui::Color32::from_rgb(24, 34, 58) } else { BG_CARD })
                                        .stroke(egui::Stroke::new(if is_sel || is_here { 1.2 } else { 0.8 }, stroke_col))
                                        .corner_radius(egui::CornerRadius::same(5))
                                        .inner_margin(egui::Margin::symmetric(8, 5))
                                        .show(ui, |ui| {
                                            ui.set_width(card_w - 18.0);
                                            ui.horizontal(|ui| {
                                                let tag_col = if em.is_pvp { PVP_HI } else { SAFE_HI };
                                                ui.label(egui::RichText::new(&em.id).size(10.0).strong().color(tag_col));
                                                ui.label(
                                                    egui::RichText::new(&em.name)
                                                        .size(10.8)
                                                        .color(if is_here || is_sel { GOLD_HI } else { TEXT_PRIMARY }),
                                                );
                                            });
                                        })
                                        .response
                                        .interact(egui::Sense::click());
                                    if frame_resp.double_clicked() {
                                        clicked = Some((em.id.clone(), true));
                                    } else if frame_resp.clicked() {
                                        clicked = Some((em.id.clone(), false));
                                    }
                                }
                            });
                            ui.add_space(3.0);
                        }
                        ui.add_space(5.0);
                    }
                });
        });

    clicked
}
