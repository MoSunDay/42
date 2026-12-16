//! Pure-functional synchronous 3-point cinema portrait rasterizer & Xuan-paper ink-wash backdrop
//! (zero GPU readback stalls on Native & WebGL2/WASM, `<= 250` lines).

use xianforge_core::core::ir::{AssetModel, ShaderType};
use xianforge_core::core::math3d::{transform_normal_mat3, Mat4, Vec3};
use xianforge_core::core::palette::mix_rgb;
use xianforge_core::RgbaImage;

use super::portrait_studio::{portrait_light_rig, PortraitFraming, PortraitLightRig, PortraitTheme};

/// Paint layered Xuan-paper micro-grain + distant Guofeng ink-wash ridges + sect cloud halo.
pub fn paint_guofeng_studio_backdrop(img: &mut RgbaImage, theme: PortraitTheme) {
    let w = img.width.max(1);
    let h = img.height.max(1);
    let (bg_top, bg_bot, ink_mtn, halo_acc, _) = theme.palette_rgb();
    let wf = (w - 1).max(1) as f32;
    let hf = (h - 1).max(1) as f32;

    for y in 0..h {
        let v = y as f32 / hf;
        let base_grad = bg_top.lerp(bg_bot, v.powf(0.92));
        for x in 0..w {
            let u = x as f32 / wf;
            let fx = u * 2.0 - 1.0;
            let fy = v * 2.0 - 1.0;
            let grain = ((u * 47.0 + v * 13.0).sin() * (v * 53.0 - u * 19.0).cos()) * 0.016;
            let dx = fx + 0.06;
            let dy = fy + 0.14;
            let r2 = (dx * dx + dy * dy).min(2.2);
            let halo = (1.0 - r2 * 0.56).max(0.0).powf(1.6) * 0.34;
            let ring_d = ((r2.sqrt() - 0.66) / 0.045).abs();
            let ring = (1.0 - ring_d.min(1.0)).powi(2) * 0.11;

            let mut col = base_grad + halo_acc * (halo + ring) + Vec3::new(grain, grain * 0.92, grain * 0.78);
            let ridge_far = 0.64 + 0.08 * (u * 5.2 + 0.6).sin() + 0.04 * (u * 11.4).cos();
            let ridge_near = 0.76 + 0.07 * (u * 7.8 + 2.1).sin() + 0.03 * (u * 15.0).cos();
            if v > ridge_far {
                col = mix_rgb(col, ink_mtn, ((v - ridge_far) / 0.14).clamp(0.0, 1.0) * 0.42);
            }
            if v > ridge_near {
                col = mix_rgb(col, ink_mtn * 0.72, ((v - ridge_near) / 0.12).clamp(0.0, 1.0) * 0.58);
            }
            let vig = (1.0 - (fx * fx + fy * fy) * 0.20).clamp(0.68, 1.0);
            let c = (col * vig).clamp01();
            img.set_pixel(x as i32, y as i32, [(c.x * 255.0) as u8, (c.y * 255.0) as u8, (c.z * 255.0) as u8, 255]);
        }
    }
}

#[inline]
fn mul_rgb(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x * b.x, a.y * b.y, a.z * b.z)
}

