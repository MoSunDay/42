//! Platform-neutral (Native + WASM) 2.5D Turn-Based World Map Layout, Pathfinding & Arena Floor.

mod map_draws;
mod pathfinding;

pub use map_draws::{append_battle_arena_draws, append_real_map_draws};
pub use pathfinding::{
    can_step_world_point, find_smooth_world_path, is_world_point_clear, is_world_point_walkable,
    map_spawn_tile, nearest_walkable_tile,
};

use xianforge_core::core::math3d::Vec3;
use xianforge_core::core::palette::hex_to_rgb;
use xianforge_core::MapData;

/// World spacing per logical `MapData` tile (`20x16` / `22x16` maps).
pub const TILE_WORLD_SIZE: f32 = 1.25;
/// `tile_ground` procedural mesh is a diamond of half-diagonal `0.72` (side `0.72 * sqrt(2) = 1.0182`).
/// Rotating it by `45°` yields an axis-aligned square; scaling by `1.24` yields width `1.262`
/// (`+0.012` overlap across `TILE_WORLD_SIZE = 1.25`) so ground tiles join with ZERO cracks!
pub const TILE_MESH_SCALE: f32 = 1.24;
/// Top face of `tile_ground` mesh sits at local `y ≈ 0.195`; shifting by `-0.242` puts the
/// walkable ground surface flush at `y = 0.0` so character feet & contact shadows rest cleanly on top.
pub const TILE_GROUND_Y: f32 = -0.242;

/// Smooth player walking speed in world units/sec (~4.3 tiles/sec, crisp like 梦幻西游/神武).
pub const PLAYER_WALK_SPEED: f32 = 5.4;

/// Convert `(tile_x, tile_y)` grid center into 3D world `(x, 0, z)`.
#[inline]
pub fn tile_to_world(tx: f32, ty: f32) -> (f32, f32) {
    (tx * TILE_WORLD_SIZE, ty * TILE_WORLD_SIZE)
}

/// Convert 3D world `(wx, wz)` into continuous tile coordinates.
#[inline]
pub fn world_to_tile_f32(wx: f32, wz: f32) -> (f32, f32) {
    (wx / TILE_WORLD_SIZE, wz / TILE_WORLD_SIZE)
}

/// Per-map background sky/horizon clear color & primary arena landmark/tile theme.
pub fn map_theme(map_id: &str) -> (&'static str, &'static str, [f64; 4]) {
    match map_id {
        "M01" => ("scene_changan_pavilion", "scene_tile_flagstone", [0.09, 0.13, 0.20, 1.0]),
        "M02" => ("scene_peach_tree", "scene_tile_grass_jade", [0.08, 0.15, 0.14, 1.0]),
        "M03" => ("scene_yaowang_furnace", "scene_tile_grass_jade", [0.07, 0.15, 0.12, 1.0]),
        "M04" => ("scene_mozhu_bamboo", "scene_tile_grass_jade", [0.06, 0.13, 0.12, 1.0]),
        "M05" => ("scene_longgong_coral", "scene_tile_longgong_sea", [0.05, 0.12, 0.21, 1.0]),
        "M06" => ("scene_jianzhong_stele", "scene_tile_volcanic_obsidian", [0.13, 0.09, 0.12, 1.0]),
        "M07" => ("scene_leize_thunder_pillar", "scene_tile_flagstone", [0.08, 0.08, 0.18, 1.0]),
        "M08" => ("scene_kunlun_ice_altar", "scene_tile_kunlun_frost", [0.09, 0.15, 0.24, 1.0]),
        "M09" => ("scene_huoshan_lava_altar", "scene_tile_volcanic_obsidian", [0.18, 0.07, 0.06, 1.0]),
        "M10" => ("scene_youming_rift_altar", "scene_tile_volcanic_obsidian", [0.10, 0.06, 0.16, 1.0]),
        _ => ("scene_changan_pavilion", "scene_tile_flagstone", [0.09, 0.13, 0.20, 1.0]),
    }
}

/// Compute map clear/horizon RGBA directly from `MapData.atmosphere.fog_color`.
pub fn map_clear_rgba(map: &MapData) -> [f64; 4] {
    let c = hex_to_rgb(&map.atmosphere.fog_color);
    [
        (c.x * 0.72) as f64,
        (c.y * 0.72) as f64,
        (c.z * 0.78) as f64,
        1.0,
    ]
}


/// Shortest-arc angular interpolation in degrees (`0..360` / `-180..180`).
pub fn lerp_angle_deg(current: f32, target: f32, alpha: f32) -> f32 {
    let mut diff = (target - current) % 360.0;
    if diff > 180.0 {
        diff -= 360.0;
    } else if diff < -180.0 {
        diff += 360.0;
    }
    current + diff * alpha.clamp(0.0, 1.0)
}

/// Gently clamp camera target inside the map so the viewport stays centered on the playable map.
pub fn clamp_camera_to_map(target: Vec3, map: &MapData) -> Vec3 {
    let max_x = (map.width.saturating_sub(1)) as f32 * TILE_WORLD_SIZE;
    let max_z = (map.height.saturating_sub(1)) as f32 * TILE_WORLD_SIZE;
    let margin_x = (TILE_WORLD_SIZE * 8.0).min(max_x * 0.42);
    let margin_z = (TILE_WORLD_SIZE * 6.5).min(max_z * 0.42);
    Vec3::new(
        target.x.clamp(margin_x, (max_x - margin_x).max(margin_x)),
        target.y,
        target.z.clamp(margin_z, (max_z - margin_z).max(margin_z)),
    )
}
