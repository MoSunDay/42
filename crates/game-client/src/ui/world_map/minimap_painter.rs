//! 20x-Detail Terrain-Shaded & Elevation-Contoured Guofeng HUD Minimap (`minimap_painter.rs`).
//!
//! Replaces the old 32×20 flat dual-color cell grid with a lazily baked 192×120 GPU texture
//! faithfully depicting terrain biomes (jade grass, marble plaza, turquoise waters with ripples,
//! molten lava fissures, obsidian slates, bridges), NW directional elevation relief shading,
//! terrace ink rims, building footprints, animated rotating portal sigils, and a gilded sword beacon.

use std::f32::consts::TAU;

use xianforge_core::MapData;

use crate::ui::typography::font_display;
use crate::ui::ui_pet_realm_hud::{paint_pet_realm_minimap_beacons, PetRealmHudState};
use crate::ui::ui_theme::{
    BG_INSET, BORDER_GOLD, BORDER_SUBTLE, EMBER_HI, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI,
};
use crate::ui::ui_world_hud::WorldHudContext;
use crate::ui::world_map::noise_field::{fbm, hash2d, mix_rgb, scroll_vignette, write_rgba};

pub const MINIMAP_TEX_W: usize = 192;
pub const MINIMAP_TEX_H: usize = 120;

const MINIMAP_CACHE_KEY: &str = "xm_minimap_cached_tex_v1";

#[derive(Clone)]
struct CachedMinimapTex {
    map_id: String,
    handle: egui::TextureHandle,
}

/// Pure pixel baker producing a rich 192×120 terrain/elevation/prop top-down relief painting for `map`.
pub fn bake_minimap_rgba(map: &MapData, w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    let mw = map.width.max(1);
    let mh = map.height.max(1);

    // Precompute blocking architectural footprint mask for crisp top-down miniature roofs
    let mut building_mask = vec![false; mw * mh];
    for prop in &map.props {
        if prop.blocks && !prop.asset_id.starts_with("npc_") {
            for (cx, cy) in prop.footprint_cells(mw, mh) {
                building_mask[cy * mw + cx] = true;
            }
        }
    }

    for py in 0..h {
        let fy = (py as f32 + 0.5) / h as f32 * mh as f32;
        let my = (fy as usize).min(mh - 1);
        for px in 0..w {
            let fx = (px as f32 + 0.5) / w as f32 * mw as f32;
            let mx = (fx as usize).min(mw - 1);
            let tid = map.tile_at(mx, my);
            let elev = map.elevation_at(mx, my) as i32;
            let walkable = map.is_walkable(mx, my);

            // Sample neighboring elevations for NW directional topographic hillshade + terrace edge rim
            let e_l = map.elevation_at(mx.saturating_sub(1), my) as i32;
            let e_r = map.elevation_at((mx + 1).min(mw - 1), my) as i32;
            let e_u = map.elevation_at(mx, my.saturating_sub(1)) as i32;
            let e_d = map.elevation_at(mx, (my + 1).min(mh - 1)) as i32;
            let is_terrace_rim = e_l != elev || e_r != elev || e_u != elev || e_d != elev;
            let slope = ((e_l - e_r) + (e_u - e_d)) as f32;
            let relief = (0.86 + elev as f32 * 0.08 - slope * 0.09).clamp(0.62, 1.24);

            let mut rgb = terrain_minimap_rgb(tid);
            // Organic water ripple / lava fissure modulation
            if tid == 6 || tid == 13 {
                let rip = fbm(fx * 0.34, fy * 0.34, 3, 613) * 0.28;
                rgb = mix_rgb(rgb, [0.36, 0.76, 0.84], rip);
            } else if tid == 14 {
                let glow = fbm(fx * 0.36, fy * 0.36, 3, 647);
                let vein = ((glow - 0.48).max(0.0) * 2.4).clamp(0.0, 1.0);
                rgb = mix_rgb(rgb, [0.98, 0.64, 0.18], vein * 0.58);
            } else if !walkable && tid != 0 && tid != 7 {
                rgb = [rgb[0] * 0.62, rgb[1] * 0.62, rgb[2] * 0.65];
            }

            rgb = [rgb[0] * relief, rgb[1] * relief, rgb[2] * relief];

            // Crisp dark ink terrace edge contour
            if is_terrace_rim && tid != 0 && tid != 6 && tid != 14 {
                rgb = mix_rgb(rgb, [0.06, 0.09, 0.14], 0.36);
            }
            // Sculpted miniature roof silhouette for blocking structures
            if building_mask[my * mw + mx] {
                rgb = mix_rgb(rgb, [0.76, 0.60, 0.36], 0.52);
            }

            // Fine parchment micro-grain + subtle vignette
            let grain = 0.96 + hash2d(px as i32, py as i32, 409) * 0.08;
            let vig = scroll_vignette((px as f32 + 0.5) / w as f32, (py as f32 + 0.5) / h as f32);
            rgb = [rgb[0] * grain * vig, rgb[1] * grain * vig, rgb[2] * grain * vig];
            write_rgba(&mut out, py * w + px, rgb);
        }
    }
    out
}