/// Evaluate three-point cinema studio PBR shading per `ShaderType`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn shade_portrait_fragment_pub(
    alb: Vec3,
    n: Vec3,
    shader: ShaderType,
    roughness: f32,
    metallic: f32,
    emissive: f32,
    unlit: bool,
    rig: &PortraitLightRig,
) -> Vec3 {
    if unlit {
        return (alb * (1.0 + emissive * 0.36)).clamp01();
    }
    let view_v = Vec3::new(0.0, 0.0, 1.0);
    let half_key = (rig.key_dir + view_v).normalized();
    let ndotl = n.dot(rig.key_dir);
    let ndotv = n.dot(view_v).clamp(0.0, 1.0);
    let ndoth = n.dot(half_key).clamp(0.0, 1.0);
    let fill = (n.dot(rig.fill_dir) * 0.5 + 0.5).clamp(0.0, 1.0);
    let rim = (1.0 - ndotv).powf(2.4) * (0.42 + 0.58 * n.dot(rig.rim_dir).max(0.0));

    let base = match shader {
        ShaderType::Skin => {
            let wrap = ((ndotl + 0.48) / 1.48).clamp(0.0, 1.0);
            let sss = (-((ndotl - 0.05) / 0.34).powi(2)).exp();
            let spec = ndoth.powf(24.0) * 0.08;
            mul_rgb(alb, rig.key_col * (0.58 + 0.44 * wrap) + rig.fill_col * (0.18 * fill))
                + Vec3::new(0.98, 0.58, 0.52) * (sss * 0.14)
                + Vec3::new(spec, spec, spec)
                + rig.rim_col * (rim * 0.22)
        }
        ShaderType::Hair => {
            let band = 0.44 + 0.56 * ((ndotl + 0.25) / 1.25).clamp(0.0, 1.0);
            let az = n.x.atan2(if n.z.abs() < 1e-4 { 1e-4 } else { n.z });
            let shift = (az * 10.0).sin() * 0.032 + (az * 21.0).sin() * 0.015;
            let ring_p = (-((n.y - (0.36 + shift)) / 0.13).powi(2)).exp() * (0.38 + 0.62 * ndotl.max(0.0));
            let ring_s = (-((n.y - (0.13 + shift * 0.6)) / 0.20).powi(2)).exp() * 0.24;
            let hi = mix_rgb(alb * 1.15 + Vec3::new(0.10, 0.10, 0.12), Vec3::ONE, 0.62) * (ring_p * 0.42);
            mul_rgb(alb, rig.key_col * band + rig.fill_col * (0.20 * fill))
                + hi
                + (alb * 1.32).clamp01() * (ring_s * 0.22)
                + rig.rim_col * (rim * 0.36)
        }
        ShaderType::Metal => {
            let shin = (84.0 * (1.15 - roughness).clamp(0.2, 1.0)).max(14.0);
            let spec = ndoth.powf(shin) * (0.52 + 0.48 * metallic);
            let env = if n.y > 0.0 { rig.key_col * 0.96 } else { rig.fill_col * 0.65 };
            let diff = 0.38 + 0.62 * ndotl.max(0.0);
            mul_rgb(alb, rig.key_col * diff * (1.0 - 0.35 * metallic) + env * (0.52 * metallic))
                + mix_rgb(alb, Vec3::ONE, 0.55) * spec
                + rig.rim_col * (rim * 0.34)
        }
        ShaderType::Jade => {
            let wrap = ((ndotl + 0.38) / 1.38).clamp(0.0, 1.0);
            let fres = (1.0 - ndotv).powf(2.1);
            let spec = ndoth.powf(42.0) * 0.36;
            mul_rgb(alb, rig.key_col * (0.54 + 0.48 * wrap) + rig.fill_col * (0.20 * fill))
                + mix_rgb(alb, rig.rim_col, 0.52) * (fres * 0.32)
                + Vec3::new(spec, spec, spec)
        }
        _ => {
            let wrap = ((ndotl + 0.26) / 1.26).clamp(0.0, 1.0);
            let silk = ndoth.powf(18.0) * (1.0 - roughness).max(0.0) * 0.24;
            mul_rgb(alb, rig.key_col * (0.48 + 0.54 * wrap) + rig.fill_col * (0.22 * fill))
                + mix_rgb(alb, Vec3::ONE, 0.5) * silk
                + rig.rim_col * (rim * 0.28)
        }
    };
    (base + alb * (emissive * 0.52)).clamp01()
}

