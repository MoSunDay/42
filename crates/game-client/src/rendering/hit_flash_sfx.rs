//! Two-stage incandescent impact hit-flash (`UnitHitFlash`: 1-2 frame pure-white/molten-gold
//! silhouette + outline brighten -> elemental Fresnel rim decay) and beat-synced SFX scheduler.

use std::collections::HashMap;

/// Two-stage full-body impact hit-flash:
/// - Stage 1 (`0..silhouette_duration_sec`, 1-2 frames): blazing pure-white / molten-gold silhouette + bright outline (`w in (2, 3]`)
/// - Stage 2 (`silhouette_duration_sec..duration_sec`): elemental Fresnel rim afterglow decay (`w in (1, 2]`)
#[derive(Debug, Clone, Copy)]
pub struct UnitHitFlash {
    pub color: [f32; 3],
    pub silhouette_color: [f32; 3],
    pub peak_intensity: f32,
    pub silhouette_duration_sec: f32,
    pub elapsed_sec: f32,
    pub duration_sec: f32,
}

impl UnitHitFlash {
    pub fn light_hit() -> Self {
        Self {
            color: [0.85, 0.92, 1.0],
            silhouette_color: [1.0, 0.99, 0.96],
            peak_intensity: 0.72,
            silhouette_duration_sec: 0.017, // 1 frame @ 60fps
            elapsed_sec: 0.0,
            duration_sec: 0.10,
        }
    }

    pub fn normal_hit() -> Self {
        Self {
            color: [0.92, 0.96, 1.0],
            silhouette_color: [1.0, 0.99, 0.96],
            peak_intensity: 0.86,
            silhouette_duration_sec: 0.028, // ~2 frames @ 60fps
            elapsed_sec: 0.0,
            duration_sec: 0.14,
        }
    }

    pub fn crit_hit() -> Self {
        Self {
            color: [1.0, 0.74, 0.24],
            silhouette_color: [1.0, 0.94, 0.68],
            peak_intensity: 0.98,
            silhouette_duration_sec: 0.033, // full 2 frames @ 60fps
            elapsed_sec: 0.0,
            duration_sec: 0.20,
        }
    }

    pub fn guard_hit() -> Self {
        Self {
            color: [0.36, 0.88, 1.0],
            silhouette_color: [0.96, 0.99, 1.0],
            peak_intensity: 0.76,
            silhouette_duration_sec: 0.018,
            elapsed_sec: 0.0,
            duration_sec: 0.12,
        }
    }

    pub fn elemental(color: [f32; 3], duration_sec: f32) -> Self {
        Self {
            color,
            silhouette_color: [1.0, 0.99, 0.96],
            peak_intensity: 0.88,
            silhouette_duration_sec: 0.026,
            elapsed_sec: 0.0,
            duration_sec: duration_sec.clamp(0.10, 0.30),
        }
    }

    pub fn is_silhouette_stage(&self) -> bool {
        self.elapsed_sec < self.silhouette_duration_sec
    }

    /// Encode into `SceneDrawRequest.dye_tint`:
    /// - `w in (2.0, 3.0]`: Stage 1 high-contrast pure-white/molten-gold silhouette + outline brighten
    /// - `w in (1.0, 2.0]`: Stage 2 elemental Fresnel rim afterglow decay
    pub fn to_flash_dye_tint(&self) -> [f32; 4] {
        if self.elapsed_sec < self.silhouette_duration_sec {
            let intensity = self.peak_intensity.clamp(0.15, 1.0);
            return [
                self.silhouette_color[0],
                self.silhouette_color[1],
                self.silhouette_color[2],
                2.0 + intensity,
            ];
        }
        let rem_dur = (self.duration_sec - self.silhouette_duration_sec).max(0.02);
        let u = ((self.elapsed_sec - self.silhouette_duration_sec) / rem_dur).clamp(0.0, 1.0);
        let env = (1.0 - u) * (1.0 - u);
        let intensity = (self.peak_intensity * env).clamp(0.0, 1.0);
        [self.color[0], self.color[1], self.color[2], 1.0 + intensity]
    }
}

/// Scheduled beat-synced SFX item waiting for its impact/cast offset.
#[derive(Debug, Clone)]
struct ScheduledSfx {
    sfx_id: String,
    delay_sec: f32,
}

/// Beat-synced SFX scheduler with built-in anti-stacking stagger (`min_spacing_sec`) so 5-target
/// AOE impacts cascade crisply instead of slamming the same waveform on the exact same sample.
#[derive(Debug, Default)]
pub struct DelayedSfxQueue {
    clock_sec: f32,
    scheduled: Vec<ScheduledSfx>,
    last_fired_at: HashMap<String, f32>,
}

impl DelayedSfxQueue {
    /// Minimum spacing between identical SFX triggers (prevents phase-cancellation / muddiness in 5-target AOE).
    pub const MIN_SAME_SFX_SPACING_SEC: f32 = 0.048;

    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.scheduled.clear();
        self.last_fired_at.clear();
    }

    pub fn pending_count(&self) -> usize {
        self.scheduled.len()
    }

    /// Schedule an SFX to fire after `delay_sec`. If another identical SFX is already scheduled
    /// within `MIN_SAME_SFX_SPACING_SEC`, automatically micro-stagger it forward by 48ms so
    /// multi-target hits cascade cleanly!
    pub fn schedule(&mut self, sfx_id: impl Into<String>, delay_sec: f32) {
        let id = sfx_id.into();
        let mut target_delay = delay_sec.max(0.0);
        for _ in 0..8 {
            let collides = self.scheduled.iter().any(|s| {
                s.sfx_id == id && (s.delay_sec - target_delay).abs() < Self::MIN_SAME_SFX_SPACING_SEC
            });
            if collides {
                target_delay += Self::MIN_SAME_SFX_SPACING_SEC;
            } else {
                break;
            }
        }
        if let Some(&last_t) = self.last_fired_at.get(&id) {
            let earliest_delay = (last_t + Self::MIN_SAME_SFX_SPACING_SEC - self.clock_sec).max(0.0);
            if target_delay < earliest_delay {
                target_delay = earliest_delay;
            }
        }
        self.scheduled.push(ScheduledSfx {
            sfx_id: id,
            delay_sec: target_delay,
        });
    }

    /// Advance scheduler by `dt_sec` and emit any due SFX IDs into `out`.
    pub fn tick_and_drain(&mut self, dt_sec: f32, out: &mut Vec<String>) {
        let dt = dt_sec.max(0.0);
        self.clock_sec += dt;
        let mut i = 0;
        while i < self.scheduled.len() {
            self.scheduled[i].delay_sec -= dt;
            if self.scheduled[i].delay_sec <= 0.0 {
                let item = self.scheduled.swap_remove(i);
                self.last_fired_at.insert(item.sfx_id.clone(), self.clock_sec);
                out.push(item.sfx_id);
            } else {
                i += 1;
            }
        }
    }
}
