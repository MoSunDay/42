//! Distant Immortal Flank Scenery, Foreground Framing Cliffs & Margin Atmosphere
//! for Stage 2 Character Creation (`ui_creator_backdrop` companion module).

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2};

use crate::ui::ui_login_backdrop::paint_soft_radial_glow;
use crate::ui::ui_login_scenery::{paint_ancient_pine, paint_craggy_peak};

pub(crate) fn paint_distant_immortal_flanks(painter: &Painter, screen: Rect, t: f32, z: f32) {
    let fade = (1.0 - z * 0.78).clamp(0.0, 1.0);
    if fade <= 0.04 {
        return;
    }
    let (w, h) = (screen.width(), screen.height());
    let s = (w.min(h) / 720.0).clamp(0.75, 1.45) * 0.76;
    let sil = Color32::from_rgba_unmultiplied(15, 32, 50, (206.0 * fade) as u8);
    let eave = Color32::from_rgba_unmultiplied(234, 194, 122, (112.0 * fade) as u8);
    let pulse = 0.82 + 0.18 * (t * 2.1).sin();

    // Left scenic window (between left body rail & hero): misty peak + slender 3-tier pagoda + waterfall
    let lx = screen.left() + w * (0.342 - z * 0.07);
    let ly = screen.top() + h * (0.485 + z * 0.12);
    let lprof: &[(f32, f32)] = &[
        (-1.02, 210.0), (-0.74, 118.0), (-0.48, 42.0), (-0.22, 6.0),
        (0.0, 2.0), (0.24, 7.0), (0.50, 48.0), (0.78, 126.0), (1.06, 215.0),
    ];
    paint_craggy_peak(
        painter, lx, ly, screen.bottom() + 2.0, 74.0 * s, s, lprof,
        Color32::from_rgba_unmultiplied(19, 42, 62, (205.0 * fade) as u8),
        Color32::from_rgba_unmultiplied(24, 52, 70, (110.0 * fade) as u8),
    );
    paint_ancient_pine(painter, Pos2::new(lx - 22.0 * s, ly + 18.0 * s), s * 0.78, -1.0, sil);
    // Silver waterfall ribbon
    let wfx = lx + 18.0 * s;
    for k in 0..2 {
        let sh = ((t * 16.0 + k as f32 * 18.0) % 38.0) * s;
        painter.line_segment(
            [Pos2::new(wfx + k as f32 * 2.2 * s, ly + 14.0 * s + sh * 0.2), Pos2::new(wfx + k as f32 * 2.2 * s, ly + 92.0 * s)],
            Stroke::new(1.3 * s, Color32::from_rgba_unmultiplied(186, 232, 242, (58.0 * fade) as u8)),
        );
    }
    for tier in 0..3 {
        let tf = tier as f32;
        let ty = ly - tf * 18.0 * s;
        let bw = (18.0 - tf * 3.4) * s;
        let rw = bw * 1.52;
        painter.rect_filled(Rect::from_min_max(Pos2::new(lx - bw * 0.7, ty - 13.5 * s), Pos2::new(lx + bw * 0.7, ty + 3.0 * s)), 1.0, sil);
        let roof = vec![
            Pos2::new(lx - rw, ty - 14.0 * s), Pos2::new(lx - bw * 0.7, ty - 17.0 * s),
            Pos2::new(lx, ty - 23.0 * s), Pos2::new(lx + bw * 0.7, ty - 17.0 * s),
            Pos2::new(lx + rw, ty - 14.0 * s), Pos2::new(lx + bw * 0.84, ty - 9.0 * s),
            Pos2::new(lx - bw * 0.84, ty - 9.0 * s),
        ];
        painter.add(Shape::convex_polygon(roof, sil, Stroke::new(0.75, eave)));
        let win = Pos2::new(lx, ty - 5.0 * s);
        paint_soft_radial_glow(
            painter, win, 13.0 * s * pulse, 10.0 * s * pulse,
            Color32::from_rgba_unmultiplied(255, 206, 114, (74.0 * fade) as u8),
            Color32::from_rgba_unmultiplied(255, 168, 76, (20.0 * fade) as u8),
        );
        painter.rect_filled(Rect::from_center_size(win, Vec2::new(3.8 * s, 5.0 * s)), 1.0, Color32::from_rgba_unmultiplied(255, 232, 164, (195.0 * fade * pulse) as u8));
    }

    // Right scenic window (between hero & right face rail): cliff spire + ancient pine + cliffside pavilion
    let rx = screen.left() + w * (0.668 + z * 0.07);
    let ry = screen.top() + h * (0.515 + z * 0.12);
    let rprof: &[(f32, f32)] = &[
        (-1.05, 210.0), (-0.72, 114.0), (-0.42, 32.0), (-0.18, 8.0),
        (0.0, 5.0), (0.24, 8.0), (0.52, 44.0), (0.82, 130.0), (1.10, 215.0),
    ];
    paint_craggy_peak(
        painter, rx, ry, screen.bottom() + 2.0, 78.0 * s, s, rprof,
        Color32::from_rgba_unmultiplied(17, 38, 58, (205.0 * fade) as u8),
        Color32::from_rgba_unmultiplied(22, 48, 66, (112.0 * fade) as u8),
    );
    paint_ancient_pine(painter, Pos2::new(rx - 22.0 * s, ry + 12.0 * s), s * 0.85, -1.0, sil);
    let pav = vec![
        Pos2::new(rx - 32.0 * s, ry - 16.0 * s), Pos2::new(rx - 14.0 * s, ry - 20.0 * s),
        Pos2::new(rx, ry - 29.0 * s), Pos2::new(rx + 14.0 * s, ry - 20.0 * s),
        Pos2::new(rx + 32.0 * s, ry - 16.0 * s), Pos2::new(rx + 22.0 * s, ry - 11.0 * s),
        Pos2::new(rx - 22.0 * s, ry - 11.0 * s),
    ];
    painter.add(Shape::convex_polygon(pav, sil, Stroke::new(0.75, eave)));
    for &dx in &[-13.0_f32, 13.0] {
        painter.line_segment([Pos2::new(rx + dx * s, ry - 11.0 * s), Pos2::new(rx + dx * s, ry + 7.0 * s)], Stroke::new(1.8 * s, sil));
        let lp = Pos2::new(rx + dx * 1.52 * s, ry - 9.5 * s);
        paint_soft_radial_glow(
            painter, lp, 12.0 * s * pulse, 12.0 * s * pulse,
            Color32::from_rgba_unmultiplied(255, 166, 98, (88.0 * fade) as u8),
            Color32::from_rgba_unmultiplied(255, 120, 70, (24.0 * fade) as u8),
        );
        painter.circle_filled(lp, 2.2 * s, Color32::from_rgba_unmultiplied(255, 224, 158, (210.0 * fade) as u8));
    }
}


