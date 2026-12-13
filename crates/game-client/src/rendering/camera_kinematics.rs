//! Commercial 2.5D Battle Camera Kinematics:
//! - Second-order underdamped spring directional impact recoil (`DirectionalRecoilSpring`)
//! - Second-order spring Dutch-tilt roll (`CameraRollSpring`, capped at `±4.0°`)
//! - Asymmetric elastic zoom punch (`-2%` pullback -> `45ms` punch to `10–16%` -> `320ms` ease-out)
//! - Differentiated cinematic camera presets (`ComboFinisher / CritImpact / MajorArtifact / KillFinisher`)

use crate::battle_camera::CameraMotionPreset;
use crate::render_core::MAX_CAMERA_ROLL_DEG;

const SPRING_SUBSTEP_SEC: f32 = 0.004;
const ZOOM_PUNCH_IN_SEC: f32 = 0.045;
const ZOOM_RECOVER_DEFAULT_SEC: f32 = 0.320;
const ANTICIPATION_PULLBACK_PCT: f32 = -0.02;

/// Differentiated cinematic camera profiles for signature battle climaxes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CinematicCameraPreset {
    /// Multi-hit combo finisher slash (`11%` punch, `±2.2°` roll, `0.26` vignette).
    ComboFinisher,
    /// Heavy critical strike (`12.5%` punch, `±2.6°` roll, `0.28` vignette).
    CritImpact,
    /// S-grade major tactical artifact release (`-2%` windup -> `14%` punch, `+3.2°` roll, `0.38` vignette).
    MajorArtifact,
    /// Lethal KO final blow (`16%` punch, `-3.6°` roll, `0.42` vignette).
    KillFinisher,
}

impl CinematicCameraPreset {
    /// Resolve `(anticipation_sec, punch_pct, vignette, roll_deg, roll_hold_sec, kick_dir, kick_impulse)`.
    pub fn params(self, attack_dir: [f32; 3]) -> (f32, f32, f32, f32, f32, [f32; 3], f32) {
        let sign = if attack_dir[0] >= 0.0 { 1.0 } else { -1.0 };
        match self {
            Self::ComboFinisher => (0.0, 0.11, 0.26, sign * 2.2, 0.08, attack_dir, 2.35),
            Self::CritImpact => (0.0, 0.125, 0.28, sign * 2.6, 0.09, attack_dir, 2.65),
            Self::MajorArtifact => (
                0.055,
                0.14,
                0.38,
                3.2,
                0.14,
                [attack_dir[0] * 0.4, -0.95, attack_dir[2] * 0.4],
                3.10,
            ),
            Self::KillFinisher => (0.0, 0.16, 0.42, -sign * 3.6, 0.16, attack_dir, 3.30),
        }
    }
}

/// Second-order underdamped spring driving directional camera recoil (`vel += dir * impulse`).
/// Uses fixed 250Hz substeps with velocity/offset safety bounds so arbitrary multi-hit bursts
/// remain numerically stable and settle precisely to `[0, 0, 0]` within `< 0.5s`.
#[derive(Debug, Clone, Copy)]
pub struct DirectionalRecoilSpring {
    pub offset: [f32; 3],
    pub velocity: [f32; 3],
    stiffness: f32,
    damping: f32,
}

impl Default for DirectionalRecoilSpring {
    fn default() -> Self {
        // ω0 = sqrt(320) ≈ 17.89 rad/s, ζ = 23.0 / (2 * 17.89) ≈ 0.64 (crisp overshoot, settles < 0.38s)
        Self {
            offset: [0.0; 3],
            velocity: [0.0; 3],
            stiffness: 320.0,
            damping: 23.0,
        }
    }
}

impl DirectionalRecoilSpring {
    pub fn reset(&mut self) {
        self.offset = [0.0; 3];
        self.velocity = [0.0; 3];
    }

    /// Inject directional impact impulse along normalized world/screen attack vector (`Standard` only).
    pub fn kick(&mut self, preset: CameraMotionPreset, dir: [f32; 3], impulse: f32) {
        if preset != CameraMotionPreset::Standard {
            return;
        }
        let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
        let n = if len > 1e-4 {
            [dir[0] / len, dir[1] / len, dir[2] / len]
        } else {
            [std::f32::consts::FRAC_1_SQRT_2, -0.35, 0.612]
        };
        let imp = impulse.clamp(0.0, 4.2);
        for i in 0..3 {
            self.velocity[i] = (self.velocity[i] + n[i] * imp).clamp(-5.2, 5.2);
        }
    }

