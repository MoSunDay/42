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

/// Append sculpted 2.5D Guofeng Xianxia Battle Sanctuary floor, curated uncropped landmarks,
/// sculpted bronze censers, warm stone lanterns, corner garden flora & GPU weather particles.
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

    let mut place = |aid: &str, pos: [f32; 3], scale: f32, yaw_deg: f32| {
        if catalog.has_visual(aid) {
            let mut r = SceneDrawRequest::new(aid, pos);
            r.scale = scale;
            r.yaw_deg = yaw_deg;
            r.time_sec = time_sec;
            draws.push(r);
        }
    };

    // 1. Gracefully framed north sanctuary focal landmark perched on its raised shrine plinth
    let (north_landmark, north_scale) = match map_id {
        "M01" => ("scene_stone_torii", 0.78f32),
        "M02" | "M03" => ("scene_peach_tree", 0.94),
        "M04" => ("scene_mozhu_bamboo", 0.96),
        "M05" => ("scene_longgong_coral", 0.92),
        "M06" => ("scene_jianzhong_stele", 0.88),
        "M07" => ("scene_leize_thunder_pillar", 0.82),
        "M08" => ("scene_ice_arch", 0.86),
        "M09" => ("scene_huoshan_lava_altar", 0.88),
        "M10" => ("scene_youming_rift_altar", 0.86),
        _ => (landmark, 0.80),
    };
    place(north_landmark, [0.0, -0.20, -6.18], north_scale, 0.0);

    // 2. Twin sculpted bronze incense burners perched cleanly on dedicated north terrace pedestals
    let censer_aid = match map_id {
        "M09" => "scene_brazier_fire",
        "M08" => "scene_crystal_cluster",
        "M05" => "scene_crystal_cluster",
        _ => "scene_incense_burner",
    };
    place(censer_aid, [-2.55, -0.18, -5.65], 0.80, 12.0);
    place(censer_aid, [2.55, -0.18, -5.65], 0.80, -12.0);

    // 3. Four warm glowing stone lantern posts on the outer terrace (zero fighter or balustrade occlusion)
    for &(lx, ly, lz, sc) in &[
        (-6.20f32, -0.22f32, -4.15f32, 0.82f32),
        (6.20, -0.22, -4.15, 0.82),
        (-7.75, -0.22, 2.05, 0.82),
        (7.75, -0.22, 2.05, 0.82),
    ] {
        place("scene_lantern_post", [lx, ly, lz], sc, 0.0);
    }

    // 4. Biome-curated corner garden flora & scenic ornaments perched on the 4 sculpted corner islets
    let (flora_north, flora_south, accent_prop, weather_kind) = match map_id {
        "M02" | "M03" => ("scene_peach_tree", "scene_willow_tree", "scene_flower_bush", "petals"),
        "M04" => ("scene_mozhu_bamboo", "scene_pine_ancient", "scene_flower_bush", "fireflies"),
        "M05" => ("scene_longgong_coral", "scene_crystal_cluster", "scene_lotus_pond", "bubbles"),
        "M06" => ("scene_pine_ancient", "scene_jianzhong_stele", "scene_sword_rack", "fireflies"),
        "M07" => ("scene_xuanlei_conduit", "scene_crystal_cluster", "scene_rock_mountain", "thunder"),
        "M08" => ("scene_crystal_cluster", "scene_pine_ancient", "scene_rock_mountain", "snow"),
        "M09" => ("scene_volcanic_vent", "scene_rock_mountain", "scene_brazier_fire", "embers"),
        "M10" => ("scene_crystal_cluster", "scene_yinyang_stele", "scene_dead_tree", "wisps"),
        _ => ("scene_peach_tree", "scene_pine_ancient", "scene_flower_bush", "petals"),
    };
    // Upper corner garden trees framing left & right skyline
    place(flora_north, [-7.85, -0.10, -5.05], 0.96, 22.0);
    place(flora_north, [7.85, -0.10, -5.05], 0.96, -24.0);
    // Mid-flank & lower corner islets framing the lotus pond corners cleanly
    place(flora_south, [-8.35, -0.14, 5.85], 0.88, 18.0);
    place(flora_south, [8.35, -0.14, 5.85], 0.88, -18.0);
    place(accent_prop, [-6.55, -0.22, -5.75], 0.78, 16.0);
    place(accent_prop, [6.55, -0.22, -5.75], 0.78, -16.0);

    // 5. GPU-animated ambient petals / snow / embers / fireflies drifting across the battle sky
    let mut wreq = SceneDrawRequest::new(format!("__weather__:{weather_kind}"), [0.0, 0.0, 0.0]);
    wreq.cast_shadow = false;
    wreq.anim_name = None;
    wreq.time_sec = time_sec;
    draws.push(wreq);
}
