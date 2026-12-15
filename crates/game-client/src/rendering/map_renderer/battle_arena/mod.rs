//! Sculpted 2.5D Guofeng Xianxia Battle Sanctuary Mesh Compiler (`__arena__:<map_id>`):
//! - Multi-ring sunlit 45° diagonal white-jade & biome-mineral martial courtyard
//! - True tangent-aligned carved white-jade balustrades (`望柱寻杖`) & ceremonial south stairway
//! - Authentic inlaid antique-gold Taiji & Eight-Trigram (`八卦`) courtyard medallion
//! - Shimmering spirit lotus pond (or magma chasm on M09) with shoreline foam, arched jade bridges,
//!   sculpted Taihu rock garden islets, floating lotus pads & drifting Guofeng mist.

mod architecture;
mod floating_island;
mod garden;
mod medallion;

use std::f32::consts::TAU;

use xianforge_core::core::math3d::Vec3;
use xianforge_core::core::palette::{adjust_rgb, mix_rgb};

use crate::render_core::{CompiledMeshData, GpuVertex};

use super::push_quad;

pub use floating_island::{arena_stage_theme_for_map, battle_arena_stage_lights, ArenaStageTheme};

pub(super) const SHADER_STONE: u32 = 0;
pub(super) const SHADER_METAL: u32 = 3;
pub(super) const PAT_SANCTUARY_SLAB: u8 = 14;

pub(super) const DAIS_RX: f32 = 7.65;
pub(super) const DAIS_RZ: f32 = 5.55;
pub(super) const DAIS_CZ: f32 = 0.42;

pub(super) struct ArenaPalette {
    pub dais_center: Vec3,
    pub dais_edge: Vec3,
    pub trim_channel: Vec3,
    pub terrace: Vec3,
    pub moat: Vec3,
    pub valley: Vec3,
    pub rock: Vec3,
    pub rock_moss: Vec3,
    pub mist: Vec3,
    pub marble: Vec3,
    pub gold: Vec3,
    pub lotus_pad: Vec3,
    pub lotus_bloom: Vec3,
    pub outer_pat_id: u8,
    pub is_lava: bool,
    pub is_frost: bool,
}

#[inline]
pub(super) fn rgb(c: u32) -> Vec3 {
    Vec3::new(
        ((c >> 16) & 0xFF) as f32 / 255.0,
        ((c >> 8) & 0xFF) as f32 / 255.0,
        (c & 0xFF) as f32 / 255.0,
    )
}

