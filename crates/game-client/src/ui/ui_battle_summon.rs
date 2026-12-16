//! 20x Guofeng 2-Column In-Battle Summon Pet Dialog (up to 20 carried, max 5 summoned)
//! and Top-Left Compact Hero + Active Pet Status Dual Cards for Pure-Rust `egui 0.36`.

use game_data::{Grade, PetSkillTier};
use shared_proto::{CharSnapshot, UnitRef};

use crate::assets::catalog::AssetCatalog;
use crate::battle_scene::{BattleClientState, PetSummonButtonView};
use crate::rendering::portrait_studio::PortraitTheme;
use crate::ui::item_icon_cache::ItemIconCache;
use crate::ui::pet_charts::{
    normalize_pet_six_stats, paint_pet_six_axis_radar, speed_tuning_verdict, PetRadarSeries,
};
use crate::ui::pet_ui::skill_matrix::paint_pet_skill_badge_tile;
use crate::ui::typography::{rich_caption, rich_numeric_in};
use crate::ui::ui_pet_subtabs::{role_cn, skill_tier_color};
use crate::ui::ui_portrait_frame::{paint_guofeng_portrait_frame, PortraitFrameShape, PortraitFrameSpec};
use crate::ui::ui_theme::{
    grade_color, render_stat_bar, BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI,
    GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_SECONDARY,
};

pub fn self_pet_ref(state: &BattleClientState) -> Option<UnitRef> {
    if state.self_unit_ref.slot < 5 {
        Some(UnitRef {
            side: state.self_unit_ref.side,
            slot: state.self_unit_ref.slot + 5,
        })
    } else {
        None
    }
}

/// Backwards-compatible wrapper delegating to the 20x Guofeng In-Battle Summon Dialog.
pub fn render_shenwu_battle_summon_dialog<F>(
    ui: &mut egui::Ui,
    battle: &BattleClientState,
    selected_summon_slot: &mut Option<u8>,
    pets: &[PetSummonButtonView],
    icon_lookup: &mut F,
) -> Option<u8>
where
    F: FnMut(&str, Grade, u32) -> Option<egui::TextureId> + ?Sized,
{
    render_shenwu_battle_summon_dialog_20x(ui, battle, selected_summon_slot, pets, None, None, icon_lookup)
}

