//! Pure-Rust WASM/Native `egui 0.36` Bing+ Free Market (with Live 3D Full-Body Try-On Turntable)
//! and Guild War Settlement Report Modal (`ui_social.rs` companion module).
//! Zero static PNGs, zero `?` tofu glyphs!

use shared_proto::ClientMsg;

use crate::assets::catalog::AssetCatalog;
use crate::social_panel::{MarketGradeFilter, SocialPanelState};
use game_data::WeaponType;
use crate::ui::equip_icon_ui::paint_equipment_icon;
use crate::ui::item_icon_cache::{paint_asset_icon, ItemIconCache};
use crate::ui::typography::{format_grouped_u64, rich_heading_in, rich_numeric_in};
use crate::ui::ui_guofeng_art::{paint_empty_state_medallion, paint_stage_pedestal_backdrop};
use crate::ui::ui_skin::{
    paint_inline_emblem, paint_skinned_divider, show_skinned_panel, skinned_button, UiSkinCache,
};
use crate::ui_theme::{
    grade_color, grade_trade_badge, guofeng_card_frame, render_tiangan_seal, BORDER_GOLD,
    GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

fn category_icon_asset(category: &str) -> &'static str {
    if category.contains("法器") {
        "item_donghuang_bell"
    } else if category.contains("灵兽") || category.contains("宠") {
        "pet_paopao"
    } else if category.contains("宝石") {
        "gem_chiyang"
    } else {
        "item_qingfeng_sword"
    }
}

