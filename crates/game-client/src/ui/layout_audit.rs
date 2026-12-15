//! Runtime-Toggleable Pure-Functional HUD / Plate / Button Layout & Glyph Audit Gate.
//!
//! Enforces zero illegal overlap area across HUD panels, buttons, top battle plaques, and 10v10
//! unit plates, verifies viewport containment & text width bounds, flags replacement/missing glyphs
//! (`\u{FFFD}`, `□`, `??`, embedded ASCII `?`), and exports structured JSON audit reports.

use egui::Context;

const AUDIT_ENABLED_KEY: &str = "xm_runtime_layout_audit_enabled";
const AUDIT_LAST_JSON_KEY: &str = "xm_runtime_layout_audit_last_json";
const OVERLAP_AREA_EPSILON: f32 = 1.0;
const BOUNDS_EPSILON_PX: f32 = 0.5;
const TEXT_CLIP_EPSILON_PX: f32 = 2.0;

#[derive(Debug, Clone)]
pub struct AuditRect {
    pub id: String,
    pub group: String,
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
    pub allow_overlap_groups: Vec<String>,
}

impl AuditRect {
    pub fn from_egui(id: impl Into<String>, group: impl Into<String>, rect: egui::Rect) -> Self {
        Self {
            id: id.into(),
            group: group.into(),
            min_x: rect.min.x,
            min_y: rect.min.y,
            max_x: rect.max.x,
            max_y: rect.max.y,
            allow_overlap_groups: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AuditTextSample {
    pub id: String,
    pub text: String,
    pub measured_width: f32,
    pub container_width: f32,
}

#[derive(Debug, Clone)]
pub struct OverlapViolation {
    pub a_id: String,
    pub b_id: String,
    pub overlap_w: f32,
    pub overlap_h: f32,
    pub overlap_area: f32,
}

#[derive(Debug, Clone)]
pub struct ClipViolation {
    pub id: String,
    pub overflow_px: f32,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct GlyphViolation {
    pub id: String,
    pub bad_fragment: String,
}

#[derive(Debug, Clone)]
pub struct LayoutAuditReport {
    pub viewport_w: f32,
    pub viewport_h: f32,
    pub rect_count: usize,
    pub text_count: usize,
    pub overlaps: Vec<OverlapViolation>,
    pub out_of_bounds: Vec<ClipViolation>,
    pub text_clips: Vec<ClipViolation>,
    pub glyph_issues: Vec<GlyphViolation>,
    pub passed: bool,
}

pub fn set_runtime_layout_audit_enabled(ctx: &Context, enabled: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(AUDIT_ENABLED_KEY), enabled));
}

pub fn is_runtime_layout_audit_enabled(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(egui::Id::new(AUDIT_ENABLED_KEY)).unwrap_or(false))
}

pub fn last_audit_report_json(ctx: &Context) -> Option<String> {
    ctx.data(|d| d.get_temp::<String>(egui::Id::new(AUDIT_LAST_JSON_KEY)))
}

/// Pure pairwise rectangle overlap dimensions `(w, h, area)`.
pub fn rect_intersection_area(a: &AuditRect, b: &AuditRect) -> (f32, f32, f32) {
    let ow = (a.max_x.min(b.max_x) - a.min_x.max(b.min_x)).max(0.0);
    let oh = (a.max_y.min(b.max_y) - a.min_y.max(b.min_y)).max(0.0);
    (ow, oh, ow * oh)
}

fn is_cjk(c: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&c) || ('\u{3400}'..='\u{4DBF}').contains(&c)
}

/// Pure detector for replacement/missing glyph artifacts (`\u{FFFD}`, tofu `□`, `??`, embedded ASCII `?`).
pub fn detect_missing_glyph_markers(text: &str) -> Option<String> {
    if text.contains('\u{FFFD}') {
        return Some("\\u{FFFD} replacement char".into());
    }
    if text.contains('\u{25A1}') || text.contains('\u{25AF}') {
        return Some("tofu glyph box".into());
    }
    if text.contains("??") {
        return Some("repeated '??' missing-glyph fallback".into());
    }
    let chars: Vec<char> = text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c == '?' {
            let prev_cjk = i > 0 && is_cjk(chars[i - 1]);
            let next_cjk = i + 1 < chars.len() && is_cjk(chars[i + 1]);
            let lone_q = chars.len() == 1;
            if prev_cjk || next_cjk || lone_q {
                return Some(format!("suspicious '?' missing glyph in '{text}'"));
            }
        }
    }
    None
}

