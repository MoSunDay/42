//! Pure-Rust `egui 0.36` Left Sidebar inside the `Alt+E` Bag Window displaying the character's
//! live 3D paperdoll preview and all 6 currently worn equipment slots (`武器/头盔/铠甲/项链/腰带/鞋子`).

use game_data::{EquipSlot, GameData};
use shared_proto::{CharSnapshot, ClientMsg, EquipSnapshot};

use crate::assets::catalog::AssetCatalog;
use crate::ui::item_icon_cache::{paint_asset_icon, ItemIconCache};
use crate::ui::ui_bag::BagInteractionEvent;
use crate::ui::ui_item_tooltip::{build_item_tooltip_model, render_item_tooltip_body};
use crate::ui::ui_theme::{
    boxed_frame, grade_color, paint_tex_tile, render_tiangan_seal, BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI,
    GOLD_HI, JADE_HI, TEXT_SECONDARY,
};
use crate::ui::ui_world_hud::{calc_combat_power, class_zh_name};

const CANONICAL_SLOTS: [(EquipSlot, &str, &str); 6] = [
    (EquipSlot::Weapon, "武器", "item_qingfeng_sword"),
    (EquipSlot::Helmet, "头盔", "equip_xuanjia_helmet"),
    (EquipSlot::Armor, "铠甲", "equip_tianxuan_armor"),
    (EquipSlot::Necklace, "项链", "equip_lingzhu_necklace"),
    (EquipSlot::Belt, "腰带", "equip_liujin_belt"),
    (EquipSlot::Boots, "鞋子", "equip_liuyun_boots"),
];

fn equip_display_name<'a>(eq: &'a EquipSnapshot, data: &'a GameData) -> &'a str {
    if !eq.appearance_id.is_empty() {
        if let Some(app) = data
            .equipment_appearances
            .appearances
            .iter()
            .find(|a| a.id == eq.appearance_id)
        {
            return app.name.as_str();
        }
    }
    eq.name.as_str()
}

fn equip_def_id_for(eq: &EquipSnapshot, data: &GameData) -> Option<String> {
    if !eq.item_def_id.is_empty() && data.items.resolve(&eq.item_def_id).is_some() {
        return Some(eq.item_def_id.clone());
    }
    if !eq.appearance_id.is_empty() && data.items.resolve(&eq.appearance_id).is_some() {
        return Some(eq.appearance_id.clone());
    }
    let fallback = match eq.slot {
        EquipSlot::Weapon => "equip_weapon",
        EquipSlot::Helmet => "equip_helmet",
        EquipSlot::Armor => "equip_armor",
        EquipSlot::Necklace => "equip_necklace",
        EquipSlot::Belt => "equip_belt",
        EquipSlot::Boots => "equip_boots",
    };
    data.items.resolve(fallback).map(|d| d.id.as_str().to_string())
}

