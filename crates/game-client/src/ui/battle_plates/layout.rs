//! Pure-functional 2.5D projection & deterministic 2D collision-avoidance layout solver
//! for battlefield unit overhead vital bars (HP + ally MP) and underfoot single-line nameplates.

use std::sync::Arc;

use shared_proto::{BattleUnitSnapshot, UnitRef};
use xianforge_core::core::math3d::Vec3;

use crate::battle_scene::{format_status_badge, BattleClientState};
use crate::render_core::Camera25D;
use crate::ui::ui_battle_capture::capturable_overhead_badge_lines;
use crate::ui::ui_battle_summon::self_pet_ref;
use crate::ui::ui_battle_target::PendingBattleAction;
use crate::ui::ui_theme::{GOLD_HI, JADE_HI, TEXT_PRIMARY, TEXT_SECONDARY};

pub(super) const BAR_PAD_X: f32 = 2.5;
pub(super) const BAR_PAD_Y: f32 = 2.5;
pub(super) const ALLY_BAR_INNER_W: f32 = 64.0;
pub(super) const HP_BAR_H: f32 = 5.5;
pub(super) const MP_BAR_H: f32 = 4.5;
pub(super) const BAR_GAP_Y: f32 = 2.0;
pub(super) const NAME_FONT_SIZE: f32 = 10.5;
pub(super) const NAME_PAD_X: f32 = 5.0;
pub(super) const NAME_PAD_Y: f32 = 1.5;
const LAYOUT_PAD: f32 = 2.0;

const ALLY_PET_NAME_COL: egui::Color32 = egui::Color32::from_rgb(134, 240, 192);
const ENEMY_PET_NAME_COL: egui::Color32 = egui::Color32::from_rgb(255, 220, 164);

/// Immutable resolved screen-space layout for one battlefield unit (character or pet).
#[derive(Debug, Clone, PartialEq)]
pub struct BattleUnitPlateLayout {
    pub unit_ref: UnitRef,
    pub is_ally: bool,
    pub is_pet: bool,
    pub is_self: bool,
    pub is_selected: bool,
    pub alive: bool,
    pub show_hp_bar: bool,
    pub show_mp_bar: bool,
    pub has_overhead_plate: bool,
    pub hp_frac: f32,
    pub mp_frac: f32,
    pub has_shield: bool,
    pub display_name: String,
    pub bar_rect: egui::Rect,
    pub name_rect: egui::Rect,
}

pub(super) struct MeasuredUnitPlate {
    pub unit_ref: UnitRef,
    pub is_ally: bool,
    pub is_pet: bool,
    pub is_self: bool,
    pub is_selected: bool,
    pub alive: bool,
    pub show_hp_bar: bool,
    pub show_mp_bar: bool,
    pub has_overhead_plate: bool,
    pub hp_frac: f32,
    pub mp_frac: f32,
    pub has_shield: bool,
    pub display_name: String,
    pub name_color: egui::Color32,
    pub ideal_bar_rect: egui::Rect,
    pub ideal_name_rect: egui::Rect,
    pub name_galley: Option<Arc<egui::Galley>>,
    pub badge_galleys: Vec<(Arc<egui::Galley>, egui::Color32)>,
    pub status_chips: Vec<(String, egui::Color32)>,
}

/// Pure live world position of a battlefield unit including active lunge/dash & hitstop vibration offsets.
pub fn unit_live_world_pos(battle: &BattleClientState, uref: UnitRef) -> [f32; 3] {
    let (mut pos, _) = battle.unit_world_pos(uref);
    if let Some(ov) = battle.unit_overrides.get(&uref) {
        pos[0] += ov.world_offset[0];
        pos[1] += ov.world_offset[1];
        pos[2] += ov.world_offset[2];
    }
    let vibe = battle.unit_hitstops.vibration_offset(uref);
    pos[0] += vibe[0];
    pos[2] += vibe[2];
    pos
}

