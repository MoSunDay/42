//! GPU-animated ambient weather particle fields and sculpted 2.5D Guofeng battle arena floors.

use std::f32::consts::TAU;

use xianforge_core::core::math3d::Vec3;
use xianforge_core::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};

use crate::render_core::{CompiledMeshData, GpuVertex};

use super::decals::append_ring;
use super::{push_quad, push_vert, FLAG_UNLIT, SHADER_CLIFF, SHADER_TERRAIN, SHADER_WEATHER};

/// Compile a GPU-animated weather particle field (`__weather__:<kind>`).
/// Moves purely on GPU in `vs_main` around the camera target (1 draw call, zero CPU updates!).
pub fn compile_weather_particles_mesh(weather: &str) -> CompiledMeshData {
    let (mode, count, color_a, color_b, alpha) = match weather {
        "petals" => (0.0f32, 68usize, hex_to_rgb("#FFB4D2"), hex_to_rgb("#FFE3EE"), 0.88f32),
        "snow" => (1.0, 84, hex_to_rgb("#E8F6FF"), hex_to_rgb("#FFFFFF"), 0.86),
        "embers" => (2.0, 72, hex_to_rgb("#FF7A1A"), hex_to_rgb("#FFE066"), 0.92),
        "fireflies" => (3.0, 56, hex_to_rgb("#A6FF7A"), hex_to_rgb("#FFF08A"), 0.90),
        "bubbles" => (4.0, 60, hex_to_rgb("#7CE8FF"), hex_to_rgb("#D8FAFF"), 0.70),
        "wisps" => (5.0, 52, hex_to_rgb("#6CF7D6"), hex_to_rgb("#B78CFF"), 0.82),
        "thunder" => (6.0, 76, hex_to_rgb("#A5B4FC"), hex_to_rgb("#E0E7FF"), 0.82),
        "mist" => (7.0, 44, hex_to_rgb("#CBD5E1"), hex_to_rgb("#E2E8F0"), 0.24),
        _ => (0.0, 0, Vec3::ONE, Vec3::ONE, 0.0),
    };

    let mut verts = Vec::with_capacity(count * 4);
    let mut inds = Vec::with_capacity(count * 6);

    let wang_f32 = |mut x: u32| -> f32 {
        x = (x ^ 61) ^ (x >> 16);
        x = x.wrapping_mul(9);
        x ^= x >> 4;
        x = x.wrapping_mul(0x27d4_eb2d);
        x ^= x >> 15;
        (x & 0x00ff_ffff) as f32 / 16_777_216.0
    };

    for i in 0..count {
        let u = i as u32;
        let sx = wang_f32(u.wrapping_mul(747_796_405).wrapping_add(2_891_336_453));
        let sy = wang_f32(u.wrapping_mul(277_803_737).wrapping_add(1_442_695_041));
        let sz = wang_f32(u.wrapping_mul(1_664_525).wrapping_add(1_013_904_223));
        let col = mix_rgb(color_a, color_b, wang_f32(u ^ 0x9e37_79b9));
        let c_arr = [col.x, col.y, col.z];
        let seed = [sx, sy, sz];
        let corners = [[-1.0f32, -1.0f32], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
        let base = verts.len() as u32;
        for uv in corners {
            verts.push(GpuVertex {
                pos: [0.0, 0.0, 0.0],
                normal: seed,
                color: c_arr,
                mat_params: [uv[0], uv[1], mode, alpha],
                flags_and_bone: SHADER_WEATHER | FLAG_UNLIT,
                _pad: [0, 0],
            });
        }
        inds.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    CompiledMeshData {
        asset_id: format!("__weather__:{weather}"),
        category: "weather".to_string(),
        opaque_vertices: Vec::new(),
        opaque_indices: Vec::new(),
        translucent_vertices: verts,
        translucent_indices: inds,
        additive_vertices: Vec::new(),
        additive_indices: Vec::new(),
        bone_names: vec!["root".to_string()],
        ground_y: 0.0,
        shadow_radius: 0.0,
        bounds_min: Vec3::new(-12.0, 0.0, -12.0),
        bounds_max: Vec3::new(12.0, 7.0, 12.0),
    }
}

/// Compile a sculpted circular/octagonal 2.5D Guofeng Battle Arena floor (`__arena__:<map_id>`).
pub fn compile_battle_arena_mesh(map_id: &str) -> CompiledMeshData {
    let (inner_hex, outer_hex, rim_hex, pat_id) = match map_id {
        "M02" | "M03" => ("#499268", "#357353", "#F0B7CA", 10u8),
        "M04" => ("#2E6B56", "#235443", "#C7A95E", 11u8),
        "M05" => ("#1B7FA8", "#125E82", "#7CE6FF", 3u8),
        "M06" => ("#6B7482", "#474E5C", "#E8B94E", 1u8),
        "M07" => ("#3B4263", "#272C47", "#99A6FF", 5u8),
        "M08" => ("#94C2EA", "#6C9BC9", "#E6F6FF", 4u8),
        "M09" => ("#3F3946", "#2B242E", "#FF7A26", 5u8),
        "M10" => ("#392E52", "#261D3A", "#68F5D4", 12u8),
        _ => ("#C9C1B3", "#7A8796", "#E8B94E", 8u8),
    };

    let mut opaque_vertices = Vec::new();
    let mut opaque_indices = Vec::new();
    let mut translucent_vertices = Vec::new();
    let mut translucent_indices = Vec::new();

    let inner_c = hex_to_rgb(inner_hex);
    let outer_c = hex_to_rgb(outer_hex);
    let rim_c = hex_to_rgb(rim_hex);
    let pat_norm = pat_id as f32 / 15.0;

    // Outer ground apron (-9..9)
    push_quad(
        &mut opaque_vertices,
        &mut opaque_indices,
        GpuVertex { pos: [-11.0, -0.14, -9.0], normal: [0.0, 1.0, 0.0], color: [outer_c.x, outer_c.y, outer_c.z], mat_params: [pat_norm, 0.76, 0.0, 1.0], flags_and_bone: SHADER_TERRAIN, _pad: [0, 0] },
        GpuVertex { pos: [11.0, -0.14, -9.0], normal: [0.0, 1.0, 0.0], color: [outer_c.x, outer_c.y, outer_c.z], mat_params: [pat_norm, 0.76, 0.0, 1.0], flags_and_bone: SHADER_TERRAIN, _pad: [0, 0] },
        GpuVertex { pos: [11.0, -0.14, 9.0], normal: [0.0, 1.0, 0.0], color: [outer_c.x, outer_c.y, outer_c.z], mat_params: [pat_norm, 0.76, 0.0, 1.0], flags_and_bone: SHADER_TERRAIN, _pad: [0, 0] },
        GpuVertex { pos: [-11.0, -0.14, 9.0], normal: [0.0, 1.0, 0.0], color: [outer_c.x, outer_c.y, outer_c.z], mat_params: [pat_norm, 0.76, 0.0, 1.0], flags_and_bone: SHADER_TERRAIN, _pad: [0, 0] },
    );

    // Sculpted central 16-sided raised combat dais flush at y = 0.0
    let segs = 16usize;
    let rx = 7.4f32;
    let rz = 5.4f32;
    let center = push_vert(
        &mut opaque_vertices,
        [0.0, 0.0, 0.2],
        [0.0, 1.0, 0.0],
        [inner_c.x, inner_c.y, inner_c.z],
        [pat_norm, 0.68, 0.0, 1.0],
        SHADER_TERRAIN,
    );
    let rim_base = opaque_vertices.len() as u32;
    for i in 0..segs {
        let a = TAU * (i as f32 / segs as f32);
        let (sa, ca) = a.sin_cos();
        let edge_c = mix_rgb(inner_c, outer_c, 0.25);
        opaque_vertices.push(GpuVertex {
            pos: [ca * rx, 0.0, 0.2 + sa * rz],
            normal: [0.0, 1.0, 0.0],
            color: [edge_c.x, edge_c.y, edge_c.z],
            mat_params: [pat_norm, 0.68, 0.0, 1.0],
            flags_and_bone: SHADER_TERRAIN,
            _pad: [0, 0],
        });
    }
    for i in 0..segs {
        let n = (i + 1) % segs;
        opaque_indices.extend_from_slice(&[center, rim_base + i as u32, rim_base + n as u32]);
    }
    // Beveled stone curb around combat dais
    let curb_top = adjust_rgb(inner_c, 0.86);
    let curb_bot = adjust_rgb(outer_c, 0.55);
    for i in 0..segs {
        let a0 = TAU * (i as f32 / segs as f32);
        let a1 = TAU * (((i + 1) % segs) as f32 / segs as f32);
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        let nx = (c0 + c1) * 0.5;
        let nz = (s0 + s1) * 0.5;
        let nrm = Vec3::new(nx, 0.2, nz).normalized();
        push_quad(
            &mut opaque_vertices,
            &mut opaque_indices,
            GpuVertex { pos: [c0 * rx, 0.0, 0.2 + s0 * rz], normal: [nrm.x, nrm.y, nrm.z], color: [curb_top.x, curb_top.y, curb_top.z], mat_params: [0.0, 0.8, 0.0, 1.0], flags_and_bone: SHADER_CLIFF, _pad: [0, 0] },
            GpuVertex { pos: [c1 * rx, 0.0, 0.2 + s1 * rz], normal: [nrm.x, nrm.y, nrm.z], color: [curb_top.x, curb_top.y, curb_top.z], mat_params: [0.0, 0.8, 0.0, 1.0], flags_and_bone: SHADER_CLIFF, _pad: [0, 0] },
            GpuVertex { pos: [c1 * (rx + 0.16), -0.15, 0.2 + s1 * (rz + 0.16)], normal: [nrm.x, nrm.y, nrm.z], color: [curb_bot.x, curb_bot.y, curb_bot.z], mat_params: [0.0, 0.8, 0.0, 1.0], flags_and_bone: SHADER_CLIFF, _pad: [0, 0] },
            GpuVertex { pos: [c0 * (rx + 0.16), -0.15, 0.2 + s0 * (rz + 0.16)], normal: [nrm.x, nrm.y, nrm.z], color: [curb_bot.x, curb_bot.y, curb_bot.z], mat_params: [0.0, 0.8, 0.0, 1.0], flags_and_bone: SHADER_CLIFF, _pad: [0, 0] },
        );
    }

    // Golden central Bagua ring & arena perimeter trim
    append_ring(&mut translucent_vertices, &mut translucent_indices, 0.0, 0.018, 0.2, 1.9, 2.15, 16, 0.0, rim_c, 0.72, 0.45);
    append_ring(&mut translucent_vertices, &mut translucent_indices, 0.0, 0.018, 0.2, 0.65, 0.82, 8, 0.0, rim_c, 0.68, 0.55);

    CompiledMeshData {
        asset_id: format!("__arena__:{map_id}"),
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
        bounds_min: Vec3::new(-11.0, -0.2, -9.0),
        bounds_max: Vec3::new(11.0, 0.1, 9.0),
    }
}