    pub fn tick(&mut self, dt_sec: f32) {
        let mut rem = dt_sec.clamp(0.0, 0.12);
        while rem > 1e-6 {
            let h = rem.min(SPRING_SUBSTEP_SEC);
            rem -= h;
            for i in 0..3 {
                let acc = -self.stiffness * self.offset[i] - self.damping * self.velocity[i];
                self.velocity[i] = (self.velocity[i] + acc * h).clamp(-5.5, 5.5);
                self.offset[i] = (self.offset[i] + self.velocity[i] * h).clamp(-0.30, 0.30);
            }
        }
        let off_sq = self.offset[0] * self.offset[0]
            + self.offset[1] * self.offset[1]
            + self.offset[2] * self.offset[2];
        let vel_sq = self.velocity[0] * self.velocity[0]
            + self.velocity[1] * self.velocity[1]
            + self.velocity[2] * self.velocity[2];
        if off_sq < 1e-8 && vel_sq < 1e-6 {
            self.reset();
        }
    }

    pub fn displacement_len(&self) -> f32 {
        (self.offset[0] * self.offset[0]
            + self.offset[1] * self.offset[1]
            + self.offset[2] * self.offset[2])
            .sqrt()
    }
}

/// Second-order damped spring for smooth Dutch-tilt camera Roll (`±4.0°` cap, strictly `Standard` only).
#[derive(Debug, Clone, Copy)]
pub struct CameraRollSpring {
    pub angle_deg: f32,
    pub vel_deg: f32,
    target_deg: f32,
    hold_remaining_sec: f32,
    stiffness: f32,
    damping: f32,
}

impl Default for CameraRollSpring {
    fn default() -> Self {
        Self {
            angle_deg: 0.0,
            vel_deg: 0.0,
            target_deg: 0.0,
            hold_remaining_sec: 0.0,
            stiffness: 240.0,
            damping: 20.5,
        }
    }
}

impl CameraRollSpring {
    pub fn reset(&mut self) {
        self.angle_deg = 0.0;
        self.vel_deg = 0.0;
        self.target_deg = 0.0;
        self.hold_remaining_sec = 0.0;
    }

    /// Trigger a dramatic Dutch-tilt roll impulse & brief peak hold (`Reduced`/`Static` strictly 0°).
    pub fn trigger(&mut self, preset: CameraMotionPreset, peak_deg: f32, hold_sec: f32) {
        if preset != CameraMotionPreset::Standard {
            return;
        }
        let clamped = peak_deg.clamp(-MAX_CAMERA_ROLL_DEG, MAX_CAMERA_ROLL_DEG);
        self.target_deg = clamped;
        self.vel_deg = (self.vel_deg + clamped * 14.0).clamp(-95.0, 95.0);
        self.hold_remaining_sec = hold_sec.clamp(0.03, 0.22);
    }

    pub fn tick(&mut self, dt_sec: f32) {
        let mut rem = dt_sec.clamp(0.0, 0.12);
        while rem > 1e-6 {
            let h = rem.min(SPRING_SUBSTEP_SEC);
            rem -= h;
            if self.hold_remaining_sec > 0.0 {
                self.hold_remaining_sec = (self.hold_remaining_sec - h).max(0.0);
                if self.hold_remaining_sec <= 0.0 {
                    self.target_deg = 0.0;
                }
            }
            let acc = -self.stiffness * (self.angle_deg - self.target_deg) - self.damping * self.vel_deg;
            self.vel_deg = (self.vel_deg + acc * h).clamp(-110.0, 110.0);
            self.angle_deg = (self.angle_deg + self.vel_deg * h)
                .clamp(-MAX_CAMERA_ROLL_DEG, MAX_CAMERA_ROLL_DEG);
        }
        if self.hold_remaining_sec <= 0.0
            && self.target_deg.abs() < 1e-4
            && self.angle_deg.abs() < 1e-3
            && self.vel_deg.abs() < 1e-2
        {
            self.reset();
        }
    }
}

