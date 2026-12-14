//! 256x256 Declarative Gongbi-Anime Face UV Canvas Rasterizer (`工笔国风动漫五官贴图引擎`).
//!
//! Pure functional layered vector-to-RGBA rasterizer producing crisp, expressive Xianxia faces
//! in < 4 ms (Release) with zero external PNGs:
//! - Porcelain Guofeng skin gradient + soft airbrushed cheek blush
//! - Layered Gongbi eyes: upper lash arch, double-eyelid crease, sclera shadow, jewel-gradient iris,
//!   pupil, primary crescent + secondary star catchlights, lower-lid soft rim
//! - Calligraphic sword-brows / willow-brows modulated by tilt & expression
//! - Delicate nose bridge highlight, hydrated glossy cupid's-bow lips
//! - 8 curated Guofeng Huadian forehead ornaments (`花钿/朱砂痣/剑印/雷纹`)

use std::collections::BTreeMap;

use crate::core::data::Value;
use crate::core::math3d::Vec3;
use crate::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};

use super::appearance_custom::lip_color_for_index;

/// Supported real-time facial micro-expressions rendered on the 256x256 Gongbi canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FaceExpressionKind {
    #[default]
    Normal,
    Blink,
    Smile,
    Chant,
    Fierce,
    Wince,
    Ko,
}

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

/// Pure declarative specification driving `rasterize_gongbi_face_rgba`.
#[derive(Debug, Clone)]
pub struct FaceCanvasSpec {
    pub skin_rgb: Vec3,
    pub eye_rgb: Vec3,
    pub hair_rgb: Vec3,
    pub blush_rgb: Vec3,
    pub lip_rgb: Vec3,
    pub eye_style: String,
    pub brow_style: String,
    pub mouth_style: String,
    pub eye_scale: f32,
    pub eye_spacing: f32,
    pub brow_tilt: f32,
    pub huadian: HuadianStyle,
    pub expression: FaceExpressionKind,
    pub is_female: bool,
}

impl FaceCanvasSpec {
    pub fn from_blueprint(
        palette: &BTreeMap<String, String>,
        appearance: &Value,
        expression: FaceExpressionKind,
    ) -> Self {
        let g = |k: &str, d: &str| hex_to_rgb(palette.get(k).map(|s| s.as_str()).unwrap_or(d));
        let mouth_style = appearance.get_str("mouth_style", "smile").to_lowercase();
        let lip_idx = appearance.get_i64("lip_hue_idx", 0).clamp(0, 4) as u8;
        let huadian_idx = appearance.get_i64("huadian_style", 0).clamp(0, 8) as u8;
        Self {
            skin_rgb: g("skin", "#FCE0CA"),
            eye_rgb: g("eye", "#2B568A"),
            hair_rgb: g("hair", "#262130"),
            blush_rgb: g("blush", "#F29BB2"),
            lip_rgb: lip_color_for_index(lip_idx, &mouth_style),
            eye_style: appearance.get_str("eye_style", "heroic").to_lowercase(),
            brow_style: appearance.get_str("brow_style", "heroic").to_lowercase(),
            mouth_style,
            eye_scale: (appearance.get_f32("eye_scale_pct", 100.0).clamp(82.0, 122.0)) / 100.0,
            eye_spacing: (appearance.get_f32("eye_spacing_pct", 100.0).clamp(85.0, 115.0)) / 100.0,
            brow_tilt: (appearance.get_f32("brow_tilt_pct", 100.0).clamp(70.0, 130.0)) / 100.0,
            huadian: HuadianStyle::from_u8(huadian_idx),
            expression,
            is_female: appearance.get_str("gender", "male").eq_ignore_ascii_case("female"),
        }
    }
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0).max(1e-5)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn over(dst: Vec3, src: Vec3, a: f32) -> Vec3 {
    mix_rgb(dst, src, a.clamp(0.0, 1.0))
}

#[inline]
fn dist_seg(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let vx = bx - ax;
    let vy = by - ay;
    let wx = px - ax;
    let wy = py - ay;
    let t = ((wx * vx + wy * vy) / (vx * vx + vy * vy).max(1e-6)).clamp(0.0, 1.0);
    (px - (ax + vx * t)).hypot(py - (ay + vy * t))
}

