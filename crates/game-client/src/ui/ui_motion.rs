//! Pure-Functional Guofeng UI Micro-Interaction & Motion Engine (`ui_motion.rs`).
//!
//! Zero OOP classes, frame-rate independent, lag-spike resilient (`dt` sub-stepped <= 1/120s):
//! - Restrained Guofeng easing (`ease_out_cubic`, `ease_in_out_cubic`, `ease_out_back`)
//! - Critically/under-damped `Spring1D` solver with guaranteed stability across 10fps..240fps
//! - Modal scroll unfurl & micro-scale (`190ms` open / `130ms` close)
//! - Button hover lift & `90ms` tactile click spring rebound
//! - Delayed white/gold Catch-Up Health Bar (`step_catchup_bar`)
//! - Smooth Silver / Combat Power / XP rolling counter (`step_rolling_number`)
//! - Lightweight keyed `UiMotionStore` driven per frame by `EguiHostState`.

use std::collections::HashMap;

const MAX_FRAME_DT: f32 = 0.12;
const SPRING_SUBSTEP: f32 = 1.0 / 120.0;

#[inline]
pub fn ease_out_cubic(t: f32) -> f32 {
    let x = 1.0 - t.clamp(0.0, 1.0);
    1.0 - x * x * x
}

#[inline]
pub fn ease_in_out_cubic(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    if x < 0.5 { 4.0 * x * x * x } else { 1.0 - (-2.0 * x + 2.0).powi(3) * 0.5 }
}

/// Restrained Guofeng overshoot (`~4%`) for tactile seal/button rebounds.
#[inline]
pub fn ease_out_back(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0) - 1.0;
    let c1 = 1.15f32;
    let c3 = c1 + 1.0;
    (1.0 + c3 * x * x * x + c1 * x * x).clamp(0.0, 1.06)
}

/// Periodic 45-degree gold sheen intensity envelope (3.5s period, active ~1.2s).
#[inline]
pub fn sheen_sweep_intensity(time_sec: f32, period_sec: f32) -> f32 {
    let p = period_sec.max(0.5);
    let ph = (time_sec.rem_euclid(p)) / p;
    if ph > 0.34 {
        return 0.0;
    }
    let u = ph / 0.34;
    (u * std::f32::consts::PI).sin().clamp(0.0, 1.0)
}

/// Frame-rate independent exponential damping toward `target`.
#[inline]
pub fn exp_damp(current: f32, target: f32, speed: f32, dt: f32) -> f32 {
    let dt_c = dt.clamp(0.0, MAX_FRAME_DT);
    if dt_c <= 0.0 || speed <= 0.0 {
        return current;
    }
    let k = 1.0 - (-speed * dt_c).exp();
    current + (target - current) * k
}

/// 1D physical spring state (`value`, `velocity`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring1D {
    pub value: f32,
    pub velocity: f32,
}

impl Spring1D {
    pub const fn settled(value: f32) -> Self {
        Self { value, velocity: 0.0 }
    }
}

/// Pure semi-implicit Euler sub-stepped spring step (unconditionally stable at extreme frame hitches).
pub fn step_spring_1d(state: Spring1D, target: f32, stiffness: f32, damping: f32, dt: f32) -> Spring1D {
    let total_dt = dt.clamp(0.0, MAX_FRAME_DT);
    if total_dt <= 1e-6 {
        return state;
    }
    let k = stiffness.clamp(10.0, 1200.0);
    let c = damping.clamp(1.0, 120.0);
    let steps = ((total_dt / SPRING_SUBSTEP).ceil() as u32).clamp(1, 24);
    let h = total_dt / steps as f32;

    let mut x = state.value;
    let mut v = state.velocity;
    for _ in 0..steps {
        let acc = (target - x) * k - v * c;
        v += acc * h;
        x += v * h;
    }
    if (x - target).abs() < 1e-4 && v.abs() < 1e-3 {
        return Spring1D::settled(target);
    }
    Spring1D { value: x, velocity: v }
}

/// Modal scroll unfurl & subtle micro-scale transition state (`190ms` open / `130ms` close).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModalMotionState {
    pub raw_t: f32,
    pub eased_t: f32,
    pub scale: f32,
    pub opacity: f32,
    pub ink_reveal: f32,
}

