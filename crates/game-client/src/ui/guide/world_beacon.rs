//! 2.5D world-space jade pathfinding light-chain and rotating Eight-Trigram (八卦) destination
//! beacon for XianGuide spatial steps (`M01`, `S01..S04`, `L01`, `G01`).
//! Purely click-through on `Order::Middle`, budget `< 0.3ms/frame` (<= 24 light orbs).

use std::f32::consts::TAU;

use game_data::GameData;
use shared_proto::WireGuideMode;
use xianforge_core::core::math3d::Vec3;
use xianforge_core::MapData;

use crate::rendering::render_core::Camera25D;
use crate::scene_layout::{find_smooth_world_path, nearest_walkable_tile, tile_to_world};
use crate::ui::ui_theme::{GOLD_HI, JADE_HI, TEXT_PRIMARY};

use super::{active_step_spec, GuideClientState};

/// Spatial destination resolved for a newbie-guide step on the current map.
#[derive(Debug, Clone, PartialEq)]
pub struct GuideWorldTarget {
    pub map_id: String,
    pub tile_x: usize,
    pub tile_y: usize,
    pub world_pos: (f32, f32),
    pub label_zh: String,
}

/// Read-only world camera & player state snapshot needed to paint the 2.5D guide beacon.
pub struct GuideWorldBeaconCtx<'a> {
    pub active_map_id: &'a str,
    pub active_map: Option<&'a MapData>,
    pub player_world: (f32, f32),
    pub camera: &'a Camera25D,
    pub viewport_w: u32,
    pub viewport_h: u32,
}

/// Pure resolver mapping a spatial guide step onto a concrete walkable map coordinate.
pub fn resolve_step_world_target(
    step_id: &str,
    active_map_id: &str,
    active_map: Option<&MapData>,
) -> Option<GuideWorldTarget> {
    let (want_map, raw_tx, raw_ty, label_zh) = match step_id {
        "ch1_01_world_hud" | "ch1_02_select_sect" => ("M01", 16usize, 14usize, "天京仙城 · 四宗接引台"),
        "ch1_04_first_spar" | "ch5_03_medicine_resistance_drill" | "ch6_02_battle_marks"
        | "ch8_02_graduation_trial" => ("M01", 22, 16, "论道演武台"),
        "ch4_01_enter_pet_realm" | "ch4_02_capture_wild_pet" => {
            ("L01", 28, 21, "万灵古坛 · 暗雷捕捉区")
        }
        "ch6_03_npc_bond_and_event" | "ch6_04_npc_gift_and_party_invite" => (
            "M01",
            20,
            12,
            "天京仙城 · 拟人道友结交",
        ),
        "ch7_00_daily_hub_and_auto_nav" => ("M01", 16, 19, "天京仙城 · 日常指引导航"),
        "ch7_01_nine_heavens_tower" => ("M01", 26, 12, "九重问道塔入口"),
        "ch7_02_taixu_labyrinth" => ("M01", 12, 22, "太虚秘境接引阵"),
        "ch8_01_guild_and_war_cycle" => ("G01", 18, 16, "仙盟聚义山庄大殿"),
        _ if matches!(active_map_id, "S01" | "S02" | "S03" | "S04") => {
            (active_map_id, 18, 14, "本门掌门演法坛")
        }
        _ => return None,
    };

    if active_map_id != want_map {
        return None;
    }
    let (tx, ty) = active_map
        .and_then(|m| nearest_walkable_tile(m, raw_tx, raw_ty))
        .unwrap_or((raw_tx, raw_ty));
    let world_pos = tile_to_world(tx as f32, ty as f32);
    Some(GuideWorldTarget {
        map_id: active_map_id.to_string(),
        tile_x: tx,
        tile_y: ty,
        world_pos,
        label_zh: label_zh.to_string(),
    })
}

/// Pure smooth arrival fade factor (`0.0` at `<= 1.2` world units, `1.0` at `>= 3.2` units).
pub fn arrival_beacon_alpha(player_world: (f32, f32), target_world: (f32, f32)) -> f32 {
    let dx = target_world.0 - player_world.0;
    let dz = target_world.1 - player_world.1;
    let dist = (dx * dx + dz * dz).sqrt();
    ((dist - 1.2) / 2.0).clamp(0.0, 1.0)
}

/// Sample up to `max_dots` evenly spaced world points along the A* path from player to target.
pub fn sample_guide_beacon_chain(
    player_world: (f32, f32),
    target_world: (f32, f32),
    active_map: Option<&MapData>,
    max_dots: usize,
) -> Vec<(f32, f32)> {
    let max_dots = max_dots.clamp(2, 24);
    let mut polyline = vec![player_world];
    if let Some(map) = active_map {
        let astar = find_smooth_world_path(map, player_world, target_world);
        if astar.is_empty() {
            polyline.push(target_world);
        } else {
            polyline.extend(astar);
        }
    } else {
        polyline.push(target_world);
    }

    let mut seg_lens = Vec::with_capacity(polyline.len().saturating_sub(1));
    let mut total_len = 0.0f32;
    for w in polyline.windows(2) {
        let d = ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt();
        seg_lens.push(d);
        total_len += d;
    }
    if total_len < 0.25 {
        return Vec::new();
    }

    let spacing = (total_len / (max_dots as f32)).max(0.85);
    let count = ((total_len / spacing).floor() as usize).clamp(2, max_dots);
    let mut out = Vec::with_capacity(count);
    for i in 1..count {
        let target_d = total_len * (i as f32 / count as f32);
        if let Some(pt) = sample_polyline_at(&polyline, &seg_lens, target_d) {
            out.push(pt);
        }
    }
    out
}

