//! Cross-platform (Native + WASM `egui 0.36`) Declarative-Skinned Character Growth Workbench.
//!
//! Covers Equipment fixed-tier stats & Burn (+10% / Renewal Elixir) / Lv7~10 Gem Potential,
//! delegating Forge Workshop, Enlightenment, 10-Slot Artifacts, Talent Routes & Risk Modals
//! to [`super::ui_growth_tabs`]. Zero static PNGs, zero `?` tofu glyphs!

use shared_proto::ClientMsg;

use crate::assets::catalog::AssetCatalog;
use crate::growth_panel::{GrowthPanelState, GrowthTab};
use crate::ui::equip_icon_ui::paint_equipment_icon;
use crate::ui::item_icon_cache::ItemIconCache;
use crate::ui::ui_guofeng_art::{paint_empty_state_medallion, paint_modal_scroll_header};
use crate::ui::ui_growth_tabs::{
    render_artifact_tab, render_enlightenment_tab, render_forge_tab,
    render_growth_risk_modals, render_talents_tab,
};
use crate::ui::ui_skin::{
    paint_skinned_divider, show_skinned_panel, skinned_button, UiSkinCache,
};
use crate::ui_theme::{
    apply_guofeng_theme, grade_color, grade_trade_badge, guofeng_card_frame, render_stat_bar,
    render_tiangan_seal, BORDER_GOLD, EMBER_HI, GOLD_HI, JADE_HI, TEXT_PRIMARY,
};

/// Backward-compatible entry point rendering the Growth Workbench window.
pub fn show_growth_window(
    ctx: &egui::Context,
    open: &mut bool,
    state: &mut GrowthPanelState,
    outbound: &mut Vec<ClientMsg>,
) {
    let mut local_skin = UiSkinCache::new();
    show_growth_window_with_catalog(ctx, open, state, None, &mut local_skin, None, outbound);
}

/// Full-featured declarative-skinned Growth Workbench sharing `AssetCatalog`, `UiSkinCache` & `ItemIconCache`.
pub fn show_growth_window_with_catalog(
    ctx: &egui::Context,
    open: &mut bool,
    state: &mut GrowthPanelState,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    mut icon_cache: Option<&mut ItemIconCache>,
    outbound: &mut Vec<ClientMsg>,
) {
    if !*open {
        return;
    }
    let screen = ctx.content_rect();
    ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("xm_growth_scrim")))
        .rect_filled(screen, 0.0, egui::Color32::from_rgba_unmultiplied(6, 10, 22, 105));

    let mut close_clicked = false;
    egui::Area::new(egui::Id::new("xm_rust_growth_workbench"))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            show_skinned_panel(
                ui, skin, catalog, "ui_skin_lacquer_gilt", egui::Margin::symmetric(18, 14),
                |ui, skin| {
                    let growth_w = (screen.width() - 48.0).clamp(760.0, 860.0);
                    ui.set_width(growth_w);
                    if paint_modal_scroll_header(
                        ui, skin, catalog, "ui_icon_growth",
                        "仙盟养成工坊 · 打造鉴定 / 燃烧潜能 / 点化 / 法器 / 专精",
                        "无等级定值品阶装备体系 · 7~10级宝石激潜 · 六点道途自由切换",
                        growth_w,
                    ) {
                        close_clicked = true;
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for (tab, lbl, w) in [
                            (GrowthTab::EquipmentAndGems, "装备定值与燃烧", 124.0),
                            (GrowthTab::ForgeWorkshop, "打造鉴定与材料库", 136.0),
                            (GrowthTab::Enlightenment, "装备点化共鸣", 112.0),
                            (GrowthTab::ArtifactRecharge, "十槽法器充能台", 126.0),
                            (GrowthTab::TalentRoutes, "6 点道途专精", 112.0),
                        ] {
                            let sel = state.active_tab == tab;
                            let bg = if sel { "ui_btn_chip_active_9slice" } else { "ui_btn_jade_9slice" };
                            let resp = skinned_button(ui, skin, catalog, bg, None, None, lbl, egui::vec2(w, 28.0), if sel { GOLD_HI } else { TEXT_PRIMARY }, 11.5, true);
                            let aid = match tab {
                                GrowthTab::EquipmentAndGems => "growth.tab_gems",
                                GrowthTab::ForgeWorkshop => "growth.tab_forge",
                                GrowthTab::Enlightenment => "growth.tab_enlightenment",
                                GrowthTab::ArtifactRecharge => "growth.tab_artifacts",
                                GrowthTab::TalentRoutes => "growth.tab_talents",
                            };
                            crate::ui::guide::register_ui_anchor(ui.ctx(), aid, resp.rect);
                            if tab == GrowthTab::EquipmentAndGems {
                                crate::ui::guide::register_ui_anchor(ui.ctx(), "growth.btn_potential_info", resp.rect);
                            } else if tab == GrowthTab::ArtifactRecharge {
                                crate::ui::guide::register_ui_anchor(ui.ctx(), "growth.btn_artifact_recharge", resp.rect);
                            }
                            if resp.clicked() {
                                state.active_tab = tab;
                            }
                        }
                    });
                    if !state.feedback_banner.is_empty() {
                        ui.add_space(3.0);
                        ui.colored_label(GOLD_HI, &state.feedback_banner);
                    }
                    ui.add_space(3.0);
                    paint_skinned_divider(ui, skin, catalog, 836.0);
                    ui.add_space(4.0);

                    let scroll_h = (ctx.content_rect().height() - 210.0).clamp(320.0, 460.0);
                    egui::ScrollArea::vertical().max_height(scroll_h).min_scrolled_height(scroll_h.min(410.0)).show(ui, |ui| {
                        match state.active_tab {
                            GrowthTab::EquipmentAndGems => {
                                render_equipment_tab(ui, state, catalog, skin, icon_cache.as_deref_mut(), outbound);
                            }
                            GrowthTab::ForgeWorkshop => {
                                render_forge_tab(ui, state, catalog, skin, icon_cache.as_deref_mut(), outbound);
                            }
                            GrowthTab::Enlightenment => {
                                render_enlightenment_tab(ui, state, catalog, skin, outbound);
                            }
                            GrowthTab::ArtifactRecharge => {
                                render_artifact_tab(ui, state, catalog, skin, icon_cache, outbound);
                            }
                            GrowthTab::TalentRoutes => {
                                render_talents_tab(ui, state, catalog, skin, outbound);
                            }
                        }
                    });
                },
            );
        });
    if close_clicked {
        *open = false;
    }
    render_growth_risk_modals(ctx, state, catalog, skin, outbound);
}

