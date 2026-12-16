//! 9-Slot Carved Jade Skill Matrix (`九格玉简技能阵`), Museum-Grade Skill Rich Tooltip,
//! Growth Action Bar & Icon-Backed Skill Book Shelf (`skill_matrix.rs`).

use game_core::MAX_PET_SKILLS;
use game_data::{GameData, Grade, PetSkillCategory, PetSkillTier, PetSkillTrigger};
use shared_proto::ClientMsg;

use crate::ui::pet_ui::PetUiServices;
use crate::ui::pet_workbench::{PetSkillBadgeView, PetWorkbenchCard, PetWorkbenchState};
use crate::ui::typography::{rich_caption, rich_heading_in, rich_numeric_in};
use crate::ui::ui_pet_subtabs::{push_or_banner, skill_tier_color};
use crate::ui::ui_theme::{
    BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI,
    TEXT_PRIMARY, TEXT_SECONDARY,
};

fn category_zh(cat: PetSkillCategory) -> &'static str {
    match cat {
        PetSkillCategory::PhysOffense => "物理输出",
        PetSkillCategory::MagicOffense => "法术输出",
        PetSkillCategory::Survival => "生存续命",
        PetSkillCategory::DefenseCounter => "防御反击",
        PetSkillCategory::SpeedSupport => "配速辅助",
        PetSkillCategory::TacticalControl => "控场克制",
        PetSkillCategory::SpecialInnate => "天生特技",
        PetSkillCategory::SpecialRare => "稀世特技",
    }
}

fn trigger_zh(trig: PetSkillTrigger) -> &'static str {
    match trig {
        PetSkillTrigger::Passive => "被动常驻",
        PetSkillTrigger::Active => "主动施放",
        PetSkillTrigger::OnMedicine => "服药触发",
        PetSkillTrigger::OnDeath => "亡语触发",
    }
}

fn tier_zh(tier: PetSkillTier) -> &'static str {
    match tier {
        PetSkillTier::Low => "低阶灵诀",
        PetSkillTier::High => "高阶灵诀",
        PetSkillTier::Special => "稀世特技",
    }
}

/// Paint a crisp procedural SDF pet skill badge tile inside `rect`, falling back cleanly in headless tests.
pub fn paint_pet_skill_badge_tile(
    painter: &egui::Painter,
    rect: egui::Rect,
    tid: Option<egui::TextureId>,
    tier: PetSkillTier,
    fallback_glyph: &str,
) {
    let col = skill_tier_color(tier);
    if let Some(tex) = tid {
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        painter.image(tex, rect, uv, egui::Color32::WHITE);
    } else {
        painter.rect_filled(rect, 5.0, egui::Color32::from_rgba_unmultiplied(18, 28, 44, 225));
        painter.rect_stroke(rect, 5.0, egui::Stroke::new(1.1, col), egui::StrokeKind::Inside);
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            fallback_glyph,
            egui::FontId::proportional((rect.width() * 0.42).max(11.0)),
            col,
        );
    }
}

