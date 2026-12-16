//! Right-Upper-Right Summoned Beast Telemetry & Data Visualization Suite (`detail_panel.rs`).
//!
//! Combines:
//! - 3-Factor Tiangan Rating Breakdown Gauge (`天资 + 技数 + 技阶` + `丁/丙/乙/甲` milestones)
//! - 6-Axis Guofeng Bagua Jade Combat Radar with role benchmark overlay
//! - 6 gilded compact stat value chips (`气血/法力/物攻/物防/法攻/法防`)
//! - Continuous Aptitude Range Meter + Hero-Pet Speed Tuning Safety Gauge

use crate::ui::pet_charts::{
    normalize_pet_six_stats, paint_aptitude_range_meter, paint_pet_six_axis_radar,
    paint_rating_breakdown_gauge, paint_speed_tuning_gauge, pet_six_stats_raw,
    role_benchmark_normalized, PetRadarSeries, RatingGaugeSpec,
};
use crate::ui::pet_workbench::{PetWorkbenchCard, PetWorkbenchState};
use crate::ui::typography::rich_numeric_in;
use crate::ui::ui_pet_subtabs::role_cn;
use crate::ui::ui_theme::{
    grade_color, BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, JADE_HI, TEXT_SECONDARY,
};

/// Render the 458px Summoned Beast telemetry & interactive charts panel.
pub fn render_pet_telemetry_panel(
    ui: &mut egui::Ui,
    state: &PetWorkbenchState,
    card: &PetWorkbenchCard,
) {
    egui::Frame::new()
        .fill(BG_INSET)
        .stroke(egui::Stroke::new(0.95, BORDER_GOLD.linear_multiply(0.45)))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(440.0);
            ui.set_min_height(266.0);

            // 1. 3-Factor Tiangan Rating Stacked Jade Bar (`丁75 / 丙120 / 乙165 / 甲235`)
            paint_rating_breakdown_gauge(
                ui,
                436.0,
                RatingGaugeSpec {
                    breakdown: &card.rating.breakdown,
                    grade: card.grade,
                    next_grade: card.rating.next_grade,
                    points_to_next: card.rating.points_to_next,
                    formula: &state.data.pets.rating_formula,
                },
            );

            ui.add_space(5.0);

            // 2. Middle Split: Left 178×142 6-Axis Bagua Radar + Right Compact 2×3 Stat Chips
            ui.horizontal_top(|ui| {
                let raw = pet_six_stats_raw(&card.stats);
                let primary = PetRadarSeries {
                    label: &card.name,
                    norm: normalize_pet_six_stats(raw),
                    raw: Some(raw),
                    accent: grade_color(card.grade),
                };
                let bench_label = format!("{}均值基准", role_cn(card.role));
                let bench = PetRadarSeries {
                    label: &bench_label,
                    norm: role_benchmark_normalized(card.role),
                    raw: None,
                    accent: JADE_HI.linear_multiply(0.70),
                };
                paint_pet_six_axis_radar(
                    ui,
                    egui::vec2(176.0, 140.0),
                    &primary,
                    Some(&bench),
                    card.burn_active,
                    false,
                );

                ui.add_space(6.0);

                ui.vertical(|ui| {
                    ui.set_width(250.0);
                    let stat_pairs = [
                        ("气血", card.stats.hp, egui::Color32::from_rgb(104, 224, 168), "法力", card.stats.mp, egui::Color32::from_rgb(112, 198, 248)),
                        ("物攻", card.stats.patk, egui::Color32::from_rgb(246, 152, 108), "物防", card.stats.pdef, egui::Color32::from_rgb(232, 196, 122)),
                        ("法攻", card.stats.matk, egui::Color32::from_rgb(202, 148, 252), "法防", card.stats.mdef, egui::Color32::from_rgb(138, 214, 212)),
                    ];
                    egui::Grid::new("mh_pet_stat_chips_20x")
                        .num_columns(2)
                        .spacing([5.0, 4.0])
                        .show(ui, |ui| {
                            for (l1, v1, c1, l2, v2, c2) in stat_pairs {
                                for (lbl, val, col) in [(l1, v1, c1), (l2, v2, c2)] {
                                    egui::Frame::new()
                                        .fill(BG_CARD)
                                        .stroke(egui::Stroke::new(0.85, BORDER_SUBTLE))
                                        .corner_radius(5.0)
                                        .inner_margin(egui::Margin::symmetric(7, 4))
                                        .show(ui, |ui| {
                                            ui.set_width(106.0);
                                            ui.horizontal(|ui| {
                                                ui.label(egui::RichText::new(lbl).size(10.5).color(TEXT_SECONDARY));
                                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                    ui.label(rich_numeric_in(ui.ctx(), format!("{val}"), 11.2, col));
                                                });
                                            });
                                        });
                                }
                                ui.end_row();
                            }
                        });

                    ui.add_space(5.0);
                    paint_aptitude_range_meter(ui, 246.0, card.aptitude, card.aptitude_range, card.grade);
                });
            });

            ui.add_space(4.0);

            // 3. Bottom Full-Width Hero-Pet Speed Tuning Safety Bar
            paint_speed_tuning_gauge(ui, 436.0, card.stats.spd, state.hero_spd());
        });
}
