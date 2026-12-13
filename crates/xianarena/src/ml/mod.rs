//! Machine-learning semantic tokenization, tensor export, and neural inference interfaces (`ml`).
//!
//! Modular architecture across Initiatives 05–07:
//! - `tokenizer`: Versioned cross-patch Rust/Python Entity-Skill semantic tokenizer (`v1`),
//!   action-index encoder/decoder, Golden Vector parity harness, and compact binary tensor exporter.
//! - `inference`: Pure-Rust zero-dependency `XAMODEL1` (FP32/FP16/INT8) runtime & `BattlePolicy`
//!   adapter supporting both direct 10-unit AR decoding and neural macro reranking.
//! - `skill_eval`: 16-probe Human+Pet mechanics understanding suite, unseen ±15% `BalancePatch`
//!   zero-shot transfer & blind-ID ablation benchmark, and Entity↔Skill attention/counterfactual diagnostics.
//! - `vec_env`: High-throughput Rayon-parallel vectorized 10v10 environment engine & `XAVEC001`
//!   binary IPC server with Domain Randomization & hot-swappable opponents for Self-Play RL.

pub mod external_h2h;
pub mod external_mcts;
pub mod external_policy;
pub mod inference;
pub mod item_vocab;
pub mod skill_eval;
pub mod tokenizer;
pub mod vec_env;

pub use external_h2h::evaluate_external_h2h_crn;
pub use external_mcts::ExternalNeuralMctsPolicy;
pub use external_policy::ExternalHttpPolicy;
pub use inference::{
    evaluate_neural_h2h_crn, BackboneFeatures, NeuralCombatPolicy, NeuralH2hReport,
    NeuralPolicyMode, XamodelConfig, XamodelRuntime,
};
pub use item_vocab::{
    ItemSemanticEntry, ItemSemanticVocab, ITEM_SEMANTIC_DIM, ITEM_VOCAB_SCHEMA_VERSION,
};
pub use skill_eval::{
    build_blind_id_catalog_flat, build_unseen_transfer_patches, run_interpretability_diagnostics,
    run_skill_and_patch_transfer_benchmark, CounterfactualProbeResult, EntityAttentionProfile,
    EntityAttentionTopSkill, InterpretabilityReport, PatchTransferResult, SkillProbeResult,
    SkillTransferBenchmarkReport,
};
pub use vec_env::{
    DomainRandConfig, VecBattleEnvManager, VecEnvConfig, VecOpponentKind, VecStepBatch,
    VEC_ENV_MAGIC, VEC_FRAME_MAGIC,
};
pub use tokenizer::{
    encode_omniscient, encode_partial_obs, entity_idx_to_unit_ref,
    export_teacher_shards_to_tensors, unit_ref_to_entity_idx, EncodedActionIndex,
    EncodedStateTensors, GoldenTensorBundle, SemanticCatalog, SemanticCatalogEntry,
    TensorExportReport, AUX_TARGET_DIM, BENCH_DIM, ENTITY_DIM, GLOBAL_DIM, MAX_BENCH_TOKENS,
    MAX_SOFT_POLICY_K, NUM_ENTITY_TOKENS, SEMANTIC_DIM, TOKENIZER_SCHEMA_VERSION,
};
