//! Native Rust 2.5D Deferred Per-Pixel Renderer, Image Compositor, PNG/GIF/GLB/OBJ Exporters.

pub mod aesthetic_diff;
pub mod aesthetic_gate;
pub mod audit;
pub mod exporter;
pub mod glb;
pub mod glb_skin;
pub mod glb_validate;
pub mod item_binding_audit;
pub mod item_icon_preview;
pub mod item_scaffold;
pub mod item_workshop;
pub mod manifest;
pub mod motion_audit;
pub mod paperdoll_audit;
pub mod physics_audit;
pub mod rasterizer;
pub mod ui_gen;
pub mod vfx_studio;
pub mod wysiwyg_preview;

use std::fs::{self, File};
use std::io::BufWriter;
use std::path::Path;

pub use xianforge_core::image::RgbaImage;

/// Encode a sequence of transparent RGBA frames into a crisp looping animated GIF
/// using a median-cut-inspired adaptive 255-color palette (index 255 = transparent).
pub fn save_animated_gif(frames: &[RgbaImage], fps: u32, path: &Path) -> Result<(), String> {
    save_animated_gif_with_hold(frames, fps, 0, path)
}

/// Encode RGBA frames into an animated GIF with an optional extra hold duration (in centiseconds)
/// on the final frame (e.g., holding the knocked-down `dead` pose cleanly before preview replay).
pub fn save_animated_gif_with_hold(
    frames: &[RgbaImage],
    fps: u32,
    hold_last_cs: u16,
    path: &Path,
) -> Result<(), String> {
    if frames.is_empty() {
        return Err("Cannot save GIF with zero frames".into());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    let w = frames[0].width as u16;
    let h = frames[0].height as u16;
    let delay_cs = ((100.0 / fps.max(1) as f32).round() as u16).max(4);

    // Build adaptive 255-color palette by sampling visible pixels across all frames using median-cut!
    let palette = build_median_cut_palette(frames, 255);
    let mut flat_pal = Vec::with_capacity(256 * 3);
    for c in &palette {
        flat_pal.push(c[0]);
        flat_pal.push(c[1]);
        flat_pal.push(c[2]);
    }
    while flat_pal.len() < 256 * 3 {
        flat_pal.push(0);
    }

    let file = File::create(path).map_err(|e| format!("create {}: {e}", path.display()))?;
    let mut encoder = gif::Encoder::new(BufWriter::new(file), w, h, &flat_pal).map_err(|e| e.to_string())?;
    encoder.set_repeat(gif::Repeat::Infinite).map_err(|e| e.to_string())?;

    // Fast 5-bit RGB lookup table cache for blazing-fast nearest-color quantization
    let mut lut = vec![0u8; 32 * 32 * 32];
    for r5 in 0..32usize {
        let r = (r5 * 255 / 31) as i32;
        for g5 in 0..32usize {
            let g = (g5 * 255 / 31) as i32;
            for b5 in 0..32usize {
                let b = (b5 * 255 / 31) as i32;
                let mut best_idx = 0u8;
                let mut best_d = i32::MAX;
                for (pi, c) in palette.iter().enumerate() {
                    let dr = r - c[0] as i32;
                    let dg = g - c[1] as i32;
                    let db = b - c[2] as i32;
                    let d = dr * dr * 3 + dg * dg * 4 + db * db * 2;
                    if d < best_d {
                        best_d = d;
                        best_idx = pi as u8;
                    }
                }
                lut[(r5 << 10) | (g5 << 5) | b5] = best_idx;
            }
        }
    }

    let last_idx = frames.len() - 1;
    for (fi, img) in frames.iter().enumerate() {
        let mut indices = Vec::with_capacity((w as usize) * (h as usize));
        for px in img.data.as_chunks::<4>().0 {
            if px[3] < 48 {
                indices.push(255u8);
            } else {
                // Blend partially transparent fringe over deep neutral ink so GIF edges look crisp
                let a = px[3] as f32 / 255.0;
                let r = ((px[0] as f32 * a + 18.0 * (1.0 - a)) as usize).min(255) >> 3;
                let g = ((px[1] as f32 * a + 16.0 * (1.0 - a)) as usize).min(255) >> 3;
                let b = ((px[2] as f32 * a + 28.0 * (1.0 - a)) as usize).min(255) >> 3;
                indices.push(lut[(r << 10) | (g << 5) | b]);
            }
        }
        let mut frame = gif::Frame::from_indexed_pixels(w, h, indices, Some(255));
        frame.delay = if fi == last_idx && hold_last_cs > 0 {
            delay_cs.max(hold_last_cs)
        } else {
            delay_cs
        };
        frame.dispose = gif::DisposalMethod::Background;
        encoder.write_frame(&frame).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn build_median_cut_palette(frames: &[RgbaImage], max_colors: usize) -> Vec<[u8; 3]> {
    let mut samples: Vec<[u8; 3]> = Vec::new();
    for img in frames {
        for (idx, px) in img.data.as_chunks::<4>().0.iter().enumerate() {
            if px[3] >= 64 && (idx % 2 == 0) {
                samples.push([px[0], px[1], px[2]]);
            }
        }
    }
    if samples.is_empty() {
        return vec![[24, 24, 36]; 1];
    }
    let mut buckets: Vec<Vec<[u8; 3]>> = vec![samples];
    while buckets.len() < max_colors {
        let mut best_bi = None;
        let mut best_range = 0i32;
        let mut best_ch = 0usize;
        for (bi, b) in buckets.iter().enumerate() {
            if b.len() < 2 {
                continue;
            }
            let (mut rmin, mut rmax) = (255u8, 0u8);
            let (mut gmin, mut gmax) = (255u8, 0u8);
            let (mut bmin, mut bmax) = (255u8, 0u8);
            for p in b {
                rmin = rmin.min(p[0]); rmax = rmax.max(p[0]);
                gmin = gmin.min(p[1]); gmax = gmax.max(p[1]);
                bmin = bmin.min(p[2]); bmax = bmax.max(p[2]);
            }
            let rr = (rmax - rmin) as i32;
            let gr = (gmax - gmin) as i32;
            let br = (bmax - bmin) as i32;
            let (ch, rng) = if gr >= rr && gr >= br { (1, gr) } else if rr >= br { (0, rr) } else { (2, br) };
            let score = rng * ((b.len() as f32).sqrt() as i32).max(1);
            if score > best_range {
                best_range = score;
                best_bi = Some(bi);
                best_ch = ch;
            }
        }
        let Some(bi) = best_bi else { break; };
        let mut b = buckets.swap_remove(bi);
        b.sort_unstable_by_key(|p| p[best_ch]);
        let mid = b.len() / 2;
        let right = b.split_off(mid);
        buckets.push(b);
        buckets.push(right);
    }
    buckets
        .into_iter()
        .map(|b| {
            let n = b.len().max(1) as u64;
            let (mut sr, mut sg, mut sb) = (0u64, 0u64, 0u64);
            for p in b {
                sr += p[0] as u64;
                sg += p[1] as u64;
                sb += p[2] as u64;
            }
            [(sr / n) as u8, (sg / n) as u8, (sb / n) as u8]
        })
        .collect()
}


