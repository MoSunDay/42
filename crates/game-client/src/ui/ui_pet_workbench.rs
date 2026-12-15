//! Unified Native + WASM Pure-Rust `egui 0.36` Classic Shenwu / Menghuan Summon Pet Window:
//! - Left Column (224px): Compact scrollable Carried List (N/20, sorted 参战 -> 携带 -> 休息)
//! - Right Column: Classic Portrait + 参战/携带/休息 + 2x4 Stat Table + 3x3 Skill Matrix + Concise Growth Bar
//!
//! Zero target locks — renders identically on Desktop Native and Browser WASM (`egui-wgpu`).

use game_core::MAX_PET_SKILLS;
use game_data::{Grade, PetSkillTier};
use shared_proto::ClientMsg;

use crate::ui::pet_workbench::{PetWorkbenchCard, PetWorkbenchState, PetWorkbenchTab};
use crate::ui::ui_pet_subtabs::{
    push_or_banner, render_burn_modal, render_codex_tab, render_fusion_tab, render_medicines_tab,
    render_release_modal, role_cn, skill_tier_color,
};
use crate::rendering::portrait_studio::PortraitTheme;
use crate::ui::typography::{rich_caption, rich_heading_in, rich_numeric_in};
use crate::ui::ui_guofeng_art::{paint_empty_state_medallion, paint_stage_pedestal_backdrop};
use crate::ui::ui_portrait_frame::{paint_guofeng_portrait_frame, PortraitFrameShape, PortraitFrameSpec};
use crate::ui::ui_theme::{
    apply_guofeng_theme, grade_color, BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI,
    GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_SECONDARY,
};

/// Render the classic Shenwu/Menghuan Summon Pet window inside any active Native or WASM `egui` frame.
pub fn show_pet_workbench_window<F>(
    ctx: &egui::Context,
    open: &mut bool,
    state: &mut PetWorkbenchState,
    mut icon_lookup: F,
    outbound: &mut Vec<ClientMsg>,
) where
    F: FnMut(&str, Grade, u32) -> Option<egui::TextureId>,
{
    if !*open {
        return;
    }
    egui::Window::new("仙盟问道 · 召唤兽")
        .open(open)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .collapsible(false)
        .resizable(false)
        .default_size(egui::vec2(880.0, 560.0))
        .frame(egui::Frame::window(ctx.style_of(egui::Theme::Dark).as_ref()).stroke(egui::Stroke::new(1.2, BORDER_GOLD)))
        .show(ctx, |ui| {
            ui.set_min_size(egui::vec2(840.0, 520.0));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut state.active_tab, PetWorkbenchTab::RosterAndSkills, "召唤兽");
                let fuse_resp = ui.selectable_value(&mut state.active_tab, PetWorkbenchTab::FusionFurnace, "炼妖合宠");
                crate::ui::guide::register_ui_anchor(ui.ctx(), "pets.tab_fusion", fuse_resp.rect);
                ui.selectable_value(&mut state.active_tab, PetWorkbenchTab::SpeciesCodex, "灵兽图鉴");
                ui.selectable_value(&mut state.active_tab, PetWorkbenchTab::BattleMedicines, "战备药囊");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let books_total: u32 = state.skill_books().iter().map(|b| b.count).sum();
                    ui.colored_label(TEXT_SECONDARY, format!("灵诀 {books_total} 册"));
                    ui.separator();
                    ui.colored_label(GOLD_HI, format!("化灵丹 ×{}", state.upgrade_pill_count()));
                });
            });
            if !state.feedback_banner.is_empty() {
                ui.colored_label(GOLD_HI, &state.feedback_banner);
            }
            ui.separator();

            match state.active_tab {
                PetWorkbenchTab::RosterAndSkills => render_classic_roster_tab(ui, state, &mut icon_lookup, outbound),
                PetWorkbenchTab::FusionFurnace => render_fusion_tab(ui, state, outbound),
                PetWorkbenchTab::SpeciesCodex => render_codex_tab(ui, state),
                PetWorkbenchTab::BattleMedicines => render_medicines_tab(ui, state),
            }
        });

    if state.burn_modal.is_some() {
        render_burn_modal(ctx, state, outbound);
    }
    if state.release_confirm_pet_id.is_some() {
        render_release_modal(ctx, state, outbound);
    }
}

