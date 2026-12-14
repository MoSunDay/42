//! Continuous 4-channel height-blend splatted 3D terraced terrain, chamfered shorelines,
//! curved Qingstone embankments, vertical cliff walls, and bathymetric Guofeng water.

use xianforge_core::core::math3d::Vec3;
use xianforge_core::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};
use xianforge_core::{terrain_spec, MapData};

use crate::render_core::{CompiledMeshData, GpuVertex};
use crate::scene_layout::TILE_WORLD_SIZE;

use super::balustrades::append_terrace_balustrades;
use super::decals::{append_decal_geometry, append_portal_beams_and_waterfalls};
use super::horizon::append_outer_horizon_skirt;
use super::shore_and_decals::append_curved_stone_embankments_and_flora;
use super::water_field::{build_water_distance_field, is_water_tile};
use super::{
    cell_rgb, cliff_wall_rgb, push_quad, SHADER_CLIFF, SHADER_LAVA, SHADER_TERRAIN, SHADER_WATER,
};

/// Pure function: map tile ID to 4-channel Height-Blend Splatting weights
/// `[w_stone, w_moss_grass, w_jade_royal, w_earth_wood]`.
#[inline]
pub fn tile_splat_weights(tid: u8) -> [f32; 4] {
    match tid {
        1 | 5 | 7 | 12 => [1.0, 0.0, 0.0, 0.0],
        2 | 3 | 10 | 11 => [0.0, 1.0, 0.0, 0.0],
        8 | 4 => [0.0, 0.0, 1.0, 0.0],
        9 | 15 | 6 | 13 => [0.0, 0.0, 0.0, 1.0],
        _ => [1.0, 0.0, 0.0, 0.0],
    }
}

#[inline]
fn normalize_splat(mut w: [f32; 4]) -> [f32; 4] {
    let sum = w[0] + w[1] + w[2] + w[3];
    if sum > 1e-4 {
        let inv = 1.0 / sum;
        w[0] *= inv;
        w[1] *= inv;
        w[2] *= inv;
        w[3] *= inv;
        w
    } else {
        [1.0, 0.0, 0.0, 0.0]
    }
}

