//! Pure-Functional Split Equipment Hover Preview Card (`egui 0.36`):
//! - Left Column: Full combat attributes (primary/secondary stats, burn +10% bonus, affixes,
//!   socketed gem & potential activation, enlightenment school, worn-slot delta comparison).
//! - Right Column: Enlarged `184×184` (`256×256` rasterized) procedural 3D equipment showcase.

use std::hash::Hash;

use game_data::{EquipSlot, GameData, Grade, GradeStatRanges, ItemDef, ItemDomainRef, StatKind};
use shared_proto::{CharSnapshot, EquipSnapshot};

use crate::assets::catalog::AssetCatalog;
use crate::ui::equip_icon_ui::ensure_equipment_icon;
use crate::ui::item_icon_cache::ItemIconCache;
use crate::ui::typography::{rich_calligraphy_in, rich_caption, rich_heading_in, rich_numeric_in};
use crate::ui::ui_guofeng_art::paint_stage_pedestal_backdrop;
use crate::ui::ui_item_tooltip::format_crafter_inscription;
use crate::ui::ui_theme::{
    grade_color, render_tiangan_seal, BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI,
    GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

/// Normalized pure data model for the dual-column Equipment Hover Card.
#[derive(Debug, Clone)]
pub struct EquipHoverModel {
    pub name: String,
    pub slot_zh: String,
    pub set_label: String,
    pub grade: Grade,
    pub status_tag: String,
    pub trade_tag: String,
    pub bound: bool,
    pub identified: bool,
    pub burn_active: bool,
    pub burn_renewal_charges: u32,
    pub primary_label: String,
    pub primary_value: u32,
    pub secondary_label: String,
    pub secondary_value: u32,
    pub delta_primary: Option<i64>,
    pub delta_secondary: Option<i64>,
    pub affixes: Vec<String>,
    pub gem_line: Option<String>,
    pub potential_line: Option<String>,
    pub enlightenment_line: Option<String>,
    pub crafter_inscription: Option<String>,
    pub description: String,
    pub lore: String,
    pub appearance_id: String,
}

fn stat_kind_zh(stat: StatKind) -> (&'static str, &'static str) {
    match stat {
        StatKind::Hp => ("气血", ""),
        StatKind::Mp => ("灵力", ""),
        StatKind::Patk => ("物攻", ""),
        StatKind::Pdef => ("物防", ""),
        StatKind::Matk => ("法攻", ""),
        StatKind::Mdef => ("法防", ""),
        StatKind::Spd => ("速度", ""),
        StatKind::CritPct => ("暴击", "%"),
        StatKind::SealHitPct => ("封印命中", "%"),
        StatKind::SealResistPct => ("抗封", "%"),
        StatKind::HealPct => ("治疗", "%"),
    }
}

fn fallback_slot_asset(slot: EquipSlot) -> &'static str {
    match slot {
        EquipSlot::Weapon => "item_qingfeng_sword",
        EquipSlot::Helmet => "equip_xuanjia_helmet",
        EquipSlot::Armor => "equip_tianxuan_armor",
        EquipSlot::Necklace => "equip_lingzhu_necklace",
        EquipSlot::Belt => "equip_liujin_belt",
        EquipSlot::Boots => "equip_liuyun_boots",
    }
}

fn grade_tier_title(grade: Grade) -> &'static str {
    match grade {
        Grade::Jia => "甲品神兵",
        Grade::Yi => "乙品仙器",
        Grade::Bing => "丙品灵器",
        Grade::Ding => "丁品法器",
        Grade::Wu => "戊品凡器",
    }
}

fn range_value_for_grade(r: &GradeStatRanges, grade: Grade) -> u32 {
    match grade {
        Grade::Wu => r.wu_range().min,
        Grade::Ding => r.ding.min,
        Grade::Bing => r.bing.min,
        Grade::Yi => r.yi.min,
        Grade::Jia => r.jia.min,
    }
}

