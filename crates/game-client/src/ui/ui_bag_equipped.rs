//! Pure-Rust `egui 0.36` Left 3D Paperdoll Showcase Pedestal + Surrounding 6 Carved Equipment
//! Slots (`武器/头盔/铠甲` on left, `项链/腰带/鞋子` on right) inside the `Alt+E` Bag Window.

use game_data::{EquipSlot, GameData};
use shared_proto::{CharSnapshot, ClientMsg, EquipSnapshot};

use crate::assets::catalog::AssetCatalog;
use crate::ui::equip_icon_ui::paint_equipment_icon;
use crate::ui::item_icon_cache::ItemIconCache;
use crate::ui::typography::{format_grouped_u64, rich_caption, rich_heading_in, rich_numeric_in};
use crate::ui::ui_bag::BagInteractionEvent;
use crate::ui::ui_guofeng_art::{paint_equip_slot_silhouette, paint_stage_pedestal_backdrop};
use crate::ui::ui_equip_hover::{
    build_equip_hover_model, ensure_equip_hover_preview_tex, show_equip_hover_popup,
};
use crate::ui::ui_theme::{
    grade_color, render_tiangan_seal, BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI,
    GOLD_HI, JADE_HI, SAFE_HI, TEXT_PRIMARY,
};
use crate::ui::ui_world_hud::{calc_combat_power, class_zh_name};

const LEFT_SLOTS: [(EquipSlot, &str, &str); 3] = [
    (EquipSlot::Weapon, "武器", "item_qingfeng_sword"),
    (EquipSlot::Helmet, "头盔", "equip_xuanjia_helmet"),
    (EquipSlot::Armor, "铠甲", "equip_tianxuan_armor"),
];

const RIGHT_SLOTS: [(EquipSlot, &str, &str); 3] = [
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

#[allow(clippy::too_many_arguments)]
fn render_carved_slot_tile(
    ui: &mut egui::Ui,
    slot: EquipSlot,
    slot_zh: &str,
    fallback_icon: &str,
    worn: Option<&EquipSnapshot>,
    snap: &CharSnapshot,
    data: &GameData,
    catalog: Option<&AssetCatalog>,
    icon_cache: &mut Option<&mut ItemIconCache>,
    outbound: &mut Vec<ClientMsg>,
    events: &mut Vec<BagInteractionEvent>,
) {
    let border = worn
        .map(|e| if e.burn_active { EMBER_HI } else { grade_color(e.grade) })
        .unwrap_or_else(|| BORDER_GOLD.linear_multiply(0.42));
    let fill = if worn.is_some() {
        egui::Color32::from_rgba_unmultiplied(22, 29, 44, 232)
    } else {
        egui::Color32::from_rgba_unmultiplied(15, 22, 35, 195)
    };

    let mut slot_hovered = false;
    let tile_resp = egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(if worn.is_some() { 1.3 } else { 0.9 }, border))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::same(4))
        .show(ui, |ui| {
            ui.set_width(56.0);
            ui.vertical_centered(|ui| {
                if let Some(eq) = worn {
                    let asset_id = if eq.appearance_id.is_empty() { fallback_icon } else { eq.appearance_id.as_str() };
                    let icon_resp = paint_equipment_icon(ui, icon_cache.as_deref_mut(), catalog, asset_id, eq.grade, eq.burn_active, !eq.tradable, 44.0);
                    slot_hovered = icon_resp.hovered();
                    let def_id_opt = equip_def_id_for(eq, data);
                    if let Some(def_id) = def_id_opt {
                        if icon_resp.clicked() {
                            events.push(BagInteractionEvent::InspectItem {
                                item_def_id: def_id,
                                grade: eq.grade,
                                bound: !eq.tradable,
                                item_uid: Some(eq.item_id),
                            });
                        }
                    }
                    ui.horizontal(|ui| {
                        render_tiangan_seal(ui, eq.grade);
                        if ui.small_button("卸").on_hover_text(format!("卸下{}", equip_display_name(eq, data))).clicked() {
                            outbound.push(ClientMsg::UnequipItem { slot });
                        }
                    });
                } else {
                    let (r, resp) = ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 5.0, BG_INSET);
                    paint_equip_slot_silhouette(ui.painter(), r, slot, JADE_HI);
                    resp.on_hover_text(format!("【{slot_zh}空位】\n尚未穿戴，当前展现素白中衣，可在养成工坊打造或背包一键穿戴。"));
                    ui.label(rich_caption(slot_zh).size(9.5));
                }
            });
        })
        .response;
    if let Some(eq) = worn {
        if slot_hovered || ui.rect_contains_pointer(tile_resp.rect) {
            let def_opt = equip_def_id_for(eq, data).and_then(|id| data.items.resolve(&id));
            let hover_model = build_equip_hover_model(Some(eq), def_opt, Some(snap), data, None, None, "已穿戴");
            let enlarged_tex = ensure_equip_hover_preview_tex(
                ui.ctx(), icon_cache.as_deref_mut(), catalog, &hover_model.appearance_id,
                hover_model.grade, hover_model.burn_active, hover_model.bound,
            );
            show_equip_hover_popup(ui, ("bag_worn_slot_hover", eq.item_id), &hover_model, enlarged_tex);
        }
    }
}

