//! Painterly Pure-Rust `egui` Xianxia Character Creator Panorama Backdrop (云海仙台 · 月照仙峰).
//!
//! Shares the exact atmospheric twilight-indigo & celadon-apricot dawn palette of the login screen
//! (`ui_login_backdrop`), tailored specifically for 3D character inspection & face sculpting:
//! - Luminous full moon positioned cleanly above the left body rail + soft diagonal light shafts
//! - Open misty valley behind the center hero corridor (zero vertical pillars or glare behind head!)
//! - Parallax multi-layer celadon ink-wash mountains + distant pagoda/waterfall & pine pavilion
//! - Smooth close-up atmospheric depth-of-field veil & hero silhouette rim separation
//! - Camera-projected Floating White-Jade & Celadon Lotus Terrace (`ui_creator_stage`)

use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, Vec2};

use crate::ui::ui_creator_stage::{paint_creator_jade_terrace, CreatorStageMetrics};
use crate::ui::ui_login_backdrop::{paint_ridge_strip, paint_soft_radial_glow};
use crate::ui::ui_creator_scenery::{paint_distant_immortal_flanks, paint_lower_framing_cliffs};

/// Paint the full-viewport animated Xianxia character creator stage behind the 3D hero.
pub fn paint_xianxia_creator_backdrop(
    painter: &Painter,
    screen: Rect,
    m: &CreatorStageMetrics,
) {
    let z = m.zoom.clamp(0.0, 1.0);
    let t = m.time_sec;

    paint_creator_sky(painter, screen, z);
    paint_stars_moon_and_rays(painter, screen, t, z);
    paint_distant_cranes_and_swords(painter, screen, t, z);
    paint_parallax_mountains(painter, screen, z);
    paint_distant_immortal_flanks(painter, screen, t, z);
    paint_cloud_sea_layer(painter, screen, t, 0.66 + z * 0.14, 15.0, 0.66 * (1.0 - z * 0.25));
    paint_cloud_sea_layer(painter, screen, t, 0.79 + z * 0.15, 24.0, 0.88 * (1.0 - z * 0.30));
    paint_closeup_dof_and_hero_aura(painter, screen, m);
    paint_creator_jade_terrace(painter, screen, m);
    paint_lower_framing_cliffs(painter, screen, z);
}

