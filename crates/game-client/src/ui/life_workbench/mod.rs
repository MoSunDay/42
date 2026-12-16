//! 「仙工百艺」 unified four-track pure-Rust `egui 0.36` workbench (`<= 400` lines per module).
//!
//! All probability comparisons call `crates/xianlife` pure preview functions directly so the
//! client UI matches server settlement with 100% zero divergence.

pub mod tab_alchemy;
pub mod tab_artifact_craft;
pub mod tab_beast_taming;
pub mod tab_commission;
pub mod tab_equip_forge;
pub mod tab_leaderboard;

use std::sync::OnceLock;

use game_data::{EquipSlot, GameData, WeaponType};
use shared_proto::{
    CharSnapshot, ClientMsg, ItemContainer, LifeCommand, WireLifeSkillKind,
};
use xianlife::spec::{load_embedded_spec, LifeSkillSpec};

use crate::assets::catalog::AssetCatalog;
use crate::ui::item_icon_cache::ItemIconCache;
use crate::ui::life_state::{
    wire_badge_label, wire_profession_title, LifeClientState, LifeUiTab,
};
use crate::assets::catalog::AssetCatalog;
use crate::ui::item_icon_cache::ItemIconCache;
use crate::ui::ui_theme::{
    guofeng_card_frame, BORDER_GOLD, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY,
};

static CLIENT_LIFE_SPEC: OnceLock<LifeSkillSpec> = OnceLock::new();

/// Pure cached accessor for the validated compile-time `LifeSkillSpec` (Native & WASM).
pub fn cached_client_life_spec(data: &GameData) -> &'static LifeSkillSpec {
    CLIENT_LIFE_SPEC.get_or_init(|| {
        load_embedded_spec(data).expect("embedded life_skills.toml must validate cleanly")
    })
}

/// Active sub-panel inside Beast Taming workbench.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TamingSubTab {
    #[default]
    LearnBook,
    FusePets,
}

/// Pure UI selection state for all four tracks inside 「仙工百艺」.
#[derive(Debug, Clone)]
pub struct LifeWorkbenchSelection {
    pub track_tab: WireLifeSkillKind,
    pub equip_slot: EquipSlot,
    pub equip_appearance_id: String,
    pub equip_weapon_filter: Option<WeaponType>,
    pub equip_search: String,
    pub equip_masterwork: bool,
    pub alchemy_combat_only: bool,
    pub alchemy_recipe_id: String,
    pub artifact_essence_mode: bool,
    pub artifact_id: String,
    pub essence_recipe_id: String,
    pub taming_subtab: TamingSubTab,
    pub book_pet_id: Option<u64>,
    pub book_low_skill_id: String,
    pub book_protected_skill_id: Option<String>,
    pub fuse_main_pet_id: Option<u64>,
    pub fuse_sub_pet_id: Option<u64>,
    pub commission_fee_silver: u64,
    pub commission_crafter_mode: bool,
    pub show_published_board: bool,
}

impl Default for LifeWorkbenchSelection {
    fn default() -> Self {
        Self {
            track_tab: WireLifeSkillKind::EquipForge,
            equip_slot: EquipSlot::Armor,
            equip_appearance_id: "app_armor_qingyun_robe".to_string(),
            equip_weapon_filter: None,
            equip_search: String::new(),
            equip_masterwork: false,
            alchemy_combat_only: true,
            alchemy_recipe_id: "alchemy_heal_bing".to_string(),
            artifact_essence_mode: false,
            artifact_id: "art_suohun_bell".to_string(),
            essence_recipe_id: "artifact_refine_essence_minor".to_string(),
            taming_subtab: TamingSubTab::LearnBook,
            book_pet_id: None,
            book_low_skill_id: String::new(),
            book_protected_skill_id: None,
            fuse_main_pet_id: None,
            fuse_sub_pet_id: None,
            commission_fee_silver: 10_000,
            commission_crafter_mode: false,
            show_published_board: true,
        }
    }
}

/// Pure helper reading available bag stack count for any `item_def_id` from `CharSnapshot`.
pub fn bag_item_count(snap: &CharSnapshot, item_def_id: &str) -> u32 {
    let from_unified: u32 = snap
        .inventory
        .stacks
        .iter()
        .filter(|s| s.container == ItemContainer::Bag && s.item_def_id == item_def_id)
        .map(|s| s.count)
        .sum();
    if from_unified > 0 {
        return from_unified;
    }
    snap.crafting_materials
        .iter()
        .find(|m| m.material_id == item_def_id)
        .map(|m| m.count)
        .unwrap_or(0)
}