/// Render a Museum-Grade Guofeng Rich Skill Tooltip (large 56×56 SDF badge + tags + upgrade preview).
pub fn render_pet_skill_rich_tooltip(
    ui: &mut egui::Ui,
    data: &GameData,
    sk: &PetSkillBadgeView,
    large_tid: Option<egui::TextureId>,
) {
    let col = skill_tier_color(sk.tier);
    ui.set_max_width(304.0);
    ui.horizontal_top(|ui| {
        let (ir, _) = ui.allocate_exact_size(egui::vec2(54.0, 54.0), egui::Sense::hover());
        paint_pet_skill_badge_tile(ui.painter(), ir, large_tid, sk.tier, &sk.name.chars().next().unwrap_or('技').to_string());
        ui.add_space(6.0);
        ui.vertical(|ui| {
            ui.label(rich_heading_in(ui.ctx(), &sk.name, 14.0, col));
            if let Some(entry) = data.pet_skills.find_skill(&sk.skill_id) {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(tier_zh(entry.tier)).size(10.0).color(col));
                    ui.colored_label(TEXT_SECONDARY, "·");
                    ui.label(egui::RichText::new(category_zh(entry.category)).size(10.0).color(JADE_HI));
                    ui.colored_label(TEXT_SECONDARY, "·");
                    ui.label(egui::RichText::new(trigger_zh(entry.trigger)).size(10.0).color(GOLD_HI));
                });
                if let Some(act) = entry.active {
                    ui.label(
                        rich_caption(format!(
                            "耗蓝 {} MP · 至多 {} 目标 · 冷却 {} 回合",
                            act.mp_cost, act.max_targets, act.cooldown_turns
                        ))
                        .size(9.8)
                        .color(SAFE_HI),
                    );
                }
            }
        });
    });
    ui.add_space(4.0);
    ui.separator();
    ui.label(egui::RichText::new(&sk.description).size(11.5).color(TEXT_PRIMARY));

    // Automatic Upgrade Preview for Low-tier skills
    if sk.tier == PetSkillTier::Low {
        if let Some(fam) = data.pet_skills.general_families.iter().find(|f| f.family_id == sk.family_id) {
            ui.add_space(5.0);
            egui::Frame::new()
                .fill(egui::Color32::from_rgba_unmultiplied(36, 26, 54, 180))
                .stroke(egui::Stroke::new(0.85, egui::Color32::from_rgb(192, 132, 252).linear_multiply(0.75)))
                .corner_radius(5.0)
                .inner_margin(egui::Margin::symmetric(7, 5))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(format!("可服化灵丹升阶 -> {}", fam.high.name))
                            .size(10.5)
                            .strong()
                            .color(egui::Color32::from_rgb(208, 158, 255)),
                    );
                    ui.label(rich_caption(&fam.high.description).size(10.0).color(TEXT_PRIMARY));
                });
        }
    }
}

