//! Full 63-NPC Safe-Zone Humanized Bond Roster modal with map/sect/keyword filtering and
//! one-click Auto-Navigate directly to any NPC across all safe zones.

use game_data::{ClassId, GameData};
use shared_proto::ClientMsg;

use crate::assets::catalog::AssetCatalog;
use crate::ui::guide::{resolve_npc_auto_nav_target, AutoNavigateTarget};
use crate::ui::ui_skin::{paint_inline_emblem, show_skinned_panel, skinned_button, UiSkinCache};
use crate::ui::ui_theme::{
    BG_CARD, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI, GOLD_HI, JADE_HI, SAFE_HI, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

use super::state::NpcBondUiState;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NpcRosterAction {
    AutoNavigateNpc(AutoNavigateTarget),
}

#[allow(clippy::too_many_arguments)]
pub fn show_npc_roster_window(
    ctx: &egui::Context,
    state: &mut NpcBondUiState,
    game_data: &GameData,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
    actions: &mut Vec<NpcRosterAction>,
) {
    if !state.roster_open {
        return;
    }
    let mut keep_open = true;
    egui::Area::new(egui::Id::new("xm_rust_npc_roster_modal"))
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
                    ui.set_width(780.0);
                    ui.set_max_height(520.0);

                    // Header
                    ui.horizontal(|ui| {
                        paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 16.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "九州拟人道友名录（共 {} 位安全区道友）",
                                game_data.npcs.npcs.len()
                            ))
                            .size(15.5)
                            .strong()
                            .color(GOLD_HI),
                        );
                        ui.label(
                            egui::RichText::new(format!(
                                "今日结交：{}/{} · 对齐评级：{}",
                                state.talked_today_count,
                                state.daily_talk_limit.max(10),
                                state.player_rating_label
                            ))
                            .size(11.0)
                            .strong()
                            .color(JADE_HI),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if skinned_button(
                                ui, skin, catalog, "ui_btn_jade_9slice", None, None, "关闭",
                                egui::vec2(52.0, 24.0), TEXT_PRIMARY, 11.0, true,
                            ).clicked() {
                                keep_open = false;
                            }
                        });
                    });

                    ui.add_space(6.0);
                    // Map & Sect Filters
                    ui.horizontal_wrapped(|ui| {
                        for (code, lbl) in [
                            ("ALL", "全部安全区"),
                            ("M01", "天京仙城"),
                            ("M02", "青丘灵林"),
                            ("M03", "百草灵谷"),
                            ("M04", "墨竹山庄"),
                            ("M05", "沧澜水府"),
                            ("EXT", "门派/坊市/栖境"),
                        ] {
                            if ui
                                .selectable_label(state.roster_map_filter == code, lbl)
                                .clicked()
                            {
                                state.roster_map_filter = code.to_string();
                            }
                        }
                        ui.separator();
                        if ui.selectable_label(state.roster_sect_filter.is_none(), "全门派").clicked() {
                            state.roster_sect_filter = None;
                        }
                        for cls in [ClassId::Lingxu, ClassId::Tianjian, ClassId::Xuanlei, ClassId::Jishi] {
                            if ui
                                .selectable_label(
                                    state.roster_sect_filter == Some(cls),
                                    xianbond::sect_zh_name(cls),
                                )
                                .clicked()
                            {
                                state.roster_sect_filter = Some(cls);
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("搜索道友/灵兽：").size(10.5).color(TEXT_SECONDARY));
                        ui.add(
                            egui::TextEdit::singleline(&mut state.roster_keyword)
                                .desired_width(210.0)
                                .hint_text("输入姓名、称号或固定召唤兽名"),
                        );
                    });

                    ui.add_space(6.0);
                    let kw = state.roster_keyword.trim().to_lowercase();
                    let mut list: Vec<_> = game_data
                        .npcs
                        .npcs
                        .iter()
                        .filter(|n| match state.roster_map_filter.as_str() {
                            "ALL" => true,
                            "EXT" => !matches!(n.map_id.as_str(), "M01" | "M02" | "M03" | "M04" | "M05"),
                            m => n.map_id == m,
                        })
                        .filter(|n| state.roster_sect_filter.is_none_or(|c| n.class_id == c))
                        .filter(|n| {
                            kw.is_empty()
                                || n.name.to_lowercase().contains(&kw)
                                || n.title.to_lowercase().contains(&kw)
                                || n.fixed_pet.pet_name.to_lowercase().contains(&kw)
                        })
                        .collect();
                    // Sort by affinity descending, then map_id
                    list.sort_by(|a, b| {
                        let af_a = state.bonds.get(&a.id).map_or(0, |x| x.affinity);
                        let af_b = state.bonds.get(&b.id).map_or(0, |x| x.affinity);
                        af_b.cmp(&af_a).then_with(|| a.map_id.cmp(&b.map_id))
                    });

                    let mut open_npc_id: Option<String> = None;
                    egui::ScrollArea::vertical()
                        .id_salt("npc_roster_scroll")
                        .max_height(355.0)
                        .show(ui, |ui| {
                            for npc in list {
                                let b = state.bonds.get(&npc.id);
                                let aff = b.map_or(0, |x| x.affinity);
                                let stage = b
                                    .map(|x| x.stage_label.as_str())
                                    .unwrap_or_else(|| xianbond::stage_for_affinity(aff).zh_label());
                                let inv_pct = b
                                    .map(|x| x.invite_probability_pct)
                                    .unwrap_or_else(|| xianbond::invite_accept_probability_pct(aff, npc.personality));
                                let talked = b.is_some_and(|x| x.talked_today);
                                let in_party = b.is_some_and(|x| x.in_player_party);
                                let map_zh = game_data
                                    .map(&npc.map_id)
                                    .map(|m| m.name.as_str())
                                    .or_else(|| game_data.expansion_map(&npc.map_id).map(|m| m.name.as_str()))
                                    .unwrap_or(&npc.map_id);

                                egui::Frame::new()
                                    .fill(BG_CARD)
                                    .stroke(egui::Stroke::new(
                                        0.9,
                                        if in_party { GOLD_HI } else { BORDER_SUBTLE },
                                    ))
                                    .corner_radius(egui::CornerRadius::same(5))
                                    .inner_margin(egui::Margin::symmetric(9, 6))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(&npc.name).size(12.5).strong().color(GOLD_HI));
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "[{} · {}]",
                                                    xianbond::sect_zh_name(npc.class_id),
                                                    state.player_rating_label
                                                ))
                                                .size(10.0)
                                                .color(JADE_HI),
                                            );
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "伴灵：{} · {} ({},{})",
                                                    npc.fixed_pet.pet_name, map_zh, npc.pos_x, npc.pos_y
                                                ))
                                                .size(10.0)
                                                .color(TEXT_SECONDARY),
                                            );
                                            if in_party {
                                                ui.label(egui::RichText::new("[队中]").size(9.8).strong().color(SAFE_HI));
                                            }
                                            if talked {
                                                ui.label(egui::RichText::new("[今日已聊]").size(9.5).color(EMBER_HI));
                                            }

                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                if skinned_button(
                                                    ui, skin, catalog, "ui_btn_cta_gold_9slice", None, None,
                                                    "自动导航", egui::vec2(72.0, 22.0), GOLD_HI, 10.0, true,
                                                ).clicked() {
                                                    if let Some(target) = resolve_npc_auto_nav_target(game_data, &npc.id) {
                                                        actions.push(NpcRosterAction::AutoNavigateNpc(target));
                                                        keep_open = false;
                                                    }
                                                }
                                                if skinned_button(
                                                    ui, skin, catalog, "ui_btn_jade_9slice", None, None,
                                                    "结交", egui::vec2(48.0, 22.0), TEXT_PRIMARY, 10.0, true,
                                                ).clicked() {
                                                    open_npc_id = Some(npc.id.clone());
                                                    keep_open = false;
                                                }
                                                ui.label(
                                                    egui::RichText::new(format!("{stage} {aff} · 邀{inv_pct}%"))
                                                        .size(10.0)
                                                        .color(if inv_pct >= 100 { SAFE_HI } else { BORDER_GOLD }),
                                                );
                                            });
                                        });
                                    });
                                ui.add_space(4.0);
                            }
                        });
                    if let Some(nid) = open_npc_id {
                        state.open_npc(&nid, outbound);
                    }
                },
            );
        });
    state.roster_open = keep_open;
}
