//! Adaptive 12-family Creature Portrait Framing & 360-Degree Daoist Stage Turntable Renderer.
//!
//! Eliminates clipped wings/antlers/shells on wide or sinuous creatures by accounting for full
//! 3D rest bounds (`span_x`, `span_y`, `span_z`) and natural 3/4 camera angles per body plan.
//! Pure functional, zero GPU readback stalls (Native + WebGL2/WASM identical).

use game_data::Grade;
use xianforge_core::core::ir::AssetModel;
use xianforge_core::core::math3d::{transform_normal_mat3, Mat4, Vec3};
use xianforge_core::RgbaImage;

use crate::assets::catalog::AssetCatalog;
use crate::rendering::portrait_raster::shade_portrait_fragment_pub;
use crate::rendering::portrait_studio::{portrait_light_rig, PortraitFraming, PortraitTheme};

/// Body-plan silhouette class derived from creature blueprint ID & rest bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PetBodySilhouette {
    RoundWisp,
    WingedAvian,
    QuadrupedBeast,
    ArmoredTurtle,
    SinuousDragon,
    HumanoidSpirit,
    GuardianGolem,
}

/// Classify any of the 32 creature models into its natural photographic framing family.
pub fn classify_pet_silhouette(model: &AssetModel) -> PetBodySilhouette {
    let id = model.asset_id.as_str();
    if id.contains("phoenix") || id.contains("crane") || id.contains("roc") || id.contains("finch") {
        PetBodySilhouette::WingedAvian
    } else if id.contains("turtle") || id.contains("dahaigui") || id.contains("yuan") || id.contains("ao") {
        PetBodySilhouette::ArmoredTurtle
    } else if id.contains("long") || id.contains("jiao") || id.contains("serpent") || id.contains("koi") {
        PetBodySilhouette::SinuousDragon
    } else if id.contains("golem") || id.contains("bronze") || id.contains("idol") {
        PetBodySilhouette::GuardianGolem
    } else if id.contains("fairy")
        || id.contains("mermaid")
        || id.contains("boy")
        || id.contains("envoy")
        || id.contains("jianzhong")
    {
        PetBodySilhouette::HumanoidSpirit
    } else if id.contains("paopao") || id.contains("dew") || id.contains("baicao") || id.contains("bagua") {
        PetBodySilhouette::RoundWisp
    } else {
        PetBodySilhouette::QuadrupedBeast
    }
}

/// Compute aspect-safe natural 3/4 portrait framing tailored to each creature's 3D silhouette.
pub fn portrait_framing_for_creature(model: &AssetModel) -> PortraitFraming {
    let (bmin, bmax) = model.rest_bounds();
    let span_x = (bmax.x - bmin.x).abs().max(0.25);
    let span_y = (bmax.y - bmin.y).abs().max(0.45);
    let span_z = (bmax.z - bmin.z).abs().max(0.25);
    let horiz_span = span_x.hypot(span_z) * 0.72;

    let (yaw_deg, pitch_deg, y_focus_frac, base_half_h): (f32, f32, f32, f32) = match classify_pet_silhouette(model) {
        PetBodySilhouette::RoundWisp => (18.0, 7.5, 0.52, 0.62),
        PetBodySilhouette::WingedAvian => (26.0, 10.5, 0.56, 0.58),
        PetBodySilhouette::QuadrupedBeast => (30.0, 11.0, 0.54, 0.56),
        PetBodySilhouette::ArmoredTurtle => (32.0, 17.5, 0.48, 0.58),
        PetBodySilhouette::SinuousDragon => (24.0, 9.0, 0.55, 0.58),
        PetBodySilhouette::HumanoidSpirit => (18.0, 6.5, 0.54, 0.58),
        PetBodySilhouette::GuardianGolem => (22.0, 8.5, 0.58, 0.54),
    };

    // Ensure wide wings, tails, antlers & shells fit comfortably inside the portrait medallion
    let horiz_need = (horiz_span * 0.56) / span_y;
    let half_h_frac = base_half_h.max(horiz_need).clamp(0.44, 0.96);

    PortraitFraming {
        yaw_deg,
        pitch_deg,
        y_focus_frac,
        half_h_frac,
    }
}

/// Render a transparent-background 360-degree rotatable 3D creature figure with soft pedestal shadow
/// for live interactive inspection inside the Daoist Formation Stage (`stage_panel.rs`).
pub fn render_pet_stage_turntable_rgba(
    catalog: &AssetCatalog,
    asset_id: &str,
    grade: Grade,
    yaw_deg: f32,
    size: u32,
) -> Result<RgbaImage, String> {
    let model = catalog
        .compile_visual_with_grade(asset_id, grade)
        .or_else(|_| catalog.compile_visual(asset_id))?;
    Ok(render_model_turntable_rgba(&model, PortraitTheme::SpiritPet(grade), yaw_deg, size))
}

