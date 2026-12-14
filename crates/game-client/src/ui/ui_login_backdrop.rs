//! Painterly Pure-Rust `egui` Full-Viewport Xianxia Dawn-Moonlight Panorama Backdrop.
//!
//! Uses smooth per-vertex `egui::Mesh` radial/linear gradients (zero banding, zero hard capsule
//! edges!) to paint an atmospheric Guofeng turn-based MMORPG vista:
//! - 7-stop twilight-indigo to celadon-apricot dawn sky + butter-soft horizon bloom
//! - Twinkling constellation starfield + full moon with exponential radial silk glow
//! - Flying-sword light trails gliding across the misty high peaks
//! - Multi-layer ink-wash celadon mountains with sunlit gilded rim crests
//! - Smooth radial-fade billowing cloud sea (云海仙雾) & subtle imperial scroll framing

use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, Vec2};

use crate::ui::ui_login_scenery::{
    paint_foreground_framing_cliffs, paint_immortal_architecture, paint_petals_and_spirit_motes,
};

/// Paint a silky 2-ring elliptical Gaussian-like radial glow (zero hard concentric ring steps!).
pub(crate) fn paint_soft_radial_glow(
    painter: &Painter,
    center: Pos2,
    rx: f32,
    ry: f32,
    center_col: Color32,
    mid_col: Color32,
) {
    let segs = 28usize;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, center_col);
    for k in 0..segs {
        let a = std::f32::consts::TAU * (k as f32) / (segs as f32);
        let (sa, ca) = a.sin_cos();
        mesh.colored_vertex(Pos2::new(center.x + ca * rx * 0.45, center.y + sa * ry * 0.45), mid_col);
    }
    for k in 0..segs {
        let a = std::f32::consts::TAU * (k as f32) / (segs as f32);
        let (sa, ca) = a.sin_cos();
        mesh.colored_vertex(
            Pos2::new(center.x + ca * rx, center.y + sa * ry),
            Color32::TRANSPARENT,
        );
    }
    let su = segs as u32;
    for k in 0..su {
        let kn = (k + 1) % su;
        let i0 = 1 + k;
        let i1 = 1 + kn;
        let o0 = 1 + su + k;
        let o1 = 1 + su + kn;
        mesh.add_triangle(0, i0, i1);
        mesh.add_triangle(i0, o0, o1);
        mesh.add_triangle(i0, o1, i1);
    }
    painter.add(Shape::mesh(mesh));
}

/// Paint the full-screen animated Guofeng Xianxia login panorama onto the background layer.
pub(crate) fn paint_xianxia_login_backdrop(painter: &Painter, screen: Rect, time_sec: f32) {
    paint_sky_gradient(painter, screen);
    paint_stars_and_moon(painter, screen, time_sec);
    paint_flying_sword_streaks(painter, screen, time_sec);
    paint_mountain_layers(painter, screen);
    paint_cloud_sea(painter, screen, time_sec, 0.65, 16.0, 0.65);
    paint_immortal_architecture(painter, screen, time_sec);
    paint_cloud_sea(painter, screen, time_sec, 0.78, 26.0, 0.92);
    paint_valley_mist_veil(painter, screen);
    paint_foreground_framing_cliffs(painter, screen);
    paint_petals_and_spirit_motes(painter, screen, time_sec);
    paint_scroll_vignette_and_frame(painter, screen);
}

fn paint_sky_gradient(painter: &Painter, screen: Rect) {
    let stops: &[(f32, Color32)] = &[
        (0.00, Color32::from_rgb(5, 11, 26)),
        (0.20, Color32::from_rgb(11, 27, 54)),
        (0.42, Color32::from_rgb(20, 52, 78)),
        (0.60, Color32::from_rgb(42, 84, 100)),
        (0.73, Color32::from_rgb(122, 106, 94)),
        (0.84, Color32::from_rgb(46, 60, 78)),
        (1.00, Color32::from_rgb(9, 18, 32)),
    ];
    let mut mesh = Mesh::default();
    let (x0, x1, y0, h) = (screen.left(), screen.right(), screen.top(), screen.height().max(1.0));
    for (i, &(frac, col)) in stops.iter().enumerate() {
        let y = y0 + h * frac;
        mesh.colored_vertex(Pos2::new(x0, y), col);
        mesh.colored_vertex(Pos2::new(x1, y), col);
        if i > 0 {
            let b = ((i - 1) * 2) as u32;
            mesh.add_triangle(b, b + 1, b + 2);
            mesh.add_triangle(b + 1, b + 3, b + 2);
        }
    }
    painter.add(Shape::mesh(mesh));

    // Silky sunrise apricot-gold valley bloom (zero hard edges!)
    paint_soft_radial_glow(
        painter,
        Pos2::new(screen.center().x, y0 + h * 0.72),
        screen.width() * 0.44,
        h * 0.30,
        Color32::from_rgba_unmultiplied(255, 206, 140, 86),
        Color32::from_rgba_unmultiplied(238, 174, 106, 30),
    );
}