/// Evaluate one Gongbi-anime eye pixel in symmetric local eye coordinates (`lx > 0` toward temple).
#[allow(clippy::too_many_arguments)]
fn eval_gongbi_eye(
    mut col: Vec3,
    lx: f32,
    ly: f32,
    w: f32,
    h: f32,
    spec: &FaceCanvasSpec,
    lash_col: Vec3,
    gloss_out: &mut f32,
) -> Vec3 {
    let nx = lx / w.max(1e-4);
    let ny = ly / h.max(1e-4);

    // Closed / smiling / wincing calligraphy lashes
    match spec.expression {
        FaceExpressionKind::Blink | FaceExpressionKind::Ko => {
            let curve_y = 0.20 + 0.34 * nx * nx;
            let d = (ny - curve_y).abs() * h;
            let m = (1.0 - smoothstep(0.004, 0.009, d)) * (1.0 - smoothstep(0.85, 1.08, nx.abs()));
            return over(col, lash_col, m * 0.94);
        }
        FaceExpressionKind::Smile => {
            let curve_y = -0.18 + 0.42 * nx * nx;
            let d = (ny - curve_y).abs() * h;
            let m = (1.0 - smoothstep(0.004, 0.009, d)) * (1.0 - smoothstep(0.84, 1.06, nx.abs()));
            return over(col, lash_col, m * 0.95);
        }
        FaceExpressionKind::Wince => {
            let d1 = dist_seg(nx, ny, -0.78, -0.34, 0.55, 0.02);
            let d2 = dist_seg(nx, ny, -0.78, 0.34, 0.55, 0.02);
            let m = 1.0 - smoothstep(0.09, 0.19, d1.min(d2));
            return over(col, lash_col, m * 0.95);
        }
        _ => {}
    }

    // Open Gongbi anime eye (Normal / Fierce / Chant)
    let arch_h = if spec.expression == FaceExpressionKind::Fierce { 0.78 } else { 1.0 };
    let wing_lift = if spec.eye_style == "sharp" { -0.22 * nx.max(0.0) } else if spec.eye_style == "gentle" { 0.14 * nx.max(0.0) } else { -0.10 * nx.max(0.0) };
    let upper_y = (-0.86 * arch_h) * (1.0 - (nx * 0.92).powi(2)).max(0.0).sqrt() + wing_lift;
    let lower_y = 0.74 * (1.0 - (nx * 0.96).powi(2)).max(0.0).sqrt();

    // 1. Delicate double-eyelid crease line (`双眼皮褶线`)
    let crease_y = upper_y - 0.36;
    let d_crease = (ny - crease_y).abs() * h;
    let m_crease = (1.0 - smoothstep(0.002, 0.006, d_crease)) * (1.0 - smoothstep(0.62, 0.95, nx.abs()));
    col = over(col, mix_rgb(spec.skin_rgb, Vec3::new(0.45, 0.26, 0.25), 0.50), m_crease * 0.65);

    // 2. Clean warm sclera + upper eyelid soft ambient shadow
    let in_x = nx.abs() <= 1.02;
    let inside = if in_x {
        let top_m = smoothstep(upper_y - 0.08, upper_y + 0.08, ny);
        let bot_m = 1.0 - smoothstep(lower_y - 0.10, lower_y + 0.08, ny);
        top_m * bot_m
    } else {
        0.0
    };
    if inside > 0.01 {
        let lid_sh = smoothstep(upper_y + 0.50, upper_y + 0.04, ny);
        let sclera = mix_rgb(Vec3::new(0.99, 0.985, 0.99), Vec3::new(0.76, 0.78, 0.88), lid_sh * 0.45);
        col = over(col, sclera, inside);

        // 3. Jewel-gradient iris (`宝石渐变虹膜`, dark top -> vivid mid -> translucent lower reflection arc)
        let ix = nx * 1.48;
        let iy = (ny - 0.02) * 1.18;
        let ir = ix.hypot(iy);
        let m_iris = (1.0 - smoothstep(0.68, 0.78, ir)) * inside;
        if m_iris > 0.01 {
            let v_grad = ((iy + 0.70) / 1.40).clamp(0.0, 1.0);
            let iris_top = adjust_rgb(spec.eye_rgb, 0.32);
            let iris_mid = spec.eye_rgb;
            let iris_bot = mix_rgb(spec.eye_rgb, Vec3::new(0.92, 0.99, 1.0), 0.58);
            let mut iris_c = if v_grad < 0.48 {
                mix_rgb(iris_top, iris_mid, v_grad / 0.48)
            } else {
                mix_rgb(iris_mid, iris_bot, (v_grad - 0.48) / 0.52)
            };
            // Dark jewel limbal ring around iris edge
            let ring = smoothstep(0.56, 0.72, ir);
            iris_c = mix_rgb(iris_c, adjust_rgb(spec.eye_rgb, 0.22), ring * 0.65);
            // Crisp pupil
            let pupil = 1.0 - smoothstep(0.24, 0.32, ir);
            iris_c = mix_rgb(iris_c, Vec3::new(0.06, 0.05, 0.10), pupil * 0.94);
            // Lower luminous gemstone crescent
            let cres = (1.0 - smoothstep(0.18, 0.36, (ix * 0.85).hypot((iy - 0.32) * 1.35))) * (1.0 - pupil);
            iris_c = mix_rgb(iris_c, Vec3::new(0.96, 1.0, 1.0), cres * 0.48);
            col = over(col, iris_c, m_iris);
            *gloss_out = (*gloss_out).max(m_iris * 0.92);
        }

        // 4. Dual Catchlights (`主月牙 + 辅星点高光`)
        let hi1 = 1.0 - smoothstep(0.12, 0.20, (ix + 0.26).hypot(iy + 0.26));
        let hi2 = 1.0 - smoothstep(0.06, 0.12, (ix - 0.26).hypot(iy - 0.22));
        col = over(col, Vec3::new(1.0, 1.0, 1.0), (hi1 * 0.96 + hi2 * 0.78) * inside);
    }

    // 5. Winged Deep-Indigo Upper Eyelash Arch (`深黛微挑上眼线`) + delicate lower lash line
    let thick = if spec.is_female { 0.0115 } else { 0.010 };
    let d_up = (ny - upper_y).abs() * h;
    let m_up = (1.0 - smoothstep(thick * 0.45, thick, d_up)) * (1.0 - smoothstep(0.88, 1.12, nx.abs()));
    col = over(col, lash_col, m_up * 0.96);

    let d_lo = (ny - lower_y).abs() * h;
    let m_lo = (1.0 - smoothstep(0.002, 0.0055, d_lo)) * (1.0 - smoothstep(0.68, 0.96, nx.abs()));
    col = over(col, mix_rgb(lash_col, spec.skin_rgb, 0.45), m_lo * 0.55);

    col
}

