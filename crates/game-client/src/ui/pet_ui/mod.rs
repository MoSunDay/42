//! Modular 20x Guofeng Summoned Beast (召唤兽) Workbench UI Suite.
//!
//! Splits the flagship pet system cleanly across high-cohesion files (each `<= 400` lines):
//! - `roster_panel.rs`: Role-filtered carried list with carved jade medallions & status ribbons
//! - `stage_panel.rs`: 360° drag-rotatable Daoist Formation stage + grade seal + loadout controls
//! - `detail_panel.rs`: 6-axis Bagua radar + 3-factor rating bar + aptitude & speed tuning gauges
//! - `skill_matrix.rs`: 9-slot carved jade skill matrix + rich skill tooltips + icon book shelf
//! - `tab_fusion.rs`: Dual-portrait Fusion Altar + 65/35 odds chart + dual-pet radar + skill pool
//! - `tab_codex_med.rs`: 32-species illustrated Museum Codex + Medicine step-decay bar chart

pub mod detail_panel;
pub mod roster_panel;
pub mod skill_matrix;
pub mod stage_panel;
pub mod tab_codex_med;
pub mod tab_fusion;

use game_data::Grade;
use shared_proto::ClientMsg;

use crate::assets::catalog::AssetCatalog;
use crate::ui::item_icon_cache::ItemIconCache;
use crate::ui::pet_workbench::{PetWorkbenchState, PetWorkbenchTab};
use crate::ui::typography::{rich_caption, rich_heading_in, rich_numeric_in};
use crate::ui::ui_guofeng_art::{paint_empty_state_medallion, paint_modal_scroll_header};
use crate::ui::ui_pet_subtabs::{render_burn_modal, render_release_modal};
use crate::ui::ui_skin::{show_skinned_panel, UiSkinCache};
use crate::ui::ui_theme::{
    BG_INSET, BORDER_GOLD, BORDER_SUBTLE, GOLD_HI, JADE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};

/// Shared rendering services passed through the Pet Workbench hierarchy (supports both full GPU/WASM
/// `ItemIconCache` + `UiSkinCache` and headless fallback closures for unit tests).
pub struct PetUiServices<'a, F>
where
    F: FnMut(&str, Grade, u32) -> Option<egui::TextureId>,
{
    pub catalog: Option<&'a AssetCatalog>,
    pub icon_cache: Option<&'a mut ItemIconCache>,
    pub fallback_lookup: &'a mut F,
}

impl<F> PetUiServices<'_, F>
where
    F: FnMut(&str, Grade, u32) -> Option<egui::TextureId>,
{
    /// Resolve a high-definition adaptive 3/4 pet portrait texture.
    pub fn pet_portrait(&mut self, ctx: &egui::Context, asset_id: &str, grade: Grade, size: u32) -> Option<egui::TextureId> {
        if let (Some(cache), Some(cat)) = (self.icon_cache.as_deref_mut(), self.catalog) {
            if let Some(tid) = cache.ensure_pet_portrait(ctx, cat, asset_id, grade, size) {
                return Some(tid);
            }
        }
        (self.fallback_lookup)(asset_id, grade, size)
    }

    /// Resolve a 360-degree rotatable transparent pet figure for the Daoist Formation showcase stage.
    pub fn pet_turntable(&mut self, ctx: &egui::Context, asset_id: &str, grade: Grade, yaw_deg: f32, size: u32) -> Option<egui::TextureId> {
        if let (Some(cache), Some(cat)) = (self.icon_cache.as_deref_mut(), self.catalog) {
            if let Some(tid) = cache.ensure_pet_turntable(ctx, cat, asset_id, grade, yaw_deg, size) {
                return Some(tid);
            }
        }
        (self.fallback_lookup)(asset_id, grade, size)
    }

    /// Resolve any of the 86 procedural Guofeng SDF pet skill badges (`p_*` / `sp_*`).
    pub fn pet_skill_icon(&mut self, ctx: &egui::Context, skill_id: &str, size: u32) -> Option<egui::TextureId> {
        if let Some(cache) = self.icon_cache.as_deref_mut() {
            return cache.ensure_pet_skill_icon(ctx, skill_id, size);
        }
        None
    }

    /// Resolve an item / medicine procedural asset icon.
    pub fn asset_icon(&mut self, ctx: &egui::Context, asset_id: &str, grade: Grade, size: u32) -> Option<egui::TextureId> {
        if let (Some(cache), Some(cat)) = (self.icon_cache.as_deref_mut(), self.catalog) {
            return cache.ensure_asset_icon(ctx, cat, asset_id, grade, size);
        }
        (self.fallback_lookup)(asset_id, grade, size)
    }
}