fn palette_for_map(map_id: &str) -> ArenaPalette {
    // Rich, harmonious Guofeng mineral palettes — high clarity for 10v10 fighters & VFX!
    match map_id {
        "M02" | "M03" => ArenaPalette {
            dais_center: rgb(0xB8CEBC), dais_edge: rgb(0x7DA38B), trim_channel: rgb(0x3D6256),
            terrace: rgb(0x4E7D68), moat: rgb(0x1E7B82), valley: rgb(0x17453F),
            rock: rgb(0x526960), rock_moss: rgb(0x4F966A), mist: rgb(0xC6E6D6),
            marble: rgb(0xEFE8DC), gold: rgb(0xD8A84E), lotus_pad: rgb(0x2F7E56),
            lotus_bloom: rgb(0xF696B4), outer_pat_id: 10, is_lava: false, is_frost: false,
        },
        "L01" => ArenaPalette {
            dais_center: rgb(0xA4D6CA), dais_edge: rgb(0x64A89C), trim_channel: rgb(0x24625A),
            terrace: rgb(0x368478), moat: rgb(0x167D84), valley: rgb(0x0E3D42),
            rock: rgb(0x3B6666), rock_moss: rgb(0x46A888), mist: rgb(0xB4F2E2),
            marble: rgb(0xE8F6F0), gold: rgb(0xE4BE62), lotus_pad: rgb(0x288A66),
            lotus_bloom: rgb(0xFFAAC6), outer_pat_id: 10, is_lava: false, is_frost: false,
        },
        "M04" => ArenaPalette {
            dais_center: rgb(0xA9C4B8), dais_edge: rgb(0x6F9488), trim_channel: rgb(0x2D524A),
            terrace: rgb(0x3E6B5F), moat: rgb(0x196970), valley: rgb(0x133835),
            rock: rgb(0x455E58), rock_moss: rgb(0x3E8264), mist: rgb(0xAED6CA),
            marble: rgb(0xE6EDE8), gold: rgb(0xD2AC58), lotus_pad: rgb(0x2A7252),
            lotus_bloom: rgb(0xF2EFE2), outer_pat_id: 11, is_lava: false, is_frost: false,
        },
        "M05" => ArenaPalette {
            dais_center: rgb(0x98C6DB), dais_edge: rgb(0x5E96B4), trim_channel: rgb(0x1E5678),
            terrace: rgb(0x2B6A8E), moat: rgb(0x1278A6), valley: rgb(0x0D3E5E),
            rock: rgb(0x2A5E7A), rock_moss: rgb(0x45A8B8), mist: rgb(0x9CE0F6),
            marble: rgb(0xE4F4FC), gold: rgb(0x82E4FA), lotus_pad: rgb(0x2A8A9C),
            lotus_bloom: rgb(0xFF98B4), outer_pat_id: 3, is_lava: false, is_frost: false,
        },
        "M06" => ArenaPalette {
            // Twilight Cyan-Slate & Antique-Bronze Sword Sanctuary (rich contrast, zero flat mud!)
            dais_center: rgb(0xA4B2B8), dais_edge: rgb(0x6A7A86), trim_channel: rgb(0x35424F),
            terrace: rgb(0x455664), moat: rgb(0x1E5F72), valley: rgb(0x1B2B38),
            rock: rgb(0x495462), rock_moss: rgb(0x4E786E), mist: rgb(0xA8C2CF),
            marble: rgb(0xE2DDD2), gold: rgb(0xDFB152), lotus_pad: rgb(0x2E6B5A),
            lotus_bloom: rgb(0xF2C692), outer_pat_id: 1, is_lava: false, is_frost: false,
        },
        "M07" => ArenaPalette {
            dais_center: rgb(0x9BA4C4), dais_edge: rgb(0x64709B), trim_channel: rgb(0x2D365C),
            terrace: rgb(0x3C4775), moat: rgb(0x204884), valley: rgb(0x182144),
            rock: rgb(0x40496E), rock_moss: rgb(0x586E9E), mist: rgb(0xA6B6EA),
            marble: rgb(0xDCE2F6), gold: rgb(0x98BAFF), lotus_pad: rgb(0x325E8A),
            lotus_bloom: rgb(0xC2D6FF), outer_pat_id: 5, is_lava: false, is_frost: false,
        },
        "M08" => ArenaPalette {
            dais_center: rgb(0xC4DFEF), dais_edge: rgb(0x84B0D4), trim_channel: rgb(0x4876A2),
            terrace: rgb(0x5D8DB8), moat: rgb(0x2E74A8), valley: rgb(0x2E547A),
            rock: rgb(0x608AB2), rock_moss: rgb(0xD8EEFC), mist: rgb(0xDAEEFC),
            marble: rgb(0xF2F8FD), gold: rgb(0x8EE4FA), lotus_pad: rgb(0x64A8CE),
            lotus_bloom: rgb(0xE8F8FF), outer_pat_id: 4, is_lava: false, is_frost: true,
        },
        "M09" => ArenaPalette {
            dais_center: rgb(0x746368), dais_edge: rgb(0x4C3D46), trim_channel: rgb(0x2A1E24),
            terrace: rgb(0x3B2B32), moat: rgb(0xE85C1A), valley: rgb(0x24161A),
            rock: rgb(0x423134), rock_moss: rgb(0x9E4424), mist: rgb(0xC46E4E),
            marble: rgb(0xB49F96), gold: rgb(0xF59C3C), lotus_pad: rgb(0x4E3230),
            lotus_bloom: rgb(0xFF8C32), outer_pat_id: 5, is_lava: true, is_frost: false,
        },
        "M10" => ArenaPalette {
            dais_center: rgb(0x887BA8), dais_edge: rgb(0x584B7A), trim_channel: rgb(0x2C2248),
            terrace: rgb(0x3C305E), moat: rgb(0x1E5E70), valley: rgb(0x181230),
            rock: rgb(0x463968), rock_moss: rgb(0x4CA69E), mist: rgb(0x94B2D6),
            marble: rgb(0xD2CBE8), gold: rgb(0x6AF0D8), lotus_pad: rgb(0x2B6A74),
            lotus_bloom: rgb(0xB296FF), outer_pat_id: 12, is_lava: false, is_frost: false,
        },
        _ => ArenaPalette {
            // M01 天京仙城 / Default: Sunlit Imperial White-Jade & Celadon Lotus Courtyard
            dais_center: rgb(0xC6D2C8), dais_edge: rgb(0x86A39E), trim_channel: rgb(0x365B60),
            terrace: rgb(0x4D787C), moat: rgb(0x1B7286), valley: rgb(0x163C4A),
            rock: rgb(0x526B72), rock_moss: rgb(0x529274), mist: rgb(0xB8DAE4),
            marble: rgb(0xEFEAE0), gold: rgb(0xDFB44E), lotus_pad: rgb(0x2E805A),
            lotus_bloom: rgb(0xF89AB6), outer_pat_id: 8, is_lava: false, is_frost: false,
        },
    }
}

