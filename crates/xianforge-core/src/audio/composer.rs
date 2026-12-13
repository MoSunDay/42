//! Declarative Multi-Track BGM Sequencer, Seamless Loop Reverb Mixer & Parameterized SFX Synthesizer.

use std::f32::consts::TAU;

use crate::core::data::Value;

use super::dsp_primitives::{
    apply_adsr_envelope, apply_biquad_filter, apply_haas_stereo_width, eval_pitch_env_multiplier,
    parse_adsr_spec, parse_biquad_spec, remove_dc_offset, synth_sub_boom, synth_transient_crack,
    true_peak_limit_stereo, SubBoomParams, TransientCrackParams,
};
use super::instruments::{midi_to_hz, render_instrument_note, NoteParams, Rng, SAMPLE_RATE};

#[derive(Debug, Clone)]
pub struct AudioBuffer {
    pub sample_rate: u32,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    pub loop_seam_diff: f32,
    pub peak_db: f32,
    pub rms_db: f32,
}

impl AudioBuffer {
    pub fn duration_sec(&self) -> f32 {
        self.left.len() as f32 / self.sample_rate.max(1) as f32
    }

    /// Downsample stereo amplitude envelope into `bins` values in [0.0, 1.0] for Web Console Waveform UI!
    pub fn waveform_preview(&self, bins: usize) -> Vec<f32> {
        let n = self.left.len();
        if n == 0 || bins == 0 {
            return vec![0.0; bins];
        }
        let mut out = Vec::with_capacity(bins);
        for b in 0..bins {
            let s0 = (b * n) / bins;
            let s1 = (((b + 1) * n) / bins).max(s0 + 1).min(n);
            let mut pk = 0.0f32;
            for i in s0..s1 {
                let v = self.left[i].abs().max(self.right[i].abs());
                if v > pk {
                    pk = v;
                }
            }
            out.push((pk * 1000.0).round() / 1000.0);
        }
        out
    }
}

pub fn scale_intervals(name: &str) -> &'static [i32] {
    match name.to_lowercase().as_str() {
        "pentatonic_gong" | "gong" | "major_pentatonic" => &[0, 2, 4, 7, 9],
        "pentatonic_shang" | "shang" => &[0, 2, 5, 7, 10],
        "pentatonic_jue" | "jue" => &[0, 3, 5, 8, 10],
        "pentatonic_zhi" | "zhi" => &[0, 2, 5, 7, 9],
        "pentatonic_yu" | "yu" | "minor_pentatonic" => &[0, 3, 5, 7, 10],
        "major" => &[0, 2, 4, 5, 7, 9, 11],
        "minor" => &[0, 2, 3, 5, 7, 8, 10],
        _ => &[0, 2, 4, 7, 9],
    }
}

/// Compile any declarative audio YAML blueprint (`kind: bgm` or `kind: sfx`) into stereo 44.1kHz PCM!
pub fn synthesize_audio_blueprint(bp: &Value, variant_seed_offset: u64) -> Result<AudioBuffer, String> {
    let audio = bp.get("audio").ok_or_else(|| "Audio blueprint missing 'audio' block".to_string())?;
    let kind = audio.get_str("kind", "bgm").to_lowercase();
    match kind.as_str() {
        "bgm" => render_bgm(audio, variant_seed_offset),
        "sfx" => render_sfx(audio, variant_seed_offset),
        other => Err(format!("Unsupported audio.kind '{other}' (expected 'bgm' or 'sfx')")),
    }
}