/// Evaluate one of 8 Guofeng forehead Huadian ornaments (`花钿/额印`) at normalized forehead coords `(hx, hy)`.
fn eval_huadian(hx: f32, hy: f32, style: HuadianStyle) -> (Vec3, f32, f32) {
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
            let blade = 1.0 - smoothstep(0.004, 0.008, hx.abs() + (hy.abs() * 0.14)) * 1.0;
            let guard = 1.0 - smoothstep(0.004, 0.008, (hy - 0.014).abs()) * 1.0;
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

/// Pure function: rasterize all 4 PBR channels (`albedo`, `normal`, `orm`, `emissive`)
/// of a high-resolution Gongbi-Anime Face UV texture (recommended `256 x 256`).
pub fn build_face_canvas_pbr(
    spec: &FaceCanvasSpec,
    size: u32,
) -> (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>) {
    let s = size.max(32);
    let total = (s * s * 4) as usize;
    let mut albedo = vec![255u8; total];
    let mut normal = vec![0u8; total];
    let mut orm = vec![0u8; total];
    let mut emissive = vec![0u8; total];

    let lash_col = Vec3::new(0.10, 0.08, 0.15);
    let brow_col = if spec.brow_style == "elder" {
        Vec3::new(0.68, 0.72, 0.80)
    } else {
        adjust_rgb(spec.hair_rgb, 0.82)
    };
    let eye_half_sep = 0.148 * spec.eye_spacing;
    let eye_cy = 0.485f32;
    let (ew_base, eh_base) = match spec.eye_style.as_str() {
        "cute" | "bright" => (0.092, 0.068),
        "sharp" => (0.090, 0.048),
        "gentle" => (0.088, 0.058),
        _ => (0.088, 0.055),
    };
    let ew = ew_base * spec.eye_scale;
    let eh = eh_base * spec.eye_scale;
    let brow_cy = eye_cy - eh * 1.48 - 0.022;
    let brow_slope = match spec.brow_style.as_str() {
        "willow" => 0.014,
        "gentle" => 0.022,
        _ => -0.024, // heroic sword-brow lifts cleanly at temple
    } * spec.brow_tilt
        + match spec.expression {
            FaceExpressionKind::Fierce => -0.028,
            FaceExpressionKind::Wince => 0.026,
            _ => 0.0,
        };

    let inv = 1.0 / (s - 1).max(1) as f32;
    for py in 0..s {
        let v = py as f32 * inv;
        for px in 0..s {
            let u = px as f32 * inv;
            let sx = (u - 0.5).abs();
            let mut gloss = 0.0f32;
            let mut emi_c = Vec3::ZERO;
            let mut emi_a = 0.0f32;

            // Layer 0: Porcelain Guofeng skin with warm subtle center glow
            let center_r = ((u - 0.5) * 1.4).hypot((v - 0.52) * 1.15);
            let mut col = mix_rgb(spec.skin_rgb, adjust_rgb(spec.skin_rgb, 0.94), smoothstep(0.32, 0.85, center_r));

            // Layer 1: Soft airbrushed cheek blush (`柔雾腮红`)
            let blush_d = ((sx - 0.205) / 0.115).hypot((v - 0.605) / 0.065);
            let blush_m = (-blush_d * blush_d * 1.65).exp() * if spec.is_female { 0.42 } else { 0.24 };
            col = over(col, spec.blush_rgb, blush_m);

            // Layer 2: Symmetric Gongbi-Anime Eyes
            let lx = sx - eye_half_sep;
            let ly = v - eye_cy;
            if lx.abs() < ew * 1.35 && ly.abs() < eh * 1.85 {
                col = eval_gongbi_eye(col, lx, ly, ew, eh, spec, lash_col, &mut gloss);
            }

            // Layer 3: Calligraphic Eyebrows (`剑眉 / 柳叶眉`)
            let bx = sx - eye_half_sep;
            if bx.abs() < ew * 1.25 && (v - brow_cy).abs() < 0.055 {
                let bt = (bx / (ew * 1.05)).clamp(-1.0, 1.0);
                let arch = -0.011 * (1.0 - bt * bt);
                let by_curve = brow_cy + arch + brow_slope * bt;
                let thickness = (if spec.brow_style == "willow" { 0.0085 } else { 0.0115 }) * (1.0 - 0.45 * bt.abs());
                let m_brow = (1.0 - smoothstep(thickness * 0.45, thickness, (v - by_curve).abs()))
                    * (1.0 - smoothstep(0.86, 1.04, bt.abs()));
                col = over(col, brow_col, m_brow * 0.90);
            }

            // Layer 4: Delicate Anime Nose Bridge Glint & Soft Under-Tip Shadow
            let nose_hi = 1.0 - smoothstep(0.006, 0.016, (sx * 1.6).hypot((v - 0.565) * 0.65));
            col = over(col, mix_rgb(spec.skin_rgb, Vec3::ONE, 0.45), nose_hi * 0.35);
            let nose_sh = 1.0 - smoothstep(0.006, 0.015, ((u - 0.506) * 1.2).hypot((v - 0.618) * 1.8));
            col = over(col, adjust_rgb(spec.skin_rgb, 0.78), nose_sh * 0.42);

            // Layer 5: Hydrated Glossy Cupid's-Bow Lips (`水润点绛唇`)
            let mouth_y = 0.725f32;
            let mw = if matches!(spec.expression, FaceExpressionKind::Fierce | FaceExpressionKind::Chant) { 0.068 } else { 0.064 };
            let mh = match spec.expression {
                FaceExpressionKind::Fierce => 0.028,
                FaceExpressionKind::Chant => 0.022,
                _ => if spec.is_female { 0.018 } else { 0.015 },
            };
            if sx < mw * 1.25 && (v - mouth_y).abs() < mh * 1.8 {
                let mx = sx / mw;
                let smile_lift = match (spec.expression, spec.mouth_style.as_str()) {
                    (FaceExpressionKind::Smile, _) => -0.010 * mx * mx,
                    (FaceExpressionKind::Wince, _) => 0.008 * mx * mx,
                    (_, "smile") => -0.005 * mx * mx,
                    _ => 0.0,
                };
                let cupid = 0.003 * (1.0 - (mx * 3.0).min(1.0));
                let dy = v - (mouth_y + smile_lift);
                let lip_r = mx.hypot((dy - cupid) / mh.max(1e-4));
                let m_lip = 1.0 - smoothstep(0.74, 1.02, lip_r);
                if m_lip > 0.01 {
                    let is_open = matches!(spec.expression, FaceExpressionKind::Fierce | FaceExpressionKind::Chant);
                    let lip_c = if is_open && lip_r < 0.65 {
                        Vec3::new(0.42, 0.14, 0.18)
                    } else {
                        mix_rgb(spec.lip_rgb, adjust_rgb(spec.lip_rgb, 1.22), smoothstep(0.0, mh, dy) * 0.5)
                    };
                    col = over(col, lip_c, m_lip * 0.90);
                    // Wet glossy lower-lip specular glint
                    let wet = (1.0 - smoothstep(0.15, 0.42, (mx * 1.2).hypot((dy - mh * 0.35) / (mh * 0.55)))) * m_lip;
                    col = over(col, Vec3::new(1.0, 0.95, 0.96), wet * 0.42);
                    gloss = gloss.max(m_lip * 0.72);
                }
            }

            // Layer 6: 8 Guofeng Forehead Huadian Ornaments (`花钿/额印`)
            if spec.huadian != HuadianStyle::None {
                let (hc, hm, hemi) = eval_huadian(u - 0.5, v - 0.255, spec.huadian);
                if hm > 0.01 {
                    col = over(col, hc, hm);
                    if hemi > 0.01 {
                        emi_c = hc;
                        emi_a = hm * hemi;
                    }
                }
            }

            let idx = ((py * s + px) * 4) as usize;
            albedo[idx] = (col.x.clamp(0.0, 1.0) * 255.0).round() as u8;
            albedo[idx + 1] = (col.y.clamp(0.0, 1.0) * 255.0).round() as u8;
            albedo[idx + 2] = (col.z.clamp(0.0, 1.0) * 255.0).round() as u8;
            albedo[idx + 3] = 255;

            normal[idx] = 128;
            normal[idx + 1] = 128;
            normal[idx + 2] = 255;
            normal[idx + 3] = 255;

            orm[idx] = 248; // smooth anime face AO
            orm[idx + 1] = ((1.0 - gloss * 0.72) * 210.0).round().clamp(36.0, 220.0) as u8;
            orm[idx + 2] = if spec.huadian == HuadianStyle::GoldenCloud && emi_a > 0.1 { 180 } else { 0 };
            orm[idx + 3] = 255;

            emissive[idx] = (emi_c.x.clamp(0.0, 1.0) * 255.0).round() as u8;
            emissive[idx + 1] = (emi_c.y.clamp(0.0, 1.0) * 255.0).round() as u8;
            emissive[idx + 2] = (emi_c.z.clamp(0.0, 1.0) * 255.0).round() as u8;
            emissive[idx + 3] = (emi_a.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }

    (albedo, normal, orm, emissive)
}

/// Pure convenience wrapper returning the 256x256 RGBA albedo canvas directly.
pub fn rasterize_gongbi_face_rgba(spec: &FaceCanvasSpec, size: u32) -> Vec<u8> {
    build_face_canvas_pbr(spec, size).0
}