impl Default for ModalMotionState {
    fn default() -> Self {
        Self { raw_t: 0.0, eased_t: 0.0, scale: 0.94, opacity: 0.0, ink_reveal: 0.0 }
    }
}

pub fn step_modal_motion(state: ModalMotionState, open: bool, dt: f32) -> ModalMotionState {
    let dt_c = dt.clamp(0.0, MAX_FRAME_DT);
    let open_dur = 0.19f32;
    let close_dur = 0.13f32;
    let raw_t = if open {
        (state.raw_t + dt_c / open_dur).min(1.0)
    } else {
        (state.raw_t - dt_c / close_dur).max(0.0)
    };
    let eased_t = ease_out_cubic(raw_t);
    ModalMotionState {
        raw_t,
        eased_t,
        scale: 0.94 + 0.06 * eased_t,
        opacity: eased_t,
        ink_reveal: ease_in_out_cubic(raw_t),
    }
}

/// Tactile button micro-interaction state (hover lift + `90ms` spring click rebound).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ButtonMotionState {
    pub scale_spring: Spring1D,
    pub hover_t: f32,
    pub lift_px: f32,
    pub ripple_t: f32,
}

impl Default for ButtonMotionState {
    fn default() -> Self {
        Self { scale_spring: Spring1D::settled(1.0), hover_t: 0.0, lift_px: 0.0, ripple_t: 1.0 }
    }
}

pub fn step_button_motion(
    state: ButtonMotionState,
    hovered: bool,
    pressed: bool,
    clicked: bool,
    dt: f32,
) -> ButtonMotionState {
    let target_scale = if pressed {
        0.955
    } else if hovered {
        1.022
    } else {
        1.0
    };
    // Crisp 90ms rebound spring (stiffness 420, damping 28)
    let scale_spring = step_spring_1d(state.scale_spring, target_scale, 420.0, 28.0, dt);
    let hover_t = exp_damp(state.hover_t, if hovered { 1.0 } else { 0.0 }, 18.0, dt);
    let lift_px = if pressed { 0.8 } else { -1.5 * hover_t };
    let ripple_t = if clicked {
        0.0
    } else {
        (state.ripple_t + dt.clamp(0.0, MAX_FRAME_DT) / 0.36).min(1.0)
    };
    ButtonMotionState { scale_spring, hover_t, lift_px, ripple_t }
}

/// Delayed Catch-Up HP/Shield Bar (`actual` drops immediately; `trail` pauses 0.28s then decays).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CatchUpBarState {
    pub actual_ratio: f32,
    pub trail_ratio: f32,
    pub hold_timer: f32,
}

impl CatchUpBarState {
    pub fn new(initial_ratio: f32) -> Self {
        let r = initial_ratio.clamp(0.0, 1.0);
        Self { actual_ratio: r, trail_ratio: r, hold_timer: 0.0 }
    }
}

pub fn step_catchup_bar(state: CatchUpBarState, target_ratio: f32, dt: f32) -> CatchUpBarState {
    let dt_c = dt.clamp(0.0, MAX_FRAME_DT);
    let target = target_ratio.clamp(0.0, 1.0);
    if target < state.actual_ratio - 1e-4 {
        // Fresh damage hit: snap real HP bar down immediately, freeze white/gold catch-up trail briefly
        return CatchUpBarState {
            actual_ratio: target,
            trail_ratio: state.trail_ratio.max(state.actual_ratio),
            hold_timer: 0.28,
        };
    }
    if target > state.trail_ratio {
        // Healing: trail catches up smoothly with actual ratio
        return CatchUpBarState { actual_ratio: target, trail_ratio: target, hold_timer: 0.0 };
    }
    let mut hold = (state.hold_timer - dt_c).max(0.0);
    let mut trail = state.trail_ratio;
    if hold <= 0.0 && trail > target {
        trail = exp_damp(trail, target, 6.5, dt_c);
        if (trail - target).abs() < 0.002 {
            trail = target;
            hold = 0.0;
        }
    }
    CatchUpBarState { actual_ratio: target, trail_ratio: trail.max(target), hold_timer: hold }
}