fn terrain_minimap_rgb(tid: u8) -> [f32; 3] {
    match tid {
        0 => [0.06, 0.09, 0.15],  // void
        1 => [0.36, 0.43, 0.48],  // flagstone
        2 => [0.22, 0.45, 0.34],  // grass_jade
        3 => [0.16, 0.46, 0.58],  // longgong_sea
        4 => [0.54, 0.70, 0.84],  // kunlun_frost
        5 => [0.26, 0.27, 0.34],  // volcanic_obsidian
        6 => [0.08, 0.30, 0.42],  // water
        7 => [0.28, 0.23, 0.20],  // cliff
        8 => [0.64, 0.60, 0.52],  // jade_marble
        9 => [0.50, 0.41, 0.30],  // dirt_path
        10 => [0.30, 0.52, 0.39], // flower_meadow
        11 => [0.16, 0.36, 0.29], // bamboo_moss
        12 => [0.24, 0.19, 0.34], // youming_slate
        13 => [0.18, 0.52, 0.62], // shallow_water
        14 => [0.76, 0.24, 0.10], // lava_river
        15 => [0.68, 0.56, 0.36], // bridge
        _ => [0.22, 0.30, 0.34],
    }
}

fn ensure_minimap_texture(ctx: &egui::Context, map: &MapData) -> egui::TextureHandle {
    if let Some(cached) = ctx.data(|d| d.get_temp::<CachedMinimapTex>(egui::Id::new(MINIMAP_CACHE_KEY))) {
        if cached.map_id == map.id {
            return cached.handle;
        }
    }
    let rgba = bake_minimap_rgba(map, MINIMAP_TEX_W, MINIMAP_TEX_H);
    let img = egui::ColorImage::from_rgba_unmultiplied([MINIMAP_TEX_W, MINIMAP_TEX_H], &rgba);
    let handle = ctx.load_texture(format!("xm_minimap:{}", map.id), img, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::new(MINIMAP_CACHE_KEY),
            CachedMinimapTex { map_id: map.id.clone(), handle: handle.clone() },
        );
    });
    handle
}

