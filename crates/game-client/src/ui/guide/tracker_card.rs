//! Non-blocking Guofeng "青莲引路" floating tracker card rendered in pure Rust `egui 0.36`.
//! Anchored at top-left (`12, 96`), collapsible, battle-safe compact mode, zero overlap with the
//! bottom command rail or world chat box, reusing `ui_skin.rs` & `ui_theme.rs` tokens.

use game_data::{CompletionPredicate, GameData, GuideStepSpec};
use shared_proto::{CharSnapshot, ClientMsg, GuideClientMsg, GuideProgressSnapshot, WireGuideMode};

use crate::catalog::AssetCatalog;
use crate::ui::ui_skin::{paint_inline_emblem, show_skinned_panel, skinned_button, UiSkinCache};
use crate::ui::ui_theme::{
    BORDER_GOLD, GOLD_HI, JADE_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

use super::{
    active_step_spec, build_ack_tip_msg, chapter_progress_counts, resolve_newbie_step_auto_nav_target,
    resolve_quick_jump_action, show_right_daily_guide_card, GuideClientState, GuideUiAction,
    RightGuideTab,
};

/// Render the non-blocking "青莲引路" tracker card (or compact pill / legacy optional banner).
#[allow(clippy::too_many_arguments)]
pub fn show_guide_tracker_card(
    ctx: &egui::Context,
    state: &mut GuideClientState,
    game_data: &GameData,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    in_battle: bool,
    outbound: &mut Vec<ClientMsg>,
    actions: &mut Vec<GuideUiAction>,
) {
    let Some(snap) = state.snapshot.clone() else {
        return;
    };

    match snap.mode {
        WireGuideMode::Skipped => {
            render_compact_pill(ctx, state, "青莲手册 · 可随时回看", &snap, catalog, skin, actions);
            return;
        }
        WireGuideMode::Graduated => {
            render_graduated_pill(ctx, state, &snap, catalog, skin, actions);
            return;
        }
        WireGuideMode::OptionalBanner => {
            if !state.optional_banner_dismissed && !in_battle {
                render_optional_legacy_banner(ctx, state, &snap, catalog, skin, outbound);
            }
            return;
        }
        WireGuideMode::Active => {}
    }

    if in_battle || state.collapsed {
        let label = active_step_spec(game_data, &snap)
            .map(|s| format!("青莲引路 · {} ({}/{})", s.title, snap.completed_count, snap.total_count))
            .unwrap_or_else(|| format!("青莲引路 · {}/{}", snap.completed_count, snap.total_count));
        render_compact_pill(ctx, state, &label, &snap, catalog, skin, actions);
        return;
    }

    let Some(step) = active_step_spec(game_data, &snap) else {
        render_graduated_pill(ctx, state, &snap, catalog, skin, actions);
        return;
    };

    let (chap_opt, chap_done, chap_total) = chapter_progress_counts(game_data, &snap, step);
    let chap_header = chap_opt
        .map(|c| format!("第 {} 章 · {} ({chap_done}/{chap_total})", c.order, c.title))
        .unwrap_or_else(|| format!("青莲引路 ({}/{})", snap.completed_count, snap.total_count));

    let is_completed_unclaimed = snap.completed_steps.iter().any(|id| id == &step.id)
        && !snap.claimed_steps.iter().any(|id| id == &step.id);
    let can_ack_tip = step_accepts_direct_tip_ack(step);

    let right_y = crate::ui::ui_world_hud::right_hud_stack_bottom(ctx);
    egui::Area::new(egui::Id::new("xm_xianguide_tracker_card"))
        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, right_y))
        .interactable(true)
        .show(ctx, |ui| {
            ui.set_max_width(268.0);
            show_skinned_panel(
                ui,
                skin,
                catalog,
                "ui_skin_ink_mist",
                egui::Margin::symmetric(12, 10),
                |ui, skin| {
                    ui.set_width(252.0);
                    // Header bar: Lotus emblem + Chapter progress + Handbook & Collapse controls
                    ui.horizontal(|ui| {
                        paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 15.0);
                        ui.label(
                            egui::RichText::new("青莲引路")
                                .size(13.0)
                                .strong()
                                .color(GOLD_HI),
                        );
                        ui.label(
                            egui::RichText::new(format!("{}/{}", snap.completed_count, snap.total_count))
                                .size(11.0)
                                .color(JADE_HI),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("折叠").clicked() {
                                state.collapsed = true;
                            }
                            if ui.small_button("总览").clicked() {
                                state.handbook_open = true;
                                actions.push(GuideUiAction::OpenHandbook);
                            }
                            if ui.small_button("日常").clicked() {
                                state.daily_tracker.active_tab = RightGuideTab::DailyGuide;
                                state.daily_tracker.user_chose_tab = true;
                            }
                        });
                    });

                    // Chapter progress strip
                    ui.label(
                        egui::RichText::new(&chap_header)
                            .size(11.0)
                            .color(TEXT_SECONDARY),
                    );
                    let ratio = if snap.total_count > 0 {
                        (snap.completed_count as f32 / snap.total_count as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    ui.add(
                        egui::ProgressBar::new(ratio)
                            .desired_height(5.0)
                            .fill(JADE_HI),
                    );
                    ui.add_space(4.0);

                    // Current step title + clickable objective block (click to auto-navigate!)
                    let step_nav_target = resolve_newbie_step_auto_nav_target(game_data, &step.id);
                    let obj_resp = egui::Frame::NONE
                        .inner_margin(egui::Margin::symmetric(4, 3))
                        .corner_radius(4.0)
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(&step.title)
                                    .size(13.0)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            ui.label(
                                egui::RichText::new(&step.objective_zh)
                                    .size(11.5)
                                    .color(TEXT_SECONDARY),
                            );
                            if let Some(ref nt) = step_nav_target {
                                ui.label(
                                    egui::RichText::new(format!("▶ {}（点击自动导航）", nt.npc_label))
                                        .size(10.0)
                                        .strong()
                                        .color(JADE_HI),
                                );
                            }
                        })
                    ;
                    let obj_resp = ui
                        .interact(
                            obj_resp.response.rect,
                            ui.id().with("newbie_step_nav_card").with(&step.id),
                            egui::Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if obj_resp.clicked() {
                        if let Some(nt) = step_nav_target {
                            state.daily_tracker.active_auto_nav = Some(nt.clone());
                            actions.push(GuideUiAction::AutoNavigate(nt));
                        } else if let Some(act) = resolve_quick_jump_action(step) {
                            actions.push(act);
                        }
                    }

                    // Inline expandable principle preview ("原理锦囊") tracking `hint_opened`
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let toggle_txt = if state.principle_drawer_open {
                            "收起原理锦囊"
                        } else {
                            "展开原理锦囊"
                        };
                        if ui.small_button(toggle_txt).clicked() {
                            state.principle_drawer_open = !state.principle_drawer_open;
                            if state.principle_drawer_open {
                                state.hint_opened_for_step = true;
                            }
                        }
                        if step.starter_kit_id.is_some()
                            && !is_completed_unclaimed
                            && ui.small_button("领教学补给").clicked()
                        {
                            outbound.push(ClientMsg::Guide(GuideClientMsg::RequestStarterKit {
                                step_id: step.id.clone(),
                                recovery_if_claimed: true,
                            }));
                        }
                        if step.quiz_card.is_some()
                            && !is_completed_unclaimed
                            && ui.small_button("答题小测").clicked()
                        {
                            state.quiz_modal_open = true;
                            actions.push(GuideUiAction::OpenQuizDrawer(step.id.clone()));
                        }
                    });
                    if state.principle_drawer_open {
                        egui::Frame::NONE
                            .fill(egui::Color32::from_rgba_unmultiplied(16, 28, 36, 200))
                            .stroke(egui::Stroke::new(1.0, BORDER_GOLD))
                            .corner_radius(4.0)
                            .inner_margin(egui::Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(&step.why_it_matters_zh)
                                        .size(11.0)
                                        .color(SAFE_HI),
                                );
                            });
                    }

                    // Action CTA row: Claim reward OR One-click Jump + Ack tip
                    ui.add_space(6.0);
                    if is_completed_unclaimed {
                        let claim = skinned_button(
                            ui,
                            skin,
                            catalog,
                            "ui_btn_cta_gold_9slice",
                            Some("ui_btn_cta_gold_hover_9slice"),
                            Some("ui_emblem_lotus"),
                            format!("领取本步奖励 (+{} 银两)", step.reward_silver).as_str(),
                            egui::vec2(246.0, 28.0),
                            GOLD_HI,
                            12.0,
                            true,
                        );
                        if claim.clicked() {
                            outbound.push(ClientMsg::Guide(GuideClientMsg::ClaimGuideStepReward {
                                step_id: step.id.clone(),
                            }));
                        }
                    } else {
                        ui.horizontal(|ui| {
                            if let Some(action) = resolve_quick_jump_action(step) {
                                let cta_label = quick_jump_label_zh(&action);
                                let btn = skinned_button(
                                    ui,
                                    skin,
                                    catalog,
                                    "ui_btn_cta_gold_9slice",
                                    Some("ui_btn_cta_gold_hover_9slice"),
                                    Some("ui_emblem_sword_crest"),
                                    cta_label,
                                    egui::vec2(146.0, 26.0),
                                    GOLD_HI,
                                    11.5,
                                    true,
                                );
                                super::register_ui_anchor(ui.ctx(), "guide.tracker_cta", btn.rect);
                                if step.id == "ch8_02_graduation_trial" {
                                    super::register_ui_anchor(
                                        ui.ctx(),
                                        "guide.btn_graduation",
                                        btn.rect,
                                    );
                                }
                                if btn.clicked() {
                                    actions.push(action);
                                }
                            }
                            if can_ack_tip && ui.button("已了解 ✓").clicked() {
                                outbound.push(build_ack_tip_msg(state, &step.id));
                            }
                        });
                    }

                    if let Some(toast) = &state.toast_text {
                        ui.add_space(3.0);
                        ui.label(egui::RichText::new(toast).size(11.0).color(GOLD_HI));
                    }
                },
            );
        });
}