fn paint_stars_and_moon(painter: &Painter, screen: Rect, t: f32) {
    let (w, h) = (screen.width(), screen.height());
    for i in 0..42u32 {
        let h1 = (((i.wrapping_mul(2654435761)) >> 8) & 0xFFFF) as f32 / 65535.0;
        let h2 = (((i.wrapping_mul(1597334677).wrapping_add(1013904223)) >> 8) & 0xFFFF) as f32 / 65535.0;
        let sx = screen.left() + (0.04 + h1 * 0.92) * w;
        let sy = screen.top() + (0.04 + h2 * 0.44) * h;
        let tw = 0.45 + 0.55 * (t * (1.2 + h1 * 1.9) + h2 * 18.0).sin();
        let alpha = (tw * (165.0 - h2 * 95.0)).clamp(16.0, 195.0) as u8;
        let col = if i % 3 == 0 {
            Color32::from_rgba_unmultiplied(255, 236, 188, alpha)
        } else {
            Color32::from_rgba_unmultiplied(212, 234, 255, alpha)
        };
        let r = if i % 8 == 0 { 1.8 } else { 1.0 + h1 * 0.5 };
        painter.circle_filled(Pos2::new(sx, sy), r, col);
    }

    // Silky luminous celestial moon (upper-left anchor, smooth exponential halo!)
    let moon_c = Pos2::new(screen.left() + w * 0.165, screen.top() + h * 0.205);
    let moon_r = w.min(h).clamp(480.0, 1100.0) * 0.052;
    let pulse = 1.0 + 0.03 * (t * 0.9).sin();
    paint_soft_radial_glow(
        painter,
        moon_c,
        moon_r * 4.4 * pulse,
        moon_r * 4.4 * pulse,
        Color32::from_rgba_unmultiplied(255, 240, 198, 96),
        Color32::from_rgba_unmultiplied(255, 224, 158, 26),
    );
    paint_soft_radial_glow(
        painter,
        moon_c,
        moon_r * 1.85,
        moon_r * 1.85,
        Color32::from_rgba_unmultiplied(255, 250, 232, 165),
        Color32::from_rgba_unmultiplied(255, 238, 194, 58),
    );
    painter.circle_filled(moon_c, moon_r, Color32::from_rgb(255, 247, 222));
    painter.circle_filled(
        moon_c + Vec2::new(-moon_r * 0.14, -moon_r * 0.12),
        moon_r * 0.72,
        Color32::from_rgba_unmultiplied(255, 253, 242, 175),
    );
    // Faint drifting cloud wisp partially kissing the lower moon rim for depth
    paint_soft_radial_glow(
        painter,
        moon_c + Vec2::new(moon_r * 0.55 + (t * 4.0).sin() * 6.0, moon_r * 0.78),
        moon_r * 1.9,
        moon_r * 0.42,
        Color32::from_rgba_unmultiplied(150, 188, 206, 56),
        Color32::from_rgba_unmultiplied(150, 188, 206, 20),
    );
}

fn paint_flying_sword_streaks(painter: &Painter, screen: Rect, t: f32) {
    let (w, h) = (screen.width(), screen.height());
    for &(period, offset, y_frac, dir, col_rgb) in &[
        (13.5_f32, 2.0_f32, 0.30_f32, 1.0_f32, (164u8, 236u8, 255u8)),
        (19.0_f32, 9.5_f32, 0.23_f32, -1.0_f32, (255u8, 224u8, 146u8)),
    ] {
        let phase = ((t + offset) % period) / period;
        if phase > 0.36 {
            continue;
        }
        let u = phase / 0.36;
        let x_head = if dir > 0.0 {
            screen.left() + (-0.08 + u * 1.16) * w
        } else {
            screen.left() + (1.08 - u * 1.16) * w
        };
        let y_head = screen.top() + (y_frac + (u - 0.5).powi(2) * 0.05) * h;
        let tail = Pos2::new(x_head - dir * w * 0.12, y_head + 10.0);
        let head = Pos2::new(x_head, y_head);
        let fade = (u * std::f32::consts::PI).sin().clamp(0.0, 1.0);
        painter.line_segment(
            [tail, head],
            Stroke::new(1.5, Color32::from_rgba_unmultiplied(col_rgb.0, col_rgb.1, col_rgb.2, (fade * 72.0) as u8)),
        );
        paint_soft_radial_glow(
            painter,
            head,
            9.0,
            9.0,
            Color32::from_rgba_unmultiplied(255, 250, 232, (fade * 195.0) as u8),
            Color32::from_rgba_unmultiplied(col_rgb.0, col_rgb.1, col_rgb.2, (fade * 65.0) as u8),
        );
    }
}

