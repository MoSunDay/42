//! Cross-platform (`Native + wasm32`) Pure-Rust `egui 0.36` Unified Item Tooltip & Inspect Modal.
//!
//! Renders Guofeng Dark-Ink & Gold-Jade item detail cards for any canonical [`ItemDef`]:
//! - TianGan 5-tier seal (`戊/丁/丙/乙/甲`) & trade policy badge (`丙+可交易` / `绑定`)
//! - Procedural badge-composited icon via [`ItemIconCache`]
//! - Domain parameters (Equipment slot, Artifact cooldown, Gem stat, Medicine tier, Container options)
//! - Owned Bag + Warehouse count, clickable source map teleport chips, activity chips & canonical ID.

use game_data::{
    ContainerMode, GameData, Grade, ItemDef, ItemDomainRef, TradePolicy,
};
use shared_proto::{CharSnapshot, ItemContainer};

use crate::catalog::AssetCatalog;
use crate::ui::item_icon_cache::{paint_item_icon, ItemIconCache};
use crate::ui::typography::{rich_calligraphy_in, rich_caption, rich_heading_in, rich_numeric_in};
use crate::ui::ui_theme::{
    grade_color, render_tiangan_seal, BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI,
    GOLD_HI, JADE_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

/// Cross-platform UI interaction intent emitted from an Item Tooltip or Pinned Detail Modal.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ItemTooltipIntent {
    TeleportToMap { map_id: String, map_name: String },
    OpenActivity { activity_id: String, activity_name: String },
    ShareToChat { link_token: String },
}

/// Active read-only inspected item shown in the unified floating modal (from click or chat link).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedItemInspect {
    pub item_def_id: String,
    pub grade_override: Option<Grade>,
    pub bound_override: Option<bool>,
    pub item_uid: Option<u64>,
    pub show_canonical_id: bool,
}

impl PinnedItemInspect {
    pub fn from_def_id(item_def_id: impl Into<String>) -> Self {
        Self {
            item_def_id: item_def_id.into(),
            grade_override: None,
            bound_override: None,
            item_uid: None,
            show_canonical_id: false,
        }
    }
}

/// Pure normalized presentation data derived from [`ItemDef`] + live [`CharSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemTooltipModel {
    pub item_def_id: String,
    pub item_uid: Option<u64>,
    pub name: String,
    pub category_zh: String,
    pub sub_category_zh: String,
    pub grade: Grade,
    pub bound: bool,
    pub trade_badge: String,
    pub description: String,
    pub lore: String,
    pub domain_lines: Vec<String>,
    pub owned_bag: u32,
    pub owned_warehouse: u32,
    pub source_maps: Vec<(String, String)>,
    pub source_activities: Vec<(String, String)>,
    pub crafter_inscription: Option<String>,
}

/// Pure Guofeng formatter for Yi/Jia master crafter inscription (`【金印·魁首 · 某某 亲铸】`).
pub fn format_crafter_inscription(
    crafter_name: Option<&str>,
    crafter_badge: Option<&str>,
) -> Option<String> {
    let name = crafter_name.map(str::trim).filter(|s| !s.is_empty())?;
    let badge = crafter_badge
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("仙工名匠");
    Some(format!("【{badge} · {name} 亲铸】"))
}

