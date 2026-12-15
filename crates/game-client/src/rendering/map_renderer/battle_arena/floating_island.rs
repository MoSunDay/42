//! Five-Biome Floating Island Immortal Altar Stage Architecture (`五大场景浮岛仙坛战斗舞台`).
//!
//! Enriches the battle sanctuary mesh (`__arena__:<map_id>`) with:
//! - Overhanging floating cliff underside & hovering satellite spirit boulders (`悬崖浮石`)
//! - Distant layered Guofeng ink-wash immortal mountain peaks (`远景水墨仙山`)
//! - Cascading cloud-sea waterfall ribbons (`云海瀑布`)
//! - 4 corner carved palace lanterns / biome beacons (`红玉宫灯`) & fluttering war banners
//! - Biome-signature framing (Tianjing cloud pylons, Qingqiu giant ancient swords, Kunlun frost spires,
//!   Chiyan basalt magma monoliths, Wanling sculpted celadon lotus cradle) + matching local `ScenePointLight`s.

use std::f32::consts::TAU;

use xianforge_core::core::math3d::Vec3;
use xianforge_core::core::palette::{adjust_rgb, mix_rgb};

use crate::lighting::{PointLightKind, ScenePointLight};
use crate::render_core::GpuVertex;

use super::super::push_quad;
use super::{rgb, ArenaPalette, DAIS_CZ, DAIS_RX, DAIS_RZ, SHADER_METAL, SHADER_STONE};

/// Canonical 5 flagship biome floating-island battle stage themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArenaStageTheme {
    TianjingCloudAltar,
    QingqiuBlossomSwordCourt,
    KunlunFrostPeakAltar,
    ChiyanVolcanoMagmaArray,
    WanlingLotusLakeSanctuary,
}

/// Pure resolver mapping any world/expansion map ID to one of the 5 floating-island battle stages.
pub fn arena_stage_theme_for_map(map_id: &str) -> ArenaStageTheme {
    match map_id {
        "M02" | "M03" | "M06" => ArenaStageTheme::QingqiuBlossomSwordCourt,
        "M08" => ArenaStageTheme::KunlunFrostPeakAltar,
        "M09" | "M10" => ArenaStageTheme::ChiyanVolcanoMagmaArray,
        "L01" | "M04" | "M05" => ArenaStageTheme::WanlingLotusLakeSanctuary,
        _ => ArenaStageTheme::TianjingCloudAltar,
    }
}

fn mk_v(pos: [f32; 3], n: [f32; 3], col: Vec3, mat: [f32; 4], flags: u32) -> GpuVertex {
    GpuVertex { pos, normal: n, color: [col.x, col.y, col.z], mat_params: mat, flags_and_bone: flags, ..GpuVertex::default() }
}

fn push_tapered_prism(
    v: &mut Vec<GpuVertex>, i: &mut Vec<u32>,
    cx: f32, cz: f32, y0: f32, y1: f32, r0: f32, r1: f32, sides: usize,
    col_lo: Vec3, col_hi: Vec3, emissive: f32, opacity: f32, shader: u32,
) {
    let sides = sides.max(3);
    for s in 0..sides {
        let a0 = (s as f32 / sides as f32) * TAU;
        let a1 = ((s + 1) as f32 / sides as f32) * TAU;
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        let nrm = Vec3::new((c0 + c1) * 0.5, 0.22, (s0 + s1) * 0.5).normalized();
        let n = [nrm.x, nrm.y, nrm.z];
        let mp = [0.65, 0.12, emissive, opacity];
        push_quad(
            v, i,
            mk_v([cx + c0 * r1, y1, cz + s0 * r1], n, col_hi, mp, shader),
            mk_v([cx + c1 * r1, y1, cz + s1 * r1], n, col_hi, mp, shader),
            mk_v([cx + c1 * r0, y0, cz + s1 * r0], n, col_lo, mp, shader),
            mk_v([cx + c0 * r0, y0, cz + s0 * r0], n, col_lo, mp, shader),
        );
    }
}