/// Render the Guofeng 3D Paperdoll Stage + Surrounding 6 Carved Equipment Slots (`Alt+E`).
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
    let sect_lbl = if snap.sect_chosen { class_zh_name(snap.class_id) } else { "散修" };
    let t = ui.ctx().input(|i| i.time) as f32;

    egui::Frame::new()
        .fill(egui::Color32::from_rgba_unmultiplied(14, 20, 34, 214))
        .stroke(egui::Stroke::new(1.0, BORDER_GOLD.linear_multiply(0.68)))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(10, 10))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(348.0);
                // Top Identity & Combat Power Plaque
                ui.horizontal(|ui| {
                    ui.label(rich_heading_in(ui.ctx(), &snap.name, 13.5, GOLD_HI));
                    ui.label(rich_caption(format!("· {sect_lbl}")).size(11.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(rich_numeric_in(ui.ctx(), format!("战力 {}", format_grouped_u64(calc_combat_power(snap) as u64)), 11.5, EMBER_HI));
                    });
                });
                ui.add_space(6.0);

                // Iconic Left-3 | Center 3D Pedestal Stage | Right-3 Paperdoll Medallion
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    // Left 3 Slots: Weapon, Helmet, Armor
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 14.0;
                        for (slot, slot_zh, fallback_icon) in LEFT_SLOTS {
                            let worn = snap.equipment.iter().find(|e| e.equipped && e.slot == slot);
                            render_carved_slot_tile(
                                ui, slot, slot_zh, fallback_icon, worn, snap, data, catalog, &mut icon_cache, outbound, events,
                            );
                        }
                    });

                    // Center 3D Paperdoll Pedestal Showcase
                    let stage_sz = egui::vec2(204.0, 286.0);
                    let (stage_r, stage_resp) = ui.allocate_exact_size(stage_sz, egui::Sense::hover());
                    paint_stage_pedestal_backdrop(ui.painter(), stage_r, JADE_HI, t);
                    let tid = match (icon_cache.as_deref_mut(), catalog) {
                        (Some(c), Some(cat)) => c.ensure_hero_fullbody(ui.ctx(), cat, snap, 300, 420),
                        _ => None,
                    };
                    if let Some(tex_id) = tid {
                        let hero_r = stage_r.shrink2(egui::vec2(3.0, 4.0));
                        ui.painter().image(
                            tex_id,
                            hero_r,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            egui::Color32::WHITE,
                        );
                    } else {
                        ui.painter().text(
                            stage_r.center(),
                            egui::Align2::CENTER_CENTER,
                            sect_lbl,
                            egui::FontId::proportional(14.0),
                            GOLD_HI.linear_multiply(0.85),
                        );
                    }
                    // Bottom worn-count seal ribbon on pedestal
                    let seal_r = egui::Rect::from_center_size(
                        egui::pos2(stage_r.center().x, stage_r.max.y - 12.0),
                        egui::vec2(84.0, 16.0),
                    );
                    ui.painter().rect_filled(seal_r, 4.0, egui::Color32::from_rgba_unmultiplied(12, 18, 30, 216));
                    ui.painter().text(
                        seal_r.center(),
                        egui::Align2::CENTER_CENTER,
                        format!("已佩 {worn_count} / 6 件"),
                        egui::FontId::proportional(9.5),
                        SAFE_HI,
                    );
                    stage_resp.on_hover_text("3D 实时换装纸娃娃展台：穿戴/卸下装备实时同步形象");

                    // Right 3 Slots: Necklace, Belt, Boots
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 14.0;
                        for (slot, slot_zh, fallback_icon) in RIGHT_SLOTS {
                            let worn = snap.equipment.iter().find(|e| e.equipped && e.slot == slot);
                            render_carved_slot_tile(
                                ui, slot, slot_zh, fallback_icon, worn, snap, data, catalog, &mut icon_cache, outbound, events,
                            );
                        }
                    });
                });

                ui.add_space(8.0);
                // Structured Stat Summary Tablet
                egui::Frame::new()
                    .fill(BG_CARD)
                    .stroke(egui::Stroke::new(0.85, BORDER_SUBTLE))
                    .corner_radius(egui::CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.set_width(332.0);
                        ui.horizontal(|ui| {
                            ui.label(rich_numeric_in(ui.ctx(), format!("气血 {}", snap.stats.hp), 10.5, SAFE_HI));
                            ui.separator();
                            ui.label(rich_numeric_in(ui.ctx(), format!("物攻 {}", snap.stats.patk), 10.5, GOLD_HI));
                            ui.separator();
                            ui.label(rich_numeric_in(ui.ctx(), format!("法攻 {}", snap.stats.matk), 10.5, JADE_HI));
                        });
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            ui.label(rich_numeric_in(ui.ctx(), format!("物防 {}", snap.stats.pdef), 10.5, TEXT_PRIMARY));
                            ui.separator();
                            ui.label(rich_numeric_in(ui.ctx(), format!("法防 {}", snap.stats.mdef), 10.5, TEXT_PRIMARY));
                            ui.separator();
                            ui.label(rich_numeric_in(ui.ctx(), format!("速度 {}", snap.stats.spd), 10.5, GOLD_HI));
                        });
                    });

                // Concise equipped summary list for quick hover/unequip clarity
                if worn_count > 0 {
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical().id_salt("bag_worn_summary").max_height(80.0).show(ui, |ui| {
                        for eq in snap.equipment.iter().filter(|e| e.equipped) {
                            let disp = equip_display_name(eq, data);
                            let row_resp = ui.horizontal(|ui| {
                                render_tiangan_seal(ui, eq.grade);
                                let lbl = ui.add(
                                    egui::Label::new(egui::RichText::new(disp).size(10.5).color(grade_color(eq.grade)))
                                        .sense(egui::Sense::hover()),
                                );
                                if eq.burn_active {
                                    ui.colored_label(EMBER_HI, egui::RichText::new("[燃]").size(9.5));
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(rich_caption(format!("主+{} 副+{}", eq.primary_value, eq.secondary_value)).size(9.5));
                                });
                                lbl
                            });
                            if row_resp.inner.hovered() || ui.rect_contains_pointer(row_resp.response.rect) {
                                let def_opt = equip_def_id_for(eq, data).and_then(|id| data.items.resolve(&id));
                                let hover_model = build_equip_hover_model(Some(eq), def_opt, Some(snap), data, None, None, "已穿戴");
                                let enlarged_tex = ensure_equip_hover_preview_tex(
                                    ui.ctx(), icon_cache.as_deref_mut(), catalog, &hover_model.appearance_id,
                                    hover_model.grade, hover_model.burn_active, hover_model.bound,
                                );
                                show_equip_hover_popup(ui, ("bag_worn_sum_hover", eq.item_id), &hover_model, enlarged_tex);
                            }
                        }
                    });
                } else {
                    ui.add_space(5.0);
                    ui.label(rich_caption("素白中衣待佩神兵 · 点击右侧背包「穿戴」即可实时显化").size(10.0));
                }
            });
        });
}