/// 20x Guofeng 2-Column In-Battle Summon Dialog:
/// Left carved-medallion roster + Right compact 6-axis Bagua radar, speed-tuning badge & SDF skill badges.
#[allow(clippy::too_many_arguments)]
pub fn render_shenwu_battle_summon_dialog_20x<F>(
    ui: &mut egui::Ui,
    battle: &BattleClientState,
    selected_summon_slot: &mut Option<u8>,
    pets: &[PetSummonButtonView],
    catalog: Option<&AssetCatalog>,
    mut icon_cache: Option<&mut ItemIconCache>,
    icon_lookup: &mut F,
) -> Option<u8>
where
    F: FnMut(&str, Grade, u32) -> Option<egui::TextureId> + ?Sized,
{
    let sum_used = battle.self_unit().map(|u| u.summons_used).unwrap_or(0);
    let max_summons = battle.data.pets.max_battle_summons;
    let max_carry = battle.data.pets.max_loadout_slots;

    ui.horizontal(|ui| {
        ui.label(rich_caption(format!("随身携带 {}/{max_carry} 只 · 单击预览 / 双击秒召", pets.len())).size(10.2));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(rich_numeric_in(
                ui.ctx(),
                format!("已召 {sum_used}/{max_summons}"),
                10.5,
                if sum_used >= max_summons { PVP_HI } else { SAFE_HI },
            ));
            // Summon quota jade beads
            for i in (0..max_summons).rev() {
                let remaining = i >= sum_used;
                let (br, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                let col = if remaining { JADE_HI } else { BORDER_SUBTLE };
                ui.painter().circle_filled(br.center(), 3.2, col);
            }
        });
    });
    ui.separator();

    if pets.is_empty() {
        ui.colored_label(TEXT_SECONDARY, "未携带可出战召唤兽");
        return None;
    }

    let sel_slot = (*selected_summon_slot)
        .filter(|s| pets.iter().any(|p| p.loadout_slot == *s))
        .unwrap_or_else(|| pets.iter().find(|p| p.enabled).unwrap_or(&pets[0]).loadout_slot);
    *selected_summon_slot = Some(sel_slot);

    let mut summon_slot: Option<u8> = None;

    ui.horizontal_top(|ui| {
        egui::ScrollArea::vertical()
            .id_salt("mh_bsum_list")
            .max_height(266.0)
            .show(ui, |ui| {
                ui.set_width(214.0);
                for p in pets {
                    let is_sel = p.loadout_slot == sel_slot;
                    let fill = if is_sel { egui::Color32::from_rgb(54, 42, 20) } else { BG_CARD };
                    let border = if is_sel { BORDER_GOLD } else if p.burn_active { EMBER_HI } else { BORDER_SUBTLE };
                    let resp = egui::Frame::new()
                        .fill(fill)
                        .stroke(egui::Stroke::new(if is_sel { 1.4 } else { 0.9 }, border))
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::symmetric(6, 4))
                        .show(ui, |ui| {
                            ui.set_width(196.0);
                            ui.horizontal(|ui| {
                                let tid = match (icon_cache.as_deref_mut(), catalog) {
                                    (Some(c), Some(cat)) => c.ensure_pet_portrait(ui.ctx(), cat, &p.asset_id, p.grade, 64),
                                    _ => icon_lookup(&p.asset_id, p.grade, 48),
                                };
                                paint_guofeng_portrait_frame(
                                    ui,
                                    tid,
                                    PortraitFrameSpec {
                                        size: 32.0,
                                        shape: PortraitFrameShape::CircularMedallion,
                                        theme: PortraitTheme::SpiritPet(p.grade),
                                        grade: Some(p.grade),
                                        badge: None,
                                        fallback_glyph: "宠",
                                        burn_active: p.burn_active,
                                        clickable: false,
                                    },
                                );
                                ui.vertical(|ui| {
                                    let fire = if p.burn_active { " [燃]" } else { "" };
                                    ui.colored_label(grade_color(p.grade), format!("{}{fire}", p.name));
                                    ui.label(rich_numeric_in(
                                        ui.ctx(),
                                        format!("{} · 速{} · {}技", p.grade.zh_title(), p.spd, p.skills.len()),
                                        9.5,
                                        TEXT_SECONDARY,
                                    ));
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let (tag, col) = if p.is_active {
                                        ("出战中", GOLD_HI)
                                    } else if p.enabled {
                                        ("待命", SAFE_HI)
                                    } else {
                                        ("不可召", TEXT_SECONDARY)
                                    };
                                    ui.colored_label(col, tag);
                                });
                            });
                        })
                        .response
                        .interact(egui::Sense::click());
                    if resp.clicked() {
                        *selected_summon_slot = Some(p.loadout_slot);
                    }
                    if resp.double_clicked() && p.enabled {
                        summon_slot = Some(p.loadout_slot);
                    }
                    ui.add_space(3.0);
                }
            });

        ui.add_space(6.0);

        if let Some(cur) = pets.iter().find(|p| p.loadout_slot == sel_slot) {
            let hero_spd = 420u32;
            let spd_diff = cur.spd as i32 - hero_spd as i32;
            let (spd_tag, spd_col) = speed_tuning_verdict(spd_diff);

            egui::Frame::new()
                .fill(BG_INSET)
                .stroke(egui::Stroke::new(1.05, BORDER_GOLD))
                .corner_radius(7.0)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(232.0);
                    ui.set_min_height(262.0);
                    ui.horizontal(|ui| {
                        let tid = match (icon_cache.as_deref_mut(), catalog) {
                            (Some(c), Some(cat)) => c.ensure_pet_portrait(ui.ctx(), cat, &cur.asset_id, cur.grade, 96),
                            _ => icon_lookup(&cur.asset_id, cur.grade, 64),
                        };
                        paint_guofeng_portrait_frame(
                            ui,
                            tid,
                            PortraitFrameSpec {
                                size: 48.0,
                                shape: PortraitFrameShape::OctagonJade,
                                theme: PortraitTheme::SpiritPet(cur.grade),
                                grade: Some(cur.grade),
                                badge: Some(cur.grade.zh_name()),
                                fallback_glyph: "灵",
                                burn_active: cur.burn_active,
                                clickable: false,
                            },
                        );
                        ui.vertical(|ui| {
                            ui.colored_label(grade_color(cur.grade), egui::RichText::new(&cur.name).strong());
                            ui.label(rich_caption(format!("{} · 资{}", role_cn(cur.role), cur.aptitude)).size(9.8));
                            ui.label(egui::RichText::new(format!("{spd_tag}（速 {}）", cur.spd)).size(9.8).color(spd_col));
                            if cur.burn_active {
                                ui.colored_label(EMBER_HI, "[燃魂 +10%]");
                            }
                        });
                    });

                    ui.add_space(4.0);
                    // Compact 6-Axis Bagua Radar + Key Stat Summary
                    ui.horizontal(|ui| {
                        let raw = [
                            cur.hp,
                            cur.patk,
                            cur.matk,
                            (cur.hp / 5).max(160),
                            (cur.hp / 5).max(160),
                            cur.spd,
                        ];
                        let ser = PetRadarSeries {
                            label: &cur.name,
                            norm: normalize_pet_six_stats(raw),
                            raw: Some(raw),
                            accent: grade_color(cur.grade),
                        };
                        paint_pet_six_axis_radar(ui, egui::vec2(104.0, 92.0), &ser, None, cur.burn_active, true);
                        ui.vertical(|ui| {
                            ui.label(rich_numeric_in(ui.ctx(), format!("气血 {}", cur.hp), 10.2, SAFE_HI));
                            ui.label(rich_numeric_in(ui.ctx(), format!("物攻 {}", cur.patk), 10.2, GOLD_HI));
                            ui.label(rich_numeric_in(ui.ctx(), format!("法攻 {}", cur.matk), 10.2, egui::Color32::from_rgb(196, 148, 252)));
                            ui.label(rich_numeric_in(ui.ctx(), format!("速度 {}", cur.spd), 10.2, spd_col));
                        });
                    });

                    ui.separator();
                    // High-Precision SDF Pet Skill Badges Strip
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                        for sid in &cur.skills {
                            let (name, tier, desc) = resolve_pet_skill_badge(battle, sid);
                            let stid = icon_cache
                                .as_deref_mut()
                                .and_then(|c| c.ensure_pet_skill_icon(ui.ctx(), sid, 48));
                            let (ir, resp) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
                            paint_pet_skill_badge_tile(
                                ui.painter(),
                                ir,
                                stid,
                                tier,
                                &name.chars().next().unwrap_or('技').to_string(),
                            );
                            resp.on_hover_text(format!("【{name}】\n{desc}"));
                        }
                    });

                    ui.add_space(7.0);
                    let btn_lbl = if cur.is_active {
                        "当前已在场出战".to_string()
                    } else if !cur.enabled {
                        cur.disabled_reason
                            .clone()
                            .unwrap_or_else(|| format!("单场已召满 {max_summons} 只"))
                    } else {
                        format!("确认召唤出战 ({sum_used}/{max_summons})")
                    };
                    if ui
                        .add_enabled(cur.enabled, egui::Button::new(btn_lbl).min_size(egui::vec2(216.0, 27.0)))
                        .clicked()
                    {
                        summon_slot = Some(cur.loadout_slot);
                    }
                });
        }
    });

    summon_slot
}