pub(crate) fn render_market_aplus_tab(
    ui: &mut egui::Ui,
    state: &mut SocialPanelState,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    mut icon_cache: Option<&mut ItemIconCache>,
    outbound: &mut Vec<ClientMsg>,
) {
    ui.strong(format!(
        "自由交易行（铁律：仅限丙/乙/甲品流通，戊/丁品系统绑定） | 当前银两：{}",
        state.self_silver()
    ));
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(5.0, 4.0);
        for (flt, lbl, w) in [
            (MarketGradeFilter::AllAPlus, "全部可交易(丙+)", 118.0),
            (MarketGradeFilter::GradeBing, "仅丙品", 64.0),
            (MarketGradeFilter::GradeA, "仅乙品", 64.0),
            (MarketGradeFilter::GradeS, "仅甲品", 64.0),
        ] {
            let sel = state.market_grade_filter == flt;
            let bg = if sel { "ui_btn_chip_active_9slice" } else { "ui_btn_jade_9slice" };
            if skinned_button(ui, skin, catalog, bg, None, None, lbl, egui::vec2(w, 24.0), if sel { GOLD_HI } else { TEXT_PRIMARY }, 11.0, true).clicked() {
                state.market_grade_filter = flt;
            }
        }
        ui.add(egui::TextEdit::singleline(&mut state.market_keyword).desired_width(140.0).hint_text("检索关键词…"));
        if skinned_button(ui, skin, catalog, "ui_btn_cta_gold_9slice", None, None, "搜索", egui::vec2(58.0, 24.0), GOLD_HI, 11.0, true).clicked() {
            outbound.push(state.request_market_query());
        }
    });
    ui.add_space(3.0);
    ui.horizontal_wrapped(|ui| {
        ui.label("武器类型：");
        if ui.selectable_label(state.market_weapon_filter.is_none(), "全系").clicked() {
            state.market_weapon_filter = None;
        }
        for wt in WeaponType::all() {
            if ui.selectable_label(state.market_weapon_filter == Some(wt), wt.zh_name()).clicked() {
                state.market_weapon_filter = Some(wt);
            }
        }
        ui.separator();
        ui.label("外观套装：");
        let sets = state.data.equipment_sets();
        let cur_lbl = state
            .market_style_filter
            .as_deref()
            .and_then(|tag| sets.iter().find(|s| s.style_tag == tag).map(|s| s.set_name.as_str()))
            .unwrap_or("全部52套");
        egui::ComboBox::from_id_salt("market_set_filter_combo")
            .selected_text(cur_lbl)
            .width(150.0)
            .show_ui(ui, |ui| {
                if ui.selectable_label(state.market_style_filter.is_none(), "全部套装").clicked() {
                    state.market_style_filter = None;
                }
                for s in &sets {
                    let sel = state.market_style_filter.as_deref() == Some(s.style_tag.as_str());
                    if ui.selectable_label(sel, &s.set_name).clicked() {
                        state.market_style_filter = Some(s.style_tag.clone());
                    }
                }
            });
    });

    if let Some(preview) = state.tryon_preview.clone() {
        ui.add_space(4.0);
        guofeng_card_frame(grade_color(preview.grade)).show(ui, |ui| {
            ui.horizontal(|ui| {
                // Real-time 3D full-body turntable raster preview cached as egui GPU texture!
                let (rect, _) = ui.allocate_exact_size(egui::vec2(132.0, 168.0), egui::Sense::hover());
                paint_stage_pedestal_backdrop(ui.painter(), rect, grade_color(preview.grade), ui.ctx().input(|i| i.time) as f32);
                if let (Some(cache), Some(cat)) = (icon_cache.as_deref_mut(), catalog) {
                    if let Some(tid) = cache.ensure_tryon_preview(ui.ctx(), cat, &preview, 160, 208) {
                        ui.painter().image(
                            tid,
                            rect.shrink(2.0),
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            egui::Color32::WHITE,
                        );
                    }
                }
                ui.painter().rect_stroke(rect, 5.0, egui::Stroke::new(1.2, grade_color(preview.grade)), egui::StrokeKind::Inside);
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        render_tiangan_seal(ui, preview.grade);
                        ui.colored_label(
                            GOLD_HI,
                            format!("[3D 上身试穿] {}", preview.preview_title),
                        );
                    });
                    ui.label(
                        egui::RichText::new(format!(
                            "风格 {} · 视角 {:.0}° · 售价 {} 银两（试穿不扣费、不改实际穿戴）",
                            preview.style_tag, preview.yaw_deg, preview.price_silver
                        ))
                        .size(11.0)
                        .color(JADE_HI),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, Some("ui_emblem_rotate"), "左转 45°", egui::vec2(88.0, 26.0), TEXT_PRIMARY, 11.0, true).clicked() {
                            state.rotate_market_tryon(-45.0);
                        }
                        if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, Some("ui_emblem_rotate"), "右转 45°", egui::vec2(88.0, 26.0), TEXT_PRIMARY, 11.0, true).clicked() {
                            state.rotate_market_tryon(45.0);
                        }
                        if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "关闭试穿", egui::vec2(76.0, 26.0), TEXT_SECONDARY, 11.0, true).clicked() {
                            state.clear_market_tryon();
                        }
                    });
                });
            });
        });
    }

    ui.separator();
    ui.strong("在售自由交易商品：");
    let cards = state.market_listing_cards();
    if cards.is_empty() {
        ui.label(egui::RichText::new("当前筛选条件下暂无在售挂单，可切换品阶或上架背包丙+珍品。").size(11.0).color(TEXT_SECONDARY));
    }
    if cards.is_empty() {
        paint_empty_state_medallion(
            ui,
            620.0,
            136.0,
            "商",
            "仙盟珍宝坊暂空",
            "可切换天干品阶/风格筛选，或从下方将背包丙品及以上珍品上架寄售。",
            None,
        );
    }
    for card in cards {
        guofeng_card_frame(grade_color(card.grade)).show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some(ref app_id) = card.appearance_id {
                    paint_equipment_icon(ui, icon_cache.as_deref_mut(), catalog, app_id, card.grade, false, false, 34.0);
                } else {
                    paint_asset_icon(ui, icon_cache.as_deref_mut(), catalog, category_icon_asset(card.category), card.grade, 34.0);
                }
                render_tiangan_seal(ui, card.grade);
                ui.vertical(|ui| {
                    ui.label(rich_heading_in(ui.ctx(), format!("[{}] {}", card.category, card.title), 12.0, grade_color(card.grade)));
                    ui.horizontal(|ui| {
                        ui.colored_label(TEXT_SECONDARY, format!("卖家 · {}", card.seller_name));
                        ui.separator();
                        ui.label(rich_numeric_in(ui.ctx(), format!("{} 银两", format_grouped_u64(card.price_silver)), 11.5, GOLD_HI));
                    });
                });
            if card.appearance_id.is_some()
                && skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, Some("ui_emblem_lotus"), "3D试穿", egui::vec2(76.0, 24.0), JADE_HI, 11.0, true).clicked()
            {
                let _ = state.start_market_tryon(card.listing_id, false);
            }
            if card.is_mine {
                if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "撤单", egui::vec2(56.0, 24.0), PVP_HI, 11.0, true).clicked() {
                    if let Ok(msg) = state.request_cancel_listing(card.listing_id) {
                        outbound.push(msg);
                    }
                }
            } else if skinned_button(ui, skin, catalog, "ui_btn_cta_gold_9slice", None, None, "立即购买", egui::vec2(76.0, 24.0), GOLD_HI, 11.0, true).clicked() {
                if let Ok(msg) = state.request_buy_listing(card.listing_id) {
                    outbound.push(msg);
                }
            }
            });
        });
        ui.add_space(3.0);
    }

    ui.separator();
    ui.horizontal(|ui| {
        ui.strong("我的背包装备/法器/召唤兽上架区（戊/丁绑定自动置灰禁售）：");
        ui.label("上架定价(银两)：");
        ui.add(egui::DragValue::new(&mut state.list_price_draft).range(100..=99_999_999).speed(500));
    });
    for item in state.listable_bag_items() {
        guofeng_card_frame(if item.can_list { grade_color(item.grade) } else { BORDER_GOLD }).show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some(ref app_id) = item.appearance_id {
                    paint_equipment_icon(ui, icon_cache.as_deref_mut(), catalog, app_id, item.grade, false, !item.tradable, 26.0);
                } else {
                    paint_asset_icon(ui, icon_cache.as_deref_mut(), catalog, category_icon_asset(item.category), item.grade, 26.0);
                }
                render_tiangan_seal(ui, item.grade);
                ui.colored_label(
                    grade_color(item.grade),
                    format!(
                        "[{}] {} ({} | {})",
                        item.category,
                        item.name,
                        item.grade.zh_title(),
                        if item.can_list { grade_trade_badge(item.grade) } else { "[绑定禁售]" }
                    ),
                );
                if item.can_list {
                    if skinned_button(ui, skin, catalog, "ui_btn_cta_gold_9slice", None, None, &format!("以 {} 银两上架", state.list_price_draft), egui::vec2(138.0, 24.0), GOLD_HI, 11.0, true).clicked() {
                        let price = state.list_price_draft;
                        if let Ok(msg) = state.request_list_item(item.item_id, price) {
                            outbound.push(msg);
                        }
                    }
                } else if let Some(reason) = &item.blocked_reason {
                    ui.colored_label(egui::Color32::GRAY, reason);
                }
            });
        });
    }
}