fn push_vertical_ribbon(
    v: &mut Vec<GpuVertex>, i: &mut Vec<u32>,
    p0: [f32; 3], p1: [f32; 3], height: f32, col_top: Vec3, col_bot: Vec3, emissive: f32, opacity: f32,
) {
    let dx = p1[0] - p0[0];
    let dz = p1[2] - p0[2];
    let n = Vec3::new(-dz, 0.25, dx).normalized();
    let nv = [n.x, n.y, n.z];
    let mp_t = [0.4, 0.0, emissive, opacity];
    let mp_b = [0.4, 0.0, emissive * 0.4, opacity * 0.25];
    push_quad(
        v, i,
        mk_v(p0, nv, col_top, mp_t, SHADER_STONE),
        mk_v(p1, nv, col_top, mp_t, SHADER_STONE),
        mk_v([p1[0], p1[1] - height, p1[2]], nv, col_bot, mp_b, SHADER_STONE),
        mk_v([p0[0], p0[1] - height, p0[2]], nv, col_bot, mp_b, SHADER_STONE),
    );
}

/// Append sculpted overhanging floating-island cliffs, satellite boulders, cloud waterfalls,
/// distant ink-wash peaks, 4 palace lanterns, war banners, and biome-signature landmarks.
pub(super) fn append_floating_island_stage(
    ov: &mut Vec<GpuVertex>, oi: &mut Vec<u32>,
    tv: &mut Vec<GpuVertex>, ti: &mut Vec<u32>,
    pal: &ArenaPalette,
    theme: ArenaStageTheme,
) {
    // 1. Overhanging tapered floating-island rock underside + 6 hovering satellite spirit boulders
    push_tapered_prism(
        ov, oi, 0.0, DAIS_CZ, -2.4, -0.18, 4.2, 8.6, 12,
        adjust_rgb(pal.rock, 0.58), pal.rock, 0.0, 1.0, SHADER_STONE,
    );
    let sat_rocks: &[(f32, f32, f32, f32)] = &[
        (-11.4, -3.6, 0.65, 1.35), (11.2, -3.2, 0.85, 1.25), (-10.6, 4.8, 0.35, 1.15),
        (10.8, 4.4, 0.55, 1.20), (-6.8, -7.8, 1.15, 1.55), (7.2, -7.6, 1.05, 1.45),
    ];
    for &(rx, rz, ry, sc) in sat_rocks {
        push_tapered_prism(
            ov, oi, rx, rz, ry - sc * 1.1, ry + sc * 0.45, sc * 0.35, sc * 0.92, 6,
            adjust_rgb(pal.rock, 0.64), pal.rock_moss, 0.0, 1.0, SHADER_STONE,
        );
    }

    // 2. Distant layered Guofeng ink-wash immortal peaks along the north horizon arc
    let peak_tint = match theme {
        ArenaStageTheme::KunlunFrostPeakAltar => rgb(0xB4D8EE),
        ArenaStageTheme::ChiyanVolcanoMagmaArray => rgb(0x523134),
        ArenaStageTheme::QingqiuBlossomSwordCourt => rgb(0x768F98),
        ArenaStageTheme::WanlingLotusLakeSanctuary => rgb(0x4E868C),
        ArenaStageTheme::TianjingCloudAltar => rgb(0x6C88A4),
    };
    let peaks: &[(f32, f32, f32, f32)] = &[
        (-18.0, -17.5, 5.4, 4.6), (-9.5, -19.2, 6.8, 5.2), (0.5, -20.5, 7.2, 5.8),
        (10.2, -18.8, 6.2, 4.9), (18.4, -17.0, 5.0, 4.4),
    ];
    for &(px, pz, h, rad) in peaks {
        push_tapered_prism(
            ov, oi, px, pz, -1.6, h, rad, rad * 0.14, 5,
            adjust_rgb(peak_tint, 0.58), mix_rgb(peak_tint, pal.mist, 0.42), 0.0, 1.0, SHADER_STONE,
        );
    }

    // 3. Cascading cloud-sea waterfall ribbons spilling off the floating sanctuary rim
    let cascade_col = if pal.is_lava { rgb(0xFF6B2B) } else { pal.mist };
    let cascade_em = if pal.is_lava { 0.55 } else { 0.12 };
    for &(ax0, ax1) in &[(-0.42f32, -0.18f32), (0.18, 0.42), (2.72, 2.96)] {
        let p0 = [ax0.cos() * (DAIS_RX + 0.45), -0.12, DAIS_CZ + ax0.sin() * (DAIS_RZ + 0.35)];
        let p1 = [ax1.cos() * (DAIS_RX + 0.45), -0.12, DAIS_CZ + ax1.sin() * (DAIS_RZ + 0.35)];
        push_vertical_ribbon(tv, ti, p0, p1, 3.2, cascade_col, pal.valley, cascade_em, 0.46);
    }

    // 4. Four corner carved Palace Lanterns (`红玉宫灯`) & fluttering sect war banners
    let lantern_glow = match theme {
        ArenaStageTheme::KunlunFrostPeakAltar => rgb(0x7CEBFF),
        ArenaStageTheme::ChiyanVolcanoMagmaArray => rgb(0xFF7A2E),
        ArenaStageTheme::WanlingLotusLakeSanctuary => rgb(0x62F0B4),
        ArenaStageTheme::QingqiuBlossomSwordCourt => rgb(0xFFB482),
        ArenaStageTheme::TianjingCloudAltar => rgb(0xFFAA48),
    };
    let banner_col = match theme {
        ArenaStageTheme::KunlunFrostPeakAltar => rgb(0x3B82C4),
        ArenaStageTheme::ChiyanVolcanoMagmaArray => rgb(0xB82820),
        ArenaStageTheme::WanlingLotusLakeSanctuary => rgb(0x289078),
        ArenaStageTheme::QingqiuBlossomSwordCourt => rgb(0xD46888),
        ArenaStageTheme::TianjingCloudAltar => rgb(0xB4302E),
    };
    let corners: &[(f32, f32)] = &[(-6.4, -3.5), (6.4, -3.5), (-6.4, 4.4), (6.4, 4.4)];
    for &(lx, lz) in corners {
        // Carved stone/bronze lantern post
        push_tapered_prism(ov, oi, lx, lz, 0.0, 2.35, 0.14, 0.09, 6, pal.rock, pal.marble, 0.0, 1.0, SHADER_STONE);
        // Glowing palace lantern core + gilt finial cap
        push_tapered_prism(ov, oi, lx, lz, 2.15, 2.62, 0.24, 0.24, 6, lantern_glow, mix_rgb(lantern_glow, rgb(0xFFF6DC), 0.45), 0.72, 1.0, SHADER_METAL);
        push_tapered_prism(ov, oi, lx, lz, 2.62, 2.86, 0.32, 0.06, 6, pal.gold, pal.gold, 0.12, 1.0, SHADER_METAL);
        // Fluttering silk war banner hanging beside north posts
        if lz < 0.0 {
            let bx = lx + if lx < 0.0 { -0.52 } else { 0.52 };
            push_tapered_prism(ov, oi, bx, lz - 0.15, 0.0, 3.1, 0.06, 0.04, 4, pal.gold, pal.gold, 0.08, 1.0, SHADER_METAL);
            push_vertical_ribbon(tv, ti, [bx, 2.95, lz - 0.15], [bx + 0.56, 2.86, lz - 0.12], 1.55, banner_col, pal.gold, 0.14, 0.86);
        }
    }

    // 5. Biome-signature sculptural framing around the floating sanctuary rim
    match theme {
        ArenaStageTheme::TianjingCloudAltar => {
            // White-jade cloud-arch pylons behind the north dais
            for &px in &[-3.8f32, 3.8] {
                push_tapered_prism(ov, oi, px, -5.8, -0.1, 3.8, 0.42, 0.28, 6, pal.marble, rgb(0xFFF8EC), 0.06, 1.0, SHADER_STONE);
                push_tapered_prism(ov, oi, px, -5.8, 3.8, 4.15, 0.52, 0.12, 6, pal.gold, pal.gold, 0.18, 1.0, SHADER_METAL);
            }
        }
        ArenaStageTheme::QingqiuBlossomSwordCourt => {
            // 4 Ancient colossal bronze-jade blades embedded around the courtyard rim + sakura mist
            for &(sx, sz, h) in &[(-8.8f32, -4.6f32, 4.2f32), (8.9, -4.4, 4.5), (-9.2, 2.2, 3.4), (9.0, 2.4, 3.6)] {
                push_tapered_prism(ov, oi, sx, sz, -0.3, h, 0.34, 0.08, 4, rgb(0x3B565E), pal.gold, 0.10, 1.0, SHADER_METAL);
                push_tapered_prism(ov, oi, sx, sz, h * 0.72, h * 0.78, 0.68, 0.62, 4, pal.gold, pal.gold, 0.18, 1.0, SHADER_METAL);
            }
            for &(bx, bz) in &[(-7.6f32, -5.8f32), (7.6, -5.6)] {
                push_tapered_prism(tv, ti, bx, bz, 1.4, 2.5, 1.25, 0.75, 7, rgb(0xF696B8), rgb(0xFFD6E6), 0.14, 0.58, SHADER_STONE);
            }
        }
        ArenaStageTheme::KunlunFrostPeakAltar => {
            // 6 Translucent-tipped Xuan-Ice glacial crystal spires ringing the precipice
            for k in 0..6 {
                let a = -0.3 + (k as f32 / 6.0) * TAU;
                let (cx, cz) = (a.cos() * 9.8, DAIS_CZ + a.sin() * 7.2);
                let h = 2.6 + (k % 3) as f32 * 0.85;
                push_tapered_prism(tv, ti, cx, cz, -0.4, h, 0.58, 0.06, 5, rgb(0x52A8D8), rgb(0xD8F4FF), 0.28, 0.76, SHADER_METAL);
            }
        }
        ArenaStageTheme::ChiyanVolcanoMagmaArray => {
            // 6 Jagged obsidian basalt monoliths with glowing molten-lava core fissures
            for k in 0..6 {
                let a = 0.25 + (k as f32 / 6.0) * TAU;
                let (cx, cz) = (a.cos() * 9.6, DAIS_CZ + a.sin() * 7.1);
                let h = 2.8 + (k % 2) as f32 * 1.1;
                push_tapered_prism(ov, oi, cx, cz, -0.5, h, 0.72, 0.22, 5, rgb(0x281B1E), rgb(0x4C2A24), 0.05, 1.0, SHADER_STONE);
                push_tapered_prism(ov, oi, cx, cz, 0.2, h * 0.65, 0.22, 0.08, 4, rgb(0xFF5418), rgb(0xFFB438), 0.85, 1.0, SHADER_METAL);
            }
        }
        ArenaStageTheme::WanlingLotusLakeSanctuary => {
            // 8 Oversized sculpted celadon-jade lotus petals cradling the floating sanctuary rim
            for k in 0..8 {
                let a = (k as f32 / 8.0) * TAU;
                let (cx, cz) = (a.cos() * (DAIS_RX + 0.85), DAIS_CZ + a.sin() * (DAIS_RZ + 0.75));
                push_tapered_prism(tv, ti, cx, cz, -0.6, 1.35, 1.18, 0.42, 5, rgb(0x2A8A76), rgb(0x9EF4D8), 0.22, 0.62, SHADER_STONE);
            }
        }
    }
}

