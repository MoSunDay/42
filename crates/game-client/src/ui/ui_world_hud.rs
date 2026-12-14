//! Pure-Rust WASM/Native `egui 0.36` Declarative-Skinned 4-Corner World HUD.
//!
//! - Top-Left: Hero 3D Portrait + HP/MP bars + Active Starter Pet + currency capsule (`Alt+W` attributes).
//! - Top-Right: Map title, Safe/PVP badge, sub-region/lord, `(X,Y)` coords, clickable `MapData` minimap & zoom (`Tab`/`Alt+M`).
//! - Bottom-Right: Collapsible Guofeng dock routing Bag(`Alt+E`)/Stats(`Alt+W`)/Pets(`Alt+R`)/Party(`Alt+T`)/Social(`Alt+B`)/Growth(`Alt+G`)/Maps/Market(`Alt+X`)/Sparring(`Alt+A`)/Hotkeys(`Alt+H`).
//! - Modals: Delegates 10-Map Teleport to [`super::ui_world_map_modal`] and Character Stats/Hotkeys to [`super::ui_char_stats`].

use game_data::{ClassId, GameData};
use shared_proto::{CharSnapshot, ClientMsg};
use xianforge_core::MapData;

use crate::assets::catalog::AssetCatalog;
use crate::ui::daily_checklist::{
    render_daily_checklist_entry, show_daily_checklist_window, DailyChecklistFilter,
};
use crate::ui::item_icon_cache::ItemIconCache;
use crate::ui::ui_char_stats::{class_short_badge, show_char_stats_window, show_hotkey_help_window};
use crate::ui::ui_settings::{show_system_settings_window, SystemSettingsState};
use crate::ui::ui_skin::{show_skinned_panel, skinned_button, UiSkinCache};
use crate::ui::ui_theme::{
    grade_color, render_stat_bar, BG_CARD, BG_INSET, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI,
    GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::ui_pet_capture_state::PetCaptureModalState;
use crate::ui::ui_pet_realm_hud::{
    paint_pet_realm_minimap_beacons, render_pet_realm_top_hud, PetRealmHudState,
};
use crate::ui::ui_world_map_modal::render_world_map_modal;

#[derive(Debug, Clone)]
pub enum WorldHudAction {
    WalkToTile(u16, u16),
    ZoomDelta(f32),
    ZoomReset,
    OpenBagTab(&'static str),
    TogglePets,
    ToggleParty,
    ToggleGrowth,
    ToggleLife,
    ToggleSocial,
    OpenSectHall,
    LogoutToLogin,
}

#[derive(Debug, Clone, Default)]
pub struct WorldHudUiState {
    pub map_is_pvp: bool,
    pub map_owner_guild: Option<String>,
    pub stats_open: bool,
    pub daily_checklist_open: bool,
    pub daily_checklist_filter: DailyChecklistFilter,
    pub world_map_open: bool,
    pub hotkey_help_open: bool,
    pub settings: SystemSettingsState,
    pub dock_collapsed: bool,
    pub pet_realm: PetRealmHudState,
    pub capture_ui: PetCaptureModalState,
}

pub struct WorldHudContext<'a> {
    pub char_snap: &'a CharSnapshot,
    pub game_data: &'a GameData,
    pub active_map_id: &'a str,
    pub active_map: Option<&'a MapData>,
    pub player_tile: (f32, f32),
    pub walk_dest_tile: Option<(u16, u16)>,
    pub peer_tiles: &'a [(f32, f32)],
    pub party_member_count: usize,
    pub has_party_invite: bool,
}

pub(crate) fn class_zh_name(id: ClassId) -> &'static str {
    match id {
        ClassId::Lingxu => "灵虚宫",
        ClassId::Tianjian => "天剑阁",
        ClassId::Xuanlei => "玄雷殿",
        ClassId::Jishi => "济世谷",
    }
}

pub(crate) fn calc_combat_power(snap: &CharSnapshot) -> u32 {
    let s = &snap.stats;
    (s.hp as f32 * 0.45
        + s.mp as f32 * 0.30
        + (s.patk + s.matk) as f32 * 2.1
        + (s.pdef + s.mdef) as f32 * 1.4
        + s.spd as f32 * 2.5)
        .round() as u32
}