fn allows_overlap(a: &AuditRect, b: &AuditRect) -> bool {
    a.allow_overlap_groups.iter().any(|g| g == &b.group)
        || b.allow_overlap_groups.iter().any(|g| g == &a.group)
}

/// Pure HUD/plate/button collision, bounds clipping, text overflow, and glyph integrity audit.
pub fn audit_hud_layout(
    viewport_w: f32,
    viewport_h: f32,
    rects: &[AuditRect],
    texts: &[AuditTextSample],
) -> LayoutAuditReport {
    let mut overlaps = Vec::new();
    let mut out_of_bounds = Vec::new();
    let mut text_clips = Vec::new();
    let mut glyph_issues = Vec::new();

    for r in rects {
        let mut worst = 0.0f32;
        let mut reason = String::new();
        if r.min_x < -BOUNDS_EPSILON_PX {
            worst = worst.max(-r.min_x);
            reason = format!("left bleed {:.1}px", -r.min_x);
        }
        if r.min_y < -BOUNDS_EPSILON_PX {
            worst = worst.max(-r.min_y);
            reason = format!("top bleed {:.1}px", -r.min_y);
        }
        if r.max_x > viewport_w + BOUNDS_EPSILON_PX {
            let ov = r.max_x - viewport_w;
            if ov > worst { worst = ov; reason = format!("right bleed {:.1}px", ov); }
        }
        if r.max_y > viewport_h + BOUNDS_EPSILON_PX {
            let ov = r.max_y - viewport_h;
            if ov > worst { worst = ov; reason = format!("bottom bleed {:.1}px", ov); }
        }
        if worst > 0.0 {
            out_of_bounds.push(ClipViolation { id: r.id.clone(), overflow_px: worst, reason });
        }
    }

    for i in 0..rects.len() {
        for j in (i + 1)..rects.len() {
            let (a, b) = (&rects[i], &rects[j]);
            if allows_overlap(a, b) {
                continue;
            }
            let (ow, oh, area) = rect_intersection_area(a, b);
            if area > OVERLAP_AREA_EPSILON {
                overlaps.push(OverlapViolation {
                    a_id: a.id.clone(),
                    b_id: b.id.clone(),
                    overlap_w: ow,
                    overlap_h: oh,
                    overlap_area: area,
                });
            }
        }
    }

    for t in texts {
        if t.container_width > 0.0 && t.measured_width > t.container_width + TEXT_CLIP_EPSILON_PX {
            let ov = t.measured_width - t.container_width;
            text_clips.push(ClipViolation {
                id: t.id.clone(),
                overflow_px: ov,
                reason: format!("text width {:.1} > container {:.1}", t.measured_width, t.container_width),
            });
        }
        if let Some(frag) = detect_missing_glyph_markers(&t.text) {
            glyph_issues.push(GlyphViolation { id: t.id.clone(), bad_fragment: frag });
        }
    }

    let passed = overlaps.is_empty()
        && out_of_bounds.is_empty()
        && text_clips.is_empty()
        && glyph_issues.is_empty();

    LayoutAuditReport {
        viewport_w,
        viewport_h,
        rect_count: rects.len(),
        text_count: texts.len(),
        overlaps,
        out_of_bounds,
        text_clips,
        glyph_issues,
        passed,
    }
}

/// Run layout audit when enabled on `ctx` and cache the latest JSON snapshot inside `ctx` temp storage.
pub fn record_runtime_layout_audit(
    ctx: &Context,
    rects: &[AuditRect],
    texts: &[AuditTextSample],
) -> Option<LayoutAuditReport> {
    if !is_runtime_layout_audit_enabled(ctx) {
        return None;
    }
    let vp = ctx.viewport_rect();
    let report = audit_hud_layout(vp.width(), vp.height(), rects, texts);
    let json = layout_report_to_json(&report);
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(AUDIT_LAST_JSON_KEY), json));
    Some(report)
}