fn eff_stat(val: u32, burn: bool) -> u32 {
    if burn { (val as f64 * 1.1).round() as u32 } else { val }
}

/// Resolve the best visual asset/appearance ID for an equipment instance or catalog def.
pub fn resolve_equip_preview_asset_id<'a>(
    eq: Option<&'a EquipSnapshot>,
    def: Option<&'a ItemDef>,
) -> &'a str {
    if let Some(e) = eq {
        return if !e.appearance_id.is_empty() { e.appearance_id.as_str() } else { fallback_slot_asset(e.slot) };
    }
    if let Some(d) = def {
        if let ItemDomainRef::Equipment { appearance_id, slot } = &d.domain_ref {
            return if !appearance_id.is_empty() { appearance_id.as_str() } else { fallback_slot_asset(*slot) };
        }
        if !d.icon_asset_id.is_empty() {
            return d.icon_asset_id.as_str();
        }
    }
    "item_qingfeng_sword"
}

/// Build the pure [`EquipHoverModel`] from a live [`EquipSnapshot`] or catalog [`ItemDef`].
pub fn build_equip_hover_model(
    eq: Option<&EquipSnapshot>,
    def: Option<&ItemDef>,
    snap: Option<&CharSnapshot>,
    data: &GameData,
    grade_override: Option<Grade>,
    bound_override: Option<bool>,
    status_hint: &str,
) -> EquipHoverModel {
    let slot = eq
        .map(|e| e.slot)
        .or_else(|| def.and_then(|d| match &d.domain_ref { ItemDomainRef::Equipment { slot, .. } => Some(*slot), _ => None }))
        .unwrap_or(EquipSlot::Weapon);
    let grade = eq.map(|e| e.grade).or(grade_override).or_else(|| def.and_then(|d| d.fixed_grade)).unwrap_or(Grade::Bing);
    let bound = eq.map(|e| !e.tradable).or(bound_override).unwrap_or(!grade.is_tradable());
    let identified = eq.map(|e| e.identified).unwrap_or(true);
    let burn_active = eq.map(|e| e.burn_active).unwrap_or(false);
    let appearance_id = resolve_equip_preview_asset_id(eq, def).to_string();

    let slot_spec = data.equip_slot_spec(slot);
    let slot_zh = slot_spec.map(|s| s.name.as_str()).unwrap_or("装备").to_string();
    let (p_lbl, p_suf) = slot_spec.map(|s| stat_kind_zh(s.primary_stat)).unwrap_or(("主属性", ""));
    let (s_lbl, s_suf) = slot_spec.map(|s| stat_kind_zh(s.secondary_stat)).unwrap_or(("副属性", ""));
    let (primary_value, secondary_value) = if let Some(e) = eq {
        (e.primary_value, e.secondary_value)
    } else if let Some(ss) = slot_spec {
        (range_value_for_grade(&ss.primary_ranges, grade), range_value_for_grade(&ss.secondary_ranges, grade))
    } else {
        (0, 0)
    };

    let (delta_primary, delta_secondary) = if identified && !eq.is_some_and(|e| e.equipped) {
        snap.and_then(|s| s.equipment.iter().find(|w| w.equipped && w.slot == slot && w.identified))
            .map(|w| (
                Some(eff_stat(primary_value, burn_active) as i64 - eff_stat(w.primary_value, w.burn_active) as i64),
                Some(eff_stat(secondary_value, burn_active) as i64 - eff_stat(w.secondary_value, w.burn_active) as i64),
            ))
            .unwrap_or((None, None))
    } else {
        (None, None)
    };

    let app_spec = data.equipment_appearance(&appearance_id);
    let name = app_spec.map(|a| a.name.clone())
        .or_else(|| eq.map(|e| e.name.clone()).filter(|n| !n.is_empty()))
        .or_else(|| def.map(|d| d.name.clone()))
        .unwrap_or_else(|| format!("{slot_zh}装备"));
    let set_label = app_spec.map(|a| {
        let sname = if a.set_name.is_empty() { a.style_tag.as_str() } else { a.set_name.as_str() };
        match a.weapon_type { Some(wt) => format!("{sname} · {}", wt.zh_name()), None => sname.to_string() }
    }).unwrap_or_else(|| "仙门神兵".into());

    let affixes = eq.map(|e| e.affixes.iter().map(|roll| {
        match data.equipment.affix_pool.iter().find(|a| a.id == roll.affix_id) {
            Some(sp) => format!("{} +{}{}", sp.name, roll.value, stat_kind_zh(sp.stat).1),
            None => format!("{} +{}", roll.affix_id, roll.value),
        }
    }).collect()).unwrap_or_default();

    let gem_line = eq.and_then(|e| e.gem_kind.filter(|_| e.gem_level > 0).map(|gk| {
        match data.gems.gems.iter().find(|g| g.kind == gk) {
            Some(gs) => {
                let (st_zh, suf) = stat_kind_zh(gs.stat);
                format!("L{} {}（{} +{}{suf}）", e.gem_level, gs.name, st_zh, gs.value_per_level.saturating_mul(e.gem_level as u32))
            }
            None => format!("L{} 灵石", e.gem_level),
        }
    }));
    let potential_line = eq.and_then(|e| e.potential_active.then(|| {
        if e.extension_charges > 0 { format!("潜能已激活（定灵续期 {} 次）", e.extension_charges) }
        else { "潜能已激活（帮战结算需定灵玉续期）".into() }
    }));
    let enlightenment_line = eq.and_then(|e| e.enlightenment.as_ref().map(|en| {
        match data.enlightenment.schools.iter().find(|s| s.school == en.school) {
            Some(sc) => {
                let (st_zh, suf) = stat_kind_zh(sc.primary_stat);
                format!("{} · {}（{} +{}{suf}）", sc.name, en.grade.zh_name(), st_zh, en.value)
            }
            None => format!("点化 · {} +{}", en.grade.zh_name(), en.value),
        }
    }));

    EquipHoverModel {
        name, slot_zh, set_label, grade, bound, identified, burn_active,
        burn_renewal_charges: eq.map(|e| e.burn_renewal_charges).unwrap_or(0),
        status_tag: if !identified { "未鉴定".into() } else if eq.is_some_and(|e| e.equipped) { "已穿戴".into() } else { status_hint.to_string() },
        trade_tag: if bound { "已绑定".into() } else { "丙品+可交易".into() },
        primary_label: format!("{p_lbl}{}", if p_suf.is_empty() { "" } else { " (%)" }),
        primary_value,
        secondary_label: format!("{s_lbl}{}", if s_suf.is_empty() { "" } else { " (%)" }),
        secondary_value,
        delta_primary, delta_secondary, affixes, gem_line, potential_line, enlightenment_line,
        crafter_inscription: eq.and_then(|e| format_crafter_inscription(e.crafter_name.as_deref(), e.crafter_badge.as_deref())),
        description: def.map(|d| d.description.clone()).unwrap_or_default(),
        lore: def.map(|d| d.lore.clone()).unwrap_or_default(),
        appearance_id,
    }
}