fn paint_creator_sky(painter: &Painter, screen: Rect, z: f32) {
    // Shift horizon subtly lower on close-up so portrait sits cleanly in calm celestial twilight
    let shift = z * 0.08;
    let stops: &[(f32, Color32)] = &[
        (0.00, Color32::from_rgb(6, 14, 32)),
        (0.20, Color32::from_rgb(13, 32, 60)),
        (0.42, Color32::from_rgb(24, 58, 84)),
        ((0.60 + shift).min(0.76), Color32::from_rgb(44, 88, 106)),
        ((0.73 + shift).min(0.88), Color32::from_rgb(112, 104, 96)),
        ((0.85 + shift).min(0.95), Color32::from_rgb(38, 56, 76)),
        (1.00, Color32::from_rgb(10, 20, 36)),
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

    // Warm apricot-gold dawn horizon glow cradled in the lower valley
    paint_soft_radial_glow(
        painter,
        Pos2::new(screen.center().x, y0 + h * (0.69 + shift)),
        screen.width() * 0.46,
        h * 0.28,
        Color32::from_rgba_unmultiplied(248, 200, 138, (76.0 * (1.0 - z * 0.35)) as u8),
        Color32::from_rgba_unmultiplied(228, 168, 108, (26.0 * (1.0 - z * 0.35)) as u8),
    );
}

fn paint_stars_moon_and_rays(painter: &Painter, screen: Rect, t: f32, z: f32) {
    let (w, h) = (screen.width(), screen.height());
    for i in 0..38u32 {
        let h1 = (((i.wrapping_mul(2654435761)) >> 8) & 0xFFFF) as f32 / 65535.0;
        let h2 = (((i.wrapping_mul(1597334677).wrapping_add(1013904223)) >> 8) & 0xFFFF) as f32 / 65535.0;
        let sx = screen.left() + (0.03 + h1 * 0.94) * w;
        let sy = screen.top() + (0.04 + h2 * 0.42) * h;
        let tw = 0.45 + 0.55 * (t * (1.1 + h1 * 1.8) + h2 * 18.0).sin();
        let alpha = (tw * (155.0 - h2 * 90.0)).clamp(14.0, 180.0) as u8;
        let col = if i % 3 == 0 {
            Color32::from_rgba_unmultiplied(255, 236, 188, alpha)
        } else {
            Color32::from_rgba_unmultiplied(210, 234, 255, alpha)
        };
        painter.circle_filled(Pos2::new(sx, sy), if i % 7 == 0 { 1.7 } else { 1.0 + h1 * 0.45 }, col);
    }

    // Luminous full moon placed gracefully above the left rail (unobstructed in both 720p & 1080p!)
    let moon_c = Pos2::new(screen.left() + w * (0.185 - z * 0.03), screen.top() + h * (0.145 - z * 0.015));
    let moon_r = w.min(h).clamp(480.0, 1100.0) * (0.044 + z * 0.008);
    let pulse = 1.0 + 0.025 * (t * 0.85).sin();
    paint_soft_radial_glow(
        painter,
        moon_c,
        moon_r * 4.6 * pulse,
        moon_r * 4.6 * pulse,
        Color32::from_rgba_unmultiplied(255, 240, 198, 86),
        Color32::from_rgba_unmultiplied(255, 224, 158, 22),
    );
    paint_soft_radial_glow(
        painter,
        moon_c,
        moon_r * 1.85,
        moon_r * 1.85,
        Color32::from_rgba_unmultiplied(255, 250, 232, 158),
        Color32::from_rgba_unmultiplied(255, 238, 194, 52),
    );
    painter.circle_filled(moon_c, moon_r, Color32::from_rgb(255, 247, 222));
    painter.circle_filled(
        moon_c + Vec2::new(-moon_r * 0.14, -moon_r * 0.12),
        moon_r * 0.72,
        Color32::from_rgba_unmultiplied(255, 253, 242, 170),
    );
    paint_soft_radial_glow(
        painter,
        moon_c + Vec2::new(moon_r * 0.55 + (t * 0.45).sin() * 5.0, moon_r * 0.78),
        moon_r * 1.85,
        moon_r * 0.40,
        Color32::from_rgba_unmultiplied(150, 188, 206, 54),
        Color32::from_rgba_unmultiplied(150, 188, 206, 18),
    );

    // Three feathered volumetric diagonal moonlight shafts (zero hard lateral edges!)
    for &(ox, half_w_f, alpha) in &[(0.22_f32, 0.075_f32, 18u8), (0.35, 0.095, 14), (0.48, 0.068, 11)] {
        let sway = (t * 0.25 + ox * 7.0).sin() * w * 0.008;
        let cx_top = screen.left() + ox * w + sway;
        let cx_bot = cx_top + w * 0.34;
        let hw_top = half_w_f * w;
        let hw_bot = hw_top * 1.45;
        let y_bot = screen.top() + h * 0.78;
        let core_col = Color32::from_rgba_unmultiplied(240, 246, 232, (alpha as f32 * (1.0 - z * 0.25)) as u8);
        let mut m = Mesh::default();
        // 3 horizontal vertices at top (left=0, center=core, right=0) & 3 at bottom (all transparent)
        m.colored_vertex(Pos2::new(cx_top - hw_top, screen.top()), Color32::TRANSPARENT);
        m.colored_vertex(Pos2::new(cx_top, screen.top()), core_col);
        m.colored_vertex(Pos2::new(cx_top + hw_top, screen.top()), Color32::TRANSPARENT);
        m.colored_vertex(Pos2::new(cx_bot - hw_bot, y_bot), Color32::TRANSPARENT);
        m.colored_vertex(Pos2::new(cx_bot, y_bot), Color32::TRANSPARENT);
        m.colored_vertex(Pos2::new(cx_bot + hw_bot, y_bot), Color32::TRANSPARENT);
        m.add_triangle(0, 1, 3);
        m.add_triangle(1, 4, 3);
        m.add_triangle(1, 2, 4);
        m.add_triangle(2, 5, 4);
        painter.add(Shape::mesh(m));
    }
}

fn paint_distant_cranes_and_swords(painter: &Painter, screen: Rect, t: f32, z: f32) {
    let (w, h) = (screen.width(), screen.height());
    // Distant sword-flight glint high above the peaks
    let phase = ((t + 4.0) % 16.0) / 16.0;
    if phase < 0.32 {
        let u = phase / 0.32;
        let xh = screen.left() + (0.08 + u * 0.86) * w;
        let yh = screen.top() + (0.19 + (u - 0.5).powi(2) * 0.05) * h;
        let fade = (u * std::f32::consts::PI).sin().clamp(0.0, 1.0);
        painter.line_segment(
            [Pos2::new(xh - w * 0.09, yh + 7.0), Pos2::new(xh, yh)],
            Stroke::new(1.3, Color32::from_rgba_unmultiplied(168, 238, 255, (fade * 64.0) as u8)),
        );
        paint_soft_radial_glow(
            painter,
            Pos2::new(xh, yh),
            8.0,
            8.0,
            Color32::from_rgba_unmultiplied(255, 250, 232, (fade * 175.0) as u8),
            Color32::from_rgba_unmultiplied(150, 232, 248, (fade * 52.0) as u8),
        );
    }

    // Three serene silhouettes of distant immortal cranes gliding across the dawn valley
    let crane_fade = (1.0 - z * 0.55).clamp(0.25, 1.0);
    for i in 0..3u32 {
        let fi = i as f32;
        let u = ((0.30 + fi * 0.032 + t * 0.011) % 1.08) - 0.04;
        let x = screen.left() + u * w;
        let y = screen.top() + (0.29 + fi * 0.022 + (t * 0.8 + fi).sin() * 0.008) * h;
        let flap = (t * 3.8 + fi * 1.4).sin() * 3.2;
        let wing = 6.5 - fi * 0.8;
        let col = Color32::from_rgba_unmultiplied(196, 224, 230, (110.0 * crane_fade) as u8);
        painter.line_segment([Pos2::new(x - wing, y - flap), Pos2::new(x, y)], Stroke::new(1.2, col));
        painter.line_segment([Pos2::new(x, y), Pos2::new(x + wing, y - flap)], Stroke::new(1.2, col));
    }
}

fn paint_parallax_mountains(painter: &Painter, screen: Rect, z: f32) {
    let shift_far = z * 0.07;
    let shift_mid = z * 0.13;
    // Far misty celadon karst peaks with wide valley depression at center (u = 0.50)
    paint_ridge_strip(
        painter,
        screen,
        84,
        |u| {
            let spread = 0.50 + (u - 0.50) / (1.0 + z * 0.22);
            let valley = (-(spread - 0.50).powi(2) / 0.075).exp() * 0.12;
            let p1 = (-(spread - 0.10).powi(2) / 0.010).exp() * 0.16;
            let p2 = (-(spread - 0.32).powi(2) / 0.007).exp() * 0.14;
            let p3 = (-(spread - 0.68).powi(2) / 0.007).exp() * 0.15;
            let p4 = (-(spread - 0.90).powi(2) / 0.011).exp() * 0.16;
            let crag = (spread * 29.0).sin() * 0.012 + (spread * 61.0).cos() * 0.005;
            (0.61 + shift_far + valley - p1 - p2 - p3 - p4 + crag).clamp(0.36, 0.88)
        },
        Color32::from_rgba_unmultiplied(46, 88, 106, 162),
        Color32::from_rgba_unmultiplied(16, 36, 54, 212),
        Some(Color32::from_rgba_unmultiplied(242, 206, 148, (48.0 * (1.0 - z * 0.45)) as u8)),
    );
    // Mid-distance mineral indigo-jade ridges opening around the hero stage
    paint_ridge_strip(
        painter,
        screen,
        84,
        |u| {
            let spread = 0.50 + (u - 0.50) / (1.0 + z * 0.34);
            let valley = (-(spread - 0.50).powi(2) / 0.088).exp() * 0.14;
            let p1 = (-(spread - 0.06).powi(2) / 0.010).exp() * 0.18;
            let p2 = (-(spread - 0.27).powi(2) / 0.006).exp() * 0.13;
            let p3 = (-(spread - 0.74).powi(2) / 0.006).exp() * 0.14;
            let p4 = (-(spread - 0.94).powi(2) / 0.012).exp() * 0.18;
            let crag = (spread * 37.0 + 1.1).sin() * 0.010 + (spread * 79.0).cos() * 0.004;
            (0.69 + shift_mid + valley - p1 - p2 - p3 - p4 + crag).clamp(0.42, 0.94)
        },
        Color32::from_rgba_unmultiplied(22, 52, 72, 224),
        Color32::from_rgba_unmultiplied(10, 22, 38, 248),
        Some(Color32::from_rgba_unmultiplied(178, 216, 214, (34.0 * (1.0 - z * 0.5)) as u8)),
    );
}

fn paint_cloud_sea_layer(painter: &Painter, screen: Rect, t: f32, y_frac: f32, speed: f32, opacity_mul: f32) {
    let (w, h) = (screen.width(), screen.height());
    let base_y = screen.top() + h * y_frac;
    let scale = (w / 1280.0).clamp(0.8, 1.5);
    for i in 0..10u32 {
        let fi = i as f32;
        let span = w + 440.0;
        let x = screen.left() - 220.0 + ((fi * 183.0 + t * (speed * (0.40 + (i % 3) as f32 * 0.20))) % span);
        let y = base_y + (fi * 1.9 + t * 0.24).sin() * (h * 0.028);
        let rx = (150.0 + (i % 4) as f32 * 44.0) * scale;
        let ry = rx * 0.26;
        let a_c = ((42.0 + (i % 3) as f32 * 13.0) * opacity_mul) as u8;
        let (cr, cg, cb) = if i % 2 == 0 { (232, 222, 202) } else { (160, 206, 222) };
        paint_soft_radial_glow(
            painter, Pos2::new(x, y), rx, ry,
            Color32::from_rgba_unmultiplied(cr, cg, cb, a_c),
            Color32::from_rgba_unmultiplied(cr, cg, cb, a_c / 2),
        );
    }
}

fn paint_closeup_dof_and_hero_aura(painter: &Painter, screen: Rect, m: &CreatorStageMetrics) {
    let z = m.zoom.clamp(0.0, 1.0);
    // Soft lower-horizon depth-of-field veil in close-up mode (keeps luminous moon crisp above!)
    if z > 0.02 {
        let (x0, x1, y0, h) = (screen.left(), screen.right(), screen.top(), screen.height());
        let mut dm = Mesh::default();
        let mid_a = (z * 48.0) as u8;
        let bot_a = (z * 68.0) as u8;
        dm.colored_vertex(Pos2::new(x0, y0 + h * 0.24), Color32::TRANSPARENT);
        dm.colored_vertex(Pos2::new(x1, y0 + h * 0.24), Color32::TRANSPARENT);
        dm.colored_vertex(Pos2::new(x0, y0 + h * 0.56), Color32::from_rgba_unmultiplied(16, 36, 56, mid_a));
        dm.colored_vertex(Pos2::new(x1, y0 + h * 0.56), Color32::from_rgba_unmultiplied(16, 36, 56, mid_a));
        dm.colored_vertex(Pos2::new(x0, screen.bottom()), Color32::from_rgba_unmultiplied(12, 26, 44, bot_a));
        dm.colored_vertex(Pos2::new(x1, screen.bottom()), Color32::from_rgba_unmultiplied(12, 26, 44, bot_a));
        dm.add_triangle(0, 1, 2); dm.add_triangle(1, 3, 2);
        dm.add_triangle(2, 3, 4); dm.add_triangle(3, 5, 4);
        painter.add(Shape::mesh(dm));
    }
    // Gentle backlit celadon-pearl rim halo behind hero torso/head (separates both black hair & white robes!)
    let (w, h) = (screen.width(), screen.height());
    paint_soft_radial_glow(
        painter,
        m.hero_center,
        w * (0.19 + z * 0.06),
        h * (0.31 + z * 0.07),
        Color32::from_rgba_unmultiplied(128, 198, 212, 48),
        Color32::from_rgba_unmultiplied(84, 148, 174, 18),
    );
}
