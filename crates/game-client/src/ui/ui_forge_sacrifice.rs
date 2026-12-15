//! Shared pure-Rust `egui 0.36` Equipment Forge Sacrifice (`打造祭炼炉`) panel widget.
//!
//! Mounted in BOTH equipment forging entry points:
//! - Growth Workshop (`ui_growth_tabs.rs::render_forge_tab`)
//! - XianLife Master Forge (`life_workbench/tab_equip_forge.rs::render_equip_forge_tab`)
//!
//! Displays sacrificed `丙 / 乙 / 甲` counts, converted 5-base sacrifice value (`4 甲 = 100` max),
//! active guaranteed minimum grade (`不低于丙 / 不低于乙 / 必出甲`), and 1-click bag sacrifice list.

use game_core::{
    is_equipment_snapshot_sacrifice_eligible, next_sacrifice_threshold_hint,
    sacrifice_value_for_grade, FORGE_SACRIFICE_BING_THRESHOLD, FORGE_SACRIFICE_JIA_THRESHOLD,
    FORGE_SACRIFICE_YI_THRESHOLD,
};
use game_data::{GameData, Grade};

use crate::assets::catalog::AssetCatalog;
use crate::ui::equip_icon_ui::paint_equipment_icon;
use crate::ui::item_icon_cache::ItemIconCache;
use shared_proto::{CharSnapshot, ClientMsg, EquipSnapshot, ForgeSacrificeSnapshot};