pub(crate) fn render_war_settlement_modal(
    ctx: &egui::Context,
    state: &mut SocialPanelState,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
) {
    let Some(report) = state.war_settlement_modal.clone() else {
        return;
    };
    let mut dismiss = false;
    egui::Area::new(egui::Id::new("xm_social_war_settlement_modal"))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .order(egui::Order::Tooltip)
        .show(ctx, |ui| {
            show_skinned_panel(ui, skin, catalog, "ui_login_card_frame", egui::Margin::symmetric(18, 14), |ui, skin| {
                ui.set_width(480.0);
                ui.horizontal(|ui| {
                    paint_inline_emblem(ui, skin, catalog, "ui_emblem_sword_crest", 16.0);
                    ui.label(egui::RichText::new(format!("第 {} 期帮战结算战报", report.war_epoch)).size(15.0).strong().color(GOLD_HI));
                });
                paint_skinned_divider(ui, skin, catalog, 480.0);
                ui.colored_label(
                    GOLD_HI,
                    format!("全服潜能结算：销毁 {} 件 | 太虚定灵玉顺延 {} 件", report.destroyed_count, report.extended_count),
                );
                ui.separator();
                ui.label("领地占领结果：");
                for (mid, _, gname) in &report.map_winners {
                    ui.label(format!("  • [{mid}] 归属【{gname}】（享单向宣战特权）"));
                }
                if !report.personal_items.is_empty() {
                    ui.separator();
                    ui.label("个人潜能装备结算明细：");
                    for item in &report.personal_items {
                        if item.destroyed {
                            ui.colored_label(PVP_HI, format!("  [已销毁] {} — 潜能耗尽已销毁", item.equip_name));
                        } else {
                            ui.colored_label(
                                SAFE_HI,
                                format!("  [已护佑] {} — 太虚定灵玉护佑顺延（剩余顺延 {} 期）", item.equip_name, item.remaining_extensions),
                            );
                        }
                    }
                }
                ui.add_space(6.0);
                if skinned_button(ui, skin, catalog, "ui_btn_cta_gold_9slice", None, None, "知悉并关闭战报", egui::vec2(140.0, 28.0), GOLD_HI, 12.0, true).clicked() {
                    dismiss = true;
                }
            });
        });
    if dismiss {
        state.dismiss_war_settlement_modal();
    }
}
