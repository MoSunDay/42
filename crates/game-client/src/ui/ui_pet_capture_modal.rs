//! Pure-Rust WASM/Native `egui 0.36` 20x Guofeng Post-Capture 3-Factor Rating Showcase Modal
//! (`ServerMsg::PetCapturedNotice`):
//! - Displays adaptive 3D carved octagonal pet portrait, continuous aptitude range meter,
//!   3-factor stacked Tiangan rating breakdown gauge, and high-precision SDF skill badge cards.
//! - Provides 4 in-place progression actions: `加入随身编队`, `打开炼灵工作台`,
//!   `放生返洗髓丹` (with mandatory `丙+` double-confirmation anti-misclick guard), and `收起继续探索`.

use game_data::{GameData, Grade, PetSkillTier};
use shared_proto::{CharSnapshot, ClientMsg};

use crate::assets::catalog::AssetCatalog;
use crate::rendering::portrait_studio::PortraitTheme;
use crate::ui::item_icon_cache::ItemIconCache;
use crate::ui::pet_charts::{paint_aptitude_range_meter, paint_rating_breakdown_gauge, RatingGaugeSpec};
use crate::ui::pet_ui::skill_matrix::paint_pet_skill_badge_tile;
use crate::ui::typography::rich_heading_in;
use crate::ui::ui_pet_capture_state::{
    first_free_loadout_slot, is_high_grade_release_protected, pet_role_zh, pet_skill_tier_color,
    wash_pill_refund_for_grade, PetCaptureModalState, PetCaptureUiAction,
};
use crate::ui::ui_pet_realm_hud::grade_zh_tag;
use crate::ui::ui_pet_realm_spawns::hourly_spawn_grade_color;
use crate::ui::ui_portrait_frame::{paint_guofeng_portrait_frame, PortraitFrameShape, PortraitFrameSpec};
use crate::ui::ui_skin::{
    paint_inline_emblem, paint_skinned_divider, show_skinned_panel, skinned_button, UiSkinCache,
};
use crate::ui::ui_theme::{
    grade_color, BG_CARD, BG_INSET, BORDER_GOLD, EMBER_HI, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI,
    TEXT_PRIMARY, TEXT_SECONDARY,
};

fn next_grade_and_delta(score: u16, rf: &game_data::PetRatingFormulaConfig) -> (Option<Grade>, u16) {
    if score < rf.threshold_ding {
        (Some(Grade::Ding), rf.threshold_ding.saturating_sub(score))
    } else if score < rf.threshold_bing {
        (Some(Grade::Bing), rf.threshold_bing.saturating_sub(score))
    } else if score < rf.threshold_yi {
        (Some(Grade::Yi), rf.threshold_yi.saturating_sub(score))
    } else if score < rf.threshold_jia {
        (Some(Grade::Jia), rf.threshold_jia.saturating_sub(score))
    } else {
        (None, 0)
    }
}

