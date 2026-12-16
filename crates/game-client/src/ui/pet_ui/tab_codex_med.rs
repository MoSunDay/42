//! 32-Species Illustrated Museum Pet Codex & 4-Category Battle Medicine Library (`tab_codex_med.rs`).
//!
//! - Codex: Filterable 32-species portrait grid + right Museum Detail Showcase (large portrait,
//!   6-axis archetype reference radar, innate special skill SDF badge & habitat maps)
//! - Medicines: Top step-decay resistance bar chart (`100 -> 100 -> 75 -> 50 -> 25 -> 0%`) + icon cards

use game_data::{Grade, MedicineCategory, PetRole, PetSkillTier};

use crate::rendering::portrait_studio::PortraitTheme;
use crate::ui::pet_charts::{
    archetype_reference_stats, normalize_pet_six_stats, paint_medicine_resistance_chart,
    paint_pet_six_axis_radar, PetRadarSeries,
};
use crate::ui::pet_ui::skill_matrix::paint_pet_skill_badge_tile;
use crate::ui::pet_ui::PetUiServices;
use crate::ui::pet_workbench::PetWorkbenchState;
use crate::ui::typography::{rich_caption, rich_heading_in, rich_numeric_in};
use crate::ui::ui_pet_subtabs::role_cn;
use crate::ui::ui_portrait_frame::{paint_guofeng_portrait_frame, PortraitFrameShape, PortraitFrameSpec};
use crate::ui::ui_theme::{
    grade_color, BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, GOLD_HI, JADE_HI, SAFE_HI,
    TEXT_PRIMARY, TEXT_SECONDARY,
};

fn med_cat_cn(cat: MedicineCategory) -> &'static str {
    match cat {
        MedicineCategory::HealHp => "回血/复活",
        MedicineCategory::RestoreMp => "回蓝",
        MedicineCategory::CleanseSeal => "解封",
        MedicineCategory::CleanseDebuff => "去异常",
    }
}

fn med_cat_asset(cat: MedicineCategory) -> &'static str {
    match cat {
        MedicineCategory::HealHp => "item_hp_pill",
        MedicineCategory::RestoreMp => "item_mp_pill",
        MedicineCategory::CleanseSeal => "item_cleanse_pill",
        MedicineCategory::CleanseDebuff => "item_antidote_pill",
    }
}