/// Pure helper returning the formatted battlefield display name for any character or pet.
pub fn format_unit_plate_name(u: &BattleUnitSnapshot) -> String {
    let base = match u.role_tag.as_deref() {
        Some(tag) if !tag.is_empty() => format!("[{tag}]{}", u.name),
        _ => u.name.clone(),
    };
    if u.alive { base } else { format!("{base}[倒]") }
}

/// Pure helper selecting crisp Guofeng name color by side, unit role (character vs pet) & life state.
pub const fn unit_plate_name_color(
    is_ally: bool,
    is_pet: bool,
    is_self: bool,
    alive: bool,
) -> egui::Color32 {
    if !alive {
        TEXT_SECONDARY
    } else if is_self {
        GOLD_HI
    } else if is_ally {
        if is_pet { ALLY_PET_NAME_COL } else { JADE_HI }
    } else if is_pet {
        ENEMY_PET_NAME_COL
    } else {
        TEXT_PRIMARY
    }
}

/// Pure helper computing fixed HUD exclusion zones (top-left hero/pet card, top-center timer, right command rail).
pub fn battle_hud_exclusion_rects(screen: egui::Rect, has_active_pet: bool) -> [egui::Rect; 3] {
    let top_left_w = if has_active_pet { 370.0 } else { 236.0 };
    let top_left = egui::Rect::from_min_max(
        screen.min,
        egui::pos2((screen.min.x + top_left_w).min(screen.max.x), (screen.min.y + 106.0).min(screen.max.y)),
    );
    let top_center = egui::Rect::from_min_max(
        egui::pos2((screen.center().x - 246.0).max(screen.min.x), screen.min.y),
        egui::pos2((screen.center().x + 246.0).min(screen.max.x), (screen.min.y + 104.0).min(screen.max.y)),
    );
    let rail_inset = crate::ui::ui_battle_rail::battle_rail_right_inset(screen.width());
    let rail_y = crate::ui::ui_battle_rail::BATTLE_RAIL_Y_OFFSET;
    let rail_max_x = (screen.max.x - rail_inset + 6.0).clamp(screen.min.x, screen.max.x);
    let rail_min_x = (rail_max_x - 124.0).max(screen.min.x);
    let right_rail = egui::Rect::from_min_max(
        egui::pos2(rail_min_x, (screen.center().y + rail_y - 178.0).max(screen.min.y)),
        egui::pos2(rail_max_x, (screen.center().y + rail_y + 178.0).min(screen.max.y)),
    );
    [top_left, top_center, right_rail]
}

fn clamp_rect_to_bounds(r: egui::Rect, bounds: egui::Rect) -> egui::Rect {
    let w = r.width().min(bounds.width().max(1.0));
    let h = r.height().min(bounds.height().max(1.0));
    let x = r.min.x.clamp(bounds.min.x, (bounds.max.x - w).max(bounds.min.x));
    let y = r.min.y.clamp(bounds.min.y, (bounds.max.y - h).max(bounds.min.y));
    egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
}

fn push_rect_out_of_blocked(
    mut r: egui::Rect,
    blocked: &[egui::Rect],
    bounds: egui::Rect,
) -> egui::Rect {
    for &b in blocked {
        let ox = r.max.x.min(b.max.x) - r.min.x.max(b.min.x);
        let oy = r.max.y.min(b.max.y) - r.min.y.max(b.min.y);
        if ox > 0.0 && oy > 0.0 {
            if b.min.y <= bounds.min.y + 20.0 {
                let down = (b.max.y + LAYOUT_PAD) - r.min.y;
                let right = (b.max.x + LAYOUT_PAD) - r.min.x;
                if right < down * 0.65 && r.max.x + right <= bounds.max.x {
                    r = r.translate(egui::vec2(right, 0.0));
                } else {
                    r = r.translate(egui::vec2(0.0, down));
                }
            } else if b.max.x >= bounds.max.x - 20.0 {
                let left = r.max.x - (b.min.x - LAYOUT_PAD);
                r = r.translate(egui::vec2(-left, 0.0));
            } else if oy <= ox {
                let dy = if r.center().y < b.center().y { -(r.max.y - (b.min.y - LAYOUT_PAD)) } else { (b.max.y + LAYOUT_PAD) - r.min.y };
                r = r.translate(egui::vec2(0.0, dy));
            } else {
                let dx = if r.center().x < b.center().x { -(r.max.x - (b.min.x - LAYOUT_PAD)) } else { (b.max.x + LAYOUT_PAD) - r.min.x };
                r = r.translate(egui::vec2(dx, 0.0));
            }
            r = clamp_rect_to_bounds(r, bounds);
        }
    }
    r
}

