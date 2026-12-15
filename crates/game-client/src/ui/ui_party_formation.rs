//! Pure-Rust WASM/Native `egui 0.36` Declarative-Skinned 5-Member Party & Free `5×3` Formation Window.
//!
//! Directly backed by [`crate::ui::party_panel::PartyPanelState`]: pending invites, party finder,
//! Away/Return (`暂离/归队`), independent per-member 5-effect selection (hero-only stat preview),
//! and interactive `5×3` free-formation board ([`super::ui_party_grid`]) with `宠跟人走` anchors.
//! Zero static PNGs, zero `?` tofu glyphs!

use game_data::{ClassId, GameData, PartyEffectKind};
use shared_proto::{CharSnapshot, ClientMsg, PartyGoalTag, PartyMemberStatus, PartySnapshot};

use crate::assets::catalog::AssetCatalog;
use crate::ui::party_panel::{preview_party_effect_stats, PartyPanelState};
use crate::ui::ui_party_grid::{effect_color, render_formation_board_column};
use crate::ui::ui_skin::{
    paint_inline_emblem, paint_skinned_divider, show_skinned_panel, skinned_button, UiSkinCache,
};
use crate::ui::ui_theme::{
    BG_CARD, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI, GOLD_HI, JADE_HI, PVP_HI, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

#[derive(Debug, Clone)]
pub struct PartyFormationUiState {
    pub open: bool,
    pub create_goal: PartyGoalTag,
    pub create_auto_approve: bool,
}

impl Default for PartyFormationUiState {
    fn default() -> Self {
        Self { open: false, create_goal: PartyGoalTag::FreeRoam, create_auto_approve: false }
    }
}

const GOAL_CHOICES: &[(PartyGoalTag, &str)] = &[
    (PartyGoalTag::FreeRoam, "九州漫游"),
    (PartyGoalTag::DailyActivities, "日常一条龙"),
    (PartyGoalTag::FivePeaks, "五岳诛邪"),
    (PartyGoalTag::StarMansion, "二十八宿"),
    (PartyGoalTag::HexagramTrial, "六十四卦"),
    (PartyGoalTag::GuildWar, "帮派领地战"),
    (PartyGoalTag::WildPvp, "野外PVP"),
];

fn goal_label(tag: PartyGoalTag) -> &'static str {
    GOAL_CHOICES.iter().find(|(t, _)| *t == tag).map(|(_, l)| *l).unwrap_or("九州漫游")
}

fn class_short(id: ClassId) -> &'static str {
    match id {
        ClassId::Lingxu => "灵虚", ClassId::Tianjian => "天剑",
        ClassId::Xuanlei => "玄雷", ClassId::Jishi => "济世",
    }
}

fn status_badge(st: PartyMemberStatus) -> (&'static str, egui::Color32) {
    match st {
        PartyMemberStatus::Leader => ("[队长]", GOLD_HI),
        PartyMemberStatus::Following => ("跟随中", JADE_HI),
        PartyMemberStatus::Away => ("暂离", EMBER_HI),
        PartyMemberStatus::Offline => ("离线", TEXT_SECONDARY),
    }
}

/// Backward-compatible wrapper rendering the 5-Member Party & Free `5×3` Formation Window.
pub fn show_party_formation_window(
    ctx: &egui::Context,
    ui_state: &mut PartyFormationUiState,
    party_state: &mut PartyPanelState,
    char_snap: &CharSnapshot,
    game_data: &GameData,
    outbound: &mut Vec<ClientMsg>,
) {
    let mut local_skin = UiSkinCache::new();
    show_party_formation_window_with_catalog(
        ctx, ui_state, party_state, char_snap, game_data, None, &mut local_skin, outbound,
    );
}

