//! 22 Hand-Drawn Miniature Guofeng Architectural & Natural Landmark Painters (`landmarks.rs`).
//!
//! Replaces flat generic circles with distinctive Xianxia ink-and-mineral silhouettes:
//! Tang palace eaves, giant sword peaks, thunder spires, smoking volcanoes, coral arches,
//! South Heaven cloud gates, floating islands, lotus pools, armillary spheres, ghost gates,
//! Naihe bridges, boiling cauldrons, and Six-Path Samsara wheels.

use std::f32::consts::TAU;

use game_data::{LandmarkKind, RealmNodeSpec, RealmPlane};

use crate::ui::typography::{font_body, font_display};
use crate::ui::ui_theme::{BORDER_GOLD, GOLD_HI, JADE_HI, PVP_HI, SAFE_HI, TEXT_PRIMARY};
use crate::ui::world_map::parse_hex_color32;

/// Visual state flags for rendering one cartographic landmark node.
#[derive(Debug, Clone, Copy)]
pub struct NodeVisualState {
    pub is_here: bool,
    pub is_selected: bool,
    pub is_hovered: bool,
    pub show_tier_badge: bool,
    pub compact: bool,
    pub scale: f32,
    pub anim_t: f32,
}

/// Paint one complete landmark medallion (aura pedestal + bespoke architectural silhouette + player pulse).
pub fn paint_landmark_node(
    p: &egui::Painter,
    center: egui::Pos2,
    node: &RealmNodeSpec,
    st: NodeVisualState,
) {
    let accent = parse_hex_color32(&node.accent_hex, GOLD_HI);
    let zone_col = if node.is_pvp { PVP_HI } else { SAFE_HI };
    let base_r = (if st.compact { 12.5 } else if node.id == "M01" || node.id == "H09" || node.id == "N18" { 18.0 } else { 15.0 }) * st.scale;
    let r = if st.is_selected || st.is_hovered { base_r * 1.12 } else { base_r };

    // 1. Soft multi-ring mineral Qi aura halo
    let halo_a = if st.is_selected { 58 } else if st.is_hovered { 46 } else { 28 };
    p.circle_filled(center, r + 9.0 * st.scale, egui::Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), halo_a / 2));
    p.circle_filled(center, r + 4.0 * st.scale, egui::Color32::from_rgba_unmultiplied(zone_col.r(), zone_col.g(), zone_col.b(), halo_a));

    // 2. Animated sword-flight pulse rings for the player's current location
    if st.is_here {
        let pulse = 0.5 + 0.5 * (st.anim_t * 3.0).sin();
        let p2 = 0.5 + 0.5 * (st.anim_t * 3.0 + 1.8).sin();
        p.circle_stroke(center, r + (4.0 + pulse * 7.0) * st.scale, egui::Stroke::new(1.6, GOLD_HI.linear_multiply(0.35 + 0.55 * (1.0 - pulse))));
        p.circle_stroke(center, r + (2.0 + p2 * 5.0) * st.scale, egui::Stroke::new(1.0, JADE_HI.linear_multiply(0.30 + 0.45 * (1.0 - p2))));
    }

    // 3. Carved dark-jade medallion base with double gilt bezel
    let bg = egui::Color32::from_rgba_unmultiplied(12, 18, 30, if st.is_selected { 238 } else { 212 });
    p.circle_filled(center, r, bg);
    p.circle_filled(center, r * 0.84, egui::Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), if st.is_selected { 54 } else { 32 }));
    let rim_col = if st.is_selected || st.is_here { GOLD_HI } else if st.is_hovered { accent } else { zone_col.linear_multiply(0.85) };
    p.circle_stroke(center, r, egui::Stroke::new(if st.is_selected || st.is_here { 2.0 } else { 1.2 }, rim_col));
    p.circle_stroke(center, r * 0.82, egui::Stroke::new(0.65, BORDER_GOLD.linear_multiply(0.45)));

    // 4. Bespoke miniature architectural / natural Xianxia landmark silhouette
    paint_landmark_glyph(p, center, r * 0.72, node.landmark, accent, st.anim_t);

    // 5. Tiny top-right corner badge: layer number (1..9 / 1..18) or PVP/Safe gem
    let dot_pos = center + egui::vec2(r * 0.74, -r * 0.74);
    if node.layer > 0 {
        let br = (if st.compact { 6.2 } else { 7.0 }) * st.scale.clamp(0.85, 1.25);
        p.circle_filled(dot_pos, br, egui::Color32::from_rgb(16, 20, 34));
        p.circle_stroke(dot_pos, br, egui::Stroke::new(1.0, if node.is_pvp { PVP_HI } else { SAFE_HI }));
        p.text(
            dot_pos,
            egui::Align2::CENTER_CENTER,
            format!("{}", node.layer),
            font_body((if st.compact { 8.0 } else { 8.8 }) * st.scale.clamp(0.85, 1.2)),
            GOLD_HI,
        );
    } else {
        p.circle_filled(dot_pos, 3.2 * st.scale, zone_col);
        p.circle_stroke(dot_pos, 3.8 * st.scale, egui::Stroke::new(0.7, egui::Color32::from_rgb(14, 18, 28)));
    }
}