/// Pure synchronous 3-point shaded transparent-alpha 360° turntable rasterizer for any `AssetModel`.
pub fn render_model_turntable_rgba(
    model: &AssetModel,
    theme: PortraitTheme,
    yaw_deg: f32,
    size: u32,
) -> RgbaImage {
    let sz = size.clamp(64, 384);
    let (w, h) = (sz as usize, sz as usize);
    let mut img = RgbaImage::new(sz, sz);

    let parts = model.posed_parts(Some("idle"), 0);
    let (bmin, bmax) = model.rest_bounds();
    let span_x = (bmax.x - bmin.x).abs().max(0.30);
    let span_y = (bmax.y - bmin.y).abs().max(0.45);
    let span_z = (bmax.z - bmin.z).abs().max(0.30);

    let center = Vec3::new(
        (bmin.x + bmax.x) * 0.5,
        bmin.y + span_y * 0.50,
        (bmin.z + bmax.z) * 0.5,
    );
    let max_rad = (span_y * 0.56).max(span_x.hypot(span_z) * 0.44).max(0.32);

    let pitch = match classify_pet_silhouette(model) {
        PetBodySilhouette::ArmoredTurtle => 16.0,
        PetBodySilhouette::QuadrupedBeast => 12.0,
        _ => 10.0,
    };
    let view = Mat4::isometric_camera(yaw_deg, pitch, center, 10.0);
    let v_nm = view.normal_matrix();
    let (half_w, half_h) = (w as f32 * 0.5, h as f32 * 0.5);
    let scale = (half_h * 0.84) / max_rad;
    let rig = portrait_light_rig(theme);

    // Paint subtle translucent grounding contact shadow ellipse near bottom of pedestal
    let sh_cy = h as f32 * 0.83;
    let sh_rx = w as f32 * 0.28;
    let sh_ry = h as f32 * 0.065;
    for py in 0..h {
        let dy = (py as f32 - sh_cy) / sh_ry;
        if dy.abs() > 1.2 {
            continue;
        }
        for px in 0..w {
            let dx = (px as f32 - half_w) / sh_rx;
            let d2 = dx * dx + dy * dy;
            if d2 < 1.0 {
                let a = ((1.0 - d2).powf(1.8) * 110.0) as u8;
                let off = (py * w + px) * 4;
                img.data[off] = 6;
                img.data[off + 1] = 12;
                img.data[off + 2] = 20;
                img.data[off + 3] = a;
            }
        }
    }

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
            let (sx0, sy0) = (half_w + p0.x * scale, half_h * 0.96 - p0.y * scale);
            let (sx1, sy1) = (half_w + p1.x * scale, half_h * 0.96 - p1.y * scale);
            let (sx2, sy2) = (half_w + p2.x * scale, half_h * 0.96 - p2.y * scale);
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
                    if opacity >= 0.90 {
                        z_buf[idx] = z;
                        fg_mask[idx] = 1;
                    }
                    let n = (n0 * w0 + n1 * w1 + n2 * w2).normalized();
                    let alb = c0 * w0 + c1 * w1 + c2 * w2;
                    let c = shade_portrait_fragment_pub(
                        alb,
                        n,
                        part.material.shader,
                        part.material.roughness,
                        part.material.metallic,
                        part.material.emissive,
                        part.material.unlit,
                        &rig,
                    );
                    let off = idx * 4;
                    if opacity >= 0.99 {
                        img.data[off] = (c.x * 255.0) as u8;
                        img.data[off + 1] = (c.y * 255.0) as u8;
                        img.data[off + 2] = (c.z * 255.0) as u8;
                        img.data[off + 3] = 255;
                    } else {
                        let a = opacity;
                        let dst_a = img.data[off + 3] as f32 / 255.0;
                        let out_a = (a + dst_a * (1.0 - a)).clamp(0.0, 1.0);
                        if out_a > 1e-4 {
                            img.data[off] = (((c.x * a + (img.data[off] as f32 / 255.0) * dst_a * (1.0 - a)) / out_a) * 255.0) as u8;
                            img.data[off + 1] = (((c.y * a + (img.data[off + 1] as f32 / 255.0) * dst_a * (1.0 - a)) / out_a) * 255.0) as u8;
                            img.data[off + 2] = (((c.z * a + (img.data[off + 2] as f32 / 255.0) * dst_a * (1.0 - a)) / out_a) * 255.0) as u8;
                            img.data[off + 3] = (out_a * 255.0) as u8;
                        }
                    }
                }
            }
        }
    }

    // Crisp dark-ink outline around transparent silhouette so pet reads cleanly on glowing stages
    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let idx = y * w + x;
            if fg_mask[idx] == 0
                && (fg_mask[idx - 1] == 1
                    || fg_mask[idx + 1] == 1
                    || fg_mask[idx - w] == 1
                    || fg_mask[idx + w] == 1)
            {
                let off = idx * 4;
                img.data[off] = 18;
                img.data[off + 1] = 22;
                img.data[off + 2] = 36;
                img.data[off + 3] = img.data[off + 3].max(175);
            }
        }
    }
    img
}