/// Push a truly yaw-rotated 3D box (eliminates clunky axis-aligned stair-stepping on curved rims!).
#[allow(clippy::too_many_arguments)]
pub(super) fn push_oriented_box(
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
    cx: f32,
    y0: f32,
    y1: f32,
    cz: f32,
    hx: f32,
    hz: f32,
    yaw_rad: f32,
    col: Vec3,
    shader: u32,
) {
    let (sy, cy) = yaw_rad.sin_cos();
    let xform = |lx: f32, ly: f32, lz: f32| -> [f32; 3] {
        [cx + lx * cy - lz * sy, ly, cz + lx * sy + lz * cy]
    };
    let rnrm = |nx: f32, ny: f32, nz: f32| -> [f32; 3] {
        [nx * cy - nz * sy, ny, nx * sy + nz * cy]
    };
    let top_c = mix_rgb(col, Vec3::ONE, 0.16);
    let side_hi = adjust_rgb(col, 0.92);
    let side_lo = adjust_rgb(col, 0.78);
    let mk = |pos: [f32; 3], nrm: [f32; 3], c: Vec3| GpuVertex {
        pos,
        normal: nrm,
        color: [c.x, c.y, c.z],
        mat_params: [0.0, 0.58, 0.0, 1.0],
        flags_and_bone: shader,
        ..GpuVertex::default()
    };

    // Top face
    push_quad(
        verts, inds,
        mk(xform(-hx, y1, -hz), [0.0, 1.0, 0.0], top_c),
        mk(xform(hx, y1, -hz), [0.0, 1.0, 0.0], top_c),
        mk(xform(hx, y1, hz), [0.0, 1.0, 0.0], top_c),
        mk(xform(-hx, y1, hz), [0.0, 1.0, 0.0], top_c),
    );
    // +Z side
    let nz_p = rnrm(0.0, 0.0, 1.0);
    push_quad(
        verts, inds,
        mk(xform(-hx, y1, hz), nz_p, side_hi),
        mk(xform(hx, y1, hz), nz_p, side_hi),
        mk(xform(hx, y0, hz), nz_p, side_lo),
        mk(xform(-hx, y0, hz), nz_p, side_lo),
    );
    // -Z side
    let nz_n = rnrm(0.0, 0.0, -1.0);
    push_quad(
        verts, inds,
        mk(xform(hx, y1, -hz), nz_n, side_hi),
        mk(xform(-hx, y1, -hz), nz_n, side_hi),
        mk(xform(-hx, y0, -hz), nz_n, side_lo),
        mk(xform(hx, y0, -hz), nz_n, side_lo),
    );
    // -X side
    let nx_n = rnrm(-1.0, 0.0, 0.0);
    push_quad(
        verts, inds,
        mk(xform(-hx, y1, -hz), nx_n, side_hi),
        mk(xform(-hx, y1, hz), nx_n, side_hi),
        mk(xform(-hx, y0, hz), nx_n, side_lo),
        mk(xform(-hx, y0, -hz), nx_n, side_lo),
    );
    // +X side
    let nx_p = rnrm(1.0, 0.0, 0.0);
    push_quad(
        verts, inds,
        mk(xform(hx, y1, hz), nx_p, side_hi),
        mk(xform(hx, y1, -hz), nx_p, side_hi),
        mk(xform(hx, y0, -hz), nx_p, side_lo),
        mk(xform(hx, y0, hz), nx_p, side_lo),
    );
}

