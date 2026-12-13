//! Non-blocking Battle Micro-Camera Rig (Damped Shake, Zoom Punch & Spotlight Vignette),
//! Per-Unit Hit-Flash / Elemental Tint Pulses, and Beat-Synced Anti-Stacking SFX Scheduler.

use std::f32::consts::TAU;

use xianforge_core::core::math3d::Vec3;

pub use crate::rendering::hit_flash_sfx::{DelayedSfxQueue, UnitHitFlash};

use crate::camera_kinematics::{
    AsymmetricZoomTrack, CameraRollSpring, CinematicCameraPreset, DirectionalRecoilSpring,
};
use crate::render_core::Camera25D;
use crate::screen_fx::{ImpactFrameStyle, ScreenImpactFx, ScreenPostFxFrame};

/// Player-configurable motion intensity preset (honors `prefers-reduced-motion` accessibility).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CameraMotionPreset {
    /// Full commercial game feel: damped micro-shake + subtle zoom punch + spotlight vignette + hitstop.
    #[default]
    Standard,
    /// Gentle motion: zero shake, soft 2% focus zoom, reduced hitstop.
    Reduced,
    /// Completely static camera and zero hitstop (for reduced-motion / speed-run mode).
    Static,
}

/// Non-blocking micro-camera director layered atop `Camera25D::battle_turn_based()`.
#[derive(Debug, Clone, Default)]
pub struct BattleCameraRig {
    pub preset: CameraMotionPreset,
    shake_amp: f32,
    shake_elapsed: f32,
    shake_duration: f32,
    shake_freq_hz: f32,
    pub recoil_spring: DirectionalRecoilSpring,
    pub roll_spring: CameraRollSpring,
    zoom_track: AsymmetricZoomTrack,
    pub screen_fx: ScreenImpactFx,
}

