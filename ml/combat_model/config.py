"""Configuration presets, parameter budget & RTX 4060 Ti 8GB VRAM estimators."""

from __future__ import annotations

from dataclasses import asdict, dataclass
from typing import Any, Dict


@dataclass(frozen=True)
class CombatModelConfig:
    """Hyperparameters for `EntitySkillCombatNet` / `NumpyCombatModel`."""

    # Input tokenizer contract (TOKENIZER_SCHEMA_VERSION = 1)
    schema_version: int = 1
    global_dim: int = 16
    num_entities: int = 20
    entity_dim: int = 64
    num_bench: int = 10
    bench_dim: int = 16
    catalog_size: int = 77
    semantic_dim: int = 48
    aux_dim: int = 6
    num_ally_units: int = 10

    # Transformer backbone geometry
    d_model: int = 256
    n_heads: int = 8
    n_entity_layers: int = 4
    n_cross_layers: int = 2
    ffn_dim: int = 512
    dropout: float = 0.0

    @classmethod
    def production(cls) -> "CombatModelConfig":
        """Target ~5.0M-param architecture tailored for RTX 4060 Ti 8GB & <10ms CPU ONNX."""
        return cls(
            d_model=256,
            n_heads=8,
            n_entity_layers=4,
            n_cross_layers=2,
            ffn_dim=768,
            dropout=0.05,
        )

    @classmethod
    def lite(cls) -> "CombatModelConfig":
        """Compact ~160K-param CPU-realtime / pure-Rust inference architecture."""
        return cls(
            d_model=64,
            n_heads=4,
            n_entity_layers=2,
            n_cross_layers=1,
            ffn_dim=128,
            dropout=0.0,
        )

    @classmethod
    def micro(cls) -> "CombatModelConfig":
        """Ultra-fast ~45K-param architecture for instant CI gradient & overfit checks."""
        return cls(
            d_model=32,
            n_heads=2,
            n_entity_layers=1,
            n_cross_layers=1,
            ffn_dim=64,
            dropout=0.0,
        )

    def to_dict(self) -> Dict[str, Any]:
        return asdict(self)

    @classmethod
    def from_dict(cls, data: Dict[str, Any]) -> "CombatModelConfig":
        return cls(**data)

    def estimate_parameter_count(self) -> int:
        """Analytically compute exact total learnable scalar parameters."""
        d = self.d_model
        ff = self.ffn_dim
        total = 0

        # Input projections (entity, bench, global, catalog, omni_entity)
        total += (self.entity_dim + 1) * d
        total += (self.bench_dim + 1) * d
        total += (self.global_dim + 1) * d
        total += (self.semantic_dim + 1) * d
        total += (self.entity_dim + 1) * d  # omniscient critic entity encoder

        # Learned positional/role embeddings (31 scene tokens)
        total += (1 + self.num_entities + self.num_bench) * d

        # Entity self-attention blocks: LN1 + QKV + O + LN2 + FFN1 + FFN2
        block_params = (2 * d) + (4 * d * d + 4 * d) + (2 * d) + (2 * d * ff + ff + d)
        total += self.n_entity_layers * block_params

        # Entity <-> Skill Cross-Attention blocks
        cross_params = (2 * d) + (4 * d * d + 4 * d) + (2 * d) + (2 * d * ff + ff + d)
        total += self.n_cross_layers * cross_params

        # Omniscient Critic encoder block (1 lightweight self-attention + value MLP)
        total += block_params
        total += (d + 1) * (d // 2) + (d // 2 + 1) * 1

        # Partial Value head + Aux head + 20-unit Speed-Order Aux head (training-only)
        total += (d + 1) * (d // 2) + (d // 2 + 1) * 1
        total += (d + 1) * (d // 2) + (d // 2 + 1) * self.aux_dim
        total += (d + 1) * 1  # spd_fc: per-entity normalized speed rank predictor

        # 10-Unit Autoregressive Coordination + Pointer Skill & Target Heads
        # coord_proj: [h_coord, skill_emb, tgt_emb] -> d
        total += (3 * d + 1) * d
        # skill pointer query: [unit_h, global_h, h_coord] -> d
        total += (3 * d + 1) * d
        # skill pointer key proj: d -> d
        total += (d + 1) * d
        # target pointer query: [unit_h, h_coord, chosen_skill_emb] -> d
        total += (3 * d + 1) * d
        # target pointer key proj: d -> d
        total += (d + 1) * d

        return int(total)

    def estimate_gpu_vram_mb(self, batch_size: int = 64, amp_fp16: bool = True) -> float:
        """Estimate peak PyTorch training VRAM (weights + AdamW states + activations) in MiB."""
        params = self.estimate_parameter_count()
        # Master fp32 weights (4B) + grads (4B) + Adam m,v (8B) + fp16 cast (2B if amp)
        bytes_per_param = 18.0 if amp_fp16 else 16.0
        state_bytes = params * bytes_per_param

        # Activations across (31 scene tokens + 77 catalog tokens + 10 AR steps)
        seq_len = 1 + self.num_entities + self.num_bench
        act_elem_bytes = 2.0 if amp_fp16 else 4.0
        layer_acts = (
            batch_size
            * (self.n_entity_layers + self.n_cross_layers + 1)
            * (seq_len * self.d_model * 6 + self.n_heads * seq_len * max(seq_len, self.catalog_size) * 2)
            * act_elem_bytes
        )
        ar_acts = batch_size * self.num_ally_units * (self.d_model * 8 + self.catalog_size + self.num_entities) * act_elem_bytes
        cuda_workspace = 384.0 * 1024 * 1024  # cuBLAS / allocator overhead
        return (state_bytes + layer_acts + ar_acts + cuda_workspace) / (1024.0 * 1024.0)