/// Asymmetric 3-phase elastic zoom track:
/// `[0..anticipation_sec]` pullback `-2%` -> `[..+45ms]` snap push `10..16%` -> `[..+320ms]` smooth ease-out.
#[derive(Debug, Clone, Copy, Default)]
pub struct AsymmetricZoomTrack {
    active: bool,
    elapsed_sec: f32,
    anticipation_sec: f32,
    punch_in_sec: f32,
    recover_sec: f32,
    punch_depth_pct: f32,
    focus_world: [f32; 3],
    vignette_peak: f32,
}

impl AsymmetricZoomTrack {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn focus_world(&self) -> [f32; 3] {
        self.focus_world
    }

    /// Start an asymmetric elastic zoom punch. Under `Reduced`, pullback & depth softly scale (`<= 4.5%`).
    pub fn trigger(
        &mut self,
        preset: CameraMotionPreset,
        anticipation_sec: f32,
        punch_depth_pct: f32,
        focus_world: [f32; 3],
        recover_sec: f32,
        vignette: f32,
    ) {
        if preset == CameraMotionPreset::Static {
            return;
        }
        let (depth, ant, vig) = if preset == CameraMotionPreset::Reduced {
            ((punch_depth_pct * 0.35).clamp(0.0, 0.045), 0.0, (vignette * 0.45).clamp(0.0, 0.18))
        } else {
            (
                punch_depth_pct.clamp(0.02, 0.16),
                anticipation_sec.clamp(0.0, 0.12),
                vignette.clamp(0.0, 0.45),
            )
        };
        self.active = true;
        self.elapsed_sec = 0.0;
        self.anticipation_sec = ant;
        self.punch_in_sec = ZOOM_PUNCH_IN_SEC;
        self.recover_sec = recover_sec.clamp(0.14, 0.55);
        self.punch_depth_pct = depth;
        self.focus_world = focus_world;
        self.vignette_peak = vig;
    }

    pub fn tick(&mut self, dt_sec: f32) {
        if !self.active {
            return;
        }
        self.elapsed_sec += dt_sec.max(0.0);
        let total = self.anticipation_sec + self.punch_in_sec + self.recover_sec;
        if self.elapsed_sec >= total {
            self.reset();
        }
    }

    /// Signed zoom fraction (`-0.02` pullback, `+0.10..+0.16` close-up zoom-in) & normalized vignette weight.
    pub fn sample_zoom_and_vignette(&self) -> (f32, f32) {
        if !self.active {
            return (0.0, 0.0);
        }
        let t = self.elapsed_sec;
        let ant = self.anticipation_sec;
        let pin = self.punch_in_sec;
        let rec = self.recover_sec;

        if ant > 1e-4 && t < ant {
            // Phase 1: subtle anticipation breath pullback (-2%)
            let u = (t / ant).clamp(0.0, 1.0);
            let ease = u * u * (3.0 - 2.0 * u);
            (ANTICIPATION_PULLBACK_PCT * ease, self.vignette_peak * 0.25 * ease)
        } else if t < ant + pin {
            // Phase 2: snappy 45ms EaseOutExpo punch-in to peak focus close-up
            let u = ((t - ant) / pin.max(1e-4)).clamp(0.0, 1.0);
            let ease = 1.0 - 2.0f32.powf(-8.0 * u);
            let start_z = if ant > 1e-4 { ANTICIPATION_PULLBACK_PCT } else { 0.0 };
            let zoom = start_z + (self.punch_depth_pct - start_z) * ease;
            let vig = self.vignette_peak * (0.25 + 0.75 * ease);
            (zoom, vig)
        } else {
            // Phase 3: smooth 320ms cubic ease-out elastic release back to resting framing
            let u = ((t - ant - pin) / rec.max(1e-4)).clamp(0.0, 1.0);
            let remain = (1.0 - u).powi(3);
            (self.punch_depth_pct * remain, self.vignette_peak * remain.powf(0.8))
        }
    }

    pub fn default_recover_sec() -> f32 {
        ZOOM_RECOVER_DEFAULT_SEC
    }
}