fn render_bgm(audio: &Value, seed_off: u64) -> Result<AudioBuffer, String> {
    let sr = SAMPLE_RATE as f32;
    let bpm = audio.get_f32("bpm", 96.0).clamp(40.0, 220.0);
    let beats_per_bar = audio.get_i64("beats_per_bar", 4).clamp(2, 8) as usize;
    let bars = audio.get_i64("bars", 8).clamp(1, 32) as usize;
    let root_midi = audio.get_i64("root_midi", 62).clamp(36, 84) as i32;
    let scale_name = audio.get_str("scale", "pentatonic_gong");
    let scale = scale_intervals(&scale_name);
    let loop_mode = audio.get_bool("loop", true);
    let reverb_wet = audio.get_f32("reverb", 0.30).clamp(0.0, 0.85);
    let reverb_room = audio.get_f32("reverb_room", 0.72).clamp(0.2, 0.94);
    let master_gain = audio.get_f32("master_gain", 0.88).clamp(0.1, 1.5);
    let base_seed = audio.get_i64("seed", 1001) as u64 + seed_off * 7919;

    let beat_sec = 60.0 / bpm;
    let bar_sec = beat_sec * beats_per_bar as f32;
    let total_sec = bar_sec * bars as f32;
    let loop_samples = (total_sec * sr).round() as usize;
    // Render extra tail samples so reverb & string decays wrap seamlessly around into bar 1!
    let tail_samples = if loop_mode { (2.6 * sr) as usize } else { (1.5 * sr) as usize };
    let render_len = loop_samples + tail_samples;

    let mut dry_l = vec![0.0f32; render_len];
    let mut dry_r = vec![0.0f32; render_len];

    let tracks = audio.get("tracks").and_then(|v| v.as_seq()).unwrap_or(&[]);
    for (ti, tr) in tracks.iter().enumerate() {
        if tr.get_bool("muted", false) {
            continue;
        }
        let instrument = tr.get_str("instrument", "guzheng");
        let vol = tr.get_f32("volume", 0.7).clamp(0.0, 2.0);
        let pan = tr.get_f32("pan", 0.0).clamp(-1.0, 1.0);
        let octave = tr.get_i64("octave", 0).clamp(-3, 3) as i32;
        let brightness = tr.get_f32("brightness", 0.68).clamp(0.1, 1.0);
        let vibrato = tr.get_f32("vibrato", 0.45).clamp(0.0, 1.0);
        let pattern = tr.get_str("pattern", "");
        let (gl, gr) = pan_gains(pan);

        if instrument == "wind" && pattern.trim().is_empty() {
            let buf = render_instrument_note(
                "wind",
                NoteParams {
                    freq_hz: 220.0,
                    duration_sec: total_sec,
                    velocity: vol,
                    brightness,
                    vibrato,
                    seed: base_seed ^ (ti as u64 * 31337),
                },
            );
            for (i, &s) in buf.iter().enumerate() {
                if i < render_len {
                    dry_l[i] += s * gl;
                    dry_r[i] += s * gr;
                }
            }
            continue;
        }

        let bar_tokens = parse_pattern_bars(&pattern);
        if bar_tokens.is_empty() {
            continue;
        }

        // Expand pattern bars cyclically across all `bars`
        let mut events: Vec<(f32, f32, f32, f32)> = Vec::new(); // (start_sec, dur_sec, midi, vel)
        for bi in 0..bars {
            let tokens = &bar_tokens[bi % bar_tokens.len()];
            if tokens.is_empty() {
                continue;
            }
            let step_sec = bar_sec / tokens.len() as f32;
            for (si, tok) in tokens.iter().enumerate() {
                let start = bi as f32 * bar_sec + si as f32 * step_sec;
                if tok == "-" {
                    if let Some(last) = events.last_mut() {
                        last.1 += step_sec;
                    }
                } else if tok == "0" || tok == "." || tok == "_" {
                    continue;
                } else if let Some((midi, vel)) = parse_note_token(tok, root_midi + octave * 12, scale) {
                    events.push((start, step_sec * 0.96, midi, vel));
                }
            }
        }

        for (ei, (start_sec, dur_sec, midi, vel)) in events.into_iter().enumerate() {
            let note = render_instrument_note(
                &instrument,
                NoteParams {
                    freq_hz: midi_to_hz(midi),
                    duration_sec: dur_sec,
                    velocity: vel * vol,
                    brightness,
                    vibrato,
                    seed: base_seed ^ ((ti as u64) << 16) ^ (ei as u64),
                },
            );
            let start_idx = (start_sec * sr).round() as usize;
            for (k, &s) in note.iter().enumerate() {
                let dst = start_idx + k;
                if dst < render_len {
                    dry_l[dst] += s * gl;
                    dry_r[dst] += s * gr;
                }
            }
        }
    }

    // Apply Schroeder Stereo Reverb across full render_len (including tail)
    let (mut wet_l, mut wet_r) = apply_schroeder_reverb(&dry_l, &dry_r, reverb_wet, reverb_room);

    // Seamless Loop Wrap-Around: fold decaying tail past `loop_samples` cleanly back onto bar 1!
    let (out_l, out_r) = if loop_mode {
        let mut l = wet_l[..loop_samples].to_vec();
        let mut r = wet_r[..loop_samples].to_vec();
        for i in loop_samples..render_len {
            let dst = (i - loop_samples) % loop_samples;
            l[dst] += wet_l[i];
            r[dst] += wet_r[i];
        }
        // Raised-cosine 12ms boundary continuity ramp ensures true zero-click seamless loop (`|l[0] - l[N-1]| == 0`)!
        let xfade = ((0.012 * sr) as usize).min(loop_samples / 8).max(16);
        let dl = l[0] - l[loop_samples - 1];
        let dr = r[0] - r[loop_samples - 1];
        for i in 0..xfade {
            let t = (i + 1) as f32 / xfade as f32;
            let w = 0.5 * (1.0 - (std::f32::consts::PI * t).cos());
            let li = loop_samples - xfade + i;
            l[li] += dl * w;
            r[li] += dr * w;
        }
        (l, r)
    } else {
        wet_l.truncate(render_len);
        wet_r.truncate(render_len);
        (wet_l, wet_r)
    };

    Ok(finalize_master(out_l, out_r, master_gain, loop_mode))
}