use crate::ui::ui_theme::{
    grade_color, guofeng_card_frame, render_stat_bar, render_tiangan_seal, BORDER_GOLD, EMBER_HI,
    GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

/// Pure helper collecting eligible bag equipment sorted by grade (`丙 -> 乙 -> 甲`) then `item_id`.
pub fn collect_sacrifice_eligible_equips(snap: &CharSnapshot) -> Vec<&EquipSnapshot> {
    let mut items: Vec<&EquipSnapshot> = snap
        .equipment
        .iter()
        .filter(|eq| is_equipment_snapshot_sacrifice_eligible(eq))
        .collect();
    items.sort_by_key(|eq| (eq.grade.rank_index(), eq.item_id));
    items
}

/// Pure helper formatting the compact sacrificed tier counts banner (`丙 ×a ｜ 乙 ×b ｜ 甲 ×c`).
pub fn format_sacrifice_counts_line(pool: &ForgeSacrificeSnapshot) -> String {
    format!(
        "已祭炼：丙 ×{}  ｜  乙 ×{}  ｜  甲 ×{}",
        pool.bing_count, pool.yi_count, pool.jia_count
    )
}

/// Pure helper formatting the active floor badge text.
pub fn format_sacrifice_floor_badge(pool: &ForgeSacrificeSnapshot) -> String {
    match pool.guaranteed_min_grade {
        Some(Grade::Jia) => "保底：甲品【满值必出】".to_string(),
        Some(g) => format!("保底：不低于{}", g.zh_title()),
        None => "当前无祭炼保底".to_string(),
    }
}

/// Render the unified 「打造祭炼炉」 card and append `SacrificeEquipmentForForge` commands on click.
pub fn render_forge_sacrifice_card(
    ui: &mut egui::Ui,
    snap: &CharSnapshot,
    data: &GameData,
    outbound: &mut Vec<ClientMsg>,
) {
    render_forge_sacrifice_card_with_icons(ui, snap, data, None, None, outbound);
}

pub fn render_forge_sacrifice_card_with_icons(
    ui: &mut egui::Ui,
    snap: &CharSnapshot,
    data: &GameData,
    catalog: Option<&AssetCatalog>,
    mut icon_cache: Option<&mut ItemIconCache>,
    outbound: &mut Vec<ClientMsg>,
) {
    let pool = &snap.forge_sacrifice;
    let is_full = pool.sacrifice_value >= pool.max_value.max(1);
    let border = match pool.guaranteed_min_grade {
        Some(Grade::Jia) => EMBER_HI,
        Some(Grade::Yi) => BORDER_GOLD,
        Some(Grade::Bing) => JADE_HI,
        _ => BORDER_GOLD.linear_multiply(0.6),
    };

    guofeng_card_frame(border).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                GOLD_HI,
                egui::RichText::new("打造祭炼炉（投入丙/乙/甲装备保底打造品阶）").strong(),
            );
            let floor_color = match pool.guaranteed_min_grade {
                Some(g) => grade_color(g),
                None => TEXT_SECONDARY,
            };
            ui.colored_label(
                floor_color,
                egui::RichText::new(format!("[{}]", format_sacrifice_floor_badge(pool))).strong(),
            );
        });

        // Explicit Bing / Yi / Jia counters
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(TEXT_SECONDARY, "已祭炼明细：");
            render_tiangan_seal(ui, Grade::Bing);
            ui.colored_label(
                grade_color(Grade::Bing),
                egui::RichText::new(format!("丙 ×{}", pool.bing_count)).strong(),
            );
            ui.label("｜");
            render_tiangan_seal(ui, Grade::Yi);
            ui.colored_label(
                grade_color(Grade::Yi),
                egui::RichText::new(format!("乙 ×{}", pool.yi_count)).strong(),
            );
            ui.label("｜");
            render_tiangan_seal(ui, Grade::Jia);
            ui.colored_label(
                grade_color(Grade::Jia),
                egui::RichText::new(format!("甲 ×{}", pool.jia_count)).strong(),
            );
        });

        // Converted sacrifice gauge (4 甲 = 100 max)
        let gauge_max = pool.max_value.max(1);
        let gauge_col = if is_full {
            EMBER_HI
        } else if pool.sacrifice_value >= FORGE_SACRIFICE_YI_THRESHOLD {
            BORDER_GOLD
        } else if pool.sacrifice_value >= FORGE_SACRIFICE_BING_THRESHOLD {
            JADE_HI
        } else {
            TEXT_SECONDARY
        };
        ui.horizontal_wrapped(|ui| {
            render_stat_bar(
                ui,
                "祭炼值",
                pool.sacrifice_value,
                gauge_max,
                gauge_col,
                190.0,
            );
            ui.colored_label(
                TEXT_SECONDARY,
                format!(
                    "折算：1丙=1 · 5丙=1乙(5) · 5乙=1甲(25) · 4甲={}满值",
                    FORGE_SACRIFICE_JIA_THRESHOLD
                ),
            );
        });

        ui.colored_label(
            if is_full { SAFE_HI } else { JADE_HI },
            next_sacrifice_threshold_hint(pool),
        );

        ui.separator();
        let eligible = collect_sacrifice_eligible_equips(snap);
        if eligible.is_empty() {
            ui.colored_label(
                TEXT_SECONDARY,
                "背包暂无可祭炼装备（仅未穿戴、未燃烧、未激活潜能的已鉴定丙/乙/甲品装备可投入祭炼）。",
            );
        } else {
            ui.colored_label(
                TEXT_PRIMARY,
                format!(
                    "背包可祭炼装备（共 {} 件，投入后消耗装备并累积至下次打造生效）：",
                    eligible.len()
                ),
            );
            egui::ScrollArea::vertical()
                .id_salt("forge_sacrifice_bag_scroll")
                .max_height(110.0)
                .show(ui, |ui| {
                    for eq in eligible {
                        let add_val = sacrifice_value_for_grade(eq.grade).unwrap_or(0);
                        let slot_name = data
                            .equip_slot_spec(eq.slot)
                            .map(|s| s.name.as_str())
                            .unwrap_or("装备");
                        ui.horizontal(|ui| {
                            if !eq.appearance_id.is_empty() {
                                paint_equipment_icon(ui, icon_cache.as_deref_mut(), catalog, &eq.appearance_id, eq.grade, eq.burn_active, !eq.tradable, 24.0);
                            }
                            render_tiangan_seal(ui, eq.grade);
                            ui.colored_label(
                                grade_color(eq.grade),
                                format!("[{slot_name}] {} (+{add_val} 祭炼值)", eq.name),
                            );
                            let btn_text = if is_full {
                                "已满值"
                            } else {
                                "投入祭炼"
                            };
                            let btn = ui.add_enabled(
                                !is_full,
                                egui::Button::new(
                                    egui::RichText::new(btn_text)
                                        .size(11.0)
                                        .color(if is_full { PVP_HI } else { GOLD_HI }),
                                ),
                            );
                            if btn.clicked() {
                                outbound.push(ClientMsg::SacrificeEquipmentForForge {
                                    item_id: eq.item_id,
                                });
                            }
                        });
                    }
                });
        }
    });
}