fn map_title(data: &GameData, map_id: &str) -> String {
    data.maps
        .maps
        .iter()
        .find(|m| m.id == map_id)
        .map(|m| format!("{} · {}", m.id, m.name))
        .or_else(|| {
            data.maps
                .expansion_maps
                .iter()
                .find(|m| m.id == map_id)
                .map(|m| format!("{} · {}", m.id, m.name))
        })
        .unwrap_or_else(|| map_id.to_string())
}

/// Backward-compatible entry point rendering the 4-corner Pure-Rust World HUD & Map Teleport Modal.
pub fn show_world_rust_hud(
    ctx: &egui::Context,
    state: &mut WorldHudUiState,
    wctx: &WorldHudContext<'_>,
    outbound: &mut Vec<ClientMsg>,
    actions: &mut Vec<WorldHudAction>,
) {
    let mut local_skin = UiSkinCache::new();
    show_world_rust_hud_full(ctx, state, wctx, None, &mut local_skin, None, outbound, actions);
}

/// Backward-compatible entry point sharing declarative `assets/ui/*.yaml` 9-slice skins across World HUD.
pub fn show_world_rust_hud_with_catalog(
    ctx: &egui::Context,
    state: &mut WorldHudUiState,
    wctx: &WorldHudContext<'_>,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
    actions: &mut Vec<WorldHudAction>,
) {
    show_world_rust_hud_full(ctx, state, wctx, catalog, skin, None, outbound, actions);
}

/// Full-featured World HUD entry point with Hero 3D portrait cache, Alt+W stats modal & hotkey reference.
#[allow(clippy::too_many_arguments)]
pub fn show_world_rust_hud_full(
    ctx: &egui::Context,
    state: &mut WorldHudUiState,
    wctx: &WorldHudContext<'_>,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    mut icon_cache: Option<&mut ItemIconCache>,
    outbound: &mut Vec<ClientMsg>,
    actions: &mut Vec<WorldHudAction>,
) {
    let unit_rect = render_top_left_unit_frame(ctx, state, wctx, catalog, skin, icon_cache.as_deref_mut(), actions);
    render_daily_checklist_entry(
        ctx,
        &mut state.daily_checklist_open,
        unit_rect.bottom() + 6.0,
        wctx.game_data,
        wctx.char_snap,
        catalog,
        skin,
    );
    render_pet_realm_top_hud(ctx, &state.pet_realm, wctx, catalog, skin, outbound, actions);
    render_top_right_minimap_pod(ctx, state, wctx, catalog, skin, actions);
    render_bottom_right_dock(ctx, state, wctx, catalog, skin, outbound, actions);
    if state.stats_open {
        show_char_stats_window(ctx, &mut state.stats_open, wctx, catalog, skin, icon_cache, actions);
    }
    if state.daily_checklist_open {
        show_daily_checklist_window(
            ctx,
            &mut state.daily_checklist_open,
            &mut state.daily_checklist_filter,
            wctx.game_data,
            wctx.char_snap,
            wctx.active_map_id,
            catalog,
            skin,
            outbound,
        );
    }
    if state.settings.open {
        show_system_settings_window(ctx, &mut state.settings, &mut state.hotkey_help_open, catalog, skin, false, actions);
    }
    if state.hotkey_help_open {
        show_hotkey_help_window(ctx, &mut state.hotkey_help_open, catalog, skin);
    }
    if state.world_map_open {
        render_world_map_modal(ctx, state, wctx, catalog, skin, outbound, actions);
    } else {
        state.pet_realm.modal_status_queried = false;
    }
}

