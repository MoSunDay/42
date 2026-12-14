//! Pure-functional 16x16x16 (256x16 2D-Strip) Guofeng Biome 3D LUT Color Grading generator
//! and GPU texture upload helpers. 100% compatible with Vulkan, Metal, DX12, WebGPU, and WebGL2.

use xianforge_core::BiomeColorGrading;

/// 3D LUT cube resolution per axis (`16 x 16 x 16` -> `256 x 16` RGBA8 2D strip, 16 KiB).
pub const LUT_DIM: u32 = 16;
pub const LUT_WIDTH: u32 = LUT_DIM * LUT_DIM;
pub const LUT_HEIGHT: u32 = LUT_DIM;

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-5)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Pure function: evaluate Guofeng cinematic color grading for a single normalized `[r, g, b]` color.
pub fn grade_rgb_for_biome(rgb: [f32; 3], grading: &BiomeColorGrading) -> [f32; 3] {
    let [mut r, mut g, mut b] = [rgb[0].clamp(0.0, 1.0), rgb[1].clamp(0.0, 1.0), rgb[2].clamp(0.0, 1.0)];

    // 1. Subtle warmth / cool white-balance temperature shift
    let w = grading.warmth.clamp(-0.5, 0.5);
    r = (r * (1.0 + w * 0.24)).clamp(0.0, 1.0);
    g = (g * (1.0 + w * 0.05)).clamp(0.0, 1.0);
    b = (b * (1.0 - w * 0.26)).clamp(0.0, 1.0);

    // 2. Filmic Guofeng S-curve contrast centered cleanly at midtone 0.50
    let c = grading.contrast.clamp(0.7, 1.5);
    let curve = |x: f32| -> f32 {
        let lin = ((x - 0.5) * c + 0.5).clamp(0.0, 1.0);
        let s = x * x * (3.0 - 2.0 * x);
        lerp(lin, s, ((c - 1.0).max(0.0) * 0.65).clamp(0.0, 0.35)).clamp(0.0, 1.0)
    };
    r = curve(r);
    g = curve(g);
    b = curve(b);

    // 3. Luminance-preserving pigment saturation
    let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let sat = grading.saturation.clamp(0.5, 1.6);
    r = (luma + (r - luma) * sat).clamp(0.0, 1.0);
    g = (luma + (g - luma) * sat).clamp(0.0, 1.0);
    b = (luma + (b - luma) * sat).clamp(0.0, 1.0);

    // 4. Shadow / Highlight split toning (cool Song indigo shadows + warm ivory/jade highlights)
    let sh_w = (1.0 - smoothstep(0.08, 0.62, luma)) * 0.55;
    let hi_w = smoothstep(0.42, 0.94, luma) * 0.55;
    let sr = lerp(1.0, grading.tint_shadows[0], sh_w) * lerp(1.0, grading.tint_highlights[0], hi_w);
    let sg = lerp(1.0, grading.tint_shadows[1], sh_w) * lerp(1.0, grading.tint_highlights[1], hi_w);
    let sb = lerp(1.0, grading.tint_shadows[2], sh_w) * lerp(1.0, grading.tint_highlights[2], hi_w);
    r = (r * sr).clamp(0.0, 1.0);
    g = (g * sg).clamp(0.0, 1.0);
    b = (b * sb).clamp(0.0, 1.0);

    // 5. Preset-specific Song-dynasty artistic curve accents
    match grading.lut_preset.as_str() {
        "song_moonlit_ink" => {
            // Silvery celadon moonlight with lifted indigo shadows
            r = (r * 0.88).clamp(0.0, 1.0);
            g = (g * 0.96).clamp(0.0, 1.0);
            b = (b * 1.08 + 0.025 * (1.0 - luma)).clamp(0.0, 1.0);
        }
        "changan_amber_dusk" => {
            // Golden twilight honey highlights & violet-indigo shadow depth
            r = (r * 1.07 + 0.02 * hi_w).clamp(0.0, 1.0);
            g = (g * 0.98).clamp(0.0, 1.0);
            b = (b * 0.89 + 0.02 * sh_w).clamp(0.0, 1.0);
        }
        "mozhu_song_ink" => {
            // Refined mineral-ink celadon patina
            let ink_desat = lerp(1.0, 0.90, 1.0 - luma);
            let l2 = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            r = lerp(l2, r, ink_desat);
            g = (lerp(l2, g, ink_desat) * 1.03).clamp(0.0, 1.0);
            b = (lerp(l2, b, ink_desat) * 1.02).clamp(0.0, 1.0);
        }
        "qingqiu_peach_blossom" => {
            // Soft rosy blossom blush in mid-highlights
            r = (r * 1.04 + 0.015 * hi_w).clamp(0.0, 1.0);
            b = (b * 1.02).clamp(0.0, 1.0);
        }
        "huoshan_magma_crimson" => {
            // Deep obsidian shadows + incandescent vermilion highlights
            r = (r * 1.09).clamp(0.0, 1.0);
            g = (g * 0.94).clamp(0.0, 1.0);
            b = (b * 0.84).clamp(0.0, 1.0);
        }
        "canglan_aqua_palace" | "kunlun_glacial_jade" => {
            // Luminous aquamarine / glacier clarity
            r = (r * 0.92).clamp(0.0, 1.0);
            g = (g * 1.03).clamp(0.0, 1.0);
            b = (b * 1.08).clamp(0.0, 1.0);
        }
        _ => {}
    }

    [r, g, b]
}

