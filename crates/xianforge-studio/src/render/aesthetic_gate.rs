//! Pure-Functional Pixel-Level Aesthetic Quality Gate (Overexposure, Black Crush, FG/BG Contrast & Saturation).
//!
//! Enforces professional game-art redlines on RGBA8 frames / PNG captures:
//! - Overexposure white-out ratio (`R,G,B >= 0.96` / `>= 245`) strictly `< 3.5%`;
//! - Crushed dead-black ratio (`R,G,B <= 0.02` / `<= 5`) bounded;
//! - Foreground subject vs background luminance & hue separation;
//! - Saturation distribution health + visual SSIM diff & crimson regression heatmap export.

use std::path::Path;

pub use super::aesthetic_diff::{
    compute_visual_diff, decode_png_rgba, render_diff_heatmap_rgba, VisualDiffMetrics,
};
use super::aesthetic_diff::rgb_to_luma;

#[derive(Debug, Clone, Copy)]
pub struct AestheticThresholds {
    pub max_overexposed_ratio: f32,
    pub max_crushed_black_ratio: f32,
    pub min_fg_bg_luma_sep: f32,
    pub min_fg_bg_hue_sep_deg: f32,
    pub min_mean_saturation: f32,
    pub max_mean_saturation: f32,
    pub max_oversat_ratio: f32,
}

