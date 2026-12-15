//! Iconized Guofeng Bottom-Right Function Navigation Dock (`ui_bottom_dock.rs`).
//!
//! Replaces dense pure-text rectangles with carved jade/lacquer SVG icon tiles (`ui_icon_*`),
//! subtle hover lift, hotkey tooltips, unread/CTA badges, and responsive width adaptation
//! guaranteeing zero overlap with the bottom-left chat box at 1280×720 / 1440×900 / 1920×1080.

use shared_proto::ClientMsg;

use crate::catalog::AssetCatalog;
use crate::ui::ui_skin::{paint_gold_sheen_overlay, show_skinned_panel, skinned_button, UiSkinCache};
use crate::ui::ui_theme::{
    BORDER_GOLD, BORDER_SUBTLE, EMBER_HI, GOLD_HI, JADE_HI, PVP_HI, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::ui_world_hud::{WorldHudAction, WorldHudContext, WorldHudUiState};

struct DockTileSpec<'a> {
    anchor_id: Option<&'a str>,
    icon_id: &'a str,
    label: &'a str,
    hotkey: &'a str,
    tooltip: &'a str,
    accent: egui::Color32,
    badge_dot: Option<egui::Color32>,
    badge_count: Option<u8>,
}

fn paint_dock_icon_tile(
    ui: &mut egui::Ui,
    skin: &mut UiSkinCache,
    catalog: Option<&AssetCatalog>,
    spec: &DockTileSpec<'_>,
    tile_w: f32,
    tile_h: f32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(tile_w, tile_h), egui::Sense::click());
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let lift_y = if pressed { 1.0 } else if hovered { -2.0 } else { 0.0 };
    let draw_rect = rect.translate(egui::vec2(0.0, lift_y));
    let p = ui.painter();

    // Translucent dark-lacquer pill surface with subtle jade/gold rim on hover
    let fill = if pressed {
        egui::Color32::from_rgba_unmultiplied(36, 48, 76, 224)
    } else if hovered {
        egui::Color32::from_rgba_unmultiplied(28, 42, 68, 226)
    } else {
        egui::Color32::from_rgba_unmultiplied(15, 22, 38, 196)
    };
    let border = if hovered { GOLD_HI } else { BORDER_SUBTLE.linear_multiply(0.95) };
    p.rect_filled(draw_rect, 7.0, fill);
    p.rect_stroke(draw_rect, 7.0, egui::Stroke::new(if hovered { 1.25 } else { 0.85 }, border), egui::StrokeKind::Inside);

    // Crisp 2x SSAA declarative SVG vector icon centered in upper two-thirds
    let icon_sz = (tile_w * 0.56).clamp(18.0, 25.0);
    let icon_center = egui::pos2(draw_rect.center().x, draw_rect.min.y + 4.0 + icon_sz * 0.5);
    let icon_rect = egui::Rect::from_center_size(icon_center, egui::vec2(icon_sz, icon_sz));
    if let Some(tex) = skin.ensure(ui.ctx(), catalog, spec.icon_id).cloned() {
        p.image(
            tex.handle.id(),
            icon_rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            if hovered { egui::Color32::WHITE } else { egui::Color32::from_rgb(235, 240, 248) },
        );
    } else {
        p.circle_stroke(icon_center, icon_sz * 0.35, egui::Stroke::new(1.2, spec.accent));
    }

    // Concise 2-character caption neatly aligned at tile bottom
    p.text(
        egui::pos2(draw_rect.center().x, draw_rect.max.y - 8.5),
        egui::Align2::CENTER_CENTER,
        spec.label,
        egui::FontId::proportional(if tile_w < 40.0 { 9.5 } else { 10.5 }),
        if hovered { GOLD_HI } else { spec.accent },
    );

    // Optional corner notification dot or count badge (e.g. party invite / team count)
    if let Some(dot_col) = spec.badge_dot {
        let dp = egui::pos2(draw_rect.max.x - 5.5, draw_rect.min.y + 5.5);
        p.circle_filled(dp, 3.5, dot_col);
        p.circle_stroke(dp, 3.5, egui::Stroke::new(0.8, GOLD_HI));
    } else if let Some(cnt) = spec.badge_count {
        let br = egui::Rect::from_min_size(
            egui::pos2(draw_rect.max.x - 14.0, draw_rect.min.y + 2.0),
            egui::vec2(12.0, 11.5),
        );
        p.rect_filled(br, 3.0, egui::Color32::from_rgba_unmultiplied(18, 42, 46, 235));
        p.text(br.center(), egui::Align2::CENTER_CENTER, format!("{cnt}"), egui::FontId::proportional(8.5), GOLD_HI);
    }

    // Subtle hotkey pill hint on hover
    if hovered && !spec.hotkey.is_empty() {
        let hr = egui::Rect::from_center_size(
            egui::pos2(draw_rect.center().x, draw_rect.min.y - 9.0),
            egui::vec2((spec.hotkey.len() as f32 * 5.8 + 8.0).max(28.0), 14.0),
        );
        p.rect_filled(hr, 3.0, egui::Color32::from_rgba_unmultiplied(12, 18, 32, 230));
        p.rect_stroke(hr, 3.0, egui::Stroke::new(0.7, BORDER_GOLD), egui::StrokeKind::Inside);
        p.text(hr.center(), egui::Align2::CENTER_CENTER, spec.hotkey, egui::FontId::proportional(8.5), GOLD_HI);
    }

    if let Some(aid) = spec.anchor_id {
        crate::ui::guide::register_ui_anchor(ui.ctx(), aid, rect);
    }
    resp.on_hover_text(spec.tooltip)
}

