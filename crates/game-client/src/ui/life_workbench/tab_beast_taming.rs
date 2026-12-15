//! BeastTaming workbench tab (`训兽·御灵`):
//! - Subtab 1: 御灵铭书 (Pet Book Learning) with clickable 1-skill 「护心技」 selector & exact overwrite risk comparison.
//! - Subtab 2: 百兽炼妖 (Pet Fusion) with live aptitude bounds, special & stepped general inheritance previews.

use game_data::GameData;
use shared_proto::{CharSnapshot, ClientMsg, LifeCommand, PetSnapshot, WireLifeSkillKind};
use xianlife::craft::beast_taming::{
    preview_book_taming, preview_pet_fusion, RECIPE_TAME_FUSE_PETS, RECIPE_TAME_LEARN_BOOK,
};
use xianlife::craft::pet_rating_util::TamingPetSnapshot;
use xianlife::spec::{find_recipe, LifeSkillSpec};

use crate::ui::life_state::LifeClientState;
use crate::ui::life_workbench::{
    bag_pet_book_count, render_unmatched_profession_cta, LifeWorkbenchSelection, TamingSubTab,
};
use crate::ui::ui_theme::{
    guofeng_card_frame, BORDER_GOLD, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY,
    TEXT_SECONDARY,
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

pub fn render_beast_taming_tab(
    ui: &mut egui::Ui,
    state: &mut LifeClientState,
    sel: &mut LifeWorkbenchSelection,
    snap: &CharSnapshot,
    data: &GameData,
    spec: &LifeSkillSpec,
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
            render_book_subtab(ui, state, sel, snap, data, spec, can_act, outbound);
        }
        TamingSubTab::FusePets => {
            render_fusion_subtab(ui, state, sel, snap, data, spec, can_act, outbound);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_book_subtab(
    ui: &mut egui::Ui,
    state: &LifeClientState,
    sel: &mut LifeWorkbenchSelection,
    snap: &CharSnapshot,
    data: &GameData,
    spec: &LifeSkillSpec,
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
        guofeng_card_frame(BORDER_GOLD.linear_multiply(0.7)).show(&mut cols[0], |ui| {
            ui.colored_label(GOLD_HI, "1. 选择灵兽与勾选 1 个「护心技」");
            for pet in &snap.pets {
                let lbl = format!(
                    "{}（{}品 {}技 天资{}）{}",
                    pet.name,
                    pet.grade.zh_name(),
                    pet.skills.len(),
                    pet.aptitude,
                    if pet.burn_active { " [燃魂禁打]" } else { "" }
                );
                if ui
                    .add_enabled(!pet.burn_active, egui::Button::selectable(sel.book_pet_id == Some(pet.pet_id), lbl))
                    .clicked()
                {
                    sel.book_pet_id = Some(pet.pet_id);
                    sel.book_protected_skill_id = None;
                }
            }
            if let Some(pet) = snap.pets.iter().find(|p| Some(p.pet_id) == sel.book_pet_id) {
                ui.separator();
                ui.colored_label(JADE_HI, "点击下方已有技能槽设为「护心技」（最多 1 个，降低被顶权重）：");
                ui.horizontal_wrapped(|ui| {
                    for sid in &pet.skills {
                        let name = data
                            .pet_skills
                            .find_skill(sid)
                            .map(|e| e.name)
                            .unwrap_or(sid.as_str());
                        let is_guard = sel.book_protected_skill_id.as_deref() == Some(sid.as_str());
                        let lbl = if is_guard {
                            format!("[御] {name}")
                        } else {
                            name.to_string()
                        };
                        if ui.selectable_label(is_guard, lbl).clicked() {
                            sel.book_protected_skill_id = if is_guard { None } else { Some(sid.clone()) };
                        }
                    }
                });
            }
        });

        guofeng_card_frame(BORDER_GOLD).show(&mut cols[1], |ui| {
            ui.colored_label(GOLD_HI, "2. 选择低级灵诀 & 透明概率对照");
            egui::ScrollArea::vertical().max_height(130.0).show(ui, |ui| {
                for fam in &data.pet_skills.general_families {
                    let cnt = bag_pet_book_count(snap, data, &fam.low.id);
                    let lbl = format!("{}（库存 {}）", fam.low.name, cnt);
                    if ui
                        .selectable_label(sel.book_low_skill_id == fam.low.id, lbl)
                        .clicked()
                    {
                        sel.book_low_skill_id = fam.low.id.clone();
                    }
                }
            });
            ui.separator();

            let pet = snap.pets.iter().find(|p| Some(p.pet_id) == sel.book_pet_id);
            let skill_cnt = pet.map_or(0, |p| p.skills.len());
            let has_guard = sel.book_protected_skill_id.is_some();
            let base_p = preview_book_taming(spec, skill_cnt, has_guard, 0);
            let cur_p = preview_book_taming(spec, skill_cnt, has_guard, state.profile.bonus_bps);

            ui.colored_label(
                SAFE_HI,
                format!(
                    "• 开新格概率：{:.1}% -> {:.1}%",
                    base_p.open_slot_chance_bps as f32 / 100.0,
                    cur_p.open_slot_chance_bps as f32 / 100.0
                ),
            );
            if has_guard && skill_cnt > 0 {
                ui.colored_label(
                    GOLD_HI,
                    format!(
                        "• 护心技被顶风险：{:.1}% -> {:.1}%（温和减权不锁死）",
                        base_p.protected_overwrite_risk_bps as f32 / 100.0,
                        cur_p.protected_overwrite_risk_bps as f32 / 100.0
                    ),
                );
            } else {
                ui.colored_label(TEXT_SECONDARY, "• 提示：可勾选 1 个核心特技或高阶技作为护心技。");
            }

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
                if ui
                    .add_enabled(enabled, egui::Button::new("御灵铭书（打书）"))
                    .clicked()
                {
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
        guofeng_card_frame(BORDER_GOLD.linear_multiply(0.7)).show(&mut cols[0], |ui| {
            ui.colored_label(GOLD_HI, "选择主宠与副宠（燃魂灵兽禁止炼妖）");
            for pet in &snap.pets {
                let is_main = sel.fuse_main_pet_id == Some(pet.pet_id);
                let is_sub = sel.fuse_sub_pet_id == Some(pet.pet_id);
                ui.horizontal(|ui| {
                    ui.colored_label(
                        if pet.burn_active { PVP_HI } else { TEXT_PRIMARY },
                        format!("{}（{}品 {}技 天资{}）", pet.name, pet.grade.zh_name(), pet.skills.len(), pet.aptitude),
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
            ui.colored_label(GOLD_HI, "百兽炼妖 · 榜位加成透明对照");
            if let (Some(mp), Some(sp)) = (main_p, sub_p) {
                let ms = pet_snap_to_taming(mp);
                let ss = pet_snap_to_taming(sp);
                if let (Ok(bp), Ok(cp)) = (
                    preview_pet_fusion(spec, data, &ms, &ss, 0),
                    preview_pet_fusion(spec, data, &ms, &ss, state.profile.bonus_bps),
                ) {
                    ui.colored_label(
                        SAFE_HI,
                        format!(
                            "• 天资区间：{}~{} -> {}~{}",
                            bp.aptitude_min, bp.aptitude_max, cp.aptitude_min, cp.aptitude_max
                        ),
                    );
                    ui.colored_label(
                        GOLD_HI,
                        format!(
                            "• 特殊技遗传率：{:.1}% -> {:.1}%（上限 2 特技）",
                            bp.special_inherit_bps as f32 / 100.0,
                            cp.special_inherit_bps as f32 / 100.0
                        ),
                    );
                    ui.colored_label(
                        JADE_HI,
                        format!(
                            "• 一般技阶梯遗传：{:.1}/{:.1}/{:.1}% -> {:.2}/{:.2}/{:.2}%（上限 9 技）",
                            bp.general_inherit_tier1_bps as f32 / 100.0,
                            bp.general_inherit_tier2_bps as f32 / 100.0,
                            bp.general_inherit_tier3_bps as f32 / 100.0,
                            cp.general_inherit_tier1_bps as f32 / 100.0,
                            cp.general_inherit_tier2_bps as f32 / 100.0,
                            cp.general_inherit_tier3_bps as f32 / 100.0
                        ),
                    );
                    ui.colored_label(
                        TEXT_SECONDARY,
                        format!(
                            "• 候选特技 {} 个 | 候选一般技 {} 个 | 重叠技能族 {} 个",
                            cp.candidate_special_skills.len(),
                            cp.candidate_general_skills.len(),
                            cp.overlapping_families.len()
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
                }
            } else {
                ui.colored_label(TEXT_SECONDARY, "请先在左侧选定 1 只主宠与 1 只副宠。");
            }
            let _ = find_recipe(spec, RECIPE_TAME_FUSE_PETS);
        });
    });
}