impl Default for AestheticThresholds {
    fn default() -> Self {
        Self {
            max_overexposed_ratio: 0.035,
            max_crushed_black_ratio: 0.22,
            min_fg_bg_luma_sep: 0.035,
            min_fg_bg_hue_sep_deg: 12.0,
            min_mean_saturation: 0.05,
            max_mean_saturation: 0.74,
            max_oversat_ratio: 0.30,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AestheticMetrics {
    pub width: u32,
    pub height: u32,
    pub opaque_pixels: usize,
    pub overexposed_pixels: usize,
    pub overexposed_ratio: f32,
    pub crushed_black_pixels: usize,
    pub crushed_black_ratio: f32,
    pub fg_mean_luma: f32,
    pub bg_mean_luma: f32,
    pub fg_bg_luma_sep: f32,
    pub fg_bg_hue_sep_deg: f32,
    pub mean_saturation: f32,
    pub oversat_ratio: f32,
    pub luma_p05: f32,
    pub luma_p50: f32,
    pub luma_p95: f32,
    pub dynamic_range: f32,
    pub passed: bool,
    pub violations: Vec<String>,
}

fn rgb_to_hsv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let s = if max > 1e-5 { d / max } else { 0.0 };
    let h = if d <= 1e-5 { 0.0 }
        else if (max - r).abs() <= 1e-5 { 60.0 * (((g - b) / d).rem_euclid(6.0)) }
        else if (max - g).abs() <= 1e-5 { 60.0 * (((b - r) / d) + 2.0) }
        else { 60.0 * (((r - g) / d) + 4.0) };
    (h, s, max)
}

fn circular_hue_diff_deg(a: f32, b: f32) -> f32 {
    let d = (a - b).abs().rem_euclid(360.0);
    if d > 180.0 { 360.0 - d } else { d }
}

/// Pure pixel-level aesthetic analyzer on RGBA8 buffer.
pub fn analyze_rgba_aesthetics(
    rgba: &[u8],
    width: u32,
    height: u32,
    cfg: &AestheticThresholds,
) -> AestheticMetrics {
    let total = (width as usize).saturating_mul(height as usize);
    if total == 0 || rgba.len() < total * 4 {
        return AestheticMetrics {
            width, height, opaque_pixels: 0, overexposed_pixels: 0, overexposed_ratio: 1.0,
            crushed_black_pixels: 0, crushed_black_ratio: 1.0, fg_mean_luma: 0.0, bg_mean_luma: 0.0,
            fg_bg_luma_sep: 0.0, fg_bg_hue_sep_deg: 0.0, mean_saturation: 0.0, oversat_ratio: 0.0,
            luma_p05: 0.0, luma_p50: 0.0, luma_p95: 0.0, dynamic_range: 0.0, passed: false,
            violations: vec!["empty or truncated RGBA frame".into()],
        };
    }

    let mut luma_hist = [0u32; 256];
    let (mut opaque, mut overexp, mut crushed, mut oversat) = (0usize, 0usize, 0usize, 0usize);
    let mut sat_sum = 0.0f64;
    let (mut fg_luma, mut fg_hx, mut fg_hy, mut fg_n) = (0.0f64, 0.0f64, 0.0f64, 0usize);
    let (mut bg_luma, mut bg_hx, mut bg_hy, mut bg_n) = (0.0f64, 0.0f64, 0.0f64, 0usize);
    let (x0, x1) = (width as f32 * 0.28, width as f32 * 0.72);
    let (y0, y1) = (height as f32 * 0.22, height as f32 * 0.78);

    for y in 0..height {
        let in_y = (y as f32) >= y0 && (y as f32) <= y1;
        for x in 0..width {
            let idx = ((y * width + x) as usize) * 4;
            let (r8, g8, b8, a8) = (rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]);
            if a8 < 24 { continue; }
            opaque += 1;
            if r8 >= 245 && g8 >= 245 && b8 >= 245 { overexp += 1; }
            if r8 <= 5 && g8 <= 5 && b8 <= 5 { crushed += 1; }
            let (rf, gf, bf) = (r8 as f32 / 255.0, g8 as f32 / 255.0, b8 as f32 / 255.0);
            let luma = rgb_to_luma(rf, gf, bf);
            luma_hist[(luma * 255.0).round().clamp(0.0, 255.0) as usize] += 1;
            let (h, s, v) = rgb_to_hsv(rf, gf, bf);
            sat_sum += s as f64;
            if s >= 0.92 && v >= 0.25 { oversat += 1; }
            let (rad, w_sat) = (h.to_radians() as f64, (s as f64).max(0.02));
            if in_y && (x as f32) >= x0 && (x as f32) <= x1 {
                fg_luma += luma as f64; fg_hx += rad.cos() * w_sat; fg_hy += rad.sin() * w_sat; fg_n += 1;
            } else {
                bg_luma += luma as f64; bg_hx += rad.cos() * w_sat; bg_hy += rad.sin() * w_sat; bg_n += 1;
            }
        }
    }

    let denom = opaque.max(1) as f32;
    let overexposed_ratio = overexp as f32 / denom;
    let crushed_black_ratio = crushed as f32 / denom;
    let mean_saturation = (sat_sum / denom as f64) as f32;
    let oversat_ratio = oversat as f32 / denom;
    let fg_mean_luma = if fg_n > 0 { (fg_luma / fg_n as f64) as f32 } else { 0.0 };
    let bg_mean_luma = if bg_n > 0 { (bg_luma / bg_n as f64) as f32 } else { 0.0 };
    let fg_bg_luma_sep = (fg_mean_luma - bg_mean_luma).abs();
    let fg_hue = fg_hy.atan2(fg_hx).to_degrees().rem_euclid(360.0) as f32;
    let bg_hue = bg_hy.atan2(bg_hx).to_degrees().rem_euclid(360.0) as f32;
    let fg_bg_hue_sep_deg = if fg_n > 0 && bg_n > 0 { circular_hue_diff_deg(fg_hue, bg_hue) } else { 0.0 };

    let pct = |q: f32| -> f32 {
        let target = ((opaque as f32) * q).ceil() as u32;
        let mut acc = 0u32;
        for (i, &c) in luma_hist.iter().enumerate() {
            acc += c;
            if acc >= target { return i as f32 / 255.0; }
        }
        1.0
    };
    let (luma_p05, luma_p50, luma_p95) = (pct(0.05), pct(0.50), pct(0.95));
    let dynamic_range = (luma_p95 - luma_p05).max(0.0);

    let mut violations = Vec::new();
    if opaque == 0 { violations.push("frame has zero opaque pixels".into()); }
    if overexposed_ratio >= cfg.max_overexposed_ratio {
        violations.push(format!("overexposure {:.2}% >= {:.2}% ({overexp}/{opaque} px)", overexposed_ratio * 100.0, cfg.max_overexposed_ratio * 100.0));
    }
    if crushed_black_ratio > cfg.max_crushed_black_ratio {
        violations.push(format!("crushed black {:.2}% > {:.2}% ({crushed}/{opaque} px)", crushed_black_ratio * 100.0, cfg.max_crushed_black_ratio * 100.0));
    }
    if fg_bg_luma_sep < cfg.min_fg_bg_luma_sep && fg_bg_hue_sep_deg < cfg.min_fg_bg_hue_sep_deg {
        violations.push(format!("weak fg/bg separation: luma_sep={fg_bg_luma_sep:.3}, hue_sep={fg_bg_hue_sep_deg:.1}deg"));
    }
    if mean_saturation < cfg.min_mean_saturation {
        violations.push(format!("washed-out saturation {mean_saturation:.3} < {:.3}", cfg.min_mean_saturation));
    }
    if mean_saturation > cfg.max_mean_saturation || oversat_ratio > cfg.max_oversat_ratio {
        violations.push(format!("neon oversaturation: mean={mean_saturation:.3}, oversat={:.2}%", oversat_ratio * 100.0));
    }

    AestheticMetrics {
        width, height, opaque_pixels: opaque, overexposed_pixels: overexp, overexposed_ratio,
        crushed_black_pixels: crushed, crushed_black_ratio, fg_mean_luma, bg_mean_luma,
        fg_bg_luma_sep, fg_bg_hue_sep_deg, mean_saturation, oversat_ratio,
        luma_p05, luma_p50, luma_p95, dynamic_range,
        passed: violations.is_empty(), violations,
    }
}

pub fn metrics_to_json(m: &AestheticMetrics, diff: Option<&VisualDiffMetrics>) -> String {
    let v_json: Vec<String> = m.violations.iter().map(|v| format!("\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\""))).collect();
    let diff_part = match diff {
        Some(d) => format!(",\"diff\":{{\"ssim\":{:.4},\"mean_abs_delta\":{:.2},\"changed_pixel_ratio\":{:.4},\"regressed\":{}}}", d.ssim, d.mean_abs_delta, d.changed_pixel_ratio, d.regressed),
        None => String::new(),
    };
    format!(
        "{{\"width\":{},\"height\":{},\"opaque_pixels\":{},\"overexposed_ratio\":{:.5},\"crushed_black_ratio\":{:.5},\"fg_bg_luma_sep\":{:.4},\"fg_bg_hue_sep_deg\":{:.2},\"mean_saturation\":{:.4},\"oversat_ratio\":{:.5},\"dynamic_range\":{:.4},\"passed\":{},\"violations\":[{}]{}}}",
        m.width, m.height, m.opaque_pixels, m.overexposed_ratio, m.crushed_black_ratio,
        m.fg_bg_luma_sep, m.fg_bg_hue_sep_deg, m.mean_saturation, m.oversat_ratio,
        m.dynamic_range, m.passed, v_json.join(","), diff_part
    )
}

