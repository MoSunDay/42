//! TODO 5.2 Gate: Pure-Rust Commercial Physical Audio DSP Primitives & Backward Compatibility.
//! Covers `sub_boom` (35-70Hz), `transient_crack` (4-18ms snap + metallic Ring-Mod),
//! RBJ 2nd-order Biquad (LP/HP/BP/Peak + swept), `custom_adsr`, direct `gong/dizi/xiao/muyu` SFX,
//! frequency-selective Haas stereo widener, `-0.8 dBFS` true-peak limiter, and 100% compat
//! across all 7 BGM + 31 SFX blueprints.

use std::path::Path;

use xianforge_core::audio::{
    apply_adsr_envelope, apply_biquad_filter, measure_band_energy, render_instrument_note,
    AdsrSpec, BiquadMode, BiquadSpec, NoteParams, SAMPLE_RATE, TRUE_PEAK_CEILING_LINEAR,
};
use xianforge_core::{parse_yaml, synthesize_audio_blueprint};

fn assert_clean_audio(label: &str, left: &[f32], right: &[f32], peak_db: f32) {
    assert!(!left.is_empty() && left.len() == right.len(), "{label}: empty/mismatched stereo");
    let mut max_abs = 0.0f32;
    let mut sum_l = 0.0f64;
    let mut sum_r = 0.0f64;
    for (&l, &r) in left.iter().zip(right.iter()) {
        assert!(l.is_finite() && r.is_finite(), "{label}: NaN/Inf sample detected");
        max_abs = max_abs.max(l.abs()).max(r.abs());
        sum_l += l as f64;
        sum_r += r as f64;
    }
    let dc_l = (sum_l / left.len() as f64).abs();
    let dc_r = (sum_r / right.len() as f64).abs();
    assert!(dc_l < 1e-3 && dc_r < 1e-3, "{label}: DC offset too high (L={dc_l:.5}, R={dc_r:.5})");
    assert!(
        peak_db < -0.5,
        "{label}: true peak must be < -0.5 dBFS (ceiling -0.8 dBFS), got {peak_db:.2} dBFS"
    );
    assert!(
        max_abs <= TRUE_PEAK_CEILING_LINEAR + 1e-4,
        "{label}: sample exceeded -0.8 dBFS ceiling: {max_abs:.5}"
    );
}

#[test]
fn sub_boom_delivers_35_to_70hz_chest_punch_with_zero_nan_zero_dc_and_true_peak_ceiling() {
    let yaml = r#"
id: sfx_test_sub_boom
category: audio
audio:
  kind: sfx
  duration: 0.36
  reverb: 0.0
  stereo_width: 0.35
  master_gain: 0.96
  seed: 5201
  layers:
    - type: sub_boom
      start_hz: 95
      end_hz: 36
      drop_sec: 0.06
      drive: 0.40
      punch_click: 0.14
      duration: 0.34
      gain: 1.0
"#;
    let bp = parse_yaml(yaml).expect("parse sub_boom yaml");
    let buf = synthesize_audio_blueprint(&bp, 0).expect("synth sub_boom");
    assert_clean_audio("sub_boom", &buf.left, &buf.right, buf.peak_db);

    let sr = SAMPLE_RATE as f32;
    let sub_energy = measure_band_energy(&buf.left, sr, 35.0, 70.0, 12);
    let high_energy = measure_band_energy(&buf.left, sr, 1800.0, 6000.0, 12);
    assert!(
        sub_energy > 0.04,
        "sub_boom must have strong 35-70Hz chest-punch energy, got {sub_energy:.5}"
    );
    assert!(
        sub_energy > high_energy * 5.0,
        "sub_boom must focus energy in 35-70Hz vs highs: sub={sub_energy:.5}, hi={high_energy:.5}"
    );

    // Haas mono-maker below 220Hz keeps sub_boom tightly centered in stereo
    let mut diff_sq = 0.0f64;
    let mut sum_sq = 0.0f64;
    for (&l, &r) in buf.left.iter().zip(buf.right.iter()) {
        diff_sq += ((l - r) as f64).powi(2);
        sum_sq += ((l + r) as f64).powi(2);
    }
    let side_ratio = (diff_sq / sum_sq.max(1e-9)).sqrt();
    assert!(side_ratio < 0.12, "sub-bass must stay tightly centered mono: ratio={side_ratio:.4}");

    // Deep war tanggu drum can also descend below legacy 58Hz clamp down into 36-55Hz!
    let deep_drum = render_instrument_note(
        "tanggu",
        NoteParams {
            freq_hz: 112.0, // * 0.35 = 39.2Hz (previously clamped to 58Hz!)
            duration_sec: 0.45,
            velocity: 1.0,
            brightness: 0.7,
            vibrato: 0.0,
            seed: 99,
        },
    );
    let drum_sub = measure_band_energy(&deep_drum, sr, 36.0, 56.0, 8);
    assert!(drum_sub > 0.025, "tanggu must now produce 36-56Hz sub energy, got {drum_sub:.5}");
}

