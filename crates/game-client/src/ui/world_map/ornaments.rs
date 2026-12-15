//! Curved Spirit-Vein Ley Lines, Living Atmosphere (Clouds/Cranes/Wisps),
//! Bagua Compass Rose (`八卦罗盘`), Cinnabar Seal Stamp (`朱文篆印`) & Silk Scroll Filigree.

use std::f32::consts::TAU;

use game_data::{RealmPlane, SpiritVeinEdge};

use crate::ui::typography::{font_body, font_calligraphy, font_display};
use crate::ui::ui_theme::{BORDER_GOLD, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_SECONDARY};

/// Evaluate quadratic Bezier point at parameter `u` in `0..=1`.
#[inline]
pub fn quad_bezier(a: egui::Pos2, ctrl: egui::Pos2, b: egui::Pos2, u: f32) -> egui::Pos2 {
    let inv = 1.0 - u;
    egui::pos2(
        inv * inv * a.x + 2.0 * inv * u * ctrl.x + u * u * b.x,
        inv * inv * a.y + 2.0 * inv * u * ctrl.y + u * u * b.y,
    )
}

/// Paint curved organic spirit-vein ley lines with animated flowing Qi light beads.
pub fn paint_spirit_vein_routes(
    p: &egui::Painter,
    plane: RealmPlane,
    routes: &[&SpiritVeinEdge],
    positions: &[(String, egui::Pos2)],
    selected_id: &str,
    anim_t: f32,
) {
    let base_col = match plane {
        RealmPlane::MortalKyushu => BORDER_GOLD,
        RealmPlane::NineHeavens => egui::Color32::from_rgb(166, 214, 255),
        RealmPlane::EighteenHells => egui::Color32::from_rgb(214, 108, 128),
    };
    let secret_col = match plane {
        RealmPlane::MortalKyushu => JADE_HI,
        RealmPlane::NineHeavens => GOLD_HI,
        RealmPlane::EighteenHells => egui::Color32::from_rgb(192, 132, 252),
    };

    for (idx, edge) in routes.iter().enumerate() {
        let Some((_, pa)) = positions.iter().find(|(id, _)| id == &edge.from) else { continue };
        let Some((_, pb)) = positions.iter().find(|(id, _)| id == &edge.to) else { continue };
        let d = *pb - *pa;
        let len = d.length().max(1.0);
        let perp = egui::vec2(-d.y / len, d.x / len);
        let bias = if edge.curve_bias.abs() < 0.005 { 0.08 } else { edge.curve_bias };
        let ctrl = egui::pos2((pa.x + pb.x) * 0.5, (pa.y + pb.y) * 0.5) + perp * (len * bias);

        let is_focus = edge.from == selected_id || edge.to == selected_id;
        let col = if is_focus {
            GOLD_HI
        } else if edge.is_secret {
            secret_col
        } else {
            base_col
        };

        let segs = 18usize;
        let pts: Vec<egui::Pos2> = (0..=segs)
            .map(|i| quad_bezier(*pa, ctrl, *pb, i as f32 / segs as f32))
            .collect();

        // Outer soft luminous Qi aura
        let aura_alpha = if is_focus { 0.28 } else { 0.12 };
        p.add(egui::Shape::line(pts.clone(), egui::Stroke::new(if is_focus { 5.0 } else { 3.2 }, col.linear_multiply(aura_alpha))));

        // Inner crisp filament (solid for primary veins, dashed for secret passages)
        if edge.is_secret {
            for pair in pts.chunks(2) {
                if pair.len() == 2 {
                    p.line_segment([pair[0], pair[1]], egui::Stroke::new(1.15, col.linear_multiply(if is_focus { 0.82 } else { 0.45 })));
                }
            }
        } else {
            p.add(egui::Shape::line(pts, egui::Stroke::new(if is_focus { 1.75 } else { 1.1 }, col.linear_multiply(if is_focus { 0.85 } else { 0.46 }))));
        }

        // Animated flowing Qi light bead gliding gently along the vein
        if is_focus || idx % 2 == 0 {
            let phase = ((anim_t * (if is_focus { 0.28 } else { 0.16 }) + idx as f32 * 0.29) % 1.0 + 1.0) % 1.0;
            let bead = quad_bezier(*pa, ctrl, *pb, phase);
            p.circle_filled(bead, if is_focus { 4.2 } else { 2.8 }, col.linear_multiply(0.32));
            p.circle_filled(bead, if is_focus { 2.0 } else { 1.3 }, GOLD_HI.linear_multiply(if is_focus { 0.92 } else { 0.65 }));
        }
    }
}

