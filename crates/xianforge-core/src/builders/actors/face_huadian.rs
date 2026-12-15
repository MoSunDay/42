//! 8 Curated Guofeng Forehead Huadian Ornaments (`花钿 / 朱砂痣 / 剑印 / 雷纹`)
//! and pure SDF drawing primitives shared by `face_canvas.rs`.

use crate::core::math3d::Vec3;
use crate::core::palette::mix_rgb;

/// 8 curated Guofeng forehead Huadian ornaments (`花钿`) + bare forehead (`None`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum HuadianStyle {
    #[default]
    None = 0,
    CinnabarDot = 1,
    PlumBlossom = 2,
    CrimsonLotus = 3,
    CrescentMoon = 4,
    PhoenixFlame = 5,
    JadeSwordMark = 6,
    ThunderSeal = 7,
    GoldenCloud = 8,
}

impl HuadianStyle {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::CinnabarDot,
            2 => Self::PlumBlossom,
            3 => Self::CrimsonLotus,
            4 => Self::CrescentMoon,
            5 => Self::PhoenixFlame,
            6 => Self::JadeSwordMark,
            7 => Self::ThunderSeal,
            8 => Self::GoldenCloud,
            _ => Self::None,
        }
    }

    pub fn is_emissive_seal(self) -> bool {
        matches!(self, Self::JadeSwordMark | Self::ThunderSeal | Self::GoldenCloud)
    }
}

#[inline]
pub(super) fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0).max(1e-5)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
pub(super) fn over(dst: Vec3, src: Vec3, a: f32) -> Vec3 {
    mix_rgb(dst, src, a.clamp(0.0, 1.0))
}

#[inline]
pub(super) fn dist_seg(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let vx = bx - ax;
    let vy = by - ay;
    let wx = px - ax;
    let wy = py - ay;
    let t = ((wx * vx + wy * vy) / (vx * vx + vy * vy).max(1e-6)).clamp(0.0, 1.0);
    (px - (ax + vx * t)).hypot(py - (ay + vy * t))
}

/// Evaluate one of 8 Guofeng forehead Huadian ornaments (`花钿/额印`) at normalized forehead coords `(hx, hy)`.
/// Returns `(rgb_color, alpha_mask, emissive_weight)`.
pub(super) fn eval_huadian(hx: f32, hy: f32, style: HuadianStyle) -> (Vec3, f32, f32) {
    let vermilion = Vec3::new(0.88, 0.18, 0.20);
    let gold = Vec3::new(0.95, 0.78, 0.34);
    let jade_cyan = Vec3::new(0.32, 0.94, 0.88);
    let thunder_violet = Vec3::new(0.72, 0.44, 1.0);
    let r = hx.hypot(hy);

    match style {
        HuadianStyle::None => (Vec3::ZERO, 0.0, 0.0),
        HuadianStyle::CinnabarDot => {
            let m = 1.0 - smoothstep(0.012, 0.019, r);
            (vermilion, m * 0.92, 0.0)
        }
        HuadianStyle::PlumBlossom => {
            let ang = hy.atan2(hx);
            let pr = 0.022 + 0.011 * (ang * 5.0).cos();
            let petal = 1.0 - smoothstep(pr - 0.004, pr + 0.004, r);
            let core = 1.0 - smoothstep(0.006, 0.010, r);
            (mix_rgb(vermilion, gold, core), petal * 0.90, 0.0)
        }
        HuadianStyle::CrimsonLotus => {
            let c0 = 1.0 - smoothstep(0.013, 0.019, (hx * 1.65).hypot(hy * 0.82));
            let c1 = 1.0 - smoothstep(0.011, 0.016, ((hx.abs() - 0.018) * 1.4).hypot((hy - 0.005) * 1.1));
            let core = 1.0 - smoothstep(0.005, 0.009, hx.hypot(hy - 0.006));
            (mix_rgb(vermilion, gold, core * 0.85), (c0 + c1).min(1.0) * 0.92, 0.0)
        }
        HuadianStyle::CrescentMoon => {
            let outer = 1.0 - smoothstep(0.022, 0.028, r);
            let cut = 1.0 - smoothstep(0.018, 0.024, hx.hypot(hy + 0.009));
            let dot = 1.0 - smoothstep(0.005, 0.009, hx.hypot(hy + 0.004));
            let m = ((outer - cut).max(0.0) + dot).min(1.0);
            (mix_rgb(gold, vermilion, dot * 0.6), m * 0.92, 0.15)
        }
        HuadianStyle::PhoenixFlame => {
            let flame = 1.0 - smoothstep(0.012, 0.018, (hx * 1.7 + (hy * 24.0).sin() * 0.003).hypot((hy + 0.004) * 0.65));
            let wings = 1.0 - smoothstep(0.007, 0.012, (hx.abs() - 0.020).hypot((hy + 0.008) * 1.5));
            (mix_rgb(vermilion, gold, smoothstep(0.02, -0.02, hy) * 0.5), (flame + wings).min(1.0) * 0.92, 0.20)
        }
        HuadianStyle::JadeSwordMark => {
            let blade = 1.0 - smoothstep(0.004, 0.008, hx.abs() + hy.abs() * 0.14);
            let guard = 1.0 - smoothstep(0.004, 0.008, (hy - 0.014).abs());
            let m_b = blade * (1.0 - smoothstep(0.024, 0.032, hy.abs()));
            let m_g = guard * (1.0 - smoothstep(0.012, 0.018, hx.abs()));
            (jade_cyan, (m_b + m_g).min(1.0) * 0.94, 0.72)
        }
        HuadianStyle::ThunderSeal => {
            let d1 = dist_seg(hx, hy, 0.008, -0.026, -0.009, 0.0);
            let d2 = dist_seg(hx, hy, -0.009, 0.0, 0.009, 0.002);
            let d3 = dist_seg(hx, hy, 0.009, 0.002, -0.006, 0.026);
            let m = 1.0 - smoothstep(0.004, 0.008, d1.min(d2).min(d3));
            (thunder_violet, m * 0.94, 0.76)
        }
        HuadianStyle::GoldenCloud => {
            let l0 = 1.0 - smoothstep(0.010, 0.015, hx.hypot(hy + 0.002));
            let l1 = 1.0 - smoothstep(0.008, 0.013, (hx.abs() - 0.016).hypot(hy - 0.004));
            (gold, (l0 + l1).min(1.0) * 0.92, 0.55)
        }
    }
}
