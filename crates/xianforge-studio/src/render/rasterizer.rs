//! Flagship Native Rust Deferred Per-Pixel 2.5D Guofeng Rasterizer.
//!
//! Features:
//! - True interpolated-normal G-buffer (Cloth/Silk, Skin SSS, Hair angel-ring, Metal env-reflection, Jade Fresnel, VFX)
//! - Translucent back-to-front VFX blending pass
//! - Hue-tinted subtle Guofeng ink silhouette & internal depth creases (never harsh black, never clipping facial details)
//! - Soft elliptical ground contact shadow (NaN-free)
//! - Dual-pass separable Gaussian bloom on emissive gems/weapons/runes
//! - 2x SSAA premultiplied-alpha downsampling

use crate::core::ir::{AssetModel, MeshPart};
use crate::core::math3d::{transform_normal_mat3, Mat4, Vec3};

use super::RgbaImage;

#[derive(Debug, Clone, Copy)]
pub struct CameraFraming {
    pub target: Vec3,
    pub half_extent: f32,
    pub ground_y: f32,
    pub shadow_radius: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct RenderOptions {
    pub width: u32,
    pub height: u32,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub ssaa: u32,
    pub outline_px: f32,
    pub shadow: bool,
    pub bloom: bool,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            width: 160,
            height: 160,
            yaw_deg: 0.0,
            pitch_deg: 25.0,
            ssaa: 2,
            outline_px: 1.1,
            shadow: true,
            bloom: true,
        }
    }
}

/// Compute unified orthographic framing so sword/spear/fan heroes share identical body scale on 2.5D maps.
pub fn compute_camera_framing(model: &AssetModel, pitch_deg: f32) -> CameraFraming {
    let (bmin, bmax) = model.rest_bounds();
    let height = (bmax.y - bmin.y).max(0.4);
    let span_x = bmax.x - bmin.x;
    let span_z = bmax.z - bmin.z;
    let horiz = span_x.max(span_z);
    let pr = pitch_deg.to_radians();

    let (target, half_extent, shadow_r) = match model.category.as_str() {
        "character" | "npc" => {
            // Clamp long polearms so spear/staff characters stay identical body size to sword heroes!
            let eff_horiz = horiz.min(0.76) * 1.15;
            let proj_h = height * pr.cos() + eff_horiz * pr.sin() * 0.45;
            let half_ext = (proj_h.max(eff_horiz) * 0.56).max(0.86);
            let cy = bmin.y + height * 0.485;
            (Vec3::new(0.0, cy, 0.0), half_ext, 0.36)
        }
        "creature" | "mount" => {
            let eff_horiz = horiz.max(0.55);
            let proj_h = height * pr.cos() + eff_horiz * pr.sin() * 0.55;
            let half_ext = (proj_h.max(eff_horiz) * 0.62).max(0.58);
            let cy = bmin.y + height * 0.48;
            (Vec3::new(0.0, cy, 0.0), half_ext, (eff_horiz * 0.44).clamp(0.24, 0.56))
        }
        "item" => {
            let cx = (bmin.x + bmax.x) * 0.5;
            let cy = (bmin.y + bmax.y) * 0.5;
            let cz = (bmin.z + bmax.z) * 0.5;
            let diag = (span_x * span_x + height * height + span_z * span_z).sqrt();
            let half_ext = (diag * 0.52).max(0.36);
            (Vec3::new(cx, cy, cz), half_ext, 0.28)
        }
        "scene" => {
            let cx = (bmin.x + bmax.x) * 0.5;
            let cy = bmin.y + height * 0.48;
            let cz = (bmin.z + bmax.z) * 0.5;
            let proj_h = height * pr.cos() + horiz * pr.sin() * 0.65;
            let half_ext = (proj_h.max(horiz * 0.92) * 0.58).max(0.75);
            (Vec3::new(cx, cy, cz), half_ext, (horiz * 0.42).clamp(0.35, 0.85))
        }
        _ => {
            // VFX
            let cy = bmin.y + height * 0.50;
            let half_ext = (height.max(horiz) * 0.64).max(0.72);
            (Vec3::new(0.0, cy, 0.0), half_ext, 0.0)
        }
    };

    CameraFraming {
        target,
        half_extent,
        ground_y: bmin.y.min(0.0),
        shadow_radius: shadow_r,
    }
}