/// Paint the upgraded 20x-detail interactive Guofeng HUD minimap inside `rect`.
pub fn paint_xianxia_minimap(
    ctx: &egui::Context,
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

    let t = anim_secs as f32;
    let tex = ensure_minimap_texture(ctx, map);
    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    p.image(tex.id(), rect.shrink(1.0), uv, egui::Color32::WHITE);

    let (mw, mh) = (map.width.max(1) as f32, map.height.max(1) as f32);
    let to_pt = |gx: f32, gy: f32| {
        egui::pos2(
            rect.min.x + (gx / mw).clamp(0.0, 1.0) * rect.width(),
            rect.min.y + (gy / mh).clamp(0.0, 1.0) * rect.height(),
        )
    };

    // 1. Rotating cyan-gold portal sigils
    for mk in map.markers.iter().filter(|m| m.kind == "portal") {
        let pt = to_pt(mk.x as f32, mk.y as f32);
        let spin = t * 1.4;
        p.circle_filled(pt, 4.4, SAFE_HI.linear_multiply(0.24));
        p.circle_stroke(pt, 3.6, egui::Stroke::new(1.0, SAFE_HI));
        let a = pt + egui::vec2(spin.cos() * 3.6, spin.sin() * 3.6);
        let b = pt - egui::vec2(spin.cos() * 3.6, spin.sin() * 3.6);
        p.line_segment([a, b], egui::Stroke::new(0.8, GOLD_HI.linear_multiply(0.85)));
    }

    // 2. Gilded diamond NPC markers
    for prop in map.props.iter().filter(|pr| pr.asset_id.starts_with("npc_")) {
        let pt = to_pt(prop.x as f32, prop.y as f32);
        let diamond = vec![
            pt + egui::vec2(0.0, -3.2),
            pt + egui::vec2(2.6, 0.0),
            pt + egui::vec2(0.0, 3.2),
            pt + egui::vec2(-2.6, 0.0),
        ];
        p.add(egui::Shape::convex_polygon(diamond, GOLD_HI, egui::Stroke::new(0.6, egui::Color32::from_rgb(18, 14, 8))));
    }

    // 3. Peer cultivators (jade dots with subtle halo)
    for &(px, py) in wctx.peer_tiles {
        let pt = to_pt(px, py);
        p.circle_filled(pt, 3.8, JADE_HI.linear_multiply(0.22));
        p.circle_filled(pt, 2.2, JADE_HI);
    }

    // 4. Wanling Pet Realm live hourly Bing+ boss beacons
    if wctx.active_map_id == wctx.game_data.pet_realm.map_id {
        paint_pet_realm_minimap_beacons(p, rect, mw, mh, pet_realm, anim_secs);
    }

    // 5. Dotted golden walk-path trajectory + destination ripple
    let self_pt = to_pt(wctx.player_tile.0, wctx.player_tile.1);
    let mut heading = egui::vec2(0.0, -1.0);
    if let Some((dx, dy)) = wctx.walk_dest_tile {
        let dst_pt = to_pt(dx as f32, dy as f32);
        let diff = dst_pt - self_pt;
        if diff.length_sq() > 1.0 {
            heading = diff.normalized();
        }
        let steps = ((diff.length() / 6.0).round() as usize).clamp(3, 24);
        for i in 1..steps {
            let u = i as f32 / steps as f32;
            let dot = self_pt + diff * u;
            p.circle_filled(dot, 1.1, GOLD_HI.linear_multiply(0.75));
        }
        let r_pulse = 3.0 + 2.0 * (t * 4.0).sin().abs();
        p.circle_stroke(dst_pt, r_pulse, egui::Stroke::new(1.1, GOLD_HI));
    }

    // 6. Player golden sword-chevron beacon with breathing halo
    let perp = egui::vec2(-heading.y, heading.x);
    let pulse = 0.5 + 0.5 * (t * 3.2).sin();
    p.circle_filled(self_pt, 5.5 + pulse * 2.0, GOLD_HI.linear_multiply(0.22));
    let arrow = vec![
        self_pt + heading * 5.2,
        self_pt - heading * 3.2 + perp * 3.4,
        self_pt - heading * 1.4,
        self_pt - heading * 3.2 - perp * 3.4,
    ];
    p.add(egui::Shape::convex_polygon(arrow, EMBER_HI, egui::Stroke::new(1.0, GOLD_HI)));

    // 7. Carved miniature Bagua North Compass in top-right corner
    let cp = egui::pos2(rect.max.x - 13.0, rect.min.y + 13.0);
    p.circle_filled(cp, 9.0, egui::Color32::from_rgba_unmultiplied(10, 16, 28, 205));
    p.circle_stroke(cp, 9.0, egui::Stroke::new(0.9, BORDER_GOLD.linear_multiply(0.82)));
    for k in 0..4 {
        let a = k as f32 * TAU * 0.25;
        p.line_segment(
            [cp + egui::vec2(a.cos() * 6.5, a.sin() * 6.5), cp + egui::vec2(a.cos() * 8.8, a.sin() * 8.8)],
            egui::Stroke::new(0.7, BORDER_GOLD.linear_multiply(0.65)),
        );
    }
    p.text(cp, egui::Align2::CENTER_CENTER, "北", font_display(8.2), GOLD_HI);
    let _ = PVP_HI; // reserved for PVP alert glow

    // 8. Double-bezel gilded Guofeng frame + 4 corner ticks
    p.rect_stroke(rect, 5.0, egui::Stroke::new(1.2, BORDER_GOLD.linear_multiply(0.78)), egui::StrokeKind::Inside);
    p.rect_stroke(rect.shrink(2.5), 3.5, egui::Stroke::new(0.55, BORDER_GOLD.linear_multiply(0.32)), egui::StrokeKind::Inside);
    let tick = 7.0;
    for (pt, sx, sy) in [
        (rect.min + egui::vec2(3.5, 3.5), 1.0f32, 1.0f32),
        (egui::pos2(rect.max.x - 3.5, rect.min.y + 3.5), -1.0, 1.0),
        (egui::pos2(rect.min.x + 3.5, rect.max.y - 3.5), 1.0, -1.0),
        (rect.max - egui::vec2(3.5, 3.5), -1.0, -1.0),
    ] {
        p.line_segment([pt, pt + egui::vec2(tick * sx, 0.0)], egui::Stroke::new(1.1, GOLD_HI.linear_multiply(0.78)));
        p.line_segment([pt, pt + egui::vec2(0.0, tick * sy)], egui::Stroke::new(1.1, GOLD_HI.linear_multiply(0.78)));
    }
}