/// Paint subtle, poetic living atmosphere layer (drifting ink clouds, cranes, star motes, ghost embers).
pub fn paint_living_atmosphere(
    p: &egui::Painter,
    rect: egui::Rect,
    plane: RealmPlane,
    anim_t: f32,
) {
    let w = rect.width();
    let h = rect.height();
    match plane {
        RealmPlane::MortalKyushu => {
            // Soft drifting translucent ink-wash clouds
            for i in 0..5 {
                let speed = 0.008 + (i % 3) as f32 * 0.004;
                let nx = ((i as f32 * 0.23 + anim_t * speed) % 1.24) - 0.12;
                let ny = 0.14 + (i as f32 * 0.19) % 0.72;
                let base = egui::pos2(rect.min.x + nx * w, rect.min.y + ny * h);
                let col = egui::Color32::from_rgba_unmultiplied(210, 224, 226, 16);
                p.circle_filled(base, 26.0, col);
                p.circle_filled(base + egui::vec2(20.0, -4.0), 20.0, col);
                p.circle_filled(base + egui::vec2(-18.0, 3.0), 17.0, col);
            }
            // Twin distant soaring immortal cranes crossing the upper sky
            for k in 0..2 {
                let cx = rect.min.x + (((0.18 + k as f32 * 0.06 + anim_t * 0.014) % 1.12) - 0.06) * w;
                let cy = rect.min.y + (0.16 + k as f32 * 0.045 + (anim_t * 1.4 + k as f32).sin() * 0.008) * h;
                let flap = (anim_t * 4.5 + k as f32 * 1.6).sin() * 3.2;
                let crane = vec![
                    egui::pos2(cx - 7.5, cy - flap),
                    egui::pos2(cx, cy + 1.5),
                    egui::pos2(cx + 7.5, cy - flap),
                ];
                p.add(egui::Shape::line(crane, egui::Stroke::new(1.1, GOLD_HI.linear_multiply(0.45))));
            }
        }
        RealmPlane::NineHeavens => {
            // Golden-rimmed floating celestial cloud ribbons + rising star motes
            for i in 0..6 {
                let nx = ((i as f32 * 0.19 + anim_t * (0.010 + (i % 2) as f32 * 0.005)) % 1.22) - 0.11;
                let ny = 0.16 + (i as f32 * 0.145) % 0.74;
                let base = egui::pos2(rect.min.x + nx * w, rect.min.y + ny * h);
                let cloud = egui::Color32::from_rgba_unmultiplied(245, 234, 206, 20);
                p.circle_filled(base, 24.0, cloud);
                p.circle_filled(base + egui::vec2(22.0, -3.0), 18.0, cloud);
            }
            for i in 0..14 {
                let fx = ((i * 73 % 97) as f32) / 97.0;
                let fy = (1.0 - (((i as f32 * 0.11 + anim_t * 0.025) % 1.0) + 1.0) % 1.0) * 0.92 + 0.04;
                let twinkle = 0.35 + 0.65 * (anim_t * 2.2 + i as f32 * 1.3).sin().abs();
                let pt = egui::pos2(rect.min.x + fx * w, rect.min.y + fy * h);
                p.circle_filled(pt, 1.4, GOLD_HI.linear_multiply(0.55 * twinkle));
            }
        }
        RealmPlane::EighteenHells => {
            // Drifting eerie underworld mist + rising ghostly wisps & crimson karma embers
            for i in 0..16 {
                let fx = ((i * 59 % 91) as f32) / 91.0;
                let fy = (1.0 - (((i as f32 * 0.13 + anim_t * 0.032) % 1.0) + 1.0) % 1.0) * 0.90 + 0.05;
                let sway = (anim_t * 1.8 + i as f32).sin() * 6.0;
                let pt = egui::pos2(rect.min.x + fx * w + sway, rect.min.y + fy * h);
                let col = if fy < 0.42 { SAFE_HI } else { PVP_HI };
                p.circle_filled(pt, 2.8, col.linear_multiply(0.16));
                p.circle_filled(pt, 1.2, col.linear_multiply(0.58));
            }
        }
    }
}

