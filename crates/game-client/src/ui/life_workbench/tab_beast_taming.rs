//! 20x Guofeng BeastTaming workbench tab (`训兽·御灵`):
//! - Subtab 1: 御灵铭书 (Pet Book Learning) with clickable SDF skill-badge 「护心技」 selector,
//!   icon-backed skill book shelf & visual open-slot vs overwrite risk probability bar.
//! - Subtab 2: 百兽炼妖 (Pet Fusion) with live 65/35 odds & aptitude distribution chart + rank bonuses.

use game_data::{GameData, PetSkillTier};
use shared_proto::{CharSnapshot, ClientMsg, LifeCommand, PetSnapshot, WireLifeSkillKind};
use xianlife::craft::beast_taming::{
    preview_book_taming, preview_pet_fusion, RECIPE_TAME_FUSE_PETS, RECIPE_TAME_LEARN_BOOK,
};
use xianlife::craft::pet_rating_util::TamingPetSnapshot;
use xianlife::spec::{find_recipe, LifeSkillSpec};

use crate::assets::catalog::AssetCatalog;
use crate::ui::item_icon_cache::ItemIconCache;
use crate::ui::life_state::LifeClientState;
use crate::ui::life_workbench::{
    bag_pet_book_count, render_unmatched_profession_cta, LifeWorkbenchSelection, TamingSubTab,
};
use crate::ui::pet_charts::{paint_fusion_odds_chart, FusionOddsSpec};
use crate::ui::pet_ui::skill_matrix::paint_pet_skill_badge_tile;
use crate::ui::typography::{rich_caption, rich_numeric_in};
use crate::ui::ui_pet_subtabs::skill_tier_color;
use crate::ui::ui_theme::{
    grade_color, guofeng_card_frame, BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI,
    GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

fn pet_snap_to_taming(pet: &PetSnapshot) -> TamingPetSnapshot {
    TamingPetSnapshot {
        pet_id: pet.pet_id,
        archetype_id: pet.archetype_id.clone(),
        aptitude: pet.aptitude,
        skills: pet.skills.clone(),
        grade: pet.grade,
        rating_score: pet.rating_score,
        generation: pet.generation,
        burn_active: pet.burn_active,
        locked_for_commission: false,
    }
}

/// Backwards-compatible wrapper without icon cache.
pub fn render_beast_taming_tab(
    ui: &mut egui::Ui,
    state: &mut LifeClientState,
    sel: &mut LifeWorkbenchSelection,
    snap: &CharSnapshot,
    data: &GameData,
    spec: &LifeSkillSpec,
    outbound: &mut Vec<ClientMsg>,
) {
    render_beast_taming_tab_with_icons(ui, state, sel, snap, data, spec, None, None, outbound);
}

/// Full 20x BeastTaming tab with SDF skill badges, guard-lock icons & visual probability charts.
#[allow(clippy::too_many_arguments)]
pub fn render_beast_taming_tab_with_icons(
    ui: &mut egui::Ui,
    state: &mut LifeClientState,
    sel: &mut LifeWorkbenchSelection,
    snap: &CharSnapshot,
    data: &GameData,
    spec: &LifeSkillSpec,
    _catalog: Option<&AssetCatalog>,
    icon_cache: Option<&mut ItemIconCache>,
    outbound: &mut Vec<ClientMsg>,
) {
    let can_act =
        render_unmatched_profession_cta(ui, state, WireLifeSkillKind::BeastTaming, outbound);

    ui.horizontal(|ui| {
        ui.selectable_value(&mut sel.taming_subtab, TamingSubTab::LearnBook, "御灵铭书（宠物打书·护心）");
        ui.selectable_value(&mut sel.taming_subtab, TamingSubTab::FusePets, "百兽炼妖（宠物合宠）");
    });
    ui.add_space(4.0);

    match sel.taming_subtab {
        TamingSubTab::LearnBook => {
            render_book_subtab(ui, state, sel, snap, data, spec, icon_cache, can_act, outbound);
        }
        TamingSubTab::FusePets => {
            render_fusion_subtab(ui, state, sel, snap, data, spec, can_act, outbound);
        }
    }
}

fn paint_probability_bar(
    ui: &mut egui::Ui,
    width: f32,
    label: &str,
    base_pct: f32,
    cur_pct: f32,
    accent: egui::Color32,
) {
    ui.horizontal(|ui| {
        ui.label(rich_caption(label).size(10.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(rich_numeric_in(
                ui.ctx(),
                format!("{base_pct:.1}% -> {cur_pct:.1}%"),
                10.2,
                accent,
            ));
        });
    });
    let (r, _) = ui.allocate_exact_size(egui::vec2(width, 8.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 3.5, BG_INSET);
    let fill_w = (cur_pct / 100.0).clamp(0.0, 1.0) * width;
    if fill_w > 1.0 {
        p.rect_filled(
            egui::Rect::from_min_size(r.min, egui::vec2(fill_w, r.height())),
            3.5,
            accent.linear_multiply(0.86),
        );
    }
    p.rect_stroke(r, 3.5, egui::Stroke::new(0.7, BORDER_SUBTLE), egui::StrokeKind::Inside);
}

#[allow(clippy::too_many_arguments)]
fn render_book_subtab(
    ui: &mut egui::Ui,
    state: &LifeClientState,
    sel: &mut LifeWorkbenchSelection,
    snap: &CharSnapshot,
    data: &GameData,
    spec: &LifeSkillSpec,
    mut icon_cache: Option<&mut ItemIconCache>,
    can_act: bool,
    outbound: &mut Vec<ClientMsg>,
) {
    if sel.book_pet_id.is_none() {
        sel.book_pet_id = snap.pets.iter().find(|p| !p.burn_active).map(|p| p.pet_id);
    }
    if sel.book_low_skill_id.is_empty() {
        if let Some(first) = data.pet_skills.general_families.first() {
            sel.book_low_skill_id = first.low.id.clone();
        }
    }

    ui.columns(2, |cols| {
        guofeng_card_frame(BORDER_GOLD.linear_multiply(0.75)).show(&mut cols[0], |ui| {
            ui.colored_label(GOLD_HI, "1. 选择灵兽与点选 1 项「护心技」徽章");
            for pet in &snap.pets {
                let lbl = format!(
                    "[{}] {}（{}技 · 资{}）{}",
                    pet.grade.zh_title(),
                    pet.name,
                    pet.skills.len(),
                    pet.aptitude,
                    if pet.burn_active { " [燃魂禁打]" } else { "" }
                );
                if ui
                    .add_enabled(
                        !pet.burn_active,
                        egui::Button::selectable(sel.book_pet_id == Some(pet.pet_id), lbl),
                    )
                    .clicked()
                {
                    sel.book_pet_id = Some(pet.pet_id);
                    sel.book_protected_skill_id = None;
                }
            }
            if let Some(pet) = snap.pets.iter().find(|p| Some(p.pet_id) == sel.book_pet_id) {
                ui.separator();
                ui.label(rich_caption("点选下方已有技能徽章加护「护心锁印」（温和降低被顶权重）：").size(10.0).color(JADE_HI));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(5.0, 5.0);
                    for sid in &pet.skills {
                        let (name, tier, desc) = data
                            .pet_skills
                            .find_skill(sid)
                            .map(|e| (e.name, e.tier, e.description))
                            .unwrap_or((sid.as_str(), PetSkillTier::Low, ""));
                        let is_guard = sel.book_protected_skill_id.as_deref() == Some(sid.as_str());
                        let stid = icon_cache
                            .as_deref_mut()
                            .and_then(|c| c.ensure_pet_skill_icon(ui.ctx(), sid, 48));
                        let col = if is_guard { JADE_HI } else { skill_tier_color(tier) };
                        let resp = egui::Frame::new()
                            .fill(if is_guard {
                                egui::Color32::from_rgba_unmultiplied(18, 56, 50, 226)
                            } else {
                                BG_CARD
                            })
                            .stroke(egui::Stroke::new(if is_guard { 1.5 } else { 0.9 }, col))
                            .corner_radius(5.0)
                            .inner_margin(egui::Margin::symmetric(5, 3))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (ir, _) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
                                    paint_pet_skill_badge_tile(
                                        ui.painter(),
                                        ir,
                                        stid,
                                        tier,
                                        &name.chars().next().unwrap_or('技').to_string(),
                                    );
                                    ui.label(
                                        egui::RichText::new(if is_guard {
                                            format!("[御] {name}")
                                        } else {
                                            name.to_string()
                                        })
                                        .size(10.8)
                                        .strong()
                                        .color(col),
                                    );
                                });
                            })
                            .response
                            .interact(egui::Sense::click());
                        if resp.on_hover_text(format!("【{name}】\n{desc}")).clicked() {
                            sel.book_protected_skill_id = if is_guard { None } else { Some(sid.clone()) };
                        }
                    }
                });
            }
        });

        guofeng_card_frame(BORDER_GOLD).show(&mut cols[1], |ui| {
            ui.colored_label(GOLD_HI, "2. 选择低级灵诀 & 透明概率可视化");
            egui::ScrollArea::vertical().max_height(132.0).show(ui, |ui| {
                for fam in &data.pet_skills.general_families {
                    let cnt = bag_pet_book_count(snap, data, &fam.low.id);
                    let is_sel = sel.book_low_skill_id == fam.low.id;
                    let stid = icon_cache
                        .as_deref_mut()
                        .and_then(|c| c.ensure_pet_skill_icon(ui.ctx(), &fam.low.id, 40));
                    let resp = egui::Frame::new()
                        .fill(if is_sel { egui::Color32::from_rgba_unmultiplied(52, 40, 20, 224) } else { BG_CARD })
                        .stroke(egui::Stroke::new(if is_sel { 1.2 } else { 0.7 }, if is_sel { BORDER_GOLD } else { BORDER_SUBTLE }))
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::symmetric(5, 2))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (ir, _) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
                                paint_pet_skill_badge_tile(ui.painter(), ir, stid, PetSkillTier::Low, "诀");
                                ui.label(
                                    egui::RichText::new(format!("{}（库存 {cnt}）", fam.low.name))
                                        .size(10.8)
                                        .color(if cnt > 0 { TEXT_PRIMARY } else { TEXT_SECONDARY }),
                                );
                            });
                        })
                        .response
                        .interact(egui::Sense::click());
                    if resp.on_hover_text(&fam.low.description).clicked() {
                        sel.book_low_skill_id = fam.low.id.clone();
                    }
                    ui.add_space(2.0);
                }
            });
            ui.separator();

            let pet = snap.pets.iter().find(|p| Some(p.pet_id) == sel.book_pet_id);
            let skill_cnt = pet.map_or(0, |p| p.skills.len());
            let has_guard = sel.book_protected_skill_id.is_some();
            let base_p = preview_book_taming(spec, skill_cnt, has_guard, 0);
            let cur_p = preview_book_taming(spec, skill_cnt, has_guard, state.profile.bonus_bps);

            paint_probability_bar(
                ui,
                360.0,
                "拓格开新槽概率",
                base_p.open_slot_chance_bps as f32 / 100.0,
                cur_p.open_slot_chance_bps as f32 / 100.0,
                SAFE_HI,
            );
            ui.add_space(3.0);
            if has_guard && skill_cnt > 0 {
                paint_probability_bar(
                    ui,
                    360.0,
                    "护心技被顶风险（温和减权）",
                    base_p.protected_overwrite_risk_bps as f32 / 100.0,
                    cur_p.protected_overwrite_risk_bps as f32 / 100.0,
                    EMBER_HI,
                );
            } else {
                ui.colored_label(TEXT_SECONDARY, "提示：可勾选 1 项核心特技或高阶技作为护心技。");
            }
            ui.add_space(4.0);

            let book_cnt = bag_pet_book_count(snap, data, &sel.book_low_skill_id);
            if let Some(recipe) = find_recipe(spec, RECIPE_TAME_LEARN_BOOK) {
                let vigor_ok = state.profile.current_vigor >= recipe.vigor_cost;
                let silver_ok = snap.silver >= recipe.silver_cost;
                ui.colored_label(
                    if vigor_ok && silver_ok && book_cnt > 0 { TEXT_PRIMARY } else { PVP_HI },
                    format!(
                        "消耗：精力 {} | 银两 {} | 灵诀库存 {}",
                        recipe.vigor_cost, recipe.silver_cost, book_cnt
                    ),
                );
                let enabled = can_act && pet.is_some() && book_cnt > 0 && vigor_ok && silver_ok;
                if ui.add_enabled(enabled, egui::Button::new("御灵铭书（打书）")).clicked() {
                    if let Some(p) = pet {
                        outbound.push(ClientMsg::Life(LifeCommand::ExecuteTameLearnBook {
                            pet_id: p.pet_id,
                            low_skill_id: sel.book_low_skill_id.clone(),
                            protected_skill_id: sel.book_protected_skill_id.clone(),
                        }));
                    }
                }
            }
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn render_fusion_subtab(
    ui: &mut egui::Ui,
    state: &LifeClientState,
    sel: &mut LifeWorkbenchSelection,
    snap: &CharSnapshot,
    data: &GameData,
    spec: &LifeSkillSpec,
    can_act: bool,
    outbound: &mut Vec<ClientMsg>,
) {
    ui.columns(2, |cols| {
        guofeng_card_frame(BORDER_GOLD.linear_multiply(0.75)).show(&mut cols[0], |ui| {
            ui.colored_label(GOLD_HI, "选择主宠与副宠（燃魂灵兽禁止炼妖）");
            for pet in &snap.pets {
                let is_main = sel.fuse_main_pet_id == Some(pet.pet_id);
                let is_sub = sel.fuse_sub_pet_id == Some(pet.pet_id);
                ui.horizontal(|ui| {
                    ui.colored_label(
                        if pet.burn_active { PVP_HI } else { grade_color(pet.grade) },
                        format!("{}（{}品 {}技 资{}）", pet.name, pet.grade.zh_name(), pet.skills.len(), pet.aptitude),
                    );
                    if ui.add_enabled(!pet.burn_active && !is_sub, egui::Button::selectable(is_main, "主")).clicked() {
                        sel.fuse_main_pet_id = if is_main { None } else { Some(pet.pet_id) };
                    }
                    if ui.add_enabled(!pet.burn_active && !is_main, egui::Button::selectable(is_sub, "副")).clicked() {
                        sel.fuse_sub_pet_id = if is_sub { None } else { Some(pet.pet_id) };
                    }
                });
            }
        });

        guofeng_card_frame(BORDER_GOLD).show(&mut cols[1], |ui| {
            let main_p = snap.pets.iter().find(|p| Some(p.pet_id) == sel.fuse_main_pet_id);
            let sub_p = snap.pets.iter().find(|p| Some(p.pet_id) == sel.fuse_sub_pet_id);
            ui.colored_label(GOLD_HI, "百兽炼妖 · 榜位加成与期望可视化");
            if let (Some(mp), Some(sp)) = (main_p, sub_p) {
                let ms = pet_snap_to_taming(mp);
                let ss = pet_snap_to_taming(sp);
                if let (Ok(bp), Ok(cp)) = (
                    preview_pet_fusion(spec, data, &ms, &ss, 0),
                    preview_pet_fusion(spec, data, &ms, &ss, state.profile.bonus_bps),
                ) {
                    paint_fusion_odds_chart(
                        ui,
                        360.0,
                        &FusionOddsSpec {
                            main_name: &mp.name,
                            sub_name: &sp.name,
                            main_apt: mp.aptitude,
                            sub_apt: sp.aptitude,
                            main_chance_pct: 65,
                            sub_chance_pct: 35,
                            aptitude_min: cp.aptitude_min,
                            aptitude_max: cp.aptitude_max,
                            min_grade: mp.grade.min(sp.grade),
                            max_grade: mp.grade.max(sp.grade),
                        },
                    );
                    ui.add_space(4.0);
                    ui.colored_label(
                        SAFE_HI,
                        format!(
                            "榜位天资加成：{}~{} -> {}~{}",
                            bp.aptitude_min, bp.aptitude_max, cp.aptitude_min, cp.aptitude_max
                        ),
                    );
                    ui.colored_label(
                        GOLD_HI,
                        format!(
                            "特殊技继承率：{:.1}% -> {:.1}%",
                            bp.special_inherit_bps as f32 / 100.0,
                            cp.special_inherit_bps as f32 / 100.0
                        ),
                    );
                    ui.colored_label(
                        JADE_HI,
                        format!(
                            "一般技阶梯遗传：{:.1}/{:.1}/{:.1}% -> {:.2}/{:.2}/{:.2}%（上限 9 技）",
                            bp.general_inherit_tier1_bps as f32 / 100.0,
                            bp.general_inherit_tier2_bps as f32 / 100.0,
                            bp.general_inherit_tier3_bps as f32 / 100.0,
                            cp.general_inherit_tier1_bps as f32 / 100.0,
                            cp.general_inherit_tier2_bps as f32 / 100.0,
                            cp.general_inherit_tier3_bps as f32 / 100.0
                        ),
                    );
                    let vigor_ok = state.profile.current_vigor >= cp.vigor_cost;
                    let silver_ok = snap.silver >= cp.silver_cost;
                    ui.colored_label(
                        if vigor_ok && silver_ok { TEXT_PRIMARY } else { PVP_HI },
                        format!("消耗：精力 {} | 银两 {}", cp.vigor_cost, cp.silver_cost),
                    );
                    if ui
                        .add_enabled(can_act && vigor_ok && silver_ok, egui::Button::new("启动百兽炼妖"))
                        .clicked()
                    {
                        outbound.push(ClientMsg::Life(LifeCommand::ExecuteTameFusePets {
                            main_pet_id: mp.pet_id,
                            sub_pet_id: sp.pet_id,
                        }));
                    }
                    let _ = find_recipe(spec, RECIPE_TAME_FUSE_PETS);
                }
            } else {
                ui.colored_label(TEXT_SECONDARY, "请在左侧各勾选 1 只主宠与 1 只副宠预览炼妖区间与概率。");
            }
        });
    });
}
