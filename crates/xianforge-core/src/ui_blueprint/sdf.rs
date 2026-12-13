//! Pure-Rust anti-aliased 2D SDF primitives shared across declarative Guofeng UI renderers.

use crate::core::math3d::Vec3;
use crate::image::RgbaImage;

#[inline]
pub(super) fn to_rgba(c: Vec3, a: u8) -> [u8; 4] {
    [
        (c.x.clamp(0.0, 1.0) * 255.0).round() as u8,
        (c.y.clamp(0.0, 1.0) * 255.0).round() as u8,
        (c.z.clamp(0.0, 1.0) * 255.0).round() as u8,
        a,
    ]
}

#[inline]
pub(super) fn sd_rounded_box(px: f32, py: f32, half_w: f32, half_h: f32, r: f32) -> f32 {
    let qx = px.abs() - (half_w - r);
    let qy = py.abs() - (half_h - r);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
}

#[inline]
pub(super) fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = (bax * bax + bay * bay).max(1e-6);
    let h = ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0);
    ((pax - bax * h).powi(2) + (pay - bay * h).powi(2)).sqrt()
}

pub(super) fn draw_aa_circle(img: &mut RgbaImage, cx: f32, cy: f32, r: f32, rgba: [u8; 4]) {
    let x0 = (cx - r - 2.0).floor().max(0.0) as i32;
    let y0 = (cy - r - 2.0).floor().max(0.0) as i32;
    let x1 = (cx + r + 2.0).ceil().min(img.width as f32 - 1.0) as i32;
    let y1 = (cy + r + 2.0).ceil().min(img.height as f32 - 1.0) as i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt() - r;
            let cov = (0.75 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                let a = ((rgba[3] as f32) * cov).round() as u8;
                img.blend_pixel(x, y, [rgba[0], rgba[1], rgba[2], a]);
            }
        }
    }
}

pub(super) fn draw_aa_ring(
    img: &mut RgbaImage,
    cx: f32,
    cy: f32,
    r: f32,
    half_thick: f32,
    rgba: [u8; 4],
) {
    let x0 = (cx - r - half_thick - 2.0).floor().max(0.0) as i32;
    let y0 = (cy - r - half_thick - 2.0).floor().max(0.0) as i32;
    let x1 = (cx + r + half_thick + 2.0).ceil().min(img.width as f32 - 1.0) as i32;
    let y1 = (cy + r + half_thick + 2.0).ceil().min(img.height as f32 - 1.0) as i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = (((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt() - r)
                .abs()
                - half_thick;
            let cov = (0.75 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                let a = ((rgba[3] as f32) * cov).round() as u8;
                img.blend_pixel(x, y, [rgba[0], rgba[1], rgba[2], a]);
            }
        }
    }
}

pub(super) fn draw_aa_capsule(
    img: &mut RgbaImage,
    ax: f32,
    ay: f32,
    bx: f32,
    by: f32,
    radius: f32,
    rgba: [u8; 4],
) {
    let x0 = (ax.min(bx) - radius - 2.0).floor().max(0.0) as i32;
    let y0 = (ay.min(by) - radius - 2.0).floor().max(0.0) as i32;
    let x1 = (ax.max(bx) + radius + 2.0).ceil().min(img.width as f32 - 1.0) as i32;
    let y1 = (ay.max(by) + radius + 2.0).ceil().min(img.height as f32 - 1.0) as i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = sd_segment(x as f32 + 0.5, y as f32 + 0.5, ax, ay, bx, by) - radius;
            let cov = (0.75 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                let a = ((rgba[3] as f32) * cov).round() as u8;
                img.blend_pixel(x, y, [rgba[0], rgba[1], rgba[2], a]);
            }
        }
    }
}

pub(super) fn draw_aa_diamond(
    img: &mut RgbaImage,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    rgba: [u8; 4],
) {
    let x0 = (cx - rx - 2.0).floor().max(0.0) as i32;
    let y0 = (cy - ry - 2.0).floor().max(0.0) as i32;
    let x1 = (cx + rx + 2.0).ceil().min(img.width as f32 - 1.0) as i32;
    let y1 = (cy + ry + 2.0).ceil().min(img.height as f32 - 1.0) as i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let dx = (x as f32 + 0.5 - cx).abs() / rx.max(1.0);
            let dy = (y as f32 + 0.5 - cy).abs() / ry.max(1.0);
            let d = (dx + dy - 1.0) * rx.min(ry) * 0.7;
            let cov = (0.75 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                let a = ((rgba[3] as f32) * cov).round() as u8;
                img.blend_pixel(x, y, [rgba[0], rgba[1], rgba[2], a]);
            }
        }
    }
}