/// Pure helper checking low-skill book count from unified bag stacks or legacy `pet_skill_books`.
pub fn bag_pet_book_count(snap: &CharSnapshot, data: &GameData, low_skill_id: &str) -> u32 {
    if let Some(def) = data.items.for_pet_book_skill(low_skill_id) {
        let unified = bag_item_count(snap, def.id.as_str());
        if unified > 0 {
            return unified;
        }
    }
    snap.pet_skill_books
        .iter()
        .find(|b| b.skill_id == low_skill_id)
        .map(|b| b.count)
        .unwrap_or(0)
}

/// Render standardized unmatched-profession callout with 1-click jump to 「仙坊代工委造」.
pub fn render_unmatched_profession_cta(
    ui: &mut egui::Ui,
    state: &mut LifeClientState,
    required: WireLifeSkillKind,
    outbound: &mut Vec<ClientMsg>,
) -> bool {
    if state.profile.profession == Some(required) {
        return true;
    }
    guofeng_card_frame(PVP_HI.linear_multiply(0.75)).show(ui, |ui| {
        ui.horizontal(|ui| {
            let msg = match state.profile.profession {
                None => format!(
                    "尚未择定生活技能！可拜师专精【{}】，或前往仙坊委托榜单大师代工。",
                    wire_profession_title(required)
                ),
                Some(cur) => format!(
                    "你当前专精为【{}】（每人限学一技），不可直接操作【{}】。",
                    wire_profession_title(cur),
                    wire_profession_title(required)
                ),
            };
            ui.colored_label(GOLD_HI, msg);
            if ui.button("前往仙坊发布代工委造").clicked() {
                state.active_tab = LifeUiTab::Commissions;
                outbound.push(ClientMsg::Life(LifeCommand::QueryCommissions {
                    profession: Some(required),
                    mine_only: false,
                }));
            }
            if state.profile.profession.is_none() && ui.button("立即择业").clicked() {
                state.profession_modal_open = true;
            }
        });
    });
    false
}

/// Render the main 「仙工百艺」 pure-Rust window sized cleanly for 1280×720 viewports.
pub fn show_life_workbench_window(
    ctx: &egui::Context,
    state: &mut LifeClientState,
    sel: &mut LifeWorkbenchSelection,
    snap: &CharSnapshot,
    data: &GameData,
    outbound: &mut Vec<ClientMsg>,
) {
    show_life_workbench_window_with_icons(ctx, state, sel, snap, data, None, None, outbound);
}

#[allow(clippy::too_many_arguments)]
pub fn show_life_workbench_window_with_icons(
    ctx: &egui::Context,
    state: &mut LifeClientState,
    sel: &mut LifeWorkbenchSelection,
    snap: &CharSnapshot,
    data: &GameData,
    catalog: Option<&AssetCatalog>,
    mut icon_cache: Option<&mut ItemIconCache>,
    outbound: &mut Vec<ClientMsg>,
) {
    if !state.workbench_open {
        return;
    }

    let spec = cached_client_life_spec(data);
    let mut open = state.workbench_open;

    egui::Window::new("仙工百艺 · 独立生活技能工坊")
        .open(&mut open)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .collapsible(false)
        .resizable(true)
        .default_size(egui::vec2(880.0, 560.0))
        .show(ctx, |ui| {
            render_workbench_header(ui, state, snap, outbound);
            ui.separator();

            match state.active_tab {
                LifeUiTab::Workbench => {
                    ui.horizontal(|ui| {
                        for kind in [
                            WireLifeSkillKind::EquipForge,
                            WireLifeSkillKind::Alchemy,
                            WireLifeSkillKind::ArtifactCraft,
                            WireLifeSkillKind::BeastTaming,
                        ] {
                            let is_mine = state.profile.profession == Some(kind);
                            let lbl = if is_mine {
                                format!("★ {}", wire_profession_title(kind))
                            } else {
                                wire_profession_title(kind).to_string()
                            };
                            if ui.selectable_label(sel.track_tab == kind, lbl).clicked() {
                                sel.track_tab = kind;
                            }
                        }
                    });
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().show(ui, |ui| match sel.track_tab {
                        WireLifeSkillKind::EquipForge => {
                            tab_equip_forge::render_equip_forge_tab(ui, state, sel, snap, data, spec, catalog, icon_cache.as_deref_mut(), outbound);
                        }
                        WireLifeSkillKind::Alchemy => {
                            tab_alchemy::render_alchemy_tab(ui, state, sel, snap, data, spec, outbound);
                        }
                        WireLifeSkillKind::ArtifactCraft => {
                            tab_artifact_craft::render_artifact_craft_tab(ui, state, sel, snap, data, spec, outbound);
                        }
                        WireLifeSkillKind::BeastTaming => {
                            tab_beast_taming::render_beast_taming_tab_with_icons(ui, state, sel, snap, data, spec, catalog, icon_cache.as_deref_mut(), outbound);
                        }
                    });
                }
                LifeUiTab::Leaderboard => {
                    tab_leaderboard::render_leaderboard_tab(ui, state, sel, snap, spec, outbound);
                }
                LifeUiTab::Commissions => {
                    tab_commission::render_commission_tab(ui, state, sel, snap, data, spec, outbound);
                }
            }
        });
    state.workbench_open = open;
}

