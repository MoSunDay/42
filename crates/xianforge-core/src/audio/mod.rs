//! Declarative Pure Rust Guofeng Physical-Modeling Audio Engine (zero samples, zero fs, WASM-compatible).

pub mod composer;
pub mod instruments;

pub use composer::{synthesize_audio_blueprint, AudioBuffer};
pub use instruments::{render_instrument_note, NoteParams, SAMPLE_RATE};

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