/// Pure function: assign Guofeng urban/garden district hierarchy ID (`uv.y`) so plazas,
/// royal axes, mossy alleys, and blossom gardens read distinctly instead of uniform grey tile.
#[inline]
fn district_zone_id(map: &MapData, gx: usize, gy: usize, tid: u8, elev: u8, shore_prox: f32) -> f32 {
    let cx = map.width as isize / 2;
    let dx_axis = (gx as isize - cx).abs();
    if tid == 8 {
        if elev >= 2 || (gy >= map.height / 4 && gy <= map.height / 2 + 2 && dx_axis <= 7) {
            return 0.52; // Carved cloud-bronze sanctuary plaza
        }
        return 0.78; // Imperial white-jade central axis
    }
    if tid == 10 {
        return 0.95; // Blossom garden corner
    }
    if tid == 1 {
        if shore_prox > 0.35 || dx_axis > 9 {
            return 0.26; // Mossy alley & canal-side flagstones
        }
        if gy > (map.height * 2) / 3 {
            return 0.92; // South garden fallen-petal stone verge
        }
    }
    0.0
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn push_terrain_vert(
    verts: &mut Vec<GpuVertex>,
    pos: [f32; 3],
    normal: [f32; 3],
    color: [f32; 3],
    mat_params: [f32; 4],
    uv: [f32; 2],
    splat_weights: [f32; 4],
    flags: u32,
) -> u32 {
    let idx = verts.len() as u32;
    verts.push(GpuVertex {
        pos,
        normal,
        color,
        mat_params,
        flags_and_bone: flags,
        uv,
        tangent: splat_weights,
        ..GpuVertex::default()
    });
    idx
}

/// Compile an entire `MapData` v2 into a single GPU-cached `CompiledMeshData`:
/// - `opaque`: 4-channel height-blend organic 3D terraced terrain, chamfered pond shores,
///   sculpted curved Qingstone embankments (`青石驳岸`), floating lotus & reeds, cliffs & bridges
/// - `translucent`: Bathymetric shimmering Guofeng water with reflections/foam + ground decals
pub fn compile_map_terrain_mesh(map: &MapData) -> CompiledMeshData {
    let mut opaque_vertices: Vec<GpuVertex> = Vec::with_capacity(map.width * map.height * 7);
    let mut opaque_indices: Vec<u32> = Vec::with_capacity(map.width * map.height * 16);
    let mut translucent_vertices: Vec<GpuVertex> = Vec::with_capacity(map.width * map.height * 3);
    let mut translucent_indices: Vec<u32> = Vec::with_capacity(map.width * map.height * 4);

    let s = TILE_WORLD_SIZE;
    let half = s * 0.5;
    let water_base_rgb = hex_to_rgb(&map.atmosphere.water_color);
    let water_field = build_water_distance_field(map);
    let reflection_warmth = if map.id.contains("changan") || map.id.contains("huoshan") { 0.82 } else { 0.45 };
    let water_speed = map.atmosphere.water_speed.clamp(0.4, 2.5);

    let is_water_safe = |ix: isize, iy: isize| -> bool {
        if ix < 0 || iy < 0 || (ix as usize) >= map.width || (iy as usize) >= map.height {
            return false;
        }
        is_water_tile(map.tile_at(ix as usize, iy as usize))
    };

    // Average color, height, biome edge feathering, cliff AO, and 4-channel splat weights at a tile corner
    let corner_blend = |cx_i: isize, cy_i: isize, ref_elev: u8, ref_tid: u8| -> (Vec3, f32, f32, f32, [f32; 4], f32) {
        let mut sum_c = Vec3::ZERO;
        let mut sum_h = 0.0f32;
        let mut count = 0.0f32;
        let mut diff_biome = false;
        let mut higher_wall = false;
        let mut splat = [0.0f32; 4];
        let mut shore_sum = 0.0f32;
        let mut shore_n = 0.0f32;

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
                    if nt != ref_tid { diff_biome = true; }
                    if ne > ref_elev || (nt == 7 && ref_tid != 7) { higher_wall = true; }
                    shore_sum += water_field.land_shore_proximity(nx, ny);
                    shore_n += 1.0;

                    if nt != 0
                        && ne == ref_elev
                        && nspec.is_lava == rspec.is_lava
                        && nspec.is_bridge == rspec.is_bridge
                        && (nt == 7) == (ref_tid == 7)
                    {
                        sum_c = sum_c + cell_rgb(nt, (ux + uy) % 2 == 1);
                        sum_h += map.surface_height_at_cell(ux, uy);
                        let sw = tile_splat_weights(nt);
                        for k in 0..4 { splat[k] += sw[k]; }
                        count += 1.0;
                    }
                }
            }
        }
        let edge_soft = if diff_biome { 1.0 } else { 0.0 };
        let ao = if higher_wall { 0.76 } else { 1.0 };
        let shore_p = if shore_n > 0.0 { shore_sum / shore_n } else { 0.0 };
        if count > 0.0 {
            (sum_c * (1.0 / count), sum_h / count, edge_soft, ao, normalize_splat(splat), shore_p)
        } else {
            let ux = cx_i.clamp(0, map.width as isize - 1) as usize;
            let uy = cy_i.clamp(0, map.height as isize - 1) as usize;
            (cell_rgb(ref_tid, false), map.surface_height_at_cell(ux, uy), edge_soft, ao, tile_splat_weights(ref_tid), shore_p)
        }
    };

    for gy in 0..map.height {
        for gx in 0..map.width {
            let tid = map.tile_at(gx, gy);
            if tid == 0 { continue; }
            let ts = terrain_spec(tid);
            let elev = map.elevation_at(gx, gy);
            let h_center = map.surface_height_at_cell(gx, gy);
            let wx = gx as f32 * s;
            let wz = gy as f32 * s;

            let is_deep_water = tid == 6;
            let is_shallow_water = tid == 13;
            let is_water = is_deep_water || is_shallow_water;
            let is_lava = ts.is_lava;

            let center_rgb = if is_deep_water {
                adjust_rgb(water_base_rgb, 0.34)
            } else if is_shallow_water {
                mix_rgb(water_base_rgb, hex_to_rgb("#88D4D8"), 0.28)
            } else {
                cell_rgb(tid, (gx + gy) % 2 == 1)
            };
            let center_splat = tile_splat_weights(tid);
            let center_shore = water_field.land_shore_proximity(gx as isize, gy as isize);
            let zone_id = district_zone_id(map, gx, gy, tid, elev, center_shore);

            let (c00, h00, e00, ao00, sp00, sh00) = if is_deep_water || is_lava {
                (center_rgb, h_center, 0.0, 1.0, center_splat, center_shore)
            } else {
                corner_blend(gx as isize, gy as isize, elev, tid)
            };
            let (c10, h10, e10, ao10, sp10, sh10) = if is_deep_water || is_lava {
                (center_rgb, h_center, 0.0, 1.0, center_splat, center_shore)
            } else {
                corner_blend(gx as isize + 1, gy as isize, elev, tid)
            };
            let (c11, h11, e11, ao11, sp11, sh11) = if is_deep_water || is_lava {
                (center_rgb, h_center, 0.0, 1.0, center_splat, center_shore)
            } else {
                corner_blend(gx as isize + 1, gy as isize + 1, elev, tid)
            };
            let (c01, h01, e01, ao01, sp01, sh01) = if is_deep_water || is_lava {
                (center_rgb, h_center, 0.0, 1.0, center_splat, center_shore)
            } else {
                corner_blend(gx as isize, gy as isize + 1, elev, tid)
            };

            let cliff_bump = if tid == 7 {
                let h = ((gx.wrapping_mul(374761393) ^ gy.wrapping_mul(668265263)) % 100) as f32 / 100.0;
                0.14 + h * 0.24
            } else {
                0.0
            };

            // Chamfer convex 90° land corners protruding into water so zero sharp square teeth poke past curved banks
            let w_n = is_water_safe(gx as isize, gy as isize - 1);
            let w_s = is_water_safe(gx as isize, gy as isize + 1);
            let w_w = is_water_safe(gx as isize - 1, gy as isize);
            let w_e = is_water_safe(gx as isize + 1, gy as isize);
            let can_chamfer = !is_water && !ts.is_bridge && !is_lava && tid != 7;
            let chamfer_pt = |ox: f32, oz: f32, y_in: f32, cut: bool| -> ([f32; 3], f32) {
                if can_chamfer && cut {
                    ([wx + ox * 0.64, y_in - 0.08, wz + oz * 0.64], y_in - 0.08)
                } else {
                    ([wx + ox, y_in, wz + oz], y_in)
                }
            };

            let y_c = h_center + cliff_bump;
            let (p00, y00) = chamfer_pt(-half, -half, h00 + cliff_bump * 0.45, w_n && w_w);
            let (p10, y10) = chamfer_pt( half, -half, h10 + cliff_bump * 0.45, w_n && w_e);
            let (p11, y11) = chamfer_pt( half,  half, h11 + cliff_bump * 0.45, w_s && w_e);
            let (p01, y01) = chamfer_pt(-half,  half, h01 + cliff_bump * 0.45, w_s && w_w);

            let shader = if is_lava { SHADER_LAVA } else { SHADER_TERRAIN };
            let pat_norm = (ts.pattern_id as f32) / 15.0;
            let emissive = if is_lava { 1.0 } else if tid == 3 { 0.14 } else { 0.0 };
            let e_center = (e00 + e10 + e11 + e01) * 0.14;
            let ao_center = (ao00 + ao10 + ao11 + ao01) * 0.25;

            let slope_x = ((y00 + y01) - (y10 + y11)) * 0.5;
            let slope_z = ((y00 + y10) - (y01 + y11)) * 0.5;
            let nrm = Vec3::new(slope_x, s, slope_z).normalized();
            let n_arr = [nrm.x, nrm.y, nrm.z];

            let i_c = push_terrain_vert(&mut opaque_vertices, [wx, y_c, wz], n_arr, [center_rgb.x, center_rgb.y, center_rgb.z], [pat_norm, e_center, emissive, ao_center], [center_shore, zone_id], center_splat, shader);
            let i00 = push_terrain_vert(&mut opaque_vertices, p00, n_arr, [c00.x, c00.y, c00.z], [pat_norm, e00, emissive, ao00], [sh00, zone_id], sp00, shader);
            let i10 = push_terrain_vert(&mut opaque_vertices, p10, n_arr, [c10.x, c10.y, c10.z], [pat_norm, e10, emissive, ao10], [sh10, zone_id], sp10, shader);
            let i11 = push_terrain_vert(&mut opaque_vertices, p11, n_arr, [c11.x, c11.y, c11.z], [pat_norm, e11, emissive, ao11], [sh11, zone_id], sp11, shader);
            let i01 = push_terrain_vert(&mut opaque_vertices, p01, n_arr, [c01.x, c01.y, c01.z], [pat_norm, e01, emissive, ao01], [sh01, zone_id], sp01, shader);
            opaque_indices.extend_from_slice(&[i_c, i00, i10, i_c, i10, i11, i_c, i11, i01, i_c, i01, i00]);

            // 2. Vertical 3D cliff / terrace walls (low water-facing edges are replaced by curved Qingstone banks!)
            let wall_col = cliff_wall_rgb(map, tid);
            let top_col = mix_rgb(wall_col, Vec3::ONE, 0.12);
            let bot_col = adjust_rgb(wall_col, 0.58);
            #[allow(clippy::type_complexity)]
            let neighbors: [(isize, isize, [f32; 2], [f32; 2], f32, f32, [f32; 3]); 4] = [
                (0, -1, [p00[0], p00[2]], [p10[0], p10[2]], y00, y10, [0.0, 0.15, -0.98]),
                (0, 1, [p11[0], p11[2]], [p01[0], p01[2]], y11, y01, [0.0, 0.15, 0.98]),
                (-1, 0, [p01[0], p01[2]], [p00[0], p00[2]], y01, y00, [-0.98, 0.15, 0.0]),
                (1, 0, [p10[0], p10[2]], [p11[0], p11[2]], y10, y11, [0.98, 0.15, 0.0]),
            ];
            for (dx, dy, p_a, p_b, ya_top, yb_top, wnrm) in neighbors {
                let nx = gx as isize + dx;
                let ny = gy as isize + dy;
                let (lower_y, n_is_water) = if nx < 0 || ny < 0 || (nx as usize) >= map.width || (ny as usize) >= map.height {
                    (-0.78, false)
                } else {
                    let ntid = map.tile_at(nx as usize, ny as usize);
                    if ntid == 0 { (-0.78, false) } else { (map.surface_height_at_cell(nx as usize, ny as usize), is_water_tile(ntid)) }
                };
                let drop_h = ya_top.max(yb_top) - lower_y;
                if drop_h > 0.06 && !(n_is_water && drop_h < 0.85 && !ts.is_bridge) {
                    let y_bot = lower_y - 0.05;
                    push_quad(
                        &mut opaque_vertices, &mut opaque_indices,
                        GpuVertex { pos: [p_a[0], ya_top, p_a[1]], normal: wnrm, color: [top_col.x, top_col.y, top_col.z], mat_params: [0.0, 0.85, 0.0, 1.0], flags_and_bone: SHADER_CLIFF, ..GpuVertex::default() },
                        GpuVertex { pos: [p_b[0], yb_top, p_b[1]], normal: wnrm, color: [top_col.x, top_col.y, top_col.z], mat_params: [0.0, 0.85, 0.0, 1.0], flags_and_bone: SHADER_CLIFF, ..GpuVertex::default() },
                        GpuVertex { pos: [p_b[0], y_bot, p_b[1]], normal: wnrm, color: [bot_col.x, bot_col.y, bot_col.z], mat_params: [0.0, 0.85, 0.0, 1.0], flags_and_bone: SHADER_CLIFF, ..GpuVertex::default() },
                        GpuVertex { pos: [p_a[0], y_bot, p_a[1]], normal: wnrm, color: [bot_col.x, bot_col.y, bot_col.z], mat_params: [0.0, 0.85, 0.0, 1.0], flags_and_bone: SHADER_CLIFF, ..GpuVertex::default() },
                    );
                }
            }

            // 3. Bathymetric animated spirit water tucked cleanly underneath curved stone banks
            if is_water {
                let wy = if is_shallow_water { -0.02 } else { -0.095 };
                let alpha = if is_shallow_water { 0.56 } else { 0.82 };
                let pad_n = if !is_water_safe(gx as isize, gy as isize - 1) { half * 0.30 } else { 0.0 };
                let pad_s = if !is_water_safe(gx as isize, gy as isize + 1) { half * 0.30 } else { 0.0 };
                let pad_w = if !is_water_safe(gx as isize - 1, gy as isize) { half * 0.30 } else { 0.0 };
                let pad_e = if !is_water_safe(gx as isize + 1, gy as isize) { half * 0.30 } else { 0.0 };

                let w_corner = |cx_i: isize, cy_i: isize| -> (f32, f32, [f32; 2]) {
                    let mut d_sum = 0.0f32;
                    let mut n_x = 0.0f32;
                    let mut n_z = 0.0f32;
                    for dy in -1isize..=0 {
                        for dx in -1isize..=0 {
                            d_sum += water_field.water_depth_at(cx_i + dx, cy_i + dy);
                            let sn = water_field.shore_normal_at(cx_i + dx, cy_i + dy);
                            n_x += sn[0];
                            n_z += sn[1];
                        }
                    }
                    let depth = (d_sum * 0.25).clamp(0.0, 1.0);
                    let shore = (1.0 - depth * 1.45).clamp(0.0, 1.0);
                    let nl = n_x.hypot(n_z).max(1e-4);
                    (shore, depth, [n_x / nl, n_z / nl])
                };
                let (s00, d00, n00) = w_corner(gx as isize, gy as isize);
                let (s10, d10, n10) = w_corner(gx as isize + 1, gy as isize);
                let (s11, d11, n11) = w_corner(gx as isize + 1, gy as isize + 1);
                let (s01, d01, n01) = w_corner(gx as isize, gy as isize + 1);
                let wc = [water_base_rgb.x, water_base_rgb.y, water_base_rgb.z];
                push_quad(
                    &mut translucent_vertices, &mut translucent_indices,
                    GpuVertex { pos: [wx - half - pad_w, wy, wz - half - pad_n], normal: [0.0, 1.0, 0.0], color: wc, mat_params: [s00, 0.2, 0.1, alpha], flags_and_bone: SHADER_WATER, uv: [s00, d00], tangent: [n00[0], n00[1], reflection_warmth, water_speed], ..GpuVertex::default() },
                    GpuVertex { pos: [wx + half + pad_e, wy, wz - half - pad_n], normal: [0.0, 1.0, 0.0], color: wc, mat_params: [s10, 0.2, 0.1, alpha], flags_and_bone: SHADER_WATER, uv: [s10, d10], tangent: [n10[0], n10[1], reflection_warmth, water_speed], ..GpuVertex::default() },
                    GpuVertex { pos: [wx + half + pad_e, wy, wz + half + pad_s], normal: [0.0, 1.0, 0.0], color: wc, mat_params: [s11, 0.2, 0.1, alpha], flags_and_bone: SHADER_WATER, uv: [s11, d11], tangent: [n11[0], n11[1], reflection_warmth, water_speed], ..GpuVertex::default() },
                    GpuVertex { pos: [wx - half - pad_w, wy, wz + half + pad_s], normal: [0.0, 1.0, 0.0], color: wc, mat_params: [s01, 0.2, 0.1, alpha], flags_and_bone: SHADER_WATER, uv: [s01, d01], tangent: [n01[0], n01[1], reflection_warmth, water_speed], ..GpuVertex::default() },
                );
            }
        }
    }

    // 3a. Marching-Squares Curved Qingstone Embankments (`青石驳岸`), Floating Lotus, Reeds & Garden Decals
    let _shore_stats = append_curved_stone_embankments_and_flora(
        map,
        &water_field,
        &mut opaque_vertices,
        &mut opaque_indices,
        &mut translucent_vertices,
        &mut translucent_indices,
    );

    // 3b. Sculpted 3D Architectural Terrace Balustrades
    append_terrace_balustrades(map, &mut opaque_vertices, &mut opaque_indices);

    // 4. Seamless Outer Horizon Panorama Skirt
    append_outer_horizon_skirt(
        map,
        &mut opaque_vertices,
        &mut opaque_indices,
        &mut translucent_vertices,
        &mut translucent_indices,
    );

    // 5. Ground Decals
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
