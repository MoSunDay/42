//! Declarative Biome Atmosphere Layers:
//! 1. Multi-layer parallax drifting Song-dynasty ink-wash cloud ribbons (`流云层`)
//! 2. Restrained oblique Tyndall light shafts (`丁达尔光束`, aligned along `theme.lighting.sun_dir`)
//! 3. Ground dappled tree-canopy Gobo shadows (`斑驳树影`, projected along `-sun_dir.xz`)
//!
//! All layers scale cleanly across `AtmosphereQuality` (`Off | Low | Medium | High`).

use std::f32::consts::TAU;

use xianforge_core::core::math3d::Vec3;
use xianforge_core::core::palette::{hex_to_rgb, mix_rgb};
use xianforge_core::{biome_theme_for_map, MapData};

use crate::render_core::{CompiledMeshData, GpuVertex};
use crate::scene_layout::TILE_WORLD_SIZE;

use super::{push_quad, push_vert, FLAG_UNLIT};

/// Quality tier toggle controlling how many poetic atmosphere layers are emitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AtmosphereQuality {
    Off,
    Low,
    Medium,
    #[default]
    High,
}

/// Telemetry returned by `compile_map_atmosphere_layers`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AtmosphereBuildStats {
    pub cloud_ribbons: usize,
    pub tyndall_shafts: usize,
    pub dappled_gobos: usize,
    pub total_triangles: usize,
}

#[inline]
fn is_tree_prop(asset: &str) -> bool {
    asset.contains("tree")
        || asset.contains("pine")
        || asset.contains("peach")
        || asset.contains("willow")
        || asset.contains("bamboo")
}

#[inline]
fn is_landmark_prop(asset: &str) -> bool {
    asset.contains("palace")
        || asset.contains("pavilion")
        || asset.contains("gate")
        || asset.contains("portal")
        || asset.contains("altar")
        || asset.contains("pagoda")
        || asset.contains("bell_tower")
        || asset.contains("statue")
}

fn push_soft_disc(
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
    cx: f32,
    y: f32,
    cz: f32,
    rx: f32,
    rz: f32,
    col: Vec3,
    center_alpha: f32,
) {
    let segs = 10usize;
    let c_idx = push_vert(
        verts,
        [cx, y, cz],
        [0.0, 1.0, 0.0],
        [col.x, col.y, col.z],
        [0.0, 0.9, 0.0, center_alpha],
        FLAG_UNLIT,
    );
    let rim = verts.len() as u32;
    for i in 0..=segs {
        let a = (i as f32 / segs as f32) * TAU;
        let wobble = 0.86 + 0.24 * (a * 3.0 + cx * 0.7).sin().abs();
        push_vert(
            verts,
            [cx + a.cos() * rx * wobble, y, cz + a.sin() * rz * wobble],
            [0.0, 1.0, 0.0],
            [col.x, col.y, col.z],
            [0.0, 0.9, 0.0, 0.0],
            FLAG_UNLIT,
        );
    }
    for i in 0..segs {
        inds.extend_from_slice(&[c_idx, rim + i as u32, rim + i as u32 + 1]);
    }
}

