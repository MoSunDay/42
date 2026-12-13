"""XianArena ML package: cross-patch semantic tokenizer, neural architectures & RL training."""

from .tokenizer import (
    AUX_TARGET_DIM,
    BENCH_DIM,
    ENTITY_DIM,
    GLOBAL_DIM,
    MAX_BENCH_TOKENS,
    MAX_SOFT_POLICY_K,
    NUM_ENTITY_TOKENS,
    SEMANTIC_DIM,
    TOKENIZER_SCHEMA_VERSION,
    EncodedStateTensors,
    SemanticCatalog,
    SemanticCatalogEntry,
    encode_omniscient,
    encode_partial_obs,
    load_exported_tensor_dataset,
    verify_golden_bundle,
)

__all__ = [
    "TOKENIZER_SCHEMA_VERSION",
    "GLOBAL_DIM",
    "NUM_ENTITY_TOKENS",
    "ENTITY_DIM",
    "MAX_BENCH_TOKENS",
    "BENCH_DIM",
    "SEMANTIC_DIM",
    "MAX_SOFT_POLICY_K",
    "AUX_TARGET_DIM",
    "SemanticCatalogEntry",
    "SemanticCatalog",
    "EncodedStateTensors",
    "encode_partial_obs",
    "encode_omniscient",
    "verify_golden_bundle",
    "load_exported_tensor_dataset",
]