/// Render the Shenwu-style Left Equipped-Gear Sidebar alongside the Bag item list (`Alt+E`).
#[allow(clippy::too_many_arguments)]
pub fn render_bag_equipped_sidebar(
    ui: &mut egui::Ui,
    snap: &CharSnapshot,
    data: &GameData,
    catalog: Option<&AssetCatalog>,
    mut icon_cache: Option<&mut ItemIconCache>,
    outbound: &mut Vec<ClientMsg>,
    events: &mut Vec<BagInteractionEvent>,
) {
    let worn_count = snap.equipment.iter().filter(|e| e.equipped).count();
    let sect_lbl = if snap.sect_chosen {
        class_zh_name(snap.class_id)
    } else {
        "散修"
    };

    egui::Frame::new()
        .fill(BG_INSET)
        .stroke(egui::Stroke::new(1.0, BORDER_GOLD.linear_multiply(0.65)))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(8, 8))
        .show(ui, |ui| {
            ui.vertical(|ui| {
            ui.set_width(258.0);
            // Top mini paperdoll + identity header
            ui.horizontal_top(|ui| {
                let preview_sz = egui::vec2(78.0, 102.0);
                let (rect, _) = ui.allocate_exact_size(preview_sz, egui::Sense::hover());
                let tid = match (icon_cache.as_deref_mut(), catalog) {
                    (Some(c), Some(cat)) => c.ensure_hero_fullbody(ui.ctx(), cat, snap, 140, 184),
                    _ => None,
                };
                paint_tex_tile(ui.painter(), rect, tid, BG_CARD, BORDER_GOLD, 4.0, &snap.name, 11.5, GOLD_HI);

                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new("当前穿戴装备").size(12.0).strong().color(GOLD_HI));
                    ui.label(
                        egui::RichText::new(format!("{} · {sect_lbl}", snap.name))
                            .size(11.0)
                            .color(JADE_HI),
                    );
                    ui.label(
                        egui::RichText::new(format!("战力 {}", calc_combat_power(snap)))
                            .size(11.0)
                            .strong()
                            .color(EMBER_HI),
                    );
                    ui.label(
                        egui::RichText::new(format!("已穿戴 {worn_count}/6 件"))
                            .size(10.5)
                            .color(TEXT_SECONDARY),
                    );
                    ui.label(
                        egui::RichText::new(format!(
                            "攻 {}/{} · 防 {}/{}",
                            snap.stats.patk, snap.stats.matk, snap.stats.pdef, snap.stats.mdef
                        ))
                        .size(9.5)
                        .color(TEXT_SECONDARY),
                    );
                    ui.label(
                        egui::RichText::new(format!("血 {} · 速 {}", snap.stats.hp, snap.stats.spd))
                            .size(9.5)
                            .color(TEXT_SECONDARY),
                    );
                });
            });

            ui.add_space(5.0);
            ui.separator();
            ui.add_space(3.0);

            // All 6 canonical equipment slots
            egui::ScrollArea::vertical()
                .id_salt("xm_bag_equipped_slots")
                .max_height(332.0)
                .show(ui, |ui| {
                    for (slot, slot_zh, icon_asset) in CANONICAL_SLOTS {
                        let worn = snap.equipment.iter().find(|e| e.equipped && e.slot == slot);
                        let stroke_col = worn
                            .map(|e| {
                                if e.burn_active || e.potential_active {
                                    EMBER_HI
                                } else {
                                    grade_color(e.grade).linear_multiply(0.85)
                                }
                            })
                            .unwrap_or(BORDER_SUBTLE);

                        boxed_frame(BG_CARD, stroke_col, 0.9, 5, 6, 4)
                            .show(ui, |ui| {
                                ui.set_width(244.0);
                                if let Some(eq) = worn {
                                    let disp_name = equip_display_name(eq, data);
                                    ui.horizontal(|ui| {
                                        let icon_resp = paint_asset_icon(
                                            ui,
                                            icon_cache.as_deref_mut(),
                                            catalog,
                                            icon_asset,
                                            eq.grade,
                                            28.0,
                                        )
                                        .interact(egui::Sense::click());
                                        if let Some(def_id) = equip_def_id_for(eq, data) {
                                            if let Some(def) = data.items.resolve(&def_id) {
                                                let model = build_item_tooltip_model(
                                                    def,
                                                    Some(snap),
                                                    data,
                                                    Some(eq.grade),
                                                    Some(!eq.tradable),
                                                    Some(eq.item_id),
                                                );
                                                let mut dummy_id = false;
                                                let mut dummy_intents = Vec::new();
                                                icon_resp.clone().on_hover_ui(|tip_ui| {
                                                    render_item_tooltip_body(
                                                        tip_ui,
                                                        &model,
                                                        def,
                                                        catalog,
                                                        None,
                                                        false,
                                                        &mut dummy_id,
                                                        &mut dummy_intents,
                                                    );
                                                });
                                            }
                                            if icon_resp.clicked() {
                                                events.push(BagInteractionEvent::InspectItem {
                                                    item_def_id: def_id,
                                                    grade: eq.grade,
                                                    bound: !eq.tradable,
                                                    item_uid: Some(eq.item_id),
                                                });
                                            }
                                        }
                                        ui.vertical(|ui| {
                                            ui.horizontal(|ui| {
                                                render_tiangan_seal(ui, eq.grade);
                                                ui.colored_label(
                                                    grade_color(eq.grade),
                                                    egui::RichText::new(disp_name).size(11.0).strong(),
                                                );
                                                if eq.burn_active {
                                                    ui.colored_label(EMBER_HI, egui::RichText::new("[燃]").size(9.5));
                                                }
                                            });
                                            let gem_txt = if eq.gem_level > 0 {
                                                format!(" · 宝石L{}", eq.gem_level)
                                            } else {
                                                String::new()
                                            };
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "{slot_zh} 主+{} 副+{}{gem_txt}",
                                                    eq.primary_value, eq.secondary_value
                                                ))
                                                .size(9.5)
                                                .color(TEXT_SECONDARY),
                                            );
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            if ui.small_button("卸下").clicked() {
                                                outbound.push(ClientMsg::UnequipItem { slot });
                                            }
                                        });
                                    });
                                } else {
                                    ui.horizontal(|ui| {
                                        let (r, _) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover());
                                        ui.painter().rect_filled(r, 4.0, BG_INSET);
                                        ui.painter().rect_stroke(r, 4.0, egui::Stroke::new(0.8, BORDER_SUBTLE), egui::StrokeKind::Inside);
                                        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, slot_zh, egui::FontId::proportional(9.5), TEXT_SECONDARY);
                                        ui.label(
                                            egui::RichText::new(format!("[{slot_zh}] 未穿戴（素白中衣）"))
                                                .size(10.5)
                                                .color(TEXT_SECONDARY),
                                        );
                                    });
                                }
                            });
                        ui.add_space(2.0);
                    }
                });
            });
        });
}