fn push_tyndall_shaft(
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
    anchor: Vec3,
    sun_dir: Vec3,
    width_bot: f32,
    height: f32,
    col: Vec3,
    peak_alpha: f32,
) {
    // Slant beam cleanly toward the sun direction (cross-card pair for isometric 2.5D readability)
    let dir = sun_dir.normalized();
    let top = anchor + dir * height;
    let width_top = width_bot * 0.58;
    let clamped_col = [col.x.min(0.84), col.y.min(0.84), col.z.min(0.84)];
    let pa = peak_alpha.clamp(0.04, 0.16);

    for side in [Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 1.0)] {
        let perp = dir.cross(side).normalized();
        let perp = if perp.len() < 1e-3 { Vec3::new(1.0, 0.0, 0.0) } else { perp };
        let b0 = anchor - perp * (width_bot * 0.5);
        let b1 = anchor + perp * (width_bot * 0.5);
        let m0 = (anchor + top) * 0.5 - perp * ((width_bot + width_top) * 0.25);
        let m1 = (anchor + top) * 0.5 + perp * ((width_bot + width_top) * 0.25);
        let t0 = top - perp * (width_top * 0.5);
        let t1 = top + perp * (width_top * 0.5);

        let v = |p: Vec3, a: f32| GpuVertex {
            pos: [p.x, p.y, p.z],
            normal: [0.0, 1.0, 0.0],
            color: clamped_col,
            mat_params: [0.0, 0.8, 0.0, a],
            flags_and_bone: FLAG_UNLIT,
            ..GpuVertex::default()
        };
        // Lower half: gentle fade-out at ground -> peak mid-beam
        push_quad(verts, inds, v(b0, pa * 0.18), v(b1, pa * 0.18), v(m1, pa), v(m0, pa));
        // Upper half: peak mid-beam -> zero alpha into sky
        push_quad(verts, inds, v(m0, pa), v(m1, pa), v(t1, 0.0), v(t0, 0.0));
    }
}

