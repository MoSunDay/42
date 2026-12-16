//! Left-column Role-Filtered Summoned Beast Roster Panel (`roster_panel.rs`).
//!
//! Displays compact role filter pills (`全/攻/法/速/耐/盾`), carry slot progress (`N/20`),
//! and sculpted Guofeng pet cards with carved jade medallions, grade seals & deployment ribbons.

use game_data::{Grade, PetRole};

use crate::rendering::portrait_studio::PortraitTheme;
use crate::ui::pet_ui::PetUiServices;
use crate::ui::pet_workbench::PetWorkbenchState;
use crate::ui::typography::{rich_caption, rich_heading_in, rich_numeric_in};
use crate::ui::ui_pet_subtabs::role_cn;
use crate::ui::ui_portrait_frame::{paint_guofeng_portrait_frame, PortraitFrameShape, PortraitFrameSpec};
use crate::ui::ui_theme::{
    grade_color, BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI, GOLD_HI, JADE_HI,
    SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

fn role_short(role: PetRole) -> &'static str {
    match role {
        PetRole::PhysicalBurst => "攻",
        PetRole::MagicFinisher => "法",
        PetRole::SpeedSupport => "速",
        PetRole::TurtleTank => "耐",
        PetRole::ShieldGuard => "盾",
    }
}

fn role_accent(role: PetRole) -> egui::Color32 {
    match role {
        PetRole::PhysicalBurst => egui::Color32::from_rgb(240, 122, 92),
        PetRole::MagicFinisher => egui::Color32::from_rgb(186, 138, 252),
        PetRole::SpeedSupport => egui::Color32::from_rgb(98, 212, 246),
        PetRole::TurtleTank => egui::Color32::from_rgb(86, 216, 168),
        PetRole::ShieldGuard => egui::Color32::from_rgb(236, 194, 102),
    }
}