/// Pure function: derive full [`ItemTooltipModel`] for any canonical [`ItemDef`].
pub fn build_item_tooltip_model(
    def: &ItemDef,
    snap: Option<&CharSnapshot>,
    data: &GameData,
    grade_override: Option<Grade>,
    bound_override: Option<bool>,
    item_uid: Option<u64>,
) -> ItemTooltipModel {
    let grade = grade_override.or(def.fixed_grade).unwrap_or(Grade::Ding);
    let bound = bound_override.unwrap_or_else(|| match def.trade_policy {
        TradePolicy::AlwaysBound => true,
        TradePolicy::AlwaysTradable => false,
        TradePolicy::ByGradeBingPlus => !grade.is_tradable(),
        TradePolicy::ByGemLevelMin { min_level } => match def.domain_ref {
            ItemDomainRef::Gem { level, .. } => level < min_level,
            _ => true,
        },
    });
    let trade_badge = match (bound, def.trade_policy) {
        (true, TradePolicy::AlwaysBound) => "永久绑定".to_string(),
        (true, _) => "已绑定 · 不可交易".to_string(),
        (false, TradePolicy::ByGemLevelMin { min_level }) => format!("{min_level}级+可交易"),
        (false, TradePolicy::ByGradeBingPlus) => "丙品+自由交易".to_string(),
        (false, TradePolicy::AlwaysTradable) => "全品类自由交易".to_string(),
        (false, TradePolicy::AlwaysBound) => "永久绑定".to_string(),
    };

    let cat_zh = data.items.category_spec(def.category).map(|s| s.zh_name.clone()).unwrap_or_else(|| def.category.code().into());
    let sub_zh = data.items.sub_category_spec(def.sub_category).map(|s| s.zh_name.clone()).unwrap_or_else(|| def.sub_category.code().into());
    let domain_lines = describe_domain_ref(&def.domain_ref, data);
    let (owned_bag, owned_warehouse) = count_owned(def, snap);
    let source_maps = def.source_maps.iter()
        .map(|mid| (mid.clone(), data.map(mid).map(|m| m.name.clone()).unwrap_or_else(|| mid.clone())))
        .collect();
    let source_activities = def.source_activities.iter()
        .map(|aid| (aid.clone(), data.activity(aid).map(|a| a.name.clone()).unwrap_or_else(|| aid.clone())))
        .collect();

    let crafter_inscription = item_uid.and_then(|uid| {
        snap.and_then(|s| s.equipment.iter().find(|e| e.item_id == uid))
            .and_then(|eq| format_crafter_inscription(eq.crafter_name.as_deref(), eq.crafter_badge.as_deref()))
    });
    ItemTooltipModel {
        item_def_id: def.id.as_str().to_string(), item_uid, name: def.name.clone(),
        category_zh: cat_zh, sub_category_zh: sub_zh, grade, bound, trade_badge,
        description: def.description.clone(), lore: def.lore.clone(), domain_lines,
        owned_bag, owned_warehouse, source_maps, source_activities,
        crafter_inscription,
    }
}

fn count_owned(def: &ItemDef, snap: Option<&CharSnapshot>) -> (u32, u32) {
    let Some(s) = snap else { return (0, 0) };
    let mut bag = 0u32;
    let mut wh = 0u32;
    for st in &s.inventory.stacks {
        if st.item_def_id == def.id.as_str() {
            match st.container {
                ItemContainer::Bag => bag = bag.saturating_add(st.count),
                ItemContainer::Warehouse => wh = wh.saturating_add(st.count),
                ItemContainer::Equipped | ItemContainer::MarketListing => {}
            }
        }
    }
    if let ItemDomainRef::Equipment { appearance_id, .. } = &def.domain_ref {
        for eq in s.equipment.iter().filter(|e| !e.equipped && e.appearance_id == *appearance_id) {
            if s.inventory.equip_uids.is_empty() || s.inventory.equip_uids.contains(&eq.item_id) { bag += 1; } else { wh += 1; }
        }
    } else if let ItemDomainRef::Artifact { artifact_id } = &def.domain_ref {
        for art in s.artifacts.iter().filter(|a| a.equipped_slot.is_none() && a.artifact_id == *artifact_id) {
            if s.inventory.artifact_uids.is_empty() || s.inventory.artifact_uids.contains(&art.item_id) { bag += 1; } else { wh += 1; }
        }
    }
    (bag, wh)
}

