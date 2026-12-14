//! Camera-Projected Floating White-Jade & Celadon Lotus Terrace (浮空白玉青莲仙坛)
//! and Foreground Xianxia Atmosphere for Stage 2 Character Creation.
//!
//! Pure functional `egui::Mesh` / `Painter` rendering: tracks exact 3D camera projection
//! of the character foot origin across smooth far <-> close-up zoom transitions and rotates
//! its engraved gilded Bagua/lotus formation in 1:1 lockstep with 360-degree character yaw.

use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, Vec2};

use crate::ui::ui_login_backdrop::paint_soft_radial_glow;

/// Immutable screen-space projection metrics derived from `Camera25D` for one creator frame.
#[derive(Debug, Clone, Copy)]
pub struct CreatorStageMetrics {
    pub foot_pos: Pos2,
    pub hero_center: Pos2,
    pub rx: f32,
    pub ry: f32,
    pub yaw_deg: f32,
    pub zoom: f32,
    pub time_sec: f32,
}

fn ellipse_pt(center: Pos2, rx: f32, ry: f32, angle: f32) -> Pos2 {
    let (sa, ca) = angle.sin_cos();
    Pos2::new(center.x + ca * rx, center.y + sa * ry)
}

fn scale_alpha(c: Color32, mul: f32) -> Color32 {
    let a = ((c.a() as f32) * mul).clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

/// Paint a smooth radially-shaded ellipse disc using a triangle fan `Mesh`.
fn paint_radial_ellipse(
    painter: &Painter,
    center: Pos2,
    rx: f32,
    ry: f32,
    inner_col: Color32,
    mid_col: Color32,
    outer_col: Color32,
) {
    let segs = 48usize;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, inner_col);
    for k in 0..segs {
        let a = std::f32::consts::TAU * (k as f32) / (segs as f32);
        mesh.colored_vertex(ellipse_pt(center, rx * 0.58, ry * 0.58, a), mid_col);
    }
    for k in 0..segs {
        let a = std::f32::consts::TAU * (k as f32) / (segs as f32);
        mesh.colored_vertex(ellipse_pt(center, rx, ry, a), outer_col);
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

/// Paint the extruded cylindrical stone-jade front rim of a circular platform with directional light.
#[allow(clippy::too_many_arguments)]
fn paint_cylinder_rim(
    painter: &Painter,
    center: Pos2,
    rx: f32,
    ry: f32,
    thickness: f32,
    fade: f32,
    lit_top: [u8; 3],
    dark_top: [u8; 3],
    lit_bot: [u8; 3],
    dark_bot: [u8; 3],
) {
    let segs = 36usize;
    let mut mesh = Mesh::default();
    for i in 0..=segs {
        let frac = i as f32 / segs as f32;
        let a = frac * std::f32::consts::PI; // front half [0..PI]: right (+x) -> front (+y) -> left (-x)
        let p_top = ellipse_pt(center, rx, ry, a);
        let p_bot = Pos2::new(p_top.x, p_top.y + thickness);
        // Moon sits upper-left: left side (frac -> 1) catches warm moonlit jade highlight
        let light = (0.28 + 0.72 * frac.powf(0.85)).clamp(0.0, 1.0);
        let lerp_rgb = |lo: [u8; 3], hi: [u8; 3], t: f32| {
            Color32::from_rgba_unmultiplied(
                (lo[0] as f32 + (hi[0] as f32 - lo[0] as f32) * t) as u8,
                (lo[1] as f32 + (hi[1] as f32 - lo[1] as f32) * t) as u8,
                (lo[2] as f32 + (hi[2] as f32 - lo[2] as f32) * t) as u8,
                (245.0 * fade) as u8,
            )
        };
        mesh.colored_vertex(p_top, lerp_rgb(dark_top, lit_top, light));
        mesh.colored_vertex(p_bot, lerp_rgb(dark_bot, lit_bot, light));
        if i > 0 {
            let b = ((i - 1) * 2) as u32;
            mesh.add_triangle(b, b + 1, b + 2);
            mesh.add_triangle(b + 1, b + 3, b + 2);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Paint an anti-aliased ellipse ring stroke.
fn paint_ellipse_stroke(painter: &Painter, center: Pos2, rx: f32, ry: f32, stroke: Stroke) {
    let segs = 56usize;
    let mut pts = Vec::with_capacity(segs + 1);
    for i in 0..=segs {
        let a = std::f32::consts::TAU * (i as f32) / (segs as f32);
        pts.push(ellipse_pt(center, rx, ry, a));
    }
    painter.add(Shape::line(pts, stroke));
}

/// Paint the Floating White-Jade & Celadon Lotus Terrace anchored to the 3D character feet.
pub(crate) fn paint_creator_jade_terrace(painter: &Painter, screen: Rect, m: &CreatorStageMetrics) {
    // Gracefully fade out as the camera zooms deeply into face close-up and feet slide offscreen
    let fade = (1.0 - ((m.zoom - 0.52) / 0.36).clamp(0.0, 1.0)).powf(1.2);
    if fade <= 0.01 || m.foot_pos.y - m.ry * 1.45 > screen.bottom() + 24.0 {
        return;
    }

    let c = m.foot_pos;
    let (rx, ry) = (m.rx, m.ry);
    let t = m.time_sec;
    let pulse = 0.86 + 0.14 * (t * 1.8).sin();

    // 1. Ethereal celadon-gold under-terrace spirit glow illuminating the cloud sea beneath
    paint_soft_radial_glow(
        painter,
        Pos2::new(c.x, c.y + ry * 0.95),
        rx * 1.55,
        ry * 1.65,
        scale_alpha(Color32::from_rgba_unmultiplied(112, 212, 206, 72), fade * pulse),
        scale_alpha(Color32::from_rgba_unmultiplied(64, 148, 168, 28), fade),
    );

    // 2. Sculpted floating karst jade-slate rocky underside tapering into valley mist
    paint_floating_rock_base(painter, c, rx, ry, fade);

    // 3. Lower carved white-jade lotus step tier
    let lower_c = Pos2::new(c.x, c.y + ry * 0.16);
    paint_cylinder_rim(
        painter,
        lower_c,
        rx * 1.13,
        ry * 1.13,
        (ry * 0.34).clamp(11.0, 26.0),
        fade,
        [152, 182, 194],
        [48, 76, 98],
        [68, 102, 122],
        [20, 38, 58],
    );
    paint_radial_ellipse(
        painter,
        lower_c,
        rx * 1.13,
        ry * 1.13,
        scale_alpha(Color32::from_rgba_unmultiplied(166, 198, 208, 238), fade),
        scale_alpha(Color32::from_rgba_unmultiplied(128, 164, 180, 238), fade),
        scale_alpha(Color32::from_rgba_unmultiplied(84, 120, 142, 238), fade),
    );
    paint_ellipse_stroke(
        painter,
        lower_c,
        rx * 1.13,
        ry * 1.13,
        Stroke::new(1.3, scale_alpha(Color32::from_rgba_unmultiplied(238, 210, 144, 155), fade)),
    );

    // 4. Upper carved white-jade deck rim + serene polished celadon-ink courtyard mirror surface
    paint_cylinder_rim(
        painter,
        c,
        rx,
        ry,
        (ry * 0.24).clamp(8.0, 19.0),
        fade,
        [214, 230, 234],
        [98, 130, 148],
        [118, 150, 166],
        [36, 62, 82],
    );
    // Outer alabaster-jade bevel ledge
    paint_radial_ellipse(
        painter,
        c,
        rx,
        ry,
        scale_alpha(Color32::from_rgba_unmultiplied(206, 224, 228, 245), fade),
        scale_alpha(Color32::from_rgba_unmultiplied(178, 202, 210, 245), fade),
        scale_alpha(Color32::from_rgba_unmultiplied(130, 162, 176, 245), fade),
    );
    // Inner polished celadon-slate mirror deck (rich calm value under white robe + 3D shadow!)
    paint_radial_ellipse(
        painter,
        c,
        rx * 0.89,
        ry * 0.89,
        scale_alpha(Color32::from_rgba_unmultiplied(46, 94, 114, 246), fade),
        scale_alpha(Color32::from_rgba_unmultiplied(30, 66, 86, 248), fade),
        scale_alpha(Color32::from_rgba_unmultiplied(18, 42, 60, 250), fade),
    );

    // 5. Rotating gilded Lotus & 8-Direction Bagua formation synced 1:1 with character yaw
    paint_rotating_bagua_lotus(painter, c, rx * 0.86, ry * 0.86, m.yaw_deg, t, fade);

    // 6. Outer double gilded filigree border & delicate translucent lotus petals cradling the rim
    paint_ellipse_stroke(
        painter,
        c,
        rx,
        ry,
        Stroke::new(1.5, scale_alpha(Color32::from_rgba_unmultiplied(244, 214, 140, 195), fade)),
    );
    paint_ellipse_stroke(
        painter,
        c,
        rx * 0.89,
        ry * 0.89,
        Stroke::new(1.15, scale_alpha(Color32::from_rgba_unmultiplied(214, 182, 108, 175), fade)),
    );
    paint_ellipse_stroke(
        painter,
        Pos2::new(c.x, c.y + ry * 0.08),
        rx * 1.24,
        ry * 1.24,
        Stroke::new(1.05, scale_alpha(Color32::from_rgba_unmultiplied(134, 232, 218, (88.0 * pulse) as u8), fade)),
    );
    paint_rim_lotus_petals(painter, c, rx, ry, m.yaw_deg, t, fade);

    // 7. Soft low cloud wisps curling gently across the base skirt of the floating terrace
    for &(dx, dy, wr, hr, alpha) in &[
        (-0.88_f32, 0.92_f32, 0.62_f32, 0.42_f32, 64u8),
        (0.86, 0.88, 0.60, 0.40, 58),
        (0.04, 1.24, 0.82, 0.44, 72),
    ] {
        let drift = (t * 0.35 + dx * 2.4).sin() * rx * 0.06;
        paint_soft_radial_glow(
            painter,
            Pos2::new(c.x + dx * rx + drift, c.y + dy * ry),
            rx * wr,
            ry * hr,
            scale_alpha(Color32::from_rgba_unmultiplied(212, 232, 236, alpha), fade),
            scale_alpha(Color32::from_rgba_unmultiplied(156, 198, 212, alpha / 2), fade),
        );
    }
}

fn paint_floating_rock_base(painter: &Painter, c: Pos2, rx: f32, ry: f32, fade: f32) {
    let top_y = c.y + ry * 0.56;
    let pts: &[(f32, f32)] = &[
        (-1.02, 0.14), (-0.82, 0.72), (-0.56, 1.18), (-0.28, 1.56),
        (0.00, 1.88), (0.26, 1.52), (0.58, 1.12), (0.84, 0.66), (1.02, 0.14),
    ];
    let mut mesh = Mesh::default();
    let top_col = scale_alpha(Color32::from_rgba_unmultiplied(24, 48, 68, 236), fade);
    let tip_col = scale_alpha(Color32::from_rgba_unmultiplied(10, 22, 38, 0), fade);
    for (i, &(nx, ny)) in pts.iter().enumerate() {
        let px = c.x + nx * rx;
        let py_top = top_y + (1.0 - nx * nx).max(0.0).sqrt() * ry * 0.45;
        let py_bot = top_y + ny * ry * 1.12;
        mesh.colored_vertex(Pos2::new(px, py_top), top_col);
        mesh.colored_vertex(Pos2::new(px, py_bot), tip_col);
        if i > 0 {
            let b = ((i - 1) * 2) as u32;
            mesh.add_triangle(b, b + 1, b + 2);
            mesh.add_triangle(b + 1, b + 3, b + 2);
        }
    }
    painter.add(Shape::mesh(mesh));
}

fn paint_rotating_bagua_lotus(
    painter: &Painter,
    c: Pos2,
    rx: f32,
    ry: f32,
    yaw_deg: f32,
    t: f32,
    fade: f32,
) {
    let yaw_rad = -yaw_deg.to_radians();
    let shimmer = 0.84 + 0.16 * (t * 2.1).sin();
    let gold_soft = scale_alpha(Color32::from_rgba_unmultiplied(246, 214, 134, (176.0 * shimmer) as u8), fade);
    let gold_dim = scale_alpha(Color32::from_rgba_unmultiplied(226, 190, 108, 122), fade);
    let jade_glow = scale_alpha(Color32::from_rgba_unmultiplied(118, 240, 222, (168.0 * shimmer) as u8), fade);

    // Subtle glowing celadon spirit pool at platform center
    paint_soft_radial_glow(
        painter,
        c,
        rx * 0.56,
        ry * 0.56,
        scale_alpha(Color32::from_rgba_unmultiplied(92, 224, 208, (72.0 * shimmer) as u8), fade),
        scale_alpha(Color32::from_rgba_unmultiplied(64, 168, 176, 22), fade),
    );

    // Concentric astrolabe rings
    paint_ellipse_stroke(painter, c, rx * 0.78, ry * 0.78, Stroke::new(1.0, gold_dim));
    paint_ellipse_stroke(painter, c, rx * 0.54, ry * 0.54, Stroke::new(1.15, gold_soft));
    paint_ellipse_stroke(painter, c, rx * 0.30, ry * 0.30, Stroke::new(1.0, jade_glow));

    // 8 carved lotus petals & rotating Bagua directional markers
    for k in 0..8usize {
        let a = yaw_rad + (k as f32) * std::f32::consts::FRAC_PI_4;
        let tip = ellipse_pt(c, rx * 0.75, ry * 0.75, a);
        let left_w = ellipse_pt(c, rx * 0.52, ry * 0.52, a - 0.16);
        let right_w = ellipse_pt(c, rx * 0.52, ry * 0.52, a + 0.16);
        let root = ellipse_pt(c, rx * 0.31, ry * 0.31, a);
        let petal_fill = scale_alpha(
            Color32::from_rgba_unmultiplied(92, 198, 194, if k % 2 == 0 { 58 } else { 34 }),
            fade,
        );
        painter.add(Shape::convex_polygon(
            vec![root, left_w, tip, right_w],
            petal_fill,
            Stroke::new(0.85, gold_dim),
        ));

        // Outer Bagua trigram bar marks between r=0.81 and r=0.95
        let tang = a + std::f32::consts::FRAC_PI_2;
        for row in 0..3usize {
            let rr = 0.83 + row as f32 * 0.048;
            let mid = ellipse_pt(c, rx * rr, ry * rr, a);
            let half_t = Vec2::new(tang.cos() * rx * 0.068, tang.sin() * ry * 0.068);
            let broken = ((k >> row) & 1) == 1;
            if broken {
                let gap = half_t * 0.24;
                painter.line_segment([mid - half_t, mid - gap], Stroke::new(1.2, gold_soft));
                painter.line_segment([mid + gap, mid + half_t], Stroke::new(1.2, gold_soft));
            } else {
                painter.line_segment([mid - half_t, mid + half_t], Stroke::new(1.2, gold_soft));
            }
        }
    }

    // Front cardinal pointer gem (tracks 0-deg front orientation of character)
    let front_pt = ellipse_pt(c, rx * 0.96, ry * 0.96, yaw_rad + std::f32::consts::FRAC_PI_2);
    paint_soft_radial_glow(
        painter,
        front_pt,
        12.0,
        7.0,
        scale_alpha(Color32::from_rgba_unmultiplied(255, 232, 158, 175), fade),
        scale_alpha(Color32::from_rgba_unmultiplied(110, 238, 220, 48), fade),
    );
    painter.circle_filled(front_pt, 2.4, scale_alpha(Color32::from_rgb(255, 244, 206), fade));
}

fn paint_rim_lotus_petals(
    painter: &Painter,
    c: Pos2,
    rx: f32,
    ry: f32,
    yaw_deg: f32,
    t: f32,
    fade: f32,
) {
    let base_rot = -yaw_deg.to_radians() * 0.35;
    for k in 0..6usize {
        let a = base_rot + (k as f32) * (std::f32::consts::TAU / 6.0) + 0.35;
        let p = ellipse_pt(c, rx * 1.07, ry * 1.07, a);
        let pulse = 0.72 + 0.28 * (t * 1.7 + k as f32 * 1.1).sin();
        paint_soft_radial_glow(
            painter,
            p,
            13.0 * pulse,
            8.0 * pulse,
            scale_alpha(Color32::from_rgba_unmultiplied(154, 244, 230, 128), fade),
            scale_alpha(Color32::from_rgba_unmultiplied(255, 220, 148, 38), fade),
        );
        painter.circle_filled(p, 2.1, scale_alpha(Color32::from_rgba_unmultiplied(255, 246, 214, 220), fade));
    }
}