fn render_equipment_tab(
    ui: &mut egui::Ui,
    state: &mut GrowthPanelState,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    mut icon_cache: Option<&mut ItemIconCache>,
    outbound: &mut Vec<ClientMsg>,
) {
    let equipped = state.equipped_cards();
    let bag = state.bag_equip_cards();
    ui.horizontal(|ui| {
        ui.strong(format!(
            "已穿戴装备（{}/6） | 续燃灵药：×{} | 太虚定灵玉：×{}",
            equipped.len(),
            state.burn_renewal_elixir_count(),
            state.spirit_anchor_jade_count()
        ));
        if !equipped.is_empty()
            && skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "一键脱衣（验素白中衣）", egui::vec2(156.0, 24.0), JADE_HI, 11.0, true).clicked()
        {
            outbound.extend(state.request_unequip_all_to_plain_robe());
        }
    });
    ui.add_space(6.0);
    if equipped.is_empty() && bag.is_empty() {
        if paint_empty_state_medallion(
            ui,
            720.0,
            172.0,
            "锻",
            "尚未佩带神兵法宝",
            "初入仙途可先在「打造鉴定与材料库」铸造六部位胚件，鉴定显化天干品阶。",
            Some("前往打造工坊"),
        ) {
            state.active_tab = GrowthTab::ForgeWorkshop;
        }
    }
    for c in &equipped {
        ui.horizontal(|ui| {
            paint_equipment_icon(ui, icon_cache.as_deref_mut(), catalog, &c.appearance_id, c.grade, c.burn_active, !c.tradable, 28.0);
            render_tiangan_seal(ui, c.grade);
            let line = egui::RichText::new(format!(
                "[{}] {}（{} | {}） 定值 主:{} 副:{} | {}",
                c.slot_name, c.appearance_name, c.grade.zh_title(), grade_trade_badge(c.grade),
                c.primary_value, c.secondary_value, c.lifecycle_badge
            ))
            .color(if c.burn_active || c.potential_active { EMBER_HI } else { grade_color(c.grade) });
            if ui.selectable_label(state.selected_equip_id == Some(c.item_id), line).clicked() {
                state.selected_equip_id = Some(c.item_id);
            }
            if ui.small_button("卸下").clicked() {
                if let Ok(msg) = state.request_unequip_slot(c.slot) {
                    outbound.push(msg);
                }
            }
        });
    }

    if !bag.is_empty() {
        ui.separator();
        ui.label("背包装备（打造胚子先鉴定揭示品阶，同品同部位定值属性完全一致）：");
        for c in &bag {
            ui.horizontal(|ui| {
                paint_equipment_icon(ui, icon_cache.as_deref_mut(), catalog, &c.appearance_id, c.grade, c.burn_active, !c.tradable, 26.0);
                render_tiangan_seal(ui, c.grade);
                if !c.identified {
                    let floor_suffix = c
                        .guaranteed_min_grade
                        .map(|g| format!(" [保底≥{}]", g.zh_name()))
                        .unwrap_or_default();
                    if skinned_button(ui, skin, catalog, "ui_btn_cta_gold_9slice", None, None, &format!("鉴定胚子 [{}] {}{}", c.slot_name, c.appearance_name, floor_suffix), egui::vec2(248.0, 25.0), GOLD_HI, 11.0, true).clicked() {
                        if let Ok(msg) = state.request_identify_equipment(c.item_id) {
                            outbound.push(msg);
                        }
                    }
                } else if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, &format!("穿戴 [{}] {} ({})", c.slot_name, c.appearance_name, c.grade.zh_title()), egui::vec2(220.0, 25.0), TEXT_PRIMARY, 11.0, true).clicked() {
                    if let Ok(msg) = state.request_equip_item(c.item_id) {
                        outbound.push(msg);
                    }
                }
            });
        }
    }

    if let Some(sel) = state.selected_equip_card() {
        ui.separator();
        guofeng_card_frame(if sel.burn_active || sel.potential_active { EMBER_HI } else { grade_color(sel.grade) }).show(ui, |ui| {
            ui.colored_label(GOLD_HI, format!("当前目标：{}（样式 {} | 宝石 Lv{}）", sel.appearance_name, sel.style_tag, sel.gem_level));
            ui.colored_label(JADE_HI, &sel.fixed_stat_summary);
            ui.horizontal(|ui| {
                render_stat_bar(ui, "主定值", sel.primary_value, sel.primary_value.max(1), BORDER_GOLD, 150.0);
                render_stat_bar(ui, "副定值", sel.secondary_value, sel.secondary_value.max(1), JADE_HI, 150.0);
            });
        });
        ui.add_space(4.0);
        let next_lv = (sel.gem_level + 1).min(10);
        ui.horizontal_wrapped(|ui| {
            if sel.identified && !sel.burn_active
                && skinned_button(ui, skin, catalog, "ui_btn_cta_gold_9slice", None, None, "点燃燃烧 (+10% 属性)", egui::vec2(150.0, 26.0), GOLD_HI, 11.0, true).clicked()
            {
                let _ = state.open_burn_activation_modal(sel.item_id);
            }
            if sel.burn_active {
                let can_elixir = state.burn_renewal_elixir_count() > 0;
                if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, &format!("续燃灵药续期（已续 {} 期）", sel.burn_renewal_charges), egui::vec2(176.0, 26.0), JADE_HI, 11.0, can_elixir).clicked() {
                    if let Ok(msg) = state.request_renew_equipment_burn(sel.item_id) {
                        outbound.push(msg);
                    }
                }
            }
            if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, &format!("镶嵌下一级宝石 (Lv{next_lv})"), egui::vec2(162.0, 26.0), TEXT_PRIMARY, 11.0, true).clicked() {
                let gk = sel.gem_kind.unwrap_or(state.selected_gem_kind);
                if let Ok(msg) = state.request_socket_gem(sel.item_id, gk, next_lv) {
                    outbound.push(msg);
                }
            }
            if !sel.potential_active
                && skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "激活装备潜能 (Lv7~10)", egui::vec2(158.0, 26.0), EMBER_HI, 11.0, true).clicked()
            {
                let _ = state.open_potential_activation_modal(sel.item_id);
            }
            if sel.potential_active {
                let can_jade = state.spirit_anchor_jade_count() > 0;
                if skinned_button(ui, skin, catalog, "ui_btn_cta_gold_9slice", None, None, &format!("太虚定灵玉顺延（已续 {} 期）", sel.extension_charges), egui::vec2(186.0, 26.0), GOLD_HI, 11.0, can_jade).clicked() {
                    if let Ok(msg) = state.request_apply_spirit_anchor_jade(sel.item_id) {
                        outbound.push(msg);
                    }
                }
            }
        });
    }
}

pub fn render_growth_egui_frame(
    ctx: &egui::Context,
    state: &mut GrowthPanelState,
    outbound: &mut Vec<ClientMsg>,
) -> usize {
    apply_guofeng_theme(ctx);
    let raw_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))),
        ..Default::default()
    };
    let mut open = true;
    let mut output = ctx.run_ui(raw_input, |ui| {
        show_growth_window(ui.ctx(), &mut open, state, outbound);
    });
    let shapes = output.shapes.len();
    output.textures_delta.clear();
    shapes
}