/// Pure synchronous 3-point cinema bust portrait renderer (`size × size` RGBA8, Desktop & WASM safe).
pub fn render_model_portrait_studio_rgba(
    model: &AssetModel,
    theme: PortraitTheme,
    framing: PortraitFraming,
    size: u32,
) -> RgbaImage {
    let sz = size.clamp(48, 512);
    let (w, h) = (sz as usize, sz as usize);
    let mut img = RgbaImage::new(sz, sz);
    paint_guofeng_studio_backdrop(&mut img, theme);

    let parts = model.posed_parts(Some("idle"), 0);
    let (bmin, bmax) = model.rest_bounds();
    let span_y = (bmax.y - bmin.y).max(0.65);
    let cx = if model.category.eq_ignore_ascii_case("creature") { (bmin.x + bmax.x) * 0.5 } else { 0.0 };
    let cz = if model.category.eq_ignore_ascii_case("creature") { (bmin.z + bmax.z) * 0.5 } else { 0.0 };
    let center = Vec3::new(cx, bmin.y + span_y * framing.y_focus_frac, cz);
    let half_h_world = (span_y * framing.half_h_frac).max(0.24);

    let view = Mat4::isometric_camera(framing.yaw_deg, framing.pitch_deg, center, 10.0);
    let v_nm = view.normal_matrix();
    let (half_w, half_h) = (w as f32 * 0.5, h as f32 * 0.5);
    let scale = (half_h * 0.92) / half_h_world;
    let rig = portrait_light_rig(theme);

    let mut z_buf = vec![f32::NEG_INFINITY; w * h];
    let mut fg_mask = vec![0u8; w * h];

    for part in &parts {
        if part.vertices.is_empty() || part.faces.is_empty() {
            continue;
        }
        let v_view: Vec<Vec3> = part.vertices.iter().map(|&v| view.transform_point(v)).collect();
        let n_view: Vec<Vec3> = part.normals.iter().map(|&n| transform_normal_mat3(n, &v_nm)).collect();
        let opacity = part.material.opacity.clamp(0.0, 1.0);

        for &[ia, ib, ic] in &part.faces {
            let (i0, i1, i2) = (ia as usize, ib as usize, ic as usize);
            if i0 >= v_view.len() || i1 >= v_view.len() || i2 >= v_view.len() {
                continue;
            }
            let (p0, p1, p2) = (v_view[i0], v_view[i1], v_view[i2]);
            let (sx0, sy0) = (half_w + p0.x * scale, half_h - p0.y * scale);
            let (sx1, sy1) = (half_w + p1.x * scale, half_h - p1.y * scale);
            let (sx2, sy2) = (half_w + p2.x * scale, half_h - p2.y * scale);
            let area = (sx1 - sx0) * (sy2 - sy0) - (sy1 - sy0) * (sx2 - sx0);
            if area.abs() < 1e-4 {
                continue;
            }
            let inv_area = 1.0 / area;
            let min_x = sx0.min(sx1).min(sx2).floor().max(0.0) as usize;
            let max_x = sx0.max(sx1).max(sx2).ceil().min((w - 1) as f32) as usize;
            let min_y = sy0.min(sy1).min(sy2).floor().max(0.0) as usize;
            let max_y = sy0.max(sy1).max(sy2).ceil().min((h - 1) as f32) as usize;
            let (n0, n1, n2) = (n_view[i0], n_view[i1], n_view[i2]);
            let (c0, c1, c2) = (part.colors[i0], part.colors[i1], part.colors[i2]);

            for py in min_y..=max_y {
                let fy = py as f32 + 0.5;
                for px in min_x..=max_x {
                    let fx = px as f32 + 0.5;
                    let w0 = ((sx1 - fx) * (sy2 - fy) - (sy1 - fy) * (sx2 - fx)) * inv_area;
                    let w1 = ((sx2 - fx) * (sy0 - fy) - (sy2 - fy) * (sx0 - fx)) * inv_area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                        continue;
                    }
                    let z = w0 * p0.z + w1 * p1.z + w2 * p2.z;
                    let idx = py * w + px;
                    if z <= z_buf[idx] {
                        continue;
                    }
                    if opacity >= 0.92 {
                        z_buf[idx] = z;
                        fg_mask[idx] = 1;
                    }
                    let n = (n0 * w0 + n1 * w1 + n2 * w2).normalized();
                    let alb = c0 * w0 + c1 * w1 + c2 * w2;
                    let c = shade_portrait_fragment_pub(
                        alb, n, part.material.shader, part.material.roughness,
                        part.material.metallic, part.material.emissive, part.material.unlit, &rig,
                    );
                    let off = idx * 4;
                    if opacity >= 0.99 {
                        img.data[off] = (c.x * 255.0) as u8;
                        img.data[off + 1] = (c.y * 255.0) as u8;
                        img.data[off + 2] = (c.z * 255.0) as u8;
                        img.data[off + 3] = 255;
                    } else {
                        let a = opacity;
                        img.data[off] = ((c.x * a + (img.data[off] as f32 / 255.0) * (1.0 - a)) * 255.0) as u8;
                        img.data[off + 1] = ((c.y * a + (img.data[off + 1] as f32 / 255.0) * (1.0 - a)) * 255.0) as u8;
                        img.data[off + 2] = ((c.z * a + (img.data[off + 2] as f32 / 255.0) * (1.0 - a)) * 255.0) as u8;
                    }
                }
            }
        }
    }

    // Subtle hue-shifted ink silhouette outline along foreground edge
    let ink_rgb = [22u8, 26, 40];
    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let idx = y * w + x;
            if fg_mask[idx] == 0
                && (fg_mask[idx - 1] == 1 || fg_mask[idx + 1] == 1 || fg_mask[idx - w] == 1 || fg_mask[idx + w] == 1)
            {
                let off = idx * 4;
                for ch in 0..3 {
                    img.data[off + ch] = ((img.data[off + ch] as u16 * 55 + ink_rgb[ch] as u16 * 45) / 100) as u8;
                }
            }
        }
    }
    img
}