fn render_sfx(audio: &Value, variant_seed_off: u64) -> Result<AudioBuffer, String> {
    let sr = SAMPLE_RATE as f32;
    let duration = audio.get_f32("duration", 0.6).clamp(0.08, 6.0);
    let reverb_wet = audio.get_f32("reverb", 0.16).clamp(0.0, 0.75);
    let master_gain = audio.get_f32("master_gain", 0.92).clamp(0.1, 1.5);
    let base_seed = audio.get_i64("seed", 42) as u64 + variant_seed_off * 104_729;
    let mut vrng = Rng::new(base_seed);
    // Subtle pitch/filter variation for `--variants N` (zero variation when variant_seed_off == 0!)
    let pitch_var = if variant_seed_off == 0 { 1.0 } else { 1.0 + vrng.next_bipolar() * 0.06 };

    let tail = if reverb_wet > 0.05 { 0.45 } else { 0.08 };
    let total_samples = ((duration + tail) * sr).round() as usize;
    let mut dry_l = vec![0.0f32; total_samples];
    let mut dry_r = vec![0.0f32; total_samples];

    let layers = audio.get("layers").and_then(|v| v.as_seq()).unwrap_or(&[]);
    for (li, ly) in layers.iter().enumerate() {
        let ltype = ly.get_str("type", "sweep").to_lowercase();
        let delay = ly.get_f32("delay", 0.0).max(0.0);
        let ldur = ly.get_f32("duration", (duration - delay).max(0.08)).max(0.03);
        let gain = ly.get_f32("gain", 0.6).clamp(0.0, 2.0);
        let pan = ly.get_f32("pan", 0.0).clamp(-1.0, 1.0);
        let (gl, gr) = pan_gains(pan);
        let start_idx = (delay * sr).round() as usize;
        let ln = (ldur * sr).round() as usize;
        let lseed = base_seed ^ ((li as u64 + 1) * 9973);

        let mut mono: Vec<f32> = match ltype.as_str() {
            "sweep" => {
                let f0 = ly.get_f32("start_hz", 880.0) * pitch_var;
                let f1 = ly.get_f32("end_hz", 220.0) * pitch_var;
                let wf = ly.get_str("waveform", "sine");
                let penv = ly.get("pitch_env");
                let p_s = penv.map(|e| e.get_f32("start_mult", 1.0)).unwrap_or(1.0);
                let p_e = penv.map(|e| e.get_f32("end_mult", 1.0)).unwrap_or(1.0);
                let p_tau = penv.map(|e| e.get_f32("decay_sec", 0.08)).unwrap_or(0.08);
                let mut ph = 0.0f32;
                let mut v = Vec::with_capacity(ln);
                for i in 0..ln {
                    let t = i as f32 / sr;
                    let u = i as f32 / ln.max(1) as f32;
                    let pm = if penv.is_some() {
                        eval_pitch_env_multiplier(t, p_s, p_e, p_tau)
                    } else {
                        1.0
                    };
                    let f = (f0 * (f1 / f0.max(1.0)).powf(u) * pm).clamp(20.0, sr * 0.45);
                    ph += TAU * f / sr;
                    let env = ((u / 0.04).min(1.0)) * (1.0 - u).powf(1.35);
                    v.push(eval_wave(&wf, ph) * env);
                }
                v
            }
            "sub_boom" => synth_sub_boom(
                &SubBoomParams {
                    start_hz: ly.get_f32("start_hz", 95.0) * pitch_var,
                    end_hz: ly.get_f32("end_hz", 36.0) * pitch_var,
                    duration_sec: ldur,
                    drop_sec: ly.get_f32("drop_sec", ly.get_f32("pitch_decay", 0.065)),
                    drive: ly.get_f32("drive", ly.get_f32("saturation", 0.38)),
                    punch_click: ly.get_f32("punch_click", 0.18),
                    seed: lseed,
                },
                sr,
            ),
            "transient_crack" => synth_transient_crack(
                &TransientCrackParams {
                    duration_sec: ldur,
                    snap_ms: ly.get_f32("snap_ms", 10.0),
                    center_hz: ly.get_f32("center_hz", ly.get_f32("cutoff_hz", 3800.0)) * pitch_var,
                    q: ly.get_f32("q", 2.2),
                    ring_mod: ly.get_f32("ring_mod", ly.get_f32("metal_mix", 0.45)),
                    carrier_hz: ly.get_f32("carrier_hz", 1480.0) * pitch_var,
                    mod_hz: ly.get_f32("mod_hz", 2093.0) * pitch_var,
                    seed: lseed,
                },
                sr,
            ),
            "noise_burst" | "wind_whoosh" => {
                let cutoff = (ly.get_f32("cutoff_hz", 2200.0) * pitch_var).clamp(120.0, 14000.0);
                let is_whoosh = ltype == "wind_whoosh";
                let mut rng = Rng::new(lseed);
                let mut lp = 0.0f32;
                let mut bp = 0.0f32;
                let mut v = Vec::with_capacity(ln);
                for i in 0..ln {
                    let u = i as f32 / ln.max(1) as f32;
                    let fc = if is_whoosh {
                        cutoff * (0.35 + 0.95 * (std::f32::consts::PI * u).sin())
                    } else {
                        cutoff * (1.0 - 0.55 * u)
                    };
                    let a = (TAU * fc / sr).clamp(0.01, 0.85);
                    let w = rng.next_bipolar();
                    lp += a * (w - lp);
                    bp += (a * 0.45) * (lp - bp);
                    let sig = lp - bp * 0.7;
                    let env = if is_whoosh {
                        (std::f32::consts::PI * u).sin().powf(1.2)
                    } else {
                        ((u / 0.025).min(1.0)) * (1.0 - u).powf(1.7)
                    };
                    v.push(sig * env * 1.4);
                }
                v
            }
            "bell_modal" => render_instrument_note(
                "bianzhong",
                NoteParams {
                    freq_hz: ly.get_f32("base_hz", 880.0) * pitch_var,
                    duration_sec: ldur * 0.4,
                    velocity: 1.0,
                    brightness: ly.get_f32("brightness", 0.75),
                    vibrato: 0.0,
                    seed: lseed,
                },
            ),
            "pluck" => render_instrument_note(
                &ly.get_str("instrument", "guzheng"),
                NoteParams {
                    freq_hz: ly.get_f32("base_hz", 587.33) * pitch_var,
                    duration_sec: ldur,
                    velocity: 1.0,
                    brightness: ly.get_f32("brightness", 0.78),
                    vibrato: 0.0,
                    seed: lseed,
                },
            ),
            "impact" => render_instrument_note(
                "tanggu",
                NoteParams {
                    freq_hz: ly.get_f32("base_hz", 160.0) * pitch_var,
                    duration_sec: ldur,
                    velocity: 1.0,
                    brightness: 0.8,
                    vibrato: 0.0,
                    seed: lseed,
                },
            ),
            "chime_arp" => {
                // Ascending/descending pentatonic sparkling chime arpeggio (ideal for heal/buff/trade/level-up!)
                let root = ly.get_i64("root_midi", 74) as i32;
                let scale = scale_intervals(&ly.get_str("scale", "pentatonic_gong"));
                let notes_n = ly.get_i64("notes", 5).clamp(2, 12) as usize;
                let desc = ly.get_bool("descending", false);
                let step = (ldur / notes_n as f32).max(0.035);
                let mut v = vec![0.0f32; ln + (0.6 * sr) as usize];
                for ni in 0..notes_n {
                    let deg = if desc { notes_n - 1 - ni } else { ni };
                    let oct = (deg / scale.len()) as i32;
                    let semi = scale[deg % scale.len()] + oct * 12;
                    let hz = midi_to_hz((root + semi) as f32) * pitch_var;
                    let nbuf = render_instrument_note(
                        &ly.get_str("instrument", "bianzhong"),
                        NoteParams {
                            freq_hz: hz,
                            duration_sec: step * 0.6,
                            velocity: 0.78,
                            brightness: 0.85,
                            vibrato: 0.0,
                            seed: lseed ^ (ni as u64 * 131),
                        },
                    );
                    let off = (ni as f32 * step * sr) as usize;
                    for (k, &s) in nbuf.iter().enumerate() {
                        if off + k < v.len() {
                            v[off + k] += s * 0.62;
                        }
                    }
                }
                v
            }
            "gong" | "dizi" | "xiao" | "muyu" | "bell" | "guzheng" | "pipa" | "guqin" | "pad" => {
                let default_hz = match ltype.as_str() {
                    "gong" => 196.0,
                    "dizi" => 784.0,
                    "xiao" => 440.0,
                    "muyu" => 520.0,
                    "bell" => 330.0,
                    _ => 440.0,
                };
                let base_hz = if ly.get("midi").is_some() {
                    midi_to_hz(ly.get_f32("midi", 69.0)) * pitch_var
                } else {
                    ly.get_f32("base_hz", default_hz) * pitch_var
                };
                render_instrument_note(
                    &ltype,
                    NoteParams {
                        freq_hz: base_hz,
                        duration_sec: ldur,
                        velocity: 1.0,
                        brightness: ly.get_f32("brightness", 0.78),
                        vibrato: ly.get_f32("vibrato", 0.35),
                        seed: lseed,
                    },
                )
            }
            _ => Vec::new(),
        };

        if let Some(bq) = parse_biquad_spec(ly, pitch_var) {
            apply_biquad_filter(&mut mono, &bq, sr);
        }
        if let Some(adsr) = parse_adsr_spec(ly) {
            apply_adsr_envelope(&mut mono, &adsr, sr);
        }

        for (k, &s) in mono.iter().enumerate() {
            let dst = start_idx + k;
            if dst < total_samples {
                dry_l[dst] += s * gain * gl;
                dry_r[dst] += s * gain * gr;
            }
        }
    }

    let (mut wet_l, mut wet_r) = if reverb_wet > 0.02 {
        apply_schroeder_reverb(&dry_l, &dry_r, reverb_wet, 0.58)
    } else {
        (dry_l, dry_r)
    };

    let stereo_width = audio.get_f32("stereo_width", 0.26).clamp(0.0, 1.0);
    if stereo_width > 1e-4 {
        apply_haas_stereo_width(&mut wet_l, &mut wet_r, stereo_width, sr);
    }

    Ok(finalize_master(wet_l, wet_r, master_gain, false))
}