/// Full-featured entry point sharing declarative Guofeng 9-slice skins across the Party/Formation window.
#[allow(clippy::too_many_arguments)]
pub fn show_party_formation_window_with_catalog(
    ctx: &egui::Context,
    ui_state: &mut PartyFormationUiState,
    party_state: &mut PartyPanelState,
    char_snap: &CharSnapshot,
    game_data: &GameData,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
) {
    if !ui_state.open {
        return;
    }
    let screen = ctx.content_rect();
    ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("xm_party_modal_scrim")))
        .rect_filled(screen, 0.0, egui::Color32::from_rgba_unmultiplied(6, 10, 22, 105));

    egui::Area::new(egui::Id::new("xm_rust_party_formation_modal"))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            show_skinned_panel(
                ui, skin, catalog, "ui_login_card_frame", egui::Margin::symmetric(18, 14),
                |ui, skin| {
                    ui.set_width(668.0);
                    ui.horizontal(|ui| {
                        paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 17.0);
                        ui.label(egui::RichText::new("仙盟组队 · 跟随与自由 5×3 阵法 (U)").size(15.0).strong().color(GOLD_HI));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "关闭", egui::vec2(64.0, 26.0), TEXT_PRIMARY, 11.5, true).clicked() {
                                ui_state.open = false;
                            }
                        });
                    });
                    ui.add_space(3.0);
                    paint_skinned_divider(ui, skin, catalog, 668.0);
                    ui.add_space(5.0);

                    if let Some(inv) = party_state.pending_invite.clone() {
                        egui::Frame::new()
                            .fill(egui::Color32::from_rgb(56, 36, 16))
                            .stroke(egui::Stroke::new(1.1, GOLD_HI))
                            .corner_radius(egui::CornerRadius::same(6))
                            .inner_margin(egui::Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(format!("[入队邀请] 【{}】邀入 #{}（{} · {}/{}）", inv.leader_name, inv.party_id, goal_label(inv.goal_tag), inv.member_count, inv.max_size)).size(11.5).color(GOLD_HI));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "婉拒", egui::vec2(52.0, 24.0), TEXT_PRIMARY, 10.5, true).clicked() {
                                            outbound.push(PartyPanelState::cmd_respond_invite(inv.party_id, false));
                                            party_state.pending_invite = None;
                                        }
                                        if skinned_button(ui, skin, catalog, "ui_btn_cta_gold_9slice", Some("ui_btn_cta_gold_hover_9slice"), None, "接受入队", egui::vec2(76.0, 24.0), GOLD_HI, 10.5, true).clicked() {
                                            outbound.push(PartyPanelState::cmd_respond_invite(inv.party_id, true));
                                            party_state.pending_invite = None;
                                        }
                                    });
                                });
                            });
                        ui.add_space(5.0);
                    }
                    if let Some(ref notice) = party_state.status_notice {
                        ui.label(egui::RichText::new(notice).size(11.0).color(JADE_HI));
                        ui.add_space(4.0);
                    }
                    if party_state.party.is_none() {
                        render_solo_party_view(ui, ui_state, party_state, catalog, skin, outbound);
                    } else {
                        render_active_party_view(ui, party_state, char_snap, game_data, catalog, skin, outbound);
                    }
                },
            );
        });
}