/// Pure deterministic iterative 2D separation solver eliminating pairwise plate & HUD overlaps.
pub fn resolve_non_overlapping_rects(
    ideal_rects: &[egui::Rect],
    screen: egui::Rect,
    blocked: &[egui::Rect],
) -> Vec<egui::Rect> {
    let bounds = screen.shrink2(egui::vec2(4.0, 4.0));
    let mut rects: Vec<egui::Rect> = ideal_rects
        .iter()
        .map(|&r| push_rect_out_of_blocked(clamp_rect_to_bounds(r, bounds), blocked, bounds))
        .collect();

    for _ in 0..48 {
        let mut moved = false;
        let len = rects.len();
        for i in 0..len {
            for j in (i + 1)..len {
                let (ri, rj) = (rects[i], rects[j]);
                let px = ri.max.x.min(rj.max.x) - ri.min.x.max(rj.min.x) + LAYOUT_PAD;
                let py = ri.max.y.min(rj.max.y) - ri.min.y.max(rj.min.y) + LAYOUT_PAD;
                if px > 0.0 && py > 0.0 {
                    moved = true;
                    let (ti, tj) = if py <= px * 1.6 {
                        let s = py * 0.5 + 0.5;
                        if ri.center().y <= rj.center().y { (egui::vec2(0.0, -s), egui::vec2(0.0, s)) } else { (egui::vec2(0.0, s), egui::vec2(0.0, -s)) }
                    } else {
                        let s = px * 0.5 + 0.5;
                        if ri.center().x <= rj.center().x { (egui::vec2(-s, 0.0), egui::vec2(s, 0.0)) } else { (egui::vec2(s, 0.0), egui::vec2(-s, 0.0)) }
                    };
                    let ni = push_rect_out_of_blocked(clamp_rect_to_bounds(ri.translate(ti), bounds), blocked, bounds);
                    let mut nj = push_rect_out_of_blocked(clamp_rect_to_bounds(rj.translate(tj), bounds), blocked, bounds);
                    // If `ni` got pinned against a HUD exclusion wall, transfer remaining push to `nj`!
                    let rx = ni.max.x.min(nj.max.x) - ni.min.x.max(nj.min.x) + LAYOUT_PAD;
                    let ry = ni.max.y.min(nj.max.y) - ni.min.y.max(nj.min.y) + LAYOUT_PAD;
                    if rx > 0.0 && ry > 0.0 {
                        let extra = if ry <= rx * 1.6 {
                            egui::vec2(0.0, if nj.center().y >= ni.center().y { ry + 0.5 } else { -(ry + 0.5) })
                        } else {
                            egui::vec2(if nj.center().x >= ni.center().x { rx + 0.5 } else { -(rx + 0.5) }, 0.0)
                        };
                        nj = push_rect_out_of_blocked(clamp_rect_to_bounds(nj.translate(extra), bounds), blocked, bounds);
                    }
                    rects[i] = ni;
                    rects[j] = nj;
                }
            }
        }
        if !moved { break; }
    }
    rects
}

fn estimate_text_size(text: &str, font_size: f32) -> egui::Vec2 {
    let width: f32 = text.chars().map(|ch| if ch.is_ascii() { font_size * 0.58 } else { font_size * 1.02 }).sum();
    egui::vec2(width.max(font_size), font_size * 1.28)
}

