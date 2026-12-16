//! Pure-Rust WASM/Native `egui 0.36` Post-Capture 3-Factor Rating Showcase Modal
//! (`ServerMsg::PetCapturedNotice`):
//! - Displays 3D procedural pet preview, continuous aptitude, tier-colored random skills,
//!   `天资分 + 技能数分 + 技能等级分 = 总分` breakdown, and tradability badge.
//! - Provides 4 in-place progression actions: `加入随身编队`, `打开炼灵工作台`,
//!   `放生返洗髓丹` (with mandatory `丙+` double-confirmation anti-misclick guard), and `收起继续探索`.

use game_data::{GameData, PetSkillTier};
use shared_proto::{CharSnapshot, ClientMsg};

use crate::assets::catalog::AssetCatalog;
use crate::ui::item_icon_cache::ItemIconCache;
use crate::ui::ui_pet_capture_state::{
    first_free_loadout_slot, is_high_grade_release_protected, pet_role_zh, pet_skill_tier_color,
    wash_pill_refund_for_grade, PetCaptureModalState, PetCaptureUiAction,
};
use crate::ui::ui_pet_realm_hud::grade_zh_tag;
use crate::ui::ui_pet_realm_spawns::hourly_spawn_grade_color;
use crate::ui::ui_skin::{
    paint_inline_emblem, paint_skinned_divider, show_skinned_panel, skinned_button, UiSkinCache,
};
use crate::ui::ui_theme::{
    grade_color, grade_seal_bg, paint_tex_tile, render_stat_bar, BG_CARD, BG_INSET, BORDER_GOLD,
    EMBER_HI, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

/// Render the Post-Capture 3-Factor Rating Showcase Modal when a `PetCapturedNotice` is queued.
#[allow(clippy::too_many_arguments)]
pub fn render_pet_capture_showcase_modal(
    ctx: &egui::Context,
    state: &mut PetCaptureModalState,
    char_snap: Option<&CharSnapshot>,
    game_data: &GameData,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    icon_cache: Option<&mut ItemIconCache>,
    outbound: &mut Vec<ClientMsg>,
    actions: &mut Vec<PetCaptureUiAction>,
) {
    let Some(entry) = state.queue.front().cloned() else {
        return;
    };
    let pet = &entry.pet;
    let is_bing_plus = is_high_grade_release_protected(pet.grade);
    let g_tag = grade_zh_tag(pet.grade);
    let g_col = if is_bing_plus {
        hourly_spawn_grade_color(pet.grade)
    } else {
        grade_color(pet.grade)
    };
    let asset_id = game_data
        .pet(&pet.archetype_id)
        .map(|a| a.asset_id.as_str())
        .unwrap_or("pet_paopao");
    let wash_refund = wash_pill_refund_for_grade(pet.grade);
    let already_slotted = pet.loadout_slot.is_some()
        || char_snap.is_some_and(|s| {
            s.pets
                .iter()
                .any(|p| p.pet_id == pet.pet_id && p.loadout_slot.is_some())
        });
    let free_slot = if already_slotted {
        None
    } else {
        char_snap.and_then(|s| first_free_loadout_slot(s, game_data.pets.max_loadout_slots))
    };
    let confirming_release = state.release_confirm_pet_id == Some(pet.pet_id);
    let mut pop_current = false;

    let screen = ctx.content_rect();
    ctx.layer_painter(egui::LayerId::new(
        egui::Order::Middle,
        egui::Id::new("xm_pet_capture_modal_scrim"),
    ))
    .rect_filled(screen, 0.0, egui::Color32::from_rgba_unmultiplied(6, 10, 22, 128));

    egui::Area::new(egui::Id::new("xm_pet_capture_showcase_modal"))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            show_skinned_panel(
                ui, skin, catalog, "ui_login_card_frame", egui::Margin::symmetric(18, 14),
                |ui, skin| {
                    ui.set_width(500.0);
                    ui.horizontal(|ui| {
                        paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 17.0);
                        let title = if entry.escrowed {
                            "整点明雷捷报 · 护灵伏诛灵兽归囊！"
                        } else if is_bing_plus {
                            "万灵栖境奇遇 · 捕获珍稀丙+召唤兽！"
                        } else {
                            "万灵栖境捷报 · 成功收服野生召唤兽"
                        };
                        ui.label(egui::RichText::new(title).size(14.5).strong().color(g_col));
                    });
                    ui.add_space(4.0);
                    paint_skinned_divider(ui, skin, catalog, 500.0);
                    ui.add_space(6.0);

                    let frame_col = if is_bing_plus { g_col } else { BORDER_GOLD };
                    egui::Frame::new()
                        .fill(BG_INSET.gamma_multiply(0.94))
                        .stroke(egui::Stroke::new(if is_bing_plus { 1.6 } else { 1.0 }, frame_col))
                        .corner_radius(egui::CornerRadius::same(7))
                        .inner_margin(egui::Margin::symmetric(10, 9))
                        .show(ui, |ui| {
                            ui.set_width(480.0);
                            ui.horizontal_top(|ui| {
                                let (pr, _) = ui.allocate_exact_size(egui::vec2(96.0, 96.0), egui::Sense::hover());
                                let tid = match (icon_cache, catalog) {
                                    (Some(c), Some(cat)) => c.ensure_asset_icon(ui.ctx(), cat, asset_id, pet.grade, 112),
                                    _ => None,
                                };
                                paint_tex_tile(
                                    ui.painter(), pr, tid, grade_seal_bg(pet.grade), frame_col,
                                    6.0, g_tag, 15.0, g_col,
                                );
                                ui.add_space(10.0);
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!("[{g_tag}] {}", pet.name))
                                                .size(15.0).strong().color(g_col),
                                        );
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{} · 第{}代",
                                                pet_role_zh(pet.role),
                                                pet.generation
                                            ))
                                            .size(11.0).color(TEXT_SECONDARY),
                                        );
                                    });
                                    ui.add_space(3.0);
                                    render_stat_bar(
                                        ui,
                                        &format!("连续天资 {} / 220", pet.aptitude),
                                        u32::from(pet.aptitude.saturating_sub(100)),
                                        120,
                                        g_col,
                                        230.0,
                                    );
                                    ui.add_space(4.0);
                                    let bd = &pet.rating_breakdown;
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "三维评分：天资 {} + 技能数 {} + 技能等级 {} = 总分 {}",
                                            bd.aptitude_score,
                                            bd.skill_count_score,
                                            bd.skill_tier_score,
                                            pet.rating_score.max(bd.total_score),
                                        ))
                                        .size(11.0).strong().color(GOLD_HI),
                                    );
                                    let (trade_txt, trade_col) = if pet.tradable {
                                        ("★ 丙+ 可自由交易 · 坊市流通", SAFE_HI)
                                    } else {
                                        ("绑定专属 · 可洗髓 / 合宠 / 放生返洗髓丹", TEXT_SECONDARY)
                                    };
                                    ui.label(egui::RichText::new(trade_txt).size(10.5).color(trade_col));
                                });
                            });
                        });

                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(format!("随机天生灵诀（{} / 6 格）", pet.skills.len()))
                            .size(11.5).strong().color(TEXT_PRIMARY),
                    );
                    ui.add_space(3.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(6.0, 5.0);
                        for sid in &pet.skills {
                            let (sname, tier) = game_data
                                .pet_skills
                                .find_skill(sid)
                                .map(|s| (s.name, s.tier))
                                .unwrap_or((sid.as_str(), PetSkillTier::Low));
                            let col = pet_skill_tier_color(tier);
                            let pfx = match tier {
                                PetSkillTier::Low => "低",
                                PetSkillTier::High => "高",
                                PetSkillTier::Special => "特",
                            };
                            egui::Frame::new()
                                .fill(BG_CARD)
                                .stroke(egui::Stroke::new(1.0, col.linear_multiply(0.85)))
                                .corner_radius(egui::CornerRadius::same(4))
                                .inner_margin(egui::Margin::symmetric(7, 3))
                                .show(ui, |ui| {
                                    ui.label(egui::RichText::new(format!("[{pfx}] {sname}")).size(10.5).strong().color(col));
                                });
                        }
                    });

                    if confirming_release {
                        ui.add_space(6.0);
                        egui::Frame::new()
                            .fill(egui::Color32::from_rgba_unmultiplied(46, 14, 18, 230))
                            .stroke(egui::Stroke::new(1.2, PVP_HI))
                            .corner_radius(egui::CornerRadius::same(5))
                            .inner_margin(egui::Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "高品{g_tag}珍稀灵兽！放生不可逆，确认返还 +{wash_refund} 洗髓丹？"
                                        ))
                                        .size(11.0).strong().color(PVP_HI),
                                    );
                                    if ui.small_button("确认放生").clicked() {
                                        outbound.push(ClientMsg::ReleasePet { pet_id: pet.pet_id });
                                        state.release_confirm_pet_id = None;
                                        pop_current = true;
                                    }
                                    if ui.small_button("取消").clicked() {
                                        state.release_confirm_pet_id = None;
                                    }
                                });
                            });
                    }

                    ui.add_space(9.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let slot_lbl = if already_slotted {
                            "已在编队".to_string()
                        } else if let Some(sl) = free_slot {
                            format!("加入编队(#{})", sl + 1)
                        } else {
                            "编队已满(20)".to_string()
                        };
                        if skinned_button(
                            ui, skin, catalog, "ui_btn_cta_gold_9slice",
                            Some("ui_btn_cta_gold_hover_9slice"), None,
                            &slot_lbl, egui::vec2(114.0, 28.0), GOLD_HI, 11.0, free_slot.is_some(),
                        ).clicked() {
                            if let Some(sl) = free_slot {
                                outbound.push(ClientMsg::SetPetLoadout { pet_id: pet.pet_id, loadout_slot: sl });
                                pop_current = true;
                            }
                        }
                        if skinned_button(
                            ui, skin, catalog, "ui_btn_jade_9slice", None, None,
                            "打开炼灵工作台", egui::vec2(118.0, 28.0), JADE_HI, 11.0, true,
                        ).clicked() {
                            actions.push(PetCaptureUiAction::OpenPetWorkbench {
                                pet_id: Some(pet.pet_id),
                                open_fusion_tab: false,
                            });
                            pop_current = true;
                        }
                        if skinned_button(
                            ui, skin, catalog, "ui_btn_jade_9slice", None, None,
                            &format!("放生返丹(+{wash_refund})"), egui::vec2(118.0, 28.0),
                            if is_bing_plus { EMBER_HI } else { SAFE_HI }, 11.0, true,
                        ).clicked() {
                            if is_bing_plus {
                                state.release_confirm_pet_id = Some(pet.pet_id);
                            } else {
                                outbound.push(ClientMsg::ReleasePet { pet_id: pet.pet_id });
                                pop_current = true;
                            }
                        }
                        if skinned_button(
                            ui, skin, catalog, "ui_btn_jade_9slice", None, None,
                            "收起继续探索", egui::vec2(106.0, 28.0), TEXT_SECONDARY, 11.0, true,
                        ).clicked() {
                            state.release_confirm_pet_id = None;
                            pop_current = true;
                        }
                    });
                },
            );
        });

    if pop_current {
        state.queue.pop_front();
        state.release_confirm_pet_id = None;
    }
}