/// Headless/Native standalone single-frame helper (used by automated UI verification tests).
pub fn render_pet_workbench_egui_frame(
    ctx: &egui::Context,
    state: &mut PetWorkbenchState,
    outbound: &mut Vec<ClientMsg>,
) -> usize {
    apply_guofeng_theme(ctx);
    let raw_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))),
        ..Default::default()
    };
    let mut open = true;
    let mut output = ctx.run_ui(raw_input, |ui| {
        show_pet_workbench_window(ui.ctx(), &mut open, state, |_, _, _| None, outbound);
    });
    let shapes = output.shapes.len();
    output.textures_delta.clear();
    shapes
}

fn render_classic_roster_tab<F>(
    ui: &mut egui::Ui,
    state: &mut PetWorkbenchState,
    icon_lookup: &mut F,
    outbound: &mut Vec<ClientMsg>,
) where
    F: FnMut(&str, Grade, u32) -> Option<egui::TextureId>,
{
    let mut cards = state.pet_cards();
    cards.sort_by_key(|c| (c.loadout_slot.unwrap_or(250), std::cmp::Reverse(c.rating.breakdown.total_score), c.pet_id));

    let max_carry = state.data.pets.max_loadout_slots;
    let max_summons = state.data.pets.max_battle_summons;
    let carried = state.carried_count();

    ui.horizontal_top(|ui| {
        // ---- Left Column: Compact Shenwu / Menghuan Carried List (N / 20) ----
        egui::Frame::new()
            .fill(BG_INSET)
            .stroke(egui::Stroke::new(1.0, BORDER_SUBTLE))
            .corner_radius(7.0)
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.set_width(226.0);
                ui.set_min_height(462.0);
                ui.horizontal(|ui| {
                    ui.colored_label(GOLD_HI, "携带列表");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.colored_label(SAFE_HI, format!("{carried}/{max_carry}"));
                    });
                });
                ui.colored_label(TEXT_SECONDARY, format!("点击切换 · 单场限召 {max_summons} 只"));
                ui.add_space(4.0);

                egui::ScrollArea::vertical()
                    .id_salt("mh_pet_roster_scroll")
                    .max_height(412.0)
                    .show(ui, |ui| {
                        if cards.is_empty() {
                            ui.colored_label(TEXT_SECONDARY, "暂无召唤兽");
                        }
                        for c in &cards {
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
                                egui::Color32::from_rgb(48, 37, 20)
                            } else {
                                BG_CARD
                            };
                            let resp = egui::Frame::new()
                                .fill(fill)
                                .stroke(egui::Stroke::new(if is_sel { 1.4 } else { 1.0 }, border))
                                .corner_radius(6.0)
                                .inner_margin(egui::Margin::symmetric(6, 5))
                                .show(ui, |ui| {
                                    ui.set_width(204.0);
                                    ui.horizontal(|ui| {
                                        let aid = state.asset_id_for_archetype(&c.archetype_id);
                                        let tid = icon_lookup(aid, c.grade, 48);
                                        paint_guofeng_portrait_frame(
                                            ui,
                                            tid,
                                            PortraitFrameSpec {
                                                size: 36.0,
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
                                            let fire = if c.burn_active { " [燃]" } else { "" };
                                            ui.colored_label(grade_color(c.grade), format!("{}{fire}", c.name));
                                            ui.colored_label(
                                                TEXT_SECONDARY,
                                                format!("{} · 资{} · {}技", c.grade.zh_title(), c.aptitude, c.skills.len()),
                                            );
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let (tag, col) = if is_starter {
                                                ("参战", GOLD_HI)
                                            } else if is_carried {
                                                ("携带", SAFE_HI)
                                            } else {
                                                ("休息", TEXT_SECONDARY)
                                            };
                                            ui.colored_label(col, tag);
                                        });
                                    });
                                })
                                .response
                                .interact(egui::Sense::click());
                            if resp.clicked() {
                                state.selected_pet_id = Some(c.pet_id);
                            }
                            ui.add_space(3.0);
                        }
                    });
            });

        ui.add_space(6.0);

        // ---- Right Column: Classic Portrait + 2x4 Stat Table + 3x3 Skill Matrix ----
        ui.vertical(|ui| {
            ui.set_min_width(590.0);
            if let Some(card) = state.selected_pet_card() {
                render_selected_detail_sheet(ui, state, &card, icon_lookup, outbound);
            } else {
                paint_empty_state_medallion(
                    ui,
                    560.0,
                    290.0,
                    "兽",
                    "灵兽玉台虚席以待",
                    "在左侧名册点选一只灵兽查看 3D 灵姿、星阶资质与九格玉简技能阵；尚未契约可前往「万灵栖境」捉宠。",
                    None,
                );
            }
        });
    });
}

