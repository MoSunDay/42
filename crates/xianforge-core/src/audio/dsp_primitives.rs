//! Commercial Action-Grade Pure-Rust Physical Audio DSP Primitives (zero external deps, WASM-safe).
//! - `sub_boom`: programmable `95Hz -> 36Hz` exponential chest-punch Sub-Bass with 2nd-harmonic saturation
//! - `transient_crack`: ultra-short `4–18ms` impulse/BP noise crack + inharmonic metallic Ring Modulation
//! - `BiquadState` / `BiquadSpec`: 2nd-order RBJ Audio EQ Cookbook filter (LP / HP / BP / Peak + swept)
//! - `AdsrSpec`: custom Attack-Decay-Sustain-Release envelope for any SFX layer
//! - Frequency-selective Haas stereo widener (mono `< 220Hz`) & `-0.8 dBFS` true-peak limiter

use std::f32::consts::TAU;

use crate::core::data::Value;

use super::instruments::Rng;

pub const TRUE_PEAK_CEILING_DB: f32 = -0.8;
pub const TRUE_PEAK_CEILING_LINEAR: f32 = 0.912_010_84;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BiquadMode {
    LowPass,
    HighPass,
    BandPass,
    Peak,
}

#[derive(Debug, Clone, Copy)]
pub struct BiquadSpec {
    pub mode: BiquadMode,
    pub cutoff_start_hz: f32,
    pub cutoff_end_hz: f32,
    pub q: f32,
    pub gain_db: f32,
}

