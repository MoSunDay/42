//! Pure-Rust Native + WASM `egui 0.36` live battle top star-tier HUD badge & settlement highlight.

use game_data::ChallengeStar;
use xiantier::BPS_SCALE;

use crate::AssetCatalog;
use crate::ui::challenge_tier_state::{
    star_tier_accent, star_tier_icon_asset_id, ChallengeDialogueUiState,
};
use crate::ui::typography::rich_numeric_in;
use crate::ui::ui_battle_target::battle_top_banner_bottom_y;
use crate::ui::ui_skin::{paint_inline_emblem, UiSkinCache};
use crate::ui::ui_theme::{
    guofeng_card_frame, render_tiangan_seal, BG_PANEL, BORDER_GOLD, EMBER_HI, GOLD_HI, JADE_HI,
    SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

/// Render crisp star glyphs (`★` .. `★★★★★★★`) for the active battle tier badge.
pub fn format_star_glyphs(star: ChallengeStar) -> String {
    "★".repeat(usize::from(star.as_u8()))
}

/// Render the centered top-of-battle star-tier badge (vector seal fallback when no skin cache is supplied).
pub fn show_battle_tier_hud_badge(ctx: &egui::Context, state: &ChallengeDialogueUiState) {
    show_battle_tier_hud_badge_with_assets(ctx, state, None);
}

/// Render the centered top-of-battle star-tier badge with XianForge procedural star-tier seal icon.
pub fn show_battle_tier_hud_badge_with_assets(
    ctx: &egui::Context,
    state: &ChallengeDialogueUiState,
    mut assets: Option<(&mut UiSkinCache, &AssetCatalog)>,
) {
    let Some(badge) = &state.active_battle_tier else {
        return;
    };
    let accent = star_tier_accent(badge.star);
    let stars = format_star_glyphs(badge.star);
    let silver_x = (badge.silver_mult_bps as f32) / (BPS_SCALE as f32);
    let mat_x = (badge.material_qty_mult_bps as f32) / (BPS_SCALE as f32);

    egui::Area::new(egui::Id::new("xiantier_battle_tier_hud_badge"))
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, battle_top_banner_bottom_y(ctx)))
        .show(ctx, |ui| {
            let resp = egui::Frame::new()
                .fill(BG_PANEL.linear_multiply(0.92))
                .stroke(egui::Stroke::new(1.4, accent))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if let Some((skin, catalog)) = assets.as_mut() {
                            paint_inline_emblem(ui, skin, Some(*catalog), star_tier_icon_asset_id(badge.star), 18.0);
                        } else {
                            render_tiangan_seal(ui, badge.star.base_grade());
                        }
                        ui.colored_label(
                            accent,
                            egui::RichText::new(format!("{stars} {}", badge.tiangan_label))
                                .strong()
                                .size(13.0),
                        );
                        if badge.burn_active {
                            ui.colored_label(
                                EMBER_HI,
                                egui::RichText::new("「燃」燃烧满宝").strong().size(12.0),
                            );
                        } else if badge.gem_level == 0 {
                            ui.colored_label(TEXT_SECONDARY, "0宝石");
                        } else {
                            ui.colored_label(JADE_HI, format!("{}级宝石", badge.gem_level));
                        }
                        ui.separator();
                        ui.label(
                            rich_numeric_in(ui.ctx(), format!("银×{silver_x:.2} · 材×{mat_x:.2}"), 11.5, SAFE_HI),
                        );
                    });
                })
                .response;

            resp.on_hover_ui(|ui| {
                ui.colored_label(
                    GOLD_HI,
                    egui::RichText::new(format!(
                        "{} · {}★ {}",
                        badge.kind.zh_title(),
                        badge.star.as_u8(),
                        badge.tiangan_label
                    ))
                    .strong(),
                );
                ui.separator();
                ui.colored_label(TEXT_PRIMARY, format!("敌方装备：{}", badge.equip_summary));
                ui.colored_label(
                    if badge.burn_active { EMBER_HI } else { JADE_HI },
                    format!(
                        "宝石水准：{}",
                        if badge.gem_level == 0 {
                            "0 宝石".to_string()
                        } else if badge.burn_active {
                            format!("{} 级满潜能 (+50%)", badge.gem_level)
                        } else {
                            format!("{} 级安全宝石", badge.gem_level)
                        }
                    ),
                );
                ui.colored_label(TEXT_PRIMARY, format!("敌方灵兽：{}", badge.pet_summary));
                ui.colored_label(SAFE_HI, format!("额外掉落：{}", badge.extra_roll_summary));
            });
        });
}

/// Render one reward line inside the battle-end settlement card, visually highlighting
/// XianTier multiplier banners and `6★`/`7★` first-clear milestone announcements.
pub fn render_reward_line_highlighted(ui: &mut egui::Ui, line: &str) {
    if line.contains("首通荣誉") {
        guofeng_card_frame(EMBER_HI).show(ui, |ui| {
            ui.colored_label(GOLD_HI, egui::RichText::new(line).strong().size(13.0));
        });
        ui.add_space(3.0);
    } else if line.starts_with('【') && line.contains('★') {
        guofeng_card_frame(BORDER_GOLD).show(ui, |ui| {
            ui.colored_label(GOLD_HI, egui::RichText::new(line).strong().size(12.5));
        });
        ui.add_space(3.0);
    } else {
        ui.colored_label(SAFE_HI, format!("• {line}"));
    }
}
