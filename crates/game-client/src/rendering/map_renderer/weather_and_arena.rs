//! GPU-animated ambient weather particle fields driven by declarative `BiomeTheme`.

use xianforge_core::biome_theme_for_map;
use xianforge_core::core::math3d::Vec3;
use xianforge_core::core::palette::{hex_to_rgb, mix_rgb};

use crate::render_core::{CompiledMeshData, GpuVertex};

use super::{FLAG_UNLIT, SHADER_WEATHER};

#[inline]
fn weather_kind_mode(kind: &str) -> Option<f32> {
    match kind {
        "petals" => Some(0.0),
        "snow" => Some(1.0),
        "embers" => Some(2.0),
        "fireflies" => Some(3.0),
        "bubbles" => Some(4.0),
        "wisps" => Some(5.0),
        "thunder" => Some(6.0),
        "mist" => Some(7.0),
        _ => None,
    }
}

fn build_weather_mesh(
    asset_id: String,
    mode: f32,
    count: usize,
    color_a: Vec3,
    color_b: Vec3,
    alpha: f32,
) -> CompiledMeshData {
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
                ..GpuVertex::default()
            });
        }
        inds.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    CompiledMeshData {
        asset_id,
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

/// Compile a GPU-animated weather particle field (`__weather__:<kind>`).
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
    build_weather_mesh(format!("__weather__:{weather}"), mode, count, color_a, color_b, alpha)
}

/// Compile a biome-specific GPU weather particle field directly from `assets/maps/biome_themes/*.yaml`.
pub fn compile_biome_weather_particles_mesh(map_id: &str) -> CompiledMeshData {
    let theme = biome_theme_for_map(map_id);
    let mode = weather_kind_mode(&theme.weather.kind).unwrap_or(0.0);
    let count = if weather_kind_mode(&theme.weather.kind).is_some() { theme.weather.count } else { 0 };
    build_weather_mesh(
        format!("__weather__:{}:{}", theme.id, theme.weather.kind),
        mode,
        count,
        hex_to_rgb(&theme.weather.color_a),
        hex_to_rgb(&theme.weather.color_b),
        theme.weather.alpha,
    )
}