/// Tight close-up portrait framing focused cleanly on head + upper chest shoulders.
pub fn compute_portrait_framing(model: &AssetModel) -> CameraFraming {
    if matches!(model.category.as_str(), "character" | "npc") {
        let mats = model.evaluate_bone_matrices(None);
        let head_y = mats.get("head").map(|m| m.m[1][3]).unwrap_or(1.08);
        return CameraFraming {
            target: Vec3::new(0.0, head_y + 0.145, 0.0),
            half_extent: 0.36,
            ground_y: -10.0,
            shadow_radius: 0.0,
        };
    }
    let mut f = compute_camera_framing(model, 14.0);
    f.half_extent *= 0.88;
    f.shadow_radius = 0.0;
    f
}

pub fn render_model_frame(
    model: &AssetModel,
    anim_name: Option<&str>,
    frame_idx: usize,
    framing: CameraFraming,
    opts: RenderOptions,
) -> RgbaImage {
    let parts = model.posed_parts(anim_name, frame_idx);
    render_parts(&parts, framing, opts)
}

pub fn render_parts(parts: &[MeshPart], framing: CameraFraming, opts: RenderOptions) -> RgbaImage {
    let ss = opts.ssaa.clamp(1, 3);
    let w = (opts.width * ss) as usize;
    let h = (opts.height * ss) as usize;
    let n_px = w * h;

    let view = Mat4::isometric_camera(opts.yaw_deg, opts.pitch_deg, framing.target, 8.0);
    let v_nm = view.normal_matrix();
    let half_w = w as f32 * 0.5;
    let half_h = h as f32 * 0.5;
    let scale = half_w.min(half_h) / framing.half_extent.max(1e-4);

    // G-buffer
    let mut z_buf = vec![f32::NEG_INFINITY; n_px];
    let mut g_alb = vec![[0.0f32; 3]; n_px];
    let mut g_nrm = vec![[0.0f32, 0.0, 1.0]; n_px];
    let mut g_mat = vec![[0.0f32; 3]; n_px]; // metallic, roughness, emissive
    let mut g_flags = vec![0u8; n_px]; // bits 0..3: shader_id, bit 4: unlit, bit 5: outline, bit 6: occupied

    #[allow(clippy::type_complexity)]
    let mut translucent_tris: Vec<(f32, [Vec3; 3], [Vec3; 3], [Vec3; 3], f32, f32, bool)> = Vec::new();

    for part in parts {
        if part.vertices.is_empty() || part.faces.is_empty() {
            continue;
        }
        let mat = &part.material;
        let is_opaque = mat.opacity >= 0.99;

        // Transform vertices & normals into view space once per part
        let v_view: Vec<Vec3> = part.vertices.iter().map(|&v| view.transform_point(v)).collect();
        let n_view: Vec<Vec3> = part.normals.iter().map(|&n| transform_normal_mat3(n, &v_nm)).collect();

        let shader_bits = (mat.shader as u8) & 0x0F;
        let base_flag = shader_bits
            | if mat.unlit { 0x10 } else { 0 }
            | if mat.outline { 0x20 } else { 0 }
            | 0x40;

        for &[ia, ib, ic] in &part.faces {
            let (i0, i1, i2) = (ia as usize, ib as usize, ic as usize);
            let (p0, p1, p2) = (v_view[i0], v_view[i1], v_view[i2]);

            // View-space face normal Z check for backface culling
            let e1 = p1 - p0;
            let e2 = p2 - p0;
            let cz = e1.x * e2.y - e1.y * e2.x;
            if cz.abs() < 1e-10 {
                continue;
            }
            if !mat.double_sided && cz <= 0.0 {
                continue;
            }
            let flip_n = if cz < 0.0 { -1.0f32 } else { 1.0f32 };

            let (n0, n1, n2) = (n_view[i0] * flip_n, n_view[i1] * flip_n, n_view[i2] * flip_n);
            let (c0, c1, c2) = (part.colors[i0], part.colors[i1], part.colors[i2]);

            if !is_opaque {
                let zc = (p0.z + p1.z + p2.z) * (1.0 / 3.0);
                translucent_tris.push((zc, [p0, p1, p2], [n0, n1, n2], [c0, c1, c2], mat.opacity, mat.emissive, mat.unlit));
                continue;
            }

            // Project to supersampled pixel coords
            let sx0 = half_w + p0.x * scale;
            let sy0 = half_h - p0.y * scale;
            let sx1 = half_w + p1.x * scale;
            let sy1 = half_h - p1.y * scale;
            let sx2 = half_w + p2.x * scale;
            let sy2 = half_h - p2.y * scale;

            let min_x = sx0.min(sx1).min(sx2).floor().max(0.0) as usize;
            let max_x = sx0.max(sx1).max(sx2).ceil().min((w - 1) as f32) as usize;
            let min_y = sy0.min(sy1).min(sy2).floor().max(0.0) as usize;
            let max_y = sy0.max(sy1).max(sy2).ceil().min((h - 1) as f32) as usize;
            if min_x > max_x || min_y > max_y {
                continue;
            }

            let area = (sx1 - sx0) * (sy2 - sy0) - (sy1 - sy0) * (sx2 - sx0);
            if area.abs() < 1e-6 {
                continue;
            }
            let inv_area = 1.0 / area;

            for py in min_y..=max_y {
                let y = py as f32 + 0.5;
                let row_off = py * w;
                for px in min_x..=max_x {
                    let x = px as f32 + 0.5;
                    let w0 = ((sx1 - x) * (sy2 - y) - (sy1 - y) * (sx2 - x)) * inv_area;
                    let w1 = ((sx2 - x) * (sy0 - y) - (sy2 - y) * (sx0 - x)) * inv_area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                        continue;
                    }
                    let z = p0.z * w0 + p1.z * w1 + p2.z * w2;
                    let idx = row_off + px;
                    if z > z_buf[idx] {
                        z_buf[idx] = z;
                        g_alb[idx] = [
                            c0.x * w0 + c1.x * w1 + c2.x * w2,
                            c0.y * w0 + c1.y * w1 + c2.y * w2,
                            c0.z * w0 + c1.z * w1 + c2.z * w2,
                        ];
                        let nx = n0.x * w0 + n1.x * w1 + n2.x * w2;
                        let ny = n0.y * w0 + n1.y * w1 + n2.y * w2;
                        let nz = n0.z * w0 + n1.z * w1 + n2.z * w2;
                        let nl = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-6);
                        g_nrm[idx] = [nx / nl, ny / nl, nz / nl];
                        g_mat[idx] = [mat.metallic, mat.roughness, mat.emissive];
                        g_flags[idx] = base_flag;
                    }
                }
            }
        }
    }

    // Deferred Per-Pixel Guofeng Shading Pass
    let key_l = Vec3::new(0.42, 0.72, 0.56).normalized();
    let rim_l = Vec3::new(-0.55, 0.34, -0.76).normalized();
    let view_v = Vec3::new(0.0, 0.0, 1.0);
    let half_key = (key_l + view_v).normalized();

    let mut hdr = vec![[0.0f32; 4]; n_px]; // r, g, b, alpha
    let mut emit_buf = vec![[0.0f32; 3]; n_px];

    for idx in 0..n_px {
        let fl = g_flags[idx];
        if fl & 0x40 == 0 {
            continue;
        }
        let alb = Vec3::new(g_alb[idx][0], g_alb[idx][1], g_alb[idx][2]);
        let n = Vec3::new(g_nrm[idx][0], g_nrm[idx][1], g_nrm[idx][2]);
        let metallic = g_mat[idx][0];
        let roughness = g_mat[idx][1];
        let emissive = g_mat[idx][2];
        let unlit = (fl & 0x10) != 0;
        let shader = fl & 0x0F;

        let col = if unlit {
            alb * (1.0 + emissive * 0.38)
        } else {
            let ndotl = n.dot(key_l);
            let ndotv = n.dot(view_v).clamp(0.0, 1.0);
            let ndoth = n.dot(half_key).clamp(0.0, 1.0);
            let rim = (1.0 - ndotv).powf(2.6) * (0.45 + 0.55 * n.dot(rim_l).max(0.0));
            let sky_bounce = (n.y * 0.5 + 0.5).clamp(0.0, 1.0);

            match shader {
                1 => {
                    // Skin: Soft porcelain peach SSS wrap, delicate warm cheek scatter, silky highlight
                    let wrap = ((ndotl + 0.46) / 1.46).clamp(0.0, 1.0);
                    let lit = 0.64 + 0.38 * smoothstep(0.12, 0.88, wrap);
                    let sss_band = (-((ndotl - 0.06) / 0.34).powi(2)).exp();
                    let peach_sss = Vec3::new(0.98, 0.60, 0.55) * (sss_band * 0.13);
                    let spec = ndoth.powf(26.0) * 0.09;
                    let rim_c = Vec3::new(1.0, 0.94, 0.86) * (rim * 0.14);
                    alb * lit + peach_sss + Vec3::ONE * spec + rim_c
                }
                2 => {
                    // Hair: Anisotropic dual-lobe Guofeng silk shader with strand-broken angel ring & luminance-adaptive depth
                    let luma = alb.x * 0.299 + alb.y * 0.587 + alb.z * 0.114;
                    let bright_hair = smoothstep(0.42, 0.86, luma);
                    let hl_damp = 1.0 + (0.36 - 1.0) * bright_hair;

                    let band = 0.38 + 0.62 * smoothstep(-0.22, 0.60, ndotl);
                    let cool_sh = Vec3::new(0.68, 0.71, 0.88).lerp(Vec3::new(0.64, 0.68, 0.84), bright_hair);
                    let warm_lit = Vec3::new(1.06, 1.02, 0.98).lerp(Vec3::new(1.01, 1.00, 1.02), bright_hair);
                    let shadow_tint = cool_sh.lerp(warm_lit, band);

                    let az_z = if n.x.abs() < 1e-4 && n.z.abs() < 1e-4 { 1e-4 } else { n.z };
                    let az = n.x.atan2(az_z);
                    let strand_shift = (az * 10.0).sin() * 0.036
                        + (az * 21.0 + 1.2).sin() * 0.018
                        + (az * 37.0 - 0.6).cos() * 0.008;
                    let micro_grain = 0.968 + 0.032 * (az * 28.0 + n.y * 7.5).sin();

                    let ny_p = (n.y - (0.36 + strand_shift)) / 0.135;
                    let ring_p = (-(ny_p * ny_p)).exp() * (0.34 + 0.66 * ndotl.max(0.0)) * ndotv.powf(0.35);
                    let ring_p_col = (alb * 1.15 + Vec3::ONE * 0.10).lerp(Vec3::new(0.95, 0.97, 1.0), 0.62) * (ring_p * 0.40 * hl_damp);

                    let ny_s = (n.y - (0.14 + strand_shift * 0.65)) / 0.21;
                    let ring_s = (-(ny_s * ny_s)).exp() * (0.28 + 0.72 * (ndotl + 0.15).max(0.0)) * ndotv.powf(0.45);
                    let ring_s_col = (alb * 1.38 + Vec3::new(0.06, 0.05, 0.08)).clamp01() * (ring_s * 0.22 * hl_damp);

                    let rim_tint = (alb * 1.15 + Vec3::ONE * 0.10).lerp(Vec3::new(0.80, 0.90, 1.0), 0.56);
                    let rim_c = rim_tint * (rim * 0.24 * (1.0 + (0.45 - 1.0) * bright_hair));
                    alb.mul_elem(shadow_tint) * micro_grain + ring_p_col + ring_s_col + rim_c
                }
                3 => {
                    // Metal / Gold: Sky-to-horizon environment reflection + crisp specular
                    let refl_y = (2.0 * ndotv * n.y - 0.0).clamp(-1.0, 1.0);
                    let env = if refl_y > 0.15 {
                        Vec3::new(0.96, 0.94, 0.86).lerp(Vec3::new(0.66, 0.84, 1.0), ((refl_y - 0.15) / 0.85).clamp(0.0, 1.0))
                    } else if refl_y > -0.15 {
                        Vec3::new(1.0, 0.90, 0.68)
                    } else {
                        Vec3::new(0.24, 0.22, 0.34)
                    };
                    let shininess = (96.0 * (1.15 - roughness).clamp(0.2, 1.0)).max(12.0);
                    let spec = ndoth.powf(shininess) * (0.48 + 0.52 * metallic);
                    let diff = 0.36 + 0.64 * ndotl.max(0.0);
                    let base_m = alb * diff * (1.0 - 0.36 * metallic) + alb.mul_elem(env) * (0.58 * metallic);
                    let spec_c = alb.lerp(Vec3::ONE, 0.55) * spec;
                    let rim_c = Vec3::new(1.0, 0.94, 0.78) * (rim * 0.28);
                    base_m + spec_c + rim_c
                }
                4 => {
                    // Jade / Porcelain: Luminous translucent Fresnel + crisp glaze highlight
                    let wrap = ((ndotl + 0.35) / 1.35).clamp(0.0, 1.0);
                    let diff = 0.52 + 0.52 * smoothstep(0.10, 0.85, wrap);
                    let fresnel = (1.0 - ndotv).powf(2.2);
                    let spec = ndoth.powf(48.0) * 0.38;
                    alb * diff + alb.lerp(Vec3::new(0.75, 1.0, 0.96), 0.5) * (fresnel * 0.30) + Vec3::ONE * spec
                }
                _ => {
                    // Cloth / Silk: Flagship 3-band Guofeng cel-paint with warm sunlit / cool shadow harmony
                    let band1 = smoothstep(-0.14, 0.08, ndotl);
                    let band2 = smoothstep(0.36, 0.58, ndotl);
                    let cool_shadow = Vec3::new(0.62, 0.64, 0.78);
                    let mid_tone = Vec3::new(0.92, 0.91, 0.93);
                    let sun_lit = Vec3::new(1.07, 1.04, 0.98);
                    let shade = cool_shadow.lerp(mid_tone, band1).lerp(sun_lit, band2 * 0.78);
                    let bounce = Vec3::new(0.05, 0.06, 0.09) * sky_bounce;
                    let silk_sheen = ndoth.powf(18.0) * (1.0 - roughness).max(0.0) * 0.24;
                    let rim_c = Vec3::new(0.84, 0.93, 1.0) * (rim * 0.20);
                    alb.mul_elem(shade) + bounce + alb.lerp(Vec3::ONE, 0.5) * silk_sheen + rim_c
                }
            }
        };

        let final_c = if emissive > 0.0 && !unlit {
            col + alb * (emissive * 0.65)
        } else {
            col
        };
        hdr[idx] = [final_c.x, final_c.y, final_c.z, 1.0];
        if emissive > 0.32 {
            let e_str = (emissive - 0.28).max(0.0) * 0.92;
            emit_buf[idx] = [alb.x * e_str, alb.y * e_str, alb.z * e_str];
        }
    }

    // Translucent VFX Pass (sorted back-to-front by view-space Z using strict IEEE total_cmp)
    if !translucent_tris.is_empty() {
        translucent_tris.retain(|t| t.0.is_finite());
        translucent_tris.sort_by(|a, b| a.0.total_cmp(&b.0));
        for &(_, [p0, p1, p2], _, [c0, c1, c2], opacity, emissive, _) in &translucent_tris {
            let sx0 = half_w + p0.x * scale;
            let sy0 = half_h - p0.y * scale;
            let sx1 = half_w + p1.x * scale;
            let sy1 = half_h - p1.y * scale;
            let sx2 = half_w + p2.x * scale;
            let sy2 = half_h - p2.y * scale;

            let min_x = sx0.min(sx1).min(sx2).floor().max(0.0) as usize;
            let max_x = sx0.max(sx1).max(sx2).ceil().min((w - 1) as f32) as usize;
            let min_y = sy0.min(sy1).min(sy2).floor().max(0.0) as usize;
            let max_y = sy0.max(sy1).max(sy2).ceil().min((h - 1) as f32) as usize;
            if min_x > max_x || min_y > max_y {
                continue;
            }
            let area = (sx1 - sx0) * (sy2 - sy0) - (sy1 - sy0) * (sx2 - sx0);
            if area.abs() < 1e-6 {
                continue;
            }
            let inv_area = 1.0 / area;
            for py in min_y..=max_y {
                let y = py as f32 + 0.5;
                let row_off = py * w;
                for px in min_x..=max_x {
                    let x = px as f32 + 0.5;
                    let w0 = ((sx1 - x) * (sy2 - y) - (sy1 - y) * (sx2 - x)) * inv_area;
                    let w1 = ((sx2 - x) * (sy0 - y) - (sy2 - y) * (sx0 - x)) * inv_area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                        continue;
                    }
                    let z = p0.z * w0 + p1.z * w1 + p2.z * w2;
                    let idx = row_off + px;
                    if z <= z_buf[idx] {
                        continue;
                    }
                    let c = c0 * w0 + c1 * w1 + c2 * w2;
                    let boost = 1.0 + emissive * 0.45;
                    let sc = c * boost;
                    let da = hdr[idx][3];
                    let out_a = opacity + da * (1.0 - opacity);
                    if out_a > 1e-6 {
                        hdr[idx][0] = (sc.x * opacity + hdr[idx][0] * da * (1.0 - opacity)) / out_a;
                        hdr[idx][1] = (sc.y * opacity + hdr[idx][1] * da * (1.0 - opacity)) / out_a;
                        hdr[idx][2] = (sc.z * opacity + hdr[idx][2] * da * (1.0 - opacity)) / out_a;
                        hdr[idx][3] = out_a;
                    }
                    if emissive > 0.3 {
                        emit_buf[idx][0] += c.x * opacity * emissive * 0.7;
                        emit_buf[idx][1] += c.y * opacity * emissive * 0.7;
                        emit_buf[idx][2] += c.z * opacity * emissive * 0.7;
                    }
                }
            }
        }
    }

    // Colored Guofeng Ink Outlines (Exterior silhouette + gentle internal depth creases on outline-enabled parts)
    if opts.outline_px > 0.05 {
        let rad = (opts.outline_px * ss as f32).round().clamp(1.0, 4.0) as i32;
        let rad2 = rad * rad;
        let mut out_add: Vec<(usize, [f32; 4])> = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let idx = y * w + x;
                let occ = (g_flags[idx] & 0x40) != 0;
                if !occ {
                    // Exterior silhouette outline: look for nearest outline-enabled neighbor
                    let mut found = false;
                    let mut best_d2 = i32::MAX;
                    let mut sample_c = [0.12f32, 0.10, 0.16];
                    for dy in -rad..=rad {
                        let ny = y as i32 + dy;
                        if ny < 0 || ny >= h as i32 { continue; }
                        for dx in -rad..=rad {
                            let d2 = dx * dx + dy * dy;
                            if d2 == 0 || d2 > rad2 || d2 >= best_d2 { continue; }
                            let nx = x as i32 + dx;
                            if nx < 0 || nx >= w as i32 { continue; }
                            let nidx = (ny as usize) * w + (nx as usize);
                            if (g_flags[nidx] & 0x60) == 0x60 {
                                found = true;
                                best_d2 = d2;
                                sample_c = g_alb[nidx];
                            }
                        }
                    }
                    if found && hdr[idx][3] < 0.15 {
                        // Hue-tinted dark ink (never harsh pure black!)
                        let ink = [
                            (sample_c[0] * 0.24 + 0.05).clamp(0.04, 0.26),
                            (sample_c[1] * 0.22 + 0.04).clamp(0.03, 0.24),
                            (sample_c[2] * 0.26 + 0.07).clamp(0.05, 0.30),
                            0.88,
                        ];
                        out_add.push((idx, ink));
                    }
                } else if (g_flags[idx] & 0x20) != 0 && x + 1 < w && y + 1 < h {
                    // Subtle internal depth-discontinuity ink line (clothes folds, armor edges — skipped on eyes/face!)
                    let zc = z_buf[idx];
                    let zr = z_buf[idx + 1];
                    let zd = z_buf[idx + w];
                    let dz = (zc - zr).max(zc - zd);
                    if dz > 0.145 && ((g_flags[idx + 1] & 0x40) != 0) && ((g_flags[idx + w] & 0x40) != 0) {
                        let k = ((dz - 0.145) * 3.8).clamp(0.0, 0.42);
                        let ink_r = g_alb[idx][0] * 0.26 + 0.04;
                        let ink_g = g_alb[idx][1] * 0.24 + 0.03;
                        let ink_b = g_alb[idx][2] * 0.28 + 0.06;
                        hdr[idx][0] = hdr[idx][0] * (1.0 - k) + ink_r * k;
                        hdr[idx][1] = hdr[idx][1] * (1.0 - k) + ink_g * k;
                        hdr[idx][2] = hdr[idx][2] * (1.0 - k) + ink_b * k;
                    }
                }
            }
        }
        for (idx, ink) in out_add {
            hdr[idx] = ink;
        }
    }

    // Soft Ground Contact Shadow beneath feet (strictly clamped to avoid NaN!)
    if opts.shadow && framing.shadow_radius > 0.01 {
        let g_center = view.transform_point(Vec3::new(0.0, framing.ground_y, 0.0));
        let cx = half_w + g_center.x * scale;
        let cy = half_h - g_center.y * scale;
        let rx = framing.shadow_radius * scale;
        let ry = (framing.shadow_radius * opts.pitch_deg.to_radians().sin().max(0.28)) * scale;
        if rx > 1.0 && ry > 1.0 {
            let x0 = (cx - rx - 2.0).floor().max(0.0) as usize;
            let x1 = (cx + rx + 2.0).ceil().min((w - 1) as f32) as usize;
            let y0 = (cy - ry - 2.0).floor().max(0.0) as usize;
            let y1 = (cy + ry + 2.0).ceil().min((h - 1) as f32) as usize;
            for py in y0..=y1 {
                let dy = (py as f32 + 0.5 - cy) / ry;
                for px in x0..=x1 {
                    let dx = (px as f32 + 0.5 - cx) / rx;
                    let d2 = dx * dx + dy * dy;
                    if d2 >= 1.0 {
                        continue;
                    }
                    let idx = py * w + px;
                    if hdr[idx][3] > 0.92 {
                        continue;
                    }
                    let falloff = (1.0 - d2).clamp(0.0, 1.0).powf(1.65) * 0.42;
                    let sa = falloff * (1.0 - hdr[idx][3]);
                    let out_a = hdr[idx][3] + sa;
                    if out_a > 1e-6 {
                        let sh = [0.06f32, 0.05, 0.11];
                        hdr[idx][0] = (hdr[idx][0] * hdr[idx][3] + sh[0] * sa) / out_a;
                        hdr[idx][1] = (hdr[idx][1] * hdr[idx][3] + sh[1] * sa) / out_a;
                        hdr[idx][2] = (hdr[idx][2] * hdr[idx][3] + sh[2] * sa) / out_a;
                        hdr[idx][3] = out_a;
                    }
                }
            }
        }
    }

    // Dual-pass Separable Gaussian Bloom for Glowing Gems/Runes/VFX
    if opts.bloom {
        let has_emit = emit_buf.iter().any(|e| e[0] + e[1] + e[2] > 0.02);
        if has_emit {
            let b1 = separable_blur(&emit_buf, w, h, (2 * ss) as usize);
            let b2 = separable_blur(&b1, w, h, (5 * ss) as usize);
            for idx in 0..n_px {
                let br = b1[idx][0] * 0.52 + b2[idx][0] * 0.48;
                let bg = b1[idx][1] * 0.52 + b2[idx][1] * 0.48;
                let bb = b1[idx][2] * 0.52 + b2[idx][2] * 0.48;
                let b_lum = (br + bg + bb) * (1.0 / 3.0);
                if b_lum > 0.004 {
                    if hdr[idx][3] > 0.02 {
                        hdr[idx][0] += br;
                        hdr[idx][1] += bg;
                        hdr[idx][2] += bb;
                    } else {
                        let ga = (b_lum * 1.45).clamp(0.0, 0.85);
                        hdr[idx][0] = (br / ga.max(0.05)).clamp(0.0, 1.3);
                        hdr[idx][1] = (bg / ga.max(0.05)).clamp(0.0, 1.3);
                        hdr[idx][2] = (bb / ga.max(0.05)).clamp(0.0, 1.3);
                        hdr[idx][3] = ga;
                    }
                }
            }
        }
    }

    // Soft filmic tone-curve & pack to supersampled RGBA8
    let mut hi_img = RgbaImage::new(w as u32, h as u32);
    for (idx, px) in hdr.iter().enumerate() {
        let a = px[3].clamp(0.0, 1.0);
        if a <= 1e-4 {
            continue;
        }
        let r = soft_tonemap(px[0]);
        let g = soft_tonemap(px[1]);
        let b = soft_tonemap(px[2]);
        let o = idx * 4;
        hi_img.data[o] = (r * 255.0 + 0.5) as u8;
        hi_img.data[o + 1] = (g * 255.0 + 0.5) as u8;
        hi_img.data[o + 2] = (b * 255.0 + 0.5) as u8;
        hi_img.data[o + 3] = (a * 255.0 + 0.5) as u8;
    }

    if ss > 1 {
        hi_img.resize_smooth(opts.width, opts.height)
    } else {
        hi_img
    }
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn soft_tonemap(x: f32) -> f32 {
    let c = x.max(0.0);
    // Gentle shoulder above 0.92 preserves vibrant anime mineral pigments without blowing out highlights
    if c <= 0.85 {
        c
    } else {
        let over = c - 0.85;
        (0.85 + 0.15 * (over / (over + 0.18))).clamp(0.0, 1.0)
    }
}