/// Pure function: generate an exact 16x16x16 (`256 x 16` RGBA8) identity LUT strip.
pub fn generate_identity_lut_strip() -> Vec<u8> {
    let mut out = vec![0u8; (LUT_WIDTH * LUT_HEIGHT * 4) as usize];
    let inv = 1.0 / (LUT_DIM - 1) as f32;
    for g in 0..LUT_DIM {
        for b in 0..LUT_DIM {
            for r in 0..LUT_DIM {
                let x = b * LUT_DIM + r;
                let idx = ((g * LUT_WIDTH + x) * 4) as usize;
                out[idx] = (r as f32 * inv * 255.0).round() as u8;
                out[idx + 1] = (g as f32 * inv * 255.0).round() as u8;
                out[idx + 2] = (b as f32 * inv * 255.0).round() as u8;
                out[idx + 3] = 255;
            }
        }
    }
    out
}

/// Pure function: generate a 16x16x16 (`256 x 16` RGBA8) 2D-Strip LUT from a declarative `BiomeColorGrading`.
pub fn generate_biome_lut_strip(grading: &BiomeColorGrading) -> Vec<u8> {
    let mut out = vec![0u8; (LUT_WIDTH * LUT_HEIGHT * 4) as usize];
    let inv = 1.0 / (LUT_DIM - 1) as f32;
    for g in 0..LUT_DIM {
        for b in 0..LUT_DIM {
            for r in 0..LUT_DIM {
                let graded = grade_rgb_for_biome([r as f32 * inv, g as f32 * inv, b as f32 * inv], grading);
                let x = b * LUT_DIM + r;
                let idx = ((g * LUT_WIDTH + x) * 4) as usize;
                out[idx] = (graded[0] * 255.0).round().clamp(0.0, 255.0) as u8;
                out[idx + 1] = (graded[1] * 255.0).round().clamp(0.0, 255.0) as u8;
                out[idx + 2] = (graded[2] * 255.0).round().clamp(0.0, 255.0) as u8;
                out[idx + 3] = 255;
            }
        }
    }
    out
}

/// Pure CPU trilinear LUT evaluator matching the WGSL `sample_lut_256x16` shader exactly.
pub fn sample_lut_strip_cpu(strip: &[u8], rgb: [f32; 3]) -> [f32; 3] {
    let max_i = (LUT_DIM - 1) as f32;
    let rf = rgb[0].clamp(0.0, 1.0) * max_i;
    let gf = rgb[1].clamp(0.0, 1.0) * max_i;
    let bf = rgb[2].clamp(0.0, 1.0) * max_i;
    let r0 = (rf.floor() as u32).min(LUT_DIM - 1);
    let r1 = (r0 + 1).min(LUT_DIM - 1);
    let g0 = (gf.floor() as u32).min(LUT_DIM - 1);
    let g1 = (g0 + 1).min(LUT_DIM - 1);
    let b0 = (bf.floor() as u32).min(LUT_DIM - 1);
    let b1 = (b0 + 1).min(LUT_DIM - 1);
    let fr = rf - r0 as f32;
    let fg = gf - g0 as f32;
    let fb = bf - b0 as f32;

    let fetch = |r: u32, g: u32, b: u32| -> [f32; 3] {
        let x = b * LUT_DIM + r;
        let idx = ((g * LUT_WIDTH + x) * 4) as usize;
        [strip[idx] as f32 / 255.0, strip[idx + 1] as f32 / 255.0, strip[idx + 2] as f32 / 255.0]
    };
    let lerp3 = |a: [f32; 3], b: [f32; 3], t: f32| [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)];

    let c000 = fetch(r0, g0, b0);
    let c100 = fetch(r1, g0, b0);
    let c010 = fetch(r0, g1, b0);
    let c110 = fetch(r1, g1, b0);
    let c001 = fetch(r0, g0, b1);
    let c101 = fetch(r1, g0, b1);
    let c011 = fetch(r0, g1, b1);
    let c111 = fetch(r1, g1, b1);

    let c0 = lerp3(lerp3(c000, c100, fr), lerp3(c010, c110, fr), fg);
    let c1 = lerp3(lerp3(c001, c101, fr), lerp3(c011, c111, fr), fg);
    lerp3(c0, c1, fb)
}

pub(super) fn create_lut_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    rgba: &[u8],
) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("guofeng_biome_lut_256x16"),
        size: wgpu::Extent3d { width: LUT_WIDTH, height: LUT_HEIGHT, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    upload_lut_strip(queue, &tex, rgba);
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

pub(super) fn upload_lut_strip(queue: &wgpu::Queue, texture: &wgpu::Texture, rgba: &[u8]) {
    debug_assert_eq!(rgba.len(), (LUT_WIDTH * LUT_HEIGHT * 4) as usize);
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(LUT_WIDTH * 4),
            rows_per_image: Some(LUT_HEIGHT),
        },
        wgpu::Extent3d { width: LUT_WIDTH, height: LUT_HEIGHT, depth_or_array_layers: 1 },
    );
}