fn step_accepts_direct_tip_ack(step: &GuideStepSpec) -> bool {
    step.id == "ch1_01_world_hud"
        || step
            .predicates
            .iter()
            .any(|p| matches!(p, CompletionPredicate::TipAcknowledged { .. }))
}

fn quick_jump_label_zh(action: &GuideUiAction) -> &'static str {
    match action {
        GuideUiAction::OpenSectHallModal => "拜入四大仙门",
        GuideUiAction::TeleportMap(_) => "一键传送秘境",
        GuideUiAction::StartDrill(_) => "开启教学演武",
        GuideUiAction::OpenQuizDrawer(_) => "答题校验理解",
        GuideUiAction::OpenPanel(_) => "前往目标面板",
        GuideUiAction::OpenHandbook => "打开引路手册",
        GuideUiAction::OpenCoachModal => "查看教练复盘",
        GuideUiAction::AutoNavigate(_) => "自动导航前往",
        GuideUiAction::OpenNpcRoster => "打开道友名录",
        GuideUiAction::OpenDailyChecklist => "查看每日日常",
    }
}

fn render_compact_pill(
    ctx: &egui::Context,
    state: &mut GuideClientState,
    label: &str,
    _snap: &GuideProgressSnapshot,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    actions: &mut Vec<GuideUiAction>,
) {
    egui::Area::new(egui::Id::new("xm_xianguide_compact_pill"))
        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, crate::ui::ui_world_hud::right_hud_stack_bottom(ctx)))
        .show(ctx, |ui| {
            show_skinned_panel(
                ui,
                skin,
                catalog,
                "ui_creator_bar_frame",
                egui::Margin::symmetric(10, 5),
                |ui, skin| {
                    ui.horizontal(|ui| {
                        paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 14.0);
                        ui.label(egui::RichText::new(label).size(11.5).color(GOLD_HI));
                        if state.collapsed && ui.small_button("展开").clicked() {
                            state.collapsed = false;
                        }
                        if ui.small_button("手册").clicked() {
                            state.handbook_open = true;
                            actions.push(GuideUiAction::OpenHandbook);
                        }
                    });
                },
            );
        });
}