/// Full 20x Guofeng Summoned Beast Workbench Window (skinned or classic frame).
#[allow(clippy::too_many_arguments)]
pub fn show_pet_workbench_full<F>(
    ctx: &egui::Context,
    open: &mut bool,
    state: &mut PetWorkbenchState,
    catalog: Option<&AssetCatalog>,
    mut skin: Option<&mut UiSkinCache>,
    icon_cache: Option<&mut ItemIconCache>,
    fallback_lookup: &mut F,
    outbound: &mut Vec<ClientMsg>,
) where
    F: FnMut(&str, Grade, u32) -> Option<egui::TextureId>,
{
    if !*open {
        return;
    }
    let mut services = PetUiServices {
        catalog,
        icon_cache,
        fallback_lookup,
    };
    let mut close_req = false;

    egui::Window::new("仙盟问道 · 召唤兽")
        .title_bar(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .collapsible(false)
        .resizable(false)
        .fixed_size(egui::vec2(944.0, 616.0))
        .frame(egui::Frame::NONE)
        .show(ctx, |ui| {
            let mut paint_body = |ui: &mut egui::Ui, skin_opt: Option<&mut UiSkinCache>| {
                ui.set_min_size(egui::vec2(916.0, 588.0));
                if let Some(sk) = skin_opt {
                    if paint_modal_scroll_header(
                        ui,
                        sk,
                        catalog,
                        "ui_icon_pet",
                        "灵兽玉阙 · 召唤兽",
                        "360° 灵姿玉台 · 六维八卦战图 · 九格玉简徽章 · 炼妖古炉",
                        916.0,
                    ) {
                        close_req = true;
                    }
                } else {
                    ui.horizontal(|ui| {
                        ui.label(rich_heading_in(ui.ctx(), "灵兽玉阙 · 召唤兽", 15.0, GOLD_HI));
                        ui.label(rich_caption("六维战图 · 九格玉简 · 炼妖古炉").size(10.5));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("关闭").clicked() {
                                close_req = true;
                            }
                        });
                    });
                    ui.separator();
                }

                // Sculpted Tab Bar + Resource Counters
                render_workbench_tab_bar(ui, state);
                if !state.feedback_banner.is_empty() {
                    ui.add_space(2.0);
                    egui::Frame::new()
                        .fill(egui::Color32::from_rgba_unmultiplied(46, 36, 16, 185))
                        .stroke(egui::Stroke::new(0.8, BORDER_GOLD.linear_multiply(0.75)))
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.colored_label(GOLD_HI, &state.feedback_banner);
                        });
                }
                ui.add_space(5.0);

                match state.active_tab {
                    PetWorkbenchTab::RosterAndSkills => {
                        render_roster_and_detail_tab(ui, state, &mut services, outbound);
                    }
                    PetWorkbenchTab::FusionFurnace => {
                        tab_fusion::render_fusion_tab_20x(ui, state, &mut services, outbound);
                    }
                    PetWorkbenchTab::SpeciesCodex => {
                        tab_codex_med::render_codex_tab_20x(ui, state, &mut services);
                    }
                    PetWorkbenchTab::BattleMedicines => {
                        tab_codex_med::render_medicines_tab_20x(ui, state, &mut services);
                    }
                }
            };

            if let Some(sk) = skin.as_deref_mut() {
                show_skinned_panel(
                    ui,
                    sk,
                    catalog,
                    "ui_login_card_frame",
                    egui::Margin::symmetric(14, 12),
                    |ui, sk_inner| paint_body(ui, Some(sk_inner)),
                );
            } else {
                egui::Frame::new()
                    .fill(egui::Color32::from_rgba_unmultiplied(12, 19, 32, 244))
                    .stroke(egui::Stroke::new(1.3, BORDER_GOLD))
                    .corner_radius(9.0)
                    .inner_margin(egui::Margin::symmetric(14, 12))
                    .show(ui, |ui| paint_body(ui, None));
            }
        });

    if close_req {
        *open = false;
    }
    if state.burn_modal.is_some() {
        render_burn_modal(ctx, state, outbound);
    }
    if state.release_confirm_pet_id.is_some() {
        render_release_modal(ctx, state, outbound);
    }
}

