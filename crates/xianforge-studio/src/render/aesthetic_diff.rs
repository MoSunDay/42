//! Pure-Functional PNG RGBA Decoder, Tiled SSIM Visual Diff & Crimson Heatmap Exporter.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use xianforge_core::image::RgbaImage;

#[derive(Debug, Clone, Copy)]
pub struct VisualDiffMetrics {
    pub ssim: f32,
    pub mean_abs_delta: f32,
    pub changed_pixel_ratio: f32,
    pub regressed: bool,
}

pub(crate) fn rgb_to_luma(r: f32, g: f32, b: f32) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Compute 8x8 tiled SSIM + RGB mean delta between baseline and candidate RGBA8 frames.
pub fn compute_visual_diff(
    base_rgba: &[u8],
    cand_rgba: &[u8],
    width: u32,
    height: u32,
    min_ssim: f32,
    max_delta: f32,
) -> VisualDiffMetrics {
    let n = (width as usize).saturating_mul(height as usize);
    if n == 0 || base_rgba.len() < n * 4 || cand_rgba.len() < n * 4 {
        return VisualDiffMetrics { ssim: 0.0, mean_abs_delta: 255.0, changed_pixel_ratio: 1.0, regressed: true };
    }
    let mut delta_sum = 0.0f64;
    let mut changed = 0usize;
    let mut l_base = Vec::with_capacity(n);
    let mut l_cand = Vec::with_capacity(n);
    for i in 0..n {
        let p = i * 4;
        let dr = (base_rgba[p] as i32 - cand_rgba[p] as i32).abs();
        let dg = (base_rgba[p + 1] as i32 - cand_rgba[p + 1] as i32).abs();
        let db = (base_rgba[p + 2] as i32 - cand_rgba[p + 2] as i32).abs();
        delta_sum += (dr + dg + db) as f64 / 3.0;
        if dr.max(dg).max(db) > 14 {
            changed += 1;
        }
        l_base.push(rgb_to_luma(base_rgba[p] as f32, base_rgba[p + 1] as f32, base_rgba[p + 2] as f32));
        l_cand.push(rgb_to_luma(cand_rgba[p] as f32, cand_rgba[p + 1] as f32, cand_rgba[p + 2] as f32));
    }

    let c1 = (0.01f64 * 255.0).powi(2);
    let c2 = (0.03f64 * 255.0).powi(2);
    let (mut ssim_sum, mut tiles, mut ty) = (0.0f64, 0usize, 0u32);
    while ty < height {
        let mut tx = 0u32;
        while tx < width {
            let (y_end, x_end) = ((ty + 8).min(height), (tx + 8).min(width));
            let (mut sx, mut sy, mut cnt) = (0.0f64, 0.0f64, 0usize);
            for y in ty..y_end {
                for x in tx..x_end {
                    let k = (y * width + x) as usize;
                    sx += l_base[k] as f64;
                    sy += l_cand[k] as f64;
                    cnt += 1;
                }
            }
            let (mx, my) = (sx / cnt as f64, sy / cnt as f64);
            let (mut vx, mut vy, mut cov) = (0.0f64, 0.0f64, 0.0f64);
            for y in ty..y_end {
                for x in tx..x_end {
                    let k = (y * width + x) as usize;
                    let (dx, dy) = (l_base[k] as f64 - mx, l_cand[k] as f64 - my);
                    vx += dx * dx;
                    vy += dy * dy;
                    cov += dx * dy;
                }
            }
            let inv = 1.0 / (cnt.max(1) as f64);
            let num = (2.0 * mx * my + c1) * (2.0 * cov * inv + c2);
            let den = (mx * mx + my * my + c1) * (vx * inv + vy * inv + c2);
            ssim_sum += (num / den.max(1e-6)).clamp(0.0, 1.0);
            tiles += 1;
            tx += 8;
        }
        ty += 8;
    }
    let ssim = (ssim_sum / tiles.max(1) as f64) as f32;
    let mean_abs_delta = (delta_sum / n as f64) as f32;
    let changed_pixel_ratio = changed as f32 / n as f32;
    VisualDiffMetrics {
        ssim, mean_abs_delta, changed_pixel_ratio,
        regressed: ssim < min_ssim || mean_abs_delta > max_delta,
    }
}

/// Produce a vermilion-crimson diff heatmap RGBA image highlighting regression pixels.
pub fn render_diff_heatmap_rgba(base_rgba: &[u8], cand_rgba: &[u8], width: u32, height: u32) -> RgbaImage {
    let mut img = RgbaImage::new(width, height);
    let n = (width as usize).saturating_mul(height as usize);
    for i in 0..n {
        let p = i * 4;
        let dr = (base_rgba[p] as i32 - cand_rgba[p] as i32).abs();
        let dg = (base_rgba[p + 1] as i32 - cand_rgba[p + 1] as i32).abs();
        let db = (base_rgba[p + 2] as i32 - cand_rgba[p + 2] as i32).abs();
        let dmax = dr.max(dg).max(db) as f32 / 255.0;
        let gray = (rgb_to_luma(cand_rgba[p] as f32, cand_rgba[p + 1] as f32, cand_rgba[p + 2] as f32) * 0.42) as u8;
        if dmax > 0.055 {
            let t = ((dmax - 0.055) / 0.35).clamp(0.25, 1.0);
            img.data[p] = (gray as f32 * (1.0 - t) + 236.0 * t) as u8;
            img.data[p + 1] = (gray as f32 * (1.0 - t) + 52.0 * t) as u8;
            img.data[p + 2] = (gray as f32 * (1.0 - t) + 42.0 * t) as u8;
        } else {
            img.data[p] = gray;
            img.data[p + 1] = gray;
            img.data[p + 2] = gray;
        }
        img.data[p + 3] = 255;
    }
    img
}

/// Decode RGB8 / RGBA8 / Grayscale PNG file into tightly packed RGBA8 bytes.
pub fn decode_png_rgba(path: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    let file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| format!("decode {}: {e}", path.display()))?;
    let buf_len = reader.output_buffer_size().ok_or_else(|| "PNG buffer size overflow".to_string())?;
    let mut buf = vec![0u8; buf_len];
    let info = reader.next_frame(&mut buf).map_err(|e| format!("frame {}: {e}", path.display()))?;
    let bytes = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => bytes.to_vec(),
        png::ColorType::Rgb => bytes.chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => bytes.chunks_exact(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        png::ColorType::Grayscale => bytes.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        other => return Err(format!("unsupported PNG color type {:?}", other)),
    };
    Ok((info.width, info.height, rgba))
}