fn render_solo_party_view(
    ui: &mut egui::Ui,
    ui_state: &mut PartyFormationUiState,
    party_state: &PartyPanelState,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
) {
    egui::Frame::new().fill(BG_CARD).stroke(egui::Stroke::new(1.0, BORDER_GOLD.linear_multiply(0.6))).corner_radius(egui::CornerRadius::same(6)).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
        ui.horizontal(|ui| {
            paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 14.0);
            ui.label(egui::RichText::new("创建 5 人队伍（默认全员均衡 · 队长带队跟随 · 自由 5×3 布阵）").size(12.0).strong().color(GOLD_HI));
        });
        ui.add_space(5.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(5.0, 5.0);
            for &(tag, lbl) in GOAL_CHOICES {
                let sel = ui_state.create_goal == tag;
                let bg = if sel { "ui_btn_chip_active_9slice" } else { "ui_btn_jade_9slice" };
                if skinned_button(ui, skin, catalog, bg, None, None, lbl, egui::vec2(86.0, 26.0), if sel { GOLD_HI } else { TEXT_PRIMARY }, 11.0, true).clicked() {
                    ui_state.create_goal = tag;
                }
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.checkbox(&mut ui_state.create_auto_approve, "允许自动审批入队");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if skinned_button(
                    ui, skin, catalog, "ui_btn_cta_gold_9slice", Some("ui_btn_cta_gold_hover_9slice"),
                    Some("ui_emblem_sword_crest"), "创建队伍", egui::vec2(116.0, 30.0), GOLD_HI, 12.0, true,
                ).clicked() {
                    outbound.push(PartyPanelState::cmd_create(ui_state.create_goal, ui_state.create_auto_approve));
                }
            });
        });
    });

    ui.add_space(8.0);
    egui::Frame::new().fill(BG_CARD).stroke(egui::Stroke::new(0.9, BORDER_SUBTLE)).corner_radius(egui::CornerRadius::same(6)).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("附近公开队伍列表").size(12.0).strong().color(GOLD_HI));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, Some("ui_emblem_rotate"), "刷新全服", egui::vec2(88.0, 24.0), JADE_HI, 11.0, true).clicked() {
                    outbound.push(PartyPanelState::cmd_list_nearby());
                    outbound.push(PartyPanelState::cmd_list_global_recruits(None, None));
                }
            });
        });
        ui.separator();
        if !party_state.global_recruits.is_empty() {
            ui.label(egui::RichText::new("全服日常招募队").size(11.0).strong().color(JADE_HI));
            for rec in &party_state.global_recruits {
                let full = rec.current_size >= rec.max_size;
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(&rec.leader_name).strong().color(GOLD_HI));
                    ui.label(
                        egui::RichText::new(format!(
                            "[{}] {} · {}/{}",
                            goal_label(rec.goal_tag),
                            rec.map_id,
                            rec.current_size,
                            rec.max_size
                        ))
                        .size(11.0)
                        .color(TEXT_PRIMARY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if skinned_button(
                            ui, skin, catalog, "ui_btn_cta_gold_9slice", None, None,
                            if full { "已满" } else { "申请入队" },
                            egui::vec2(76.0, 22.0), GOLD_HI, 10.5, !full,
                        ).clicked() {
                            outbound.push(PartyPanelState::cmd_apply(rec.party_id));
                        }
                    });
                });
            }
            ui.separator();
        }
        if party_state.nearby_parties.is_empty() && party_state.global_recruits.is_empty() {
            ui.label(egui::RichText::new("当前暂无公开队伍，点击上方立即建队招募同道。").size(11.0).color(TEXT_SECONDARY));
        } else {
            for p in &party_state.nearby_parties {
                let full = p.member_count >= p.max_size || p.in_battle;
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(&p.leader_name).strong().color(TEXT_PRIMARY));
                    ui.label(egui::RichText::new(format!("[{}] {} · {}/{}", goal_label(p.goal_tag), p.map_id, p.member_count, p.max_size)).size(11.0).color(TEXT_SECONDARY));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, if full { "已满" } else { "申请入队" }, egui::vec2(76.0, 24.0), GOLD_HI, 11.0, !full).clicked() {
                            outbound.push(PartyPanelState::cmd_apply(p.party_id));
                        }
                    });
                });
            }
        }
    });
}

