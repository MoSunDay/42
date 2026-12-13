//! Real 10-map continuous 3D terrain draws & Guofeng battle arena floor builder.

use xianforge_core::core::palette::hex_to_rgb;
use xianforge_core::MapData;

use crate::catalog::AssetCatalog;
use crate::render_core::{Camera25D, SceneDrawRequest};

use super::{map_theme, tile_to_world};

/// Append single-draw-call continuous 3D terraced terrain + animated water/lava + decals +
/// GPU weather particles + all frustum-culled elevation-grounded landmarks/NPCs/portals from `MapData`.
#[allow(clippy::too_many_arguments)]
pub fn append_real_map_draws(
    draws: &mut Vec<SceneDrawRequest>,
    catalog: &AssetCatalog,
    map: &MapData,
    _map_id: &str,
    camera: &Camera25D,
    viewport_aspect: f32,
    time_sec: f32,
    has_territory_lord: bool,
) {
    let half_w = camera.half_height * viewport_aspect.max(0.8);
    let pitch_sin = camera.pitch_deg.to_radians().sin().max(0.35);
    let span_x = half_w + 4.5;
    let span_z = (camera.half_height / pitch_sin) + 5.5;

    // 1. Single-draw-call continuous terrain, 3D terraced cliffs, bridges, animated water/lava & decals!
    let mut terrain_req = SceneDrawRequest::new(format!("__terrain__:{}", map.id), [0.0, 0.0, 0.0]);
    terrain_req.cast_shadow = false;
    terrain_req.anim_name = None;
    terrain_req.time_sec = time_sec;
    draws.push(terrain_req);

    // 2. All real map props placed at exact sub-tile (x+ox, surface_y+ey, y+oy) with continuous yaw & scale
    for prop in &map.props {
        if !catalog.has_visual(&prop.asset_id) {
            continue;
        }
        let gx = prop.x as f32 + prop.offset_x;
        let gy = prop.y as f32 + prop.offset_y;
        let (wx, wz) = tile_to_world(gx, gy);
        if (wx - camera.target.x).abs() > span_x + 3.0 || (wz - camera.target.z).abs() > span_z + 3.0
        {
            continue;
        }
        let use_cell_base_y = matches!(
            prop.asset_id.as_str(),
            "scene_stone_stairs"
                | "scene_jade_railing"
                | "scene_stone_bridge"
                | "scene_wood_bridge"
                | "scene_starlight_bridge"
                | "scene_city_wall"
        );
        let wy = if use_cell_base_y {
            map.surface_height_at_cell(prop.x, prop.y) + prop.elevation_offset
        } else {
            map.sample_surface_height(gx, gy) + prop.elevation_offset
        };
        let mut req = SceneDrawRequest::new(&prop.asset_id, [wx, wy, wz]);
        req.scale = prop.scale;
        req.time_sec = time_sec;
        if prop.yaw_deg.abs() > 0.01 {
            req.yaw_deg = prop.yaw_deg;
        } else if prop.asset_id.starts_with("npc_") {
            req.yaw_deg = if prop.x < map.width / 2 { 15.0 } else { -15.0 };
        }
        if !prop.tint.is_empty() {
            let tc = hex_to_rgb(&prop.tint);
            req.dye_tint = [tc.x, tc.y, tc.z, 0.45];
        }
        if matches!(
            prop.asset_id.as_str(),
            "scene_lotus_pond"
                | "scene_stone_bridge"
                | "scene_wood_bridge"
                | "scene_starlight_bridge"
                | "scene_stone_stairs"
        ) {
            req.cast_shadow = false;
        }
        if (prop.asset_id == "scene_guild_banner" || prop.asset_id == "scene_guild_statue")
            && has_territory_lord
        {
            req.grade_highlight = Some(game_data::Grade::Jia);
        }
        draws.push(req);
    }

    // 3. GPU-animated ambient weather particle layer orbiting camera target (1 draw call!)
    let weather = map.atmosphere.weather.as_str();
    if weather != "none" && !weather.is_empty() && map.atmosphere.particle_density > 0.05 {
        let mut wreq = SceneDrawRequest::new(
            format!("__weather__:{weather}"),
            [camera.target.x, 0.0, camera.target.z],
        );
        wreq.cast_shadow = false;
        wreq.anim_name = None;
        wreq.time_sec = time_sec;
        draws.push(wreq);
    }
}

/// Append sculpted 2.5D Guofeng turn-based battle arena floor & biome backdrop landmarks.
pub fn append_battle_arena_draws(
    draws: &mut Vec<SceneDrawRequest>,
    catalog: &AssetCatalog,
    map_id: &str,
    time_sec: f32,
) {
    let (landmark, _, _) = map_theme(map_id);
    let mut arena = SceneDrawRequest::new(format!("__arena__:{map_id}"), [0.0, 0.0, 0.0]);
    arena.cast_shadow = false;
    arena.anim_name = None;
    arena.time_sec = time_sec;
    draws.push(arena);

    if catalog.has_visual(landmark) {
        let mut bg = SceneDrawRequest::new(landmark, [0.0, 0.0, -5.2]);
        bg.scale = 1.45;
        bg.time_sec = time_sec;
        draws.push(bg);
    }
    if catalog.has_visual("scene_lantern_post") {
        for sx in [-5.2f32, 5.2] {
            let mut l = SceneDrawRequest::new("scene_lantern_post", [sx, 0.0, -3.9]);
            l.scale = 1.08;
            l.time_sec = time_sec;
            draws.push(l);
        }
    }
}