fn describe_domain_ref(domain_ref: &ItemDomainRef, data: &GameData) -> Vec<String> {
    match domain_ref {
        ItemDomainRef::Equipment { slot, .. } => vec![
            format!("装备部位：{slot:?}（无等级固定品阶，打造→鉴定成型）"),
            "7~10级宝石激活潜能；燃烧可+10%全属性（可用九转续燃灵药续期）".into(),
        ],
        ItemDomainRef::Artifact { artifact_id } => {
            if let Some(a) = data.artifact(artifact_id) {
                vec![format!("法器：{:?} · 定位 {:?} · 怒气消耗 {}", a.category, a.tactic_role, a.rage_cost)]
            } else {
                vec!["仙门战术法器".into()]
            }
        }
        ItemDomainRef::Gem { gem_kind, level } => vec![
            format!("宝石种类：{gem_kind:?} · 等级 L{level}（5级起自由交易，7~10级激活潜能）"),
        ],
        ItemDomainRef::EnlightenmentStone { grade, school } => {
            vec![format!("点化品阶：{} · 流派 {:?}（附加额外天干词条）", grade.zh_title(), school)]
        }
        ItemDomainRef::Medicine { medicine_id, category } => {
            let name = data.medicine(medicine_id).map(|m| m.name.as_str()).unwrap_or(medicine_id);
            vec![format!("战斗灵药：{name}（{category:?}，按抗药递减生效）")]
        }
        ItemDomainRef::Container { container_id } => {
            if let Some(spec) = data.containers.get(container_id) {
                match &spec.mode {
                    ContainerMode::RandomPool { .. } => {
                        vec![format!("随机宝匣（单次最多开启 {} 个）：{}", spec.max_batch_open, spec.description)]
                    }
                    ContainerMode::PlayerChoice { options } => {
                        vec![format!("自选宝匣（{} 选 1）：{}", options.len(), spec.description)]
                    }
                    ContainerMode::FixedBundle { grants } => {
                        vec![format!("迎新固定礼包（必得全部 {} 件奖励）：{}", grants.len(), spec.description)]
                    }
                }
            } else {
                vec!["可开启宝匣/礼袋".into()]
            }
        }
        ItemDomainRef::PetSkillBook { skill_id } => {
            vec![format!("灵兽灵诀书：{skill_id}（用于9格技能槽打书/垫书）")]
        }
        ItemDomainRef::SpiritAnchorJade => vec!["甲品至宝：顺延潜能装备世界帮战销毁周期".into()],
        ItemDomainRef::BurnRenewalElixir => vec!["乙品至宝：顺延燃烧+10%装备帮战后枯萎周期".into()],
        ItemDomainRef::PetUpgradePill => vec!["化灵丹：将灵兽一项低阶一般灵诀破境升阶为高阶".into()],
        ItemDomainRef::PetWashPill => vec!["洗髓丹：重塑灵兽先天资质与品阶潜力".into()],
        ItemDomainRef::PetCaptureTool { bonus_bps, bing_plus_bonus_bps } => vec![format!("捕兽秘宝：基础捕获率 +{}%，丙品及以上额外 +{}%", bonus_bps / 100, bing_plus_bonus_bps / 100)],
        ItemDomainRef::PetLureIncense { duration_secs, bonus_bps } => vec![format!("秘境引灵香：{} 分钟内暗雷野生可抓灵兽出现率 +{}%", duration_secs / 60, bonus_bps / 100)],
        ItemDomainRef::VigorTalisman { restore_vigor } => vec![format!("凝精灵符（可商会流通）：使用恢复 +{restore_vigor} 点精力（每日最多使用 5 张，不加生活积分）")],
        ItemDomainRef::LifeCraftMaterial { .. } => vec!["生活技能炼丹/炼器专属药引主材（自由流通）".into()],
        ItemDomainRef::ArtifactEssence { charge_gain, major_only } => vec![format!("法器灵韵凝晶：为{}法器补充 +{charge_gain} 点充能（不超 30 上限）", if *major_only { "高阶逆转大" } else { "中小战术" })],
        ItemDomainRef::CraftingMaterial { .. } => vec!["装备锻造核心主材（自由流通）".into()],
        ItemDomainRef::SalvageDust => vec!["绑定戊/丁装备与灵石熔炼产出的淬炼灵尘".into()],
        ItemDomainRef::Currency { ledger_key } => vec![format!("仙盟账本货币：{ledger_key}")],
    }
}