/// Paint ornate Bagua Compass Rose (`八卦罗盘`) in the top-right scroll corner.
pub fn paint_bagua_compass(p: &egui::Painter, center: egui::Pos2, radius: f32) {
    p.circle_filled(center, radius, egui::Color32::from_rgba_unmultiplied(12, 18, 30, 188));
    p.circle_stroke(center, radius, egui::Stroke::new(1.2, BORDER_GOLD.linear_multiply(0.78)));
    p.circle_stroke(center, radius * 0.72, egui::Stroke::new(0.7, BORDER_GOLD.linear_multiply(0.45)));
    for k in 0..8 {
        let ang = k as f32 * TAU / 8.0;
        let inner = center + egui::vec2(ang.cos() * radius * 0.72, ang.sin() * radius * 0.72);
        let outer = center + egui::vec2(ang.cos() * radius * 0.96, ang.sin() * radius * 0.96);
        p.line_segment([inner, outer], egui::Stroke::new(if k % 2 == 0 { 1.2 } else { 0.7 }, BORDER_GOLD.linear_multiply(0.68)));
    }
    // Gilded North needle + subtle South tail
    let n_tip = center + egui::vec2(0.0, -radius * 0.62);
    let s_tip = center + egui::vec2(0.0, radius * 0.50);
    let l_pt = center + egui::vec2(-radius * 0.16, 0.0);
    let r_pt = center + egui::vec2(radius * 0.16, 0.0);
    p.add(egui::Shape::convex_polygon(vec![n_tip, r_pt, l_pt], PVP_HI.linear_multiply(0.92), egui::Stroke::NONE));
    p.add(egui::Shape::convex_polygon(vec![s_tip, l_pt, r_pt], GOLD_HI.linear_multiply(0.72), egui::Stroke::NONE));
    p.circle_filled(center, 2.2, GOLD_HI);
    p.text(
        center + egui::vec2(0.0, -radius - 7.5),
        egui::Align2::CENTER_CENTER,
        "北",
        font_display(10.0),
        GOLD_HI.linear_multiply(0.88),
    );
}

/// Paint authentic carved Cinnabar Imperial Seal Stamp (`朱文篆印`, 2×2 vertical grid).
pub fn paint_cinnabar_seal(p: &egui::Painter, top_left: egui::Pos2, seal_text: &str) {
    let size = 34.0;
    let rect = egui::Rect::from_min_size(top_left, egui::vec2(size, size));
    let vermilion = egui::Color32::from_rgba_unmultiplied(156, 36, 30, 206);
    let ink_red = egui::Color32::from_rgba_unmultiplied(238, 198, 178, 224);
    p.rect_filled(rect, 3.0, vermilion);
    p.rect_stroke(rect, 3.0, egui::Stroke::new(1.4, egui::Color32::from_rgba_unmultiplied(212, 74, 58, 235)), egui::StrokeKind::Inside);
    p.rect_stroke(rect.shrink(3.0), 1.5, egui::Stroke::new(0.6, ink_red.linear_multiply(0.45)), egui::StrokeKind::Inside);

    let chars: Vec<char> = seal_text.chars().take(4).collect();
    // Traditional Chinese seal reading order: top-right, bottom-right, top-left, bottom-left
    let offsets = [(0.72, 0.29), (0.72, 0.72), (0.28, 0.29), (0.28, 0.72)];
    for (idx, ch) in chars.iter().enumerate() {
        let (ox, oy) = offsets[idx];
        p.text(
            egui::pos2(rect.min.x + size * ox, rect.min.y + size * oy),
            egui::Align2::CENTER_CENTER,
            ch.to_string(),
            font_calligraphy(11.5),
            ink_red,
        );
    }
}

