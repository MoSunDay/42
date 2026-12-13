//! Continuous biome-blended 3D terraced terrain, vertical cliff skirt walls, and animated water surface.

use xianforge_core::core::math3d::Vec3;
use xianforge_core::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};
use xianforge_core::{terrain_spec, MapData};

use crate::render_core::{CompiledMeshData, GpuVertex};
use crate::scene_layout::TILE_WORLD_SIZE;

use super::balustrades::append_terrace_balustrades;
use super::decals::{append_decal_geometry, append_portal_beams_and_waterfalls};
use super::horizon::append_outer_horizon_skirt;
use super::{
    cell_rgb, cliff_wall_rgb, push_quad, push_vert, SHADER_CLIFF, SHADER_LAVA, SHADER_TERRAIN,
    SHADER_WATER,
};

/// Compile an entire `MapData` v2 into a single GPU-cached `CompiledMeshData`:
/// - `opaque`: Continuous biome-blended 3D terraced terrain + beveled cliff walls + bridges + molten lava rivers
/// - `translucent`: Animated shimmering spirit water with shoreline foam + ground decals (Bagua plazas, petals, runes)
pub fn compile_map_terrain_mesh(map: &MapData) -> CompiledMeshData {
    let mut opaque_vertices: Vec<GpuVertex> = Vec::with_capacity(map.width * map.height * 6);
    let mut opaque_indices: Vec<u32> = Vec::with_capacity(map.width * map.height * 14);
    let mut translucent_vertices: Vec<GpuVertex> = Vec::with_capacity(map.width * map.height * 2);
    let mut translucent_indices: Vec<u32> = Vec::with_capacity(map.width * map.height * 3);

    let s = TILE_WORLD_SIZE;
    let half = s * 0.5;
    let water_base_rgb = hex_to_rgb(&map.atmosphere.water_color);

    // Helper: average biome color, height, biome-boundary feathering, and cliff-base AO at a corner
    let corner_blend = |cx_i: isize, cy_i: isize, ref_elev: u8, ref_tid: u8| -> (Vec3, f32, f32, f32) {
        let mut sum_c = Vec3::ZERO;
        let mut sum_h = 0.0f32;
        let mut count = 0.0f32;
        let mut diff_biome = false;
        let mut higher_wall = false;
        for dy in -1isize..=0 {
            for dx in -1isize..=0 {
                let nx = cx_i + dx;
                let ny = cy_i + dy;
                if nx >= 0 && ny >= 0 && (nx as usize) < map.width && (ny as usize) < map.height {
                    let (ux, uy) = (nx as usize, ny as usize);
                    let nt = map.tile_at(ux, uy);
                    let ne = map.elevation_at(ux, uy);
                    let nspec = terrain_spec(nt);
                    let rspec = terrain_spec(ref_tid);
                    if nt != ref_tid {
                        diff_biome = true;
                    }
                    if ne > ref_elev || (nt == 7 && ref_tid != 7) {
                        higher_wall = true;
                    }
                    if nt != 0
                        && ne == ref_elev
                        && nspec.is_lava == rspec.is_lava
                        && nspec.is_bridge == rspec.is_bridge
                        && (nt == 7) == (ref_tid == 7)
                    {
                        sum_c = sum_c + cell_rgb(nt, (ux + uy) % 2 == 1);
                        sum_h += map.surface_height_at_cell(ux, uy);
                        count += 1.0;
                    }
                }
            }
        }
        let edge_soft = if diff_biome { 1.0 } else { 0.0 };
        let ao = if higher_wall { 0.76 } else { 1.0 };
        if count > 0.0 {
            (sum_c * (1.0 / count), sum_h / count, edge_soft, ao)
        } else {
            (
                cell_rgb(ref_tid, false),
                map.surface_height_at_cell(
                    cx_i.clamp(0, map.width as isize - 1) as usize,
                    cy_i.clamp(0, map.height as isize - 1) as usize,
                ),
                edge_soft,
                ao,
            )
        }
    };

    // 1. Continuous terrain surface (5-vertex center-split per tile for silky biome transitions) + 3D cliff walls
    for gy in 0..map.height {
        for gx in 0..map.width {
            let tid = map.tile_at(gx, gy);
            if tid == 0 {
                continue;
            }
            let ts = terrain_spec(tid);
            let elev = map.elevation_at(gx, gy);
            let h_center = map.surface_height_at_cell(gx, gy);
            let wx = gx as f32 * s;
            let wz = gy as f32 * s;

            // Sunken riverbed underneath water cells so translucent water has real depth!
            let is_deep_water = tid == 6;
            let is_shallow_water = tid == 13;
            let is_lava = ts.is_lava;

            let center_rgb = if is_deep_water {
                adjust_rgb(water_base_rgb, 0.35)
            } else if is_shallow_water {
                mix_rgb(water_base_rgb, hex_to_rgb("#88D4D8"), 0.28)
            } else {
                cell_rgb(tid, (gx + gy) % 2 == 1)
            };

            let (c00, h00, e00, ao00) = if is_deep_water || is_lava {
                (center_rgb, h_center, 0.0, 1.0)
            } else {
                corner_blend(gx as isize, gy as isize, elev, tid)
            };
            let (c10, h10, e10, ao10) = if is_deep_water || is_lava {
                (center_rgb, h_center, 0.0, 1.0)
            } else {
                corner_blend(gx as isize + 1, gy as isize, elev, tid)
            };
            let (c11, h11, e11, ao11) = if is_deep_water || is_lava {
                (center_rgb, h_center, 0.0, 1.0)
            } else {
                corner_blend(gx as isize + 1, gy as isize + 1, elev, tid)
            };
            let (c01, h01, e01, ao01) = if is_deep_water || is_lava {
                (center_rgb, h_center, 0.0, 1.0)
            } else {
                corner_blend(gx as isize, gy as isize + 1, elev, tid)
            };

            // Slight organic elevation lift for cliff rim rocks so mountains look sculptural
            let cliff_bump = if tid == 7 {
                let h = ((gx.wrapping_mul(374761393) ^ gy.wrapping_mul(668265263)) % 100) as f32 / 100.0;
                0.14 + h * 0.24
            } else {
                0.0
            };

            let y_c = h_center + cliff_bump;
            let y00 = h00 + cliff_bump * 0.45;
            let y10 = h10 + cliff_bump * 0.45;
            let y11 = h11 + cliff_bump * 0.45;
            let y01 = h01 + cliff_bump * 0.45;

            let shader = if is_lava { SHADER_LAVA } else { SHADER_TERRAIN };
            let pat_norm = (ts.pattern_id as f32) / 15.0;
            let emissive = if is_lava { 1.0 } else if tid == 3 { 0.14 } else { 0.0 };
            let e_center = (e00 + e10 + e11 + e01) * 0.14;
            let ao_center = (ao00 + ao10 + ao11 + ao01) * 0.25;

            // Approximate terrain slope normal from corner heights
            let slope_x = ((y00 + y01) - (y10 + y11)) * 0.5;
            let slope_z = ((y00 + y10) - (y01 + y11)) * 0.5;
            let nrm = Vec3::new(slope_x, s, slope_z).normalized();
            let n_arr = [nrm.x, nrm.y, nrm.z];

            let i_c = push_vert(&mut opaque_vertices, [wx, y_c, wz], n_arr, [center_rgb.x, center_rgb.y, center_rgb.z], [pat_norm, e_center, emissive, ao_center], shader);
            let i00 = push_vert(&mut opaque_vertices, [wx - half, y00, wz - half], n_arr, [c00.x, c00.y, c00.z], [pat_norm, e00, emissive, ao00], shader);
            let i10 = push_vert(&mut opaque_vertices, [wx + half, y10, wz - half], n_arr, [c10.x, c10.y, c10.z], [pat_norm, e10, emissive, ao10], shader);
            let i11 = push_vert(&mut opaque_vertices, [wx + half, y11, wz + half], n_arr, [c11.x, c11.y, c11.z], [pat_norm, e11, emissive, ao11], shader);
            let i01 = push_vert(&mut opaque_vertices, [wx - half, y01, wz + half], n_arr, [c01.x, c01.y, c01.z], [pat_norm, e01, emissive, ao01], shader);
            opaque_indices.extend_from_slice(&[
                i_c, i00, i10,
                i_c, i10, i11,
                i_c, i11, i01,
                i_c, i01, i00,
            ]);

            // 2. Vertical 3D cliff / terrace skirt walls wherever neighbor is lower or map boundary!
            let wall_col = cliff_wall_rgb(map, tid);
            let top_col = mix_rgb(wall_col, Vec3::ONE, 0.12);
            let bot_col = adjust_rgb(wall_col, 0.58);
            #[allow(clippy::type_complexity)]
            let neighbors: [(isize, isize, [f32; 2], [f32; 2], f32, f32, [f32; 3]); 4] = [
                (0, -1, [wx - half, wz - half], [wx + half, wz - half], y00, y10, [0.0, 0.15, -0.98]),
                (0, 1, [wx + half, wz + half], [wx - half, wz + half], y11, y01, [0.0, 0.15, 0.98]),
                (-1, 0, [wx - half, wz + half], [wx - half, wz - half], y01, y00, [-0.98, 0.15, 0.0]),
                (1, 0, [wx + half, wz - half], [wx + half, wz + half], y10, y11, [0.98, 0.15, 0.0]),
            ];
            for (dx, dy, p_a, p_b, ya_top, yb_top, wnrm) in neighbors {
                let nx = gx as isize + dx;
                let ny = gy as isize + dy;
                let lower_y = if nx < 0 || ny < 0 || (nx as usize) >= map.width || (ny as usize) >= map.height {
                    -0.78
                } else {
                    let ntid = map.tile_at(nx as usize, ny as usize);
                    if ntid == 0 {
                        -0.78
                    } else {
                        map.surface_height_at_cell(nx as usize, ny as usize)
                    }
                };
                if ya_top.max(yb_top) - lower_y > 0.06 {
                    let y_bot = lower_y - 0.05;
                    push_quad(
                        &mut opaque_vertices,
                        &mut opaque_indices,
                        GpuVertex { pos: [p_a[0], ya_top, p_a[1]], normal: wnrm, color: [top_col.x, top_col.y, top_col.z], mat_params: [0.0, 0.85, 0.0, 1.0], flags_and_bone: SHADER_CLIFF, _pad: [0, 0] },
                        GpuVertex { pos: [p_b[0], yb_top, p_b[1]], normal: wnrm, color: [top_col.x, top_col.y, top_col.z], mat_params: [0.0, 0.85, 0.0, 1.0], flags_and_bone: SHADER_CLIFF, _pad: [0, 0] },
                        GpuVertex { pos: [p_b[0], y_bot, p_b[1]], normal: wnrm, color: [bot_col.x, bot_col.y, bot_col.z], mat_params: [0.0, 0.85, 0.0, 1.0], flags_and_bone: SHADER_CLIFF, _pad: [0, 0] },
                        GpuVertex { pos: [p_a[0], y_bot, p_a[1]], normal: wnrm, color: [bot_col.x, bot_col.y, bot_col.z], mat_params: [0.0, 0.85, 0.0, 1.0], flags_and_bone: SHADER_CLIFF, _pad: [0, 0] },
                    );
                }
            }

            // 3. Translucent animated spirit water surface (deep water, shallow water, and under bridges!)
            if is_deep_water || is_shallow_water {
                let wy = if is_shallow_water { -0.02 } else { -0.10 };
                let alpha = if is_shallow_water { 0.56 } else { 0.78 };
                let shore_at_corner = |cx_i: isize, cy_i: isize| -> f32 {
                    let mut land = 0u32;
                    for ddy in -1isize..=0 {
                        for ddx in -1isize..=0 {
                            let nx = cx_i + ddx;
                            let ny = cy_i + ddy;
                            if nx >= 0 && ny >= 0 && (nx as usize) < map.width && (ny as usize) < map.height {
                                let nt = map.tile_at(nx as usize, ny as usize);
                                if nt != 6 && nt != 13 && nt != 0 {
                                    land += 1;
                                }
                            }
                        }
                    }
                    if land > 0 { (land as f32 / 3.0).clamp(0.45, 1.0) } else { 0.0 }
                };
                let s00 = shore_at_corner(gx as isize, gy as isize);
                let s10 = shore_at_corner(gx as isize + 1, gy as isize);
                let s11 = shore_at_corner(gx as isize + 1, gy as isize + 1);
                let s01 = shore_at_corner(gx as isize, gy as isize + 1);
                let wc = [water_base_rgb.x, water_base_rgb.y, water_base_rgb.z];
                push_quad(
                    &mut translucent_vertices,
                    &mut translucent_indices,
                    GpuVertex { pos: [wx - half, wy, wz - half], normal: [0.0, 1.0, 0.0], color: wc, mat_params: [s00, 0.2, 0.1, alpha], flags_and_bone: SHADER_WATER, _pad: [0, 0] },
                    GpuVertex { pos: [wx + half, wy, wz - half], normal: [0.0, 1.0, 0.0], color: wc, mat_params: [s10, 0.2, 0.1, alpha], flags_and_bone: SHADER_WATER, _pad: [0, 0] },
                    GpuVertex { pos: [wx + half, wy, wz + half], normal: [0.0, 1.0, 0.0], color: wc, mat_params: [s11, 0.2, 0.1, alpha], flags_and_bone: SHADER_WATER, _pad: [0, 0] },
                    GpuVertex { pos: [wx - half, wy, wz + half], normal: [0.0, 1.0, 0.0], color: wc, mat_params: [s01, 0.2, 0.1, alpha], flags_and_bone: SHADER_WATER, _pad: [0, 0] },
                );
            }
        }
    }

    // 3b. Sculpted 3D Architectural Terrace Balustrades (1-to-1 synced with stair-gated collision!)
    append_terrace_balustrades(map, &mut opaque_vertices, &mut opaque_indices);

    // 4. Seamless Outer Horizon Panorama Skirt (Mountains / Ocean / Glacier / Magma Sea — ZERO blank edge void!)
    append_outer_horizon_skirt(
        map,
        &mut opaque_vertices,
        &mut opaque_indices,
        &mut translucent_vertices,
        &mut translucent_indices,
    );

    // 5. Ground Decals (Bagua plazas, petal carpets, rune rings, stepping stones, snow drifts, lava cracks)
    for decal in &map.decals {
        append_decal_geometry(map, decal, &mut translucent_vertices, &mut translucent_indices);
    }

    // 6. Dynamic Portal Ascending Light Pillars & Waterfall Shimmer Cascades
    append_portal_beams_and_waterfalls(map, &mut translucent_vertices, &mut translucent_indices);

    let max_x = (map.width as f32) * s + 26.0;
    let max_z = (map.height as f32) * s + 26.0;
    CompiledMeshData {
        asset_id: format!("__terrain__:{}", map.id),
        category: "terrain".to_string(),
        opaque_vertices,
        opaque_indices,
        translucent_vertices,
        translucent_indices,
        additive_vertices: Vec::new(),
        additive_indices: Vec::new(),
        bone_names: vec!["root".to_string()],
        ground_y: 0.0,
        shadow_radius: 0.0,
        bounds_min: Vec3::new(-half - 26.0, -1.2, -half - 26.0),
        bounds_max: Vec3::new(max_x, 4.2, max_z),
    }
}