/// Render the responsive iconized bottom-right Guofeng function dock and return its occupied `egui::Rect`.
#[allow(clippy::too_many_arguments)]
pub fn render_iconized_bottom_dock(
    ctx: &egui::Context,
    state: &mut WorldHudUiState,
    wctx: &WorldHudContext<'_>,
    catalog: Option<&AssetCatalog>,
    skin: &mut UiSkinCache,
    outbound: &mut Vec<ClientMsg>,
    actions: &mut Vec<WorldHudAction>,
) -> egui::Rect {
    let screen_w = ctx.content_rect().width().max(640.0);
    // Compact single-row tile sizing calibrated to keep >= 40px gap from bottom-left chat even at 1280px
    let tile_w = if screen_w >= 1440.0 { 44.0 } else if screen_w >= 1260.0 { 40.0 } else { 36.0 };
    let tile_h = if screen_w >= 1440.0 { 44.0 } else { 40.0 };
    let gap = if screen_w >= 1440.0 { 4.0 } else { 3.0 };
    let time_sec = ctx.input(|i| i.time) as f32;

    let area_resp = egui::Area::new(egui::Id::new("xm_rust_world_dock"))
        .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-12.0, -12.0))
        .show(ctx, |ui| {
            show_skinned_panel(
                ui,
                skin,
                catalog,
                "ui_skin_ink_mist",
                egui::Margin::symmetric(8, 6),
                |ui, skin| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        if !state.dock_collapsed {
                            let specs: [(DockTileSpec<'_>, u8); 12] = [
                                (DockTileSpec { anchor_id: Some("hud.btn_bag"), icon_id: "ui_icon_bag", label: "行囊", hotkey: "Alt+E", tooltip: "包裹与穿戴装备 (Alt+E)", accent: TEXT_PRIMARY, badge_dot: None, badge_count: None }, 0),
                                (DockTileSpec { anchor_id: Some("hud.btn_stats"), icon_id: "ui_emblem_lotus", label: "属性", hotkey: "Alt+W", tooltip: "人物属性面板 (Alt+W)", accent: GOLD_HI, badge_dot: None, badge_count: None }, 1),
                                (DockTileSpec { anchor_id: Some("hud.btn_pets"), icon_id: "ui_icon_pet", label: "灵兽", hotkey: "Alt+R", tooltip: "宠物与召唤兽 (Alt+R)", accent: TEXT_PRIMARY, badge_dot: None, badge_count: None }, 2),
                                (DockTileSpec { anchor_id: Some("hud.btn_party"), icon_id: "ui_icon_social", label: "组队", hotkey: "Alt+T", tooltip: "队伍与阵法 (Alt+T)", accent: if wctx.has_party_invite { GOLD_HI } else { TEXT_PRIMARY }, badge_dot: wctx.has_party_invite.then_some(PVP_HI), badge_count: (wctx.party_member_count > 0).then_some(wctx.party_member_count as u8) }, 3),
                                (DockTileSpec { anchor_id: Some("hud.btn_growth"), icon_id: "ui_icon_growth", label: "养成", hotkey: "Alt+G", tooltip: "装备养成 / 打造 / 天赋 (Alt+G / Alt+C)", accent: TEXT_PRIMARY, badge_dot: None, badge_count: None }, 4),
                                (DockTileSpec { anchor_id: Some("hud.btn_life"), icon_id: "ui_life_emblem_forge", label: "百艺", hotkey: "百艺", tooltip: "仙工百艺 · 生活技能/精力/榜单/代工", accent: JADE_HI, badge_dot: None, badge_count: None }, 5),
                                (DockTileSpec { anchor_id: Some("hud.btn_social"), icon_id: "ui_icon_sect", label: "仙盟", hotkey: "Alt+B", tooltip: "帮派与仙盟 / 活动 (Alt+B / Alt+Q)", accent: TEXT_PRIMARY, badge_dot: None, badge_count: None }, 6),
                                (DockTileSpec { anchor_id: Some("hud.btn_map"), icon_id: "ui_icon_map", label: "舆图", hotkey: "Tab", tooltip: "世界地图传送 (Tab / Alt+M)", accent: JADE_HI, badge_dot: None, badge_count: None }, 7),
                                (DockTileSpec { anchor_id: Some("hud.btn_market"), icon_id: "ui_icon_market", label: "坊市", hotkey: "Alt+X", tooltip: "全品类交易行 (Alt+X)", accent: GOLD_HI, badge_dot: None, badge_count: None }, 8),
                                (DockTileSpec { anchor_id: Some("hud.btn_spar"), icon_id: "ui_emblem_sword_crest", label: "切磋", hotkey: "Alt+A", tooltip: "论道演武选星切磋 (Alt+A)", accent: EMBER_HI, badge_dot: None, badge_count: None }, 9),
                                (DockTileSpec { anchor_id: Some("hud.btn_settings"), icon_id: "ui_emblem_rotate", label: "设置", hotkey: "Alt+S", tooltip: "系统设置 (Alt+S)", accent: TEXT_PRIMARY, badge_dot: None, badge_count: None }, 10),
                                (DockTileSpec { anchor_id: None, icon_id: "ui_emblem_dice", label: "键位", hotkey: "Alt+H", tooltip: "查看快捷键一览 (Alt+H)", accent: TEXT_SECONDARY, badge_dot: None, badge_count: None }, 11),
                            ];

                            for (spec, action_idx) in &specs {
                                if paint_dock_icon_tile(ui, skin, catalog, spec, tile_w, tile_h).clicked() {
                                    match action_idx {
                                        0 => actions.push(WorldHudAction::OpenBagTab("bag")),
                                        1 => state.stats_open = !state.stats_open,
                                        2 => actions.push(WorldHudAction::TogglePets),
                                        3 => actions.push(WorldHudAction::ToggleParty),
                                        4 => actions.push(WorldHudAction::ToggleGrowth),
                                        5 => actions.push(WorldHudAction::ToggleLife),
                                        6 => actions.push(WorldHudAction::ToggleSocial),
                                        7 => state.world_map_open = !state.world_map_open,
                                        8 => actions.push(WorldHudAction::OpenBagTab("market")),
                                        9 => outbound.push(crate::ui::challenge_tier_state::build_open_dialogue_msg(
                                            game_data::DialogueChallengeKind::DaoSparring,
                                            wctx.active_map_id,
                                            None,
                                            None,
                                        )),
                                        10 => state.settings.open = !state.settings.open,
                                        11 => state.hotkey_help_open = !state.hotkey_help_open,
                                        _ => {}
                                    }
                                }
                            }

                            if !wctx.char_snap.sect_chosen {
                                let sr = skinned_button(
                                    ui, skin, catalog, "ui_btn_cta_gold_9slice", Some("ui_btn_cta_gold_hover_9slice"),
                                    Some("ui_emblem_sword_crest"), "拜师", egui::vec2(58.0, tile_h), GOLD_HI, 11.5, true,
                                );
                                paint_gold_sheen_overlay(ui.painter(), sr.rect, time_sec, 7.0, 0.85);
                                crate::ui::guide::register_ui_anchor(ui.ctx(), "hud.sect_hall", sr.rect);
                                if sr.clicked() {
                                    actions.push(WorldHudAction::OpenSectHall);
                                }
                            }
                        }

                        let col_lbl = if state.dock_collapsed { "展开" } else { "收" };
                        let cw = if state.dock_collapsed { 48.0 } else { 24.0 };
                        if skinned_button(
                            ui, skin, catalog, "ui_skin_jade_carved", None, None, col_lbl,
                            egui::vec2(cw, tile_h), TEXT_SECONDARY, 10.0, true,
                        )
                        .on_hover_text(if state.dock_collapsed { "展开功能栏" } else { "折叠功能栏" })
                        .clicked()
                        {
                            state.dock_collapsed = !state.dock_collapsed;
                        }
                    });
                },
            );
        });
    area_resp.response.rect
}
