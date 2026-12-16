//! 20x Guofeng Fusion Furnace Tab (`tab_fusion.rs`):
//! - Left/Right sculpted dual-parent portrait selectors (Main 65% vs Sub 35%)
//! - Live `paint_fusion_odds_chart` (65/35 archetype inheritance bar + aptitude distribution peak)
//! - Dual-Pet 6-Axis Bagua Radar overlay comparing Main & Sub combat profiles
//! - Icon-backed Candidate Skill Pool matrix with overlap-dedup & special-skill highlight

use std::collections::HashSet;

use game_data::{Grade, PetSkillTier};
use shared_proto::ClientMsg;

use crate::rendering::portrait_studio::PortraitTheme;
use crate::ui::pet_charts::{
    normalize_pet_six_stats, paint_fusion_odds_chart, paint_fusion_skill_pool_grid,
    paint_pet_six_axis_radar, pet_six_stats_raw, FusionOddsSpec, FusionSkillChip, PetRadarSeries,
};
use crate::ui::pet_ui::PetUiServices;
use crate::ui::pet_workbench::{PetWorkbenchCard, PetWorkbenchState};
use crate::ui::typography::{rich_caption, rich_heading_in, rich_numeric_in};
use crate::ui::ui_pet_subtabs::push_or_banner;
use crate::ui::ui_portrait_frame::{paint_guofeng_portrait_frame, PortraitFrameShape, PortraitFrameSpec};
use crate::ui::ui_theme::{
    grade_color, BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI, GOLD_HI, JADE_HI,
    SAFE_HI, TEXT_SECONDARY,
};