fn eval_wave(wf: &str, ph: f32) -> f32 {
    let p = ph.rem_euclid(TAU) / TAU;
    match wf {
        "saw" => p * 2.0 - 1.0,
        "square" => if p < 0.5 { 1.0 } else { -1.0 },
        "tri" | "triangle" => 4.0 * (p - 0.5).abs() - 1.0,
        _ => ph.sin(),
    }
}

fn pan_gains(pan: f32) -> (f32, f32) {
    let a = (pan.clamp(-1.0, 1.0) + 1.0) * 0.25 * std::f32::consts::PI;
    (a.cos(), a.sin())
}

/// Classic 4-comb + 2-allpass Schroeder stereo reverb for lush Guofeng hall ambiance.
fn apply_schroeder_reverb(in_l: &[f32], in_r: &[f32], wet: f32, room: f32) -> (Vec<f32>, Vec<f32>) {
    let n = in_l.len();
    if wet <= 1e-4 || n == 0 {
        return (in_l.to_vec(), in_r.to_vec());
    }
    let fb = (0.45 + 0.42 * room).clamp(0.45, 0.88);
    let comb_l = [1116usize, 1188, 1277, 1356];
    let comb_r = [1139usize, 1211, 1300, 1379];
    let mut rev_l = vec![0.0f32; n];
    let mut rev_r = vec![0.0f32; n];

    for (&dl, &dr) in comb_l.iter().zip(comb_r.iter()) {
        let mut bl = vec![0.0f32; dl];
        let mut br = vec![0.0f32; dr];
        let (mut il, mut ir) = (0usize, 0usize);
        let (mut flp_l, mut flp_r) = (0.0f32, 0.0f32);
        for i in 0..n {
            let mono_in = (in_l[i] + in_r[i]) * 0.5;
            let yl = bl[il];
            flp_l = yl * 0.72 + flp_l * 0.28;
            bl[il] = mono_in + flp_l * fb;
            il = (il + 1) % dl;
            rev_l[i] += yl * 0.25;

            let yr = br[ir];
            flp_r = yr * 0.72 + flp_r * 0.28;
            br[ir] = mono_in + flp_r * fb;
            ir = (ir + 1) % dr;
            rev_r[i] += yr * 0.25;
        }
    }

    // Two gentle allpass diffusion stages
    for d in [225usize, 556] {
        allpass_inplace(&mut rev_l, d, 0.5);
        allpass_inplace(&mut rev_r, d + 23, 0.5);
    }

    let dry_g = 1.0 - wet * 0.45;
    let mut out_l = Vec::with_capacity(n);
    let mut out_r = Vec::with_capacity(n);
    for i in 0..n {
        out_l.push(in_l[i] * dry_g + rev_l[i] * wet);
        out_r.push(in_r[i] * dry_g + rev_r[i] * wet);
    }
    (out_l, out_r)
}