/// Render the upgraded 32-Species Illustrated Museum Codex (`灵兽图鉴`).
pub fn render_codex_tab_20x<F>(
    ui: &mut egui::Ui,
    state: &mut PetWorkbenchState,
    services: &mut PetUiServices<'_, F>,
) where
    F: FnMut(&str, Grade, u32) -> Option<egui::TextureId>,
{
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut state.codex_role_filter, None, "全部 32 种");
        for role in [
            PetRole::PhysicalBurst,
            PetRole::MagicFinisher,
            PetRole::SpeedSupport,
            PetRole::TurtleTank,
            PetRole::ShieldGuard,
        ] {
            ui.selectable_value(&mut state.codex_role_filter, Some(role), role_cn(role));
        }
        ui.checkbox(&mut state.codex_only_special, "仅看携天生特技");
    });
    ui.add_space(5.0);

    let matching: Vec<_> = state
        .data
        .pets
        .archetypes
        .iter()
        .filter(|a| state.codex_role_filter.is_none_or(|f| f == a.role))
        .filter(|a| !state.codex_only_special || a.innate_special_skill.is_some())
        .cloned()
        .collect();

    if state
        .codex_selected_archetype
        .as_deref()
        .is_none_or(|id| !matching.iter().any(|a| a.id == id))
    {
        state.codex_selected_archetype = matching.first().map(|a| a.id.clone());
    }

    ui.horizontal_top(|ui| {
        // Left Illustrated Species Grid (566px)
        egui::Frame::new()
            .fill(BG_INSET)
            .stroke(egui::Stroke::new(0.95, BORDER_GOLD.linear_multiply(0.40)))
            .corner_radius(7.0)
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.set_width(552.0);
                ui.set_min_height(446.0);
                egui::ScrollArea::vertical()
                    .id_salt("pet_codex_grid_20x")
                    .max_height(438.0)
                    .show(ui, |ui| {
                        egui::Grid::new("pet_codex_cards_grid")
                            .num_columns(2)
                            .spacing([6.0, 5.0])
                            .show(ui, |ui| {
                                for (i, arch) in matching.iter().enumerate() {
                                    let is_sel = state.codex_selected_archetype.as_deref() == Some(arch.id.as_str());
                                    let preview_grade = if arch.innate_special_skill.is_some() { Grade::Yi } else { Grade::Bing };
                                    let resp = egui::Frame::new()
                                        .fill(if is_sel {
                                            egui::Color32::from_rgba_unmultiplied(54, 42, 22, 232)
                                        } else {
                                            BG_CARD
                                        })
                                        .stroke(egui::Stroke::new(
                                            if is_sel { 1.35 } else { 0.8 },
                                            if is_sel { BORDER_GOLD } else { BORDER_SUBTLE },
                                        ))
                                        .corner_radius(6.0)
                                        .inner_margin(egui::Margin::symmetric(6, 5))
                                        .show(ui, |ui| {
                                            ui.set_width(256.0);
                                            ui.horizontal(|ui| {
                                                let tid = services.pet_portrait(ui.ctx(), &arch.asset_id, preview_grade, 72);
                                                paint_guofeng_portrait_frame(
                                                    ui,
                                                    tid,
                                                    PortraitFrameSpec {
                                                        size: 42.0,
                                                        shape: PortraitFrameShape::CircularMedallion,
                                                        theme: PortraitTheme::SpiritPet(preview_grade),
                                                        grade: Some(preview_grade),
                                                        badge: None,
                                                        fallback_glyph: "兽",
                                                        burn_active: false,
                                                        clickable: false,
                                                    },
                                                );
                                                ui.vertical(|ui| {
                                                    ui.spacing_mut().item_spacing.y = 1.5;
                                                    ui.horizontal(|ui| {
                                                        ui.label(egui::RichText::new(&arch.name).size(12.0).strong().color(GOLD_HI));
                                                        ui.label(egui::RichText::new(role_cn(arch.role)).size(9.8).color(JADE_HI));
                                                    });
                                                    if let Some(sp_id) = arch.innate_special_skill.as_deref() {
                                                        ui.horizontal(|ui| {
                                                            let stid = services.pet_skill_icon(ui.ctx(), sp_id, 40);
                                                            let (ir, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                                                            paint_pet_skill_badge_tile(ui.painter(), ir, stid, PetSkillTier::Special, "特");
                                                            ui.label(
                                                                egui::RichText::new(state.skill_name(sp_id))
                                                                    .size(10.0)
                                                                    .color(GOLD_HI),
                                                            );
                                                        });
                                                    } else {
                                                        ui.label(rich_caption("多技合宠坯 · 自由打书").size(9.8));
                                                    }
                                                    ui.label(rich_caption(format!("产地 {}", arch.source_maps.join("/"))).size(9.2));
                                                });
                                            });
                                        })
                                        .response
                                        .interact(egui::Sense::click());
                                    if resp.clicked() {
                                        state.codex_selected_archetype = Some(arch.id.clone());
                                    }
                                    if i % 2 == 1 {
                                        ui.end_row();
                                    }
                                }
                            });
                    });
            });

        ui.add_space(8.0);

        // Right Museum Detail Showcase (336px)
        egui::Frame::new()
            .fill(BG_INSET)
            .stroke(egui::Stroke::new(1.0, BORDER_GOLD.linear_multiply(0.65)))
            .corner_radius(7.0)
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(316.0);
                ui.set_min_height(446.0);
                if let Some(arch) = state
                    .codex_selected_archetype
                    .as_deref()
                    .and_then(|id| matching.iter().find(|a| a.id == id))
                {
                    let show_grade = if arch.innate_special_skill.is_some() { Grade::Jia } else { Grade::Yi };
                    ui.vertical_centered(|ui| {
                        ui.label(rich_heading_in(ui.ctx(), &arch.name, 15.0, GOLD_HI));
                        ui.label(rich_caption(format!("{} · 栖息 {}", role_cn(arch.role), arch.source_maps.join(" / "))).size(10.2));
                        ui.add_space(5.0);
                        let tid = services.pet_portrait(ui.ctx(), &arch.asset_id, show_grade, 144);
                        paint_guofeng_portrait_frame(
                            ui,
                            tid,
                            PortraitFrameSpec {
                                size: 96.0,
                                shape: PortraitFrameShape::OctagonJade,
                                theme: PortraitTheme::SpiritPet(show_grade),
                                grade: Some(show_grade),
                                badge: Some(show_grade.zh_name()),
                                fallback_glyph: "灵",
                                burn_active: false,
                                clickable: false,
                            },
                        );
                        ui.add_space(5.0);
                        let ref_raw = archetype_reference_stats(arch, &state.data.pets.stat_constants);
                        let series = PetRadarSeries {
                            label: &arch.name,
                            norm: normalize_pet_six_stats(ref_raw),
                            raw: Some(ref_raw),
                            accent: JADE_HI,
                        };
                        paint_pet_six_axis_radar(ui, egui::vec2(174.0, 140.0), &series, None, false, false);
                    });

                    ui.add_space(4.0);
                    ui.label(rich_caption(&arch.lore).size(10.2).color(TEXT_PRIMARY));
                    ui.add_space(5.0);

                    if let Some(sp_id) = arch.innate_special_skill.as_deref() {
                        if let Some(entry) = state.data.pet_skills.find_skill(sp_id) {
                            egui::Frame::new()
                                .fill(egui::Color32::from_rgba_unmultiplied(46, 34, 16, 210))
                                .stroke(egui::Stroke::new(1.0, BORDER_GOLD))
                                .corner_radius(6.0)
                                .inner_margin(egui::Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.horizontal_top(|ui| {
                                        let stid = services.pet_skill_icon(ui.ctx(), sp_id, 64);
                                        let (ir, _) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::hover());
                                        paint_pet_skill_badge_tile(ui.painter(), ir, stid, PetSkillTier::Special, "特");
                                        ui.vertical(|ui| {
                                            ui.label(egui::RichText::new(format!("天生特技 · {}", entry.name)).size(11.5).strong().color(GOLD_HI));
                                            ui.label(rich_caption(entry.description).size(9.8).color(TEXT_PRIMARY));
                                        });
                                    });
                                });
                        }
                    } else {
                        ui.label(rich_caption("天生通用池：适合作为多技能合宠坯子自由定制。").size(10.0));
                    }
                } else {
                    ui.colored_label(TEXT_SECONDARY, "暂无符合筛选条件的灵兽。");
                }
            });
    });
}