/// Render the upgraded Guofeng Fusion Furnace tab (`炼妖合宠`).
pub fn render_fusion_tab_20x<F>(
    ui: &mut egui::Ui,
    state: &mut PetWorkbenchState,
    services: &mut PetUiServices<'_, F>,
    outbound: &mut Vec<ClientMsg>,
) where
    F: FnMut(&str, Grade, u32) -> Option<egui::TextureId>,
{
    let cards = state.pet_cards();

    // 1. Top Dual-Parent Portrait Selectors (Main 65% | Sub 35%)
    ui.columns(2, |cols| {
        for (col_idx, (title, accent, is_main)) in [
            ("主宠玉座（65% 造型继承）", GOLD_HI, true),
            ("副宠玉座（35% 造型继承）", JADE_HI, false),
        ]
        .into_iter()
        .enumerate()
        {
            egui::Frame::new()
                .fill(BG_INSET)
                .stroke(egui::Stroke::new(0.95, accent.linear_multiply(0.55)))
                .corner_radius(7.0)
                .inner_margin(egui::Margin::same(8))
                .show(&mut cols[col_idx], |ui| {
                    ui.label(rich_heading_in(ui.ctx(), title, 12.0, accent));
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .id_salt(if is_main { "fuse_main_20x" } else { "fuse_sub_20x" })
                        .max_height(150.0)
                        .show(ui, |ui| {
                            if cards.is_empty() {
                                ui.colored_label(TEXT_SECONDARY, "暂无可供炼妖的召唤兽");
                            }
                            for c in &cards {
                                let other = if is_main { state.fusion_sub_pet_id } else { state.fusion_main_pet_id };
                                let cur = if is_main { state.fusion_main_pet_id } else { state.fusion_sub_pet_id };
                                let selected = cur == Some(c.pet_id);
                                let disabled = c.burn_active || other == Some(c.pet_id);
                                let resp = egui::Frame::new()
                                    .fill(if selected {
                                        egui::Color32::from_rgba_unmultiplied(54, 42, 22, 232)
                                    } else {
                                        BG_CARD
                                    })
                                    .stroke(egui::Stroke::new(
                                        if selected { 1.35 } else { 0.8 },
                                        if selected { accent } else { BORDER_SUBTLE },
                                    ))
                                    .corner_radius(5.0)
                                    .inner_margin(egui::Margin::symmetric(6, 4))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let aid = state.asset_id_for_archetype(&c.archetype_id).to_string();
                                            let tid = services.pet_portrait(ui.ctx(), &aid, c.grade, 64);
                                            paint_guofeng_portrait_frame(
                                                ui,
                                                tid,
                                                PortraitFrameSpec {
                                                    size: 30.0,
                                                    shape: PortraitFrameShape::CircularMedallion,
                                                    theme: PortraitTheme::SpiritPet(c.grade),
                                                    grade: Some(c.grade),
                                                    badge: None,
                                                    fallback_glyph: "灵",
                                                    burn_active: c.burn_active,
                                                    clickable: false,
                                                },
                                            );
                                            ui.vertical(|ui| {
                                                let lock = if c.burn_active { " [燃魂锁]" } else { "" };
                                                ui.label(
                                                    egui::RichText::new(format!("[{}] {}{lock}", c.grade.zh_title(), c.name))
                                                        .size(11.2)
                                                        .strong()
                                                        .color(if disabled { TEXT_SECONDARY } else { grade_color(c.grade) }),
                                                );
                                                ui.label(
                                                    rich_numeric_in(
                                                        ui.ctx(),
                                                        format!("资 {} · {} 技 · 评 {}", c.aptitude, c.skills.len(), c.rating.breakdown.total_score),
                                                        9.6,
                                                        TEXT_SECONDARY,
                                                    ),
                                                );
                                            });
                                        });
                                    })
                                    .response
                                    .interact(if disabled { egui::Sense::hover() } else { egui::Sense::click() });
                                if resp.clicked() && !disabled {
                                    if is_main {
                                        state.fusion_main_pet_id = Some(c.pet_id);
                                    } else {
                                        state.fusion_sub_pet_id = Some(c.pet_id);
                                    }
                                }
                                ui.add_space(3.0);
                            }
                        });
                });
        }
    });

    ui.add_space(7.0);

    // 2. Lower Visual Fusion Telemetry Altar
    match state.preview_selected_fusion() {
        Ok(pv) => {
            let main_card: Option<&PetWorkbenchCard> = state
                .fusion_main_pet_id
                .and_then(|id| cards.iter().find(|c| c.pet_id == id));
            let sub_card: Option<&PetWorkbenchCard> = state
                .fusion_sub_pet_id
                .and_then(|id| cards.iter().find(|c| c.pet_id == id));

            egui::Frame::new()
                .fill(BG_INSET)
                .stroke(egui::Stroke::new(1.1, BORDER_GOLD))
                .corner_radius(8.0)
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        // Left: 65/35 Lineage & Aptitude Distribution + Skill Pool Matrix
                        ui.vertical(|ui| {
                            ui.set_width(674.0);
                            paint_fusion_odds_chart(
                                ui,
                                668.0,
                                &FusionOddsSpec {
                                    main_name: main_card.map(|c| c.name.as_str()).unwrap_or("主宠"),
                                    sub_name: sub_card.map(|c| c.name.as_str()).unwrap_or("副宠"),
                                    main_apt: main_card.map(|c| c.aptitude).unwrap_or(pv.aptitude_min),
                                    sub_apt: sub_card.map(|c| c.aptitude).unwrap_or(pv.aptitude_max),
                                    main_chance_pct: pv.main_chance_pct,
                                    sub_chance_pct: pv.sub_chance_pct,
                                    aptitude_min: pv.aptitude_min,
                                    aptitude_max: pv.aptitude_max,
                                    min_grade: pv.min_possible_grade,
                                    max_grade: pv.max_possible_grade,
                                },
                            );

                            ui.add_space(7.0);
                            let overlap_set: HashSet<&str> =
                                pv.overlapping_families.iter().map(|s| s.as_str()).collect();
                            let chips: Vec<FusionSkillChip> = pv
                                .merged_skill_pool
                                .iter()
                                .map(|sid| {
                                    let entry = state.data.pet_skills.find_skill(sid);
                                    let (name, tier, fam, desc) = match entry {
                                        Some(e) => (e.name.to_string(), e.tier, e.family_id, e.description.to_string()),
                                        None => (sid.clone(), PetSkillTier::Low, sid.as_str(), String::new()),
                                    };
                                    FusionSkillChip {
                                        skill_id: sid.clone(),
                                        name,
                                        tier,
                                        is_overlapping: overlap_set.contains(fam),
                                        description: desc,
                                    }
                                })
                                .collect();
                            paint_fusion_skill_pool_grid(
                                ui,
                                &chips,
                                pv.overlapping_families.len(),
                                |ctx, sid, px| services.pet_skill_icon(ctx, sid, px),
                            );
                        });

                        ui.add_space(8.0);

                        // Right: Dual-Pet 6-Axis Radar Comparison Overlay
                        if let (Some(mc), Some(sc)) = (main_card, sub_card) {
                            ui.vertical_centered(|ui| {
                                ui.label(rich_caption("主副六维叠加对比").size(10.0).color(GOLD_HI));
                                let m_raw = pet_six_stats_raw(&mc.stats);
                                let s_raw = pet_six_stats_raw(&sc.stats);
                                let m_series = PetRadarSeries {
                                    label: &mc.name,
                                    norm: normalize_pet_six_stats(m_raw),
                                    raw: Some(m_raw),
                                    accent: GOLD_HI,
                                };
                                let s_series = PetRadarSeries {
                                    label: &sc.name,
                                    norm: normalize_pet_six_stats(s_raw),
                                    raw: Some(s_raw),
                                    accent: JADE_HI,
                                };
                                paint_pet_six_axis_radar(
                                    ui,
                                    egui::vec2(186.0, 156.0),
                                    &m_series,
                                    Some(&s_series),
                                    false,
                                    true,
                                );
                            });
                        }
                    });

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let enough = state.silver() >= pv.silver_cost;
                        let btn = egui::Button::new(
                            egui::RichText::new(format!("开启炼妖合宠（消耗 {} 银两）", pv.silver_cost))
                                .size(12.5)
                                .strong()
                                .color(if enough { GOLD_HI } else { TEXT_SECONDARY }),
                        )
                        .fill(egui::Color32::from_rgba_unmultiplied(54, 40, 18, 232))
                        .stroke(egui::Stroke::new(1.2, if enough { BORDER_GOLD } else { BORDER_SUBTLE }))
                        .corner_radius(6.0)
                        .min_size(egui::vec2(246.0, 30.0));
                        if ui.add_enabled(enough, btn).clicked() {
                            push_or_banner(state.request_fusion(), outbound, &mut state.feedback_banner);
                        }
                        ui.add_space(8.0);
                        ui.label(
                            rich_caption(format!(
                                "当前银两：{} · 特殊技保留率 30% · 最低保底 2 技",
                                state.silver()
                            ))
                            .size(10.5)
                            .color(if enough { SAFE_HI } else { EMBER_HI }),
                        );
                    });
                });
        }
        Err(hint) => {
            egui::Frame::new()
                .fill(BG_INSET)
                .stroke(egui::Stroke::new(0.9, BORDER_SUBTLE))
                .corner_radius(7.0)
                .inner_margin(egui::Margin::symmetric(14, 16))
                .show(ui, |ui| {
                    ui.colored_label(TEXT_SECONDARY, hint);
                });
        }
    }
}