fn render_workbench_header(
    ui: &mut egui::Ui,
    state: &mut LifeClientState,
    snap: &CharSnapshot,
    outbound: &mut Vec<ClientMsg>,
) {
    let p = &state.profile;
    let badge = wire_badge_label(p.profession, p.badge);
    let bonus_pct = p.bonus_bps as f32 / 100.0;
    let rank_str = p
        .current_rank
        .map(|r| format!("第 {r} 名"))
        .unwrap_or_else(|| "未入前200".to_string());

    guofeng_card_frame(BORDER_GOLD).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                GOLD_HI,
                egui::RichText::new(format!(
                    "专精：{} | 印记：{badge}",
                    p.profession.map(wire_profession_title).unwrap_or("未择业")
                ))
                .strong(),
            );
            ui.separator();
            let vigor_r = ui.colored_label(JADE_HI, format!("精力：{}/{}", p.current_vigor, p.max_vigor));
            crate::ui::guide::register_ui_anchor(ui.ctx(), "hud.vigor_bar", vigor_r.rect);
            ui.separator();
            ui.colored_label(
                SAFE_HI,
                format!("全服：{rank_str} | 当季分：{} | 实时加成：+{bonus_pct:.1}%", p.season_score),
            );
            ui.separator();
            ui.colored_label(TEXT_PRIMARY, format!("银两：{}", snap.silver));
        });
        ui.horizontal(|ui| {
            let craft_tab_r = ui.selectable_label(state.active_tab == LifeUiTab::Workbench, "工坊作业");
            crate::ui::guide::register_ui_anchor(ui.ctx(), "life.btn_craft", craft_tab_r.rect);
            if craft_tab_r.clicked() {
                state.active_tab = LifeUiTab::Workbench;
            }
            if ui
                .selectable_label(state.active_tab == LifeUiTab::Leaderboard, "四系排行榜")
                .clicked()
            {
                state.active_tab = LifeUiTab::Leaderboard;
                outbound.push(ClientMsg::Life(LifeCommand::QueryLeaderboard {
                    kind: state.selected_leaderboard_kind,
                    page: 1,
                    page_size: 20,
                }));
            }
            if ui
                .selectable_label(state.active_tab == LifeUiTab::Commissions, "仙坊代工委造")
                .clicked()
            {
                state.active_tab = LifeUiTab::Commissions;
                outbound.push(ClientMsg::Life(LifeCommand::QueryCommissions {
                    profession: None,
                    mine_only: false,
                }));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let learn_r = ui.small_button("择业/转修");
                crate::ui::guide::register_ui_anchor(ui.ctx(), "life.btn_learn", learn_r.rect);
                if learn_r.clicked() {
                    state.profession_modal_open = true;
                }
                if ui
                    .add_enabled(p.current_vigor >= 100, egui::Button::new("凝精灵符(-100精力)").small())
                    .clicked()
                {
                    outbound.push(ClientMsg::Life(LifeCommand::CraftVigorTalisman { count: 1 }));
                }
            });
        });
    });
}
