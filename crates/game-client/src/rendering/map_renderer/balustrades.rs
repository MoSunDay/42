//! Procedural sculpted 3D terrace balustrades emitted seamlessly into the terrain GPU mesh.
//!
//! Shares the exact single-source-of-truth predicate `MapData::is_terrace_railing_edge` with
//! physical movement collision (`can_step_between`), guaranteeing 1-to-1 visual/physics parity:
//! every non-stair architectural terrace drop edge gets a continuous biome-styled guardrail
//! and is physically impassable, while every stone staircase gets a clean open balustrade entry.

use xianforge_core::core::math3d::Vec3;
use xianforge_core::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};
use xianforge_core::MapData;

use crate::render_core::GpuVertex;
use crate::scene_layout::TILE_WORLD_SIZE;

use super::push_quad;

const SHADER_STONE: u32 = 0; // ShaderType::Cloth (same matte cel-shading used by scene marble/stone)
const SHADER_METAL: u32 = 3; // ShaderType::Metal (gleaming golden/bronze finial caps)
const SHADER_JADE: u32 = 4;  // ShaderType::Jade (crystal/ice finial accents)

/// Emit an axis-aligned 3D solid box (5 visible faces: top + 4 sides, outward CCW winding) into `verts`/`inds`.
#[allow(clippy::too_many_arguments)]
fn push_box(
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
    cx: f32,
    y0: f32,
    y1: f32,
    cz: f32,
    hx: f32,
    hz: f32,
    col: Vec3,
    mat_params: [f32; 4],
    shader: u32,
) {
    let top_c = mix_rgb(col, Vec3::ONE, 0.14);
    let side_hi = col;
    let side_lo = adjust_rgb(col, 0.82);
    let mk = |pos: [f32; 3], nrm: [f32; 3], c: Vec3| GpuVertex {
        pos,
        normal: nrm,
        color: [c.x, c.y, c.z],
        mat_params,
        flags_and_bone: shader,
        ..GpuVertex::default()
    };
    let (x0, x1) = (cx - hx, cx + hx);
    let (z0, z1) = (cz - hz, cz + hz);

    // Top face (+Y)
    push_quad(
        verts,
        inds,
        mk([x0, y1, z0], [0.0, 1.0, 0.0], top_c),
        mk([x1, y1, z0], [0.0, 1.0, 0.0], top_c),
        mk([x1, y1, z1], [0.0, 1.0, 0.0], top_c),
        mk([x0, y1, z1], [0.0, 1.0, 0.0], top_c),
    );
    // South face (+Z)
    push_quad(
        verts,
        inds,
        mk([x0, y1, z1], [0.0, 0.0, 1.0], side_hi),
        mk([x1, y1, z1], [0.0, 0.0, 1.0], side_hi),
        mk([x1, y0, z1], [0.0, 0.0, 1.0], side_lo),
        mk([x0, y0, z1], [0.0, 0.0, 1.0], side_lo),
    );
    // North face (-Z)
    push_quad(
        verts,
        inds,
        mk([x1, y1, z0], [0.0, 0.0, -1.0], side_hi),
        mk([x0, y1, z0], [0.0, 0.0, -1.0], side_hi),
        mk([x0, y0, z0], [0.0, 0.0, -1.0], side_lo),
        mk([x1, y0, z0], [0.0, 0.0, -1.0], side_lo),
    );
    // East face (+X)
    push_quad(
        verts,
        inds,
        mk([x1, y1, z1], [1.0, 0.0, 0.0], side_hi),
        mk([x1, y1, z0], [1.0, 0.0, 0.0], side_hi),
        mk([x1, y0, z0], [1.0, 0.0, 0.0], side_lo),
        mk([x1, y0, z1], [1.0, 0.0, 0.0], side_lo),
    );
    // West face (-X)
    push_quad(
        verts,
        inds,
        mk([x0, y1, z0], [-1.0, 0.0, 0.0], side_hi),
        mk([x0, y1, z1], [-1.0, 0.0, 0.0], side_hi),
        mk([x0, y0, z1], [-1.0, 0.0, 0.0], side_lo),
        mk([x0, y0, z0], [-1.0, 0.0, 0.0], side_lo),
    );
}