fn render_workbench_tab_bar(ui: &mut egui::Ui, state: &mut PetWorkbenchState) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let tabs = [
            (PetWorkbenchTab::RosterAndSkills, "召唤兽", None),
            (PetWorkbenchTab::FusionFurnace, "炼妖合宠", Some("pets.tab_fusion")),
            (PetWorkbenchTab::SpeciesCodex, "灵兽图鉴", None),
            (PetWorkbenchTab::BattleMedicines, "战备药囊", None),
        ];
        for (tab, lbl, anchor) in tabs {
            let active = state.active_tab == tab;
            let btn = egui::Button::new(
                egui::RichText::new(lbl)
                    .size(12.0)
                    .strong()
                    .color(if active { GOLD_HI } else { TEXT_PRIMARY }),
            )
            .fill(if active {
                egui::Color32::from_rgba_unmultiplied(54, 42, 20, 232)
            } else {
                BG_INSET
            })
            .stroke(egui::Stroke::new(
                if active { 1.25 } else { 0.85 },
                if active { BORDER_GOLD } else { BORDER_SUBTLE },
            ))
            .corner_radius(5.0)
            .min_size(egui::vec2(84.0, 26.0));
            let resp = ui.add(btn);
            if let Some(a) = anchor {
                crate::ui::guide::register_ui_anchor(ui.ctx(), a, resp.rect);
            }
            if resp.clicked() {
                state.active_tab = tab;
            }
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let books_total: u32 = state.skill_books().iter().map(|b| b.count).sum();
            ui.label(rich_numeric_in(ui.ctx(), format!("灵诀 {books_total} 册"), 11.0, JADE_HI));
            ui.colored_label(TEXT_SECONDARY, "·");
            ui.label(rich_numeric_in(
                ui.ctx(),
                format!("化灵丹 ×{}", state.upgrade_pill_count()),
                11.0,
                GOLD_HI,
            ));
        });
    });
}

fn render_roster_and_detail_tab<F>(
    ui: &mut egui::Ui,
    state: &mut PetWorkbenchState,
    services: &mut PetUiServices<'_, F>,
    outbound: &mut Vec<ClientMsg>,
) where
    F: FnMut(&str, Grade, u32) -> Option<egui::TextureId>,
{
    ui.horizontal_top(|ui| {
        roster_panel::render_pet_roster_column(ui, state, services);
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.set_min_width(666.0);
            if let Some(card) = state.selected_pet_card() {
                ui.horizontal_top(|ui| {
                    stage_panel::render_pet_stage_panel(ui, state, &card, services, outbound);
                    ui.add_space(8.0);
                    detail_panel::render_pet_telemetry_panel(ui, state, &card);
                });
                ui.add_space(6.0);
                skill_matrix::render_pet_skill_matrix_and_actions(ui, state, &card, services, outbound);
            } else {
                paint_empty_state_medallion(
                    ui,
                    656.0,
                    480.0,
                    "兽",
                    "灵兽玉台虚席以待",
                    "在左侧名册点选一只召唤兽，即可旋转 360° 观赏灵姿、查阅六维八卦战图与九格玉简技能阵；尚未契约可前往「万灵栖境」捉宠。",
                    None,
                );
            }
        });
    });
}