pub(crate) fn paint_lower_framing_cliffs(painter: &Painter, screen: Rect, z: f32) {
    let fade = (1.0 - z * 0.65).clamp(0.25, 1.0);
    let (w, h) = (screen.width(), screen.height());
    let s = (w.min(h) / 720.0).clamp(0.75, 1.45);
    let ink = Color32::from_rgba_unmultiplied(7, 15, 28, (226.0 * fade) as u8);
    let ink_pine = Color32::from_rgba_unmultiplied(11, 22, 38, (205.0 * fade) as u8);
    let left_cliff = vec![
        Pos2::new(screen.left(), screen.bottom()),
        Pos2::new(screen.left(), screen.top() + h * 0.77),
        Pos2::new(screen.left() + w * 0.07, screen.top() + h * 0.82),
        Pos2::new(screen.left() + w * 0.21, screen.bottom()),
    ];
    let right_cliff = vec![
        Pos2::new(screen.right(), screen.bottom()),
        Pos2::new(screen.right() - w * 0.22, screen.bottom()),
        Pos2::new(screen.right() - w * 0.07, screen.top() + h * 0.81),
        Pos2::new(screen.right(), screen.top() + h * 0.76),
    ];
    painter.add(Shape::convex_polygon(left_cliff, ink, Stroke::NONE));
    painter.add(Shape::convex_polygon(right_cliff, ink, Stroke::NONE));
    paint_ancient_pine(painter, Pos2::new(screen.left() + w * 0.04, screen.top() + h * 0.82), s * 1.05, 1.0, ink_pine);
    paint_ancient_pine(painter, Pos2::new(screen.right() - w * 0.04, screen.top() + h * 0.81), s * 1.05, -1.0, ink_pine);
}