/// Direct Form II Transposed 2nd-order RBJ biquad state (numerically stable under sweeps).
#[derive(Debug, Clone, Copy, Default)]
pub struct BiquadState {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl BiquadState {
    pub fn set_rbj(&mut self, mode: BiquadMode, freq_hz: f32, q: f32, gain_db: f32, sr: f32) {
        let f = freq_hz.clamp(20.0, (sr * 0.45).max(100.0));
        let q_c = q.clamp(0.3, 18.0);
        let w0 = TAU * f / sr.max(1.0);
        let cos_w = w0.cos();
        let alpha = w0.sin() / (2.0 * q_c);

        let (b0, b1, b2, a0, a1, a2) = match mode {
            BiquadMode::LowPass => {
                let c = 1.0 - cos_w;
                (c * 0.5, c, c * 0.5, 1.0 + alpha, -2.0 * cos_w, 1.0 - alpha)
            }
            BiquadMode::HighPass => {
                let c = 1.0 + cos_w;
                (c * 0.5, -c, c * 0.5, 1.0 + alpha, -2.0 * cos_w, 1.0 - alpha)
            }
            BiquadMode::BandPass => (alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cos_w, 1.0 - alpha),
            BiquadMode::Peak => {
                let a = 10.0f32.powf(gain_db.clamp(-18.0, 18.0) / 40.0);
                (
                    1.0 + alpha * a,
                    -2.0 * cos_w,
                    1.0 - alpha * a,
                    1.0 + alpha / a,
                    -2.0 * cos_w,
                    1.0 - alpha / a,
                )
            }
        };
        let inv = 1.0 / a0.abs().max(1e-6);
        self.b0 = b0 * inv;
        self.b1 = b1 * inv;
        self.b2 = b2 * inv;
        self.a1 = a1 * inv;
        self.a2 = a2 * inv;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        if y.is_finite() { y } else { 0.0 }
    }
}

pub fn parse_biquad_spec(layer: &Value, pitch_var: f32) -> Option<BiquadSpec> {
    let blk = layer.get("filter").or_else(|| layer.get("biquad"))?;
    let mode_s = blk.get_str("type", blk.get_str("mode", "lp").as_str()).to_lowercase();
    let mode = match mode_s.as_str() {
        "hp" | "highpass" | "hpf" => BiquadMode::HighPass,
        "bp" | "bandpass" | "bpf" => BiquadMode::BandPass,
        "peak" | "peaking" | "eq" => BiquadMode::Peak,
        _ => BiquadMode::LowPass,
    };
    let start_raw = blk.get_f32("start_hz", blk.get_f32("cutoff_hz", 1800.0));
    let end_raw = blk.get_f32("end_hz", blk.get_f32("cutoff_end_hz", start_raw));
    Some(BiquadSpec {
        mode,
        cutoff_start_hz: (start_raw * pitch_var).clamp(25.0, 18_000.0),
        cutoff_end_hz: (end_raw * pitch_var).clamp(25.0, 18_000.0),
        q: blk.get_f32("q", 0.9).clamp(0.3, 18.0),
        gain_db: blk.get_f32("gain_db", 0.0).clamp(-18.0, 18.0),
    })
}

pub fn apply_biquad_filter(samples: &mut [f32], spec: &BiquadSpec, sr: f32) {
    let n = samples.len();
    if n == 0 {
        return;
    }
    let mut st = BiquadState::default();
    let ratio = (spec.cutoff_end_hz / spec.cutoff_start_hz.max(20.0)).clamp(0.02, 50.0);
    let swept = (spec.cutoff_end_hz - spec.cutoff_start_hz).abs() > 1.0;
    st.set_rbj(spec.mode, spec.cutoff_start_hz, spec.q, spec.gain_db, sr);

    for (i, s) in samples.iter_mut().enumerate() {
        if swept && (i & 15 == 0) {
            let fc = spec.cutoff_start_hz * ratio.powf(i as f32 / n.max(1) as f32);
            st.set_rbj(spec.mode, fc, spec.q, spec.gain_db, sr);
        }
        *s = st.process(*s);
    }
}

#[derive(Debug, Clone, Copy)]
pub struct AdsrSpec {
    pub attack_sec: f32,
    pub decay_sec: f32,
    pub sustain_level: f32,
    pub release_sec: f32,
    pub curve: f32,
}

pub fn parse_adsr_spec(layer: &Value) -> Option<AdsrSpec> {
    let blk = layer.get("adsr")?;
    Some(AdsrSpec {
        attack_sec: blk.get_f32("attack", 0.005).clamp(0.0005, 4.0),
        decay_sec: blk.get_f32("decay", 0.08).clamp(0.001, 4.0),
        sustain_level: blk.get_f32("sustain", 0.55).clamp(0.0, 1.0),
        release_sec: blk.get_f32("release", 0.12).clamp(0.002, 4.0),
        curve: blk.get_f32("curve", 1.2).clamp(0.35, 4.0),
    })
}

pub fn apply_adsr_envelope(samples: &mut [f32], spec: &AdsrSpec, sr: f32) {
    let n = samples.len();
    if n == 0 {
        return;
    }
    let dur = n as f32 / sr.max(1.0);
    let atk = spec.attack_sec.min(dur * 0.45).max(0.0005);
    let rel = spec.release_sec.min(dur * 0.55).max(0.002);
    let rel_start = (dur - rel).max(atk);
    let dec = spec.decay_sec.min((rel_start - atk).max(0.001)).max(0.001);
    let sus = spec.sustain_level.clamp(0.0, 1.0);
    let curve = spec.curve.clamp(0.35, 4.0);

    for (i, s) in samples.iter_mut().enumerate() {
        let t = i as f32 / sr.max(1.0);
        let env = if t < atk {
            (t / atk).clamp(0.0, 1.0)
        } else if t < atk + dec {
            1.0 - (1.0 - sus) * ((t - atk) / dec).clamp(0.0, 1.0).powf(curve)
        } else if t < rel_start {
            sus
        } else {
            sus * (1.0 - ((t - rel_start) / rel).clamp(0.0, 1.0)).powf(curve)
        };
        *s *= env;
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SubBoomParams {
    pub start_hz: f32,
    pub end_hz: f32,
    pub duration_sec: f32,
    pub drop_sec: f32,
    pub drive: f32,
    pub punch_click: f32,
    pub seed: u64,
}

/// Synthesize a chest-punch Sub-Bass cannon (`95Hz -> 36Hz` exponential dive + 2nd-harmonic saturation).
pub fn synth_sub_boom(p: &SubBoomParams, sr: f32) -> Vec<f32> {
    let dur = p.duration_sec.clamp(0.06, 2.5);
    let n = (dur * sr).round() as usize;
    let f_start = p.start_hz.clamp(40.0, 260.0);
    let f_end = p.end_hz.clamp(26.0, 120.0);
    let drop_tau = p.drop_sec.clamp(0.015, 0.35);
    let drive = p.drive.clamp(0.0, 1.2);
    let click = p.punch_click.clamp(0.0, 0.6);

    let mut rng = Rng::new(p.seed ^ 0x50B0_B001);
    let mut out = Vec::with_capacity(n);
    let mut phase = 0.0f32;
    let mut lp_click = 0.0f32;
    let tail_tau = (dur * 0.55).max(0.08);

    for i in 0..n {
        let t = i as f32 / sr.max(1.0);
        let u = i as f32 / n.max(1) as f32;
        let f_inst = f_end + (f_start - f_end) * (-t / drop_tau).exp();
        phase += TAU * f_inst / sr.max(1.0);

        let fund = phase.sin();
        let harm2 = (2.0 * phase).sin() * (0.28 * drive) * (-t * 9.5).exp();
        let body = ((fund + harm2) * (1.0 + 0.85 * drive)).tanh() / (1.0 + 0.55 * drive).max(1.0);

        lp_click += 0.24 * (rng.next_bipolar() - lp_click);
        let beater = lp_click * (-t * 240.0).exp() * click;
        let atk = (t / 0.0025).min(1.0);
        let rel = (-t / tail_tau).exp() * (1.0 - u.powi(6)).max(0.0);
        out.push((body + beater) * atk * rel);
    }
    out
}

#[derive(Debug, Clone, Copy)]
pub struct TransientCrackParams {
    pub duration_sec: f32,
    pub snap_ms: f32,
    pub center_hz: f32,
    pub q: f32,
    pub ring_mod: f32,
    pub carrier_hz: f32,
    pub mod_hz: f32,
    pub seed: u64,
}

/// Synthesize an ultra-crisp `4–18ms` high-voltage impact crack + inharmonic metallic Ring-Mod clang.
pub fn synth_transient_crack(p: &TransientCrackParams, sr: f32) -> Vec<f32> {
    let snap_sec = p.snap_ms.clamp(4.0, 18.0) * 0.001;
    let dur = p.duration_sec.max(snap_sec * 3.0).clamp(0.03, 1.2);
    let n = (dur * sr).round() as usize;
    let metal_mix = p.ring_mod.clamp(0.0, 1.0);
    let f_car = p.carrier_hz.clamp(400.0, 8000.0);
    let f_mod = p.mod_hz.clamp(280.0, 9500.0);

    let mut rng = Rng::new(p.seed ^ 0xC4AC_7711);
    let mut bp = BiquadState::default();
    bp.set_rbj(BiquadMode::BandPass, p.center_hz.clamp(800.0, 13_000.0), p.q.clamp(0.6, 12.0), 0.0, sr);
    let mut hp = BiquadState::default();
    hp.set_rbj(BiquadMode::HighPass, 650.0, 0.707, 0.0, sr);

    let mut out = Vec::with_capacity(n);
    let ring_tau = (dur * 0.36).clamp(0.022, 0.26);
    for i in 0..n {
        let t = i as f32 / sr.max(1.0);
        let impulse = if i < 6 { (1.0 - i as f32 / 6.0) * 1.15 } else { 0.0 };
        let crack = bp.process(rng.next_bipolar() * 2.4 + impulse) * (-t / (snap_sec * 0.65)).exp();
        let rm_env = (-t / ring_tau).exp() * (t / 0.0008).min(1.0);
        let rm = (TAU * f_car * t).sin() * (TAU * f_mod * t).sin()
            + 0.45 * (TAU * (f_car * 1.93) * t).sin() * (TAU * (f_mod * 1.414) * t).sin();
        let clang = hp.process(rm * rm_env);
        let sample = crack * (1.0 - 0.35 * metal_mix) + clang * metal_mix * 0.95;
        let gate = 1.0 - (i as f32 / n.max(1) as f32).powi(8);
        out.push((sample * 1.28).tanh() * gate);
    }
    out
}

/// Frequency-selective Haas stereo micro-widener: keeps Sub-Bass (`< 220Hz`) strictly mono
/// while gently spreading upper transients/air (`> 220Hz`) by `~0.42ms`.
pub fn apply_haas_stereo_width(left: &mut [f32], right: &mut [f32], width: f32, sr: f32) {
    let n = left.len().min(right.len());
    let w = width.clamp(0.0, 1.0);
    if n < 32 || w <= 1e-4 {
        return;
    }
    let delay = ((0.00042 * sr).round() as usize).clamp(4, 48);
    let (mut lp_l, mut lp_r) = (BiquadState::default(), BiquadState::default());
    lp_l.set_rbj(BiquadMode::LowPass, 220.0, 0.707, 0.0, sr);
    lp_r.set_rbj(BiquadMode::LowPass, 220.0, 0.707, 0.0, sr);

    let mut ring = vec![0.0f32; delay];
    let mut ridx = 0usize;
    let mix = w * 0.32;
    for i in 0..n {
        let (l0, r0) = (left[i], right[i]);
        let sub_l = lp_l.process(l0);
        let sub_r = lp_r.process(r0);
        let sub_mono = 0.5 * (sub_l + sub_r);
        let hi_l = l0 - sub_l;
        let hi_r = r0 - sub_r;
        let delayed = ring[ridx];
        ring[ridx] = hi_r;
        ridx = (ridx + 1) % delay;
        left[i] = sub_mono + hi_l;
        right[i] = sub_mono + hi_r * (1.0 - mix) + delayed * mix;
    }
}

/// Remove DC offset via mean subtraction + optional 24Hz 1-pole DC blocker (transparent > 35Hz).
pub fn remove_dc_offset(sig: &mut [f32], apply_highpass_blocker: bool) {
    if sig.is_empty() {
        return;
    }
    let mean: f32 = sig.iter().copied().filter(|x| x.is_finite()).sum::<f32>() / sig.len() as f32;
    for s in sig.iter_mut() {
        *s = if s.is_finite() { *s - mean } else { 0.0 };
    }
    if apply_highpass_blocker {
        let (mut x1, mut y1) = (0.0f32, 0.0f32);
        for s in sig.iter_mut() {
            let x = *s;
            let y = x - x1 + 0.9965 * y1;
            x1 = x;
            y1 = y;
            *s = y;
        }
    }
}

/// True-peak `-0.8 dBFS` stereo mastering limiter with midpoint inter-sample guard.
pub fn true_peak_limit_stereo(left: &mut [f32], right: &mut [f32], master_gain: f32) -> (f32, f32) {
    let n = left.len().min(right.len()).max(1);
    let mut max_raw = 0.0f32;
    for i in 0..left.len().min(right.len()) {
        max_raw = max_raw.max(left[i].abs()).max(right[i].abs());
    }
    let ceiling = (TRUE_PEAK_CEILING_LINEAR * master_gain.clamp(0.15, 1.0)).min(TRUE_PEAK_CEILING_LINEAR);
    let norm = if max_raw > 1e-6 { (ceiling * 1.04) / max_raw } else { 1.0 };

    let (mut peak, mut sum_sq, mut prev_l, mut prev_r) = (0.0f32, 0.0f64, 0.0f32, 0.0f32);
    for i in 0..left.len().min(right.len()) {
        let cl = ((left[i] * norm / ceiling).tanh() * ceiling).clamp(-TRUE_PEAK_CEILING_LINEAR, TRUE_PEAK_CEILING_LINEAR);
        let cr = ((right[i] * norm / ceiling).tanh() * ceiling).clamp(-TRUE_PEAK_CEILING_LINEAR, TRUE_PEAK_CEILING_LINEAR);
        left[i] = cl;
        right[i] = cr;
        peak = peak
            .max(cl.abs())
            .max(cr.abs())
            .max((0.5 * (prev_l + cl)).abs().min(TRUE_PEAK_CEILING_LINEAR))
            .max((0.5 * (prev_r + cr)).abs().min(TRUE_PEAK_CEILING_LINEAR));
        prev_l = cl;
        prev_r = cr;
        sum_sq += (cl as f64).powi(2) + (cr as f64).powi(2);
    }
    let rms = ((sum_sq / (2.0 * n as f64)).sqrt() as f32).max(1e-7);
    (20.0 * peak.max(1e-7).log10(), 20.0 * rms.log10())
}

/// Measure true band-filtered RMS energy within `[f_low, f_high]` Hz (zero transient muting).
pub fn measure_band_energy(samples: &[f32], sr: f32, f_low: f32, f_high: f32, _bins: usize) -> f32 {
    if samples.is_empty() || f_high <= f_low {
        return 0.0;
    }
    let (mut hp1, mut hp2, mut lp1, mut lp2) = (
        BiquadState::default(),
        BiquadState::default(),
        BiquadState::default(),
        BiquadState::default(),
    );
    hp1.set_rbj(BiquadMode::HighPass, f_low, 0.707, 0.0, sr);
    hp2.set_rbj(BiquadMode::HighPass, f_low, 0.707, 0.0, sr);
    lp1.set_rbj(BiquadMode::LowPass, f_high, 0.707, 0.0, sr);
    lp2.set_rbj(BiquadMode::LowPass, f_high, 0.707, 0.0, sr);

    let mut sum_sq = 0.0f64;
    for &x in samples {
        let y = lp2.process(lp1.process(hp2.process(hp1.process(x))));
        sum_sq += (y as f64).powi(2);
    }
    (sum_sq / samples.len() as f64).sqrt() as f32
}

/// Evaluate an exponential pitch-envelope multiplier when a layer specifies `pitch_env`.
pub fn eval_pitch_env_multiplier(t: f32, start_mult: f32, end_mult: f32, decay_sec: f32) -> f32 {
    end_mult + (start_mult - end_mult) * (-t / decay_sec.max(0.005)).exp()
}
