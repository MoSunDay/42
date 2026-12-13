//! Screen-space impact post-processing queues (radial shockwave distortion, damped RGB chromatic
//! aberration + focal radial micro-blur, 1–2 frame Guofeng ink/gold impact frames) and local
//! smooth battle time dilation (`1.0 -> 0.25 -> 1.0`), strictly honoring `CameraMotionPreset`.

use xianforge_core::core::math3d::Vec3;

use crate::battle_camera::CameraMotionPreset;
use crate::render_core::Camera25D;

/// Maximum number of concurrent screen-space radial shockwave distortion rings.
pub const MAX_SHOCKWAVES: usize = 4;

/// High-contrast 1–2 frame Guofeng calligraphy impact frame palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImpactFrameStyle {
    /// Xuan-paper ivory + deep calligraphy ink (KO finishers & lethal blows).
    InkPaper,
    /// Obsidian ink + molten imperial gold (Major artifacts, shield shatter, crit finishers).
    DarkGold,
}

impl ImpactFrameStyle {
    pub fn as_shader_flag(self) -> f32 {
        match self {
            Self::InkPaper => 0.0,
            Self::DarkGold => 1.0,
        }
    }
}

/// Active radial air-refraction shockwave ring anchored to a 3D world impact or explicit screen UV.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShockwaveEvent {
    pub world_pos: [f32; 3],
    pub explicit_uv: Option<[f32; 2]>,
    pub elapsed_sec: f32,
    pub duration_sec: f32,
    pub max_radius: f32,
    pub ring_width: f32,
    pub peak_strength: f32,
}

impl ShockwaveEvent {
    pub fn current_radius_and_strength(&self) -> (f32, f32) {
        let u = (self.elapsed_sec / self.duration_sec.max(0.01)).clamp(0.0, 1.0);
        // Fast explosive expansion (EaseOutCubic) with quadratic strength decay to zero
        let eased_r = 1.0 - (1.0 - u).powi(3);
        let radius = 0.025 + eased_r * self.max_radius;
        let strength = self.peak_strength * (1.0 - u) * (1.0 - u);
        (radius, strength)
    }
}

/// Ready-to-upload per-frame screen post-process FX snapshot consumed by `WgpuRenderer`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenPostFxFrame {
    /// Up to 4 active shockwave rings: `[center_u, center_v, radius, distortion_strength]`.
    pub shockwaves: [[f32; 4]; MAX_SHOCKWAVES],
    /// Ring width (aspect-normalized screen space) for each of the 4 shockwave slots.
    pub shockwave_widths: [f32; MAX_SHOCKWAVES],
    /// Radial RGB chromatic aberration pixel offset (`0.0..=6.0` px).
    pub chromatic_px: f32,
    /// Focal radial micro-blur factor (`0.0..=0.025`).
    pub radial_blur: f32,
    /// Impact frame blend alpha (`0.0..=1.0`, snapped to 0 after 1–2 frames for zero ghosting).
    pub impact_flash_alpha: f32,
    /// `0.0` = `InkPaper`, `1.0` = `DarkGold`.
    pub impact_flash_style: f32,
    /// Normalized screen-space focus origin `(u, v)` for radial chromatic aberration & micro-blur.
    pub focus_uv: [f32; 2],
}