/// Paint refined jade-ink gold-trimmed node name plaque at collision-free `rect`.
pub fn paint_node_plaque(
    p: &egui::Painter,
    rect: egui::Rect,
    node: &RealmNodeSpec,
    st: NodeVisualState,
) {
    let zone_col = if node.is_pvp { PVP_HI } else { SAFE_HI };
    let accent = parse_hex_color32(&node.accent_hex, GOLD_HI);
    let fill_a = if st.is_selected { 236 } else if st.is_hovered { 222 } else { 194 };
    p.rect_filled(rect, 3.5, egui::Color32::from_rgba_unmultiplied(11, 16, 28, fill_a));

    let border_col = if st.is_selected || st.is_here {
        GOLD_HI.linear_multiply(0.92)
    } else if st.is_hovered {
        accent.linear_multiply(0.85)
    } else {
        BORDER_GOLD.linear_multiply(0.42)
    };
    p.rect_stroke(rect, 3.5, egui::Stroke::new(if st.is_selected { 1.1 } else { 0.7 }, border_col), egui::StrokeKind::Inside);

    // Subtle left status strip (Emerald safe / Crimson PVP)
    let strip = egui::Rect::from_min_max(
        egui::pos2(rect.min.x + 2.0, rect.min.y + 3.0),
        egui::pos2(rect.min.x + 4.2, rect.max.y - 3.0),
    );
    p.rect_filled(strip, 1.0, zone_col);

    let title = if st.compact { &node.short_name } else { &node.name };
    let text_col = if st.is_here || st.is_selected { GOLD_HI } else { TEXT_PRIMARY };
    let font_sz = if st.compact { 9.5 } else { 10.6 };
    let text_x = rect.min.x + 7.0;
    let cy = rect.center().y;
    p.text(
        egui::pos2(text_x, cy),
        egui::Align2::LEFT_CENTER,
        title,
        if st.is_selected || node.id == "M01" || node.id == "H09" || node.id == "N18" {
            font_display(font_sz)
        } else {
            font_body(font_sz)
        },
        text_col,
    );

    if st.show_tier_badge && !st.compact {
        let tag = match node.plane {
            RealmPlane::MortalKyushu => if node.is_pvp { "争" } else { "安" }.to_string(),
            RealmPlane::NineHeavens | RealmPlane::EighteenHells => format!("{}★", node.recommended_star),
        };
        p.text(
            egui::pos2(rect.max.x - 4.0, cy),
            egui::Align2::RIGHT_CENTER,
            tag,
            font_body(8.5),
            zone_col.linear_multiply(0.92),
        );
    }
}