/// Pre-rasterize (only when hovered!) a crisp `256×256` enlarged equipment showcase texture.
#[allow(clippy::too_many_arguments)]
pub fn ensure_equip_hover_preview_tex(
    ctx: &egui::Context,
    icon_cache: Option<&mut ItemIconCache>,
    catalog: Option<&AssetCatalog>,
    appearance_id: &str,
    grade: Grade,
    burn_active: bool,
    bound: bool,
) -> Option<egui::TextureId> {
    let (Some(cache), Some(cat)) = (icon_cache, catalog) else { return None };
    ensure_equipment_icon(cache, ctx, cat, appearance_id, grade, burn_active, bound, 256)
        .or_else(|| ensure_equipment_icon(cache, ctx, cat, "item_qingfeng_sword", grade, burn_active, bound, 256))
}

fn paint_delta_chip(ui: &mut egui::Ui, label: &str, delta: i64) {
    let (col, txt) = if delta > 0 { (SAFE_HI, format!("{label} +{delta}")) }
    else if delta < 0 { (PVP_HI, format!("{label} {delta}")) }
    else { (TEXT_SECONDARY, format!("{label} 持平")) };
    ui.label(rich_numeric_in(ui.ctx(), txt, 10.5, col));
}

/// Show the Split Equipment Hover Card immediately at the pointer (zero still-mouse delay).
pub fn show_equip_hover_popup(
    ui: &egui::Ui,
    id_salt: impl Hash + std::fmt::Debug,
    model: &EquipHoverModel,
    enlarged_tex: Option<egui::TextureId>,
) {
    egui::Tooltip::always_open(
        ui.ctx().clone(),
        ui.layer_id(),
        ui.make_persistent_id(id_salt),
        egui::PopupAnchor::Pointer,
    )
    .gap(14.0)
    .width(484.0)
    .show(|tip_ui| render_equip_hover_card(tip_ui, model, enlarged_tex));
}

