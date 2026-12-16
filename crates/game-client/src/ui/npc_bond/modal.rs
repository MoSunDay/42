//! Pure-Rust `egui 0.36` Humanized NPC Interaction Modal:
//! Shows fixed sect, fixed 6-slot appearance summary, fixed summon pet, player-aligned TianGan rating,
//! affinity bar + invite rate, legacy functional shortcuts, daily 10-NPC social chat, and random PK events.

use game_data::{GameData, NpcFunctionalRole};
use shared_proto::{ActivityCommand, ClientMsg, NpcBondClientMsg};

use crate::assets::catalog::AssetCatalog;
use crate::ui::challenge_tier_state::build_open_dialogue_msg;
use crate::ui::daily_checklist::model::activity_dialogue_kind;
use crate::ui::ui_skin::{paint_inline_emblem, show_skinned_panel, skinned_button, UiSkinCache};
use crate::ui::ui_theme::{
    render_stat_bar, BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI, GOLD_HI, JADE_HI,
    PVP_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

use super::state::NpcBondUiState;

/// Local UI action emitted when clicking an NPC's legacy functional service button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NpcModalAction {
    OpenSectHall,
    OpenForge,
    OpenMarket,
    OpenGuild,
    OpenPetRealm,
    OpenNpcRoster,
}