fn sample_polyline_at(
    pts: &[(f32, f32)],
    seg_lens: &[f32],
    dist: f32,
) -> Option<(f32, f32)> {
    let mut acc = 0.0f32;
    for (idx, &slen) in seg_lens.iter().enumerate() {
        if acc + slen >= dist && slen > 1e-4 {
            let t = ((dist - acc) / slen).clamp(0.0, 1.0);
            let a = pts[idx];
            let b = pts[idx + 1];
            return Some((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
        }
        acc += slen;
    }
    pts.last().copied()
}

/// Paint the click-through 2.5D jade light-chain and rotating Eight-Trigram target beacon.
/// Returns the number of projected chain orbs painted (`0` when faded out or on another map).
pub fn show_guide_world_beacon(
    ctx: &egui::Context,
    state: &GuideClientState,
    game_data: &GameData,
    bctx: &GuideWorldBeaconCtx<'_>,
    time_secs: f32,
) -> usize {
    let Some(snap) = state.snapshot.as_ref() else {
        return 0;
    };
    if snap.mode != WireGuideMode::Active || state.collapsed {
        return 0;
    }
    let Some(step) = active_step_spec(game_data, snap) else {
        return 0;
    };
    let Some(target) = resolve_step_world_target(&step.id, bctx.active_map_id, bctx.active_map)
    else {
        return 0;
    };
    let fade = arrival_beacon_alpha(bctx.player_world, target.world_pos);
    if fade <= 0.02 {
        return 0;
    }

    let screen = ctx.content_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Middle,
        egui::Id::new("xm_xianguide_world_beacon_layer"),
    ));

    let project = |wx: f32, wz: f32, y_lift: f32| -> Option<egui::Pos2> {
        let wy = bctx
            .active_map
            .map(|m| m.sample_surface_height(wx, wz))
            .unwrap_or(0.0);
        let [u, v] = bctx.camera.project_to_norm(
            Vec3::new(wx, wy + y_lift, wz),
            bctx.viewport_w.max(1),
            bctx.viewport_h.max(1),
        )?;
        if !(-0.1..=1.1).contains(&u) || !(-0.1..=1.1).contains(&v) {
            return None;
        }
        Some(egui::pos2(
            screen.left() + u * screen.width(),
            screen.top() + v * screen.height(),
        ))
    };

    // 1. Flowing jade A* light-chain orbs
    let chain = sample_guide_beacon_chain(bctx.player_world, target.world_pos, bctx.active_map, 20);
    let mut painted_orbs = 0usize;
    let mut prev_screen: Option<egui::Pos2> = None;
    for (idx, &(wx, wz)) in chain.iter().enumerate() {
        let Some(p) = project(wx, wz, 0.14) else {
            prev_screen = None;
            continue;
        };
        let wave = 0.5 + 0.5 * (time_secs * 5.2 - idx as f32 * 0.55).sin();
        let alpha = ((90.0 + 130.0 * wave) * fade) as u8;
        if let Some(prev) = prev_screen {
            let line_col = egui::Color32::from_rgba_unmultiplied(
                JADE_HI.r(),
                JADE_HI.g(),
                JADE_HI.b(),
                (alpha as f32 * 0.45) as u8,
            );
            painter.line_segment([prev, p], egui::Stroke::new(2.0, line_col));
        }
        let r_outer = 4.0 + 2.5 * wave;
        painter.circle_filled(
            p,
            r_outer,
            egui::Color32::from_rgba_unmultiplied(JADE_HI.r(), JADE_HI.g(), JADE_HI.b(), alpha / 2),
        );
        painter.circle_filled(
            p,
            2.2 + 0.8 * wave,
            egui::Color32::from_rgba_unmultiplied(GOLD_HI.r(), GOLD_HI.g(), GOLD_HI.b(), alpha),
        );
        prev_screen = Some(p);
        painted_orbs += 1;
    }

    // 2. Rotating Eight-Trigram (八卦) beacon + floating target plaque at destination
    if let Some(dest_p) = project(target.world_pos.0, target.world_pos.1, 0.08) {
        paint_bagua_beacon(&painter, dest_p, &target.label_zh, time_secs, fade);
    }

    painted_orbs
}

