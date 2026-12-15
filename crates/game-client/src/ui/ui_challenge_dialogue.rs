//! Pure-Rust Native + WASM `egui 0.36` Guofeng 「问道选星」 NPC Dialogue Challenge Modal.
//!
//! Renders the authoritative `ChallengeDialogueOfferView` (`1★ 戊-` .. `7★ 甲+`), live `xiantier`
//! enemy gear/gem/burn/pet & 4-channel reward multiplier previews, party readiness hints,
//! first-clear milestone toasts, and emits `ClientMsg::ChallengeTier(StartChallenge { .. })`.

use game_data::{ChallengeStar, GameData};
use shared_proto::{ChallengeDialogueOfferView, ChallengeStarOptionView, CharSnapshot, ClientMsg};
use xiantier::{
    evaluate_party_readiness, score_character_loadout, PartyReadinessHint, BPS_SCALE,
};

use crate::AssetCatalog;
pub use crate::ui::challenge_tier_state::{
    apply_challenge_tier_server_msg, build_start_challenge_msg, select_challenge_star,
    star_tier_accent, star_tier_icon_asset_id, star_tier_sfx_asset_id,
    take_pending_challenge_sfx, tick_challenge_tier_toast, ActiveBattleTierBadge,
    ChallengeDialogueUiState,
};
use crate::rendering::portrait_studio::PortraitTheme;
use crate::ui::item_icon_cache::ItemIconCache;
use crate::ui::ui_portrait_frame::{paint_guofeng_portrait_frame, PortraitFrameShape, PortraitFrameSpec};
use crate::ui::ui_skin::{paint_inline_emblem, UiSkinCache};
use crate::ui::typography::{rich_heading_in, rich_numeric_in};
use crate::ui::ui_theme::{
    guofeng_card_frame, render_tiangan_seal, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI,
    GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

/// Render the centered Guofeng 「问道选星」 dialogue modal (vector seal fallback when no skin cache is supplied).
pub fn show_challenge_dialogue_modal(
    ctx: &egui::Context,
    state: &mut ChallengeDialogueUiState,
    char_snap: Option<&CharSnapshot>,
    data: &GameData,
    outbound: &mut Vec<ClientMsg>,
) {
    show_challenge_dialogue_modal_with_assets(ctx, state, char_snap, data, None, outbound);
}

/// Render the centered Guofeng 「问道选星」 dialogue modal with XianForge procedural star-tier seals.
pub fn show_challenge_dialogue_modal_with_assets(
    ctx: &egui::Context,
    state: &mut ChallengeDialogueUiState,
    char_snap: Option<&CharSnapshot>,
    data: &GameData,
    assets: Option<(&mut UiSkinCache, &AssetCatalog)>,
    outbound: &mut Vec<ClientMsg>,
) {
    show_challenge_dialogue_modal_with_portraits(ctx, state, char_snap, data, assets, None, outbound);
}

/// Full Guofeng 「问道选星」 dialogue modal with 3-point cinema 3/4 NPC/Boss bust portrait & seals.
pub fn show_challenge_dialogue_modal_with_portraits(
    ctx: &egui::Context,
    state: &mut ChallengeDialogueUiState,
    char_snap: Option<&CharSnapshot>,
    data: &GameData,
    mut assets: Option<(&mut UiSkinCache, &AssetCatalog)>,
    mut icon_cache: Option<&mut ItemIconCache>,
    outbound: &mut Vec<ClientMsg>,
) {
    let Some(offer) = state.active_offer.clone() else {
        return;
    };

    let mut open = true;
    let mut launch_clicked = false;
    let mut close_clicked = false;
    let title = format!("问道选星 · {}（{}）", offer.npc_name, offer.kind.zh_title());

    egui::Window::new(title)
        .id(egui::Id::new("xiantier_challenge_dialogue_modal"))
        .open(&mut open)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .collapsible(false)
        .resizable(false)
        .default_width(740.0)
        .show(ctx, |ui| {
            let npc_asset_id = AssetCatalog::boss_asset_id_for_activity(offer.kind.activity_id())
                .unwrap_or("boss_star_mansion");
            let npc_tid = match (icon_cache.as_deref_mut(), assets.as_ref().map(|(_, c)| *c)) {
                (Some(cache), Some(cat)) => cache.ensure_npc_portrait(ui.ctx(), cat, npc_asset_id, 144),
                _ => None,
            };
            render_dialogue_header(ui, &offer, state.selected_star.base_grade(), npc_tid);
            ui.add_space(6.0);
            if let Some(act) = data.activity(offer.kind.activity_id()) {
                if !act.mechanic_title.is_empty() {
                    crate::ui::ui_theme::guofeng_card_frame(crate::ui::ui_theme::JADE_HI).show(ui, |ui| {
                        ui.colored_label(
                            crate::ui::ui_theme::GOLD_HI,
                            egui::RichText::new(format!("玩法专属机制 · 【{}】", act.mechanic_title))
                                .strong()
                                .size(12.0),
                        );
                        ui.colored_label(
                            crate::ui::ui_theme::TEXT_PRIMARY,
                            egui::RichText::new(&act.mechanic_summary).size(11.0),
                        );
                    });
                    ui.add_space(6.0);
                }
            }

            ui.columns(2, |cols| {
                let prev_star = state.selected_star;
                render_star_selector_column(
                    &mut cols[0],
                    &offer,
                    &mut state.selected_star,
                    assets.as_mut().map(|(s, c)| (&mut **s, *c)),
                );
                if state.selected_star != prev_star {
                    state.pending_sfx_id = Some(star_tier_sfx_asset_id(state.selected_star));
                }
                if let Some(opt) = offer
                    .options
                    .iter()
                    .find(|o| o.star == state.selected_star)
                    .or_else(|| offer.options.first())
                {
                    render_star_detail_card(&mut cols[1], opt, char_snap, assets.as_mut().map(|(s, c)| (&mut **s, *c)));
                }
            });

            ui.add_space(8.0);
            ui.separator();
            ui.horizontal(|ui| {
                if !offer.multi_stage_lock {
                    ui.checkbox(&mut state.interactive_mode, "实时回合制实战");
                } else {
                    ui.colored_label(EMBER_HI, "【锁定】多关副本：入场即锁定星级，全程不可中途切星");
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let accent = star_tier_accent(state.selected_star);
                    let btn_label = format!(
                        "【战】以 {}★ {} 启战",
                        state.selected_star.as_u8(),
                        state.selected_star.zh_badge()
                    );
                    let launch_btn = egui::Button::new(
                        egui::RichText::new(btn_label).strong().color(GOLD_HI).size(14.5),
                    )
                    .fill(egui::Color32::from_rgb(76, 36, 18))
                    .stroke(egui::Stroke::new(1.5, accent));
                    if ui.add_sized(egui::vec2(178.0, 32.0), launch_btn).clicked() {
                        launch_clicked = true;
                    }
                    if ui.button("暂缓告辞").clicked() {
                        close_clicked = true;
                    }
                });
            });
        });

    if launch_clicked {
        state.pending_sfx_id = Some(crate::ui::challenge_tier_state::star_tier_sfx_asset_id(state.selected_star));
        if let Some(msg) = build_start_challenge_msg(state) {
            outbound.push(msg);
        }
        state.active_offer = None;
    } else if !open || close_clicked {
        state.active_offer = None;
    }
}

