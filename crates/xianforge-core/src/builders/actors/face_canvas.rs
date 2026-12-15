//! 256x256 Declarative Gongbi-Anime Face UV Canvas Rasterizer (`工笔国风动漫五官贴图引擎`).
//!
//! Pure functional layered vector-to-RGBA rasterizer producing crisp, expressive Xianxia faces
//! in < 4 ms (Release) with zero external PNGs:
//! - Porcelain Guofeng skin gradient + soft airbrushed cheek blush
//! - Layered Gongbi eyes: upper lash arch, double-eyelid crease, sclera shadow, jewel-gradient iris,
//!   pupil, primary crescent + secondary star catchlights, lower-lid soft rim
//! - Calligraphic sword-brows / willow-brows modulated by tilt & expression
//! - Delicate nose bridge highlight, hydrated glossy cupid's-bow lips
//! - 8 curated Guofeng Huadian forehead ornaments (`face_huadian.rs`)

use std::collections::BTreeMap;

use crate::core::data::Value;
use crate::core::math3d::Vec3;
use crate::core::palette::{adjust_rgb, hex_to_rgb, mix_rgb};

use super::appearance_custom::lip_color_for_index;
pub use super::face_huadian::HuadianStyle;
use super::face_huadian::{dist_seg, eval_huadian, over, smoothstep};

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

    match spec.expression {
        FaceExpressionKind::Blink | FaceExpressionKind::Ko => {
            let d = (ny - (0.20 + 0.34 * nx * nx)).abs() * h;
            let m = (1.0 - smoothstep(0.004, 0.009, d)) * (1.0 - smoothstep(0.85, 1.08, nx.abs()));
            return over(col, lash_col, m * 0.94);
        }
        FaceExpressionKind::Smile => {
            let d = (ny - (-0.18 + 0.42 * nx * nx)).abs() * h;
            let m = (1.0 - smoothstep(0.004, 0.009, d)) * (1.0 - smoothstep(0.84, 1.06, nx.abs()));
            return over(col, lash_col, m * 0.95);
        }
        FaceExpressionKind::Wince => {
            let d1 = dist_seg(nx, ny, -0.78, -0.34, 0.55, 0.02);
            let d2 = dist_seg(nx, ny, -0.78, 0.34, 0.55, 0.02);
            return over(col, lash_col, (1.0 - smoothstep(0.09, 0.19, d1.min(d2))) * 0.95);
        }
        _ => {}
    }

    let arch_h = if spec.expression == FaceExpressionKind::Fierce { 0.78 } else { 1.0 };
    let wing_lift = if spec.eye_style == "sharp" {
        -0.22 * nx.max(0.0)
    } else if spec.eye_style == "gentle" {
        0.14 * nx.max(0.0)
    } else {
        -0.10 * nx.max(0.0)
    };
    let upper_y = (-0.86 * arch_h) * (1.0 - (nx * 0.92).powi(2)).max(0.0).sqrt() + wing_lift;
    let lower_y = 0.74 * (1.0 - (nx * 0.96).powi(2)).max(0.0).sqrt();

    // 1. Delicate double-eyelid crease line (`双眼皮褶线`)
    let m_crease = (1.0 - smoothstep(0.002, 0.006, (ny - (upper_y - 0.36)).abs() * h))
        * (1.0 - smoothstep(0.62, 0.95, nx.abs()));
    col = over(col, mix_rgb(spec.skin_rgb, Vec3::new(0.45, 0.26, 0.25), 0.50), m_crease * 0.65);

    // 2. Clean warm sclera + upper eyelid shadow + jewel-gradient iris + dual catchlights
    let inside = if nx.abs() <= 1.02 {
        smoothstep(upper_y - 0.08, upper_y + 0.08, ny)
            * (1.0 - smoothstep(lower_y - 0.10, lower_y + 0.08, ny))
    } else {
        0.0
    };
    if inside > 0.01 {
        let lid_sh = smoothstep(upper_y + 0.50, upper_y + 0.04, ny);
        let sclera = mix_rgb(Vec3::new(0.99, 0.985, 0.99), Vec3::new(0.76, 0.78, 0.88), lid_sh * 0.45);
        col = over(col, sclera, inside);

        let ix = nx * 1.48;
        let iy = (ny - 0.02) * 1.18;
        let ir = ix.hypot(iy);
        let m_iris = (1.0 - smoothstep(0.68, 0.78, ir)) * inside;
        if m_iris > 0.01 {
            let v_grad = ((iy + 0.70) / 1.40).clamp(0.0, 1.0);
            let iris_top = adjust_rgb(spec.eye_rgb, 0.32);
            let iris_bot = mix_rgb(spec.eye_rgb, Vec3::new(0.92, 0.99, 1.0), 0.58);
            let mut iris_c = if v_grad < 0.48 {
                mix_rgb(iris_top, spec.eye_rgb, v_grad / 0.48)
            } else {
                mix_rgb(spec.eye_rgb, iris_bot, (v_grad - 0.48) / 0.52)
            };
            iris_c = mix_rgb(iris_c, adjust_rgb(spec.eye_rgb, 0.22), smoothstep(0.56, 0.72, ir) * 0.65);
            let pupil = 1.0 - smoothstep(0.24, 0.32, ir);
            iris_c = mix_rgb(iris_c, Vec3::new(0.06, 0.05, 0.10), pupil * 0.94);
            let cres = (1.0 - smoothstep(0.18, 0.36, (ix * 0.85).hypot((iy - 0.32) * 1.35))) * (1.0 - pupil);
            iris_c = mix_rgb(iris_c, Vec3::new(0.96, 1.0, 1.0), cres * 0.48);
            col = over(col, iris_c, m_iris);
            *gloss_out = (*gloss_out).max(m_iris * 0.92);
        }

        let hi1 = 1.0 - smoothstep(0.12, 0.20, (ix + 0.26).hypot(iy + 0.26));
        let hi2 = 1.0 - smoothstep(0.06, 0.12, (ix - 0.26).hypot(iy - 0.22));
        col = over(col, Vec3::new(1.0, 1.0, 1.0), (hi1 * 0.96 + hi2 * 0.78) * inside);
    }

    // 3. Winged Deep-Indigo Upper Eyelash Arch & delicate lower lash shadow
    let thick = if spec.is_female { 0.0115 } else { 0.010 };
    let m_up = (1.0 - smoothstep(thick * 0.45, thick, (ny - upper_y).abs() * h))
        * (1.0 - smoothstep(0.88, 1.12, nx.abs()));
    col = over(col, lash_col, m_up * 0.96);

    let m_lo = (1.0 - smoothstep(0.002, 0.0055, (ny - lower_y).abs() * h))
        * (1.0 - smoothstep(0.68, 0.96, nx.abs()));
    over(col, mix_rgb(lash_col, spec.skin_rgb, 0.45), m_lo * 0.55)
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
        _ => -0.024,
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
            col = over(col, spec.blush_rgb, (-blush_d * blush_d * 1.65).exp() * if spec.is_female { 0.42 } else { 0.24 });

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
                let by_curve = brow_cy - 0.011 * (1.0 - bt * bt) + brow_slope * bt;
                let thick = (if spec.brow_style == "willow" { 0.0085 } else { 0.0115 }) * (1.0 - 0.45 * bt.abs());
                let m_brow = (1.0 - smoothstep(thick * 0.45, thick, (v - by_curve).abs()))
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

            orm[idx] = 248;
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
