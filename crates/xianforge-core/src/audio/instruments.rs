//! Pure Rust Physical-Modeling Chinese Traditional Instrument Synthesizer (ZERO External Samples!).
//!
//! Instruments:
//! - Plucked Strings (Karplus-Strong physical modeling): `guzheng`, `pipa`, `guqin`
//! - Bamboo Winds (FM/Additive + breath chiff + vibrato): `dizi`, `xiao`
//! - Bronze Bells & Percussion (Inharmonic Modal Synthesis): `bianzhong`, `bell`, `tanggu`, `muyu`, `gong`
//! - Atmospheric Textures: `pad`, `wind`

use std::f32::consts::TAU;

pub const SAMPLE_RATE: u32 = 44_100;

/// Deterministic fast xorshift64 PRNG so every synthesized audio asset is 100% reproducible!
#[derive(Debug, Clone)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1 }
    }

    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    /// Uniform float in [-1.0, 1.0].
    #[inline]
    pub fn next_bipolar(&mut self) -> f32 {
        let u = (self.next_u64() >> 40) as f32 / ((1u64 << 24) as f32);
        u * 2.0 - 1.0
    }
}

#[inline]
pub fn midi_to_hz(midi: f32) -> f32 {
    440.0 * 2.0f32.powf((midi - 69.0) / 12.0)
}

#[derive(Debug, Clone, Copy)]
pub struct NoteParams {
    pub freq_hz: f32,
    pub duration_sec: f32,
    pub velocity: f32,
    pub brightness: f32,
    pub vibrato: f32,
    pub seed: u64,
}

/// Synthesize a single mono note for the requested traditional Guofeng instrument.
pub fn render_instrument_note(instrument: &str, p: NoteParams) -> Vec<f32> {
    match instrument.to_lowercase().as_str() {
        "guzheng" => synth_plucked(p, 0.9968, 0.68, 0.24, false),
        "pipa" => synth_plucked(p, 0.9935, 0.85, 0.14, true),
        "guqin" => synth_plucked(p, 0.9978, 0.42, 0.35, false),
        "dizi" => synth_flute(p, true),
        "xiao" => synth_flute(p, false),
        "bianzhong" => synth_bronze_bell(p, 1.0),
        "bell" | "donghuang_bell" => synth_bronze_bell(p, 1.85),
        "tanggu" | "drum" => synth_tanggu(p),
        "muyu" | "woodblock" => synth_muyu(p),
        "gong" | "cymbal" => synth_gong(p),
        "pad" | "xian_pad" => synth_xian_pad(p),
        "wind" | "stream" => synth_ambient_wind(p),
        _ => synth_plucked(p, 0.9962, 0.65, 0.22, false),
    }
}