/// Render the left 238px role-filtered Summoned Beast carried roster.
pub fn render_pet_roster_column<F>(
    ui: &mut egui::Ui,
    state: &mut PetWorkbenchState,
    services: &mut PetUiServices<'_, F>,
) where
    F: FnMut(&str, Grade, u32) -> Option<egui::TextureId>,
{
    let mut cards = state.pet_cards();
    cards.sort_by_key(|c| {
        (
            c.loadout_slot.unwrap_or(250),
            std::cmp::Reverse(c.rating.breakdown.total_score),
            c.pet_id,
        )
    });

    let max_carry = state.data.pets.max_loadout_slots;
    let max_summons = state.data.pets.max_battle_summons;
    let carried = state.carried_count();

    egui::Frame::new()
        .fill(BG_INSET)
        .stroke(egui::Stroke::new(1.0, BORDER_GOLD.linear_multiply(0.45)))
        .corner_radius(7.0)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(222.0);
            ui.set_min_height(492.0);

            ui.horizontal(|ui| {
                ui.label(rich_heading_in(ui.ctx(), "灵兽名册", 13.0, GOLD_HI));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(rich_numeric_in(ui.ctx(), format!("{carried}/{max_carry}"), 11.5, SAFE_HI));
                });
            });
            ui.label(rich_caption(format!("单场限召 {max_summons} 只 · 参战首发优先")).size(9.8));
            ui.add_space(4.0);

            // Compact 6-pill role filter strip (`全 / 攻 / 法 / 速 / 耐 / 盾`)
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                let filters: [(Option<PetRole>, &str, egui::Color32); 6] = [
                    (None, "全", GOLD_HI),
                    (Some(PetRole::PhysicalBurst), "攻", role_accent(PetRole::PhysicalBurst)),
                    (Some(PetRole::MagicFinisher), "法", role_accent(PetRole::MagicFinisher)),
                    (Some(PetRole::SpeedSupport), "速", role_accent(PetRole::SpeedSupport)),
                    (Some(PetRole::TurtleTank), "耐", role_accent(PetRole::TurtleTank)),
                    (Some(PetRole::ShieldGuard), "盾", role_accent(PetRole::ShieldGuard)),
                ];
                for (rf, lbl, col) in filters {
                    let on = state.roster_role_filter == rf;
                    let b = egui::Button::new(
                        egui::RichText::new(lbl).size(10.0).color(if on { col } else { TEXT_SECONDARY }),
                    )
                    .fill(if on {
                        egui::Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 36)
                    } else {
                        BG_CARD
                    })
                    .stroke(egui::Stroke::new(
                        if on { 1.1 } else { 0.7 },
                        if on { col } else { BORDER_SUBTLE },
                    ))
                    .corner_radius(4.0)
                    .min_size(egui::vec2(32.0, 20.0));
                    if ui.add(b).clicked() {
                        state.roster_role_filter = rf;
                    }
                }
            });
            ui.add_space(5.0);

            let filtered: Vec<_> = cards
                .into_iter()
                .filter(|c| state.roster_role_filter.is_none_or(|f| f == c.role))
                .collect();

            egui::ScrollArea::vertical()
                .id_salt("mh_pet_roster_scroll_20x")
                .max_height(412.0)
                .show(ui, |ui| {
                    if filtered.is_empty() {
                        ui.add_space(18.0);
                        ui.vertical_centered(|ui| {
                            ui.colored_label(TEXT_SECONDARY, "该定位暂无契约灵兽");
                        });
                    }
                    for c in &filtered {
                        let is_sel = state.selected_pet_id == Some(c.pet_id);
                        let is_starter = c.loadout_slot == Some(0);
                        let is_carried = c.loadout_slot.is_some();
                        let border = if is_sel {
                            BORDER_GOLD
                        } else if c.burn_active {
                            EMBER_HI
                        } else {
                            BORDER_SUBTLE
                        };
                        let fill = if is_sel {
                            egui::Color32::from_rgba_unmultiplied(54, 42, 22, 232)
                        } else {
                            BG_CARD
                        };
                        let resp = egui::Frame::new()
                            .fill(fill)
                            .stroke(egui::Stroke::new(if is_sel { 1.45 } else { 0.9 }, border))
                            .corner_radius(6.0)
                            .inner_margin(egui::Margin::symmetric(6, 5))
                            .show(ui, |ui| {
                                ui.set_width(200.0);
                                ui.horizontal(|ui| {
                                    let aid = state.asset_id_for_archetype(&c.archetype_id).to_string();
                                    let tid = services.pet_portrait(ui.ctx(), &aid, c.grade, 72);
                                    paint_guofeng_portrait_frame(
                                        ui,
                                        tid,
                                        PortraitFrameSpec {
                                            size: 38.0,
                                            shape: PortraitFrameShape::CircularMedallion,
                                            theme: PortraitTheme::SpiritPet(c.grade),
                                            grade: Some(c.grade),
                                            badge: Some(c.grade.zh_name()),
                                            fallback_glyph: "灵",
                                            burn_active: c.burn_active,
                                            clickable: false,
                                        },
                                    );
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 1.5;
                                        ui.horizontal(|ui| {
                                            let fire = if c.burn_active { " [燃]" } else { "" };
                                            ui.label(
                                                egui::RichText::new(format!("{}{fire}", c.name))
                                                    .size(11.8)
                                                    .strong()
                                                    .color(if is_sel { GOLD_HI } else { grade_color(c.grade) }),
                                            );
                                        });
                                        ui.horizontal(|ui| {
                                            let rcol = role_accent(c.role);
                                            ui.label(
                                                egui::RichText::new(role_short(c.role))
                                                    .size(9.5)
                                                    .strong()
                                                    .color(rcol),
                                            );
                                            ui.label(
                                                rich_numeric_in(
                                                    ui.ctx(),
                                                    format!("评{} · 资{} · {}技", c.rating.breakdown.total_score, c.aptitude, c.skills.len()),
                                                    9.8,
                                                    TEXT_SECONDARY,
                                                ),
                                            );
                                        });
                                    });
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        let (tag, col) = if is_starter {
                                            ("参战", GOLD_HI)
                                        } else if is_carried {
                                            ("携带", SAFE_HI)
                                        } else {
                                            ("休", TEXT_SECONDARY)
                                        };
                                        ui.label(egui::RichText::new(tag).size(10.0).strong().color(col));
                                    });
                                });
                            })
                            .response
                            .interact(egui::Sense::click());
                        let hover_txt = format!(
                            "{} [{} · {}]\n评分 {} · 天资 {} · 技能 {}/9",
                            c.name,
                            c.grade.zh_title(),
                            role_cn(c.role),
                            c.rating.breakdown.total_score,
                            c.aptitude,
                            c.skills.len()
                        );
                        if resp.on_hover_text(hover_txt).clicked() {
                            state.selected_pet_id = Some(c.pet_id);
                        }
                        ui.add_space(3.5);
                    }
                    let _ = (JADE_HI, TEXT_PRIMARY);
                });
        });
}