/// Render unified Ancient Codex Scroll Card tooltip body (hover popup & interactive inspect modal).
#[allow(clippy::too_many_arguments)]
pub fn render_item_tooltip_body(
    ui: &mut egui::Ui,
    model: &ItemTooltipModel,
    def: &ItemDef,
    catalog: Option<&AssetCatalog>,
    icon_cache: Option<&mut ItemIconCache>,
    interactive: bool,
    show_canonical_id: &mut bool,
    intents: &mut Vec<ItemTooltipIntent>,
) {
    let g_col = grade_color(model.grade);
    // 1. Top Codex Lacquer-Gold Banner Plaque
    egui::Frame::new()
        .fill(egui::Color32::from_rgba_unmultiplied(24, 21, 18, 224))
        .stroke(egui::Stroke::new(1.0, g_col.linear_multiply(0.85)))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                paint_item_icon(ui, icon_cache, catalog, Some(def), model.grade, Some(model.bound), 48.0);
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        render_tiangan_seal(ui, model.grade);
                        ui.label(rich_heading_in(ui.ctx(), &model.name, 14.5, g_col));
                    });
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        ui.colored_label(JADE_HI, egui::RichText::new(format!("{} · {}", model.category_zh, model.sub_category_zh)).size(10.5));
                        let badge_col = if model.bound { EMBER_HI } else { SAFE_HI };
                        egui::Frame::new()
                            .fill(egui::Color32::from_rgba_unmultiplied(badge_col.r(), badge_col.g(), badge_col.b(), 28))
                            .stroke(egui::Stroke::new(0.8, badge_col.linear_multiply(0.75)))
                            .corner_radius(egui::CornerRadius::same(4))
                            .inner_margin(egui::Margin::symmetric(5, 1))
                            .show(ui, |ui| {
                                ui.colored_label(badge_col, egui::RichText::new(&model.trade_badge).size(10.0).strong());
                            });
                    });
                });
            });
        });

    if let Some(ins) = &model.crafter_inscription {
        ui.add_space(4.0);
        ui.label(rich_calligraphy_in(ui.ctx(), ins, 13.5, EMBER_HI));
    }

    // 2. Middle Structured Codex Parameter Tablet
    ui.add_space(6.0);
    egui::Frame::new()
        .fill(BG_INSET)
        .stroke(egui::Stroke::new(0.85, BORDER_SUBTLE))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            if !model.description.is_empty() {
                ui.label(egui::RichText::new(&model.description).size(11.5).color(TEXT_PRIMARY));
            }
            if !model.domain_lines.is_empty() {
                ui.add_space(4.0);
                for line in &model.domain_lines {
                    ui.colored_label(GOLD_HI, egui::RichText::new(format!("◆ {line}")).size(11.0));
                }
            }
            if !model.lore.is_empty() {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(format!("「{}」", model.lore)).italics().size(10.5).color(TEXT_SECONDARY));
            }
        });

    if model.owned_bag > 0 || model.owned_warehouse > 0 {
        ui.add_space(5.0);
        ui.horizontal(|ui| {
            ui.label(rich_caption("行囊藏量").size(10.5));
            ui.label(rich_numeric_in(ui.ctx(), format!("背包 {} · 仙府仓库 {}", model.owned_bag, model.owned_warehouse), 11.0, SAFE_HI));
        });
    }

    // 3. Bottom Origin Map & Activity Seal Chips
    if !model.source_maps.is_empty() || !model.source_activities.is_empty() {
        ui.add_space(5.0);
        egui::Frame::new()
            .fill(BG_CARD)
            .stroke(egui::Stroke::new(0.8, BORDER_GOLD.linear_multiply(0.45)))
            .corner_radius(egui::CornerRadius::same(6))
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                if !model.source_maps.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(rich_caption("产出疆域:").size(10.5));
                        for (mid, mname) in &model.source_maps {
                            if interactive {
                                if ui.small_button(format!("[图] {mname}")).clicked() {
                                    intents.push(ItemTooltipIntent::TeleportToMap {
                                        map_id: mid.clone(),
                                        map_name: mname.clone(),
                                    });
                                }
                            } else {
                                ui.colored_label(JADE_HI, egui::RichText::new(format!("[{mname}]")).size(10.5));
                            }
                        }
                    });
                }
                if !model.source_activities.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(rich_caption("产出玩法:").size(10.5));
                        for (aid, aname) in &model.source_activities {
                            if interactive {
                                if ui.small_button(format!("[玩] {aname}")).clicked() {
                                    intents.push(ItemTooltipIntent::OpenActivity {
                                        activity_id: aid.clone(),
                                        activity_name: aname.clone(),
                                    });
                                }
                            } else {
                                ui.colored_label(GOLD_HI, egui::RichText::new(format!("[{aname}]")).size(10.5));
                            }
                        }
                    });
                }
            });
    }

    if interactive {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.small_button("发送物品链接至聊天").clicked() {
                let token = crate::ui::ui_chat_links::format_chat_item_link(
                    "item",
                    model.grade,
                    &model.item_def_id,
                    &model.name,
                );
                intents.push(ItemTooltipIntent::ShareToChat { link_token: token });
            }
            if ui.small_button(if *show_canonical_id { "隐藏规范编号" } else { "查看规范编号" }).clicked() {
                *show_canonical_id = !*show_canonical_id;
            }
        });
        if *show_canonical_id {
            let uid_txt = model.item_uid.map(|u| format!(" | UID: {u}")).unwrap_or_default();
            ui.monospace(format!("ID: {}{}", model.item_def_id, uid_txt));
        }
    }
}