fn separable_blur(src: &[[f32; 3]], w: usize, h: usize, radius: usize) -> Vec<[f32; 3]> {
    let r = radius.clamp(1, 14);
    let sigma = (r as f32 * 0.5).max(0.8);
    let mut kern = Vec::with_capacity(r * 2 + 1);
    let mut ksum = 0.0f32;
    for k in -(r as i32)..=(r as i32) {
        let v = (-(k * k) as f32 / (2.0 * sigma * sigma)).exp();
        kern.push(v);
        ksum += v;
    }
    for v in &mut kern {
        *v /= ksum;
    }

    let mut tmp = vec![[0.0f32; 3]; w * h];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let (mut sr, mut sg, mut sb) = (0.0f32, 0.0f32, 0.0f32);
            for (ki, &kv) in kern.iter().enumerate() {
                let sx = (x as i32 + ki as i32 - r as i32).clamp(0, w as i32 - 1) as usize;
                let p = src[row + sx];
                sr += p[0] * kv;
                sg += p[1] * kv;
                sb += p[2] * kv;
            }
            tmp[row + x] = [sr, sg, sb];
        }
    }
    let mut out = vec![[0.0f32; 3]; w * h];
    for y in 0..h {
        for x in 0..w {
            let (mut sr, mut sg, mut sb) = (0.0f32, 0.0f32, 0.0f32);
            for (ki, &kv) in kern.iter().enumerate() {
                let sy = (y as i32 + ki as i32 - r as i32).clamp(0, h as i32 - 1) as usize;
                let p = tmp[sy * w + x];
                sr += p[0] * kv;
                sg += p[1] * kv;
                sb += p[2] * kv;
            }
            out[y * w + x] = [sr, sg, sb];
        }
    }
    out
}