fn balustrade_palette(tid: u8) -> (Vec3, Vec3, Vec3, u32) {
    match tid {
        8 => (hex_to_rgb("#E2E6EE"), hex_to_rgb("#CBD3E0"), hex_to_rgb("#E8BA4E"), SHADER_METAL), // White jade + gold
        1 => (hex_to_rgb("#9AA8B8"), hex_to_rgb("#7C8A9C"), hex_to_rgb("#DDA642"), SHADER_METAL), // Carved flagstone + gold
        3 => (hex_to_rgb("#88DCF0"), hex_to_rgb("#3C99B8"), hex_to_rgb("#FFE58A"), SHADER_JADE),  // Sea crystal + pearl
        4 => (hex_to_rgb("#D4ECFF"), hex_to_rgb("#9CC6EA"), hex_to_rgb("#E6F9FF"), SHADER_JADE),  // Frost jade + crystal
        5 => (hex_to_rgb("#4E5568"), hex_to_rgb("#383D4D"), hex_to_rgb("#E88C3A"), SHADER_METAL), // Obsidian + ember bronze
        12 => (hex_to_rgb("#5D4C80"), hex_to_rgb("#40335C"), hex_to_rgb("#C49BFF"), SHADER_JADE), // Abyssal slate + spirit amethyst
        _ => (hex_to_rgb("#D8DDE6"), hex_to_rgb("#BEC6D4"), hex_to_rgb("#E0B24C"), SHADER_METAL),
    }
}

/// Append sculpted 3D palace/citadel balustrades along every architectural terrace drop edge.
pub(super) fn append_terrace_balustrades(
    map: &MapData,
    opaque_verts: &mut Vec<GpuVertex>,
    opaque_inds: &mut Vec<u32>,
) {
    let s = TILE_WORLD_SIZE;
    let half = s * 0.5;
    let inset = half - 0.085; // Sits solidly flush on outer terrace curb above cliff wall
    let stone_mat = [0.06, 0.72, 0.0, 1.0];
    let finial_mat = [0.78, 0.24, 0.12, 1.0];

    for gy in 0..map.height {
        for gx in 0..map.width {
            let tid = map.tile_at(gx, gy);
            let wx = gx as f32 * s;
            let wz = gy as f32 * s;
            let y_base = map.surface_height_at_cell(gx, gy);
            let (rail_col, panel_col, finial_col, finial_shader) = balustrade_palette(tid);

            for (dx, dy) in [(0isize, -1isize), (0, 1), (-1, 0), (1, 0)] {
                if !map.is_terrace_railing_edge(gx, gy, dx, dy) {
                    continue;
                }
                let is_ew_edge = dy != 0; // North/South rim runs East-West along X
                let (cx, cz) = (wx + dx as f32 * inset, wz + dy as f32 * inset);
                let (span_hx, span_hz) = if is_ew_edge {
                    (half, 0.082)
                } else {
                    (0.082, half)
                };
                let (panel_hx, panel_hz) = if is_ew_edge {
                    (half, 0.045)
                } else {
                    (0.045, half)
                };
                let (hand_hx, hand_hz) = if is_ew_edge {
                    (half, 0.072)
                } else {
                    (0.072, half)
                };

                // 1. Stone base curb plinth
                push_box(
                    opaque_verts,
                    opaque_inds,
                    cx,
                    y_base - 0.02,
                    y_base + 0.09,
                    cz,
                    span_hx,
                    span_hz,
                    adjust_rgb(rail_col, 0.90),
                    stone_mat,
                    SHADER_STONE,
                );
                // 2. Solid carved balustrade panel
                push_box(
                    opaque_verts,
                    opaque_inds,
                    cx,
                    y_base + 0.09,
                    y_base + 0.36,
                    cz,
                    panel_hx,
                    panel_hz,
                    panel_col,
                    stone_mat,
                    SHADER_STONE,
                );
                // 3. Top beveled handrail coping
                push_box(
                    opaque_verts,
                    opaque_inds,
                    cx,
                    y_base + 0.36,
                    y_base + 0.44,
                    cz,
                    hand_hx,
                    hand_hz,
                    mix_rgb(rail_col, Vec3::ONE, 0.10),
                    stone_mat,
                    SHADER_STONE,
                );

                // 4. Sculpted corner & end posts + golden/jade finials
                // Emit posts at -half and +half so consecutive segments fuse cleanly and open ends get crisp pillars!
                let post_offsets = [-half + 0.075, half - 0.075];
                for po in post_offsets {
                    let (px, pz) = if is_ew_edge {
                        (cx + po, cz)
                    } else {
                        (cx, cz + po)
                    };
                    push_box(
                        opaque_verts,
                        opaque_inds,
                        px,
                        y_base - 0.02,
                        y_base + 0.50,
                        pz,
                        0.082,
                        0.082,
                        rail_col,
                        stone_mat,
                        SHADER_STONE,
                    );
                    push_box(
                        opaque_verts,
                        opaque_inds,
                        px,
                        y_base + 0.50,
                        y_base + 0.60,
                        pz,
                        0.056,
                        0.056,
                        finial_col,
                        finial_mat,
                        finial_shader,
                    );
                }
            }
        }
    }
}