fn allpass_inplace(sig: &mut [f32], delay: usize, g: f32) {
    let mut buf = vec![0.0f32; delay];
    let mut idx = 0usize;
    for s in sig.iter_mut() {
        let delayed = buf[idx];
        let v = *s + delayed * g;
        buf[idx] = v;
        *s = delayed - v * g;
        idx = (idx + 1) % delay;
    }
}

/// Remove DC offset and apply true-peak `-0.8 dBFS` stereo mastering limiter.
fn finalize_master(mut l: Vec<f32>, mut r: Vec<f32>, master_gain: f32, is_loop: bool) -> AudioBuffer {
    remove_dc_offset(&mut l, !is_loop);
    remove_dc_offset(&mut r, !is_loop);
    let (peak_db, rms_db) = true_peak_limit_stereo(&mut l, &mut r, master_gain);

    let loop_seam_diff = if is_loop && l.len() > 2 {
        let dl = (l[0] - l[l.len() - 1]).abs();
        let dr = (r[0] - r[r.len() - 1]).abs();
        dl.max(dr)
    } else {
        0.0
    };

    AudioBuffer {
        sample_rate: SAMPLE_RATE,
        left: l,
        right: r,
        loop_seam_diff,
        peak_db,
        rms_db,
    }
}

fn parse_pattern_bars(pattern: &str) -> Vec<Vec<String>> {
    pattern
        .split('|')
        .map(|bar| bar.split_whitespace().map(|s| s.to_string()).collect::<Vec<_>>())
        .filter(|b| !b.is_empty())
        .collect()
}