fn render_graduated_pill(
    ctx: &egui::Context,
    state: &mut GuideClientState,
    snap: &GuideProgressSnapshot,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    actions: &mut Vec<GuideUiAction>,
) {
    let label = format!("问道初成 · {}/{}", snap.completed_count, snap.total_count);
    egui::Area::new(egui::Id::new("xm_xianguide_graduated_pill"))
        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, crate::ui::ui_world_hud::right_hud_stack_bottom(ctx)))
        .show(ctx, |ui| {
            show_skinned_panel(
                ui,
                skin,
                catalog,
                "ui_creator_bar_frame",
                egui::Margin::symmetric(10, 5),
                |ui, skin| {
                    ui.horizontal(|ui| {
                        paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 14.0);
                        ui.label(egui::RichText::new(label).size(11.5).color(JADE_HI));
                        if state.last_coach_summary.is_some() && ui.small_button("复盘").clicked() {
                            state.coach_modal_open = true;
                            actions.push(GuideUiAction::OpenCoachModal);
                        }
                        if ui.small_button("手册").clicked() {
                            state.handbook_open = true;
                            actions.push(GuideUiAction::OpenHandbook);
                        }
                    });
                },
            );
        });
}

fn render_optional_legacy_banner(
    ctx: &egui::Context,
    state: &mut GuideClientState,
    snap: &GuideProgressSnapshot,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
) {
    egui::Area::new(egui::Id::new("xm_xianguide_optional_banner"))
        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, crate::ui::ui_world_hud::right_hud_stack_bottom(ctx)))
        .show(ctx, |ui| {
            show_skinned_panel(
                ui,
                skin,
                catalog,
                "ui_creator_bar_frame",
                egui::Margin::symmetric(12, 7),
                |ui, skin| {
                    ui.horizontal(|ui| {
                        paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 14.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "青莲引路已自动回填 {}/{} 步",
                                snap.completed_count, snap.total_count
                            ))
                            .size(11.5)
                            .color(TEXT_PRIMARY),
                        );
                        if ui.small_button("开启指引").clicked() {
                            outbound.push(ClientMsg::Guide(GuideClientMsg::QueryGuideState));
                        }
                        if ui.small_button("暂不需要").clicked() {
                            state.optional_banner_dismissed = true;
                        }
                    });
                },
            );
        });
}