/// Pure function: build parallax drifting ink-wash clouds, restrained oblique Tyndall light shafts,
/// and ground dappled tree-canopy Gobo shadows for any map using its declarative `BiomeTheme`.
pub fn compile_map_atmosphere_layers(
    map: &MapData,
    quality: AtmosphereQuality,
) -> (CompiledMeshData, AtmosphereBuildStats) {
    let mut trans_verts: Vec<GpuVertex> = Vec::new();
    let mut trans_inds: Vec<u32> = Vec::new();
    let mut stats = AtmosphereBuildStats::default();

    let s = TILE_WORLD_SIZE;
    let map_w = map.width as f32 * s;
    let map_h = map.height as f32 * s;

    if quality == AtmosphereQuality::Off {
        return (
            CompiledMeshData {
                asset_id: format!("__atmosphere__:{}", map.id),
                category: "atmosphere".to_string(),
                opaque_vertices: Vec::new(),
                opaque_indices: Vec::new(),
                translucent_vertices: trans_verts,
                translucent_indices: trans_inds,
                additive_vertices: Vec::new(),
                additive_indices: Vec::new(),
                bone_names: vec!["root".to_string()],
                ground_y: 0.0,
                shadow_radius: 0.0,
                bounds_min: Vec3::ZERO,
                bounds_max: Vec3::new(map_w, 6.0, map_h),
            },
            stats,
        );
    }

    let theme = biome_theme_for_map(&map.id);
    let sun_dir = Vec3::new(
        theme.lighting.sun_dir[0],
        theme.lighting.sun_dir[1].max(0.35),
        theme.lighting.sun_dir[2],
    )
    .normalized();
    let cloud_col = hex_to_rgb(&theme.horizon.cloud_mist_color);
    let sun_col = mix_rgb(hex_to_rgb(&theme.lighting.sun_color), Vec3::new(1.0, 0.94, 0.80), 0.35);
    let gobo_col = Vec3::new(
        theme.lighting.shadow_tint[0] * 0.42,
        theme.lighting.shadow_tint[1] * 0.44,
        theme.lighting.shadow_tint[2] * 0.56,
    );

    // Layer 1 (Low+): Multi-layer parallax Song-dynasty drifting ink-wash cloud ribbons (`流云层`)
    let cloud_alpha = (theme.horizon.cloud_mist_alpha * 0.42).clamp(0.08, 0.16);
    for ring in 0..2usize {
        let y = 2.6 + ring as f32 * 1.45;
        let inset = -2.5 - ring as f32 * 4.2;
        for i in 0..6usize {
            let t = (i as f32 + 0.5) / 6.0;
            let cx = if i % 2 == 0 { map_w * t } else { map_w * (1.0 - t) };
            let cz = if i < 3 { inset } else { map_h - inset };
            let rx = 3.2 + (i % 3) as f32 * 1.1;
            let rz = 1.6 + (i % 2) as f32 * 0.7;
            push_soft_disc(&mut trans_verts, &mut trans_inds, cx, y, cz, rx, rz, cloud_col, cloud_alpha);
            stats.cloud_ribbons += 1;
        }
    }

    // Layer 2 (Medium+): Ground dappled tree-canopy Gobo shadow patches (`斑驳树影`)
    if matches!(quality, AtmosphereQuality::Medium | AtmosphereQuality::High) {
        let shift_x = -sun_dir.x * 1.15;
        let shift_z = -sun_dir.z * 1.15;
        for prop in &map.props {
            if !is_tree_prop(&prop.asset_id) {
                continue;
            }
            let wx = prop.x as f32 * s + shift_x;
            let wz = prop.y as f32 * s + shift_z;
            let gy = map.surface_height_at_cell(prop.x, prop.y) + 0.022;
            let sc = prop.scale.clamp(0.7, 1.8);
            // Multi-lobe organic leafy dapple instead of a single flat blob
            push_soft_disc(&mut trans_verts, &mut trans_inds, wx, gy, wz, 1.15 * sc, 0.92 * sc, gobo_col, 0.22);
            push_soft_disc(&mut trans_verts, &mut trans_inds, wx + 0.55 * sc, gy, wz - 0.32 * sc, 0.68 * sc, 0.58 * sc, gobo_col, 0.16);
            push_soft_disc(&mut trans_verts, &mut trans_inds, wx - 0.48 * sc, gy, wz + 0.36 * sc, 0.62 * sc, 0.52 * sc, gobo_col, 0.15);
            stats.dappled_gobos += 1;
        }
    }

    // Layer 3 (High): Restrained oblique golden/moonlit Tyndall light shafts (`丁达尔光束`)
    if quality == AtmosphereQuality::High {
        let mut anchors: Vec<Vec3> = Vec::new();
        for prop in &map.props {
            if is_landmark_prop(&prop.asset_id) && anchors.len() < 8 {
                let wx = prop.x as f32 * s;
                let wz = prop.y as f32 * s;
                let wy = map.surface_height_at_cell(prop.x, prop.y);
                anchors.push(Vec3::new(wx, wy + 0.25, wz));
            }
        }
        if anchors.is_empty() {
            // Focal sanctuary fallback shafts when a map has sparse landmark props
            let cx = map_w * 0.5;
            let cz = map_h * 0.5;
            anchors.push(Vec3::new(cx, 0.2, cz));
            anchors.push(Vec3::new(cx - 4.5, 0.2, cz - 2.0));
            anchors.push(Vec3::new(cx + 4.5, 0.2, cz + 1.5));
        }
        let shaft_alpha = match theme.time_of_day.as_str() {
            "dusk" => 0.14,
            "moonlight" | "abyss" => 0.11,
            _ => 0.12,
        };
        for (i, anchor) in anchors.into_iter().enumerate() {
            let width = 1.45 + (i % 3) as f32 * 0.32;
            let height = 5.4 + (i % 2) as f32 * 1.1;
            push_tyndall_shaft(&mut trans_verts, &mut trans_inds, anchor, sun_dir, width, height, sun_col, shaft_alpha);
            stats.tyndall_shafts += 1;
        }
    }

    stats.total_triangles = trans_inds.len() / 3;
    let mesh = CompiledMeshData {
        asset_id: format!("__atmosphere__:{}", map.id),
        category: "atmosphere".to_string(),
        opaque_vertices: Vec::new(),
        opaque_indices: Vec::new(),
        translucent_vertices: trans_verts,
        translucent_indices: trans_inds,
        additive_vertices: Vec::new(),
        additive_indices: Vec::new(),
        bone_names: vec!["root".to_string()],
        ground_y: 0.0,
        shadow_radius: 0.0,
        bounds_min: Vec3::new(-8.0, 0.0, -8.0),
        bounds_max: Vec3::new(map_w + 8.0, 7.5, map_h + 8.0),
    };
    (mesh, stats)
}
