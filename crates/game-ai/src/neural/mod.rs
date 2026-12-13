//! Feature-gated pure-Rust low-latency neural combat inference backend (`neural-runtime` / `neural-onnx`).
//!
//! Completely compiled out on default & `wasm32` client builds (zero extra crate dependencies and
//! zero binary size growth), while giving `game-server`, `agent-fleet`, and `xianarena` a sub-1ms
//! KV-cached, hot-reloadable, dynamically micro-batched `BattlePolicy` backend.

pub mod catalog;
pub mod runtime;

pub use catalog::{
    extract_live_partial_tensors, unit_ref_to_entity_idx, LivePartialTensors,
    NeuralSemanticCatalog, BENCH_DIM, ENTITY_DIM, GLOBAL_DIM, MAX_BENCH_TOKENS, NUM_ENTITY_TOKENS,
    SEMANTIC_DIM,
};
pub use runtime::{
    BatchInferenceItem, BatchInferenceResult, CachedCatalogKv, DynamicMicroBatcher,
    HotReloadableNeuralPolicy, LoadedModelSlot, NeuralBackboneOutput, NeuralBattlePolicy,
    NeuralInferenceMetrics, NeuralModelConfig, NeuralModelMetadata, NeuralModelRuntime,
    NeuralPolicyConfig, NeuralRuntimeError, QuantizationMode,
};