#[test]
fn transient_crack_delivers_high_freq_snap_and_metallic_ring_mod_clang() {
    let yaml = r#"
id: sfx_test_crack_clang
category: audio
audio:
  kind: sfx
  duration: 0.24
  reverb: 0.08
  stereo_width: 0.42
  master_gain: 0.95
  seed: 5202
  layers:
    - type: transient_crack
      snap_ms: 9
      center_hz: 4100
      q: 2.4
      ring_mod: 0.72
      carrier_hz: 1580
      mod_hz: 2235
      duration: 0.20
      gain: 1.0
"#;
    let bp = parse_yaml(yaml).expect("parse transient_crack yaml");
    let buf = synthesize_audio_blueprint(&bp, 0).expect("synth transient_crack");
    assert_clean_audio("transient_crack", &buf.left, &buf.right, buf.peak_db);

    let sr = SAMPLE_RATE as f32;
    let hi_energy = measure_band_energy(&buf.left, sr, 1200.0, 6200.0, 14);
    let sub_energy = measure_band_energy(&buf.left, sr, 35.0, 70.0, 8);
    assert!(
        hi_energy > sub_energy * 3.0 && hi_energy > 0.008,
        "transient_crack must emphasize crisp high-frequency snap/clang: hi={hi_energy:.5}, sub={sub_energy:.5}"
    );

    // Early transient punch (first 25ms) must exceed late tail RMS
    let early_n = ((0.025 * sr) as usize).min(buf.left.len());
    let early_pk = buf.left[..early_n].iter().map(|s| s.abs()).fold(0.0f32, f32::max);
    let late_pk = buf.left[early_n..].iter().map(|s| s.abs()).fold(0.0f32, f32::max);
    assert!(early_pk > 0.35 && early_pk >= late_pk, "early={early_pk:.3}, late={late_pk:.3}");
}

#[test]
fn rbj_biquad_modes_swept_filter_and_custom_adsr_shape_spectrum_and_envelope() {
    let sr = SAMPLE_RATE as f32;
    let n = (0.30 * sr) as usize;
    // Broadband deterministic test excitation (sum of low 160Hz, mid 1600Hz, high 5400Hz)
    let base: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / sr;
            let tau = std::f32::consts::TAU;
            0.33 * (tau * 160.0 * t).sin()
                + 0.33 * (tau * 1600.0 * t).sin()
                + 0.33 * (tau * 5400.0 * t).sin()
        })
        .collect();

    // 1. LowPass @ 500Hz suppresses 5400Hz while preserving 160Hz
    let mut lp = base.clone();
    apply_biquad_filter(
        &mut lp,
        &BiquadSpec { mode: BiquadMode::LowPass, cutoff_start_hz: 500.0, cutoff_end_hz: 500.0, q: 0.707, gain_db: 0.0 },
        sr,
    );
    let lp_lo = measure_band_energy(&lp, sr, 140.0, 180.0, 5);
    let lp_hi = measure_band_energy(&lp, sr, 5200.0, 5600.0, 5);
    assert!(lp_lo > lp_hi * 12.0, "LP must pass 160Hz and attenuate 5400Hz: lo={lp_lo:.5}, hi={lp_hi:.5}");

    // 2. HighPass @ 3000Hz suppresses 160Hz while preserving 5400Hz
    let mut hp = base.clone();
    apply_biquad_filter(
        &mut hp,
        &BiquadSpec { mode: BiquadMode::HighPass, cutoff_start_hz: 3000.0, cutoff_end_hz: 3000.0, q: 0.707, gain_db: 0.0 },
        sr,
    );
    let hp_lo = measure_band_energy(&hp, sr, 140.0, 180.0, 5);
    let hp_hi = measure_band_energy(&hp, sr, 5200.0, 5600.0, 5);
    assert!(hp_hi > hp_lo * 12.0, "HP must pass 5400Hz and attenuate 160Hz: hi={hp_hi:.5}, lo={hp_lo:.5}");

    // 3. BandPass @ 1600Hz isolates mid band
    let mut bp = base.clone();
    apply_biquad_filter(
        &mut bp,
        &BiquadSpec { mode: BiquadMode::BandPass, cutoff_start_hz: 1600.0, cutoff_end_hz: 1600.0, q: 2.5, gain_db: 0.0 },
        sr,
    );
    let bp_mid = measure_band_energy(&bp, sr, 1500.0, 1700.0, 5);
    let bp_lo = measure_band_energy(&bp, sr, 140.0, 180.0, 5);
    assert!(bp_mid > bp_lo * 6.0, "BP must concentrate energy at 1600Hz: mid={bp_mid:.5}, lo={bp_lo:.5}");

    // 4. Peak EQ +10dB @ 1600Hz boosts 1600Hz relative to flat input
    let base_mid = measure_band_energy(&base, sr, 1500.0, 1700.0, 5);
    let mut pk = base.clone();
    apply_biquad_filter(
        &mut pk,
        &BiquadSpec { mode: BiquadMode::Peak, cutoff_start_hz: 1600.0, cutoff_end_hz: 1600.0, q: 1.8, gain_db: 10.0 },
        sr,
    );
    let pk_mid = measure_band_energy(&pk, sr, 1500.0, 1700.0, 5);
    assert!(pk_mid > base_mid * 2.2, "Peak +10dB must boost 1600Hz: base={base_mid:.5}, peak={pk_mid:.5}");

    // 5. Custom ADSR shapes attack ramp & sustain level
    let mut tone = vec![1.0f32; n];
    apply_adsr_envelope(
        &mut tone,
        &AdsrSpec { attack_sec: 0.05, decay_sec: 0.05, sustain_level: 0.40, release_sec: 0.08, curve: 1.0 },
        sr,
    );
    assert!(tone[0] < 0.05, "ADSR must start near 0");
    assert!((tone[(0.05 * sr) as usize] - 1.0).abs() < 0.05, "ADSR must peak at end of attack");
    assert!((tone[(0.15 * sr) as usize] - 0.40).abs() < 0.05, "ADSR must hold sustain level");
    assert!(tone[n - 1] < 0.02, "ADSR must release smoothly to 0");
}

