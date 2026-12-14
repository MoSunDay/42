//! Pure-Rust `egui 0.36` Shenwu-style Character Attributes Window (`人物属性`, Shortcut: `Alt+W`)
//! and Shenwu Hotkey Cheatsheet Popover.

use game_data::ClassId;

use crate::assets::catalog::AssetCatalog;
use crate::ui::item_icon_cache::ItemIconCache;
use crate::ui::ui_skin::{
    paint_inline_emblem, paint_skinned_divider, show_skinned_panel, skinned_button, UiSkinCache,
};
use crate::ui::ui_theme::{
    paint_tex_tile, render_stat_bar, BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI, GOLD_HI, JADE_HI,
    SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::ui_world_hud::{calc_combat_power, class_zh_name, WorldHudAction, WorldHudContext};

/// Render the centered `人物属性 (Alt+W)` modal displaying full-body 3D preview & all 11 combat stats.
pub fn show_char_stats_window(
    ctx: &egui::Context,
    open: &mut bool,
    wctx: &WorldHudContext<'_>,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    icon_cache: Option<&mut ItemIconCache>,
    actions: &mut Vec<WorldHudAction>,
) {
    if !*open {
        return;
    }
    let snap = wctx.char_snap;
    let s = &snap.stats;
    let sect_lbl = if snap.sect_chosen {
        class_zh_name(snap.class_id)
    } else {
        "散修（未拜师）"
    };
    let equipped_cnt = snap.equipment.iter().filter(|e| e.equipped).count();
    let artifact_cnt = snap.artifacts.iter().filter(|a| a.equipped_slot.is_some()).count();

    let mut close_clicked = false;
    egui::Area::new(egui::Id::new("xm_rust_char_stats_modal"))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            show_skinned_panel(
                ui,
                skin,
                catalog,
                "ui_login_card_frame",
                egui::Margin::symmetric(16, 14),
                |ui, skin| {
                    ui.set_width(572.0);
                    ui.horizontal(|ui| {
                        paint_inline_emblem(ui, skin, catalog, "ui_emblem_sword_crest", 17.0);
                        ui.label(
                            egui::RichText::new("仙盟斩道 · 人物属性（Alt+W）")
                                .size(14.5)
                                .strong()
                                .color(GOLD_HI),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if skinned_button(
                                ui,
                                skin,
                                catalog,
                                "ui_btn_jade_9slice",
                                None,
                                None,
                                "关闭",
                                egui::vec2(58.0, 24.0),
                                TEXT_PRIMARY,
                                11.0,
                                true,
                            )
                            .clicked()
                            {
                                close_clicked = true;
                            }
                        });
                    });
                    ui.add_space(4.0);
                    paint_skinned_divider(ui, skin, catalog, 572.0);
                    ui.add_space(6.0);

                    ui.horizontal_top(|ui| {
                        // Left: 3D Full-Body Hero Paperdoll + Identity Card
                        egui::Frame::new()
                            .fill(BG_INSET)
                            .stroke(egui::Stroke::new(1.0, BORDER_GOLD.linear_multiply(0.7)))
                            .corner_radius(egui::CornerRadius::same(6))
                            .inner_margin(egui::Margin::same(8))
                            .show(ui, |ui| {
                                ui.set_width(146.0);
                                ui.vertical_centered(|ui| {
                                    let preview_sz = egui::vec2(132.0, 174.0);
                                    let (rect, _) = ui.allocate_exact_size(preview_sz, egui::Sense::hover());
                                    let tid = match (icon_cache, catalog) {
                                        (Some(c), Some(cat)) => c.ensure_hero_fullbody(ui.ctx(), cat, snap, 180, 236),
                                        _ => None,
                                    };
                                    paint_tex_tile(ui.painter(), rect, tid, BG_CARD, BORDER_GOLD, 5.0, &snap.name, 14.0, GOLD_HI);
                                    ui.add_space(5.0);
                                    ui.label(egui::RichText::new(&snap.name).size(13.5).strong().color(GOLD_HI));
                                    ui.label(egui::RichText::new(sect_lbl).size(11.0).color(JADE_HI));
                                    if let Some(ref g) = snap.guild_name {
                                        ui.label(egui::RichText::new(format!("帮派 · {g}")).size(10.5).color(SAFE_HI));
                                    }
                                    ui.add_space(3.0);
                                    ui.label(
                                        egui::RichText::new(format!("综合战力 {}", calc_combat_power(snap)))
                                            .size(12.0)
                                            .strong()
                                            .color(EMBER_HI),
                                    );
                                    let (tx, ty) = wctx.player_tile;
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{} ({}, {})",
                                            wctx.active_map_id,
                                            tx.round() as i32,
                                            ty.round() as i32
                                        ))
                                        .size(10.0)
                                        .color(TEXT_SECONDARY),
                                    );
                                });
                            });

                        ui.add_space(10.0);

                        // Right: Vitals + Complete 11-Stat Combat Grid + Assets + Quick Jumps
                        ui.vertical(|ui| {
                            ui.set_width(396.0);
                            render_stat_bar(
                                ui,
                                "气血",
                                s.hp,
                                s.hp.max(1),
                                egui::Color32::from_rgb(198, 52, 62),
                                390.0,
                            );
                            ui.add_space(3.0);
                            render_stat_bar(
                                ui,
                                "法力",
                                s.mp,
                                s.mp.max(1),
                                egui::Color32::from_rgb(44, 118, 212),
                                390.0,
                            );
                            ui.add_space(8.0);

                            egui::Frame::new()
                                .fill(BG_CARD)
                                .stroke(egui::Stroke::new(0.8, BORDER_SUBTLE))
                                .corner_radius(egui::CornerRadius::same(6))
                                .inner_margin(egui::Margin::symmetric(10, 8))
                                .show(ui, |ui| {
                                    ui.label(egui::RichText::new("战斗属性面板（固定资质 100 · 无等级膨胀）").size(11.0).color(GOLD_HI));
                                    ui.add_space(4.0);
                                    let rows: [(&str, String, &str, String); 5] = [
                                        ("物理攻击", s.patk.to_string(), "物理防御", s.pdef.to_string()),
                                        ("法术攻击", s.matk.to_string(), "法术防御", s.mdef.to_string()),
                                        ("出手速度", s.spd.to_string(), "暴击几率", format!("{}%", s.crit_pct)),
                                        ("封印命中", format!("{}%", s.seal_hit_pct), "封印抗性", format!("{}%", s.seal_resist_pct)),
                                        ("治疗加成", format!("{}%", s.heal_pct), "已穿装备", format!("{equipped_cnt}/6 件")),
                                    ];
                                    egui::Grid::new("xm_char_stats_grid")
                                        .num_columns(4)
                                        .spacing([12.0, 5.0])
                                        .show(ui, |ui| {
                                            for (k1, v1, k2, v2) in rows {
                                                ui.label(egui::RichText::new(k1).size(11.0).color(TEXT_SECONDARY));
                                                ui.label(egui::RichText::new(v1).size(11.5).strong().color(TEXT_PRIMARY));
                                                ui.label(egui::RichText::new(k2).size(11.0).color(TEXT_SECONDARY));
                                                ui.label(egui::RichText::new(v2).size(11.5).strong().color(TEXT_PRIMARY));
                                                ui.end_row();
                                            }
                                        });
                                });

                            ui.add_space(6.0);
                            egui::Frame::new()
                                .fill(BG_CARD)
                                .stroke(egui::Stroke::new(0.8, BORDER_SUBTLE))
                                .corner_radius(egui::CornerRadius::same(6))
                                .inner_margin(egui::Margin::symmetric(10, 7))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "携宠 {}/20 · 法器 {}/10 · 技能 {} · 天赋点 {}",
                                            snap.pets.len(),
                                            artifact_cnt,
                                            snap.unlocked_skills.len(),
                                            snap.skill_points_total
                                        ))
                                        .size(11.0)
                                        .color(JADE_HI),
                                    );
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "银两 {} · 定灵玉 {} · 续燃灵药 {} · 化灵丹 {}",
                                            snap.silver,
                                            snap.spirit_anchor_jades,
                                            snap.burn_renewal_elixirs,
                                            snap.pet_upgrade_pills
                                        ))
                                        .size(10.5)
                                        .color(GOLD_HI),
                                    );
                                });

                            ui.add_space(7.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                for (lbl, col, act) in [
                                    ("行囊装备 E", GOLD_HI, WorldHudAction::OpenBagTab("bag")),
                                    ("召唤兽 R", JADE_HI, WorldHudAction::TogglePets),
                                    ("装备养成 G", TEXT_PRIMARY, WorldHudAction::ToggleGrowth),
                                    ("组队阵法 T", SAFE_HI, WorldHudAction::ToggleParty),
                                ] {
                                    if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, lbl, egui::vec2(88.0, 26.0), col, 10.5, true).clicked() {
                                        actions.push(act);
                                    }
                                }
                            });
                        });
                    });
                },
            );
        });
    if close_clicked {
        *open = false;
    }
}

