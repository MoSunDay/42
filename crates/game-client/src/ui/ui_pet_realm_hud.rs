//! Pure-Rust WASM/Native `egui 0.36` Pet Progression Realm (`L01` 万灵栖境) HUD & World Map Card:
//! - Live state reducer for `ServerMsg::PetRealmStatus` / `PetRealmSpawnUpdate`
//! - Highlighted `L01` entry card inside `ui_world_map_modal.rs` with real-time Bing+ spawn badge
//! - Compact Guofeng top status bar while inside `L01`: hourly spawn auto-walk, hidden step aura
//!   gauge, lure incense countdown/one-click burn, and 「御灵驿站 / 炼灵古炉」 return shortcut
//! - Pulsing Tiangan-grade beacon markers rendered directly on the interactive `L01` minimap.

use game_data::Grade;
use shared_proto::{
    CharSnapshot, ClientMsg, ItemContainer, PetRealmSpawnState, PetRealmSpawnView, ServerMsg,
};

use crate::assets::catalog::AssetCatalog;
use crate::ui::ui_skin::{paint_inline_emblem, show_skinned_panel, skinned_button, UiSkinCache};
use crate::ui::ui_theme::{
    grade_color, render_stat_bar, BG_INSET, BORDER_GOLD, EMBER_HI, GOLD_HI,
    JADE_HI, SAFE_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::ui_world_hud::{WorldHudAction, WorldHudContext};

/// Safe-zone 「御灵驿站 / 炼灵古炉」 landmark tile inside `map_wanling_sanctuary.json` (`56×42`).
pub const PET_REALM_SANCTUARY_FURNACE_TILE: (u16, u16) = (28, 33);

/// Platform-neutral live UI state for `L01` (万灵栖境) hourly spawns, lure incense & step aura.
#[derive(Debug, Clone, Default)]
pub struct PetRealmHudState {
    pub active_spawns: Vec<PetRealmSpawnView>,
    pub next_hourly_spawn_ms: u64,
    pub lure_expires_at_ms: Option<u64>,
    pub hidden_step_aura_pct: u8,
    pub last_notice: Option<String>,
    pub now_ms: u64,
    pub modal_status_queried: bool,
    pub pending_engage_spawn_id: Option<u64>,
}

/// Pure reducer synchronizing `PetRealmHudState` from authoritative `ServerMsg` frames.
pub fn apply_pet_realm_server_msg(state: &mut PetRealmHudState, msg: &ServerMsg) {
    match msg {
        ServerMsg::PetRealmStatus {
            active_spawns,
            next_hourly_spawn_ms,
            lure_expires_at_ms,
            hidden_step_aura_pct,
            ..
        } => {
            state.active_spawns = active_spawns.clone();
            state.next_hourly_spawn_ms = *next_hourly_spawn_ms;
            state.lure_expires_at_ms = *lure_expires_at_ms;
            state.hidden_step_aura_pct = (*hidden_step_aura_pct).min(100);
        }
        ServerMsg::PetRealmSpawnUpdate { spawn, notice, .. } => {
            if !notice.is_empty() {
                state.last_notice = Some(notice.clone());
            }
            if let Some(view) = spawn {
                state.active_spawns.retain(|s| s.spawn_id != view.spawn_id);
                if matches!(
                    view.state,
                    PetRealmSpawnState::Available | PetRealmSpawnState::Engaged
                ) {
                    state.active_spawns.insert(0, view.clone());
                } else if state.pending_engage_spawn_id == Some(view.spawn_id) {
                    state.pending_engage_spawn_id = None;
                }
            }
        }
        ServerMsg::Pong { server_time_ms } => {
            state.now_ms = *server_time_ms;
        }
        _ => {}
    }
}

/// Format remaining milliseconds until `target_ms` as `MM:SS`.
pub fn format_countdown_mm_ss(target_ms: u64, now_ms: u64) -> String {
    if target_ms <= now_ms {
        return "00:00".to_string();
    }
    let rem_secs = (target_ms - now_ms) / 1_000;
    let mins = rem_secs / 60;
    let secs = rem_secs % 60;
    format!("{mins:02}:{secs:02}")
}

/// Canonical Chinese Tiangan grade badge label (`戊品` .. `甲品`).
pub const fn grade_zh_tag(grade: Grade) -> &'static str {
    match grade {
        Grade::Wu => "戊品",
        Grade::Ding => "丁品",
        Grade::Bing => "丙品",
        Grade::Yi => "乙品",
        Grade::Jia => "甲品",
    }
}

/// Read current `item_pet_lure_incense` stack count inside player's bag.
pub fn lure_incense_bag_count(char_snap: &CharSnapshot, lure_item_id: &str) -> u32 {
    char_snap
        .inventory
        .stacks
        .iter()
        .filter(|s| s.container == ItemContainer::Bag && s.item_def_id == lure_item_id)
        .map(|s| s.count)
        .sum()
}