/// Karplus-Strong physical plucked-string model (古筝 / 琵琶 / 古琴).
fn synth_plucked(p: NoteParams, base_decay: f32, default_bright: f32, pluck_pos: f32, sharp_attack: bool) -> Vec<f32> {
    let sr = SAMPLE_RATE as f32;
    let freq = p.freq_hz.clamp(45.0, 4200.0);
    let tail = if sharp_attack { 0.85 } else { 1.9 };
    let total_sec = (p.duration_sec + tail).min(6.0);
    let n = (total_sec * sr) as usize;
    let period = sr / freq;
    let len = (period.floor() as usize).clamp(8, 4096);
    let frac = (period - len as f32).clamp(0.0, 0.999);

    let bright = (default_bright * 0.5 + p.brightness.clamp(0.1, 1.0) * 0.5).clamp(0.15, 0.96);
    let mut rng = Rng::new(p.seed ^ (freq.to_bits() as u64));

    // Initial string displacement excitation with pick-position comb filter + low-pass warmth
    let mut buf = vec![0.0f32; len];
    let mut lp = 0.0f32;
    let alpha = 0.20 + 0.72 * bright;
    for s in buf.iter_mut() {
        let white = rng.next_bipolar();
        lp = lp + alpha * (white - lp);
        *s = lp;
    }
    // Comb notch simulating pluck distance along string (removes hollow nasal harmonics!)
    let comb_off = ((len as f32 * pluck_pos).round() as usize).clamp(1, len.saturating_sub(1).max(1));
    let raw = buf.clone();
    for i in 0..len {
        buf[i] = raw[i] - 0.52 * raw[(i + len - comb_off) % len];
    }
    // Remove DC offset from initial burst
    let mean: f32 = buf.iter().sum::<f32>() / len as f32;
    for s in &mut buf {
        *s -= mean;
    }

    let mut out = Vec::with_capacity(n);
    let mut idx = 0usize;
    let mut prev_out = 0.0f32;
    let mut body_res1 = 0.0f32;
    let mut body_res2 = 0.0f32;
    let damp_mix = 0.44 + 0.44 * bright;
    let decay = base_decay - (1.0 - bright) * 0.0018;
    let gate_samples = (p.duration_sec * sr) as usize;

    for i in 0..n {
        let cur = buf[idx];
        let next = buf[(idx + 1) % len];
        let y = cur * (1.0 - frac) + next * frac;

        // Karplus-Strong low-pass loop filter
        let filtered = decay * (damp_mix * y + (1.0 - damp_mix) * prev_out);
        prev_out = y;
        buf[idx] = filtered;
        idx = (idx + 1) % len;

        // Subtle wooden soundboard body resonance around ~260Hz
        let body = y * 0.85 + 0.15 * (body_res1 - 0.45 * body_res2);
        body_res2 = body_res1;
        body_res1 = body_res1 * 0.94 + y * 0.06;

        // Smooth attack & gentle post-gate release damping
        let atk = (i as f32 / (if sharp_attack { 45.0 } else { 110.0 })).min(1.0);
        let rel = if i > gate_samples {
            let t = (i - gate_samples) as f32 / (tail * sr).max(1.0);
            (1.0 - t).clamp(0.0, 1.0).powf(1.5)
        } else {
            1.0
        };
        out.push(body * atk * rel * p.velocity * 0.95);
    }
    out
}

/// Expressive Bamboo Flute (`dizi` 竹笛 with bright membrane buzz, `xiao` 洞箫 with warm breathy tone).
fn synth_flute(p: NoteParams, is_dizi: bool) -> Vec<f32> {
    let sr = SAMPLE_RATE as f32;
    let freq = p.freq_hz.clamp(140.0, 3200.0);
    let tail = 0.28;
    let n = ((p.duration_sec + tail) * sr) as usize;
    let gate = (p.duration_sec * sr) as usize;
    let mut rng = Rng::new(p.seed ^ 0xD121_55AA);

    let mut out = Vec::with_capacity(n);
    let mut phase = 0.0f32;
    let mut breath_lp = 0.0f32;
    let mut breath_hp = 0.0f32;
    let vib_depth = if is_dizi { 0.011 } else { 0.008 } * (0.4 + p.vibrato);
    let vib_rate = if is_dizi { 5.4 } else { 4.6 };

    for i in 0..n {
        let t = i as f32 / sr;
        let atk_time = if is_dizi { 0.045 } else { 0.095 };
        let env = if i < gate {
            let a = (t / atk_time).min(1.0);
            let s = 1.0 - 0.14 * ((t - atk_time).max(0.0) / p.duration_sec.max(0.1)).min(1.0);
            a * a * (3.0 - 2.0 * a) * s
        } else {
            let rt = (i - gate) as f32 / (tail * sr).max(1.0);
            ((1.0 - rt).clamp(0.0, 1.0)).powf(2.0) * 0.86
        };

        // Delayed gentle vibrato onset (like a real human flutist!)
        let vib_env = ((t - 0.14) / 0.22).clamp(0.0, 1.0);
        let pitch_mod = 1.0 + vib_depth * vib_env * (TAU * vib_rate * t).sin();
        // Slight upward pitch scoop on attack
        let scoop = 1.0 - 0.018 * (-t * 28.0).exp();
        phase += TAU * (freq * pitch_mod * scoop) / sr;
        if phase > TAU {
            phase -= TAU;
        }

        // Harmonic tone shaping
        let tone = if is_dizi {
            let h1 = phase.sin();
            let h2 = (2.0 * phase).sin() * (0.36 + 0.16 * p.brightness);
            let h3 = (3.0 * phase).sin() * (0.14 + 0.10 * p.brightness);
            let h4 = (4.0 * phase).sin() * 0.05;
            // Characteristic bamboo membrane (`dimo`) warmth via subtle soft odd harmonic
            let dimo = (phase.sin().powi(3)) * 0.08 * p.brightness;
            (h1 + h2 + h3 + h4 + dimo) * 0.68
        } else {
            // Xiao: pure warm fundamental + hollow 3rd harmonic + soft 2nd
            let h1 = phase.sin();
            let h2 = (2.0 * phase).sin() * 0.14;
            let h3 = (3.0 * phase).sin() * 0.11;
            (h1 + h2 + h3) * 0.78
        };

        // Filtered breath chiff (prominent on attack, airy underneath)
        let w = rng.next_bipolar();
        breath_lp += 0.22 * (w - breath_lp);
        breath_hp = 0.85 * (breath_hp + breath_lp - w * 0.15);
        let chiff_env = (-t * 22.0).exp() * 0.20 + (if is_dizi { 0.035 } else { 0.075 });
        let sample = (tone + breath_hp * chiff_env) * env * p.velocity * 0.78;
        out.push(sample);
    }
    out
}