/// Parse declarative jianpu degree tokens (`1..7`, `+1`, `-5`, `5!`) OR explicit pitch names (`D4`, `F#5`, `Bb3`).
fn parse_note_token(raw: &str, root_midi: i32, scale: &[i32]) -> Option<(f32, f32)> {
    let mut tok = raw.trim();
    if tok.is_empty() {
        return None;
    }
    let mut vel = 0.78f32;
    if let Some(stripped) = tok.strip_suffix('!') {
        vel = 1.0;
        tok = stripped;
    } else if let Some(stripped) = tok.strip_suffix('~') {
        vel = 0.56;
        tok = stripped;
    }

    // Check explicit note name like C4, F#5, Bb3
    let bytes = tok.as_bytes();
    if !bytes.is_empty() && bytes[0].is_ascii_alphabetic() {
        let base_semi = match bytes[0].to_ascii_uppercase() {
            b'C' => 0,
            b'D' => 2,
            b'E' => 4,
            b'F' => 5,
            b'G' => 7,
            b'A' => 9,
            b'B' => 11,
            _ => return None,
        };
        let mut idx = 1usize;
        let mut acc = 0i32;
        if idx < bytes.len() && bytes[idx] == b'#' {
            acc = 1;
            idx += 1;
        } else if idx < bytes.len() && (bytes[idx] == b'b' || bytes[idx] == b'B') {
            acc = -1;
            idx += 1;
        }
        let oct: i32 = tok[idx..].parse().ok()?;
        let midi = (oct + 1) * 12 + base_semi + acc;
        return Some((midi as f32, vel));
    }

    // Jianpu scale degree with optional leading '+'/'-' octave shifts!
    let mut oct_shift = 0i32;
    while let Some(rest) = tok.strip_prefix('+') {
        oct_shift += 1;
        tok = rest;
    }
    while let Some(rest) = tok.strip_prefix('-') {
        oct_shift -= 1;
        tok = rest;
    }
    let deg: usize = tok.parse().ok()?;
    if deg == 0 {
        return None;
    }
    // Map standard jianpu 1,2,3,5,6 cleanly to pentatonic when scale has 5 notes, or direct index
    let idx = if scale.len() == 5 {
        match deg {
            1 => 0,
            2 => 1,
            3 => 2,
            4 => 2, // pentatonic grace fallback
            5 => 3,
            6 => 4,
            7 => 4,
            other => (other - 1) % 5,
        }
    } else {
        (deg - 1) % scale.len()
    };
    let extra_oct = if deg > 7 { ((deg - 1) / 7) as i32 } else { 0 };
    let midi = root_midi + scale[idx] + (oct_shift + extra_oct) * 12;
    Some((midi as f32, vel))
}