/// Primary active hourly spawn (preferring `Available` first, then `Engaged`).
pub fn primary_active_spawn(state: &PetRealmHudState) -> Option<&PetRealmSpawnView> {
    state
        .active_spawns
        .iter()
        .find(|s| s.state == PetRealmSpawnState::Available)
        .or_else(|| {
            state
                .active_spawns
                .iter()
                .find(|s| s.state == PetRealmSpawnState::Engaged)
        })
}

/// Compute human-readable live hourly Bing+ spawn badge text & color.
pub fn pet_realm_hourly_badge(state: &PetRealmHudState) -> (String, egui::Color32) {
    if let Some(sp) = primary_active_spawn(state) {
        let g = grade_zh_tag(sp.grade);
        return match sp.state {
            PetRealmSpawnState::Available => (
                format!("明雷已现身（{g}·{}）", sp.pet_name),
                grade_color(sp.grade),
            ),
            PetRealmSpawnState::Engaged => (
                format!("护灵激战中（{g}·{}）", sp.pet_name),
                EMBER_HI,
            ),
            _ => ("整点丙+明雷蓄灵中".to_string(), GOLD_HI),
        };
    }
    if state.next_hourly_spawn_ms > state.now_ms {
        let cd = format_countdown_mm_ss(state.next_hourly_spawn_ms, state.now_ms);
        return (format!("距整点明雷 {cd}"), JADE_HI);
    }
    ("每小时整点刷新丙+明雷".to_string(), GOLD_HI)
}

/// Render the highlighted 「灵兽秘境 · 宠物专属提升」 entry card inside the World Map Modal.
/// Returns `true` if the player clicked teleport to `L01` (caller should close the modal).
pub fn render_pet_realm_map_card(
    ui: &mut egui::Ui,
    pet_state: &mut PetRealmHudState,
    wctx: &WorldHudContext<'_>,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
) -> bool {
    let map_id = wctx.game_data.pet_realm.map_id.as_str();
    if !pet_state.modal_status_queried {
        pet_state.modal_status_queried = true;
        outbound.push(ClientMsg::QueryPetRealmStatus {
            map_id: map_id.to_string(),
        });
    }
    let here = wctx.active_map_id == map_id;
    let map_name = wctx
        .game_data
        .maps
        .expansion_maps
        .iter()
        .find(|m| m.id == map_id)
        .map(|m| m.name.as_str())
        .unwrap_or("万灵栖境·百兽灵渊");
    let (badge_txt, badge_col) = pet_realm_hourly_badge(pet_state);
    let mut teleported = false;

    egui::Frame::new()
        .fill(BG_INSET.gamma_multiply(0.94))
        .stroke(egui::Stroke::new(1.1, BORDER_GOLD.linear_multiply(0.85)))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(570.0);
            ui.horizontal(|ui| {
                paint_inline_emblem(ui, skin, catalog, "ui_emblem_lotus", 14.0);
                ui.label(
                    egui::RichText::new("灵兽秘境 · 宠物专属提升")
                        .size(12.5)
                        .strong()
                        .color(GOLD_HI),
                );
                ui.add_space(6.0);
                ui.label(egui::RichText::new("[安全秘境]").size(10.5).strong().color(SAFE_HI));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(&badge_txt).size(11.0).strong().color(badge_col));
                });
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{map_id} · {map_name}"))
                            .size(12.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.label(
                        egui::RichText::new("产出：暗雷全随机抓宠 · 每小时丙+明雷 · 洗髓丹 / 化灵丹 / 38种灵诀")
                            .size(10.5)
                            .color(TEXT_SECONDARY),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let btn_lbl = if here { "当前身处秘境" } else { "直达万灵栖境" };
                    let bg = if here {
                        "ui_btn_chip_active_9slice"
                    } else {
                        "ui_btn_cta_gold_9slice"
                    };
                    if skinned_button(
                        ui, skin, catalog, bg, Some("ui_btn_cta_gold_hover_9slice"), None,
                        btn_lbl, egui::vec2(118.0, 28.0), if here { GOLD_HI } else { TEXT_PRIMARY },
                        11.5, !here,
                    )
                    .clicked()
                    {
                        outbound.push(ClientMsg::EnterMap {
                            map_id: map_id.to_string(),
                        });
                        teleported = true;
                    }
                });
            });
        });
    teleported
}