fn render_top_left_unit_frame(
    ctx: &egui::Context,
    state: &mut WorldHudUiState,
    wctx: &WorldHudContext<'_>,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    icon_cache: Option<&mut ItemIconCache>,
    actions: &mut Vec<WorldHudAction>,
) -> egui::Rect {
    let snap = wctx.char_snap;
    let sect_lbl = if snap.sect_chosen { class_zh_name(snap.class_id) } else { "散修·素衣" };
    let starter_pet = snap.pets.iter().find(|p| p.loadout_slot == Some(0)).or_else(|| snap.pets.first());

    let top_inset = crate::ui::ui_multi_tab_bar::active_top_tab_inset(ctx);
    let resp = egui::Area::new(egui::Id::new("xm_rust_world_unit_frame"))
        .anchor(egui::Align2::LEFT_TOP, egui::vec2(12.0, 12.0 + top_inset))
        .show(ctx, |ui| {
            show_skinned_panel(
                ui, skin, catalog, "ui_creator_rail_frame", egui::Margin::symmetric(10, 9),
                |ui, skin| {
                    ui.set_width(276.0);
                    ui.horizontal_top(|ui| {
                        // Hero Avatar Portrait (click opens Alt+W Character Attributes!)
                        let avatar_sz = egui::vec2(54.0, 54.0);
                        let (rect, av_resp) = ui.allocate_exact_size(avatar_sz, egui::Sense::click());
                        let tid = match (icon_cache, catalog) {
                            (Some(c), Some(cat)) => c.ensure_hero_portrait(ui.ctx(), cat, snap, 108),
                            _ => None,
                        };
                        let p = ui.painter();
                        p.rect_filled(rect, 7.0, BG_INSET);
                        if let Some(id) = tid {
                            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                            p.image(id, rect.shrink(1.5), uv, egui::Color32::WHITE);
                        } else {
                            p.text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                class_short_badge(snap.class_id),
                                egui::FontId::proportional(20.0),
                                GOLD_HI,
                            );
                        }
                        p.rect_stroke(
                            rect,
                            7.0,
                            egui::Stroke::new(1.5, if av_resp.hovered() { GOLD_HI } else { BORDER_GOLD }),
                            egui::StrokeKind::Inside,
                        );
                        // Small class badge seal at bottom-right of portrait
                        let badge_rect = egui::Rect::from_min_size(
                            egui::pos2(rect.max.x - 16.0, rect.max.y - 15.0),
                            egui::vec2(15.0, 14.0),
                        );
                        p.rect_filled(badge_rect, 3.0, egui::Color32::from_rgba_unmultiplied(12, 18, 34, 225));
                        p.text(
                            badge_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            class_short_badge(snap.class_id),
                            egui::FontId::proportional(9.5),
                            GOLD_HI,
                        );
                        if av_resp.on_hover_text("点击查看人物属性 (Alt+W)").clicked() {
                            state.stats_open = !state.stats_open;
                        }

                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.set_width(214.0);
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(&snap.name).size(13.0).strong().color(GOLD_HI));
                                ui.label(egui::RichText::new(sect_lbl).size(10.0).color(JADE_HI));
                                if let Some(ref g) = snap.guild_name {
                                    ui.label(egui::RichText::new(format!("[{g}]")).size(9.5).color(SAFE_HI));
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let lbl = if state.stats_open { "收起" } else { "属性" };
                                    if skinned_button(
                                        ui, skin, catalog, "ui_btn_jade_9slice", None, None,
                                        lbl, egui::vec2(40.0, 20.0), TEXT_PRIMARY, 10.0, true,
                                    )
                                    .on_hover_text("人物属性面板 (Alt+W)")
                                    .clicked()
                                    {
                                        state.stats_open = !state.stats_open;
                                    }
                                });
                            });
                            render_stat_bar(ui, "气血", snap.stats.hp, snap.stats.hp.max(1), egui::Color32::from_rgb(198, 52, 62), 210.0);
                            ui.add_space(2.0);
                            render_stat_bar(ui, "法力", snap.stats.mp, snap.stats.mp.max(1), egui::Color32::from_rgb(44, 118, 212), 210.0);
                        });
                    });

                    if let Some(pet) = starter_pet {
                        ui.add_space(4.0);
                        let resp = egui::Frame::new()
                            .fill(BG_CARD)
                            .stroke(egui::Stroke::new(0.8, grade_color(pet.grade).linear_multiply(0.75)))
                            .corner_radius(egui::CornerRadius::same(5))
                            .inner_margin(egui::Margin::symmetric(6, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!("参战 · {}[{}]", pet.name, pet.grade.zh_name()))
                                            .size(11.0)
                                            .color(grade_color(pet.grade)),
                                    );
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(
                                            egui::RichText::new(format!("资{} · 血{}", pet.aptitude, pet.stats.hp))
                                                .size(10.0)
                                                .color(TEXT_SECONDARY),
                                        );
                                    });
                                });
                            })
                            .response
                            .interact(egui::Sense::click());
                        if resp.on_hover_text("点击打开召唤兽面板 (Alt+R)").clicked() {
                            actions.push(WorldHudAction::TogglePets);
                        }
                    }

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("银两 {}", snap.silver)).size(10.5).color(GOLD_HI));
                        ui.separator();
                        ui.label(egui::RichText::new(format!("定灵玉 {}", snap.spirit_anchor_jades)).size(10.5).color(JADE_HI));
                        if snap.burn_renewal_elixirs > 0 {
                            ui.separator();
                            ui.label(egui::RichText::new(format!("灵药 {}", snap.burn_renewal_elixirs)).size(10.5).color(EMBER_HI));
                        }
                    });
                },
            );
        });
    resp.response.rect
}

