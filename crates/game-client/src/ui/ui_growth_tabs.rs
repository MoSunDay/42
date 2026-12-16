//! Pure-Rust WASM/Native `egui 0.36` Secondary Tabs & Risk Confirmation Modals
//! for the Declarative-Skinned Growth Workbench (`ui_growth.rs`).
//!
//! Covers: Forge Workshop (36 styles + procedural icons), Enlightenment 2/4/6 Resonance,
//! 10-Slot Artifact Same-Template Recharge (procedural icons), 6-Point Talent Routes,
//! and Lv6->7 Potential / Burn (+10%) Risk Confirmation Modals. Zero `?` tofu glyphs!

use game_data::{EnlightenmentSchool, EquipSlot, Grade, WeaponType};
use shared_proto::ClientMsg;

use crate::assets::catalog::AssetCatalog;
use crate::growth_panel::GrowthPanelState;
use crate::ui::equip_icon_ui::paint_equipment_icon;
use crate::ui::item_icon_cache::{paint_asset_icon, ItemIconCache};
use crate::ui::ui_forge_sacrifice::render_forge_sacrifice_card_with_icons;
use crate::ui::ui_skin::{
    paint_inline_emblem, paint_skinned_divider, show_skinned_panel, skinned_button, UiSkinCache,
};
use crate::ui::ui_theme::{GOLD_HI, JADE_HI, PVP_HI, TEXT_PRIMARY, TEXT_SECONDARY};


pub(crate) fn render_forge_tab(
    ui: &mut egui::Ui,
    state: &mut GrowthPanelState,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    mut icon_cache: Option<&mut ItemIconCache>,
    outbound: &mut Vec<ClientMsg>,
) {
    ui.strong(format!(
        "区域材料打造→鉴定唯一产出通道 | 九转续燃灵药库存：×{}",
        state.burn_renewal_elixir_count()
    ));
    ui.add_space(4.0);
    if let Some(ch) = state.char_snap.as_ref() {
        render_forge_sacrifice_card_with_icons(ui, ch, &state.data, catalog, icon_cache.as_deref_mut(), outbound);
        ui.add_space(4.0);
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        let all_sel = state.craft_slot_filter.is_none();
        let bg = if all_sel { "ui_btn_chip_active_9slice" } else { "ui_btn_jade_9slice" };
        let total_cnt = state.data.equipment_appearances.appearances.len();
        let all_lbl = format!("全部{total_cnt}款");
        if skinned_button(ui, skin, catalog, bg, None, None, &all_lbl, egui::vec2(86.0, 24.0), if all_sel { GOLD_HI } else { TEXT_PRIMARY }, 11.0, true).clicked() {
            state.craft_slot_filter = None;
            state.craft_weapon_filter = None;
        }
        for (sl, lbl) in [
            (EquipSlot::Armor, "铠甲"),
            (EquipSlot::Helmet, "头冠"),
            (EquipSlot::Weapon, "武器"),
            (EquipSlot::Belt, "腰带"),
            (EquipSlot::Boots, "战靴"),
            (EquipSlot::Necklace, "项链"),
        ] {
            let sel = state.craft_slot_filter == Some(sl);
            let bg = if sel { "ui_btn_chip_active_9slice" } else { "ui_btn_jade_9slice" };
            if skinned_button(ui, skin, catalog, bg, None, None, lbl, egui::vec2(56.0, 24.0), if sel { GOLD_HI } else { TEXT_PRIMARY }, 11.0, true).clicked() {
                state.craft_slot_filter = Some(sl);
            }
        }
    });
    ui.separator();
    let mats = state.material_stock_views();
    ui.horizontal_wrapped(|ui| {
        for m in &mats {
            ui.label(egui::RichText::new(format!("{}×{}", m.name, m.owned_count)).size(11.0).color(JADE_HI));
        }
    });
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.label("武器类型：");
        if ui.selectable_label(state.craft_weapon_filter.is_none(), "全系").clicked() {
            state.craft_weapon_filter = None;
        }
        for wt in WeaponType::all() {
            if ui.selectable_label(state.craft_weapon_filter == Some(wt), wt.zh_name()).clicked() {
                state.craft_weapon_filter = Some(wt);
                state.craft_slot_filter = Some(EquipSlot::Weapon);
            }
        }
        ui.separator();
        ui.label("检索：");
        ui.add(egui::TextEdit::singleline(&mut state.craft_search).desired_width(140.0).hint_text("套装/装备名"));
    });
    let kw = state.craft_search.trim().to_ascii_lowercase();
    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
        for rec in state.craft_recipe_views(state.craft_slot_filter) {
            if let Some(wf) = state.craft_weapon_filter {
                if rec.weapon_type != Some(wf) {
                    continue;
                }
            }
            if !kw.is_empty()
                && !rec.name.to_ascii_lowercase().contains(&kw)
                && !rec.set_name.to_ascii_lowercase().contains(&kw)
                && !rec.style_tag.to_ascii_lowercase().contains(&kw)
            {
                continue;
            }
            let req_str: String = rec
                .ingredients
                .iter()
                .map(|i| format!("{} {}/{}", i.material_name, i.owned, i.required))
                .collect::<Vec<_>>()
                .join(" · ");
            let wt_tag = rec.weapon_type.map(|w| format!("·{}", w.zh_name())).unwrap_or_default();
            ui.horizontal(|ui| {
                paint_equipment_icon(ui, icon_cache.as_deref_mut(), catalog, &rec.appearance_id, Grade::Bing, false, false, 28.0);
                ui.label(format!("[{}{wt_tag}] {}（{}）| {} | {}银", rec.slot_name, rec.name, rec.set_name, req_str, rec.craft_cost_silver));
                if skinned_button(
                    ui, skin, catalog, "ui_btn_cta_gold_9slice", Some("ui_btn_cta_gold_hover_9slice"),
                    None, "打造胚子", egui::vec2(76.0, 24.0), GOLD_HI, 11.0, rec.can_craft,
                ).clicked() {
                    if let Ok(msg) = state.request_craft_equipment(&rec.appearance_id) {
                        outbound.push(msg);
                    }
                }
            });
            ui.add_space(2.0);
        }
    });
}