/// Ancient Chinese Bronze Bell (`bianzhong` 编钟 / `bell` 东皇古钟) via inharmonic modal synthesis.
fn synth_bronze_bell(p: NoteParams, decay_mul: f32) -> Vec<f32> {
    let sr = SAMPLE_RATE as f32;
    let base = p.freq_hz.clamp(80.0, 2600.0);
    let dur = (p.duration_sec + 1.8 * decay_mul).min(6.5);
    let n = (dur * sr) as usize;
    let partials: &[(f32, f32, f32)] = &[
        (1.000, 1.00, 1.65 * decay_mul),
        (2.002, 0.56, 1.25 * decay_mul),
        (2.756, 0.34, 0.90 * decay_mul),
        (3.918, 0.22, 0.62 * decay_mul),
        (5.404, 0.14, 0.42 * decay_mul),
        (6.815, 0.08, 0.25 * decay_mul),
    ];
    let mut rng = Rng::new(p.seed ^ 0xBE11_0001);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / sr;
        let mut sum = 0.0f32;
        for &(ratio, amp, tau) in partials {
            let f = base * ratio;
            if f < sr * 0.44 {
                // Slight modal beating shimmer for antique bronze realism
                let beat = 1.0 + 0.06 * (TAU * 2.4 * t).sin();
                sum += amp * beat * (-t / tau.max(0.05)).exp() * (TAU * f * t).sin();
            }
        }
        // Crisp wooden mallet click transient
        let mallet = rng.next_bipolar() * (-t * 280.0).exp() * 0.28 * p.brightness;
        let atk = (t / 0.003).min(1.0);
        out.push((sum * 0.42 + mallet) * atk * p.velocity);
    }
    out
}

/// Chinese War/Hall Drum (`tanggu` 堂鼓): pitch-dropping membrane (down to 36Hz sub-bass!) + leather snap.
fn synth_tanggu(p: NoteParams) -> Vec<f32> {
    let sr = SAMPLE_RATE as f32;
    let base = (p.freq_hz * 0.35).clamp(36.0, 160.0);
    let n = ((0.65f32).max(p.duration_sec) * sr) as usize;
    let mut rng = Rng::new(p.seed ^ 0xD800_1234);
    let mut out = Vec::with_capacity(n);
    let mut phase = 0.0f32;
    let mut lp = 0.0f32;
    for i in 0..n {
        let t = i as f32 / sr;
        let f_inst = base * (1.0 + 1.35 * (-t * 36.0).exp());
        phase += TAU * f_inst / sr;
        let body = phase.sin() * (-t * 6.8).exp() + (phase * 1.58).sin() * 0.24 * (-t * 14.0).exp();
        let w = rng.next_bipolar();
        lp += 0.28 * (w - lp);
        let snap = lp * (-t * 75.0).exp() * 0.55;
        let atk = (t / 0.002).min(1.0);
        out.push((body * 0.78 + snap) * atk * p.velocity);
    }
    out
}

