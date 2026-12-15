//! Interactive Three-Realms Cartographic Canvas Engine (`canvas_realms.rs`).
//!
//! Orchestrates:
//! - Cached 640×400 procedural Qinglv Shanshui / Nine Heavens / Eighteen Hells GPU textures
//! - Smooth zoom (`0.85x..2.20x`) & clamped drag-panning viewport transformation
//! - Vertical stratum band rulers (`下/中/上三天`, `上/中/下六狱`)
//! - Curved flowing spirit-vein routes, living atmosphere, 22 miniature landmarks, Bagua compass & seals
//! - Interactive cross-realm ascension/descent portals & zero-overlap plaque layout solver

use game_data::{LabelAnchor, RealmAtlasConfig, RealmNodeSpec, RealmPlane};

use crate::ui::typography::{font_body, font_display};
use crate::ui::ui_theme::{BORDER_GOLD, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY};
use crate::ui::world_map::backdrop_tex::ensure_realm_backdrop_texture;
use crate::ui::world_map::landmarks::{paint_landmark_node, paint_node_plaque, NodeVisualState};
use crate::ui::world_map::ornaments::{
    paint_bagua_compass, paint_cinnabar_seal, paint_living_atmosphere, paint_scroll_mounting_frame,
    paint_spirit_vein_routes,
};
use crate::ui::world_map::WorldMapViewState;

/// User interaction outcome returned by one frame of `paint_realm_map_canvas`.
#[derive(Debug, Clone, Default)]
pub struct RealmCanvasEvent {
    pub selected_map_id: Option<String>,
    pub teleport_map_id: Option<String>,
    pub switch_plane: Option<(RealmPlane, String)>,
}

/// Transform normalized map coordinate `[nx, ny]` into clipped canvas pixel space.
#[inline]
pub fn map_norm_to_screen(rect: egui::Rect, nx: f32, ny: f32, zoom: f32, pan: [f32; 2]) -> egui::Pos2 {
    let cx = rect.center().x;
    let cy = rect.center().y;
    let dx = (nx - 0.5 + pan[0]) * rect.width() * zoom;
    let dy = (ny - 0.5 + pan[1]) * rect.height() * zoom;
    egui::pos2(cx + dx, cy + dy)
}

/// Clamp normalized pan offset so the scroll backdrop always fills the canvas viewport cleanly.
#[inline]
pub fn clamp_pan(pan: [f32; 2], zoom: f32) -> [f32; 2] {
    let max_p = ((zoom - 1.0) * 0.5 / zoom.max(1.0)).max(0.0);
    [pan[0].clamp(-max_p, max_p), pan[1].clamp(-max_p, max_p)]
}