/// Paint subtle margin-drifting peach petals, rising spirit motes & matching imperial scroll border
/// on the foreground pass (keeps center portrait corridor 100% unobstructed for face sculpting).
pub(crate) fn paint_creator_foreground_atmosphere(painter: &Painter, screen: Rect, t: f32, zoom: f32) {
    let (w, h) = (screen.width(), screen.height());
    let cx = screen.center().x;
    let clear_rx = w * (0.14 + zoom * 0.11);

    for i in 0..12u32 {
        let fi = i as f32;
        let u = ((fi * 0.193 + t * (0.019 + (i % 3) as f32 * 0.005)) % 1.10) - 0.05;
        let v = ((fi * 0.271 + t * (0.032 + (i % 3) as f32 * 0.008)) % 1.10) - 0.05;
        let pos = Pos2::new(screen.left() + u * w + (t * 1.3 + fi * 2.2).sin() * 12.0, screen.top() + v * h);
        let mask = (((pos.x - cx).abs() - clear_rx * 0.65) / (clear_rx * 0.55)).clamp(0.0, 1.0);
        if mask <= 0.05 { continue; }
        let (sa, ca) = (t * 1.05 + fi * 1.4).sin_cos();
        let (rx, ry) = (4.2 + (i % 3) as f32 * 0.9, 2.0 + (i % 2) as f32 * 0.5);
        let pts = vec![
            pos + Vec2::new(ca * rx, sa * rx), pos + Vec2::new(-sa * ry, ca * ry),
            pos - Vec2::new(ca * rx, sa * rx), pos - Vec2::new(-sa * ry, ca * ry),
        ];
        let alpha = ((if i % 2 == 0 { 132.0 } else { 108.0 }) * mask) as u8;
        let col = if i % 2 == 0 {
            Color32::from_rgba_unmultiplied(255, 198, 210, alpha)
        } else {
            Color32::from_rgba_unmultiplied(255, 228, 224, alpha)
        };
        painter.add(Shape::convex_polygon(pts, col, Stroke::NONE));
    }

    for i in 0..16u32 {
        let fi = i as f32;
        let side = if i % 2 == 0 { -1.0 } else { 1.0 };
        let x = cx + side * (0.17 + ((fi * 0.137) % 0.28)) * w + (t * 0.5 + fi).sin() * 10.0;
        let rise = (fi * 0.23 + t * (0.026 + (i % 4) as f32 * 0.006)) % 1.0;
        let y = screen.bottom() - rise * h * 0.72;
        let alpha = ((rise * std::f32::consts::PI).sin() * 145.0).clamp(0.0, 150.0) as u8;
        let r = 1.4 + (i % 3) as f32 * 0.55;
        let (cr, cg, cb) = if i % 3 == 0 { (128, 232, 216) } else { (255, 224, 146) };
        paint_soft_radial_glow(
            painter, Pos2::new(x, y), r * 4.2, r * 4.2,
            Color32::from_rgba_unmultiplied(cr, cg, cb, alpha / 2),
            Color32::from_rgba_unmultiplied(cr, cg, cb, alpha / 5),
        );
        painter.circle_filled(Pos2::new(x, y), r, Color32::from_rgba_unmultiplied(255, 248, 224, alpha));
    }

    let frame = screen.shrink(10.0);
    let gold_thin = Color32::from_rgba_unmultiplied(223, 179, 84, 44);
    let gold_hi = Color32::from_rgba_unmultiplied(255, 226, 152, 128);
    painter.rect_stroke(frame, 4.0, Stroke::new(1.0, gold_thin), egui::StrokeKind::Inside);
    for (c, sx, sy) in [
        (frame.left_top(), 1.0_f32, 1.0_f32), (frame.right_top(), -1.0, 1.0),
        (frame.left_bottom(), 1.0, -1.0), (frame.right_bottom(), -1.0, -1.0),
    ] {
        painter.line_segment([c, c + Vec2::new(sx * 20.0, 0.0)], Stroke::new(1.6, gold_hi));
        painter.line_segment([c, c + Vec2::new(0.0, sy * 20.0)], Stroke::new(1.6, gold_hi));
        painter.circle_filled(c + Vec2::new(sx * 4.0, sy * 4.0), 1.6, gold_hi);
    }
}
