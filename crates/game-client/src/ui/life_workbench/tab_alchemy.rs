//! Alchemy workbench tab (`炼丹·丹师`): Combat Medicine Furnace vs Growth Elixir Furnace,
//! live transparent double-yield / grade-upgrade / material-refund preview via `xianlife`.

use game_data::GameData;
use shared_proto::{CharSnapshot, ClientMsg, LifeCommand, WireLifeSkillKind};
use xianlife::craft::alchemy::preview_alchemy_rates;
use xianlife::ports::{LifeActionKind, LifeSkillKind};
use xianlife::spec::LifeSkillSpec;

use crate::ui::life_state::LifeClientState;
use crate::ui::life_workbench::{
    bag_item_count, render_unmatched_profession_cta, LifeWorkbenchSelection,
};
use crate::ui::ui_theme::{
    guofeng_card_frame, BORDER_GOLD, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

pub fn render_alchemy_tab(
    ui: &mut egui::Ui,
    state: &mut LifeClientState,
    sel: &mut LifeWorkbenchSelection,
    snap: &CharSnapshot,
    data: &GameData,
    spec: &LifeSkillSpec,
    outbound: &mut Vec<ClientMsg>,
) {
    let can_act = render_unmatched_profession_cta(ui, state, WireLifeSkillKind::Alchemy, outbound);

    ui.horizontal(|ui| {
        ui.selectable_value(&mut sel.alchemy_combat_only, true, "战斗丹炉（可触发丹成双珠）");
        ui.selectable_value(&mut sel.alchemy_combat_only, false, "养成灵药炉（返材保底禁翻倍）");
    });

    let recipes: Vec<_> = spec
        .recipes
        .iter()
        .filter(|r| {
            r.profession == LifeSkillKind::Alchemy
                && r.action == LifeActionKind::BrewMedicine
                && r.allow_double_yield == sel.alchemy_combat_only
        })
        .collect();
    if !recipes.iter().any(|r| r.id == sel.alchemy_recipe_id) {
        if let Some(first) = recipes.first() {
            sel.alchemy_recipe_id = first.id.clone();
        }
    }

    ui.add_space(4.0);
    ui.columns(2, |cols| {
        guofeng_card_frame(BORDER_GOLD.linear_multiply(0.7)).show(&mut cols[0], |ui| {
            ui.colored_label(GOLD_HI, "丹方名录");
            for r in &recipes {
                let selected = sel.alchemy_recipe_id == r.id;
                if ui
                    .selectable_label(selected, format!("{}（{}精力 / {}银）", r.name, r.vigor_cost, r.silver_cost))
                    .clicked()
                {
                    sel.alchemy_recipe_id = r.id.clone();
                }
            }
        });

        guofeng_card_frame(BORDER_GOLD).show(&mut cols[1], |ui| {
            let Some(recipe) = recipes.iter().find(|r| r.id == sel.alchemy_recipe_id) else {
                ui.label("请选择丹方");
                return;
            };
            let bonus_bps = state.profile.bonus_bps;
            let base_p = preview_alchemy_rates(spec, &recipe.id, 0).ok();
            let cur_p = preview_alchemy_rates(spec, &recipe.id, bonus_bps).ok();

            ui.colored_label(
                GOLD_HI,
                format!(
                    "{} · 概率透明对照（基准 0% vs 榜位 +{:.1}%）",
                    recipe.name,
                    bonus_bps as f32 / 100.0
                ),
            );
            if let (Some(bp), Some(cp)) = (base_p, cur_p) {
                if cp.is_combat_medicine {
                    ui.colored_label(
                        SAFE_HI,
                        format!(
                            "• 丹成双珠（额外 +1 颗）：{:.1}% -> {:.1}%",
                            bp.double_yield_chance_bps as f32 / 100.0,
                            cp.double_yield_chance_bps as f32 / 100.0
                        ),
                    );
                    if cp.grade_upgrade_chance_bps > 0 {
                        ui.colored_label(
                            GOLD_HI,
                            format!(
                                "• 灵炉升品（丙→乙阶）：{:.1}% -> {:.1}%",
                                bp.grade_upgrade_chance_bps as f32 / 100.0,
                                cp.grade_upgrade_chance_bps as f32 / 100.0
                            ),
                        );
                    }
                } else {
                    ui.colored_label(TEXT_SECONDARY, "• 养成灵药严守反通胀红线：单次固定产出 1 颗，绝不翻倍。");
                    ui.colored_label(
                        JADE_HI,
                        format!(
                            "• 辅材返还概率：{:.1}% -> {:.1}%",
                            bp.material_refund_chance_bps as f32 / 100.0,
                            cp.material_refund_chance_bps as f32 / 100.0
                        ),
                    );
                    ui.colored_label(
                        SAFE_HI,
                        format!(
                            "• 额外附赠 1 颗绑定洗髓丹：{:.1}% -> {:.1}%",
                            bp.bound_wash_bonus_chance_bps as f32 / 100.0,
                            cp.bound_wash_bonus_chance_bps as f32 / 100.0
                        ),
                    );
                }
            }

            ui.separator();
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
            let enabled = can_act && mats_ok && vigor_ok && silver_ok;
            if ui
                .add_enabled(enabled, egui::Button::new("开炉炼丹"))
                .clicked()
            {
                outbound.push(ClientMsg::Life(LifeCommand::ExecuteBrewMedicine {
                    recipe_id: recipe.id.clone(),
                }));
            }
        });
    });
}