fn paint_bagua_beacon(
    painter: &egui::Painter,
    center: egui::Pos2,
    label_zh: &str,
    time_secs: f32,
    fade: f32,
) {
    let a = (220.0 * fade) as u8;
    let jade = egui::Color32::from_rgba_unmultiplied(JADE_HI.r(), JADE_HI.g(), JADE_HI.b(), a);
    let gold = egui::Color32::from_rgba_unmultiplied(GOLD_HI.r(), GOLD_HI.g(), GOLD_HI.b(), a);

    // Elliptical ground ring (2.5D foreshortened 8-gon) rotating smoothly
    let rx = 24.0;
    let ry = 13.0;
    let spin = time_secs * 1.1;
    let mut ring = Vec::with_capacity(9);
    for i in 0..8 {
        let ang = spin + (i as f32) * (TAU / 8.0);
        let pt = egui::pos2(center.x + ang.cos() * rx, center.y + ang.sin() * ry);
        ring.push(pt);
        let tick = egui::pos2(center.x + ang.cos() * (rx + 5.0), center.y + ang.sin() * (ry + 3.0));
        painter.line_segment([pt, tick], egui::Stroke::new(1.5, gold));
    }
    painter.add(egui::Shape::closed_line(ring, egui::Stroke::new(2.0, jade)));

    // Soft jade vertical spirit pillar + floating label
    let top = egui::pos2(center.x, center.y - 42.0);
    painter.line_segment(
        [center, top],
        egui::Stroke::new(
            2.5,
            egui::Color32::from_rgba_unmultiplied(JADE_HI.r(), JADE_HI.g(), JADE_HI.b(), a / 2),
        ),
    );
    let plaque = egui::Rect::from_center_size(
        egui::pos2(center.x, center.y - 54.0),
        egui::vec2((label_zh.chars().count() as f32 * 12.5 + 18.0).clamp(96.0, 210.0), 22.0),
    );
    painter.rect_filled(
        plaque,
        5.0,
        egui::Color32::from_rgba_unmultiplied(15, 24, 32, (215.0 * fade) as u8),
    );
    painter.rect_stroke(plaque, 5.0, egui::Stroke::new(1.0, gold), egui::StrokeKind::Inside);
    painter.text(
        plaque.center(),
        egui::Align2::CENTER_CENTER,
        label_zh,
        egui::FontId::proportional(11.0),
        TEXT_PRIMARY,
    );
}


/// Paint the 2.5D jade A* light-chain + rotating Eight-Trigram ground beacon for ANY active
/// daily guide or NPC auto-navigation target on the current map.
pub fn show_active_auto_nav_beacon(
    ctx: &egui::Context,
    target: &super::AutoNavigateTarget,
    bctx: &GuideWorldBeaconCtx<'_>,
    time_secs: f32,
) -> usize {
    if bctx.active_map_id != target.map_id {
        return 0;
    }
    let world_pos = tile_to_world(target.tile_x as f32, target.tile_y as f32);
    let fade = arrival_beacon_alpha(bctx.player_world, world_pos);
    if fade <= 0.02 {
        return 0;
    }
    let screen = ctx.content_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Middle,
        egui::Id::new("xm_auto_nav_world_beacon_layer"),
    ));
    let project = |wx: f32, wz: f32, y_lift: f32| -> Option<egui::Pos2> {
        let wy = bctx
            .active_map
            .map(|m| m.sample_surface_height(wx, wz))
            .unwrap_or(0.0);
        let [u, v] = bctx.camera.project_to_norm(
            Vec3::new(wx, wy + y_lift, wz),
            bctx.viewport_w.max(1),
            bctx.viewport_h.max(1),
        )?;
        if !(-0.1..=1.1).contains(&u) || !(-0.1..=1.1).contains(&v) {
            return None;
        }
        Some(egui::pos2(
            screen.left() + u * screen.width(),
            screen.top() + v * screen.height(),
        ))
    };

    let chain = sample_guide_beacon_chain(bctx.player_world, world_pos, bctx.active_map, 20);
    let mut painted = 0usize;
    let mut prev: Option<egui::Pos2> = None;
    for (idx, &(wx, wz)) in chain.iter().enumerate() {
        let Some(p) = project(wx, wz, 0.14) else {
            prev = None;
            continue;
        };
        let wave = 0.5 + 0.5 * (time_secs * 5.2 - idx as f32 * 0.55).sin();
        let alpha = ((95.0 + 135.0 * wave) * fade) as u8;
        if let Some(prev_p) = prev {
            painter.line_segment(
                [prev_p, p],
                egui::Stroke::new(
                    2.0,
                    egui::Color32::from_rgba_unmultiplied(JADE_HI.r(), JADE_HI.g(), JADE_HI.b(), alpha / 2),
                ),
            );
        }
        painter.circle_filled(
            p,
            2.4 + 0.9 * wave,
            egui::Color32::from_rgba_unmultiplied(GOLD_HI.r(), GOLD_HI.g(), GOLD_HI.b(), alpha),
        );
        prev = Some(p);
        painted += 1;
    }
    if let Some(dest) = project(world_pos.0, world_pos.1, 0.08) {
        paint_bagua_beacon(&painter, dest, &target.npc_label, time_secs, fade);
    }
    painted
}