fn render_top_right_minimap_pod(
    ctx: &egui::Context,
    state: &mut WorldHudUiState,
    wctx: &WorldHudContext<'_>,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    actions: &mut Vec<WorldHudAction>,
) {
    let (tx, ty) = wctx.player_tile;
    let region = wctx.active_map.and_then(|m| {
        let gx = tx.round().clamp(0.0, m.width.saturating_sub(1) as f32) as usize;
        let gy = ty.round().clamp(0.0, m.height.saturating_sub(1) as f32) as usize;
        m.region_at(gx, gy).map(|r| r.name.as_str())
    });

    let top_inset = crate::ui::ui_multi_tab_bar::active_top_tab_inset(ctx);
    egui::Area::new(egui::Id::new("xm_rust_world_minimap_pod"))
        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, 12.0 + top_inset))
        .show(ctx, |ui| {
            show_skinned_panel(
                ui, skin, catalog, "ui_creator_rail_frame", egui::Margin::symmetric(12, 10),
                |ui, skin| {
                    ui.set_width(196.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(map_title(wctx.game_data, wctx.active_map_id)).size(12.5).strong().color(GOLD_HI));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let (z_txt, z_col) = if state.map_is_pvp { ("[PVP]", PVP_HI) } else { ("[安全]", SAFE_HI) };
                            ui.label(egui::RichText::new(z_txt).size(10.0).strong().color(z_col));
                        });
                    });
                    ui.horizontal(|ui| {
                        let sub = state
                            .map_owner_guild
                            .as_ref()
                            .map(|l| format!("领主·{l}"))
                            .or_else(|| region.map(str::to_string))
                            .unwrap_or_else(|| if state.map_is_pvp { "帮派领地" } else { "安全修仙域" }.into());
                        ui.label(egui::RichText::new(sub).size(10.5).color(TEXT_SECONDARY));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(egui::RichText::new(format!("({}, {})", tx.round() as i32, ty.round() as i32)).size(10.5).color(JADE_HI));
                        });
                    });

                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(196.0, 106.0), egui::Sense::click());
                    let anim_secs = ctx.input(|i| i.time);
                    paint_interactive_minimap(ui.painter(), rect, wctx, &state.pet_realm, anim_secs);
                    if resp.clicked() {
                        if let (Some(pos), Some(map)) = (resp.interact_pointer_pos(), wctx.active_map) {
                            let nx = ((pos.x - rect.min.x) / rect.width().max(1.0)).clamp(0.0, 1.0);
                            let ny = ((pos.y - rect.min.y) / rect.height().max(1.0)).clamp(0.0, 1.0);
                            let gx = (nx * map.width.saturating_sub(1) as f32).round() as u16;
                            let gy = (ny * map.height.saturating_sub(1) as f32).round() as u16;
                            actions.push(WorldHudAction::WalkToTile(gx, gy));
                        }
                    }
                    resp.on_hover_text("点击小地图任意位置自动寻路（Tab / Alt+M 开关大地图）");

                    if let Some((dx, dy)) = wctx.walk_dest_tile {
                        ui.label(egui::RichText::new(format!("寻路前往 ({dx}, {dy})")).size(10.0).color(GOLD_HI));
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "地图传送", egui::vec2(78.0, 24.0), GOLD_HI, 11.0, true)
                            .on_hover_text("打开世界地图传送 (Tab / Alt+M)")
                            .clicked()
                        {
                            state.world_map_open = !state.world_map_open;
                        }
                        if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "+", egui::vec2(26.0, 24.0), TEXT_PRIMARY, 12.0, true).clicked() {
                            actions.push(WorldHudAction::ZoomDelta(-0.9));
                        }
                        if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, "-", egui::vec2(26.0, 24.0), TEXT_PRIMARY, 12.0, true).clicked() {
                            actions.push(WorldHudAction::ZoomDelta(0.9));
                        }
                        if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, Some("ui_emblem_reset"), "复位", egui::vec2(54.0, 24.0), JADE_HI, 10.5, true).clicked() {
                            actions.push(WorldHudAction::ZoomReset);
                        }
                    });
                },
            );
        });
}