/// Unified Right-Side Character Guide (`右边人物指引`) hosting BOTH Newbie Guide (`青莲引路`)
/// and always-available Daily Activity Guides (`日常指引`) with click-to-auto-navigate.
#[allow(clippy::too_many_arguments)]
pub fn show_guide_tracker_card_with_daily(
    ctx: &egui::Context,
    state: &mut GuideClientState,
    game_data: &GameData,
    char_snap: Option<&CharSnapshot>,
    npc_talks_today: (u8, u8),
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    in_battle: bool,
    outbound: &mut Vec<ClientMsg>,
    actions: &mut Vec<GuideUiAction>,
) {
    let has_active_newbie = state
        .snapshot
        .as_ref()
        .is_some_and(|s| s.mode == WireGuideMode::Active && active_step_spec(game_data, s).is_some());

    if !state.daily_tracker.user_chose_tab {
        state.daily_tracker.active_tab = if has_active_newbie {
            RightGuideTab::NewbieGuide
        } else {
            RightGuideTab::DailyGuide
        };
    }

    if !in_battle {
        if let Some(cs) = char_snap {
            if !has_active_newbie || state.daily_tracker.active_tab == RightGuideTab::DailyGuide {
                show_right_daily_guide_card(
                    ctx,
                    &mut state.daily_tracker,
                    game_data,
                    cs,
                    npc_talks_today,
                    has_active_newbie,
                    catalog,
                    skin,
                    actions,
                );
                return;
            }
        }
    }

    show_guide_tracker_card(ctx, state, game_data, catalog, skin, in_battle, outbound, actions);
}
