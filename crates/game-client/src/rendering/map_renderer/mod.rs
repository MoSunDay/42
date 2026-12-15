//! Production 2.5D Continuous Terrain Mesh, Beveled 3D Terraced Cliffs, Animated Water/Lava,
//! Ground Decals & GPU-Animated Ambient Weather Particle Compiler (Native + WASM).

mod atmosphere_layers;
mod balustrades;
mod battle_arena;
mod decals;
mod horizon;
mod shore_and_decals;
mod terrain;
mod water_field;
mod weather_and_arena;

pub use atmosphere_layers::{
    compile_map_atmosphere_layers, AtmosphereBuildStats, AtmosphereQuality,
};
pub use battle_arena::compile_battle_arena_mesh;

/// Compile any synthetic map asset prefix (`__terrain__:`, `__weather__:`, `__arena__:`, `__atmosphere__:`).
pub fn try_compile_synthetic_map_asset(
    catalog: &crate::catalog::AssetCatalog,
    asset_id: &str,
) -> Result<Option<(xianforge_core::core::ir::AssetModel, crate::render_core::CompiledMeshData)>, String> {
    if let Some(map_grid_id) = asset_id.strip_prefix("__terrain__:") {
        let map = catalog.load_map(map_grid_id)?;
        let mesh = compile_map_terrain_mesh(&map);
        let mut dummy = xianforge_core::core::ir::AssetModel::new(asset_id, &map.name, "terrain");
        dummy.add_bone("root", None, [0.0; 3], [0.0; 3]);
        return Ok(Some((dummy, mesh)));
    }
    if let Some(weather) = asset_id.strip_prefix("__weather__:") {
        let mesh = compile_weather_particles_mesh(weather);
        let mut dummy = xianforge_core::core::ir::AssetModel::new(asset_id, weather, "weather");
        dummy.add_bone("root", None, [0.0; 3], [0.0; 3]);
        return Ok(Some((dummy, mesh)));
    }
    if let Some(map_id) = asset_id.strip_prefix("__arena__:") {
        let mesh = compile_battle_arena_mesh(map_id);
        let mut dummy = xianforge_core::core::ir::AssetModel::new(asset_id, map_id, "terrain");
        dummy.add_bone("root", None, [0.0; 3], [0.0; 3]);
        return Ok(Some((dummy, mesh)));
    }
    if let Some(map_grid_id) = asset_id.strip_prefix("__atmosphere__:") {
        let map = catalog.load_map(map_grid_id)?;
        let (mesh, _) = compile_map_atmosphere_layers(&map, AtmosphereQuality::High);
        let mut dummy = xianforge_core::core::ir::AssetModel::new(asset_id, &map.name, "atmosphere");
        dummy.add_bone("root", None, [0.0; 3], [0.0; 3]);
        return Ok(Some((dummy, mesh)));
    }
    Ok(None)
}
pub use shore_and_decals::{append_curved_stone_embankments_and_flora, ShoreBuildStats};
pub use terrain::{compile_map_terrain_mesh, tile_splat_weights};
pub use water_field::{
    build_water_distance_field, extract_smooth_shore_contours, is_water_tile, ShorePolyline,
    WaterField,
};
pub use weather_and_arena::{compile_biome_weather_particles_mesh, compile_weather_particles_mesh};

use xianforge_core::core::math3d::Vec3;
use xianforge_core::core::palette::hex_to_rgb;
use xianforge_core::{terrain_spec, MapData};

use crate::render_core::GpuVertex;

pub(super) const SHADER_TERRAIN: u32 = 6;
pub(super) const SHADER_CLIFF: u32 = 7;
pub(super) const SHADER_LAVA: u32 = 8;
pub const SHADER_PORTAL_WATERFALL: u32 = 15;
pub(super) const SHADER_PORTAL_BEAM: u32 = SHADER_PORTAL_WATERFALL;
pub(super) const SHADER_WATER: u32 = 10;
pub(super) const SHADER_WEATHER: u32 = 11;
pub(super) const FLAG_UNLIT: u32 = 1 << 4;

#[inline]
pub(super) fn push_vert(
    verts: &mut Vec<GpuVertex>,
    pos: [f32; 3],
    normal: [f32; 3],
    color: [f32; 3],
    mat_params: [f32; 4],
    flags: u32,
) -> u32 {
    let idx = verts.len() as u32;
    verts.push(GpuVertex {
        pos,
        normal,
        color,
        mat_params,
        flags_and_bone: flags,
        ..GpuVertex::default()
    });
    idx
}

#[inline]
pub(super) fn push_quad(
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
    v0: GpuVertex,
    v1: GpuVertex,
    v2: GpuVertex,
    v3: GpuVertex,
) {
    let base = verts.len() as u32;
    verts.push(v0);
    verts.push(v1);
    verts.push(v2);
    verts.push(v3);
    inds.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

#[inline]
pub(super) fn cell_rgb(tid: u8, checker: bool) -> Vec3 {
    let ts = terrain_spec(tid);
    hex_to_rgb(if checker { ts.color_alt } else { ts.color })
}

#[inline]
pub(super) fn cliff_wall_rgb(map: &MapData, tid: u8) -> Vec3 {
    match tid {
        4 => hex_to_rgb("#6FA6D6"),  // Kunlun glacier wall
        5 => hex_to_rgb("#2F3340"),  // Volcanic basalt cliff
        12 => hex_to_rgb("#2E2342"), // Underworld abyssal rock
        3 => hex_to_rgb("#165B7A"),  // Underwater crystal terrace
        8 => hex_to_rgb("#B5ACA0"),  // Imperial white-jade plaza curb
        1 => hex_to_rgb("#657180"),  // Carved blue-stone terrace
        15 => hex_to_rgb("#63391F"), // Wooden bridge timber sidebeam
        7 => match map.id.as_str() {
            "map_kunlun_pvp" => hex_to_rgb("#628BB3"),
            "map_huoshan_pvp" => hex_to_rgb("#3A2524"),
            "map_youming_pvp" => hex_to_rgb("#2B1F3F"),
            "map_canglan_palace" => hex_to_rgb("#154E6E"),
            _ => hex_to_rgb("#5A4D43"),
        },
        _ => hex_to_rgb("#5E5245"),
    }
}

pub use battle_arena::{arena_stage_theme_for_map, battle_arena_stage_lights, ArenaStageTheme};