fn paint_interactive_minimap(
    p: &egui::Painter,
    rect: egui::Rect,
    wctx: &WorldHudContext<'_>,
    pet_realm: &PetRealmHudState,
    anim_secs: f64,
) {
    p.rect_filled(rect, 5.0, BG_INSET);
    let Some(map) = wctx.active_map else {
        p.rect_stroke(rect, 5.0, egui::Stroke::new(1.0, BORDER_SUBTLE), egui::StrokeKind::Inside);
        return;
    };
    let (mw, mh) = (map.width.max(1) as f32, map.height.max(1) as f32);
    let (cols, rows) = (32usize, 20usize);
    let (cw, ch) = (rect.width() / cols as f32, rect.height() / rows as f32);
    for ry in 0..rows {
        let my = (((ry as f32 + 0.5) / rows as f32 * mh) as usize).min(map.height - 1);
        for rx in 0..cols {
            let mx = (((rx as f32 + 0.5) / cols as f32 * mw) as usize).min(map.width - 1);
            let col = if map.is_walkable(mx, my) {
                egui::Color32::from_rgb(24, 38, 56)
            } else {
                egui::Color32::from_rgb(13, 18, 30)
            };
            let cell = egui::Rect::from_min_size(
                egui::pos2(rect.min.x + rx as f32 * cw, rect.min.y + ry as f32 * ch),
                egui::vec2(cw + 0.5, ch + 0.5),
            );
            p.rect_filled(cell, 0.0, col);
        }
    }
    let to_pt = |gx: f32, gy: f32| {
        egui::pos2(
            rect.min.x + (gx / mw).clamp(0.0, 1.0) * rect.width(),
            rect.min.y + (gy / mh).clamp(0.0, 1.0) * rect.height(),
        )
    };
    for prop in map.props.iter().filter(|pr| pr.asset_id.starts_with("npc_")) {
        p.circle_filled(to_pt(prop.x as f32, prop.y as f32), 2.3, GOLD_HI);
    }
    for mk in map.markers.iter().filter(|m| m.kind == "portal") {
        p.circle_filled(to_pt(mk.x as f32, mk.y as f32), 3.0, SAFE_HI);
    }
    for &(px, py) in wctx.peer_tiles {
        p.circle_filled(to_pt(px, py), 2.4, JADE_HI);
    }
    if wctx.active_map_id == wctx.game_data.pet_realm.map_id {
        paint_pet_realm_minimap_beacons(p, rect, mw, mh, pet_realm, anim_secs);
    }
    let self_pt = to_pt(wctx.player_tile.0, wctx.player_tile.1);
    if let Some((dx, dy)) = wctx.walk_dest_tile {
        let dst_pt = to_pt(dx as f32, dy as f32);
        p.line_segment([self_pt, dst_pt], egui::Stroke::new(1.2, GOLD_HI.linear_multiply(0.75)));
        p.circle_stroke(dst_pt, 3.2, egui::Stroke::new(1.2, GOLD_HI));
    }
    p.circle_filled(self_pt, 3.6, EMBER_HI);
    p.circle_stroke(self_pt, 4.2, egui::Stroke::new(1.2, GOLD_HI));
    p.rect_stroke(rect, 5.0, egui::Stroke::new(1.0, BORDER_GOLD.linear_multiply(0.65)), egui::StrokeKind::Inside);
}

