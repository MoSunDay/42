//! EquipForge workbench tab (`打造装备·神匠`): 36 appearances across 6 slots,
//! live base vs rank-bonus five-tier probability table, material stock check & Yi/Jia inscription notice.

use game_data::{EquipSlot, GameData};
use shared_proto::{CharSnapshot, ClientMsg, LifeCommand, WireLifeSkillKind};
use xianlife::craft::equip_forge::{
    collect_equip_forge_materials, preview_equip_forge_weights,
    preview_equip_forge_weights_with_floor,
};
use xianlife::spec::{find_recipe, LifeSkillSpec};

use crate::ui::life_state::LifeClientState;
use crate::ui::ui_forge_sacrifice::render_forge_sacrifice_card;
use crate::ui::life_workbench::{
    bag_item_count, render_unmatched_profession_cta, LifeWorkbenchSelection,
};
use crate::ui::ui_theme::{
    guofeng_card_frame, BORDER_GOLD, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

const ALL_SLOTS: [(EquipSlot, &str); 6] = [
    (EquipSlot::Weapon, "武器"),
    (EquipSlot::Helmet, "头盔"),
    (EquipSlot::Armor, "铠甲"),
    (EquipSlot::Necklace, "项链"),
    (EquipSlot::Belt, "腰带"),
    (EquipSlot::Boots, "战靴"),
];

pub fn render_equip_forge_tab(
    ui: &mut egui::Ui,
    state: &mut LifeClientState,
    sel: &mut LifeWorkbenchSelection,
    snap: &CharSnapshot,
    data: &GameData,
    spec: &LifeSkillSpec,
    outbound: &mut Vec<ClientMsg>,
) {
    let can_act =
        render_unmatched_profession_cta(ui, state, WireLifeSkillKind::EquipForge, outbound);

    render_forge_sacrifice_card(ui, snap, data, outbound);
    ui.add_space(4.0);

    ui.horizontal(|ui| {
        ui.label("部位：");
        for (slot, label) in ALL_SLOTS {
            if ui.selectable_label(sel.equip_slot == slot, label).clicked() {
                sel.equip_slot = slot;
                if let Some(first) = data.appearances_for_slot(slot).first() {
                    sel.equip_appearance_id = first.id.clone();
                }
            }
        }
        ui.separator();
        ui.selectable_value(&mut sel.equip_masterwork, false, "常规锻造 (80精力)");
        ui.selectable_value(&mut sel.equip_masterwork, true, "灵材精铸 (120精力)");
    });

    let recipe_id = if sel.equip_masterwork {
        "forge_equip_masterwork"
    } else {
        "forge_equip_standard"
    };
    let appearances = data.appearances_for_slot(sel.equip_slot);
    if !appearances.iter().any(|a| a.id == sel.equip_appearance_id) {
        if let Some(first) = appearances.first() {
            sel.equip_appearance_id = first.id.clone();
        }
    }

    ui.add_space(4.0);
    ui.columns(2, |cols| {
        // Left: 6 styles for selected slot
        guofeng_card_frame(BORDER_GOLD.linear_multiply(0.7)).show(&mut cols[0], |ui| {
            ui.colored_label(GOLD_HI, "可选 3D 外观样式（同品阶基础属性 100% 定值无等级差）");
            for app in &appearances {
                let selected = sel.equip_appearance_id == app.id;
                if ui
                    .selectable_label(selected, format!("{} [{}]", app.name, app.style_tag))
                    .clicked()
                {
                    sel.equip_appearance_id = app.id.clone();
                }
            }
            if let Some(cur) = appearances.iter().find(|a| a.id == sel.equip_appearance_id) {
                ui.separator();
                ui.colored_label(TEXT_SECONDARY, &cur.description);
                ui.colored_label(
                    JADE_HI,
                    "出乙/甲品自动镌刻大师落款铭文，丙/乙/甲可自由上架坊市交易！",
                );
            }
        });

        // Right: Transparent base vs rank-bonus 5-grade comparison + materials + forge button
        guofeng_card_frame(BORDER_GOLD).show(&mut cols[1], |ui| {
            let bonus_bps = state.profile.bonus_bps;
            let floor_grade = snap.forge_sacrifice.guaranteed_min_grade;
            let base_w = preview_equip_forge_weights(spec, recipe_id, 0).ok();
            let cur_w = preview_equip_forge_weights_with_floor(spec, recipe_id, bonus_bps, floor_grade).ok();
            let recipe = find_recipe(spec, recipe_id);

            let floor_label = floor_grade
                .map(|g| format!(" + 祭炼保底≥{}", g.zh_title()))
                .unwrap_or_default();
            ui.colored_label(
                GOLD_HI,
                format!(
                    "五品出货概率透明对照（基准 0% vs 当前榜位 +{:.1}%{floor_label}）",
                    bonus_bps as f32 / 100.0
                ),
            );
            if let (Some(bw), Some(cw)) = (base_w, cur_w) {
                let rows = [
                    ("戊品（绑定）", bw.wu_bps, cw.wu_bps, TEXT_SECONDARY),
                    ("丁品（绑定）", bw.ding_bps, cw.ding_bps, TEXT_PRIMARY),
                    ("丙品（可交易）", bw.bing_bps, cw.bing_bps, JADE_HI),
                    ("乙品（铭文+可交易）", bw.yi_bps, cw.yi_bps, GOLD_HI),
                    ("甲品（铭文+可交易）", bw.jia_bps, cw.jia_bps, SAFE_HI),
                ];
                for (name, b, c, col) in rows {
                    ui.colored_label(
                        col,
                        format!(
                            "  {name}: {:.2}% -> {:.2}%",
                            b as f32 / 100.0,
                            c as f32 / 100.0
                        ),
                    );
                }
                let base_trad = (bw.bing_bps + bw.yi_bps + bw.jia_bps) as f32 / 100.0;
                let cur_trad = (cw.bing_bps + cw.yi_bps + cw.jia_bps) as f32 / 100.0;
                ui.colored_label(
                    SAFE_HI,
                    format!("丙+可交易总率：{base_trad:.2}% -> {cur_trad:.2}%"),
                );
            }

            ui.separator();
            let mut mats_ok = true;
            if let Ok(reqs) = collect_equip_forge_materials(spec, data, recipe_id, &sel.equip_appearance_id)
            {
                ui.label("所需材料：");
                for req in &reqs {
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
            }

            if let Some(r) = recipe {
                let vigor_ok = state.profile.current_vigor >= r.vigor_cost;
                let silver_ok = snap.silver >= r.silver_cost;
                ui.colored_label(
                    if vigor_ok && silver_ok { TEXT_PRIMARY } else { PVP_HI },
                    format!("消耗：精力 {} | 银两 {}", r.vigor_cost, r.silver_cost),
                );
                let enabled = can_act && mats_ok && vigor_ok && silver_ok;
                if ui
                    .add_enabled(enabled, egui::Button::new("立即锻造装备"))
                    .clicked()
                {
                    outbound.push(ClientMsg::Life(LifeCommand::ExecuteForgeEquip {
                        recipe_id: r.id.clone(),
                        appearance_id: sel.equip_appearance_id.clone(),
                    }));
                }
            }
        });
    });
}