/// Render the upgraded Battle Medicines Tab (`战备药囊`) with step-decay resistance bar chart.
pub fn render_medicines_tab_20x<F>(
    ui: &mut egui::Ui,
    state: &PetWorkbenchState,
    services: &mut PetUiServices<'_, F>,
) where
    F: FnMut(&str, Grade, u32) -> Option<egui::TextureId>,
{
    paint_medicine_resistance_chart(ui, 900.0, None);
    ui.add_space(8.0);

    let meds = state.medicines();
    if meds.is_empty() {
        egui::Frame::new()
            .fill(BG_INSET)
            .stroke(egui::Stroke::new(0.85, BORDER_SUBTLE))
            .corner_radius(7.0)
            .inner_margin(egui::Margin::symmetric(16, 24))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.colored_label(TEXT_SECONDARY, "背包暂无战备丹药（可通过生活炼丹、日常玩法与交易行获取）。");
                });
            });
        return;
    }

    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    egui::ScrollArea::vertical().id_salt("pet_meds_20x").max_height(352.0).show(ui, |ui| {
        egui::Grid::new("pet_meds_grid_20x")
            .num_columns(3)
            .spacing([8.0, 6.0])
            .show(ui, |ui| {
                for (i, m) in meds.iter().enumerate() {
                    let name = state
                        .data
                        .medicines
                        .medicines
                        .iter()
                        .find(|s| s.id == m.medicine_id)
                        .map(|s| s.name.as_str())
                        .unwrap_or(&m.medicine_id);
                    egui::Frame::new()
                        .fill(BG_CARD)
                        .stroke(egui::Stroke::new(0.95, grade_color(m.grade).linear_multiply(0.75)))
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.set_width(276.0);
                            ui.horizontal(|ui| {
                                let (ir, _) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::hover());
                                if let Some(tid) = services.asset_icon(ui.ctx(), med_cat_asset(m.category), m.grade, 64) {
                                    ui.painter().image(tid, ir, uv, egui::Color32::WHITE);
                                } else {
                                    ui.painter().rect_filled(ir, 4.0, BG_INSET);
                                    ui.painter().rect_stroke(ir, 4.0, egui::Stroke::new(1.0, grade_color(m.grade)), egui::StrokeKind::Inside);
                                    ui.painter().text(ir.center(), egui::Align2::CENTER_CENTER, "丹", egui::FontId::proportional(13.0), grade_color(m.grade));
                                }
                                ui.vertical(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!("[{}] {name}", m.grade.zh_title()))
                                            .size(11.5)
                                            .strong()
                                            .color(grade_color(m.grade)),
                                    );
                                    ui.label(rich_caption(med_cat_cn(m.category)).size(9.8).color(SAFE_HI));
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(rich_numeric_in(ui.ctx(), format!("×{}", m.count), 13.0, GOLD_HI));
                                });
                            });
                        });
                    if i % 3 == 2 {
                        ui.end_row();
                    }
                }
            });
    });
}