/// Render a subtle top-center honor banner upon achieving first-clear `6★ 甲` / `7★ 甲+`.
pub fn show_first_clear_milestone_toast(ctx: &egui::Context, state: &ChallengeDialogueUiState) {
    let Some((banner, bonuses, _)) = &state.first_clear_toast else {
        return;
    };
    egui::Area::new(egui::Id::new("xiantier_first_clear_toast"))
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 62.0))
        .interactable(false)
        .show(ctx, |ui| {
            guofeng_card_frame(EMBER_HI).show(ui, |ui| {
                ui.colored_label(GOLD_HI, egui::RichText::new(banner).strong().size(15.0));
                if !bonuses.is_empty() {
                    ui.colored_label(SAFE_HI, bonuses.join(" · "));
                }
            });
        });
}

fn render_dialogue_header(
    ui: &mut egui::Ui,
    offer: &ChallengeDialogueOfferView,
    selected_grade: game_data::Grade,
    npc_portrait: Option<egui::TextureId>,
) {
    guofeng_card_frame(BORDER_GOLD).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            paint_guofeng_portrait_frame(
                ui,
                npc_portrait,
                PortraitFrameSpec {
                    size: 66.0,
                    shape: PortraitFrameShape::OctagonJade,
                    theme: PortraitTheme::CelestialNpc,
                    grade: Some(selected_grade),
                    badge: Some("仙"),
                    fallback_glyph: "尊",
                    burn_active: matches!(selected_grade, game_data::Grade::Jia),
                    clickable: false,
                },
            );
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(GOLD_HI, egui::RichText::new(&offer.npc_name).strong().size(15.5));
                    ui.separator();
                    ui.colored_label(
                        JADE_HI,
                        format!("今日剩余 {}/{}", offer.remaining_daily_quota, offer.daily_limit),
                    );
                    if let Some(hi) = offer.highest_cleared_star {
                        ui.separator();
                        ui.colored_label(SAFE_HI, format!("历史最高：{}★ {}", hi.as_u8(), hi.zh_badge()));
                    }
                });
                ui.add_space(4.0);
                ui.colored_label(TEXT_PRIMARY, &offer.dialogue_greeting);
            });
        });
    });
}