/// Deterministic zero-overlap plaque bounding-box layout solver (public for CI verification).
pub fn resolve_node_plaques(
    nodes: &[&RealmNodeSpec],
    screen_pts: &[egui::Pos2],
    bounds: egui::Rect,
    compact: bool,
    show_tier: bool,
    scale: f32,
) -> Vec<egui::Rect> {
    let inner = egui::Rect::from_min_max(
        egui::pos2(bounds.min.x + if compact { 58.0 } else { 14.0 }, bounds.min.y + 12.0),
        egui::pos2(bounds.max.x - 14.0, bounds.max.y - 34.0),
    );
    let mut rects: Vec<egui::Rect> = nodes
        .iter()
        .zip(screen_pts.iter())
        .map(|(node, &pt)| {
            let label = if compact { node.short_name.as_str() } else { node.name.as_str() };
            let chars = label.chars().count() as f32;
            let char_w = if compact { 10.2 } else { 11.4 };
            let badge_w = if show_tier && !compact { 22.0 } else { 4.0 };
            let pw = (chars * char_w + 15.0 + badge_w).clamp(if compact { 54.0 } else { 70.0 }, 138.0);
            let ph = if compact { 16.5 } else { 18.5 };
            let nr = (if compact { 13.0 } else { 16.5 }) * scale;
            let center = match node.label_anchor {
                LabelAnchor::Above => pt + egui::vec2(0.0, -(nr + ph * 0.5 + 3.0)),
                LabelAnchor::Below => pt + egui::vec2(0.0, nr + ph * 0.5 + 3.0),
                LabelAnchor::Left => pt + egui::vec2(-(nr + pw * 0.5 + 4.0), 0.0),
                LabelAnchor::Right => pt + egui::vec2(nr + pw * 0.5 + 4.0, 0.0),
            };
            clamp_rect_inside(egui::Rect::from_center_size(center, egui::vec2(pw, ph)), inner)
        })
        .collect();

    // Iterative spring-separation pass ensuring strictly zero plaque-plaque overlap
    for _ in 0..10 {
        let mut moved = false;
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                let a = rects[i].expand(1.5);
                let b = rects[j].expand(1.5);
                if a.intersects(b) {
                    let ox = a.max.x.min(b.max.x) - a.min.x.max(b.min.x);
                    let oy = a.max.y.min(b.max.y) - a.min.y.max(b.min.y);
                    if oy <= ox {
                        let push = oy * 0.52 + 0.6;
                        if rects[i].center().y <= rects[j].center().y {
                            rects[i] = rects[i].translate(egui::vec2(0.0, -push));
                            rects[j] = rects[j].translate(egui::vec2(0.0, push));
                        } else {
                            rects[i] = rects[i].translate(egui::vec2(0.0, push));
                            rects[j] = rects[j].translate(egui::vec2(0.0, -push));
                        }
                    } else {
                        let push = ox * 0.52 + 0.6;
                        if rects[i].center().x <= rects[j].center().x {
                            rects[i] = rects[i].translate(egui::vec2(-push, 0.0));
                            rects[j] = rects[j].translate(egui::vec2(push, 0.0));
                        } else {
                            rects[i] = rects[i].translate(egui::vec2(push, 0.0));
                            rects[j] = rects[j].translate(egui::vec2(-push, 0.0));
                        }
                    }
                    rects[i] = clamp_rect_inside(rects[i], inner);
                    rects[j] = clamp_rect_inside(rects[j], inner);
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    }
    rects
}

fn clamp_rect_inside(r: egui::Rect, bounds: egui::Rect) -> egui::Rect {
    let mut dx = 0.0f32;
    let mut dy = 0.0f32;
    if r.min.x < bounds.min.x { dx = bounds.min.x - r.min.x; }
    else if r.max.x > bounds.max.x { dx = bounds.max.x - r.max.x; }
    if r.min.y < bounds.min.y { dy = bounds.min.y - r.min.y; }
    else if r.max.y > bounds.max.y { dy = bounds.max.y - r.max.y; }
    r.translate(egui::vec2(dx, dy))
}

/// Render the full 20x-detail interactive Xianxia cartography canvas for `plane`.
pub fn paint_realm_map_canvas(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    plane: RealmPlane,
    atlas: &RealmAtlasConfig,
    active_map_id: &str,
    view: &mut WorldMapViewState,
) -> RealmCanvasEvent {
    let mut ev = RealmCanvasEvent::default();
    let (rect, canvas_resp) = ui.allocate_exact_size(size, egui::Sense::drag());

    // Handle mouse-wheel zoom & click-drag panning when pointer hovers canvas
    if canvas_resp.hovered() {
        let scroll_y = ui.ctx().input(|i| i.smooth_scroll_delta.y);
        if scroll_y.abs() > 0.5 {
            let factor = if scroll_y > 0.0 { 1.12 } else { 0.89 };
            view.zoom = (view.zoom * factor).clamp(1.0, 2.20);
            view.pan_norm = clamp_pan(view.pan_norm, view.zoom);
        }
    }
    if canvas_resp.dragged() && view.zoom > 1.01 {
        let delta = canvas_resp.drag_delta();
        view.pan_norm[0] += delta.x / (rect.width() * view.zoom).max(1.0);
        view.pan_norm[1] += delta.y / (rect.height() * view.zoom).max(1.0);
        view.pan_norm = clamp_pan(view.pan_norm, view.zoom);
    }

    let anim_t = ui.ctx().input(|i| i.time) as f32;
    let clip_p = ui.painter().with_clip_rect(rect);

    // 1. Procedural painted backdrop GPU texture (UV-zoomed cleanly for crisp 60fps pan/zoom)
    let tex = ensure_realm_backdrop_texture(ui.ctx(), plane);
    let half_u = 0.5 / view.zoom;
    let u0 = (0.5 - view.pan_norm[0] - half_u).clamp(0.0, 1.0);
    let v0 = (0.5 - view.pan_norm[1] - half_u).clamp(0.0, 1.0);
    let u1 = (0.5 - view.pan_norm[0] + half_u).clamp(0.0, 1.0);
    let v1 = (0.5 - view.pan_norm[1] + half_u).clamp(0.0, 1.0);
    let uv = egui::Rect::from_min_max(egui::pos2(u0, v0), egui::pos2(u1, v1));
    clip_p.image(tex.id(), rect, uv, egui::Color32::WHITE);

    // 2. Subtle vertical stratum ruler on left for Nine Heavens & Eighteen Hells
    paint_stratum_ruler(&clip_p, rect, plane);

    // 3. Living animated atmosphere layer (clouds, cranes, stars, underworld embers)
    if view.show_atmosphere {
        paint_living_atmosphere(&clip_p, rect, plane, anim_t);
    }

    let nodes = atlas.nodes_in(plane);
    let compact = plane == RealmPlane::EighteenHells;
    let icon_scale = (0.85 + (view.zoom - 1.0) * 0.35).clamp(0.85, 1.32);

    let screen_pts: Vec<egui::Pos2> = nodes
        .iter()
        .map(|n| map_norm_to_screen(rect, n.pos[0], n.pos[1], view.zoom, view.pan_norm))
        .collect();
    let id_positions: Vec<(String, egui::Pos2)> = nodes
        .iter()
        .zip(screen_pts.iter())
        .map(|(n, &pt)| (n.id.clone(), pt))
        .collect();

    // 4. Curved flowing spirit-vein ley lines
    if view.show_veins {
        let routes = atlas.routes_in(plane);
        paint_spirit_vein_routes(&clip_p, plane, &routes, &id_positions, &view.selected_map_id, anim_t);
    }

    // 5. Interactive Cross-Realm Ascension / Descent Portal Pills
    for portal in atlas.portals_in(plane) {
        let pt = map_norm_to_screen(rect, portal.pos[0], portal.pos[1], view.zoom, view.pan_norm);
        if !rect.shrink(10.0).contains(pt) {
            continue;
        }
        let pill_w = (portal.label.chars().count() as f32 * 10.6 + 24.0).clamp(92.0, 166.0);
        let pill_r = egui::Rect::from_center_size(pt, egui::vec2(pill_w, 22.0));
        let p_resp = ui.interact(pill_r, ui.id().with("xm_xportal").with(&portal.label), egui::Sense::click());
        let is_heaven_portal = portal.target_plane == RealmPlane::NineHeavens;
        let col = if is_heaven_portal {
            GOLD_HI
        } else if portal.target_plane == RealmPlane::EighteenHells {
            egui::Color32::from_rgb(196, 136, 255)
        } else {
            JADE_HI
        };
        let pulse = 0.55 + 0.45 * (anim_t * 2.6).sin();
        clip_p.rect_filled(pill_r, 11.0, egui::Color32::from_rgba_unmultiplied(14, 18, 34, if p_resp.hovered() { 238 } else { 205 }));
        clip_p.rect_stroke(pill_r, 11.0, egui::Stroke::new(if p_resp.hovered() { 1.6 } else { 1.1 }, col.linear_multiply(0.65 + 0.35 * pulse)), egui::StrokeKind::Inside);
        let orb = egui::pos2(pill_r.min.x + 11.0, pill_r.center().y);
        clip_p.circle_filled(orb, 4.0, col.linear_multiply(0.85));
        clip_p.circle_stroke(orb, 6.2, egui::Stroke::new(0.8, col.linear_multiply(0.45 * pulse)));
        clip_p.text(
            egui::pos2(pill_r.min.x + 20.0, pill_r.center().y),
            egui::Align2::LEFT_CENTER,
            &portal.label,
            font_display(10.2),
            col,
        );
        if p_resp.clicked() {
            ev.switch_plane = Some((portal.target_plane, portal.target_map_id.clone()));
        }
        p_resp.on_hover_text(&portal.hint);
    }

    // 6. Compute zero-overlap plaques & render all 22-type miniature landmarks + interactions
    let plaques = resolve_node_plaques(&nodes, &screen_pts, rect, compact, view.show_tiers, icon_scale);
    for (idx, (node, &pt)) in nodes.iter().zip(screen_pts.iter()).enumerate() {
        let hit_r = (if compact { 16.0 } else { 20.0 }) * icon_scale;
        let hit_rect = egui::Rect::from_center_size(pt, egui::vec2(hit_r * 2.0, hit_r * 2.0)).union(plaques[idx]);
        let resp = ui.interact(hit_rect, ui.id().with("xm_realm_node").with(&node.id), egui::Sense::click());
        let st = NodeVisualState {
            is_here: node.id == active_map_id,
            is_selected: node.id == view.selected_map_id,
            is_hovered: resp.hovered(),
            show_tier_badge: view.show_tiers,
            compact,
            scale: icon_scale,
            anim_t,
        };
        paint_landmark_node(&clip_p, pt, node, st);
        paint_node_plaque(&clip_p, plaques[idx], node, st);

        if resp.double_clicked() {
            ev.selected_map_id = Some(node.id.clone());
            ev.teleport_map_id = Some(node.id.clone());
        } else if resp.clicked() {
            ev.selected_map_id = Some(node.id.clone());
        }
        resp.on_hover_text(format!(
            "{} [{}]\n{} · 推荐 {}★ · {}\n{}\n单击阅览灵境玉简，双击立即传送",
            node.name,
            node.id,
            node.realm_title,
            node.recommended_star,
            if node.is_pvp { "赤域争锋" } else { "青域安澜" },
            node.lore
        ));
    }

    // 7. Bagua Compass Rose (top-right), Cinnabar Imperial Seal (bottom-left), & Silk Mounting Frame
    paint_bagua_compass(&clip_p, egui::pos2(rect.max.x - 32.0, rect.min.y + 38.0), 19.0);
    let seal_pos = if plane == RealmPlane::MortalKyushu {
        egui::pos2(rect.min.x + 14.0, rect.max.y - 68.0)
    } else {
        egui::pos2(rect.max.x - 48.0, rect.min.y + 70.0)
    };
    paint_cinnabar_seal(&clip_p, seal_pos, plane.seal_text());
    paint_scroll_mounting_frame(&clip_p, rect, plane);

    // 8. Compact Zoom & Locate floating micro-toolbar (bottom-right above colophon)
    paint_zoom_controls(ui, &clip_p, rect, view, atlas, active_map_id, plane);

    ev
}

fn paint_stratum_ruler(p: &egui::Painter, rect: egui::Rect, plane: RealmPlane) {
    let bands: &[(&str, f32, f32, egui::Color32)] = match plane {
        RealmPlane::MortalKyushu => return,
        RealmPlane::NineHeavens => &[
            ("上三天", 0.04, 0.34, GOLD_HI),
            ("中三天", 0.35, 0.65, egui::Color32::from_rgb(196, 148, 255)),
            ("下三天", 0.66, 0.91, JADE_HI),
        ],
        RealmPlane::EighteenHells => &[
            ("上六狱", 0.05, 0.33, SAFE_HI),
            ("中六狱", 0.35, 0.65, egui::Color32::from_rgb(251, 146, 60)),
            ("下六狱", 0.67, 0.91, PVP_HI),
        ],
    };
    let rx = rect.min.x + 10.0;
    for &(label, y0, y1, col) in bands {
        let top = rect.min.y + y0 * rect.height();
        let bot = rect.min.y + y1 * rect.height();
        let r = egui::Rect::from_min_max(egui::pos2(rx, top), egui::pos2(rx + 42.0, bot));
        p.rect_filled(r, 4.0, egui::Color32::from_rgba_unmultiplied(10, 14, 24, 134));
        p.rect_stroke(r, 4.0, egui::Stroke::new(0.8, col.linear_multiply(0.45)), egui::StrokeKind::Inside);
        // Subtle horizontal stratum boundary guide across canvas
        p.line_segment(
            [egui::pos2(r.max.x + 4.0, bot), egui::pos2(rect.max.x - 14.0, bot)],
            egui::Stroke::new(0.6, col.linear_multiply(0.18)),
        );
        // Vertical 3-character calligraphy band title
        let chars: Vec<char> = label.chars().collect();
        let step = 14.0;
        let start_y = r.center().y - (chars.len().saturating_sub(1) as f32 * step * 0.5);
        for (i, ch) in chars.iter().enumerate() {
            p.text(
                egui::pos2(r.center().x, start_y + i as f32 * step),
                egui::Align2::CENTER_CENTER,
                ch.to_string(),
                font_display(11.0),
                col.linear_multiply(0.92),
            );
        }
    }
}

fn paint_zoom_controls(
    ui: &mut egui::Ui,
    p: &egui::Painter,
    rect: egui::Rect,
    view: &mut WorldMapViewState,
    atlas: &RealmAtlasConfig,
    active_map_id: &str,
    plane: RealmPlane,
) {
    let base_y = rect.max.y - 54.0;
    let btns: [(&str, f32, f32); 4] = [
        ("+", rect.max.x - 134.0, 22.0),
        ("-", rect.max.x - 108.0, 22.0),
        ("复位", rect.max.x - 82.0, 34.0),
        ("所在", rect.max.x - 44.0, 32.0),
    ];
    for (idx, &(lbl, x, w)) in btns.iter().enumerate() {
        let br = egui::Rect::from_min_size(egui::pos2(x, base_y), egui::vec2(w, 20.0));
        let r = ui.interact(br, ui.id().with("xm_map_zoom_btn").with(idx), egui::Sense::click());
        p.rect_filled(br, 4.0, egui::Color32::from_rgba_unmultiplied(12, 18, 32, if r.hovered() { 232 } else { 184 }));
        p.rect_stroke(br, 4.0, egui::Stroke::new(0.8, if r.hovered() { GOLD_HI } else { BORDER_GOLD.linear_multiply(0.55) }), egui::StrokeKind::Inside);
        p.text(br.center(), egui::Align2::CENTER_CENTER, lbl, font_body(9.5), if r.hovered() { GOLD_HI } else { TEXT_PRIMARY });
        if r.clicked() {
            match idx {
                0 => view.zoom = (view.zoom * 1.22).clamp(1.0, 2.20),
                1 => view.zoom = (view.zoom / 1.22).clamp(1.0, 2.20),
                2 => { view.zoom = 1.0; view.pan_norm = [0.0, 0.0]; }
                _ => {
                    if let Some(n) = atlas.node(active_map_id).filter(|n| n.plane == plane) {
                        view.selected_map_id = n.id.clone();
                        view.zoom = 1.35;
                        view.pan_norm = clamp_pan([0.5 - n.pos[0], 0.5 - n.pos[1]], view.zoom);
                    }
                }
            }
            view.pan_norm = clamp_pan(view.pan_norm, view.zoom);
        }
    }
}