pub(crate) fn render_enlightenment_tab(
    ui: &mut egui::Ui,
    state: &mut GrowthPanelState,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
) {
    ui.strong("装备点化流派与 2/4/6 件套共鸣：");
    for res in state.enlightenment_resonances() {
        let tiers: Vec<String> = res.active_tiers.iter().map(|(_, s)| s.clone()).collect();
        ui.label(format!(
            "• {}：已装备 {} 件 {}",
            res.school_name,
            res.equipped_pieces,
            if tiers.is_empty() { "（未激活套装）".to_string() } else { tiers.join(" | ") }
        ));
    }
    ui.separator();
    ui.horizontal(|ui| {
        for (sc, label) in [
            (EnlightenmentSchool::Yanyang, "炎阳"),
            (EnlightenmentSchool::Jifeng, "疾风"),
            (EnlightenmentSchool::Qinglian, "青莲"),
            (EnlightenmentSchool::Youming, "幽冥"),
        ] {
            let sel = state.selected_enlighten_school == sc;
            let bg = if sel { "ui_btn_chip_active_9slice" } else { "ui_btn_jade_9slice" };
            if skinned_button(ui, skin, catalog, bg, None, None, label, egui::vec2(64.0, 26.0), if sel { GOLD_HI } else { TEXT_PRIMARY }, 11.5, true).clicked() {
                state.selected_enlighten_school = sc;
            }
        }
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        for g in [Grade::Ding, Grade::Bing, Grade::Yi, Grade::Jia] {
            let sel = state.selected_enlighten_grade == g;
            let bg = if sel { "ui_btn_chip_active_9slice" } else { "ui_btn_jade_9slice" };
            if skinned_button(ui, skin, catalog, bg, None, None, &format!("{}灵石", g.zh_title()), egui::vec2(78.0, 26.0), if sel { GOLD_HI } else { TEXT_PRIMARY }, 11.0, true).clicked() {
                state.selected_enlighten_grade = g;
            }
        }
    });
    ui.add_space(6.0);
    if let Some(eid) = state.selected_equip_id {
        if skinned_button(
            ui, skin, catalog, "ui_btn_cta_gold_9slice", Some("ui_btn_cta_gold_hover_9slice"),
            Some("ui_emblem_lotus"), "消耗灵石进行点化洗练", egui::vec2(196.0, 30.0), GOLD_HI, 12.0, true,
        ).clicked() {
            if let Ok(msg) = state.request_enlighten(eid, state.selected_enlighten_school, state.selected_enlighten_grade) {
                outbound.push(msg);
            }
        }
    } else {
        ui.label(egui::RichText::new("请先在「装备定值与燃烧」页签选中一件已穿戴装备。").size(11.0).color(TEXT_SECONDARY));
    }
}