/// Render the Split Equipment Hover Card: **Left = Attributes**, **Right = Enlarged Equipment Image**.
pub fn render_equip_hover_card(
    ui: &mut egui::Ui,
    model: &EquipHoverModel,
    enlarged_tex: Option<egui::TextureId>,
) {
    let g_col = grade_color(model.grade);
    let accent = if model.burn_active { EMBER_HI } else { g_col };
    let t = ui.ctx().input(|i| i.time) as f32;

    egui::Frame::new()
        .fill(egui::Color32::from_rgba_unmultiplied(13, 18, 30, 248))
        .stroke(egui::Stroke::new(1.35, accent.linear_multiply(0.92)))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;

                // LEFT COLUMN: EQUIPMENT ATTRIBUTES
                ui.vertical(|ui| {
                    ui.set_width(256.0);
                    ui.horizontal(|ui| {
                        render_tiangan_seal(ui, model.grade);
                        ui.label(rich_heading_in(ui.ctx(), &model.name, 14.5, g_col));
                    });
                    ui.add_space(2.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(JADE_HI, egui::RichText::new(format!("{} · {}", model.slot_zh, model.set_label)).size(10.5));
                        let st_col = if model.status_tag == "已穿戴" { SAFE_HI } else if !model.identified { EMBER_HI } else { GOLD_HI };
                        ui.colored_label(st_col, egui::RichText::new(format!("[{}]", model.status_tag)).size(10.0).strong());
                        let tr_col = if model.bound { EMBER_HI } else { SAFE_HI };
                        ui.colored_label(tr_col, egui::RichText::new(format!("[{}]", model.trade_tag)).size(10.0));
                    });
                    if let Some(ins) = &model.crafter_inscription {
                        ui.add_space(3.0);
                        ui.label(rich_calligraphy_in(ui.ctx(), ins, 12.5, EMBER_HI));
                    }
                    ui.add_space(6.0);
                    egui::Frame::new()
                        .fill(BG_INSET)
                        .stroke(egui::Stroke::new(0.85, BORDER_GOLD.linear_multiply(0.42)))
                        .corner_radius(egui::CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(9, 7))
                        .show(ui, |ui| {
                            ui.set_width(238.0);
                            if !model.identified {
                                ui.colored_label(EMBER_HI, egui::RichText::new("◆ 未鉴定神兵").size(11.5).strong());
                                ui.label(rich_caption("鉴定后随机显化戊至甲品阶与对应定值属性。").size(10.5));
                            } else {
                                let burn_tag = if model.burn_active { "（燃魂+10%）" } else { "" };
                                let ep = eff_stat(model.primary_value, model.burn_active);
                                let es = eff_stat(model.secondary_value, model.burn_active);
                                ui.horizontal(|ui| {
                                    ui.label(rich_caption("主属性").size(10.5));
                                    ui.label(rich_numeric_in(ui.ctx(), format!("{} +{ep}{burn_tag}", model.primary_label), 12.0, GOLD_HI));
                                });
                                ui.horizontal(|ui| {
                                    ui.label(rich_caption("副属性").size(10.5));
                                    ui.label(rich_numeric_in(ui.ctx(), format!("{} +{es}{burn_tag}", model.secondary_label), 11.5, JADE_HI));
                                });
                                if let (Some(dp), Some(ds)) = (model.delta_primary, model.delta_secondary) {
                                    ui.add_space(3.0);
                                    ui.horizontal(|ui| {
                                        ui.label(rich_caption("对比已佩:").size(10.0));
                                        paint_delta_chip(ui, &model.primary_label, dp);
                                        ui.label(rich_caption("·").size(10.0));
                                        paint_delta_chip(ui, &model.secondary_label, ds);
                                    });
                                }
                            }
                            for af in &model.affixes {
                                ui.colored_label(SAFE_HI, egui::RichText::new(format!("◆ {af}")).size(10.5));
                            }
                            if let Some(gem) = &model.gem_line {
                                ui.colored_label(JADE_HI, egui::RichText::new(format!("◆ 镶嵌：{gem}")).size(10.5));
                            }
                            if let Some(pot) = &model.potential_line {
                                ui.colored_label(EMBER_HI, egui::RichText::new(format!("◆ {pot}")).size(10.5).strong());
                            }
                            if let Some(enl) = &model.enlightenment_line {
                                ui.colored_label(GOLD_HI, egui::RichText::new(format!("◆ 点化：{enl}")).size(10.5));
                            }
                            if model.burn_active {
                                ui.colored_label(EMBER_HI, egui::RichText::new(format!("◆ 燃魂激潜 +10% 全属性（续燃余次 {}）", model.burn_renewal_charges)).size(10.5).strong());
                            }
                        });
                    if !model.description.is_empty() || !model.lore.is_empty() {
                        ui.add_space(5.0);
                        egui::Frame::new()
                            .fill(BG_CARD)
                            .stroke(egui::Stroke::new(0.7, BORDER_SUBTLE))
                            .corner_radius(egui::CornerRadius::same(5))
                            .inner_margin(egui::Margin::symmetric(8, 5))
                            .show(ui, |ui| {
                                ui.set_width(240.0);
                                if !model.description.is_empty() {
                                    ui.label(egui::RichText::new(&model.description).size(10.5).color(TEXT_PRIMARY));
                                }
                                if !model.lore.is_empty() {
                                    ui.label(egui::RichText::new(format!("「{}」", model.lore)).italics().size(10.0).color(TEXT_SECONDARY));
                                }
                            });
                    }
                });

                // RIGHT COLUMN: ENLARGED 3D EQUIPMENT IMAGE SHOWCASE
                ui.vertical_centered(|ui| {
                    ui.set_width(188.0);
                    let (stage_r, _) = ui.allocate_exact_size(egui::vec2(184.0, 184.0), egui::Sense::hover());
                    paint_stage_pedestal_backdrop(ui.painter(), stage_r, accent, t);
                    if let Some(tid) = enlarged_tex {
                        ui.painter().image(
                            tid,
                            stage_r.shrink(5.0),
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            egui::Color32::WHITE,
                        );
                    } else {
                        ui.painter().text(stage_r.center(), egui::Align2::CENTER_CENTER, &model.slot_zh, egui::FontId::proportional(20.0), g_col);
                    }
                    ui.painter().rect_stroke(stage_r, egui::CornerRadius::same(7), egui::Stroke::new(1.5, accent), egui::StrokeKind::Inside);
                    ui.add_space(5.0);
                    ui.label(rich_heading_in(ui.ctx(), grade_tier_title(model.grade), 12.0, g_col));
                    ui.label(rich_caption(format!("{} · {}", model.slot_zh, model.set_label)).size(10.0));
                    if model.burn_active {
                        ui.colored_label(EMBER_HI, egui::RichText::new("[燃魂流光]").size(10.0).strong());
                    }
                });
            });
        });
}