/// Temple Woodblock (`muyu` 木鱼): resonant hollow wooden knock.
fn synth_muyu(p: NoteParams) -> Vec<f32> {
    let sr = SAMPLE_RATE as f32;
    let base = (p.freq_hz * 1.6).clamp(380.0, 1400.0);
    let n = (0.28 * sr) as usize;
    let mut rng = Rng::new(p.seed ^ 0x4D55_5955);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / sr;
        let s = (TAU * base * t).sin() * (-t * 26.0).exp()
            + 0.42 * (TAU * base * 1.63 * t).sin() * (-t * 42.0).exp()
            + 0.20 * rng.next_bipolar() * (-t * 160.0).exp();
        out.push(s * 0.65 * p.velocity);
    }
    out
}

/// Bronze War Gong (`gong` 铜锣/大钹): shimmering inharmonic cluster with bloom.
fn synth_gong(p: NoteParams) -> Vec<f32> {
    let sr = SAMPLE_RATE as f32;
    let base = (p.freq_hz * 0.5).clamp(75.0, 380.0);
    let dur = (p.duration_sec + 2.2).min(5.0);
    let n = (dur * sr) as usize;
    let ratios = [1.0f32, 1.41, 1.73, 2.24, 2.87, 3.46, 4.19, 5.12, std::f32::consts::TAU, 7.61];
    let mut rng = Rng::new(p.seed ^ 0x6066_0001);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / sr;
        let swell = (1.0 - (-t * 14.0).exp()) * (-t * 0.95).exp();
        let mut s = 0.0f32;
        for (k, &r) in ratios.iter().enumerate() {
            let f = base * r;
            let dec = (-t * (0.65 + k as f32 * 0.22)).exp();
            s += (TAU * f * t + k as f32).sin() * dec / (1.0 + k as f32 * 0.35);
        }
        let splash = rng.next_bipolar() * (-t * 11.0).exp() * 0.22;
        out.push((s * 0.22 * swell + splash) * p.velocity);
    }
    out
}

/// Ethereal Xianxia String/Choir Pad (`pad`): detuned warm harmonics with soft breathing envelope.
fn synth_xian_pad(p: NoteParams) -> Vec<f32> {
    let sr = SAMPLE_RATE as f32;
    let freq = p.freq_hz.clamp(65.0, 1400.0);
    let tail = 0.9;
    let n = ((p.duration_sec + tail) * sr) as usize;
    let gate = (p.duration_sec * sr) as usize;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / sr;
        let atk = (t / 0.35).min(1.0);
        let rel = if i > gate {
            (1.0 - (i - gate) as f32 / (tail * sr).max(1.0)).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let env = atk * atk * (3.0 - 2.0 * atk) * rel * rel;
        let s = (TAU * freq * t).sin() * 0.50
            + (TAU * (freq * 1.003) * t).sin() * 0.25
            + (TAU * (freq * 0.997) * t).sin() * 0.25
            + (TAU * (freq * 2.001) * t).sin() * (0.14 * p.brightness)
            + (TAU * (freq * 3.0) * t).sin() * (0.05 * p.brightness);
        out.push(s * env * p.velocity * 0.55);
    }
    out
}

/// Gentle Mountain Wind / Bamboo Stream Ambient Layer (`wind`).
fn synth_ambient_wind(p: NoteParams) -> Vec<f32> {
    let sr = SAMPLE_RATE as f32;
    let n = (p.duration_sec * sr) as usize;
    let mut rng = Rng::new(p.seed ^ 0x5749_4E44);
    let mut out = Vec::with_capacity(n);
    let mut lp1 = 0.0f32;
    let mut lp2 = 0.0f32;
    for i in 0..n {
        let t = i as f32 / sr;
        let w = rng.next_bipolar();
        let swell = 0.55 + 0.45 * (TAU * 0.18 * t).sin();
        let cut = (0.015 + 0.045 * p.brightness * swell).clamp(0.005, 0.15);
        lp1 += cut * (w - lp1);
        lp2 += cut * (lp1 - lp2);
        let fade_in = (t / 0.5).min(1.0);
        let fade_out = ((p.duration_sec - t) / 0.5).clamp(0.0, 1.0);
        out.push(lp2 * 1.6 * fade_in * fade_out * p.velocity);
    }
    out
}
