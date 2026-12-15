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
    render_daily_checklist_entry, show_daily_checklist_window_ex, DailyChecklistFilter,
    DailyUiAction,
};
use crate::ui::item_icon_cache::ItemIconCache;
use crate::ui::ui_char_stats::{class_short_badge, show_char_stats_window, show_hotkey_help_window};
use crate::ui::ui_settings::{show_system_settings_window, SystemSettingsState};
use crate::rendering::portrait_studio::PortraitTheme;
use crate::ui::ui_portrait_frame::{paint_guofeng_portrait_frame, PortraitFrameShape, PortraitFrameSpec};
use crate::ui::typography::{rich_heading, rich_numeric};
use crate::ui::ui_skin::{paint_inline_emblem, show_skinned_panel, skinned_button, UiSkinCache};
use crate::ui::ui_theme::{
    grade_color, render_stat_bar, BG_CARD, EMBER_HI,
    GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::ui_pet_capture_state::PetCaptureModalState;
use crate::ui::ui_pet_realm_hud::{render_pet_realm_top_hud, PetRealmHudState};
use crate::ui::world_map::minimap_painter::paint_xianxia_minimap;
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
    OpenNpcRoster,
    DailyAction(DailyUiAction),
}

#[derive(Debug, Clone, Default)]
pub struct WorldHudUiState {
    pub map_is_pvp: bool,
    pub map_owner_guild: Option<String>,
    pub stats_open: bool,
    pub daily_checklist_open: bool,
    pub daily_checklist_filter: DailyChecklistFilter,
    pub daily_selected_id: Option<String>,
    pub daily_tracked_id: Option<String>,
    pub npc_talks_today: (u8, u8),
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


const LEFT_HUD_STACK_BOTTOM_KEY: &str = "xm_world_left_hud_bottom_y";
const RIGHT_HUD_STACK_BOTTOM_KEY: &str = "xm_world_right_hud_bottom_y";

/// Store bottom-Y of the top-left HUD stack (Hero + Daily Checklist) so Life HUD docks cleanly below.
pub fn set_left_hud_stack_bottom(ctx: &egui::Context, y: f32) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(LEFT_HUD_STACK_BOTTOM_KEY), y));
}

/// Read bottom-Y of the top-left HUD stack (fallback accounts for multi-tab bar inset).
pub fn left_hud_stack_bottom(ctx: &egui::Context) -> f32 {
    let fallback = 186.0 + crate::ui::ui_multi_tab_bar::active_top_tab_inset(ctx);
    ctx.data(|d| d.get_temp::<f32>(egui::Id::new(LEFT_HUD_STACK_BOTTOM_KEY))).unwrap_or(fallback)
}

/// Store bottom-Y of the top-right Minimap Pod so XianGuide Tracker docks cleanly below.
pub fn set_right_hud_stack_bottom(ctx: &egui::Context, y: f32) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(RIGHT_HUD_STACK_BOTTOM_KEY), y));
}