fn resolve_pet_skill_badge<'a>(battle: &'a BattleClientState, skill_id: &'a str) -> (&'a str, PetSkillTier, &'a str) {
    if let Some(entry) = battle.data.pet_skills.find_skill(skill_id) {
        return (entry.name, entry.tier, entry.description);
    }
    (skill_id, PetSkillTier::Low, "灵兽技能")
}

/// Top-Left Hero Portrait + HP/MP/Rage + Active Front-Row Pet Status Card (matches World HUD top-left).
pub fn render_top_left_battle_hero_card_simple(ctx: &egui::Context, battle: &BattleClientState, hint: &str) {
    render_top_left_battle_hero_card(ctx, battle, hint, None, None, None);
}

/// Top-Left Hero Portrait + HP/MP/Rage + Active Front-Row Pet Status Card (matches World HUD top-left).
pub fn render_top_left_battle_hero_card(
    ctx: &egui::Context,
    battle: &BattleClientState,
    hint: &str,
    catalog: Option<&AssetCatalog>,
    mut icon_cache: Option<&mut ItemIconCache>,
    char_snap: Option<&CharSnapshot>,
) {
    let Some(self_u) = battle.self_unit() else {
        return;
    };
    let active_pet = self_pet_ref(battle)
        .and_then(|pr| battle.snapshot.as_ref()?.units.iter().find(|u| u.unit_ref == pr && u.alive));

    egui::Area::new(egui::Id::new("mh_battle_duo_cards"))
        .anchor(egui::Align2::LEFT_TOP, egui::vec2(10.0, 10.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(egui::Color32::from_rgba_unmultiplied(12, 18, 34, 224))
                .stroke(egui::Stroke::new(1.2, BORDER_GOLD))
                .corner_radius(egui::CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(8, 6))
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.horizontal_top(|ui| {
                            let hero_theme = char_snap
                                .map(|sn| PortraitTheme::from_class_id(sn.class_id, sn.sect_chosen))
                                .unwrap_or(PortraitTheme::SanXiu);
                            let hero_burn = char_snap.is_some_and(|sn| sn.equipment.iter().any(|e| e.burn_active));
                            let tid = match (icon_cache.as_deref_mut(), catalog, char_snap) {
                                (Some(c), Some(cat), Some(sn)) => c.ensure_hero_portrait(ui.ctx(), cat, sn, 128),
                                _ => None,
                            };
                            paint_guofeng_portrait_frame(
                                ui,
                                tid,
                                PortraitFrameSpec {
                                    size: 54.0,
                                    shape: PortraitFrameShape::OctagonJade,
                                    theme: hero_theme,
                                    grade: None,
                                    badge: Some("主"),
                                    fallback_glyph: "主",
                                    burn_active: hero_burn,
                                    clickable: false,
                                },
                            );

                            ui.add_space(4.0);
                            ui.vertical(|ui| {
                                ui.colored_label(
                                    GOLD_HI,
                                    format!("{} · 召{}/5 药{}/10", self_u.name, self_u.summons_used, self_u.medicines_used),
                                );
                                render_stat_bar(ui, "血", self_u.hp, self_u.max_hp, egui::Color32::from_rgb(198, 52, 62), 148.0);
                                render_stat_bar(ui, "蓝", self_u.mp, self_u.max_mp, egui::Color32::from_rgb(44, 118, 212), 148.0);
                                render_stat_bar(ui, "怒", self_u.rage as u32, self_u.max_rage as u32, BORDER_GOLD, 148.0);
                            });

                            if let Some(pet) = active_pet {
                                ui.add_space(6.0);
                                let roster_entry = battle.pet_roster.iter().find(|r| r.name == pet.name);
                                let pet_grade = roster_entry.map(|r| r.grade).unwrap_or(Grade::Bing);
                                let pet_burn = roster_entry.is_some_and(|r| r.burn_active);
                                let pet_tid = match (icon_cache.as_deref_mut(), catalog) {
                                    (Some(c), Some(cat)) => c.ensure_pet_portrait(ui.ctx(), cat, &pet.asset_id, pet_grade, 96),
                                    _ => None,
                                };
                                paint_guofeng_portrait_frame(
                                    ui,
                                    pet_tid,
                                    PortraitFrameSpec {
                                        size: 46.0,
                                        shape: PortraitFrameShape::CircularMedallion,
                                        theme: PortraitTheme::SpiritPet(pet_grade),
                                        grade: Some(pet_grade),
                                        badge: Some(pet_grade.zh_name()),
                                        fallback_glyph: "宠",
                                        burn_active: pet_burn,
                                        clickable: false,
                                    },
                                );
                                ui.add_space(3.0);
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.colored_label(JADE_HI, format!("[宠] {}", pet.name));
                                        if let Some(re) = roster_entry {
                                            for sid in re.skills.iter().take(3) {
                                                let stid = icon_cache
                                                    .as_deref_mut()
                                                    .and_then(|c| c.ensure_pet_skill_icon(ui.ctx(), sid, 36));
                                                let (sname, tier, desc) = resolve_pet_skill_badge(battle, sid);
                                                let (mr, mr_resp) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                                                paint_pet_skill_badge_tile(ui.painter(), mr, stid, tier, "技");
                                                mr_resp.on_hover_text(format!("【{sname}】\n{desc}"));
                                            }
                                        }
                                    });
                                    render_stat_bar(ui, "血", pet.hp, pet.max_hp, SAFE_HI, 114.0);
                                    render_stat_bar(ui, "蓝", pet.mp, pet.max_mp, JADE_HI, 114.0);
                                });
                            }
                        });
                        if !hint.is_empty() {
                            ui.add_space(2.0);
                            ui.colored_label(GOLD_HI, egui::RichText::new(hint).size(10.0));
                        }
                    });
                });
        });
    let _ = skill_tier_color;
}