fn render_selected_detail_sheet<F>(
    ui: &mut egui::Ui,
    state: &mut PetWorkbenchState,
    card: &PetWorkbenchCard,
    icon_lookup: &mut F,
    outbound: &mut Vec<ClientMsg>,
) where
    F: FnMut(&str, Grade, u32) -> Option<egui::TextureId>,
{
    let is_starter = card.loadout_slot == Some(0);
    let is_carried = card.loadout_slot.is_some();

    // Upper Half: Left Portrait Frame + Right 2x4 Classic Stat Sheet
    ui.horizontal_top(|ui| {
        egui::Frame::new()
            .fill(BG_INSET)
            .stroke(egui::Stroke::new(1.0, if card.burn_active { EMBER_HI } else { BORDER_GOLD }))
            .corner_radius(7.0)
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.set_width(174.0);
                ui.vertical_centered(|ui| {
                    ui.colored_label(grade_color(card.grade), egui::RichText::new(&card.name).strong().size(14.5));
                    let st = if is_starter { "参战首发" } else if is_carried { "随身携带" } else { "休息中" };
                    ui.colored_label(
                        if is_starter { GOLD_HI } else if is_carried { SAFE_HI } else { TEXT_SECONDARY },
                        format!("{} · {}代 · {st}", card.grade.zh_title(), card.generation),
                    );
                    ui.add_space(4.0);
                    let aid = state.asset_id_for_archetype(&card.archetype_id);
                    let tid = icon_lookup(aid, card.grade, 128);
                    let stage_accent = if card.burn_active { EMBER_HI } else { grade_color(card.grade) };
                    let t = ui.ctx().input(|i| i.time) as f32;
                    let (ped_r, _) = ui.allocate_exact_size(egui::vec2(146.0, 146.0), egui::Sense::hover());
                    paint_stage_pedestal_backdrop(ui.painter(), ped_r, stage_accent, t);
                    ui.scope_builder(egui::UiBuilder::new().max_rect(ped_r.shrink(11.0)), |ui| {
                        ui.centered_and_justified(|ui| {
                            paint_guofeng_portrait_frame(
                                ui,
                                tid,
                                PortraitFrameSpec {
                                    size: 118.0,
                                    shape: PortraitFrameShape::OctagonJade,
                                    theme: PortraitTheme::SpiritPet(card.grade),
                                    grade: Some(card.grade),
                                    badge: Some(card.grade.zh_name()),
                                    fallback_glyph: "灵",
                                    burn_active: card.burn_active,
                                    clickable: false,
                                },
                            );
                        });
                    });
                    if card.burn_active {
                        ui.colored_label(EMBER_HI, "[燃魂 +10%] 帮战后消失");
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let deploy_lbl = if is_starter { "★ 参战中" } else { "★ 参战" };
                        if ui.add_enabled(!is_starter, egui::Button::new(deploy_lbl)).clicked() {
                            push_or_banner(state.request_set_loadout(card.pet_id, 0), outbound, &mut state.feedback_banner);
                        }
                        if is_carried {
                            if ui.button("休息").on_hover_text("休息后不占携带位，可上架交易行").clicked() {
                                push_or_banner(state.request_set_loadout(card.pet_id, u8::MAX), outbound, &mut state.feedback_banner);
                            }
                        } else if let Some(free) = state.first_free_carry_slot() {
                            if ui.button("＋ 携带").clicked() {
                                push_or_banner(state.request_set_loadout(card.pet_id, free), outbound, &mut state.feedback_banner);
                            }
                        } else {
                            ui.weak("已满 20");
                        }
                    });
                });
            });

        ui.add_space(6.0);

        ui.vertical(|ui| {
            ui.set_min_width(390.0);
            let bd = card.rating.breakdown;
            let gap = card.rating.next_grade.map_or_else(
                || "已臻甲品巅峰".to_string(),
                |ng| format!("距 {} 差 {} 分", ng.zh_title(), card.rating.points_to_next),
            );
            let tip = format!("天资 {} + 技数 {} + 技阶 {} = {} 分（{gap}）", bd.aptitude_score, bd.skill_count_score, bd.skill_tier_score, bd.total_score);

            egui::Frame::new()
                .fill(BG_INSET)
                .stroke(egui::Stroke::new(1.0, BORDER_SUBTLE))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(9, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.colored_label(GOLD_HI, format!("资质 {}", card.aptitude));
                        ui.separator();
                        ui.colored_label(grade_color(card.grade), format!("评分 {}", bd.total_score));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.colored_label(JADE_HI, role_cn(card.role));
                        });
                    });
                    let frac = (bd.total_score as f32 / 300.0).clamp(0.0, 1.0);
                    ui.add(egui::ProgressBar::new(frac).desired_height(6.0).fill(grade_color(card.grade)));
                })
                .response
                .on_hover_text(tip);

            ui.add_space(6.0);
            let spd_diff = card.stats.spd as i32 - state.hero_spd() as i32;
            let spd_txt = if spd_diff >= 15 {
                format!("{} (快于人+{spd_diff})", card.stats.spd)
            } else if spd_diff <= -80 {
                format!("{} (龟速)", card.stats.spd)
            } else {
                format!("{}", card.stats.spd)
            };
            let trade_txt = if card.burn_active {
                "燃魂锁定"
            } else if card.tradable {
                "丙+可交易"
            } else {
                "绑定"
            };
            let rows = [
                ("气血", card.stats.hp.to_string(), "法力", card.stats.mp.to_string()),
                ("物攻", card.stats.patk.to_string(), "物防", card.stats.pdef.to_string()),
                ("法攻", card.stats.matk.to_string(), "法防", card.stats.mdef.to_string()),
                ("速度", spd_txt, "交易", trade_txt.to_string()),
            ];
            egui::Grid::new("mh_pet_stat_grid").num_columns(2).spacing([6.0, 5.0]).show(ui, |ui| {
                for (l1, v1, l2, v2) in rows {
                    for (lbl, val) in [(l1, v1), (l2, v2)] {
                        egui::Frame::new()
                            .fill(BG_CARD)
                            .stroke(egui::Stroke::new(1.0, BORDER_SUBTLE))
                            .corner_radius(5.0)
                            .inner_margin(egui::Margin::symmetric(8, 5))
                            .show(ui, |ui| {
                                ui.set_width(172.0);
                                ui.horizontal(|ui| {
                                    ui.colored_label(TEXT_SECONDARY, lbl);
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.strong(val);
                                    });
                                });
                            });
                    }
                    ui.end_row();
                }
            });
        });
    });

    ui.add_space(6.0);

    // Lower Half: 3x3 Classic Skill Matrix
    egui::Frame::new()
        .fill(BG_INSET)
        .stroke(egui::Stroke::new(1.0, BORDER_SUBTLE))
        .corner_radius(7.0)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(rich_heading_in(ui.ctx(), "九格玉简技能阵", 12.5, GOLD_HI));
                ui.label(rich_numeric_in(ui.ctx(), format!("{}/{MAX_PET_SKILLS}", card.skills.len()), 11.5, JADE_HI));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(rich_caption(format!("可化灵升阶 {} 项 · 悬停阅览灵诀详述", card.low_skill_count)).size(10.5));
                });
            });
            ui.add_space(4.0);
            egui::Grid::new("mh_pet_skill_3x3").num_columns(3).spacing([6.0, 5.0]).show(ui, |ui| {
                for idx in 0..MAX_PET_SKILLS {
                    if let Some(sk) = card.skills.get(idx) {
                        let col = skill_tier_color(sk.tier);
                        let pfx = match sk.tier {
                            PetSkillTier::Special => "特",
                            PetSkillTier::High => "高",
                            PetSkillTier::Low => "低",
                        };
                        egui::Frame::new()
                            .fill(BG_CARD)
                            .stroke(egui::Stroke::new(if sk.just_upgraded { 1.6 } else { 1.0 }, col))
                            .corner_radius(5.0)
                            .inner_margin(egui::Margin::symmetric(7, 4))
                            .show(ui, |ui| {
                                ui.set_width(172.0);
                                ui.colored_label(col, format!("[{pfx}] {}", sk.name));
                            })
                            .response
                            .on_hover_text(&sk.description);
                    } else {
                        egui::Frame::new()
                            .fill(egui::Color32::from_rgba_unmultiplied(18, 28, 42, 145))
                            .stroke(egui::Stroke::new(0.85, BORDER_GOLD.linear_multiply(0.32)))
                            .corner_radius(5.0)
                            .inner_margin(egui::Margin::symmetric(7, 4))
                            .show(ui, |ui| {
                                ui.set_width(172.0);
                                ui.horizontal(|ui| {
                                    ui.colored_label(JADE_HI.linear_multiply(0.55), "〔玉简〕");
                                    ui.label(rich_caption("虚位待铭 · 打书拓格").size(10.0));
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

    // Concise Shenwu/Menghuan Growth Toolbar + Collapsible Skill Book Drawer
    let books = state.skill_books();
    let total_books: u32 = books.iter().map(|b| b.count).sum();
    ui.horizontal(|ui| {
        let can_pill = state.upgrade_pill_count() > 0 && card.low_skill_count > 0;
        if ui.add_enabled(can_pill, egui::Button::new(format!("化灵升阶 ({})", state.upgrade_pill_count()))).clicked() {
            push_or_banner(state.request_upgrade_pill(card.pet_id), outbound, &mut state.feedback_banner);
        }
        if ui.add_enabled(!card.burn_active, egui::Button::new("洗炼资质")).clicked() {
            push_or_banner(state.request_wash_aptitude(card.pet_id), outbound, &mut state.feedback_banner);
        }
        let arrow = if state.book_drawer_open { "[-]" } else { "[+]" };
        if ui.add_enabled(!card.burn_active, egui::Button::new(format!("打书 ({total_books}) {arrow}"))).clicked() {
            state.book_drawer_open = !state.book_drawer_open;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add_enabled(!card.burn_active, egui::Button::new("放生")).clicked() {
                state.release_confirm_pet_id = Some(card.pet_id);
            }
            if ui.add_enabled(!card.burn_active, egui::Button::new(egui::RichText::new("燃魂").color(PVP_HI))).clicked() {
                if let Err(e) = state.open_burn_modal(card.pet_id) {
                    state.feedback_banner = e;
                }
            }
        });
    });

    if state.book_drawer_open && !card.burn_active {
        ui.add_space(4.0);
        egui::Frame::new()
            .fill(BG_INSET)
            .stroke(egui::Stroke::new(1.0, JADE_HI))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::same(6))
            .show(ui, |ui| {
                if books.is_empty() {
                    ui.colored_label(TEXT_SECONDARY, "背包暂无低级灵诀（可通过日常玩法与交易行获得）");
                } else {
                    ui.horizontal_wrapped(|ui| {
                        for b in &books {
                            let already = card.skills.iter().any(|s| s.skill_id == b.skill_id);
                            let name = state.skill_name(&b.skill_id);
                            if ui.add_enabled(!already, egui::Button::new(format!("{name} ×{}", b.count))).clicked() {
                                push_or_banner(state.request_learn_book(card.pet_id, &b.skill_id), outbound, &mut state.feedback_banner);
                            }
                        }
                    });
                }
            });
    }
}
