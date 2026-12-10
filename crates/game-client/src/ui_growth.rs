//! Native `egui 0.36` UI for Equipment (C->S), 6->7 Gem Potential Warning Modal,
//! S-Grade Taixu Spirit Anchor Jade Renewal, Enlightenment 2/4/6 Resonance,
//! 10-Slot Artifact Same-Template Recharge Workbench, and Fixed 6-Point Talent Routes.

use game_data::{EnlightenmentSchool, Grade};
use shared_proto::ClientMsg;

use crate::growth_panel::{GrowthPanelState, GrowthTab};

pub fn render_growth_egui_frame(
    ctx: &egui::Context,
    state: &mut GrowthPanelState,
    outbound: &mut Vec<ClientMsg>,
) -> usize {
    let raw_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 720.0),
        )),
        ..Default::default()
    };

    let mut output = ctx.run_ui(raw_input, |ui| {
        egui::Window::new("仙盟问道 · 角色养成 / 潜能锻造 / 法器充能台").show(ui.ctx(), |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(
                    &mut state.active_tab,
                    GrowthTab::EquipmentAndGems,
                    "装备与宝石潜能",
                );
                ui.selectable_value(&mut state.active_tab, GrowthTab::Enlightenment, "装备点化共鸣");
                ui.selectable_value(
                    &mut state.active_tab,
                    GrowthTab::ArtifactRecharge,
                    "十槽法器与同名充能台",
                );
                ui.selectable_value(&mut state.active_tab, GrowthTab::TalentRoutes, "6 点道途专精");
            });
            if !state.feedback_banner.is_empty() {
                ui.colored_label(egui::Color32::GOLD, &state.feedback_banner);
            }
            ui.separator();

            match state.active_tab {
                GrowthTab::EquipmentAndGems => {
                    let equipped = state.equipped_cards();
                    let bag = state.bag_equip_cards();
                    ui.strong(format!(
                        "已穿戴装备（{}/6） | 背包 S 级【太虚定灵玉】：{} 枚",
                        equipped.len(),
                        state.spirit_anchor_jade_count()
                    ));
                    for c in &equipped {
                        let line = format!(
                            "[{}] {}（{:?}品 | {}） 主:{}({}~{} {}%) 副:{}({}~{} {}%) | {}",
                            c.slot_name,
                            c.name,
                            c.grade,
                            if c.tradable { "A+可交易" } else { "绑定" },
                            c.primary_value,
                            c.primary_range.0,
                            c.primary_range.1,
                            c.primary_percentile,
                            c.secondary_value,
                            c.secondary_range.0,
                            c.secondary_range.1,
                            c.secondary_percentile,
                            c.lifecycle_badge
                        );
                        if ui
                            .selectable_label(state.selected_equip_id == Some(c.item_id), line)
                            .clicked()
                        {
                            state.selected_equip_id = Some(c.item_id);
                        }
                    }

                    if !bag.is_empty() {
                        ui.separator();
                        ui.label("背包装备（点击穿戴替换）：");
                        for c in &bag {
                            if ui
                                .button(format!("穿戴 [{}] {} ({:?}品)", c.slot_name, c.name, c.grade))
                                .clicked()
                            {
                                if let Ok(msg) = state.request_equip_item(c.item_id) {
                                    outbound.push(msg);
                                }
                            }
                        }
                    }

                    if let Some(sel) = state.selected_equip_card() {
                        ui.separator();
                        ui.strong(format!(
                            "当前锻造目标：{}（边框 {} | 宝石 Lv{}）",
                            sel.name, sel.frame_atlas_key, sel.gem_level
                        ));
                        let next_lv = (sel.gem_level + 1).min(10);
                        ui.horizontal(|ui| {
                            if ui
                                .button(format!("镶嵌下一级宝石 (Lv{next_lv})"))
                                .clicked()
                            {
                                let gk = sel.gem_kind.unwrap_or(state.selected_gem_kind);
                                if let Ok(msg) = state.request_socket_gem(sel.item_id, gk, next_lv) {
                                    outbound.push(msg);
                                }
                            }
                            if !sel.potential_active && ui.button("激活装备潜能 (解锁 Lv7~10)").clicked() {
                                let _ = state.open_potential_activation_modal(sel.item_id);
                            }
                            if sel.potential_active {
                                let can_jade = state.spirit_anchor_jade_count() > 0;
                                if ui
                                    .add_enabled(
                                        can_jade,
                                        egui::Button::new(format!(
                                            "喂食【太虚定灵玉】顺延销毁（已顺延 {} 期）",
                                            sel.extension_charges
                                        )),
                                    )
                                    .clicked()
                                {
                                    if let Ok(msg) = state.request_apply_spirit_anchor_jade(sel.item_id) {
                                        outbound.push(msg);
                                    }
                                }
                            }
                        });
                    }
                }
                GrowthTab::Enlightenment => {
                    ui.strong("装备点化流派与 2/4/6 件套共鸣：");
                    for res in state.enlightenment_resonances() {
                        let tiers: Vec<String> =
                            res.active_tiers.iter().map(|(_, s)| s.clone()).collect();
                        ui.label(format!(
                            "• {}：已装备 {} 件 {}",
                            res.school_name,
                            res.equipped_pieces,
                            if tiers.is_empty() {
                                "（未激活套装）".to_string()
                            } else {
                                tiers.join(" | ")
                            }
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
                            ui.selectable_value(&mut state.selected_enlighten_school, sc, label);
                        }
                    });
                    ui.horizontal(|ui| {
                        for g in [Grade::C, Grade::B, Grade::A, Grade::S] {
                            ui.selectable_value(
                                &mut state.selected_enlighten_grade,
                                g,
                                format!("{g:?} 级灵石"),
                            );
                        }
                    });
                    if let Some(eid) = state.selected_equip_id {
                        if ui.button("消耗灵石进行点化洗练").clicked() {
                            if let Ok(msg) = state.request_enlighten(
                                eid,
                                state.selected_enlighten_school,
                                state.selected_enlighten_grade,
                            ) {
                                outbound.push(msg);
                            }
                        }
                    }
                }
                GrowthTab::ArtifactRecharge => {
                    ui.strong("左侧 10 槽法器进度 | 右侧同名法器一键充能台");
                    let slots: Vec<Option<(u8, String, u16, u16)>> = state
                        .artifact_ten_slots()
                        .iter()
                        .enumerate()
                        .map(|(idx, opt)| {
                            opt.map(|a| {
                                let name = state
                                    .data
                                    .artifact(&a.artifact_id)
                                    .map(|s| s.name.clone())
                                    .unwrap_or_else(|| a.artifact_id.clone());
                                (idx as u8, name, a.charges, a.max_charges)
                            })
                        })
                        .collect();

                    for (idx, item) in slots.iter().enumerate() {
                        let label = match item {
                            Some((_, name, cur, max)) => {
                                format!("槽位 {} · {} [充能 {}/{}]", idx + 1, name, cur, max)
                            }
                            None => format!("槽位 {} · (空)", idx + 1),
                        };
                        if ui
                            .selectable_label(state.selected_artifact_slot == idx as u8, label)
                            .clicked()
                        {
                            state.selected_artifact_slot = idx as u8;
                        }
                    }

                    ui.separator();
                    let matches = state.matching_recharge_sacrifices(state.selected_artifact_slot);
                    ui.label(format!(
                        "背包可消耗同名充能本体（共 {} 件）：",
                        matches.len()
                    ));
                    for opt in matches {
                        if ui
                            .button(format!(
                                "消耗 {} ({:?}品) -> 充能 +{}",
                                opt.name, opt.grade, opt.charge_gain
                            ))
                            .clicked()
                        {
                            if let Ok(msg) = state.request_recharge_artifact(
                                state.selected_artifact_slot,
                                opt.sacrifice_item_id,
                            ) {
                                outbound.push(msg);
                            }
                        }
                    }
                }
                GrowthTab::TalentRoutes => {
                    let used = state.draft_points_used();
                    let cap = state.data.classes.bonus_skill_points;
                    ui.strong(format!("道途专精加点（已分配 {used}/{cap} 点，零练级自由洗点）"));
                    let nodes = state.talent_nodes();
                    for node in nodes {
                        ui.horizontal(|ui| {
                            ui.label(format!(
                                "{} ({}/{}) — {}",
                                node.name, node.current_rank, node.max_rank, node.description
                            ));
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
                    if ui.button("应用 6 点道途专精方案").clicked() {
                        outbound.push(state.build_allocate_talents_msg());
                    }
                }
            }
        });

        // High-Risk Lv6->7 Potential Activation Confirmation Modal
        if let Some(mut modal) = state.potential_modal.clone() {
            let mut close_modal = false;
            let mut confirm_clicked = false;
            egui::Window::new("⚠ 高风险警示 · 激活装备潜能").show(ui.ctx(), |ui| {
                ui.colored_label(egui::Color32::YELLOW, &modal.guidance_banner);
                ui.colored_label(egui::Color32::LIGHT_RED, &modal.warning_text);
                ui.checkbox(
                    &mut modal.risk_acknowledged,
                    "我已知晓：激活潜能后本次帮战结束将销毁该装备（仅 S 级太虚定灵玉可顺延）",
                );
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(modal.risk_acknowledged, egui::Button::new("确认激活潜能"))
                        .clicked()
                    {
                        confirm_clicked = true;
                    }
                    if ui.button("取消").clicked() {
                        close_modal = true;
                    }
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
    });

    let shapes = output.shapes.len();
    output.textures_delta.clear();
    shapes
}
