//! Declarative Pure Rust Guofeng Physical-Modeling Audio Engine (zero samples, zero fs, WASM-compatible).

pub mod composer;
pub mod dsp_primitives;
pub mod instruments;
pub mod sfx_catalog;

pub use composer::{synthesize_audio_blueprint, AudioBuffer};
pub use dsp_primitives::{
    apply_adsr_envelope, apply_biquad_filter, apply_haas_stereo_width, measure_band_energy,
    parse_adsr_spec, parse_biquad_spec, remove_dc_offset, synth_sub_boom, synth_transient_crack,
    true_peak_limit_stereo, AdsrSpec, BiquadMode, BiquadSpec, BiquadState, SubBoomParams,
    TransientCrackParams, TRUE_PEAK_CEILING_DB, TRUE_PEAK_CEILING_LINEAR,
};
pub use instruments::{render_instrument_note, NoteParams, SAMPLE_RATE};
pub use sfx_catalog::{
    resolve_artifact_sfx, resolve_mechanism_sfx, resolve_star_tier_sfx, resolve_three_beat_audio, resolve_vfx_sfx,
    resolve_weapon_swing_sfx, ThreeBeatAudioPlan, ALL_CANONICAL_SFX_IDS,
};

pub const ALL_SFX_LAYER_TYPES: &[&str] = &[
    "sweep",
    "noise_burst",
    "wind_whoosh",
    "bell_modal",
    "pluck",
    "impact",
    "chime_arp",
    "sub_boom",
    "transient_crack",
    "gong",
    "dizi",
    "xiao",
    "muyu",
    "bell",
    "guzheng",
    "pipa",
    "guqin",
    "pad",
];

pub const ALL_INSTRUMENTS: &[&str] = &[
    "guzheng", "pipa", "guqin", "dizi", "xiao", "bianzhong", "bell", "tanggu", "muyu", "gong",
    "pad", "wind",
];

pub const ALL_SCALES: &[&str] = &[
    "pentatonic_gong",
    "pentatonic_shang",
    "pentatonic_jue",
    "pentatonic_zhi",
    "pentatonic_yu",
    "major",
    "minor",
];