pub(crate) fn render_artifact_tab(
    ui: &mut egui::Ui,
    state: &mut GrowthPanelState,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    mut icon_cache: Option<&mut ItemIconCache>,
    outbound: &mut Vec<ClientMsg>,
) {
    ui.strong("左侧 10 槽法器进度 | 右侧同名法器一键充能台");
    #[allow(clippy::type_complexity)]
    let slots: Vec<Option<(u8, String, String, Grade, u16, u16)>> = state
        .artifact_ten_slots()
        .iter()
        .enumerate()
        .map(|(idx, opt)| {
            opt.map(|a| {
                let spec = state.data.artifact(&a.artifact_id);
                let name = spec.map(|s| s.name.clone()).unwrap_or_else(|| a.artifact_id.clone());
                let aid = spec.map(|s| s.asset_id.clone()).unwrap_or_else(|| "item_donghuang_bell".into());
                (idx as u8, name, aid, a.grade, a.charges, a.max_charges)
            })
        })
        .collect();

    for (idx, item) in slots.iter().enumerate() {
        ui.horizontal(|ui| {
            let (label, aid, grade, tip_spec) = match item {
                Some((_, name, aid, grade, cur, max)) => {
                    let sp = state.artifact_ten_slots()[idx].and_then(|a| state.data.artifact(&a.artifact_id));
                    (format!("槽位 {} · {} [充能 {}/{}]", idx + 1, name, cur, max), aid.as_str(), *grade, sp.map(|s| (s, *grade, *cur, *max)))
                }
                None => (format!("槽位 {} · (空)", idx + 1), "item_spirit_crystal", Grade::Wu, None),
            };
            paint_asset_icon(ui, icon_cache.as_deref_mut(), catalog, aid, grade, 24.0);
            let resp = ui.selectable_label(state.selected_artifact_slot == idx as u8, label);
            if let Some((sp, gr, cur, max)) = tip_spec {
                let m = crate::ui::ui_battle_tooltip::build_artifact_spec_tooltip_model(sp, gr, cur, max);
                crate::ui::ui_battle_tooltip::show_instant_widget_tooltip(&resp, 296.0, |tip_ui| {
                    crate::ui::ui_battle_tooltip::render_artifact_hover_tooltip(tip_ui, &m);
                });
            }
            if resp.clicked() {
                state.selected_artifact_slot = idx as u8;
            }
        });
    }

    ui.separator();
    let matches = state.matching_recharge_sacrifices(state.selected_artifact_slot);
    ui.label(format!("背包可消耗同名充能本体（共 {} 件）：", matches.len()));
    for opt in matches {
        if skinned_button(
            ui, skin, catalog, "ui_btn_jade_9slice", None, None,
            &format!("消耗 {} ({}) -> 充能 +{}", opt.name, opt.grade.zh_title(), opt.charge_gain),
            egui::vec2(280.0, 26.0), GOLD_HI, 11.0, true,
        ).clicked() {
            if let Ok(msg) = state.request_recharge_artifact(state.selected_artifact_slot, opt.sacrifice_item_id) {
                outbound.push(msg);
            }
        }
    }
}

pub(crate) fn render_talents_tab(
    ui: &mut egui::Ui,
    state: &mut GrowthPanelState,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
) {
    let used = state.draft_points_used();
    let cap = state.data.classes.bonus_skill_points;
    ui.strong(format!("道途专精加点（已分配 {used}/{cap} 点，零练级自由洗点）"));
    ui.add_space(4.0);
    for node in state.talent_nodes() {
        ui.horizontal(|ui| {
            ui.label(format!("{} ({}/{}) — {}", node.name, node.current_rank, node.max_rank, node.description));
            if let Some(ex) = &node.blocked_by_exclusive {
                ui.colored_label(egui::Color32::GRAY, format!("与【{ex}】互斥"));
            } else {
                if ui.add_enabled(node.can_decrement, egui::Button::new("-")).clicked() {
                    state.decrement_talent(&node.talent_id);
                }
                if ui.add_enabled(node.can_increment, egui::Button::new("+")).clicked() {
                    let _ = state.increment_talent(&node.talent_id);
                }
            }
        });
    }
    ui.add_space(6.0);
    if skinned_button(
        ui, skin, catalog, "ui_btn_cta_gold_9slice", Some("ui_btn_cta_gold_hover_9slice"),
        Some("ui_emblem_sword_crest"), "应用 6 点道途专精方案", egui::vec2(196.0, 32.0), GOLD_HI, 12.0, true,
    ).clicked() {
        outbound.push(state.build_allocate_talents_msg());
    }
}