/// Paint silk-mounted Guofeng double scroll border with carved corner filigree & colophon banner.
pub fn paint_scroll_mounting_frame(p: &egui::Painter, rect: egui::Rect, plane: RealmPlane) {
    let gold = BORDER_GOLD.linear_multiply(0.80);
    let inner_gold = BORDER_GOLD.linear_multiply(0.32);
    p.rect_stroke(rect, 8.0, egui::Stroke::new(1.5, gold), egui::StrokeKind::Inside);
    p.rect_stroke(rect.shrink(4.5), 5.0, egui::Stroke::new(0.7, inner_gold), egui::StrokeKind::Inside);

    // Corner filigree brackets
    let arm = 16.0;
    let corners = [
        (rect.min + egui::vec2(7.0, 7.0), 1.0f32, 1.0f32),
        (egui::pos2(rect.max.x - 7.0, rect.min.y + 7.0), -1.0, 1.0),
        (egui::pos2(rect.min.x + 7.0, rect.max.y - 7.0), 1.0, -1.0),
        (rect.max - egui::vec2(7.0, 7.0), -1.0, -1.0),
    ];
    for (pt, sx, sy) in corners {
        p.line_segment([pt, pt + egui::vec2(arm * sx, 0.0)], egui::Stroke::new(1.4, GOLD_HI.linear_multiply(0.72)));
        p.line_segment([pt, pt + egui::vec2(0.0, arm * sy)], egui::Stroke::new(1.4, GOLD_HI.linear_multiply(0.72)));
        p.circle_filled(pt + egui::vec2(3.5 * sx, 3.5 * sy), 1.5, GOLD_HI.linear_multiply(0.75));
    }

    // Bottom subtle poetic colophon & Safe/PVP legend strip
    let bar_h = 22.0;
    let bar_r = egui::Rect::from_min_max(
        egui::pos2(rect.min.x + 12.0, rect.max.y - bar_h - 6.0),
        egui::pos2(rect.max.x - 12.0, rect.max.y - 6.0),
    );
    p.rect_filled(bar_r, 4.0, egui::Color32::from_rgba_unmultiplied(10, 14, 24, 152));
    p.text(
        egui::pos2(bar_r.min.x + 10.0, bar_r.center().y),
        egui::Align2::LEFT_CENTER,
        plane.colophon(),
        font_body(10.0),
        TEXT_SECONDARY.linear_multiply(0.92),
    );

    // Compact Safe / PVP legend on right end of colophon bar
    let rx = bar_r.max.x - 10.0;
    let cy = bar_r.center().y;
    p.text(egui::pos2(rx, cy), egui::Align2::RIGHT_CENTER, "赤域争锋", font_body(9.5), PVP_HI);
    p.circle_filled(egui::pos2(rx - 44.0, cy), 3.0, PVP_HI);
    p.text(egui::pos2(rx - 54.0, cy), egui::Align2::RIGHT_CENTER, "青域安澜", font_body(9.5), SAFE_HI);
    p.circle_filled(egui::pos2(rx - 98.0, cy), 3.0, SAFE_HI);
}
