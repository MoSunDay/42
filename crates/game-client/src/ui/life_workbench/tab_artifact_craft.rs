//! ArtifactCraft workbench tab (`炼器(法器)·天工`): 24 tactical artifacts + Spirit Essence Refinement,
//! showing legal `[min_grade, max_grade]`, rank-boosted initial charges (`6..=9/30`), and extra essence proc.

use game_data::{ArtifactCategory, GameData};
use shared_proto::{CharSnapshot, ClientMsg, LifeCommand, WireLifeSkillKind};
use xianlife::craft::artifact_craft::{preview_artifact_cast, preview_essence_extra_proc_bps};
use xianlife::ports::{total_grade_weight_bps, LifeActionKind, LifeSkillKind};
use xianlife::spec::{find_recipe, LifeSkillSpec};

use crate::ui::life_state::LifeClientState;
use crate::ui::life_workbench::{
    bag_item_count, render_unmatched_profession_cta, LifeWorkbenchSelection,
};
use crate::ui::ui_theme::{
    guofeng_card_frame, BORDER_GOLD, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

pub fn render_artifact_craft_tab(
    ui: &mut egui::Ui,
    state: &mut LifeClientState,
    sel: &mut LifeWorkbenchSelection,
    snap: &CharSnapshot,
    data: &GameData,
    spec: &LifeSkillSpec,
    outbound: &mut Vec<ClientMsg>,
) {
    let can_act =
        render_unmatched_profession_cta(ui, state, WireLifeSkillKind::ArtifactCraft, outbound);

    ui.horizontal(|ui| {
        ui.selectable_value(&mut sel.artifact_essence_mode, false, "法器铸炼（24 件战术法器）");
        ui.selectable_value(&mut sel.artifact_essence_mode, true, "灵韵凝炼（可交易凝晶）");
    });
    ui.add_space(4.0);

    if sel.artifact_essence_mode {
        render_essence_mode(ui, state, sel, snap, data, spec, can_act, outbound);
    } else {
        render_artifact_cast_mode(ui, state, sel, snap, data, spec, can_act, outbound);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_artifact_cast_mode(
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
            ui.colored_label(GOLD_HI, "24 件战术法器图谱");
            egui::ScrollArea::vertical().max_height(310.0).show(ui, |ui| {
                for art in &data.artifacts.artifacts {
                    let tag = if art.category == ArtifactCategory::MajorTactic {
                        "大法器"
                    } else {
                        "中小法器"
                    };
                    let lbl = format!(
                        "[{}] {}（{}~{}品）",
                        tag,
                        art.name,
                        art.min_grade.zh_name(),
                        art.max_grade.zh_name()
                    );
                    if ui.selectable_label(sel.artifact_id == art.id, lbl).clicked() {
                        sel.artifact_id = art.id.clone();
                    }
                }
            });
        });

        guofeng_card_frame(BORDER_GOLD).show(&mut cols[1], |ui| {
            let Some(art) = data.artifact(&sel.artifact_id) else {
                ui.label("请选择目标法器");
                return;
            };
            let recipe_id = if art.category == ArtifactCategory::MajorTactic {
                "artifact_major_tactic"
            } else {
                "artifact_minor_tactic"
            };
            let bonus_bps = state.profile.bonus_bps;
            let base_p = preview_artifact_cast(spec, data, &art.id, 0).ok();
            let cur_p = preview_artifact_cast(spec, data, &art.id, bonus_bps).ok();

            ui.colored_label(GOLD_HI, format!("{} · {}", art.name, art.tactic_role));
            ui.colored_label(
                TEXT_SECONDARY,
                format!(
                    "合法品阶：{}品 ~ {}品 | 怒气消耗 {}",
                    art.min_grade.zh_name(),
                    art.max_grade.zh_name(),
                    art.rage_cost
                ),
            );
            if let (Some(bp), Some(cp)) = (base_p, cur_p) {
                ui.colored_label(
                    SAFE_HI,
                    format!(
                        "初始灵韵充能：{} -> {} / {}（PVP 每次消耗 1 点，PVE 免费）",
                        bp.initial_charges, cp.initial_charges, cp.max_charges
                    ),
                );
                let bt = total_grade_weight_bps(bp.weights).max(1) as f32;
                let ct = total_grade_weight_bps(cp.weights).max(1) as f32;
                for (name, bw, cw) in [
                    ("丁品", bp.weights.ding_bps, cp.weights.ding_bps),
                    ("丙品", bp.weights.bing_bps, cp.weights.bing_bps),
                    ("乙品", bp.weights.yi_bps, cp.weights.yi_bps),
                    ("甲品", bp.weights.jia_bps, cp.weights.jia_bps),
                ] {
                    if bw > 0 || cw > 0 {
                        ui.colored_label(
                            JADE_HI,
                            format!(
                                "  • {name}: {:.1}% -> {:.1}%",
                                (bw as f32) * 100.0 / bt,
                                (cw as f32) * 100.0 / ct
                            ),
                        );
                    }
                }
            }

            ui.separator();
            if let Some(recipe) = find_recipe(spec, recipe_id) {
                let mut mats_ok = true;
                for req in &recipe.materials {
                    let have = bag_item_count(snap, &req.item_id);
                    let ok = have >= req.count;
                    if !ok {
                        mats_ok = false;
                    }
                    let name = data
                        .item_def(&req.item_id)
                        .map(|d| d.name.as_str())
                        .unwrap_or(&req.item_id);
                    ui.colored_label(
                        if ok { SAFE_HI } else { PVP_HI },
                        format!("  • {name}: {have} / {}", req.count),
                    );
                }
                let vigor_ok = state.profile.current_vigor >= recipe.vigor_cost;
                let silver_ok = snap.silver >= recipe.silver_cost;
                ui.colored_label(
                    if vigor_ok && silver_ok { TEXT_PRIMARY } else { PVP_HI },
                    format!("消耗：精力 {} | 银两 {}", recipe.vigor_cost, recipe.silver_cost),
                );
                if ui
                    .add_enabled(can_act && mats_ok && vigor_ok && silver_ok, egui::Button::new("铸炼法器"))
                    .clicked()
                {
                    outbound.push(ClientMsg::Life(LifeCommand::ExecuteCraftArtifact {
                        recipe_id: recipe.id.clone(),
                        artifact_id: art.id.clone(),
                    }));
                }
            }
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn render_essence_mode(
    ui: &mut egui::Ui,
    state: &LifeClientState,
    sel: &mut LifeWorkbenchSelection,
    snap: &CharSnapshot,
    data: &GameData,
    spec: &LifeSkillSpec,
    can_act: bool,
    outbound: &mut Vec<ClientMsg>,
) {
    let recipes: Vec<_> = spec
        .recipes
        .iter()
        .filter(|r| {
            r.profession == LifeSkillKind::ArtifactCraft
                && r.action == LifeActionKind::RefineArtifactEssence
        })
        .collect();
    ui.horizontal(|ui| {
        for r in &recipes {
            if ui
                .selectable_label(sel.essence_recipe_id == r.id, format!("{}（{}精力）", r.name, r.vigor_cost))
                .clicked()
            {
                sel.essence_recipe_id = r.id.clone();
            }
        }
    });
    if let Some(recipe) = recipes.iter().find(|r| r.id == sel.essence_recipe_id) {
        let base_extra = preview_essence_extra_proc_bps(spec, 0) as f32 / 100.0;
        let cur_extra = preview_essence_extra_proc_bps(spec, state.profile.bonus_bps) as f32 / 100.0;
        guofeng_card_frame(BORDER_GOLD).show(ui, |ui| {
            ui.colored_label(GOLD_HI, &recipe.name);
            ui.colored_label(
                SAFE_HI,
                format!("额外产出 +1 枚可交易凝晶概率：{base_extra:.1}% -> {cur_extra:.1}%"),
            );
            let mut mats_ok = true;
            for req in &recipe.materials {
                let have = bag_item_count(snap, &req.item_id);
                let ok = have >= req.count;
                if !ok {
                    mats_ok = false;
                }
                let name = data
                    .item_def(&req.item_id)
                    .map(|d| d.name.as_str())
                    .unwrap_or(&req.item_id);
                ui.colored_label(
                    if ok { SAFE_HI } else { PVP_HI },
                    format!("  • {name}: {have} / {}", req.count),
                );
            }
            let vigor_ok = state.profile.current_vigor >= recipe.vigor_cost;
            let silver_ok = snap.silver >= recipe.silver_cost;
            ui.colored_label(TEXT_PRIMARY, format!("消耗：精力 {} | 银两 {}", recipe.vigor_cost, recipe.silver_cost));
            if ui
                .add_enabled(can_act && mats_ok && vigor_ok && silver_ok, egui::Button::new("凝炼灵韵凝晶"))
                .clicked()
            {
                outbound.push(ClientMsg::Life(LifeCommand::ExecuteRefineEssence {
                    recipe_id: recipe.id.clone(),
                }));
            }
        });
    }
}