/// Compact Shenwu shortcut reference modal toggled by `Alt+H` or the dock `键位` button.
pub fn show_hotkey_help_window(
    ctx: &egui::Context,
    open: &mut bool,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
) {
    if !*open {
        return;
    }
    let mut close_clicked = false;
    egui::Area::new(egui::Id::new("xm_rust_hotkey_help_modal"))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            show_skinned_panel(
                ui,
                skin,
                catalog,
                "ui_login_card_frame",
                egui::Margin::symmetric(16, 12),
                |ui, skin| {
                    ui.set_width(470.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("神武风格快捷键一览").size(14.0).strong().color(GOLD_HI));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "关闭", egui::vec2(54.0, 22.0), TEXT_PRIMARY, 10.5, true).clicked() {
                                close_clicked = true;
                            }
                        });
                    });
                    ui.separator();
                    let world_keys: [(&str, &str, &str, &str); 9] = [
                        ("Alt + E", "行囊与穿戴装备", "Alt + W", "人物属性"),
                        ("Alt + R", "宠物 / 召唤兽", "Alt + T", "组队与阵法"),
                        ("Alt + B / F", "帮派 / 仙盟社交", "Alt + Q", "活动与图鉴"),
                        ("Alt + G", "装备养成 / 打造", "Alt + C", "门派天赋技能"),
                        ("Alt + D", "法器 / 充能", "Alt + X", "全品类交易行"),
                        ("Alt + P", "仙府仓库", "Tab / Alt + M", "世界地图传送"),
                        ("Alt + A", "道法切磋战斗", "Alt + S", "系统设置"),
                        ("Alt + H", "快捷键一览", "Esc", "关闭顶层窗口"),
                        ("F1~F5 / Alt+1~5", "切换 1~5 号多开窗口", "Alt + N", "新建多开窗口（最多5开）"),
                    ];
                    ui.label(egui::RichText::new("大世界快捷键").size(11.5).strong().color(JADE_HI));
                    egui::Grid::new("xm_hk_world_grid").num_columns(4).spacing([10.0, 4.0]).show(ui, |ui| {
                        for (k1, d1, k2, d2) in world_keys {
                            ui.colored_label(GOLD_HI, k1);
                            ui.label(d1);
                            ui.colored_label(GOLD_HI, k2);
                            ui.label(d2);
                            ui.end_row();
                        }
                    });
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("战斗快捷键").size(11.5).strong().color(EMBER_HI));
                    let battle_keys: [(&str, &str, &str, &str); 5] = [
                        ("Alt + W / Q", "法术列表", "Alt + A", "普通攻击(选目标)"),
                        ("Alt + E", "战备药品", "Alt + R", "召唤灵兽"),
                        ("Alt + F", "战术法器", "Alt + D / T", "防御 / 保护"),
                        ("Alt + Z", "切换自动战斗", "Alt + S", "系统设置"),
                        ("Alt + H", "快捷键一览", "右键 / Esc", "取消目标 / 关闭弹窗"),
                    ];
                    egui::Grid::new("xm_hk_battle_grid").num_columns(4).spacing([10.0, 4.0]).show(ui, |ui| {
                        for (k1, d1, k2, d2) in battle_keys {
                            ui.colored_label(GOLD_HI, k1);
                            ui.label(d1);
                            ui.colored_label(GOLD_HI, k2);
                            ui.label(d2);
                            ui.end_row();
                        }
                    });
                },
            );
        });
    if close_clicked {
        *open = false;
    }
}

/// Pure helper returning a short class badge for portrait frames.
pub const fn class_short_badge(id: ClassId) -> &'static str {
    match id {
        ClassId::Lingxu => "封",
        ClassId::Tianjian => "剑",
        ClassId::Xuanlei => "雷",
        ClassId::Jishi => "医",
    }
}