fn render_active_party_view(
    ui: &mut egui::Ui,
    party_state: &mut PartyPanelState,
    char_snap: &CharSnapshot,
    game_data: &GameData,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
) {
    let Some(party) = party_state.party.clone() else { return; };
    let is_leader = party.leader_char_id == char_snap.char_id;
    let can_edit = is_leader && !party.in_battle;

    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(format!("队伍 #{} · {} ({}/5)", party.party_id, goal_label(party.goal_tag), party.members.len())).size(12.5).strong().color(GOLD_HI));
        if party.in_battle {
            ui.label(egui::RichText::new("[战斗中阵法锁定]").size(11.0).color(PVP_HI));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if is_leader {
                if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "解散队伍", egui::vec2(76.0, 24.0), PVP_HI, 11.0, true).clicked() {
                    outbound.push(PartyPanelState::cmd_disband());
                }
                if !party.in_battle && party.members.len() < 5 {
                    let now_ms = crate::platform::account_store::current_unix_ms();
                    let cd_s = party_state.world_recruit_cooldown_secs(now_ms);
                    let lbl = if cd_s > 0 {
                        format!("喊世界({cd_s}s)")
                    } else {
                        "喊世界招募".to_string()
                    };
                    if skinned_button(
                        ui, skin, catalog, "ui_btn_cta_gold_9slice", None, None, &lbl,
                        egui::vec2(92.0, 24.0), GOLD_HI, 11.0, cd_s == 0,
                    ).clicked() {
                        party_state.last_world_recruit_ms = now_ms;
                        outbound.push(PartyPanelState::cmd_post_world_recruit(
                            party.goal_tag,
                            String::new(),
                        ));
                    }
                }
            } else {
                if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "离开队伍", egui::vec2(76.0, 24.0), PVP_HI, 11.0, true).clicked() {
                    outbound.push(PartyPanelState::cmd_leave());
                }
                match party_state.self_status(char_snap.char_id) {
                    Some(PartyMemberStatus::Away)
                        if skinned_button(ui, skin, catalog, "ui_btn_cta_gold_9slice", None, None, "归队跟随", egui::vec2(76.0, 24.0), GOLD_HI, 11.0, true).clicked() =>
                    {
                        outbound.push(PartyPanelState::cmd_return_to_party());
                    }
                    Some(PartyMemberStatus::Following)
                        if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "暂离", egui::vec2(52.0, 24.0), EMBER_HI, 11.0, true).clicked() =>
                    {
                        outbound.push(PartyPanelState::cmd_set_away());
                    }
                    _ => {}
                }
            }
        });
    });

    if is_leader && !party.pending_applications.is_empty() {
        for app in &party.pending_applications {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(format!("申请：{} ({})", app.name, class_short(app.class_id))).size(11.0).color(GOLD_HI));
                if ui.small_button("同意").clicked() { outbound.push(PartyPanelState::cmd_approve(app.char_id, true)); }
                if ui.small_button("拒绝").clicked() { outbound.push(PartyPanelState::cmd_approve(app.char_id, false)); }
            });
        }
    }

    ui.add_space(4.0);
    paint_skinned_divider(ui, skin, catalog, 668.0);
    ui.add_space(4.0);
    ui.horizontal_top(|ui| {
        render_member_effect_column(ui, &party, party_state, char_snap, game_data, catalog, skin, can_edit, outbound);
        ui.add_space(10.0);
        render_formation_board_column(ui, &party, party_state, game_data, catalog, skin, can_edit, outbound);
    });
}