fn paint_landmark_glyph(
    p: &egui::Painter,
    c: egui::Pos2,
    s: f32,
    kind: LandmarkKind,
    accent: egui::Color32,
    t: f32,
) {
    let gold = GOLD_HI;
    let ink = egui::Color32::from_rgb(235, 240, 246);
    let stroke = egui::Stroke::new((s * 0.13).max(1.0), gold);
    let soft = egui::Stroke::new((s * 0.11).max(0.9), accent);

    match kind {
        LandmarkKind::ImperialCity | LandmarkKind::CelestialPalace => {
            // Tiered upturned Tang pagoda eaves + finial + base palace wall
            p.rect_filled(egui::Rect::from_center_size(c + egui::vec2(0.0, s * 0.44), egui::vec2(s * 1.35, s * 0.36)), 1.0, accent.linear_multiply(0.75));
            p.line_segment([c + egui::vec2(-s * 0.82, s * 0.24), c + egui::vec2(s * 0.82, s * 0.24)], stroke);
            p.add(egui::Shape::convex_polygon(
                vec![c + egui::vec2(-s * 0.72, s * 0.18), c + egui::vec2(0.0, -s * 0.18), c + egui::vec2(s * 0.72, s * 0.18)],
                gold.linear_multiply(0.85), egui::Stroke::NONE,
            ));
            p.add(egui::Shape::convex_polygon(
                vec![c + egui::vec2(-s * 0.48, -s * 0.18), c + egui::vec2(0.0, -s * 0.62), c + egui::vec2(s * 0.48, -s * 0.18)],
                gold, egui::Stroke::NONE,
            ));
            p.line_segment([c + egui::vec2(0.0, -s * 0.62), c + egui::vec2(0.0, -s * 0.88)], stroke);
        }
        LandmarkKind::PeachForest => {
            // Gnarled trunk + blooming blossom clusters
            p.line_segment([c + egui::vec2(-s * 0.08, s * 0.68), c + egui::vec2(0.0, s * 0.02)], egui::Stroke::new((s * 0.18).max(1.2), egui::Color32::from_rgb(138, 96, 68)));
            p.line_segment([c + egui::vec2(0.0, s * 0.12), c + egui::vec2(-s * 0.38, -s * 0.22)], egui::Stroke::new((s * 0.12).max(1.0), egui::Color32::from_rgb(138, 96, 68)));
            p.line_segment([c + egui::vec2(0.0, s * 0.08), c + egui::vec2(s * 0.36, -s * 0.18)], egui::Stroke::new((s * 0.12).max(1.0), egui::Color32::from_rgb(138, 96, 68)));
            for &(ox, oy, rad) in &[(-0.38, -0.28, 0.32), (0.36, -0.24, 0.30), (0.0, -0.46, 0.36), (-0.12, -0.10, 0.24)] {
                p.circle_filled(c + egui::vec2(s * ox, s * oy), s * rad, accent.linear_multiply(0.88));
            }
        }
        LandmarkKind::HerbValley | LandmarkKind::BoilingCauldron => {
            // Three-legged bronze alchemy furnace / underworld cauldron + rising steam/flame
            let body_c = c + egui::vec2(0.0, s * 0.14);
            p.circle_filled(body_c, s * 0.48, accent.linear_multiply(0.80));
            p.circle_stroke(body_c, s * 0.48, stroke);
            p.line_segment([c + egui::vec2(-s * 0.56, -s * 0.16), c + egui::vec2(s * 0.56, -s * 0.16)], stroke);
            for lx in [-0.34f32, 0.0, 0.34] {
                p.line_segment([c + egui::vec2(s * lx, s * 0.48), c + egui::vec2(s * lx * 1.15, s * 0.78)], stroke);
            }
            let sway = (t * 2.4).sin() * s * 0.12;
            p.add(egui::Shape::line(
                vec![c + egui::vec2(0.0, -s * 0.26), c + egui::vec2(sway, -s * 0.56), c + egui::vec2(-sway * 0.7, -s * 0.82)],
                egui::Stroke::new((s * 0.12).max(1.0), ink.linear_multiply(0.75)),
            ));
        }
        LandmarkKind::BambooManor => {
            // 3 slender bamboo stalks with leaf clusters
            for &(bx, h) in &[(-0.34f32, 0.78f32), (0.0, 0.90), (0.34, 0.72)] {
                p.line_segment([c + egui::vec2(s * bx, s * 0.68), c + egui::vec2(s * bx, -s * h)], egui::Stroke::new((s * 0.14).max(1.1), accent));
                p.line_segment([c + egui::vec2(s * bx, -s * h * 0.4), c + egui::vec2(s * (bx + 0.30), -s * (h * 0.55))], soft);
                p.line_segment([c + egui::vec2(s * bx, -s * h * 0.7), c + egui::vec2(s * (bx - 0.28), -s * (h * 0.85))], soft);
            }
        }
        LandmarkKind::SeaPalace => {
            // Coral portal arch + triple stylized sea waves
            p.line_segment([c + egui::vec2(-s * 0.44, s * 0.24), c + egui::vec2(-s * 0.44, -s * 0.44)], stroke);
            p.line_segment([c + egui::vec2(s * 0.44, s * 0.24), c + egui::vec2(s * 0.44, -s * 0.44)], stroke);
            p.line_segment([c + egui::vec2(-s * 0.68, -s * 0.44), c + egui::vec2(s * 0.68, -s * 0.44)], stroke);
            p.circle_filled(c + egui::vec2(0.0, -s * 0.64), s * 0.16, accent);
            for wy in [0.36f32, 0.62] {
                let wave: Vec<egui::Pos2> = (-3..=3).map(|i| {
                    let f = i as f32 / 3.0;
                    c + egui::vec2(f * s * 0.78, s * wy + (f * 6.0).sin() * s * 0.10)
                }).collect();
                p.add(egui::Shape::line(wave, soft));
            }
        }
        LandmarkKind::SwordPeak | LandmarkKind::BladeFrostPeak => {
            // Three crossed towering ancient stone swords / jagged blade mountain
            for &(ang, len) in &[(-0.28f32, 0.78f32), (0.0, 0.92), (0.28, 0.76)] {
                let dir = egui::vec2(ang.sin(), -ang.cos());
                let perp = egui::vec2(-dir.y, dir.x);
                let base = c + egui::vec2(ang * s * 0.6, s * 0.66);
                let tip = base + dir * (s * len * 1.5);
                p.line_segment([base, tip], egui::Stroke::new((s * 0.16).max(1.2), if ang == 0.0 { ink } else { accent }));
                let guard = base + dir * (s * 0.34);
                p.line_segment([guard - perp * s * 0.22, guard + perp * s * 0.22], stroke);
            }
        }
        LandmarkKind::ThunderSpire => {
            // Tiered lightning pagoda + crackling bolt
            p.add(egui::Shape::convex_polygon(
                vec![c + egui::vec2(-s * 0.46, s * 0.64), c + egui::vec2(0.0, -s * 0.78), c + egui::vec2(s * 0.46, s * 0.64)],
                accent.linear_multiply(0.55), stroke,
            ));
            let flash = 0.55 + 0.45 * (t * 6.0).sin().abs();
            let bolt = vec![
                c + egui::vec2(s * 0.52, -s * 0.72), c + egui::vec2(s * 0.18, -s * 0.18),
                c + egui::vec2(s * 0.44, -s * 0.08), c + egui::vec2(s * 0.06, s * 0.42),
            ];
            p.add(egui::Shape::line(bolt, egui::Stroke::new((s * 0.15).max(1.1), gold.linear_multiply(flash))));
        }
        LandmarkKind::SnowPeak => {
            // Triple crystalline Kunlun ice peaks
            for &(ox, h, w) in &[(-0.36f32, 0.54f32, 0.44f32), (0.34, 0.48, 0.42), (0.0, 0.80, 0.56)] {
                let base_y = c.y + s * 0.62;
                let pts = vec![
                    egui::pos2(c.x + (ox - w) * s, base_y),
                    egui::pos2(c.x + ox * s, c.y - h * s),
                    egui::pos2(c.x + (ox + w) * s, base_y),
                ];
                p.add(egui::Shape::convex_polygon(pts, accent.linear_multiply(0.65), egui::Stroke::new(0.9, ink)));
            }
        }
        LandmarkKind::VolcanoCaldera => {
            // Truncated dark volcano cone + glowing magma vent & rising ember
            let cone = vec![
                c + egui::vec2(-s * 0.78, s * 0.66), c + egui::vec2(-s * 0.28, -s * 0.34),
                c + egui::vec2(s * 0.28, -s * 0.34), c + egui::vec2(s * 0.78, s * 0.66),
            ];
            p.add(egui::Shape::convex_polygon(cone, egui::Color32::from_rgb(76, 36, 30), soft));
            let glow = 0.65 + 0.35 * (t * 3.8).sin();
            p.circle_filled(c + egui::vec2(0.0, -s * 0.38), s * 0.24, egui::Color32::from_rgb(255, 118, 44).linear_multiply(glow));
            p.circle_filled(c + egui::vec2(0.0, -s * 0.68), s * 0.12, gold.linear_multiply(glow));
        }
        LandmarkKind::NetherRift => {
            // Jagged chasm crack + rising violet spirit orb
            let rift = vec![
                c + egui::vec2(-s * 0.66, -s * 0.16), c + egui::vec2(-s * 0.20, s * 0.22),
                c + egui::vec2(s * 0.18, -s * 0.12), c + egui::vec2(s * 0.68, s * 0.26),
            ];
            p.add(egui::Shape::line(rift, egui::Stroke::new((s * 0.22).max(1.5), accent)));
            p.circle_stroke(c, s * 0.52, soft);
            p.circle_filled(c, s * 0.20, gold.linear_multiply(0.8));
        }
        LandmarkKind::CloudGate => {
            // Grand South Heaven Cloud Torii Gate over twin cloud scrolls
            p.line_segment([c + egui::vec2(-s * 0.44, s * 0.54), c + egui::vec2(-s * 0.44, -s * 0.46)], stroke);
            p.line_segment([c + egui::vec2(s * 0.44, s * 0.54), c + egui::vec2(s * 0.44, -s * 0.46)], stroke);
            p.line_segment([c + egui::vec2(-s * 0.80, -s * 0.46), c + egui::vec2(s * 0.80, -s * 0.46)], egui::Stroke::new((s * 0.18).max(1.3), gold));
            p.line_segment([c + egui::vec2(-s * 0.62, -s * 0.20), c + egui::vec2(s * 0.62, -s * 0.20)], soft);
            p.circle_filled(c + egui::vec2(-s * 0.46, s * 0.56), s * 0.22, accent.linear_multiply(0.75));
            p.circle_filled(c + egui::vec2(s * 0.46, s * 0.56), s * 0.22, accent.linear_multiply(0.75));
        }
        LandmarkKind::SkyIsland => {
            // Inverted floating cliff island + miniature pavilion + hanging waterfall
            let rock = vec![
                c + egui::vec2(-s * 0.68, -s * 0.04), c + egui::vec2(s * 0.68, -s * 0.04),
                c + egui::vec2(s * 0.26, s * 0.62), c + egui::vec2(-s * 0.16, s * 0.72),
            ];
            p.add(egui::Shape::convex_polygon(rock, accent.linear_multiply(0.68), stroke));
            p.add(egui::Shape::convex_polygon(
                vec![c + egui::vec2(-s * 0.36, -s * 0.06), c + egui::vec2(0.0, -s * 0.56), c + egui::vec2(s * 0.36, -s * 0.06)],
                gold.linear_multiply(0.88), egui::Stroke::NONE,
            ));
            p.line_segment([c + egui::vec2(s * 0.26, 0.0), c + egui::vec2(s * 0.26, s * 0.78)], egui::Stroke::new((s * 0.14).max(1.0), JADE_HI));
        }
        LandmarkKind::JadeLotusPool => {
            // Sculpted blooming 5-petal Xianxia lotus over jade pool
            for &deg in &[-54.0f32, -26.0, 0.0, 26.0, 54.0] {
                let rad = deg.to_radians();
                let tip = c + egui::vec2(rad.sin() * s * 0.74, -rad.cos() * s * 0.68 + s * 0.16);
                let l = c + egui::vec2((rad - 0.35).sin() * s * 0.32, s * 0.28);
                let r = c + egui::vec2((rad + 0.35).sin() * s * 0.32, s * 0.28);
                p.add(egui::Shape::convex_polygon(vec![l, tip, r], accent.linear_multiply(0.75), egui::Stroke::new(0.8, gold)));
            }
            p.line_segment([c + egui::vec2(-s * 0.72, s * 0.44), c + egui::vec2(s * 0.72, s * 0.44)], soft);
        }
        LandmarkKind::StarObservatory => {
            // Intersecting celestial armillary rings + rotating starlight
            p.circle_stroke(c, s * 0.64, soft);
            let spin = t * 0.45;
            for k in 0..4 {
                let a = spin + k as f32 * TAU * 0.25;
                let pt = c + egui::vec2(a.cos() * s * 0.64, a.sin() * s * 0.64);
                p.circle_filled(pt, s * 0.11, gold);
            }
            p.line_segment([c + egui::vec2(-s * 0.54, -s * 0.30), c + egui::vec2(s * 0.54, s * 0.30)], stroke);
            p.circle_filled(c, s * 0.18, gold);
        }
        LandmarkKind::TaijiApex | LandmarkKind::SamsaraAbyss => {
            // Radiant Taiji / Six-Path Samsara Wheel with rotating spokes
            let spin = if kind == LandmarkKind::TaijiApex { t * 0.35 } else { -t * 0.42 };
            let spokes = if kind == LandmarkKind::TaijiApex { 8 } else { 6 };
            p.circle_stroke(c, s * 0.70, stroke);
            p.circle_stroke(c, s * 0.36, soft);
            for k in 0..spokes {
                let a = spin + k as f32 * TAU / spokes as f32;
                let p0 = c + egui::vec2(a.cos() * s * 0.36, a.sin() * s * 0.36);
                let p1 = c + egui::vec2(a.cos() * s * 0.70, a.sin() * s * 0.70);
                p.line_segment([p0, p1], soft);
            }
            p.circle_filled(c, s * 0.18, if kind == LandmarkKind::TaijiApex { gold } else { PVP_HI });
        }
        LandmarkKind::GhostGate => {
            // Horned Underworld Ghost Gate silhouette + hanging spectral lantern
            p.line_segment([c + egui::vec2(-s * 0.46, s * 0.66), c + egui::vec2(-s * 0.46, -s * 0.38)], soft);
            p.line_segment([c + egui::vec2(s * 0.46, s * 0.66), c + egui::vec2(s * 0.46, -s * 0.38)], soft);
            let roof = vec![
                c + egui::vec2(-s * 0.82, -s * 0.56), c + egui::vec2(-s * 0.50, -s * 0.30),
                c + egui::vec2(s * 0.50, -s * 0.30), c + egui::vec2(s * 0.82, -s * 0.56),
            ];
            p.add(egui::Shape::line(roof, egui::Stroke::new((s * 0.18).max(1.3), accent)));
            p.circle_filled(c + egui::vec2(0.0, -s * 0.04), s * 0.16, SAFE_HI.linear_multiply(0.9));
        }
        LandmarkKind::NaiheBridge => {
            // Arched stone bridge over spectral turquoise river
            let arch: Vec<egui::Pos2> = (-4..=4).map(|i| {
                let f = i as f32 / 4.0;
                c + egui::vec2(f * s * 0.76, (f * f - 0.55) * s * 0.68)
            }).collect();
            p.add(egui::Shape::line(arch, egui::Stroke::new((s * 0.18).max(1.3), gold)));
            p.line_segment([c + egui::vec2(-s * 0.74, s * 0.48), c + egui::vec2(s * 0.74, s * 0.48)], soft);
        }
        LandmarkKind::IronMirrorTree => {
            // Ancient twisted iron branches framing an upright mirror orb
            p.line_segment([c + egui::vec2(0.0, s * 0.68), c + egui::vec2(0.0, s * 0.10)], soft);
            p.line_segment([c + egui::vec2(0.0, s * 0.20), c + egui::vec2(-s * 0.56, -s * 0.24)], soft);
            p.line_segment([c + egui::vec2(0.0, s * 0.20), c + egui::vec2(s * 0.56, -s * 0.24)], soft);
            p.circle_filled(c + egui::vec2(0.0, -s * 0.24), s * 0.34, accent.linear_multiply(0.45));
            p.circle_stroke(c + egui::vec2(0.0, -s * 0.24), s * 0.34, stroke);
        }
    }
}
