//! Organic Shanshui Immortal Peaks, Flying-Eave Pagoda, Ancient Pines & Ambient Particles.
//!
//! Companion module to `ui_login_backdrop` rendering craggy gradient-shaded karst peaks (zero
//! blocky trapezoids), curved flying-eave Chinese pagoda & pavilion with soft radial lantern glow,
//! silhouette welcoming pines, drifting peach-blossom petals, and rising golden spirit motes.

use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, Vec2};

use crate::ui::ui_login_backdrop::paint_soft_radial_glow;

/// Paint an organic multi-point karst mountain spire fading smoothly into the valley mist below.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_craggy_peak(
    painter: &Painter,
    cx: f32,
    summit_y: f32,
    bottom_y: f32,
    half_w: f32,
    s: f32,
    profile: &[(f32, f32)],
    top_col: Color32,
    bot_col: Color32,
) {
    let mut mesh = Mesh::default();
    for (i, &(nx, ny)) in profile.iter().enumerate() {
        let x = cx + nx * half_w;
        let y = summit_y + ny * s;
        mesh.colored_vertex(Pos2::new(x, y), top_col);
        mesh.colored_vertex(Pos2::new(x, bottom_y), bot_col);
        if i > 0 {
            let b = ((i - 1) * 2) as u32;
            mesh.add_triangle(b, b + 1, b + 2);
            mesh.add_triangle(b + 1, b + 3, b + 2);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Paint a stylized Guofeng ink-wash ancient welcoming pine (迎客古松) clinging to a mountain cliff.
pub(crate) fn paint_ancient_pine(painter: &Painter, root: Pos2, s: f32, dir: f32, col: Color32) {
    let p1 = root + Vec2::new(dir * 12.0 * s, -16.0 * s);
    let p2 = root + Vec2::new(dir * 28.0 * s, -26.0 * s);
    let p3 = root + Vec2::new(dir * 46.0 * s, -22.0 * s);
    painter.line_segment([root, p1], Stroke::new(3.6 * s, col));
    painter.line_segment([p1, p2], Stroke::new(2.8 * s, col));
    painter.line_segment([p2, p3], Stroke::new(2.0 * s, col));
    for &(dx, dy, rx, ry) in &[
        (16.0, -24.0, 17.0, 5.5),
        (32.0, -31.0, 21.0, 6.2),
        (48.0, -25.0, 16.0, 5.0),
        (8.0, -18.0, 12.0, 4.5),
    ] {
        let c = root + Vec2::new(dir * dx * s, dy * s);
        painter.rect_filled(Rect::from_center_size(c, Vec2::new(rx * 2.0 * s, ry * 2.0 * s)), ry * s, col);
    }
}

/// Paint left cliffside 3-tier flying-eave immortal pagoda + waterfall and right pine-cliff pavilion.
pub(crate) fn paint_immortal_architecture(painter: &Painter, screen: Rect, t: f32) {
    let (w, h) = (screen.width(), screen.height());
    let s = (w.min(h) / 720.0).clamp(0.75, 1.45);
    let sil = Color32::from_rgba_unmultiplied(12, 24, 40, 242);
    let eave_hi = Color32::from_rgba_unmultiplied(235, 192, 114, 138);
    let lantern_pulse = 0.80 + 0.20 * (t * 2.3).sin();

    // Left organic karst spire supporting the 3-tier immortal pagoda
    let lx = screen.left() + w * 0.145;
    let ly = screen.top() + h * 0.565;
    let left_profile: &[(f32, f32)] = &[
        (-1.05, 195.0), (-0.82, 112.0), (-0.64, 72.0), (-0.48, 38.0),
        (-0.34, 14.0), (-0.18, 4.0), (0.0, 2.0), (0.20, 4.0),
        (0.36, 18.0), (0.50, 52.0), (0.68, 92.0), (0.92, 148.0), (1.12, 205.0),
    ];
    paint_craggy_peak(
        painter,
        lx,
        ly,
        screen.bottom() + 2.0,
        104.0 * s,
        s,
        left_profile,
        Color32::from_rgba_unmultiplied(15, 32, 50, 242),
        Color32::from_rgba_unmultiplied(24, 48, 66, 145),
    );
    paint_ancient_pine(painter, Pos2::new(lx - 34.0 * s, ly + 18.0 * s), s * 0.85, -1.0, sil);

    // Silver-jade waterfall cascading down the right cliff face into the cloud sea
    let wf_x = lx + 28.0 * s;
    for k in 0..3 {
        let shift = ((t * 18.0 + k as f32 * 16.0) % 44.0) * s;
        painter.line_segment(
            [
                Pos2::new(wf_x + k as f32 * 2.4 * s, ly + 14.0 * s + shift * 0.25),
                Pos2::new(wf_x + k as f32 * 2.4 * s, ly + 105.0 * s),
            ],
            Stroke::new(1.5 * s, Color32::from_rgba_unmultiplied(186, 232, 242, 68)),
        );
    }
    paint_soft_radial_glow(
        painter,
        Pos2::new(wf_x + 3.0 * s, ly + 106.0 * s),
        26.0 * s,
        12.0 * s,
        Color32::from_rgba_unmultiplied(208, 238, 245, 78),
        Color32::from_rgba_unmultiplied(178, 218, 232, 28),
    );

    // Three curved flying-eave pagoda tiers with soft golden lantern windows
    for tier in 0..3 {
        let tf = tier as f32;
        let ty = ly - tf * 21.0 * s;
        let bw = (22.0 - tf * 4.2) * s;
        let rw = bw * 1.54;
        let body = Rect::from_min_max(Pos2::new(lx - bw * 0.72, ty - 16.0 * s), Pos2::new(lx + bw * 0.72, ty + 4.0 * s));
        painter.rect_filled(body, 1.0, sil);
        let roof = vec![
            Pos2::new(lx - rw, ty - 16.5 * s),
            Pos2::new(lx - bw * 0.72, ty - 20.0 * s),
            Pos2::new(lx, ty - 27.5 * s),
            Pos2::new(lx + bw * 0.72, ty - 20.0 * s),
            Pos2::new(lx + rw, ty - 16.5 * s),
            Pos2::new(lx + bw * 0.86, ty - 11.0 * s),
            Pos2::new(lx - bw * 0.86, ty - 11.0 * s),
        ];
        painter.add(Shape::convex_polygon(roof, sil, Stroke::new(0.85, eave_hi)));
        let win = Pos2::new(lx, ty - 6.0 * s);
        paint_soft_radial_glow(
            painter,
            win,
            18.0 * s * lantern_pulse,
            14.0 * s * lantern_pulse,
            Color32::from_rgba_unmultiplied(255, 206, 114, 92),
            Color32::from_rgba_unmultiplied(255, 168, 76, 26),
        );
        painter.rect_filled(
            Rect::from_center_size(win, Vec2::new(4.8 * s, 6.4 * s)),
            1.0,
            Color32::from_rgba_unmultiplied(255, 232, 164, (232.0 * lantern_pulse) as u8),
        );
    }
    painter.line_segment(
        [Pos2::new(lx, ly - 69.0 * s), Pos2::new(lx, ly - 86.0 * s)],
        Stroke::new(1.8 * s, Color32::from_rgba_unmultiplied(248, 212, 128, 210)),
    );

    // Right organic cliff spire + sweeping pavilion + welcoming ancient pine + warm lanterns
    let rx = screen.left() + w * 0.862;
    let ry = screen.top() + h * 0.602;
    let right_profile: &[(f32, f32)] = &[
        (-1.12, 200.0), (-0.86, 132.0), (-0.62, 74.0), (-0.42, 26.0),
        (-0.24, 9.0), (0.0, 6.0), (0.28, 8.0), (0.48, 28.0),
        (0.72, 78.0), (0.96, 145.0), (1.18, 205.0),
    ];
    paint_craggy_peak(
        painter,
        rx,
        ry,
        screen.bottom() + 2.0,
        112.0 * s,
        s,
        right_profile,
        Color32::from_rgba_unmultiplied(13, 28, 44, 242),
        Color32::from_rgba_unmultiplied(20, 40, 58, 150),
    );
    paint_ancient_pine(painter, Pos2::new(rx - 30.0 * s, ry + 12.0 * s), s * 0.95, -1.0, sil);

    let pav_roof = vec![
        Pos2::new(rx - 40.0 * s, ry - 20.0 * s),
        Pos2::new(rx - 18.0 * s, ry - 25.0 * s),
        Pos2::new(rx, ry - 36.0 * s),
        Pos2::new(rx + 18.0 * s, ry - 25.0 * s),
        Pos2::new(rx + 40.0 * s, ry - 20.0 * s),
        Pos2::new(rx + 28.0 * s, ry - 14.0 * s),
        Pos2::new(rx - 28.0 * s, ry - 14.0 * s),
    ];
    painter.add(Shape::convex_polygon(pav_roof, sil, Stroke::new(0.85, eave_hi)));
    for &dx in &[-17.0_f32, 17.0] {
        painter.line_segment(
            [Pos2::new(rx + dx * s, ry - 14.0 * s), Pos2::new(rx + dx * s, ry + 8.0 * s)],
            Stroke::new(2.2 * s, sil),
        );
        let lpos = Pos2::new(rx + dx * 1.55 * s, ry - 12.0 * s);
        paint_soft_radial_glow(
            painter,
            lpos,
            16.0 * s * lantern_pulse,
            16.0 * s * lantern_pulse,
            Color32::from_rgba_unmultiplied(255, 162, 92, 108),
            Color32::from_rgba_unmultiplied(255, 118, 68, 30),
        );
        painter.circle_filled(lpos, 2.8 * s, Color32::from_rgb(255, 220, 152));
    }
}

/// Paint organic dark-ink framing cliffs & pine silhouettes anchoring bottom corners.
pub(crate) fn paint_foreground_framing_cliffs(painter: &Painter, screen: Rect) {
    let (w, h) = (screen.width(), screen.height());
    let s = (w.min(h) / 720.0).clamp(0.75, 1.45);
    let ink = Color32::from_rgba_unmultiplied(6, 13, 25, 238);
    let ink_soft = Color32::from_rgba_unmultiplied(10, 20, 36, 222);

    let left_cliff = vec![
        Pos2::new(screen.left(), screen.bottom()),
        Pos2::new(screen.left(), screen.top() + h * 0.72),
        Pos2::new(screen.left() + w * 0.06, screen.top() + h * 0.77),
        Pos2::new(screen.left() + w * 0.13, screen.top() + h * 0.83),
        Pos2::new(screen.left() + w * 0.25, screen.bottom()),
    ];
    let right_cliff = vec![
        Pos2::new(screen.right(), screen.bottom()),
        Pos2::new(screen.right() - w * 0.26, screen.bottom()),
        Pos2::new(screen.right() - w * 0.13, screen.top() + h * 0.82),
        Pos2::new(screen.right() - w * 0.05, screen.top() + h * 0.76),
        Pos2::new(screen.right(), screen.top() + h * 0.70),
    ];
    painter.add(Shape::convex_polygon(left_cliff, ink, Stroke::NONE));
    painter.add(Shape::convex_polygon(right_cliff, ink, Stroke::NONE));
    paint_ancient_pine(painter, Pos2::new(screen.left() + w * 0.04, screen.top() + h * 0.78), s * 1.15, 1.0, ink_soft);
    paint_ancient_pine(painter, Pos2::new(screen.right() - w * 0.04, screen.top() + h * 0.77), s * 1.15, -1.0, ink_soft);
}

/// Paint softly drifting peach-blossom petals and rising golden/jade spirit motes.
pub(crate) fn paint_petals_and_spirit_motes(painter: &Painter, screen: Rect, t: f32) {
    let (w, h) = (screen.width(), screen.height());
    for i in 0..18u32 {
        let fi = i as f32;
        let u = ((fi * 0.173 + t * (0.022 + (i % 4) as f32 * 0.005)) % 1.12) - 0.06;
        let v = ((fi * 0.291 + t * (0.036 + (i % 3) as f32 * 0.009)) % 1.12) - 0.06;
        let sway = (t * 1.4 + fi * 2.1).sin() * 14.0;
        let pos = Pos2::new(screen.left() + u * w + sway, screen.top() + v * h);
        let (sa, ca) = (t * 1.1 + fi * 1.3).sin_cos();
        let rx = 4.5 + (i % 3) as f32 * 1.1;
        let ry = 2.2 + (i % 2) as f32 * 0.6;
        let pts = vec![
            pos + Vec2::new(ca * rx, sa * rx),
            pos + Vec2::new(-sa * ry, ca * ry),
            pos - Vec2::new(ca * rx, sa * rx),
            pos - Vec2::new(-sa * ry, ca * ry),
        ];
        let col = if i % 2 == 0 {
            Color32::from_rgba_unmultiplied(255, 196, 206, 150)
        } else {
            Color32::from_rgba_unmultiplied(255, 228, 224, 126)
        };
        painter.add(Shape::convex_polygon(pts, col, Stroke::NONE));
    }

    for i in 0..24u32 {
        let fi = i as f32;
        let x = screen.left() + (((fi * 0.137 + 0.05) % 0.90) + (t * 0.4 + fi).sin() * 0.015) * w;
        let rise = (fi * 0.21 + t * (0.028 + (i % 4) as f32 * 0.007)) % 1.0;
        let y = screen.bottom() - rise * h * 0.68;
        let alpha = ((rise * std::f32::consts::PI).sin() * 165.0).clamp(0.0, 175.0) as u8;
        let r = 1.5 + (i % 3) as f32 * 0.65;
        let (cr, cg, cb) = if i % 3 == 0 { (134, 232, 214) } else { (255, 226, 148) };
        paint_soft_radial_glow(
            painter,
            Pos2::new(x, y),
            r * 4.5,
            r * 4.5,
            Color32::from_rgba_unmultiplied(cr, cg, cb, alpha / 2),
            Color32::from_rgba_unmultiplied(cr, cg, cb, alpha / 5),
        );
        painter.circle_filled(Pos2::new(x, y), r, Color32::from_rgba_unmultiplied(255, 248, 224, alpha));
    }
}