pub(crate) fn paint_ridge_strip(
    painter: &Painter,
    screen: Rect,
    samples: usize,
    ridge_fn: impl Fn(f32) -> f32,
    top_col: Color32,
    bot_col: Color32,
    rim_col: Option<Color32>,
) {
    let mut mesh = Mesh::default();
    let (x0, w, y0, h, y_bot) = (screen.left(), screen.width(), screen.top(), screen.height(), screen.bottom() + 2.0);
    let mut crest = Vec::with_capacity(samples + 1);
    for i in 0..=samples {
        let u = i as f32 / samples as f32;
        let x = x0 + u * w;
        let y = y0 + ridge_fn(u) * h;
        crest.push(Pos2::new(x, y));
        mesh.colored_vertex(Pos2::new(x, y), top_col);
        mesh.colored_vertex(Pos2::new(x, y_bot), bot_col);
        if i > 0 {
            let b = ((i - 1) * 2) as u32;
            mesh.add_triangle(b, b + 1, b + 2);
            mesh.add_triangle(b + 1, b + 3, b + 2);
        }
    }
    painter.add(Shape::mesh(mesh));
    if let Some(rc) = rim_col {
        painter.add(Shape::line(crest, Stroke::new(1.0, rc)));
    }
}

fn paint_mountain_layers(painter: &Painter, screen: Rect) {
    // Layer 1: Far misty celadon karst peaks
    paint_ridge_strip(
        painter,
        screen,
        84,
        |u| {
            let valley = (-(u - 0.51).powi(2) / 0.085).exp() * 0.09;
            let p1 = (-(u - 0.11).powi(2) / 0.009).exp() * 0.16;
            let p2 = (-(u - 0.29).powi(2) / 0.007).exp() * 0.13;
            let p3 = (-(u - 0.71).powi(2) / 0.008).exp() * 0.16;
            let p4 = (-(u - 0.89).powi(2) / 0.011).exp() * 0.15;
            let crag = (u * 29.0).sin() * 0.013 + (u * 63.0).cos() * 0.006;
            (0.64 + valley - p1 - p2 - p3 - p4 + crag).clamp(0.38, 0.78)
        },
        Color32::from_rgba_unmultiplied(44, 86, 102, 168),
        Color32::from_rgba_unmultiplied(16, 36, 54, 210),
        Some(Color32::from_rgba_unmultiplied(242, 206, 148, 52)),
    );
    // Layer 2: Mid-distance mineral indigo-jade ridges
    paint_ridge_strip(
        painter,
        screen,
        84,
        |u| {
            let valley = (-(u - 0.50).powi(2) / 0.095).exp() * 0.11;
            let p1 = (-(u - 0.07).powi(2) / 0.010).exp() * 0.17;
            let p2 = (-(u - 0.24).powi(2) / 0.006).exp() * 0.12;
            let p3 = (-(u - 0.77).powi(2) / 0.007).exp() * 0.15;
            let p4 = (-(u - 0.94).powi(2) / 0.012).exp() * 0.18;
            let crag = (u * 37.0 + 1.2).sin() * 0.011 + (u * 79.0).cos() * 0.005;
            (0.71 + valley - p1 - p2 - p3 - p4 + crag).clamp(0.44, 0.85)
        },
        Color32::from_rgba_unmultiplied(22, 52, 70, 228),
        Color32::from_rgba_unmultiplied(10, 22, 38, 248),
        Some(Color32::from_rgba_unmultiplied(178, 216, 214, 38)),
    );
}