#[allow(clippy::too_many_arguments)]
pub fn show_npc_bond_modal(
    ctx: &egui::Context,
    state: &mut NpcBondUiState,
    game_data: &GameData,
    active_map_id: &str,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
    local_actions: &mut Vec<NpcModalAction>,
) {
    if !state.modal_open {
        return;
    }
    let Some(npc_id) = state.selected_npc_id.clone() else {
        state.modal_open = false;
        return;
    };
    let Some(npc) = game_data.npc(&npc_id) else {
        state.modal_open = false;
        return;
    };

    let bond = state.detail.as_ref().map(|d| d.summary.clone()).or_else(|| state.bonds.get(&npc_id).cloned());
    let affinity = bond.as_ref().map_or(0, |b| b.affinity);
    let stage = bond
        .as_ref()
        .map(|b| b.stage_label.clone())
        .unwrap_or_else(|| xianbond::stage_for_affinity(affinity).zh_label().to_string());
    let invite_pct = bond
        .as_ref()
        .map(|b| b.invite_probability_pct)
        .unwrap_or_else(|| xianbond::invite_accept_probability_pct(affinity, npc.personality));
    let in_party = bond.as_ref().is_some_and(|b| b.in_player_party);
    let talked_today = bond.as_ref().is_some_and(|b| b.talked_today);
    let gifted_today = bond.as_ref().is_some_and(|b| b.gifted_today);
    let rating_label = bond
        .as_ref()
        .map(|b| b.rating_label.clone())
        .unwrap_or_else(|| state.player_rating_label.clone());
    let pet_rating_label = bond
        .as_ref()
        .map(|b| b.pet_rating_label.clone())
        .unwrap_or_else(|| state.player_pet_rating_label.clone());
    let pet_arch_name = game_data
        .pet(&npc.fixed_pet.archetype_id)
        .map(|p| p.name.as_str())
        .unwrap_or(&npc.fixed_pet.archetype_id);

    let mut keep_open = true;
    egui::Area::new(egui::Id::new("xm_rust_npc_bond_modal"))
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
                    ui.set_width(580.0);
                    // Header: Name + Title + Sect + Aligned Rating + Close
                    ui.horizontal(|ui| {
                        paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 16.0);
                        ui.label(egui::RichText::new(&npc.name).size(16.0).strong().color(GOLD_HI));
                        ui.label(egui::RichText::new(format!("· {}", npc.title)).size(12.0).color(TEXT_SECONDARY));
                        badge(ui, xianbond::sect_zh_name(npc.class_id), JADE_HI);
                        badge(ui, &format!("评级 {rating_label}"), GOLD_HI);
                        badge(ui, npc.personality.zh_label(), SAFE_HI);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if skinned_button(
                                ui, skin, catalog, "ui_btn_jade_9slice", None, None, "关闭",
                                egui::vec2(48.0, 23.0), TEXT_PRIMARY, 10.5, true,
                            ).clicked() {
                                keep_open = false;
                            }
                        });
                    });

                    ui.add_space(5.0);
                    ui.label(egui::RichText::new(&npc.bio).size(11.0).color(TEXT_SECONDARY));
                    ui.add_space(6.0);

                    // Fixed Appearance & Fixed Summon Spirit Beast Card
                    egui::Frame::new()
                        .fill(BG_CARD)
                        .stroke(egui::Stroke::new(0.9, BORDER_SUBTLE))
                        .corner_radius(egui::CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "固定召唤兽：{}（{} · 对齐评级 {}）",
                                        npc.fixed_pet.pet_name, pet_arch_name, pet_rating_label
                                    ))
                                    .size(11.5)
                                    .strong()
                                    .color(JADE_HI),
                                );
                            });
                            let weapon_name = game_data
                                .equipment_appearance(&npc.fixed_appearance.weapon_appearance_id)
                                .map(|a| a.name.as_str())
                                .unwrap_or("固定神兵");
                            let armor_name = game_data
                                .equipment_appearance(&npc.fixed_appearance.armor_appearance_id)
                                .map(|a| a.name.as_str())
                                .unwrap_or("固定法袍");
                            ui.label(
                                egui::RichText::new(format!(
                                    "固定外貌佩装：{} · {}（与玩家天干评级 {} 实时对齐）",
                                    weapon_name, armor_name, rating_label
                                ))
                                .size(10.5)
                                .color(TEXT_SECONDARY),
                            );
                        });

                    ui.add_space(6.0);
                    // Affinity progress & invite probability
                    let next_cap = xianbond::stage_for_affinity(affinity).next_threshold().unwrap_or(1000);
                    render_stat_bar(
                        ui,
                        &format!("友好度 {affinity}/{next_cap} · 【{stage}】 · 邀队率 {invite_pct}%"),
                        affinity as u32,
                        next_cap as u32,
                        GOLD_HI,
                        546.0,
                    );

                    // Speech bubble (greeting or latest talk reply)
                    ui.add_space(6.0);
                    let quote = state
                        .last_dialogue_line
                        .as_deref()
                        .unwrap_or(npc.greeting.as_str());
                    egui::Frame::new()
                        .fill(BG_INSET)
                        .stroke(egui::Stroke::new(1.0, BORDER_GOLD.linear_multiply(0.7)))
                        .corner_radius(egui::CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new(format!("「{quote}」")).size(12.0).color(TEXT_PRIMARY));
                        });

                    // Active Random Dialogue Event Card (PK Challenge / Dao Riddle / Gift / Rumor)
                    if let Some(ev) = state.active_event.clone() {
                        ui.add_space(7.0);
                        let is_pk = ev.event_kind == "pk_challenge";
                        let accent = if is_pk { PVP_HI } else { GOLD_HI };
                        egui::Frame::new()
                            .fill(egui::Color32::from_rgba_unmultiplied(40, 24, 26, if is_pk { 225 } else { 190 }))
                            .stroke(egui::Stroke::new(1.3, accent))
                            .corner_radius(egui::CornerRadius::same(6))
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.label(egui::RichText::new(format!("随机事件 · {}", ev.title)).size(12.5).strong().color(accent));
                                ui.add_space(3.0);
                                ui.label(egui::RichText::new(&ev.prompt).size(11.0).color(TEXT_PRIMARY));
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    for ch in &ev.choices {
                                        let is_accept_pk = is_pk && ch.choice_idx == 1;
                                        let btn_skin = if is_accept_pk { "ui_btn_cta_gold_9slice" } else { "ui_btn_jade_9slice" };
                                        if skinned_button(
                                            ui, skin, catalog, btn_skin, None, None, &ch.label,
                                            egui::vec2(175.0, 26.0),
                                            if is_accept_pk { GOLD_HI } else { TEXT_PRIMARY },
                                            11.0, true,
                                        ).clicked() {
                                            outbound.push(ClientMsg::NpcBond(
                                                NpcBondClientMsg::RespondDialogueEvent {
                                                    event_id: ev.event_id,
                                                    choice_idx: ch.choice_idx,
                                                },
                                            ));
                                        }
                                    }
                                });
                            });
                    }

                    if let Some(ref fb) = state.last_feedback {
                        ui.add_space(5.0);
                        ui.label(egui::RichText::new(fb).size(11.0).strong().color(SAFE_HI));
                    }

                    // Primary Social Action Row
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        let talk_lbl = if talked_today {
                            format!("再次闲谈 (今日 {}/{})", state.talked_today_count, state.daily_talk_limit.max(10))
                        } else {
                            format!("闲谈结交 (今日 {}/{})", state.talked_today_count, state.daily_talk_limit.max(10))
                        };
                        let talk_btn = skinned_button(
                            ui, skin, catalog, "ui_btn_cta_gold_9slice", Some("ui_btn_cta_gold_hover_9slice"),
                            None, &talk_lbl, egui::vec2(158.0, 28.0), GOLD_HI, 11.2, true,
                        );
                        crate::ui::guide::register_ui_anchor(ui.ctx(), "npc_bond.btn_talk", talk_btn.rect);
                        if talk_btn.clicked() {
                            outbound.push(ClientMsg::NpcBond(NpcBondClientMsg::TalkNpc { npc_id: npc.id.clone() }));
                        }

                        let gift_lbl = if gifted_today { "今日已奉茶" } else { "奉茶赠礼(100灵石)" };
                        let gift_btn = ui.add_enabled(
                            !gifted_today,
                            egui::Button::new(egui::RichText::new(gift_lbl).size(11.0).color(JADE_HI)),
                        );
                        crate::ui::guide::register_ui_anchor(ui.ctx(), "npc_bond.btn_gift", gift_btn.rect);
                        if gift_btn.clicked() {
                            outbound.push(ClientMsg::NpcBond(NpcBondClientMsg::GiftNpc { npc_id: npc.id.clone() }));
                        }

                        if in_party {
                            let dis_btn = skinned_button(
                                ui, skin, catalog, "ui_btn_jade_9slice", None, None, "请离队伍",
                                egui::vec2(96.0, 28.0), EMBER_HI, 11.0, true,
                            );
                            crate::ui::guide::register_ui_anchor(ui.ctx(), "npc_bond.btn_invite", dis_btn.rect);
                            if dis_btn.clicked() {
                                outbound.push(ClientMsg::NpcBond(NpcBondClientMsg::DismissNpcFromParty { npc_id: npc.id.clone() }));
                            }
                        } else {
                            let inv_lbl = format!("邀请入队 ({invite_pct}%)");
                            let inv_btn = skinned_button(
                                ui, skin, catalog, "ui_btn_jade_9slice", None, None, &inv_lbl,
                                egui::vec2(128.0, 28.0),
                                if invite_pct >= 100 { SAFE_HI } else if invite_pct > 0 { GOLD_HI } else { TEXT_SECONDARY },
                                11.0, true,
                            );
                            crate::ui::guide::register_ui_anchor(ui.ctx(), "npc_bond.btn_invite", inv_btn.rect);
                            if inv_btn.clicked() {
                                outbound.push(ClientMsg::NpcBond(NpcBondClientMsg::InviteNpcToParty { npc_id: npc.id.clone() }));
                            }
                        }

                        if ui.small_button("道友名录").clicked() {
                            local_actions.push(NpcModalAction::OpenNpcRoster);
                            keep_open = false;
                        }
                    });

                    // Legacy Functional Service Shortcut (preserves 100% of existing NPC roles!)
                    if let Some((fn_label, fn_action)) = functional_shortcut(&npc.functional_role, active_map_id) {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("专属职能：").size(10.5).color(TEXT_SECONDARY));
                            if skinned_button(
                                ui, skin, catalog, "ui_btn_jade_9slice", None, None, &fn_label,
                                egui::vec2(150.0, 24.0), JADE_HI, 10.5, true,
                            ).clicked() {
                                match fn_action {
                                    ShortcutDispatch::Local(la) => local_actions.push(la),
                                    ShortcutDispatch::Net(msg) => outbound.push(msg),
                                }
                                keep_open = false;
                            }
                        });
                    }
                },
            );
        });
    state.modal_open = keep_open;
}