pub(super) fn build_measured_plates(
    battle: &BattleClientState,
    screen: egui::Rect,
    pending_action: Option<&PendingBattleAction>,
    pulse: f32,
    painter: Option<&egui::Painter>,
) -> Vec<MeasuredUnitPlate> {
    let Some(snap) = battle.snapshot.as_ref() else { return Vec::new(); };
    let (vw, vh) = (screen.width().max(1.0).round() as u32, screen.height().max(1.0).round() as u32);
    let cam = battle.camera_rig.apply_to_camera(Camera25D::battle_turn_based());

    let mut units: Vec<&BattleUnitSnapshot> = snap.units.iter().collect();
    units.sort_by_key(|u| (u.unit_ref.side as u8, u.unit_ref.slot));

    let mut out = Vec::with_capacity(units.len());
    for u in units {
        let pos = unit_live_world_pos(battle, u.unit_ref);
        let head_y = if u.is_pet { 1.32 } else { 2.02 };
        let Some([hu, hv]) = cam.project_to_norm(Vec3::new(pos[0], pos[1] + head_y, pos[2]), vw, vh) else { continue; };
        let Some([fu, fv]) = cam.project_to_norm(Vec3::new(pos[0], pos[1], pos[2]), vw, vh) else { continue; };
        if !(-0.35..=1.35).contains(&hu) || !(-0.35..=1.35).contains(&hv) { continue; }

        let is_ally = u.unit_ref.side == battle.self_unit_ref.side;
        let is_self = u.unit_ref == battle.self_unit_ref;
        let is_selected = battle.selected_target == Some(u.unit_ref);
        let hp_frac = if u.alive { (u.hp as f32 / u.max_hp.max(1) as f32).clamp(0.0, 1.0) } else { 0.0 };
        let mp_frac = if u.max_mp > 0 { (u.mp as f32 / u.max_mp as f32).clamp(0.0, 1.0) } else { 0.0 };

        let display_name = format_unit_plate_name(u);
        let name_color = unit_plate_name_color(is_ally, u.is_pet, is_self, u.alive);
        let (name_size, name_galley) = if let Some(p) = painter {
            let g = p.layout_no_wrap(display_name.clone(), egui::FontId::proportional(NAME_FONT_SIZE), name_color);
            (g.size(), Some(g))
        } else {
            (estimate_text_size(&display_name, NAME_FONT_SIZE), None)
        };

        let badge_lines = capturable_overhead_badge_lines(battle, u, pending_action, pulse);
        let (mut badge_w, mut badge_h) = (0.0_f32, 0.0_f32);
        let mut badge_galleys = Vec::with_capacity(badge_lines.len());
        for (txt, col, sz) in badge_lines {
            let bsz = if let Some(p) = painter {
                let g = p.layout_no_wrap(txt, egui::FontId::proportional(sz), col);
                let s = g.size();
                badge_galleys.push((g, col));
                s
            } else {
                estimate_text_size(&txt, sz)
            };
            badge_w = badge_w.max(bsz.x);
            badge_h += bsz.y + 1.5;
        }

        let show_hp_bar = is_ally;
        let show_mp_bar = is_ally;
        let status_chips: Vec<(String, egui::Color32)> = if u.alive {
            u.statuses
                .iter()
                .take(4)
                .map(|st| {
                    let b = format_status_badge(st);
                    let col = if b.is_negative {
                        egui::Color32::from_rgb(246, 118, 126)
                    } else {
                        egui::Color32::from_rgb(104, 232, 188)
                    };
                    let glyph = b.short_label.chars().next().map(|c| c.to_string()).unwrap_or_else(|| "印".into());
                    (format!("{glyph}{}", b.remaining_turns), col)
                })
                .collect()
        } else {
            Vec::new()
        };
        let has_overhead_plate =
            show_hp_bar || show_mp_bar || !badge_galleys.is_empty() || !status_chips.is_empty();
        let bars_only_h = if show_hp_bar && show_mp_bar {
            HP_BAR_H + BAR_GAP_Y + MP_BAR_H
        } else if show_hp_bar {
            HP_BAR_H
        } else {
            0.0
        };
        let chips_h = if status_chips.is_empty() {
            0.0
        } else if bars_only_h > 0.0 {
            13.0
        } else {
            11.5
        };
        let ideal_bar_rect = if has_overhead_plate {
            let base_w = if show_hp_bar { ALLY_BAR_INNER_W } else { 0.0 };
            let chips_w = if status_chips.is_empty() {
                0.0
            } else {
                status_chips.len() as f32 * 15.5
            };
            let bar_inner_w = base_w.max(badge_w).max(chips_w).max(18.0);
            let bar_w = bar_inner_w + BAR_PAD_X * 2.0;
            let bar_h = bars_only_h + badge_h + chips_h + BAR_PAD_Y * 2.0;
            egui::Rect::from_min_size(
                egui::pos2(screen.min.x + hu * screen.width() - bar_w * 0.5, screen.min.y + hv * screen.height() - bar_h - 3.0),
                egui::vec2(bar_w, bar_h),
            )
        } else {
            egui::Rect::NOTHING
        };

        let (name_w, name_h) = (name_size.x + NAME_PAD_X * 2.0, name_size.y + NAME_PAD_Y * 2.0);
        let ideal_name_rect = egui::Rect::from_min_size(
            egui::pos2(screen.min.x + fu * screen.width() - name_w * 0.5, screen.min.y + fv * screen.height() + 2.0),
            egui::vec2(name_w, name_h),
        );

        out.push(MeasuredUnitPlate {
            unit_ref: u.unit_ref, is_ally, is_pet: u.is_pet, is_self, is_selected,
            alive: u.alive, show_hp_bar, show_mp_bar, has_overhead_plate,
            hp_frac, mp_frac, has_shield: u.alive && u.shield > 0,
            display_name, name_color, ideal_bar_rect, ideal_name_rect, name_galley, badge_galleys, status_chips,
        });
    }
    out
}