impl BattleCameraRig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.shake_amp = 0.0;
        self.shake_elapsed = 0.0;
        self.shake_duration = 0.0;
        self.recoil_spring.reset();
        self.roll_spring.reset();
        self.zoom_track.reset();
        self.screen_fx.reset();
    }

    /// Trigger a damped sinusoidal micro-shake (ignored cleanly under `Reduced` / `Static`).
    pub fn trigger_shake(&mut self, amplitude: f32, duration_sec: f32, freq_hz: f32) {
        if self.preset != CameraMotionPreset::Standard {
            return;
        }
        let amp = amplitude.clamp(0.0, 0.22);
        // Stronger impact overrides weaker residual shake immediately
        let current_rem = self.current_shake_amplitude();
        if amp >= current_rem * 0.85 {
            self.shake_amp = amp;
            self.shake_elapsed = 0.0;
            self.shake_duration = duration_sec.clamp(0.05, 0.45);
            self.shake_freq_hz = freq_hz.clamp(12.0, 42.0);
        }
    }

    /// Trigger an asymmetric elastic zoom punch (snappy 45ms push-in -> smooth ease-out release)
    /// + outer-arena spotlight vignette.
    pub fn trigger_zoom_punch(
        &mut self,
        depth_pct: f32,
        focus_world: [f32; 3],
        duration_sec: f32,
        vignette: f32,
    ) {
        let recover = (duration_sec - 0.045).clamp(0.16, 0.55);
        self.zoom_track
            .trigger(self.preset, 0.0, depth_pct, focus_world, recover, vignette);
    }

    /// Full 3-phase asymmetric zoom punch (`-2%` pullback -> `45ms` snap to `10–16%` -> `320ms` release).
    pub fn trigger_asymmetric_zoom_punch(
        &mut self,
        anticipation_sec: f32,
        punch_pct: f32,
        focus_world: [f32; 3],
        vignette: f32,
    ) {
        self.zoom_track.trigger(
            self.preset,
            anticipation_sec,
            punch_pct,
            focus_world,
            AsymmetricZoomTrack::default_recover_sec(),
            vignette,
        );
    }

    /// Apply a second-order spring directional recoil impulse along `(attacker -> target)` impact axis.
    pub fn trigger_directional_kick(&mut self, dir_world: [f32; 3], impulse: f32) {
        self.recoil_spring.kick(self.preset, dir_world, impulse);
    }

    /// Trigger a smooth spring-damped Dutch-tilt Roll (`±4.0°` max, strictly disabled in Reduced/Static).
    pub fn trigger_roll_tilt(&mut self, angle_deg: f32, hold_sec: f32) {
        self.roll_spring.trigger(self.preset, angle_deg, hold_sec);
    }

    /// Trigger a curated commercial cinematic preset (Roll + Asymmetric Zoom + Directional Kick + Vignette).
    pub fn trigger_cinematic_preset(
        &mut self,
        kind: CinematicCameraPreset,
        focus_world: [f32; 3],
        attack_dir: [f32; 3],
    ) {
        let (ant, punch, vig, roll_deg, hold, kdir, kimp) = kind.params(attack_dir);
        self.trigger_asymmetric_zoom_punch(ant, punch, focus_world, vig);
        self.trigger_roll_tilt(roll_deg, hold);
        self.trigger_directional_kick(kdir, kimp);
    }

    /// Advance camera rig, springs, asymmetric zoom & screen-space impact FX timelines.
    pub fn tick(&mut self, dt_sec: f32) {
        let dt = dt_sec.max(0.0);
        self.screen_fx.tick(dt);
        self.recoil_spring.tick(dt);
        self.roll_spring.tick(dt);
        self.zoom_track.tick(dt);
        if self.shake_duration > 0.0 {
            self.shake_elapsed += dt;
            if self.shake_elapsed >= self.shake_duration {
                self.shake_amp = 0.0;
                self.shake_duration = 0.0;
            }
        }
    }

    pub fn current_shake_amplitude(&self) -> f32 {
        if self.shake_duration <= 0.0 || self.preset != CameraMotionPreset::Standard {
            return 0.0;
        }
        let u = (self.shake_elapsed / self.shake_duration).clamp(0.0, 1.0);
        self.shake_amp * (1.0 - u) * (1.0 - u)
    }

    pub fn current_recoil_offset(&self) -> [f32; 3] {
        if self.preset != CameraMotionPreset::Standard {
            return [0.0; 3];
        }
        self.recoil_spring.offset
    }

    pub fn current_roll_deg(&self) -> f32 {
        if self.preset != CameraMotionPreset::Standard {
            return 0.0;
        }
        self.roll_spring.angle_deg
    }

    pub fn current_vignette(&self) -> f32 {
        if self.preset == CameraMotionPreset::Static {
            return 0.0;
        }
        self.zoom_track.sample_zoom_and_vignette().1
    }

    pub fn trigger_shockwave(
        &mut self,
        world_pos: [f32; 3],
        max_radius: f32,
        ring_width: f32,
        peak_strength: f32,
        duration_sec: f32,
    ) {
        self.screen_fx.trigger_shockwave(
            self.preset,
            world_pos,
            max_radius,
            ring_width,
            peak_strength,
            duration_sec,
        );
    }

    pub fn trigger_chromatic_pulse(
        &mut self,
        peak_px: f32,
        peak_radial_blur: f32,
        focus_world: [f32; 3],
        duration_sec: f32,
    ) {
        self.screen_fx.trigger_chromatic_pulse(
            self.preset,
            peak_px,
            peak_radial_blur,
            focus_world,
            duration_sec,
        );
    }

    pub fn trigger_impact_frame(&mut self, style: ImpactFrameStyle, duration_sec: f32) {
        self.screen_fx
            .trigger_impact_frame(self.preset, style, duration_sec);
    }

    pub fn trigger_time_dilation(&mut self, min_scale: f32, duration_sec: f32) {
        self.screen_fx
            .trigger_time_dilation(self.preset, min_scale, duration_sec);
    }

    pub fn current_time_scale(&self) -> f32 {
        self.screen_fx.current_time_scale(self.preset)
    }

    pub fn sample_screen_post_fx(
        &self,
        camera: &Camera25D,
        viewport_w: u32,
        viewport_h: u32,
    ) -> ScreenPostFxFrame {
        self.screen_fx
            .sample_gpu_frame(self.preset, camera, viewport_w, viewport_h)
    }

    /// Apply current micro-shake, spring directional recoil, Dutch-tilt roll, asymmetric zoom & vignette.
    pub fn apply_to_camera(&self, mut base: Camera25D) -> Camera25D {
        if self.preset == CameraMotionPreset::Static {
            return base;
        }
        let amp = self.current_shake_amplitude();
        if amp > 1e-4 {
            let phase = self.shake_elapsed * self.shake_freq_hz * TAU;
            let dx = phase.sin() * amp;
            let dy = (phase * 1.37 + 0.9).cos() * amp * 0.72;
            let dz = (phase * 0.83 + 1.8).sin() * amp * 0.60;
            base.target = Vec3::new(base.target.x + dx, base.target.y + dy, base.target.z + dz);
        }
        let rec = self.current_recoil_offset();
        if rec[0].abs() + rec[1].abs() + rec[2].abs() > 1e-5 {
            base.target = Vec3::new(
                base.target.x + rec[0],
                base.target.y + rec[1],
                base.target.z + rec[2],
            );
        }
        base.roll_deg = self.current_roll_deg();

        if self.zoom_track.is_active() {
            let (zoom_pct, vig) = self.zoom_track.sample_zoom_and_vignette();
            let zoom_scale = (1.0 - zoom_pct).clamp(0.82, 1.04);
            base.half_height = (base.half_height * zoom_scale).max(2.35);
            let pull = (zoom_pct.max(0.0) * 1.65).clamp(0.0, 0.22);
            let focus = self.zoom_track.focus_world();
            base.target = Vec3::new(
                base.target.x + (focus[0] - base.target.x) * pull,
                base.target.y,
                base.target.z + (focus[2] - base.target.z) * pull,
            );
            base.vignette_strength = vig;
        }
        base
    }
}