#[allow(clippy::too_many_arguments)]
fn render_member_effect_column(
    ui: &mut egui::Ui,
    party: &PartySnapshot,
    party_state: &mut PartyPanelState,
    char_snap: &CharSnapshot,
    game_data: &GameData,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    can_edit: bool,
    outbound: &mut Vec<ClientMsg>,
) {
    ui.vertical(|ui| {
        ui.set_width(262.0);
        ui.label(egui::RichText::new("队员列表（点击选中调位/调效）").size(11.5).strong().color(GOLD_HI));
        for m in &party.members {
            let sel = party_state.selected_member_id == Some(m.char_id);
            let (st_txt, st_col) = status_badge(m.status);
            let resp = egui::Frame::new()
                .fill(if sel { egui::Color32::from_rgb(56, 42, 22) } else { BG_CARD })
                .stroke(egui::Stroke::new(if sel { 1.3 } else { 0.8 }, if sel { GOLD_HI } else { BORDER_SUBTLE }))
                .corner_radius(egui::CornerRadius::same(5))
                .inner_margin(egui::Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    ui.set_width(244.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(&m.name).size(12.0).strong().color(if sel { GOLD_HI } else { TEXT_PRIMARY }));
                        ui.label(egui::RichText::new(class_short(m.class_id)).size(10.5).color(TEXT_SECONDARY));
                        if m.is_npc {
                            ui.label(egui::RichText::new(format!("[道友·{}]", if m.rating_label.is_empty() { "对齐" } else { m.rating_label.as_str() })).size(9.5).strong().color(JADE_HI));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(egui::RichText::new(format!("[{}]", m.effect.short_tag())).size(10.5).strong().color(effect_color(m.effect)));
                            ui.label(egui::RichText::new(st_txt).size(10.0).color(st_col));
                        });
                    });
                    if m.is_npc {
                        ui.horizontal(|ui| {
                            let pet_txt = m.pet_name.as_deref().unwrap_or("固定灵兽");
                            ui.label(egui::RichText::new(format!("伴灵：{pet_txt} · 友好 {}", m.affinity)).size(9.5).color(TEXT_SECONDARY));
                            if can_edit {
                                if let Some(ref nid) = m.npc_id {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui.small_button("请离").clicked() {
                                            outbound.push(ClientMsg::NpcBond(
                                                shared_proto::NpcBondClientMsg::DismissNpcFromParty { npc_id: nid.clone() },
                                            ));
                                        }
                                    });
                                }
                            }
                        });
                    }
                })
                .response
                .interact(egui::Sense::click());
            if resp.clicked() { party_state.selected_member_id = Some(m.char_id); }
            ui.add_space(3.0);
        }

        if let Some(sel_id) = party_state.selected_member_id {
            if let Some(m) = party.members.iter().find(|x| x.char_id == sel_id) {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(format!("选中【{}】独立阵效（可重复）", m.name)).size(11.0).color(JADE_HI));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                    for eff in PartyEffectKind::ALL {
                        let active = m.effect == eff;
                        let bg = if active { "ui_btn_chip_active_9slice" } else { "ui_btn_jade_9slice" };
                        if skinned_button(ui, skin, catalog, bg, None, None, eff.display_name(), egui::vec2(78.0, 24.0), if active { GOLD_HI } else { effect_color(eff) }, 10.5, can_edit).clicked() {
                            outbound.push(PartyPanelState::cmd_set_member_effect(sel_id, eff));
                        }
                    }
                });
                if can_edit && sel_id != char_snap.char_id {
                    ui.add_space(3.0);
                    ui.horizontal(|ui| {
                        if ui.small_button("移交队长").clicked() { outbound.push(PartyPanelState::cmd_transfer_leader(sel_id)); }
                        if ui.small_button("请离队伍").clicked() { outbound.push(PartyPanelState::cmd_kick(sel_id)); }
                    });
                }
                let prev = preview_party_effect_stats(game_data, char_snap.stats, m.effect);
                ui.label(
                    egui::RichText::new(format!(
                        "人物预览：血{}→{} 速{}→{} 伤{:+}%/受{:+}%（宠不受影响）",
                        prev.base_hp, prev.final_hp, prev.base_spd, prev.final_spd, prev.dmg_dealt_pct, prev.dmg_taken_pct
                    ))
                    .size(10.0)
                    .color(TEXT_SECONDARY),
                );
            }
        }
        if can_edit {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("全员一键：").size(10.5).color(GOLD_HI));
                for eff in PartyEffectKind::ALL {
                    if ui.small_button(eff.display_name()).clicked() {
                        outbound.push(PartyPanelState::cmd_apply_effect_to_all(eff));
                    }
                }
            });
        }
    });
}