pub(crate) fn render_growth_risk_modals(
    ctx: &egui::Context,
    state: &mut GrowthPanelState,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
) {
    if let Some(mut modal) = state.potential_modal.clone() {
        let mut close_modal = false;
        let mut confirm_clicked = false;
        egui::Area::new(egui::Id::new("xm_growth_potential_modal"))
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .order(egui::Order::Tooltip)
            .show(ctx, |ui| {
                show_skinned_panel(ui, skin, catalog, "ui_login_card_frame", egui::Margin::symmetric(18, 14), |ui, skin| {
                    ui.set_width(440.0);
                    ui.horizontal(|ui| {
                        paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 16.0);
                        ui.label(egui::RichText::new("[高风险警示] 激活装备潜能").size(14.5).strong().color(PVP_HI));
                    });
                    paint_skinned_divider(ui, skin, catalog, 440.0);
                    ui.colored_label(GOLD_HI, &modal.guidance_banner);
                    ui.colored_label(PVP_HI, &modal.warning_text);
                    ui.checkbox(&mut modal.risk_acknowledged, "我已知晓：激活潜能后本次帮战结束将销毁该装备（仅甲品太虚定灵玉可顺延）");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if skinned_button(ui, skin, catalog, "ui_btn_cta_gold_9slice", None, None, "确认激活潜能", egui::vec2(126.0, 28.0), GOLD_HI, 12.0, modal.risk_acknowledged).clicked() {
                            confirm_clicked = true;
                        }
                        if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "取消", egui::vec2(76.0, 28.0), TEXT_PRIMARY, 11.5, true).clicked() {
                            close_modal = true;
                        }
                    });
                });
            });
        if close_modal {
            state.potential_modal = None;
        } else {
            state.potential_modal = Some(modal);
            if confirm_clicked {
                if let Ok(msg) = state.confirm_potential_activation_modal() {
                    outbound.push(msg);
                }
            }
        }
    }

    if let Some(mut modal) = state.burn_modal.clone() {
        let mut close_modal = false;
        let mut confirm_clicked = false;
        egui::Area::new(egui::Id::new("xm_growth_burn_modal"))
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .order(egui::Order::Tooltip)
            .show(ctx, |ui| {
                show_skinned_panel(ui, skin, catalog, "ui_login_card_frame", egui::Margin::symmetric(18, 14), |ui, skin| {
                    ui.set_width(440.0);
                    ui.horizontal(|ui| {
                        paint_inline_emblem(ui, skin, catalog, "ui_emblem_sword_crest", 16.0);
                        ui.label(egui::RichText::new("[燃烧确认] 点燃装备 +10% · 世界级帮战枯萎").size(14.5).strong().color(PVP_HI));
                    });
                    paint_skinned_divider(ui, skin, catalog, 440.0);
                    ui.colored_label(GOLD_HI, format!("目标装备：[{}] {}", modal.grade.zh_title(), modal.equip_name));
                    ui.colored_label(PVP_HI, &modal.warning_text);
                    ui.checkbox(&mut modal.risk_acknowledged, "我已知晓：燃烧 +10% 属性在世界级帮战后自动枯萎，需【九转续燃灵药】续期");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if skinned_button(ui, skin, catalog, "ui_btn_cta_gold_9slice", None, None, "确认点燃燃烧", egui::vec2(126.0, 28.0), GOLD_HI, 12.0, modal.risk_acknowledged).clicked() {
                            confirm_clicked = true;
                        }
                        if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "取消", egui::vec2(76.0, 28.0), TEXT_PRIMARY, 11.5, true).clicked() {
                            close_modal = true;
                        }
                    });
                });
            });
        if close_modal {
            state.burn_modal = None;
        } else {
            state.burn_modal = Some(modal);
            if confirm_clicked {
                if let Ok(msg) = state.confirm_burn_activation() {
                    outbound.push(msg);
                }
            }
        }
    }
}