fn render_star_seal_icon(
    ui: &mut egui::Ui,
    star: ChallengeStar,
    size: f32,
    assets: &mut Option<(&mut UiSkinCache, &AssetCatalog)>,
) {
    if let Some((skin, catalog)) = assets.as_mut() {
        paint_inline_emblem(ui, skin, Some(*catalog), star_tier_icon_asset_id(star), size);
    } else {
        render_tiangan_seal(ui, star.base_grade());
    }
}

fn render_star_selector_column(
    ui: &mut egui::Ui,
    offer: &ChallengeDialogueOfferView,
    selected: &mut ChallengeStar,
    mut assets: Option<(&mut UiSkinCache, &AssetCatalog)>,
) {
    ui.colored_label(GOLD_HI, egui::RichText::new("择定试炼星级（戊- 至 甲+）").strong().size(13.5));
    ui.add_space(4.0);
    for opt in &offer.options {
        let is_sel = *selected == opt.star;
        let accent = star_tier_accent(opt.star);
        let fill = if is_sel { egui::Color32::from_rgb(44, 30, 18) } else { BG_INSET };
        let stroke = if is_sel { egui::Stroke::new(1.6, accent) } else { egui::Stroke::new(0.9, BORDER_SUBTLE) };
        egui::Frame::new()
            .fill(fill)
            .stroke(stroke)
            .corner_radius(egui::CornerRadius::same(5))
            .inner_margin(egui::Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    render_star_seal_icon(ui, opt.star, 18.0, &mut assets);
                    let star_text = format!(
                        "{}★ {}  ·  银×{:.2}",
                        opt.star.as_u8(),
                        opt.tiangan_label,
                        (opt.silver_mult_bps as f32) / (BPS_SCALE as f32)
                    );
                    let resp = ui.add_enabled(
                        opt.unlocked,
                        egui::Button::new(egui::RichText::new(star_text).color(accent).strong()).frame(false),
                    );
                    if resp.clicked() {
                        *selected = opt.star;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if opt.cleared_before {
                            ui.colored_label(SAFE_HI, "【已破】");
                        }
                        if opt.star == offer.recommended_star {
                            ui.colored_label(JADE_HI, "推荐");
                        }
                        if opt.burn_active {
                            ui.colored_label(EMBER_HI, "「燃」全燃");
                        }
                    });
                });
            });
        ui.add_space(3.0);
    }
}