/// Read bottom-Y of the top-right Minimap Pod (fallback accounts for multi-tab bar inset).
pub fn right_hud_stack_bottom(ctx: &egui::Context) -> f32 {
    let fallback = 204.0 + crate::ui::ui_multi_tab_bar::active_top_tab_inset(ctx);
    ctx.data(|d| d.get_temp::<f32>(egui::Id::new(RIGHT_HUD_STACK_BOTTOM_KEY))).unwrap_or(fallback)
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
    let daily_rect = render_daily_checklist_entry(
        ctx,
        &mut state.daily_checklist_open,
        unit_rect.bottom() + 6.0,
        wctx.game_data,
        wctx.char_snap,
        catalog,
        skin,
    );
    set_left_hud_stack_bottom(ctx, daily_rect.bottom().max(unit_rect.bottom()) + 6.0);
    render_pet_realm_top_hud(ctx, &state.pet_realm, wctx, catalog, skin, outbound, actions);
    let minimap_rect = render_top_right_minimap_pod(ctx, state, wctx, catalog, skin, actions);
    set_right_hud_stack_bottom(ctx, minimap_rect.bottom() + 6.0);
    crate::ui::ui_bottom_dock::render_iconized_bottom_dock(ctx, state, wctx, catalog, skin, outbound, actions);
    if state.stats_open {
        show_char_stats_window(ctx, &mut state.stats_open, wctx, catalog, skin, icon_cache, actions);
    }
    if state.daily_checklist_open {
        let mut daily_actions = Vec::new();
        show_daily_checklist_window_ex(
            ctx,
            &mut state.daily_checklist_open,
            &mut state.daily_checklist_filter,
            &mut state.daily_selected_id,
            state.daily_tracked_id.as_deref(),
            state.npc_talks_today,
            wctx.game_data,
            wctx.char_snap,
            wctx.active_map_id,
            catalog,
            skin,
            outbound,
            &mut daily_actions,
        );
        for da in daily_actions {
            actions.push(WorldHudAction::DailyAction(da));
        }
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
    mut icon_cache: Option<&mut ItemIconCache>,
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
                ui, skin, catalog, "ui_skin_ink_mist", egui::Margin::symmetric(10, 9),
                |ui, skin| {
                    ui.set_width(276.0);
                    ui.horizontal_top(|ui| {
                        // Hero 3/4 Bust Portrait inside Carved Octagonal Jade Frame (click opens Alt+W)
                        let hero_theme = PortraitTheme::from_class_id(snap.class_id, snap.sect_chosen);
                        let hero_tid = match (icon_cache.as_deref_mut(), catalog) {
                            (Some(c), Some(cat)) => c.ensure_hero_portrait(ui.ctx(), cat, snap, 128),
                            _ => None,
                        };
                        let av_resp = paint_guofeng_portrait_frame(
                            ui,
                            hero_tid,
                            PortraitFrameSpec {
                                size: 58.0,
                                shape: PortraitFrameShape::OctagonJade,
                                theme: hero_theme,
                                grade: None,
                                badge: Some(class_short_badge(snap.class_id)),
                                fallback_glyph: class_short_badge(snap.class_id),
                                burn_active: snap.equipment.iter().any(|e| e.burn_active),
                                clickable: true,
                            },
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
                                    let pet_aid = wctx
                                        .game_data
                                        .pet(&pet.archetype_id)
                                        .map(|a| a.asset_id.as_str())
                                        .unwrap_or("pet_paopao");
                                    let pet_tid = match (icon_cache.as_deref_mut(), catalog) {
                                        (Some(c), Some(cat)) => c.ensure_pet_portrait(ui.ctx(), cat, pet_aid, pet.grade, 96),
                                        _ => None,
                                    };
                                    paint_guofeng_portrait_frame(
                                        ui,
                                        pet_tid,
                                        PortraitFrameSpec {
                                            size: 32.0,
                                            shape: PortraitFrameShape::CircularMedallion,
                                            theme: PortraitTheme::SpiritPet(pet.grade),
                                            grade: Some(pet.grade),
                                            badge: Some(pet.grade.zh_name()),
                                            fallback_glyph: "灵",
                                            burn_active: pet.burn_active,
                                            clickable: false,
                                        },
                                    );
                                    ui.label(
                                        egui::RichText::new(format!("参战 · {}", pet.name))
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
                        ui.add_space(4.0);
                        ui.spacing_mut().item_spacing.x = 5.0;
                        paint_inline_emblem(ui, skin, catalog, "ui_icon_silver", 14.0);
                        ui.label(rich_numeric(format!("{}", snap.silver), GOLD_HI).size(11.0));
                        ui.add_space(6.0);
                        paint_inline_emblem(ui, skin, catalog, "ui_icon_jade", 14.0);
                        ui.label(rich_numeric(format!("{}", snap.spirit_anchor_jades), JADE_HI).size(11.0));
                        if snap.burn_renewal_elixirs > 0 {
                            ui.add_space(6.0);
                            ui.label(rich_numeric(format!("药{}", snap.burn_renewal_elixirs), EMBER_HI).size(10.5));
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
) -> egui::Rect {
    let (tx, ty) = wctx.player_tile;
    let region = wctx.active_map.and_then(|m| {
        let gx = tx.round().clamp(0.0, m.width.saturating_sub(1) as f32) as usize;
        let gy = ty.round().clamp(0.0, m.height.saturating_sub(1) as f32) as usize;
        m.region_at(gx, gy).map(|r| r.name.as_str())
    });

    let top_inset = crate::ui::ui_multi_tab_bar::active_top_tab_inset(ctx);
    let resp = egui::Area::new(egui::Id::new("xm_rust_world_minimap_pod"))
        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, 12.0 + top_inset))
        .show(ctx, |ui| {
            show_skinned_panel(
                ui, skin, catalog, "ui_skin_ink_mist", egui::Margin::symmetric(11, 9),
                |ui, skin| {
                    ui.set_width(196.0);
                    ui.horizontal(|ui| {
                        ui.label(rich_heading(map_title(wctx.game_data, wctx.active_map_id)).size(13.0).color(GOLD_HI));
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
                            ui.label(rich_numeric(format!("({}, {})", tx.round() as i32, ty.round() as i32), JADE_HI).size(10.5));
                        });
                    });

                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(196.0, 106.0), egui::Sense::click());
                    let anim_secs = ctx.input(|i| i.time);
                    paint_xianxia_minimap(ui.ctx(), ui.painter(), rect, wctx, &state.pet_realm, anim_secs);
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
    resp.response.rect
}