fn paint_cloud_sea(painter: &Painter, screen: Rect, t: f32, y_frac: f32, speed: f32, opacity_mul: f32) {
    let (w, h) = (screen.width(), screen.height());
    let base_y = screen.top() + h * y_frac;
    let scale = (w / 1280.0).clamp(0.8, 1.5);
    for i in 0..11u32 {
        let fi = i as f32;
        let span = w + 460.0;
        let x = screen.left() - 230.0 + ((fi * 179.0 + t * (speed * (0.42 + (i % 3) as f32 * 0.20))) % span);
        let y = base_y + (fi * 1.9 + t * 0.24).sin() * (h * 0.032);
        let rx = (155.0 + (i % 4) as f32 * 48.0) * scale;
        let ry = rx * 0.27;
        let a_c = ((44.0 + (i % 3) as f32 * 14.0) * opacity_mul) as u8;
        let a_m = a_c / 2;
        let (cr, cg, cb) = if i % 2 == 0 { (236, 222, 198) } else { (166, 208, 222) };
        paint_soft_radial_glow(
            painter,
            Pos2::new(x, y),
            rx,
            ry,
            Color32::from_rgba_unmultiplied(cr, cg, cb, a_c),
            Color32::from_rgba_unmultiplied(cr, cg, cb, a_m),
        );
        paint_soft_radial_glow(
            painter,
            Pos2::new(x + rx * 0.28, y - ry * 0.24),
            rx * 0.68,
            ry * 0.72,
            Color32::from_rgba_unmultiplied(248, 238, 218, (a_c as f32 * 0.72) as u8),
            Color32::from_rgba_unmultiplied(cr, cg, cb, (a_m as f32 * 0.55) as u8),
        );
    }
}

fn paint_valley_mist_veil(painter: &Painter, screen: Rect) {
    let (x0, x1, y0, h) = (screen.left(), screen.right(), screen.top(), screen.height());
    let stops: &[(f32, Color32)] = &[
        (0.56, Color32::TRANSPARENT),
        (0.72, Color32::from_rgba_unmultiplied(154, 186, 196, 36)),
        (0.84, Color32::from_rgba_unmultiplied(186, 178, 166, 28)),
        (0.96, Color32::from_rgba_unmultiplied(12, 24, 40, 88)),
    ];
    let mut mesh = Mesh::default();
    for (i, &(f, col)) in stops.iter().enumerate() {
        let y = y0 + h * f;
        mesh.colored_vertex(Pos2::new(x0, y), col);
        mesh.colored_vertex(Pos2::new(x1, y), col);
        if i > 0 {
            let b = ((i - 1) * 2) as u32;
            mesh.add_triangle(b, b + 1, b + 2);
            mesh.add_triangle(b + 1, b + 3, b + 2);
        }
    }
    painter.add(Shape::mesh(mesh));
}

fn paint_scroll_vignette_and_frame(painter: &Painter, screen: Rect) {
    let paint_v = |r: Rect, c0: Color32, c1: Color32| {
        let mut m = Mesh::default();
        m.colored_vertex(r.left_top(), c0);
        m.colored_vertex(r.right_top(), c0);
        m.colored_vertex(r.left_bottom(), c1);
        m.colored_vertex(r.right_bottom(), c1);
        m.add_triangle(0, 1, 2);
        m.add_triangle(1, 3, 2);
        painter.add(Shape::mesh(m));
    };
    paint_v(
        Rect::from_min_max(screen.left_top(), Pos2::new(screen.right(), screen.top() + 86.0)),
        Color32::from_rgba_unmultiplied(4, 8, 18, 122),
        Color32::TRANSPARENT,
    );
    paint_v(
        Rect::from_min_max(Pos2::new(screen.left(), screen.bottom() - 78.0), screen.right_bottom()),
        Color32::TRANSPARENT,
        Color32::from_rgba_unmultiplied(4, 8, 18, 178),
    );

    let frame = screen.shrink(12.0);
    let gold_thin = Color32::from_rgba_unmultiplied(223, 179, 84, 56);
    let gold_hi = Color32::from_rgba_unmultiplied(255, 226, 152, 142);
    painter.rect_stroke(frame, 4.0, Stroke::new(1.0, gold_thin), egui::StrokeKind::Inside);
    let arm = 22.0_f32;
    for (c, sx, sy) in [
        (frame.left_top(), 1.0_f32, 1.0_f32),
        (frame.right_top(), -1.0, 1.0),
        (frame.left_bottom(), 1.0, -1.0),
        (frame.right_bottom(), -1.0, -1.0),
    ] {
        painter.line_segment([c, c + Vec2::new(sx * arm, 0.0)], Stroke::new(1.8, gold_hi));
        painter.line_segment([c, c + Vec2::new(0.0, sy * arm)], Stroke::new(1.8, gold_hi));
        let inner = c + Vec2::new(sx * 5.0, sy * 5.0);
        painter.line_segment([inner, inner + Vec2::new(sx * 10.0, 0.0)], Stroke::new(0.9, gold_thin));
        painter.line_segment([inner, inner + Vec2::new(0.0, sy * 10.0)], Stroke::new(0.9, gold_thin));
        painter.circle_filled(c + Vec2::new(sx * 4.0, sy * 4.0), 1.8, gold_hi);
    }
}