fn render_bottom_right_dock(
    ctx: &egui::Context,
    state: &mut WorldHudUiState,
    wctx: &WorldHudContext<'_>,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
    actions: &mut Vec<WorldHudAction>,
) {
    egui::Area::new(egui::Id::new("xm_rust_world_dock"))
        .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-12.0, -12.0))
        .show(ctx, |ui| {
            show_skinned_panel(
                ui, skin, catalog, "ui_creator_bar_frame", egui::Margin::symmetric(10, 7),
                |ui, skin| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        if !state.dock_collapsed {
                            let dock_btn = |ui: &mut egui::Ui, skin: &mut UiSkinCache, lbl: &str, tip: &str, col: egui::Color32, w: f32| {
                                skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, lbl, egui::vec2(w, 28.0), col, 11.5, true)
                                    .on_hover_text(tip)
                            };
                            let anchor_ctx = ui.ctx().clone();
                            let reg = |id: &str, r: egui::Response| -> egui::Response {
                                crate::ui::guide::register_ui_anchor(&anchor_ctx, id, r.rect);
                                r
                            };
                            if reg("hud.btn_bag", dock_btn(ui, skin, "行囊", "物品行囊与当前穿戴装备 (Alt+E)", TEXT_PRIMARY, 46.0)).clicked() { actions.push(WorldHudAction::OpenBagTab("bag")); }
                            if reg("hud.btn_stats", dock_btn(ui, skin, "属性", "人物属性面板 (Alt+W)", GOLD_HI, 46.0)).clicked() { state.stats_open = !state.stats_open; }
                            if reg("hud.btn_pets", dock_btn(ui, skin, "灵兽", "宠物与召唤兽 (Alt+R)", TEXT_PRIMARY, 46.0)).clicked() { actions.push(WorldHudAction::TogglePets); }
                            let party_lbl = if wctx.has_party_invite {
                                "组队●".to_string()
                            } else if wctx.party_member_count > 0 {
                                format!("队({}/5)", wctx.party_member_count)
                            } else {
                                "组队".to_string()
                            };
                            let pw = if wctx.party_member_count > 0 { 58.0 } else { 48.0 };
                            if reg("hud.btn_party", dock_btn(ui, skin, &party_lbl, "队伍与阵法 (Alt+T)", if wctx.has_party_invite { GOLD_HI } else { TEXT_PRIMARY }, pw)).clicked() {
                                actions.push(WorldHudAction::ToggleParty);
                            }
                            if reg("hud.btn_growth", dock_btn(ui, skin, "养成", "装备养成 / 打造 / 天赋 (Alt+G / Alt+C)", TEXT_PRIMARY, 46.0)).clicked() { actions.push(WorldHudAction::ToggleGrowth); }
                            if reg("hud.btn_life", dock_btn(ui, skin, "百艺", "仙工百艺 · 生活技能/精力/榜单/代工", JADE_HI, 46.0)).clicked() { actions.push(WorldHudAction::ToggleLife); }
                            if reg("hud.btn_social", dock_btn(ui, skin, "仙盟", "帮派与仙盟 / 活动 (Alt+B / Alt+Q)", TEXT_PRIMARY, 46.0)).clicked() { actions.push(WorldHudAction::ToggleSocial); }
                            if reg("hud.btn_map", dock_btn(ui, skin, "传送", "世界地图传送 (Tab / Alt+M)", JADE_HI, 46.0)).clicked() { state.world_map_open = !state.world_map_open; }
                            if reg("hud.btn_market", dock_btn(ui, skin, "交易", "全品类交易行 (Alt+X)", GOLD_HI, 46.0)).clicked() { actions.push(WorldHudAction::OpenBagTab("market")); }
                            if reg("hud.btn_spar", dock_btn(ui, skin, "切磋", "打开论道演武选星对话 (Alt+A)", EMBER_HI, 46.0)).clicked() {
                                outbound.push(crate::ui::challenge_tier_state::build_open_dialogue_msg(
                                    game_data::DialogueChallengeKind::DaoSparring,
                                    wctx.active_map_id,
                                    None,
                                    None,
                                ));
                            }
                            if reg("hud.btn_settings", dock_btn(ui, skin, "设置", "系统设置 (Alt+S)", TEXT_PRIMARY, 42.0)).clicked() {
                                state.settings.open = !state.settings.open;
                            }
                            if dock_btn(ui, skin, "键位", "查看神武快捷键一览 (Alt+H)", TEXT_SECONDARY, 42.0).clicked() {
                                state.hotkey_help_open = !state.hotkey_help_open;
                            }
                            if !wctx.char_snap.sect_chosen {
                                let sr = skinned_button(
                                    ui, skin, catalog, "ui_btn_cta_gold_9slice", Some("ui_btn_cta_gold_hover_9slice"),
                                    Some("ui_emblem_sword_crest"), "拜师", egui::vec2(64.0, 28.0), GOLD_HI, 11.5, true,
                                );
                                crate::ui::guide::register_ui_anchor(ui.ctx(), "hud.sect_hall", sr.rect);
                                if sr.clicked() {
                                    actions.push(WorldHudAction::OpenSectHall);
                                }
                            }
                        }
                        let col_lbl = if state.dock_collapsed { "< 展开" } else { ">" };
                        let cw = if state.dock_collapsed { 58.0 } else { 28.0 };
                        if skinned_button(ui, skin, catalog, "ui_btn_jade_9slice", None, None, col_lbl, egui::vec2(cw, 28.0), TEXT_SECONDARY, 11.0, true).clicked() {
                            state.dock_collapsed = !state.dock_collapsed;
                        }
                    });
                },
            );
        });
}