/// Render a vivid ANSI true-color half-block (`▀`) ASCII preview string for CLI / CUI terminals!
pub fn render_ansi_preview(img: &RgbaImage, cols: u32) -> String {
    let w = cols.clamp(16, 80);
    let h = ((w as f32 * (img.height as f32 / img.width.max(1) as f32)) as u32).max(16) & !1;
    let small = img.resize_smooth(w, h);
    let mut out = String::new();
    for y in (0..h).step_by(2) {
        for x in 0..w {
            let top = small.get_pixel(x, y);
            let bot = small.get_pixel(x, (y + 1).min(h - 1));
            match (top[3] > 32, bot[3] > 32) {
                (true, true) => {
                    out.push_str(&format!("\x1b[38;2;{};{};{}m\x1b[48;2;{};{};{}m▀", top[0], top[1], top[2], bot[0], bot[1], bot[2]));
                }
                (true, false) => {
                    out.push_str(&format!("\x1b[0m\x1b[38;2;{};{};{}m▀", top[0], top[1], top[2]));
                }
                (false, true) => {
                    out.push_str(&format!("\x1b[0m\x1b[38;2;{};{};{}m▄", bot[0], bot[1], bot[2]));
                }
                (false, false) => out.push_str("\x1b[0m "),
            }
        }
        out.push_str("\x1b[0m\n");
    }
    out
}

#[cfg(test)]
#[path = "hair_visual_tests.rs"]
mod hair_visual_tests;