/// Render the compact Guofeng top-center status strip while the player is inside `L01`.
#[allow(clippy::too_many_arguments)]
pub fn render_pet_realm_top_hud(
    ctx: &egui::Context,
    pet_state: &PetRealmHudState,
    wctx: &WorldHudContext<'_>,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
    actions: &mut Vec<WorldHudAction>,
) {
    if wctx.active_map_id != wctx.game_data.pet_realm.map_id {
        return;
    }
    let (badge_txt, badge_col) = pet_realm_hourly_badge(pet_state);
    let active_spawn = primary_active_spawn(pet_state);
    let lure_id = wctx.game_data.pet_realm.lure_incense_item_id.as_str();
    let lure_qty = lure_incense_bag_count(wctx.char_snap, lure_id);
    let lure_rem = pet_state
        .lure_expires_at_ms
        .filter(|&exp| exp > pet_state.now_ms)
        .map(|exp| format_countdown_mm_ss(exp, pet_state.now_ms));

    let top_inset = crate::ui::ui_multi_tab_bar::active_top_tab_inset(ctx);
    egui::Area::new(egui::Id::new("xm_rust_pet_realm_top_hud"))
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 10.0 + top_inset))
        .show(ctx, |ui| {
            show_skinned_panel(
                ui,
                skin,
                catalog,
                "ui_creator_bar_frame",
                egui::Margin::symmetric(12, 7),
                |ui, skin| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;

                        // 1. Hourly Bing+ spawn status chip (clickable auto-walk to spawn coords!)
                        if let Some(sp) = active_spawn {
                            let lbl = format!("{badge_txt} ({},{})", sp.pos_x, sp.pos_y);
                            if skinned_button(
                                ui, skin, catalog, "ui_btn_cta_gold_9slice",
                                Some("ui_btn_cta_gold_hover_9slice"), None,
                                &lbl, egui::vec2(214.0, 26.0), badge_col, 11.0, true,
                            )
                            .on_hover_text("点击自动寻路直奔整点丙+明雷坐标")
                            .clicked()
                            {
                                actions.push(WorldHudAction::WalkToTile(sp.pos_x, sp.pos_y));
                            }
                        } else {
                            ui.label(egui::RichText::new(&badge_txt).size(11.5).strong().color(badge_col));
                        }

                        // 2. Hidden-encounter step aura gauge
                        let aura_lbl = format!("灵气 {}%", pet_state.hidden_step_aura_pct);
                        render_stat_bar(
                            ui,
                            &aura_lbl,
                            pet_state.hidden_step_aura_pct as u32,
                            100,
                            JADE_HI,
                            96.0,
                        );

                        // 3. Lure incense countdown & one-click burn button
                        let lure_lbl = match &lure_rem {
                            Some(cd) => format!("引灵香 {cd} ({lure_qty})"),
                            None => format!("燃引灵香 ({lure_qty})"),
                        };
                        if skinned_button(
                            ui, skin, catalog, "ui_btn_jade_9slice", None, None,
                            &lure_lbl, egui::vec2(118.0, 26.0),
                            if lure_rem.is_some() { GOLD_HI } else { JADE_HI },
                            10.5, lure_qty > 0,
                        )
                        .on_hover_text("点燃引灵香：30分钟内暗雷野生可抓召唤兽刷新率 +20%")
                        .clicked()
                        {
                            outbound.push(ClientMsg::UsePetLureIncense);
                        }

                        // 4. Safe-zone sanctuary /炼灵古炉 return shortcut
                        if skinned_button(
                            ui, skin, catalog, "ui_btn_jade_9slice", None, None,
                            "御灵驿站·炼灵炉", egui::vec2(114.0, 26.0), SAFE_HI, 10.5, true,
                        )
                        .on_hover_text("一键寻路返回安全区御灵驿站与炼灵古炉")
                        .clicked()
                        {
                            actions.push(WorldHudAction::WalkToTile(
                                PET_REALM_SANCTUARY_FURNACE_TILE.0,
                                PET_REALM_SANCTUARY_FURNACE_TILE.1,
                            ));
                        }
                    });
                },
            );
        });
}

/// Paint pulsing Tiangan-grade beacon rings for active hourly Bing+ spawns on the `L01` minimap.
pub fn paint_pet_realm_minimap_beacons(
    p: &egui::Painter,
    rect: egui::Rect,
    map_w: f32,
    map_h: f32,
    pet_state: &PetRealmHudState,
    time_secs: f64,
) {
    let phase = ((time_secs * 2.4).sin() * 0.5 + 0.5) as f32;
    for sp in &pet_state.active_spawns {
        if !matches!(
            sp.state,
            PetRealmSpawnState::Available | PetRealmSpawnState::Engaged
        ) {
            continue;
        }
        let pt = egui::pos2(
            rect.min.x + (sp.pos_x as f32 / map_w).clamp(0.0, 1.0) * rect.width(),
            rect.min.y + (sp.pos_y as f32 / map_h).clamp(0.0, 1.0) * rect.height(),
        );
        let base_col = if sp.state == PetRealmSpawnState::Engaged {
            EMBER_HI
        } else {
            grade_color(sp.grade)
        };
        let outer_r = 5.5 + phase * 4.5;
        let alpha = 0.85 - phase * 0.55;
        p.circle_stroke(pt, outer_r, egui::Stroke::new(1.5, base_col.linear_multiply(alpha)));
        p.circle_filled(pt, 3.6, base_col);
        p.circle_stroke(pt, 4.2, egui::Stroke::new(1.0, GOLD_HI));
    }
}