impl Default for ScreenPostFxFrame {
    fn default() -> Self {
        Self {
            shockwaves: [[0.5, 0.5, 0.0, 0.0]; MAX_SHOCKWAVES],
            shockwave_widths: [0.05; MAX_SHOCKWAVES],
            chromatic_px: 0.0,
            radial_blur: 0.0,
            impact_flash_alpha: 0.0,
            impact_flash_style: 0.0,
            focus_uv: [0.5, 0.5],
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct ChromaticPulse {
    peak_px: f32,
    peak_radial_blur: f32,
    focus_world: [f32; 3],
    explicit_uv: Option<[f32; 2]>,
    elapsed_sec: f32,
    duration_sec: f32,
}

#[derive(Debug, Clone, Copy)]
struct ImpactFlashPulse {
    style: ImpactFrameStyle,
    elapsed_sec: f32,
    duration_sec: f32,
}

#[derive(Debug, Clone, Copy)]
struct TimeDilationPulse {
    min_scale: f32,
    elapsed_sec: f32,
    duration_sec: f32,
}

impl TimeDilationPulse {
    fn evaluate_scale(&self) -> f32 {
        if self.duration_sec <= 0.0 || self.elapsed_sec >= self.duration_sec {
            return 1.0;
        }
        let u = (self.elapsed_sec / self.duration_sec).clamp(0.0, 1.0);
        if u < 0.14 {
            // Crisp drop from 1.0 -> min_scale
            let t = u / 0.14;
            let ease = 1.0 - (1.0 - t) * (1.0 - t);
            1.0 + (self.min_scale - 1.0) * ease
        } else if u < 0.44 {
            // Hold dramatic slow-motion peak
            self.min_scale
        } else {
            // Smooth recovery back to exact 1.0
            let t = ((u - 0.44) / 0.56).clamp(0.0, 1.0);
            let smooth = t * t * (3.0 - 2.0 * t);
            self.min_scale + (1.0 - self.min_scale) * smooth
        }
    }
}

/// Real-time manager for screen-space distortion rings, chromatic pulses, Guofeng impact frames,
/// and smooth local time dilation (`battle_clock_sec` scaling).
#[derive(Debug, Clone, Default)]
pub struct ScreenImpactFx {
    shockwaves: Vec<ShockwaveEvent>,
    chromatic: Option<ChromaticPulse>,
    impact_flash: Option<ImpactFlashPulse>,
    time_dilation: Option<TimeDilationPulse>,
}

impl ScreenImpactFx {
    pub fn reset(&mut self) {
        self.shockwaves.clear();
        self.chromatic = None;
        self.impact_flash = None;
        self.time_dilation = None;
    }

    pub fn active_shockwave_count(&self) -> usize {
        self.shockwaves.len()
    }

    /// Spawn a world-anchored radial shockwave distortion ring (capped at `MAX_SHOCKWAVES`).
    pub fn trigger_shockwave(
        &mut self,
        preset: CameraMotionPreset,
        world_pos: [f32; 3],
        max_radius: f32,
        ring_width: f32,
        peak_strength: f32,
        duration_sec: f32,
    ) {
        if preset != CameraMotionPreset::Standard {
            return;
        }
        self.push_shockwave(ShockwaveEvent {
            world_pos,
            explicit_uv: None,
            elapsed_sec: 0.0,
            duration_sec: duration_sec.clamp(0.14, 0.55),
            max_radius: max_radius.clamp(0.12, 0.60),
            ring_width: ring_width.clamp(0.025, 0.14),
            peak_strength: peak_strength.clamp(0.005, 0.045),
        });
    }

    /// Spawn a UV-anchored shockwave directly in normalized screen coordinates `(u, v)`.
    pub fn trigger_shockwave_uv(
        &mut self,
        preset: CameraMotionPreset,
        uv: [f32; 2],
        max_radius: f32,
        ring_width: f32,
        peak_strength: f32,
        duration_sec: f32,
    ) {
        if preset != CameraMotionPreset::Standard {
            return;
        }
        self.push_shockwave(ShockwaveEvent {
            world_pos: [0.0; 3],
            explicit_uv: Some([uv[0].clamp(0.0, 1.0), uv[1].clamp(0.0, 1.0)]),
            elapsed_sec: 0.0,
            duration_sec: duration_sec.clamp(0.14, 0.55),
            max_radius: max_radius.clamp(0.12, 0.60),
            ring_width: ring_width.clamp(0.025, 0.14),
            peak_strength: peak_strength.clamp(0.005, 0.045),
        });
    }

    fn push_shockwave(&mut self, ev: ShockwaveEvent) {
        if self.shockwaves.len() >= MAX_SHOCKWAVES {
            // Evict oldest / most-decayed wave so newest impact always lands cleanly
            if let Some((drop_idx, _)) = self
                .shockwaves
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| {
                    let ua = a.elapsed_sec / a.duration_sec.max(0.01);
                    let ub = b.elapsed_sec / b.duration_sec.max(0.01);
                    ua.total_cmp(&ub)
                })
            {
                self.shockwaves.remove(drop_idx);
            }
        }
        self.shockwaves.push(ev);
    }

    /// Trigger a short damped RGB chromatic aberration pulse (`2..6px`, `60..110ms`) + radial micro-blur.
    pub fn trigger_chromatic_pulse(
        &mut self,
        preset: CameraMotionPreset,
        peak_px: f32,
        peak_radial_blur: f32,
        focus_world: [f32; 3],
        duration_sec: f32,
    ) {
        if preset != CameraMotionPreset::Standard {
            return;
        }
        let clamped_px = peak_px.clamp(0.5, 6.0);
        let cur_px = self.current_chromatic_px(preset);
        if clamped_px >= cur_px * 0.85 {
            self.chromatic = Some(ChromaticPulse {
                peak_px: clamped_px,
                peak_radial_blur: peak_radial_blur.clamp(0.0, 0.024),
                focus_world,
                explicit_uv: None,
                elapsed_sec: 0.0,
                duration_sec: duration_sec.clamp(0.060, 0.120),
            });
        }
    }

    /// Trigger a 1–2 frame (`16..36ms`) Guofeng xuan-paper ink or dark-gold impact frame.
    pub fn trigger_impact_frame(
        &mut self,
        preset: CameraMotionPreset,
        style: ImpactFrameStyle,
        duration_sec: f32,
    ) {
        if preset != CameraMotionPreset::Standard {
            return;
        }
        self.impact_flash = Some(ImpactFlashPulse {
            style,
            elapsed_sec: 0.0,
            duration_sec: duration_sec.clamp(0.015, 0.040),
        });
    }

    /// Trigger smooth local time dilation (`1.0 -> min_scale -> 1.0`, `180..240ms`).
    pub fn trigger_time_dilation(
        &mut self,
        preset: CameraMotionPreset,
        min_scale: f32,
        duration_sec: f32,
    ) {
        if preset != CameraMotionPreset::Standard {
            return;
        }
        let target_min = min_scale.clamp(0.20, 0.60);
        let replace = self
            .time_dilation
            .as_ref()
            .is_none_or(|cur| target_min <= cur.min_scale + 0.05);
        if replace {
            self.time_dilation = Some(TimeDilationPulse {
                min_scale: target_min,
                elapsed_sec: 0.0,
                duration_sec: duration_sec.clamp(0.180, 0.260),
            });
        }
    }

    /// Advance all screen-space FX & time dilation timelines using real unscaled `dt_sec`.
    pub fn tick(&mut self, dt_sec: f32) {
        let dt = dt_sec.max(0.0);
        for sw in &mut self.shockwaves {
            sw.elapsed_sec += dt;
        }
        self.shockwaves.retain(|sw| sw.elapsed_sec < sw.duration_sec);

        if let Some(ref mut ch) = self.chromatic {
            ch.elapsed_sec += dt;
            if ch.elapsed_sec >= ch.duration_sec {
                self.chromatic = None;
            }
        }
        if let Some(ref mut fl) = self.impact_flash {
            fl.elapsed_sec += dt;
            if fl.elapsed_sec >= fl.duration_sec {
                self.impact_flash = None;
            }
        }
        if let Some(ref mut td) = self.time_dilation {
            td.elapsed_sec += dt;
            if td.elapsed_sec >= td.duration_sec {
                self.time_dilation = None;
            }
        }
    }

    pub fn current_chromatic_px(&self, preset: CameraMotionPreset) -> f32 {
        if preset != CameraMotionPreset::Standard {
            return 0.0;
        }
        let Some(ch) = self.chromatic else {
            return 0.0;
        };
        let u = (ch.elapsed_sec / ch.duration_sec.max(0.01)).clamp(0.0, 1.0);
        ch.peak_px * (1.0 - u) * (1.0 - u)
    }

    pub fn current_time_scale(&self, preset: CameraMotionPreset) -> f32 {
        if preset != CameraMotionPreset::Standard {
            return 1.0;
        }
        self.time_dilation
            .as_ref()
            .map_or(1.0, TimeDilationPulse::evaluate_scale)
    }

    /// Resolve all active screen-space impact effects into a GPU-ready `ScreenPostFxFrame`.
    /// Strictly enforces `CameraMotionPreset::Reduced` and `Static` returning zero flash/distortion.
    pub fn sample_gpu_frame(
        &self,
        preset: CameraMotionPreset,
        camera: &Camera25D,
        viewport_w: u32,
        viewport_h: u32,
    ) -> ScreenPostFxFrame {
        if preset != CameraMotionPreset::Standard {
            return ScreenPostFxFrame::default();
        }
        let mut frame = ScreenPostFxFrame::default();

        for (slot, sw) in self.shockwaves.iter().take(MAX_SHOCKWAVES).enumerate() {
            let uv = sw.explicit_uv.unwrap_or_else(|| {
                camera
                    .project_to_norm(
                        Vec3::new(sw.world_pos[0], sw.world_pos[1] + 0.55, sw.world_pos[2]),
                        viewport_w,
                        viewport_h,
                    )
                    .unwrap_or([0.5, 0.5])
            });
            let (radius, strength) = sw.current_radius_and_strength();
            frame.shockwaves[slot] = [uv[0], uv[1], radius, strength];
            frame.shockwave_widths[slot] = sw.ring_width;
        }

        if let Some(ch) = self.chromatic {
            let u = (ch.elapsed_sec / ch.duration_sec.max(0.01)).clamp(0.0, 1.0);
            let decay = (1.0 - u) * (1.0 - u);
            frame.chromatic_px = ch.peak_px * decay;
            frame.radial_blur = ch.peak_radial_blur * decay;
            frame.focus_uv = ch.explicit_uv.unwrap_or_else(|| {
                camera
                    .project_to_norm(
                        Vec3::new(
                            ch.focus_world[0],
                            ch.focus_world[1] + 0.55,
                            ch.focus_world[2],
                        ),
                        viewport_w,
                        viewport_h,
                    )
                    .unwrap_or([0.5, 0.5])
            });
        }

        if let Some(fl) = self.impact_flash {
            let u = (fl.elapsed_sec / fl.duration_sec.max(0.005)).clamp(0.0, 1.0);
            // Crisp 1-2 frame hold with rapid tail exit so there is zero ghosting
            frame.impact_flash_alpha = if u < 0.72 { 1.0 } else { (1.0 - u) / 0.28 };
            frame.impact_flash_style = fl.style.as_shader_flag();
        }

        frame
    }
}