fn render_star_detail_card(
    ui: &mut egui::Ui,
    opt: &ChallengeStarOptionView,
    char_snap: Option<&CharSnapshot>,
    mut assets: Option<(&mut UiSkinCache, &AssetCatalog)>,
) {
    let accent = star_tier_accent(opt.star);
    guofeng_card_frame(accent).show(ui, |ui| {
        ui.horizontal(|ui| {
            render_star_seal_icon(ui, opt.star, 24.0, &mut assets);
            ui.label(rich_heading_in(ui.ctx(), format!("{}★ {}", opt.star.as_u8(), opt.label), 15.5, accent));
        });
        ui.add_space(4.0);
        let risk_ratio = (opt.star.as_u8() as f32 / 7.0).clamp(0.14, 1.0);
        let silver_x = (opt.silver_mult_bps as f32) / (BPS_SCALE as f32);
        let reward_ratio = ((silver_x - 0.5) / 3.0).clamp(0.18, 1.0);
        for (lbl, ratio, col, val_txt) in [
            ("险境威压", risk_ratio, if opt.burn_active { EMBER_HI } else { PVP_HI }, format!("{}★ 阶", opt.star.as_u8())),
            ("灵宝收益", reward_ratio, GOLD_HI, format!("银两 ×{silver_x:.2}")),
        ] {
            ui.horizontal(|ui| {
                ui.colored_label(TEXT_SECONDARY, egui::RichText::new(lbl).size(10.5));
                let (br, _) = ui.allocate_exact_size(egui::vec2(146.0, 8.0), egui::Sense::hover());
                ui.painter().rect_filled(br, 3.0, BG_INSET);
                ui.painter().rect_filled(
                    egui::Rect::from_min_size(br.min, egui::vec2(br.width() * ratio, br.height())),
                    3.0,
                    col,
                );
                ui.label(rich_numeric_in(ui.ctx(), val_txt, 10.5, col));
            });
        }
        ui.separator();

        render_spec_row(ui, "敌方装备：", &opt.equip_summary, TEXT_PRIMARY);
        let gem_color = if opt.potential_active {
            EMBER_HI
        } else if opt.gem_level == 0 {
            TEXT_SECONDARY
        } else {
            JADE_HI
        };
        render_spec_row(ui, "宝石水准：", &opt.gem_summary, gem_color);
        render_spec_row(
            ui,
            "敌方灵兽：",
            &opt.pet_summary,
            if opt.burn_active { EMBER_HI } else { TEXT_PRIMARY },
        );
        render_spec_row(ui, "法器武装：", &format!("{} 槽战术法器", opt.artifact_slots), TEXT_SECONDARY);

        ui.add_space(5.0);
        ui.separator();
        ui.colored_label(GOLD_HI, egui::RichText::new("阶梯奖励系数").strong().size(13.5));
        let silver_x = (opt.silver_mult_bps as f32) / (BPS_SCALE as f32);
        let mat_x = (opt.material_qty_mult_bps as f32) / (BPS_SCALE as f32);
        let rare_x = (opt.rare_treasure_mult_bps as f32) / (BPS_SCALE as f32);
        let vig_x = (opt.vigor_mult_bps as f32) / (BPS_SCALE as f32);
        ui.colored_label(SAFE_HI, format!("银两 ×{silver_x:.2}  ·  材料/宝石 ×{mat_x:.2}"));
        ui.colored_label(
            JADE_HI,
            format!("{}  ·  甲品至宝 ×{rare_x:.2}（上限2.20x）", opt.extra_roll_summary),
        );
        ui.colored_label(TEXT_SECONDARY, format!("胜场精力倍率 ×{vig_x:.2}"));

        ui.add_space(6.0);
        let (hint_text, hint_color) = resolve_readiness_display(opt, char_snap);
        guofeng_card_frame(hint_color).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.colored_label(TEXT_SECONDARY, "己方适配评估：");
                ui.colored_label(hint_color, egui::RichText::new(hint_text).strong());
            });
        });
    });
}

fn render_spec_row(ui: &mut egui::Ui, label: &str, value: &str, color: egui::Color32) {
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(TEXT_SECONDARY, label);
        ui.colored_label(color, value);
    });
}

fn resolve_readiness_display(
    opt: &ChallengeStarOptionView,
    char_snap: Option<&CharSnapshot>,
) -> (String, egui::Color32) {
    if let Some(snap) = char_snap {
        let score = score_character_loadout(&snap.equipment, &snap.pets);
        let hint = evaluate_party_readiness(score, opt.star);
        let color = match hint {
            PartyReadinessHint::Easy => SAFE_HI,
            PartyReadinessHint::Matched => JADE_HI,
            PartyReadinessHint::Challenging => GOLD_HI,
            PartyReadinessHint::Extreme => PVP_HI,
        };
        return (hint.zh_label().to_string(), color);
    }
    let color = if opt.star >= ChallengeStar::Star6Jia {
        PVP_HI
    } else if opt.star >= ChallengeStar::Star4Bing {
        GOLD_HI
    } else {
        SAFE_HI
    };
    (opt.recommended_power_hint.clone(), color)
}