pub(super) fn solve_layouts(
    battle: &BattleClientState,
    measured: &[MeasuredUnitPlate],
    screen: egui::Rect,
) -> Vec<BattleUnitPlateLayout> {
    let has_active_pet = self_pet_ref(battle)
        .and_then(|pr| battle.snapshot.as_ref()?.units.iter().find(|u| u.unit_ref == pr && u.alive))
        .is_some();
    let blocked = battle_hud_exclusion_rects(screen, has_active_pet);

    let mut ideal_rects = Vec::with_capacity(measured.len() * 2);
    let mut slots: Vec<(Option<usize>, usize)> = Vec::with_capacity(measured.len());
    for m in measured {
        let bar_slot = if m.has_overhead_plate {
            let idx = ideal_rects.len();
            ideal_rects.push(m.ideal_bar_rect);
            Some(idx)
        } else {
            None
        };
        let name_slot = ideal_rects.len();
        ideal_rects.push(m.ideal_name_rect);
        slots.push((bar_slot, name_slot));
    }
    let resolved = resolve_non_overlapping_rects(&ideal_rects, screen, &blocked);

    measured
        .iter()
        .zip(slots.iter())
        .map(|(m, &(bar_slot, name_slot))| BattleUnitPlateLayout {
            unit_ref: m.unit_ref, is_ally: m.is_ally, is_pet: m.is_pet, is_self: m.is_self,
            is_selected: m.is_selected, alive: m.alive,
            show_hp_bar: m.show_hp_bar, show_mp_bar: m.show_mp_bar,
            has_overhead_plate: m.has_overhead_plate,
            hp_frac: m.hp_frac, mp_frac: m.mp_frac, has_shield: m.has_shield,
            display_name: m.display_name.clone(),
            bar_rect: bar_slot.map(|i| resolved[i]).unwrap_or(egui::Rect::NOTHING),
            name_rect: resolved[name_slot],
        })
        .collect()
}

/// Pure headless layout computation (for unit tests & telemetry inspection without GPU/fonts).
pub fn compute_battle_plate_layouts(
    battle: &BattleClientState,
    screen: egui::Rect,
    pending_action: Option<&PendingBattleAction>,
    pulse: f32,
) -> Vec<BattleUnitPlateLayout> {
    let measured = build_measured_plates(battle, screen, pending_action, pulse, None);
    solve_layouts(battle, &measured, screen)
}