#[test]
fn guofeng_instruments_direct_sfx_layers_swept_biquad_adsr_and_haas_stereo_work_in_yaml() {
    let yaml = r#"
id: sfx_test_guofeng_combo
category: audio
audio:
  kind: sfx
  duration: 0.65
  reverb: 0.18
  stereo_width: 0.55
  master_gain: 0.94
  seed: 5203
  layers:
    - type: gong
      base_hz: 210
      duration: 0.45
      gain: 0.7
      filter:
        type: bp
        start_hz: 2400
        end_hz: 650
        q: 1.4
      adsr:
        attack: 0.01
        decay: 0.12
        sustain: 0.45
        release: 0.18
    - type: dizi
      base_hz: 880
      delay: 0.04
      duration: 0.30
      gain: 0.55
      pan: -0.25
    - type: xiao
      base_hz: 523.25
      delay: 0.08
      duration: 0.32
      gain: 0.50
      pan: 0.25
    - type: muyu
      base_hz: 580
      delay: 0.02
      duration: 0.22
      gain: 0.65
"#;
    let bp = parse_yaml(yaml).expect("parse guofeng sfx yaml");
    let buf = synthesize_audio_blueprint(&bp, 0).expect("synth guofeng sfx");
    assert_clean_audio("guofeng_sfx_layers", &buf.left, &buf.right, buf.peak_db);

    // Stereo width (Haas + panning) produces audible stereo separation on mid/high layers
    let side_rms = (buf
        .left
        .iter()
        .zip(buf.right.iter())
        .map(|(&l, &r)| ((l - r) as f64).powi(2))
        .sum::<f64>()
        / buf.left.len() as f64)
        .sqrt();
    assert!(side_rms > 0.01, "stereo width must produce tangible stereo image: side_rms={side_rms:.5}");
}

#[test]
fn all_existing_7_bgm_and_31_sfx_blueprints_compile_100_percent_backward_compatible() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let bgm_dir = root.join("assets/audio/bgm");
    let sfx_dir = root.join("assets/audio/sfx");

    let mut bgm_count = 0usize;
    for entry in std::fs::read_dir(&bgm_dir).expect("read bgm dir") {
        let p = entry.expect("bgm entry").path();
        if p.extension().and_then(|s| s.to_str()) != Some("yaml") {
            continue;
        }
        let raw = std::fs::read_to_string(&p).expect("read bgm yaml");
        let bp = parse_yaml(&raw).expect("parse bgm yaml");
        let buf = synthesize_audio_blueprint(&bp, 0).expect("synth bgm");
        let name = p.file_name().unwrap().to_string_lossy();
        assert_clean_audio(&name, &buf.left, &buf.right, buf.peak_db);
        assert!(
            buf.loop_seam_diff < 0.02,
            "BGM {name} seamless loop seam degraded: {}",
            buf.loop_seam_diff
        );
        bgm_count += 1;
    }

    let mut sfx_count = 0usize;
    for entry in std::fs::read_dir(&sfx_dir).expect("read sfx dir") {
        let p = entry.expect("sfx entry").path();
        if p.extension().and_then(|s| s.to_str()) != Some("yaml") {
            continue;
        }
        let raw = std::fs::read_to_string(&p).expect("read sfx yaml");
        let bp = parse_yaml(&raw).expect("parse sfx yaml");
        let buf = synthesize_audio_blueprint(&bp, 0).expect("synth sfx");
        let name = p.file_name().unwrap().to_string_lossy();
        assert_clean_audio(&name, &buf.left, &buf.right, buf.peak_db);
        sfx_count += 1;
    }

    assert!(bgm_count >= 7, "Expected >= 7 BGM blueprints, verified {bgm_count}");
    assert!(sfx_count >= 31, "Expected >= 31 SFX blueprints, verified {sfx_count}");
}