/// CLI entrypoint: `xianforge aesthetic-audit <png> [--baseline <base.png>] [--diff-out <out.png>]` or `--self-test`.
pub fn run_cli_aesthetic_audit(args: &[String]) -> Result<String, String> {
    if args.iter().any(|a| a == "--self-test") {
        let whiteout = vec![252u8; 64 * 64 * 4];
        if analyze_rgba_aesthetics(&whiteout, 64, 64, &AestheticThresholds::default()).passed {
            return Err("self-test failed: whiteout frame not rejected".into());
        }
        let flat_gray = vec![120u8; 64 * 64 * 4];
        if analyze_rgba_aesthetics(&flat_gray, 64, 64, &AestheticThresholds::default()).passed {
            return Err("self-test failed: flat gray frame not rejected".into());
        }
        if !compute_visual_diff(&flat_gray, &whiteout, 64, 64, 0.92, 8.0).regressed {
            return Err("self-test failed: visual regression not flagged".into());
        }
        return Ok("{\"self_test\":\"passed\",\"rejected_faults\":[\"overexposure\",\"flat_contrast\",\"ssim_regression\"]}".into());
    }
    let img_path = args.first().ok_or_else(|| "usage: xianforge aesthetic-audit <png> [--baseline <base.png>] [--diff-out <diff.png>]".to_string())?;
    let (mut base_path, mut diff_out, mut min_ssim, mut max_delta) = (None::<&str>, None::<&str>, 0.92f32, 10.0f32);
    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--baseline" if i + 1 < args.len() => { base_path = Some(&args[i + 1]); i += 2; }
            "--diff-out" if i + 1 < args.len() => { diff_out = Some(&args[i + 1]); i += 2; }
            "--min-ssim" if i + 1 < args.len() => { min_ssim = args[i + 1].parse().unwrap_or(0.92); i += 2; }
            "--max-delta" if i + 1 < args.len() => { max_delta = args[i + 1].parse().unwrap_or(10.0); i += 2; }
            _ => { i += 1; }
        }
    }
    let (w, h, rgba) = decode_png_rgba(Path::new(img_path))?;
    let metrics = analyze_rgba_aesthetics(&rgba, w, h, &AestheticThresholds::default());
    let diff = if let Some(bp) = base_path {
        let (bw, bh, brgba) = decode_png_rgba(Path::new(bp))?;
        if bw != w || bh != h { return Err(format!("baseline dimensions {bw}x{bh} != candidate {w}x{h}")); }
        let d = compute_visual_diff(&brgba, &rgba, w, h, min_ssim, max_delta);
        if let Some(out) = diff_out {
            if d.regressed { render_diff_heatmap_rgba(&brgba, &rgba, w, h).save_png(Path::new(out))?; }
        }
        Some(d)
    } else { None };
    let json = metrics_to_json(&metrics, diff.as_ref());
    if !metrics.passed || diff.is_some_and(|d| d.regressed) { return Err(json); }
    Ok(json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builders::compile_blueprint;
    use crate::core::blueprint::load_blueprint;
    use crate::render::wysiwyg_preview::{render_model_wysiwyg_preview, PreviewChannel, WysiwygPreviewRequest};

    #[test]
    fn clean_guofeng_wysiwyg_frame_passes_aesthetic_gate() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let (bp, _) = load_blueprint("hero_jianxiake", &assets).expect("load hero_jianxiake");
        let model = compile_blueprint(&bp).expect("compile hero_jianxiake");
        let req = WysiwygPreviewRequest {
            biome_id: "M01".into(), channel: PreviewChannel::Final,
            yaw_deg: 24.0, pitch_deg: 12.0, width: 192, height: 192,
        };
        let img = render_model_wysiwyg_preview(&model, &req);
        let m = analyze_rgba_aesthetics(&img.data, img.width, img.height, &AestheticThresholds::default());
        assert!(m.passed, "expected clean Guofeng preview to pass, got {:?}", m.violations);
        assert!(m.overexposed_ratio < 0.035);
    }

    #[test]
    fn negative_fault_injections_trigger_red_card_and_heatmap() {
        let (w, h) = (64u32, 64u32);
        let mut base = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let p = ((y * w + x) as usize) * 4;
                let center = (20..44).contains(&x) && (16..48).contains(&y);
                let px = if center { [204, 166, 98, 255] } else { [28, 42, 64, 255] };
                base[p..p + 4].copy_from_slice(&px);
            }
        }
        assert!(analyze_rgba_aesthetics(&base, w, h, &AestheticThresholds::default()).passed);

        let mut whiteout = base.clone();
        for i in 0..(w * h / 8) as usize { whiteout[i * 4..i * 4 + 4].copy_from_slice(&[252, 252, 252, 255]); }
        let m_over = analyze_rgba_aesthetics(&whiteout, w, h, &AestheticThresholds::default());
        assert!(!m_over.passed && m_over.overexposed_ratio >= 0.035);

        let diff = compute_visual_diff(&base, &whiteout, w, h, 0.92, 8.0);
        assert!(diff.regressed && diff.ssim < 0.92);
        let heat = render_diff_heatmap_rgba(&base, &whiteout, w, h);
        let crimson = heat.data.chunks_exact(4).filter(|p| p[0] > 180 && p[1] < 90).count();
        assert!(crimson > 200, "expected crimson highlight pixels, got {crimson}");
    }
}