fn jesc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Pure structured JSON serializer for CI consumption (zero dynamic reflection).
pub fn layout_report_to_json(r: &LayoutAuditReport) -> String {
    let ovs: Vec<String> = r.overlaps.iter().map(|o| {
        format!(
            "{{\"a\":\"{}\",\"b\":\"{}\",\"w\":{:.1},\"h\":{:.1},\"area\":{:.1}}}",
            jesc(&o.a_id), jesc(&o.b_id), o.overlap_w, o.overlap_h, o.overlap_area
        )
    }).collect();
    let oobs: Vec<String> = r.out_of_bounds.iter().map(|c| {
        format!("{{\"id\":\"{}\",\"overflow_px\":{:.1},\"reason\":\"{}\"}}", jesc(&c.id), c.overflow_px, jesc(&c.reason))
    }).collect();
    let clips: Vec<String> = r.text_clips.iter().map(|c| {
        format!("{{\"id\":\"{}\",\"overflow_px\":{:.1},\"reason\":\"{}\"}}", jesc(&c.id), c.overflow_px, jesc(&c.reason))
    }).collect();
    let glyphs: Vec<String> = r.glyph_issues.iter().map(|g| {
        format!("{{\"id\":\"{}\",\"issue\":\"{}\"}}", jesc(&g.id), jesc(&g.bad_fragment))
    }).collect();
    format!(
        "{{\"viewport\":[{:.0},{:.0}],\"rect_count\":{},\"text_count\":{},\"passed\":{},\"overlaps\":[{}],\"out_of_bounds\":[{}],\"text_clips\":[{}],\"glyph_issues\":[{}]}}",
        r.viewport_w, r.viewport_h, r.rect_count, r.text_count, r.passed,
        ovs.join(","), oobs.join(","), clips.join(","), glyphs.join(",")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(id: &str, grp: &str, x0: f32, y0: f32, x1: f32, y1: f32) -> AuditRect {
        AuditRect {
            id: id.into(), group: grp.into(), min_x: x0, min_y: y0, max_x: x1, max_y: y1,
            allow_overlap_groups: Vec::new(),
        }
    }

    #[test]
    fn clean_hud_and_battle_plates_pass_and_serialize_json() {
        let rects = vec![
            mk("top_banner", "hud", 420.0, 10.0, 860.0, 54.0),
            mk("tier_badge", "hud", 540.0, 60.0, 740.0, 88.0),
            mk("plate_a0", "plate", 180.0, 260.0, 290.0, 304.0),
            mk("plate_b0", "plate", 980.0, 260.0, 1090.0, 304.0),
            mk("cmd_rail", "hud", 1152.0, 180.0, 1268.0, 560.0),
        ];
        let texts = vec![
            AuditTextSample { id: "banner_title".into(), text: "天京云台 · 7★甲+".into(), measured_width: 148.0, container_width: 200.0 },
            AuditTextSample { id: "btn_cast".into(), text: "御剑破星".into(), measured_width: 56.0, container_width: 84.0 },
        ];
        let rep = audit_hud_layout(1280.0, 720.0, &rects, &texts);
        assert!(rep.passed, "expected clean layout to pass: {:?}", layout_report_to_json(&rep));
        let json = layout_report_to_json(&rep);
        assert!(json.contains("\"passed\":true") && json.contains("\"overlaps\":[]"));
    }

    #[test]
    fn fault_injections_overlap_oob_clip_and_missing_glyph_rejected() {
        let rects = vec![
            mk("top_banner", "hud", 420.0, 10.0, 860.0, 58.0),
            mk("tier_badge", "hud", 540.0, 42.0, 740.0, 82.0), // overlaps top_banner!
            mk("offscreen_btn", "hud", 1220.0, 680.0, 1300.0, 712.0), // bleeds right!
        ];
        let texts = vec![
            AuditTextSample { id: "clipped_lbl".into(), text: "玄雷惊蛰·天雷破盾决".into(), measured_width: 162.0, container_width: 110.0 },
            AuditTextSample { id: "bad_glyph_q".into(), text: "九霄灵?丹".into(), measured_width: 60.0, container_width: 120.0 },
            AuditTextSample { id: "bad_glyph_fffd".into(), text: "仙盟\u{FFFD}道".into(), measured_width: 60.0, container_width: 120.0 },
        ];
        let rep = audit_hud_layout(1280.0, 720.0, &rects, &texts);
        assert!(!rep.passed);
        assert_eq!(rep.overlaps.len(), 1);
        assert_eq!(rep.out_of_bounds.len(), 1);
        assert_eq!(rep.text_clips.len(), 1);
        assert_eq!(rep.glyph_issues.len(), 2);
    }
}
