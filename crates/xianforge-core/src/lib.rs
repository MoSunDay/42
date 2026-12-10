//! `xianforge-core` — Zero-filesystem, WASM-compatible pure Rust procedural engine for 《仙盟问道》.
//!
//! Provides declarative YAML/JSON parsing, parametric 3D->2.5D IR & FK skeletal animation builders,
//! procedural Guofeng 9-Slice UI texture generation, zero-sample physical-modeling audio DSP synthesis,
//! and 2.5D isometric walkability grid + BFS pathfinding.

#![allow(dead_code)]

pub mod audio;
pub mod builders;
pub mod core;
pub mod image;
pub mod maps_core;
pub mod ui_gen;

pub use crate::audio::{synthesize_audio_blueprint, AudioBuffer};
pub use crate::builders::compile_procedural_blueprint;
pub use crate::core::blueprint::resolve_blueprint_in_memory;
pub use crate::core::data::{parse_json, parse_yaml, Value};
pub use crate::core::ir::AssetModel;
pub use crate::core::palette::{rarity_palette, RarityPalette};
pub use crate::image::RgbaImage;
pub use crate::maps_core::{analyze_map_connectivity, find_walkable_path, MapData};
pub use crate::ui_gen::generate_xianmeng_ui_components;