/// Show a floating interactive read-only item detail modal (clicked from Bag, Equipped or Chat Link).
#[allow(clippy::too_many_arguments)]
pub fn show_pinned_item_modal(
    ctx: &egui::Context,
    pinned: &mut Option<PinnedItemInspect>,
    snap: Option<&CharSnapshot>,
    data: &GameData,
    catalog: Option<&AssetCatalog>,
    icon_cache: Option<&mut ItemIconCache>,
    intents: &mut Vec<ItemTooltipIntent>,
) {
    let Some(active) = pinned.as_mut() else { return };
    let Some(def) = data.items.resolve(&active.item_def_id) else {
        *pinned = None;
        return;
    };
    let model = build_item_tooltip_model(
        def,
        snap,
        data,
        active.grade_override,
        active.bound_override,
        active.item_uid,
    );
    let mut keep_open = true;
    egui::Window::new(format!("古籍典籍 · {}", model.name))
        .open(&mut keep_open)
        .order(egui::Order::Tooltip)
        .collapsible(false)
        .resizable(false)
        .default_width(384.0)
        .frame(
            egui::Frame::window(ctx.style_of(egui::Theme::Dark).as_ref())
                .fill(egui::Color32::from_rgba_unmultiplied(15, 20, 32, 244))
                .stroke(egui::Stroke::new(1.5, BORDER_GOLD))
                .inner_margin(egui::Margin::symmetric(12, 10)),
        )
        .show(ctx, |ui| {
            render_item_tooltip_body(ui, &model, def, catalog, icon_cache, true, &mut active.show_canonical_id, intents);
        });
    if !keep_open {
        *pinned = None;
    }
}