/// Render the 20x Post-Capture 3-Factor Rating Showcase Modal when a `PetCapturedNotice` is queued.
#[allow(clippy::too_many_arguments)]
pub fn render_pet_capture_showcase_modal(
    ctx: &egui::Context,
    state: &mut PetCaptureModalState,
    char_snap: Option<&CharSnapshot>,
    game_data: &GameData,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    mut icon_cache: Option<&mut ItemIconCache>,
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
                ui,
                skin,
                catalog,
                "ui_login_card_frame",
                egui::Margin::symmetric(18, 14),
                |ui, skin| {
                    ui.set_width(512.0);
                    ui.horizontal(|ui| {
                        paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 18.0);
                        let title = if entry.escrowed {
                            "整点明雷捷报 · 护灵伏诛灵兽归囊！"
                        } else if is_bing_plus {
                            "万灵栖境奇遇 · 捕获珍稀丙+召唤兽！"
                        } else {
                            "万灵栖境捷报 · 成功收服野生召唤兽"
                        };
                        ui.label(rich_heading_in(ui.ctx(), title, 15.0, g_col));
                    });
                    ui.add_space(4.0);
                    paint_skinned_divider(ui, skin, catalog, 512.0);
                    ui.add_space(6.0);

                    let frame_col = if is_bing_plus { g_col } else { BORDER_GOLD };
                    egui::Frame::new()
                        .fill(BG_INSET.gamma_multiply(0.94))
                        .stroke(egui::Stroke::new(if is_bing_plus { 1.6 } else { 1.0 }, frame_col))
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(10, 9))
                        .show(ui, |ui| {
                            ui.set_width(492.0);
                            ui.horizontal_top(|ui| {
                                let tid = match (icon_cache.as_deref_mut(), catalog) {
                                    (Some(c), Some(cat)) => {
                                        c.ensure_pet_portrait(ui.ctx(), cat, asset_id, pet.grade, 144)
                                    }
                                    _ => None,
                                };
                                paint_guofeng_portrait_frame(
                                    ui,
                                    tid,
                                    PortraitFrameSpec {
                                        size: 94.0,
                                        shape: PortraitFrameShape::OctagonJade,
                                        theme: PortraitTheme::SpiritPet(pet.grade),
                                        grade: Some(pet.grade),
                                        badge: Some(pet.grade.zh_name()),
                                        fallback_glyph: g_tag,
                                        burn_active: pet.burn_active,
                                        clickable: false,
                                    },
                                );
                                ui.add_space(10.0);
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!("[{g_tag}] {}", pet.name))
                                                .size(15.0)
                                                .strong()
                                                .color(g_col),
                                        );
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{} · 第{}代",
                                                pet_role_zh(pet.role),
                                                pet.generation.max(1)
                                            ))
                                            .size(10.8)
                                            .color(TEXT_SECONDARY),
                                        );
                                    });
                                    ui.add_space(4.0);
                                    let rf = &game_data.pets.rating_formula;
                                    let total = pet.rating_score.max(pet.rating_breakdown.total_score);
                                    let (next_g, delta) = next_grade_and_delta(total, rf);
                                    paint_rating_breakdown_gauge(
                                        ui,
                                        364.0,
                                        RatingGaugeSpec {
                                            breakdown: &pet.rating_breakdown,
                                            grade: pet.grade,
                                            next_grade: next_g,
                                            points_to_next: delta,
                                            formula: rf,
                                        },
                                    );
                                    ui.add_space(4.0);
                                    paint_aptitude_range_meter(
                                        ui,
                                        364.0,
                                        pet.aptitude,
                                        (rf.aptitude_min, rf.aptitude_max),
                                        pet.grade,
                                    );
                                    ui.add_space(3.0);
                                    let (trade_txt, trade_col) = if pet.tradable {
                                        ("★ 丙+ 可自由交易 · 坊市流通", SAFE_HI)
                                    } else {
                                        ("绑定专属 · 可洗髓 / 合宠 / 放生返洗髓丹", TEXT_SECONDARY)
                                    };
                                    ui.label(egui::RichText::new(trade_txt).size(10.2).color(trade_col));
                                });
                            });
                        });

                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(format!("随机天生灵诀（{} / 6 格 · 悬停阅详）", pet.skills.len()))
                            .size(11.5)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(6.0, 5.0);
                        for sid in &pet.skills {
                            let (sname, tier, desc) = game_data
                                .pet_skills
                                .find_skill(sid)
                                .map(|s| (s.name, s.tier, s.description))
                                .unwrap_or((sid.as_str(), PetSkillTier::Low, "天生技能"));
                            let col = pet_skill_tier_color(tier);
                            let stid = icon_cache
                                .as_deref_mut()
                                .and_then(|c| c.ensure_pet_skill_icon(ui.ctx(), sid, 56));
                            let resp = egui::Frame::new()
                                .fill(BG_CARD)
                                .stroke(egui::Stroke::new(
                                    if tier == PetSkillTier::Special { 1.35 } else { 0.95 },
                                    col.linear_multiply(0.85),
                                ))
                                .corner_radius(egui::CornerRadius::same(5))
                                .inner_margin(egui::Margin::symmetric(6, 3))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let (ir, _) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
                                        paint_pet_skill_badge_tile(
                                            ui.painter(),
                                            ir,
                                            stid,
                                            tier,
                                            &sname.chars().next().unwrap_or('技').to_string(),
                                        );
                                        ui.label(egui::RichText::new(sname).size(10.8).strong().color(col));
                                    });
                                })
                                .response;
                            resp.on_hover_text(format!("【{sname}】\n{desc}"));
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
                                        .size(11.0)
                                        .strong()
                                        .color(PVP_HI),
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
                            ui,
                            skin,
                            catalog,
                            "ui_btn_cta_gold_9slice",
                            Some("ui_btn_cta_gold_hover_9slice"),
                            None,
                            &slot_lbl,
                            egui::vec2(114.0, 28.0),
                            GOLD_HI,
                            11.0,
                            free_slot.is_some(),
                        )
                        .clicked()
                        {
                            if let Some(sl) = free_slot {
                                outbound.push(ClientMsg::SetPetLoadout {
                                    pet_id: pet.pet_id,
                                    loadout_slot: sl,
                                });
                                pop_current = true;
                            }
                        }
                        if skinned_button(
                            ui,
                            skin,
                            catalog,
                            "ui_btn_jade_9slice",
                            None,
                            None,
                            "打开炼灵工作台",
                            egui::vec2(118.0, 28.0),
                            JADE_HI,
                            11.0,
                            true,
                        )
                        .clicked()
                        {
                            actions.push(PetCaptureUiAction::OpenPetWorkbench {
                                pet_id: Some(pet.pet_id),
                                open_fusion_tab: false,
                            });
                            pop_current = true;
                        }
                        if skinned_button(
                            ui,
                            skin,
                            catalog,
                            "ui_btn_jade_9slice",
                            None,
                            None,
                            &format!("放生返丹(+{wash_refund})"),
                            egui::vec2(118.0, 28.0),
                            if is_bing_plus { EMBER_HI } else { SAFE_HI },
                            11.0,
                            true,
                        )
                        .clicked()
                        {
                            if is_bing_plus {
                                state.release_confirm_pet_id = Some(pet.pet_id);
                            } else {
                                outbound.push(ClientMsg::ReleasePet { pet_id: pet.pet_id });
                                pop_current = true;
                            }
                        }
                        if skinned_button(
                            ui,
                            skin,
                            catalog,
                            "ui_btn_jade_9slice",
                            None,
                            None,
                            "收起继续探索",
                            egui::vec2(106.0, 28.0),
                            TEXT_SECONDARY,
                            11.0,
                            true,
                        )
                        .clicked()
                        {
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
