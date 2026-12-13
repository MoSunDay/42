//! Feature-gated pure-Rust DynaReason inference runtime & `BattlePolicy` integration (`dynareason-policy`).
//!
//! Strictly compiled out on default and `wasm32-unknown-unknown` builds (zero extra crate
//! dependencies and zero WASM binary size overhead). Shares one immutable frozen `core.safetensors`
//! and one lock-free-read RCU `DynamicKbSlot` (`kb_vN.dkw` / `.dkwp`) across 1,000+ concurrent agents.

pub mod codec;
pub mod forward;
mod gemm;
pub mod hash;
pub mod hotswap;
pub mod math;
pub mod policy;
mod tier1_head;
pub mod view_bridge;
pub mod weights;

pub use codec::{
    f16_bits_to_f32, CoreManifest, DkwHeader, DkwpHeader, ModelCfg, ARCH_VERSION, SYM_DIM,
};
pub use forward::{DynaReasonEngine, EpisodeFastWeights, TurnInputs, TurnOutput};
pub use hash::{blake2b_512, pool_sym_vec, sha256_hex, sym_vec};
pub use hotswap::{DynamicKbSlot, FileKbWatcher, HotSwapResult};
pub use policy::{
    DynaReasonMetrics, DynaReasonPolicy, DynaReasonPolicyConfig, DynaReasonTelemetry,
};
pub use view_bridge::{extract_partial_view_turn, update_fast_weights_from_events, ExtractedViewTurn};
pub use weights::{
    apply_dkwp_patch_bytes, load_and_verify_core, load_and_verify_dkw_bytes,
    load_and_verify_dkw_file, KbWeights, LoadedCoreParams,
};
