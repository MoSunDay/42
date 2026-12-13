//! School palettes and sculpted gilded Guofeng frames (plaque & passive medallion).

use std::f32::consts::TAU;

use crate::core::math3d::Vec3;

use super::sdf::{over, rgb, sd_box, sd_circle, sd_diamond, smoothstep};

#[derive(Clone, Copy)]
pub(super) struct SchoolPalette {
    pub bg_top: Vec3,
    pub bg_bot: Vec3,
    pub aura: Vec3,
    pub primary: Vec3,
    pub secondary: Vec3,
    pub accent: Vec3,
    pub rim_outer: Vec3,
    pub rim_inner: Vec3,
}

#[derive(Clone, Copy)]
pub(super) struct MotifColors {
    pub gold: Vec3,
    pub cream: Vec3,
    pub crimson: Vec3,
    pub ice: Vec3,
    pub violet: Vec3,
    pub jade: Vec3,
    pub flame: Vec3,
}

#[inline]
pub(super) fn motif_colors() -> MotifColors {
    MotifColors {
        gold: rgb(252, 212, 108),
        cream: rgb(255, 249, 224),
        crimson: rgb(244, 72, 86),
        ice: rgb(146, 236, 255),
        violet: rgb(192, 112, 255),
        jade: rgb(78, 242, 198),
        flame: rgb(255, 118, 42),
    }
}

#[inline]
pub(super) fn school_palette(id: &str) -> SchoolPalette {
    if id.contains("lingxu") {
        // 灵虚宫：深靛紫 + 玉金符纹 + 幽蓝灵光
        SchoolPalette {
            bg_top: rgb(32, 22, 66),
            bg_bot: rgb(11, 12, 28),
            aura: rgb(138, 92, 246),
            primary: rgb(196, 165, 255),
            secondary: rgb(245, 200, 102),
            accent: rgb(96, 210, 255),
            rim_outer: rgb(146, 112, 218),
            rim_inner: rgb(252, 226, 152),
        }
    } else if id.contains("tianjian") {
        // 天剑阁：寒霜玄青 + 鎏金剑芒 + 雪银锋刃
        SchoolPalette {
            bg_top: rgb(16, 40, 68),
            bg_bot: rgb(8, 16, 30),
            aura: rgb(56, 189, 248),
            primary: rgb(208, 244, 255),
            secondary: rgb(246, 198, 92),
            accent: rgb(62, 218, 255),
            rim_outer: rgb(104, 182, 226),
            rim_inner: rgb(255, 236, 174),
        }
    } else if id.contains("xuanlei") {
        // 玄雷殿：霄紫雷穹 + 业火赤金 + 炽白电弧
        SchoolPalette {
            bg_top: rgb(46, 18, 58),
            bg_bot: rgb(16, 9, 24),
            aura: rgb(192, 74, 248),
            primary: rgb(232, 168, 255),
            secondary: rgb(255, 134, 54),
            accent: rgb(255, 230, 132),
            rim_outer: rgb(186, 104, 216),
            rim_inner: rgb(255, 196, 102),
        }
    } else {
        // 济世谷：青瓷翠玉 + 慈光暖金 + 碧澜清波
        SchoolPalette {
            bg_top: rgb(14, 52, 48),
            bg_bot: rgb(7, 20, 22),
            aura: rgb(45, 212, 191),
            primary: rgb(168, 252, 224),
            secondary: rgb(248, 214, 114),
            accent: rgb(94, 234, 212),
            rim_outer: rgb(86, 198, 168),
            rim_inner: rgb(252, 234, 164),
        }
    }
}

pub(super) fn apply_skill_plaque_frame(
    x: f32,
    y: f32,
    aa: f32,
    pal: &SchoolPalette,
    mut col: Vec3,
) -> (Vec3, f32) {
    let outer_d = sd_box(x, y, 0.97, 0.97, 0.15);
    let alpha = smoothstep(aa, -aa, outer_d);
    if alpha <= 0.001 {
        return (Vec3::ZERO, 0.0);
    }

    // Dark recessed inner bevel groove
    let groove_d = (sd_box(x, y, 0.865, 0.865, 0.09)).abs() - 0.018;
    col = over(col, rgb(8, 11, 20), smoothstep(aa, -aa, groove_d) * 0.82);

    // Metallic gilded rim with directional sheen
    let rim_d = (sd_box(x, y, 0.925, 0.925, 0.125)).abs() - 0.036;
    let rim_cov = smoothstep(aa, -aa, rim_d);
    let sheen = ((x * 0.65 - y * 0.75) * 0.5 + 0.5).clamp(0.0, 1.0);
    let rim_col = pal.rim_outer.lerp(pal.rim_inner, sheen.powf(0.85));
    col = over(col, rim_col, rim_cov);

    // Crisp hairline gold inner highlight
    let hair_d = (sd_box(x, y, 0.89, 0.89, 0.105)).abs() - 0.008;
    col = over(col, pal.rim_inner, smoothstep(aa, -aa, hair_d) * 0.78);

    // 4 Corner diamond filigree studs
    for &(cx, cy) in &[(-0.80, -0.80), (0.80, -0.80), (-0.80, 0.80), (0.80, 0.80)] {
        let stud = sd_diamond(x - cx, y - cy, 0.075, 0.075);
        col = over(col, pal.rim_inner, smoothstep(aa, -aa, stud) * 0.92);
    }

    (col, alpha)
}

pub(super) fn apply_passive_medallion_frame(
    x: f32,
    y: f32,
    r: f32,
    ang: f32,
    aa: f32,
    pal: &SchoolPalette,
    mut col: Vec3,
) -> (Vec3, f32) {
    let outer_d = r - 0.96;
    let alpha = smoothstep(aa, -aa, outer_d);
    if alpha <= 0.001 {
        return (Vec3::ZERO, 0.0);
    }
    let groove_d = (r - 0.84).abs() - 0.02;
    col = over(col, rgb(8, 11, 20), smoothstep(aa, -aa, groove_d) * 0.85);

    let rim_d = (r - 0.905).abs() - 0.045;
    let sheen = ((x * 0.6 - y * 0.8) * 0.5 + 0.5).clamp(0.0, 1.0);
    let rim_col = pal.rim_outer.lerp(pal.rim_inner, sheen);
    col = over(col, rim_col, smoothstep(aa, -aa, rim_d));

    // 8 radiant crown beads around medallion
    let bead_ang = (ang / (TAU / 8.0)).round() * (TAU / 8.0);
    let bx = bead_ang.cos() * 0.905;
    let by = bead_ang.sin() * 0.905;
    let bead = sd_circle(x - bx, y - by, 0.048);
    col = over(col, rgb(255, 248, 214), smoothstep(aa, -aa, bead));

    (col, alpha)
}