enum ShortcutDispatch {
    Local(NpcModalAction),
    Net(ClientMsg),
}

fn functional_shortcut(role: &NpcFunctionalRole, active_map_id: &str) -> Option<(String, ShortcutDispatch)> {
    match role {
        NpcFunctionalRole::Companion => None,
        NpcFunctionalRole::SectGuide => Some(("拜入/查看仙门".into(), ShortcutDispatch::Local(NpcModalAction::OpenSectHall))),
        NpcFunctionalRole::ForgeMaster => Some(("打开打造工坊".into(), ShortcutDispatch::Local(NpcModalAction::OpenForge))),
        NpcFunctionalRole::MarketMerchant | NpcFunctionalRole::Auctioneer | NpcFunctionalRole::Apothecary => {
            Some(("打开坊市交易行".into(), ShortcutDispatch::Local(NpcModalAction::OpenMarket)))
        }
        NpcFunctionalRole::GuildEnvoy => Some(("仙盟与帮战面板".into(), ShortcutDispatch::Local(NpcModalAction::OpenGuild))),
        NpcFunctionalRole::PetRealmKeeper => Some(("万灵栖境图鉴/灵兽".into(), ShortcutDispatch::Local(NpcModalAction::OpenPetRealm))),
        NpcFunctionalRole::DailyGuide { activity_id } => {
            if let Some(kind) = activity_dialogue_kind(activity_id) {
                Some((
                    format!("开启{}选星挑战", kind.zh_title()),
                    ShortcutDispatch::Net(build_open_dialogue_msg(kind, active_map_id, None, None)),
                ))
            } else if activity_id == "spirit_convoy" {
                Some((
                    "前往开放战区护航 (M06)".into(),
                    ShortcutDispatch::Net(if matches!(active_map_id, "M06" | "M07" | "M08" | "M09" | "M10") {
                        ClientMsg::Activity(ActivityCommand::StartSpiritConvoy { map_id: active_map_id.into() })
                    } else {
                        ClientMsg::EnterMap { map_id: "M06".into() }
                    }),
                ))
            } else {
                None
            }
        }
    }
}

fn badge(ui: &mut egui::Ui, label: &str, col: egui::Color32) {
    egui::Frame::new()
        .fill(egui::Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 26))
        .stroke(egui::Stroke::new(0.8, col.linear_multiply(0.75)))
        .corner_radius(egui::CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(label).size(9.8).strong().color(col));
        });
}