/// Smooth rolling integer readout for silver, combat power, damage totals & XP counters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RollingNumberState {
    pub display_val: f64,
    pub target_val: f64,
}

impl RollingNumberState {
    pub fn new(initial: i64) -> Self {
        let v = initial as f64;
        Self { display_val: v, target_val: v }
    }

    pub fn rounded(&self) -> i64 {
        self.display_val.round() as i64
    }
}

pub fn step_rolling_number(state: RollingNumberState, target: i64, dt: f32) -> RollingNumberState {
    let dt_c = dt.clamp(0.0, MAX_FRAME_DT) as f64;
    let tgt = target as f64;
    let k = 1.0 - (-11.0 * dt_c).exp();
    let mut next = state.display_val + (tgt - state.display_val) * k;
    if (next - tgt).abs() < 0.6 {
        next = tgt;
    }
    RollingNumberState { display_val: next, target_val: tgt }
}

/// Compact keyed motion state store owned by `EguiHostState` (zero global mutable state).
#[derive(Debug, Default)]
pub struct UiMotionStore {
    pub time_sec: f32,
    pub last_dt: f32,
    modals: HashMap<u64, ModalMotionState>,
    buttons: HashMap<u64, ButtonMotionState>,
    bars: HashMap<u64, CatchUpBarState>,
    numbers: HashMap<u64, RollingNumberState>,
}

impl UiMotionStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn advance_clock(&mut self, dt_sec: f32) {
        let dt = dt_sec.clamp(0.0, MAX_FRAME_DT);
        self.last_dt = dt;
        self.time_sec += dt;
    }

    pub fn step_modal(&mut self, id: u64, open: bool) -> ModalMotionState {
        let prev = self.modals.get(&id).copied().unwrap_or_default();
        let next = step_modal_motion(prev, open, self.last_dt);
        self.modals.insert(id, next);
        next
    }

    pub fn step_button(&mut self, id: u64, hovered: bool, pressed: bool, clicked: bool) -> ButtonMotionState {
        let prev = self.buttons.get(&id).copied().unwrap_or_default();
        let next = step_button_motion(prev, hovered, pressed, clicked, self.last_dt);
        self.buttons.insert(id, next);
        next
    }

    pub fn step_bar(&mut self, id: u64, actual_ratio: f32) -> CatchUpBarState {
        let prev = self.bars.get(&id).copied().unwrap_or_else(|| CatchUpBarState::new(actual_ratio));
        let next = step_catchup_bar(prev, actual_ratio, self.last_dt);
        self.bars.insert(id, next);
        next
    }

    pub fn step_number(&mut self, id: u64, target: i64) -> i64 {
        let prev = self.numbers.get(&id).copied().unwrap_or_else(|| RollingNumberState::new(target));
        let next = step_rolling_number(prev, target, self.last_dt);
        self.numbers.insert(id, next);
        next.rounded()
    }
}

/// Paint a Guofeng HP/MP/Rage bar with delayed white/gold damage catch-up trail.
#[allow(clippy::too_many_arguments)]
pub fn paint_catchup_bar(
    painter: &egui::Painter,
    rect: egui::Rect,
    bar: CatchUpBarState,
    fill_col: egui::Color32,
    trail_col: egui::Color32,
    bg_col: egui::Color32,
    border_col: egui::Color32,
    radius: f32,
) {
    painter.rect_filled(rect, radius, bg_col);
    let inner = rect.shrink(1.0);
    if bar.trail_ratio > bar.actual_ratio + 0.002 {
        let tr_rect = egui::Rect::from_min_size(
            inner.min,
            egui::vec2((inner.width() * bar.trail_ratio).max(0.0), inner.height()),
        );
        painter.rect_filled(tr_rect, (radius - 1.0).max(1.0), trail_col);
    }
    if bar.actual_ratio > 0.001 {
        let fg_rect = egui::Rect::from_min_size(
            inner.min,
            egui::vec2((inner.width() * bar.actual_ratio).max(0.0), inner.height()),
        );
        painter.rect_filled(fg_rect, (radius - 1.0).max(1.0), fill_col);
    }
    painter.rect_stroke(rect, radius, egui::Stroke::new(1.0, border_col), egui::StrokeKind::Inside);
}