/// Render the 9-Slot Carved Jade Skill Matrix + Growth Toolbar + Collapsible Icon Skill Book Shelf.
pub fn render_pet_skill_matrix_and_actions<F>(
    ui: &mut egui::Ui,
    state: &mut PetWorkbenchState,
    card: &PetWorkbenchCard,
    services: &mut PetUiServices<'_, F>,
    outbound: &mut Vec<ClientMsg>,
) where
    F: FnMut(&str, Grade, u32) -> Option<egui::TextureId>,
{
    // 1. 9-Slot Carved Jade Skill Matrix (`九格玉简技能阵`)
    egui::Frame::new()
        .fill(BG_INSET)
        .stroke(egui::Stroke::new(0.95, BORDER_GOLD.linear_multiply(0.45)))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(644.0);
            ui.horizontal(|ui| {
                ui.label(rich_heading_in(ui.ctx(), "九格玉简技能阵", 12.5, GOLD_HI));
                ui.label(rich_numeric_in(
                    ui.ctx(),
                    format!("{}/{MAX_PET_SKILLS}", card.skills.len()),
                    11.5,
                    JADE_HI,
                ));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        rich_caption(format!(
                            "可化灵升阶 {} 项 · 悬停技能徽章阅览详述与升阶预览",
                            card.low_skill_count
                        ))
                        .size(10.0),
                    );
                });
            });
            ui.add_space(5.0);

            egui::Grid::new("mh_pet_skill_3x3_20x")
                .num_columns(3)
                .spacing([6.0, 5.0])
                .show(ui, |ui| {
                    for idx in 0..MAX_PET_SKILLS {
                        if let Some(sk) = card.skills.get(idx) {
                            let col = skill_tier_color(sk.tier);
                            let small_tid = services.pet_skill_icon(ui.ctx(), &sk.skill_id, 72);
                            let large_tid = services.pet_skill_icon(ui.ctx(), &sk.skill_id, 112);
                            let pfx = match sk.tier {
                                PetSkillTier::Special => "特技",
                                PetSkillTier::High => "高阶",
                                PetSkillTier::Low => "低阶",
                            };
                            let kind_tag = if sk.is_active { "主动" } else { "被动" };
                            let frame_bg = match sk.tier {
                                PetSkillTier::Special => egui::Color32::from_rgba_unmultiplied(48, 34, 16, 224),
                                PetSkillTier::High => egui::Color32::from_rgba_unmultiplied(32, 22, 48, 220),
                                PetSkillTier::Low => BG_CARD,
                            };
                            let resp = egui::Frame::new()
                                .fill(frame_bg)
                                .stroke(egui::Stroke::new(
                                    if sk.just_upgraded || sk.tier == PetSkillTier::Special { 1.45 } else { 0.95 },
                                    if sk.just_upgraded { GOLD_HI } else { col.linear_multiply(0.82) },
                                ))
                                .corner_radius(6.0)
                                .inner_margin(egui::Margin::symmetric(6, 4))
                                .show(ui, |ui| {
                                    ui.set_width(196.0);
                                    ui.horizontal(|ui| {
                                        let (ir, _) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::hover());
                                        paint_pet_skill_badge_tile(
                                            ui.painter(),
                                            ir,
                                            small_tid,
                                            sk.tier,
                                            &sk.name.chars().next().unwrap_or('技').to_string(),
                                        );
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 1.0;
                                            ui.label(egui::RichText::new(&sk.name).size(11.5).strong().color(col));
                                            ui.horizontal(|ui| {
                                                ui.label(rich_caption(pfx).size(9.5).color(col.linear_multiply(0.85)));
                                                ui.colored_label(BORDER_SUBTLE, "·");
                                                ui.label(
                                                    rich_caption(kind_tag)
                                                        .size(9.5)
                                                        .color(if sk.is_active { GOLD_HI } else { TEXT_SECONDARY }),
                                                );
                                                if sk.just_upgraded {
                                                    ui.label(egui::RichText::new("新升").size(9.2).strong().color(GOLD_HI));
                                                }
                                            });
                                        });
                                    });
                                })
                                .response;
                            resp.on_hover_ui(|ui| {
                                render_pet_skill_rich_tooltip(ui, &state.data, sk, large_tid);
                            });
                        } else {
                            egui::Frame::new()
                                .fill(egui::Color32::from_rgba_unmultiplied(15, 24, 38, 152))
                                .stroke(egui::Stroke::new(0.8, BORDER_GOLD.linear_multiply(0.28)))
                                .corner_radius(6.0)
                                .inner_margin(egui::Margin::symmetric(6, 4))
                                .show(ui, |ui| {
                                    ui.set_width(196.0);
                                    ui.horizontal(|ui| {
                                        let (er, _) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::hover());
                                        let p = ui.painter();
                                        p.rect_filled(er, 5.0, egui::Color32::from_rgba_unmultiplied(12, 20, 32, 180));
                                        p.rect_stroke(er, 5.0, egui::Stroke::new(0.8, JADE_HI.linear_multiply(0.28)), egui::StrokeKind::Inside);
                                        p.text(er.center(), egui::Align2::CENTER_CENTER, "简", egui::FontId::proportional(13.0), JADE_HI.linear_multiply(0.45));
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 1.0;
                                            ui.colored_label(JADE_HI.linear_multiply(0.60), "玉简虚位");
                                            ui.label(rich_caption("打书或炼妖可拓格").size(9.5));
                                        });
                                    });
                                });
                        }
                        if idx % 3 == 2 {
                            ui.end_row();
                        }
                    }
                });
        });

    ui.add_space(6.0);

    // 2. Growth Action Toolbar
    let books = state.skill_books();
    let total_books: u32 = books.iter().map(|b| b.count).sum();
    ui.horizontal(|ui| {
        let can_pill = state.upgrade_pill_count() > 0 && card.low_skill_count > 0;
        if ui
            .add_enabled(
                can_pill,
                egui::Button::new(format!("化灵升阶 ({})", state.upgrade_pill_count()))
                    .min_size(egui::vec2(106.0, 26.0)),
            )
            .on_hover_text("消耗 1 枚化灵丹，随机将 1 项低阶通用技直升为对应高阶技")
            .clicked()
        {
            push_or_banner(state.request_upgrade_pill(card.pet_id), outbound, &mut state.feedback_banner);
        }
        if ui
            .add_enabled(!card.burn_active, egui::Button::new("洗炼资质").min_size(egui::vec2(84.0, 26.0)))
            .on_hover_text("消耗洗髓丹重铸连续天资与低阶初始技能")
            .clicked()
        {
            push_or_banner(state.request_wash_aptitude(card.pet_id), outbound, &mut state.feedback_banner);
        }
        let arrow = if state.book_drawer_open { "收起" } else { "展开" };
        if ui
            .add_enabled(
                !card.burn_active,
                egui::Button::new(format!("灵诀打书 ({total_books}) · {arrow}"))
                    .min_size(egui::vec2(132.0, 26.0)),
            )
            .clicked()
        {
            state.book_drawer_open = !state.book_drawer_open;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add_enabled(!card.burn_active, egui::Button::new("放生").min_size(egui::vec2(58.0, 26.0)))
                .clicked()
            {
                state.release_confirm_pet_id = Some(card.pet_id);
            }
            if ui
                .add_enabled(
                    !card.burn_active,
                    egui::Button::new(egui::RichText::new("燃魂").color(PVP_HI)).min_size(egui::vec2(62.0, 26.0)),
                )
                .on_hover_text("燃魂后全属性 +10% 且锁定，世界级帮战后永久消失")
                .clicked()
            {
                if let Err(e) = state.open_burn_modal(card.pet_id) {
                    state.feedback_banner = e;
                }
            }
        });
    });

    // 3. Collapsible Icon-Backed Skill Book Shelf
    if state.book_drawer_open && !card.burn_active {
        ui.add_space(4.0);
        egui::Frame::new()
            .fill(BG_INSET)
            .stroke(egui::Stroke::new(0.95, JADE_HI.linear_multiply(0.75)))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::same(6))
            .show(ui, |ui| {
                ui.set_width(644.0);
                if books.is_empty() {
                    ui.colored_label(TEXT_SECONDARY, "背包暂无低级灵诀（可通过日常玩法、万灵栖境与交易行获取）");
                } else {
                    egui::ScrollArea::horizontal().id_salt("mh_pet_books_shelf").show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for b in &books {
                                let already = card.skills.iter().any(|s| s.skill_id == b.skill_id);
                                let name = state.skill_name(&b.skill_id);
                                let tid = services.pet_skill_icon(ui.ctx(), &b.skill_id, 48);
                                let resp = egui::Frame::new()
                                    .fill(if already { BG_INSET } else { BG_CARD })
                                    .stroke(egui::Stroke::new(
                                        0.9,
                                        if already { BORDER_SUBTLE } else { JADE_HI.linear_multiply(0.7) },
                                    ))
                                    .corner_radius(5.0)
                                    .inner_margin(egui::Margin::symmetric(5, 3))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let (ir, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
                                            paint_pet_skill_badge_tile(ui.painter(), ir, tid, PetSkillTier::Low, "诀");
                                            ui.label(
                                                egui::RichText::new(format!("{name} ×{}", b.count))
                                                    .size(10.5)
                                                    .color(if already { TEXT_SECONDARY } else { TEXT_PRIMARY }),
                                            );
                                        });
                                    })
                                    .response
                                    .interact(if already { egui::Sense::hover() } else { egui::Sense::click() });
                                let tip = if already {
                                    format!("已习得【{name}】")
                                } else {
                                    format!("点击学习【{name}】（背包余 {} 册）", b.count)
                                };
                                if resp.on_hover_text(tip).clicked() && !already {
                                    push_or_banner(
                                        state.request_learn_book(card.pet_id, &b.skill_id),
                                        outbound,
                                        &mut state.feedback_banner,
                                    );
                                }
                            }
                        });
                    });
                }
            });
    }
    let _ = EMBER_HI;
}