/// Push an 8-sided tapered stone/gold frustum (for ornate white-jade newel posts & lotus finials).
#[allow(clippy::too_many_arguments)]
pub(super) fn push_prism(
    verts: &mut Vec<GpuVertex>,
    inds: &mut Vec<u32>,
    cx: f32,
    y0: f32,
    y1: f32,
    cz: f32,
    r0: f32,
    r1: f32,
    sides: usize,
    col: Vec3,
    shader: u32,
) {
    let top_c = mix_rgb(col, Vec3::ONE, 0.16);
    let side_hi = adjust_rgb(col, 0.94);
    let side_lo = adjust_rgb(col, 0.80);
    let mk = |pos: [f32; 3], nrm: [f32; 3], c: Vec3| GpuVertex {
        pos,
        normal: nrm,
        color: [c.x, c.y, c.z],
        mat_params: [0.0, 0.56, 0.0, 1.0],
        flags_and_bone: shader,
        ..GpuVertex::default()
    };
    let top_center = verts.len() as u32;
    verts.push(mk([cx, y1, cz], [0.0, 1.0, 0.0], top_c));
    let ring_base = verts.len() as u32;
    for i in 0..sides {
        let a = TAU * (i as f32) / (sides as f32) + TAU / (sides as f32 * 2.0);
        let (sa, ca) = a.sin_cos();
        verts.push(mk([cx + ca * r1, y1, cz + sa * r1], [0.0, 1.0, 0.0], top_c));
    }
    for i in 0..sides {
        let n = (i + 1) % sides;
        inds.extend_from_slice(&[top_center, ring_base + i as u32, ring_base + n as u32]);
    }
    for i in 0..sides {
        let a0 = TAU * (i as f32) / (sides as f32) + TAU / (sides as f32 * 2.0);
        let a1 = TAU * (((i + 1) % sides) as f32) / (sides as f32) + TAU / (sides as f32 * 2.0);
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        let nrm = Vec3::new((c0 + c1) * 0.5, 0.18, (s0 + s1) * 0.5).normalized();
        let n = [nrm.x, nrm.y, nrm.z];
        push_quad(
            verts, inds,
            mk([cx + c0 * r1, y1, cz + s0 * r1], n, side_hi),
            mk([cx + c1 * r1, y1, cz + s1 * r1], n, side_hi),
            mk([cx + c1 * r0, y0, cz + s1 * r0], n, side_lo),
            mk([cx + c0 * r0, y0, cz + s0 * r0], n, side_lo),
        );
    }
}

/// Compile the sculpted 2.5D Guofeng Xianxia Battle Sanctuary mesh (`__arena__:<map_id>`).
pub fn compile_battle_arena_mesh(map_id: &str) -> CompiledMeshData {
    let pal = palette_for_map(map_id);
    let mut opaque_vertices = Vec::with_capacity(4800);
    let mut opaque_indices = Vec::with_capacity(9200);
    let mut translucent_vertices = Vec::with_capacity(1800);
    let mut translucent_indices = Vec::with_capacity(3200);

    // 1. Wide valley floor, animated spirit pond/lava moat, shoreline foam, rock islets & lotus garden
    garden::append_valley_pond_and_garden(
        &mut opaque_vertices,
        &mut opaque_indices,
        &mut translucent_vertices,
        &mut translucent_indices,
        &pal,
    );

    // 2. Multi-ring sunlit 45° diagonal white-jade dais, carved balustrades, arched bridges & south stairway
    architecture::append_sanctuary_dais_and_balustrades(
        &mut opaque_vertices,
        &mut opaque_indices,
        &pal,
    );

    // 3. Authentic inlaid antique-gold Taiji & Eight-Trigram courtyard medallion + atmospheric mist banks
    medallion::append_taiji_bagua_medallion_and_mist(
        &mut translucent_vertices,
        &mut translucent_indices,
        &pal,
    );

    // 4. Five-biome floating-island cliffs, cloud waterfalls, distant ink peaks, palace lanterns & war banners
    let theme = floating_island::arena_stage_theme_for_map(map_id);
    floating_island::append_floating_island_stage(
        &mut opaque_vertices,
        &mut opaque_indices,
        &mut translucent_vertices,
        &mut translucent_indices,
        &pal,
        theme,
    );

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
        bounds_min: Vec3::new(-30.0, -3.5, -28.0),
        bounds_max: Vec3::new(30.0, 8.2, 26.0),
    }
}