/// Emit 4 biome-accurate dynamic local point lights at the 4 corner palace lanterns/beacons
/// of the floating battle sanctuary (plugs directly into `rendering/lighting.rs` 24-slot pool!).
pub fn battle_arena_stage_lights(map_id: &str) -> Vec<ScenePointLight> {
    let theme = arena_stage_theme_for_map(map_id);
    let (color, intensity, kind) = match theme {
        ArenaStageTheme::TianjingCloudAltar => ([1.0, 0.72, 0.36], 1.25, PointLightKind::Lantern),
        ArenaStageTheme::QingqiuBlossomSwordCourt => ([1.0, 0.78, 0.56], 1.18, PointLightKind::Lantern),
        ArenaStageTheme::KunlunFrostPeakAltar => ([0.45, 0.86, 1.0], 1.15, PointLightKind::SpiritWell),
        ArenaStageTheme::ChiyanVolcanoMagmaArray => ([1.0, 0.42, 0.16], 1.40, PointLightKind::Furnace),
        ArenaStageTheme::WanlingLotusLakeSanctuary => ([0.34, 0.94, 0.72], 1.20, PointLightKind::SpiritWell),
    };
    [(-6.4f32, -3.5f32), (6.4, -3.5), (-6.4, 4.4), (6.4, 4.4)]
        .into_iter()
        .map(|(x, z)| ScenePointLight::new([x, 2.45, z], color, intensity, 6.2, kind))
        .collect()
}
