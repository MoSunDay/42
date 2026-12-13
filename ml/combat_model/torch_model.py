"""Canonical PyTorch `nn.Module` implementation of `EntitySkillCombatNet`.

Shares 1:1 tensor equations and `XAMODEL1` parameter names with `numpy_model.NumpyCombatModel`,
targeting RTX 4060 Ti (8GB VRAM) mixed-precision training and `< 10ms` CPU ONNX inference.

Gracefully degrades when `torch` is absent on lean CPU-only hosts (`TORCH_AVAILABLE = False`),
allowing `numpy_model.py` and `weights_io.py` to execute all tests 100% offline.
"""

from __future__ import annotations

import math
from pathlib import Path
from typing import Dict, Optional, Tuple

import numpy as np

from .config import CombatModelConfig
from .weights_io import load_xamodel, save_xamodel

try:
    import torch
    import torch.nn as nn
    import torch.nn.functional as F

    TORCH_AVAILABLE = True
except ImportError:  # pragma: no cover - CPU-only host without PyTorch
    torch = None  # type: ignore[assignment]
    nn = None  # type: ignore[assignment]
    F = None  # type: ignore[assignment]
    TORCH_AVAILABLE = False


if TORCH_AVAILABLE:

    class _MultiHeadAttn(nn.Module):
        def __init__(self, d_model: int, n_heads: int) -> None:
            super().__init__()
            assert d_model % n_heads == 0
            self.d_model = d_model
            self.n_heads = n_heads
            self.head_dim = d_model // n_heads
            self.wq = nn.Linear(d_model, d_model)
            self.wk = nn.Linear(d_model, d_model)
            self.wv = nn.Linear(d_model, d_model)
            self.wo = nn.Linear(d_model, d_model)

        def forward(self, q_in: "torch.Tensor", kv_in: "torch.Tensor") -> "torch.Tensor":
            b, sq, d = q_in.shape
            sk = kv_in.shape[1]
            q = self.wq(q_in).view(b, sq, self.n_heads, self.head_dim).transpose(1, 2)
            k = self.wk(kv_in).view(b, sk, self.n_heads, self.head_dim).transpose(1, 2)
            v = self.wv(kv_in).view(b, sk, self.n_heads, self.head_dim).transpose(1, 2)
            scores = torch.matmul(q, k.transpose(-2, -1)) / math.sqrt(float(self.head_dim))
            attn = torch.softmax(scores, dim=-1)
            ctx = torch.matmul(attn, v).transpose(1, 2).contiguous().view(b, sq, d)
            return self.wo(ctx)

    class _TransformerBlock(nn.Module):
        def __init__(self, d_model: int, n_heads: int, ffn_dim: int, dropout: float = 0.0) -> None:
            super().__init__()
            self.ln1 = nn.LayerNorm(d_model)
            self.attn = _MultiHeadAttn(d_model, n_heads)
            self.ln2 = nn.LayerNorm(d_model)
            self.ff1 = nn.Linear(d_model, ffn_dim)
            self.ff2 = nn.Linear(ffn_dim, d_model)
            self.drop = nn.Dropout(dropout) if dropout > 0.0 else nn.Identity()

        def forward(
            self, x: "torch.Tensor", kv_override: Optional["torch.Tensor"] = None
        ) -> "torch.Tensor":
            x_n = self.ln1(x)
            kv = x_n if kv_override is None else kv_override
            h = x + self.drop(self.attn(x_n, kv))
            ff = self.ff2(F.gelu(self.ff1(self.ln2(h)), approximate="tanh"))
            return h + self.drop(ff)

    class EntitySkillCombatNet(nn.Module):
        """Entity-Skill Cross-Attention Transformer + 10-Unit AR Pointer Policy + CTDE Critic."""

        def __init__(self, config: CombatModelConfig) -> None:
            super().__init__()
            self.config = config
            d = config.d_model
            ff = config.ffn_dim

            # PartialObs input projections
            self.ent_proj = nn.Linear(config.entity_dim, d)
            self.bench_proj = nn.Linear(config.bench_dim, d)
            self.glob_proj = nn.Linear(config.global_dim, d)
            self.cat_proj = nn.Linear(config.semantic_dim, d)
            self.pos_emb = nn.Parameter(
                torch.randn(1 + config.num_entities + config.num_bench, d) * 0.02
            )

            self.ent_blks = nn.ModuleList(
                [
                    _TransformerBlock(d, config.n_heads, ff, config.dropout)
                    for _ in range(config.n_entity_layers)
                ]
            )
            self.cross_blks = nn.ModuleList(
                [
                    _TransformerBlock(d, config.n_heads, ff, config.dropout)
                    for _ in range(config.n_cross_layers)
                ]
            )

            # 10-Unit Autoregressive Coordination + Pointer Policy Heads
            self.coord_proj = nn.Linear(3 * d, d)
            self.skill_q = nn.Linear(3 * d, d)
            self.skill_k = nn.Linear(d, d)
            self.tgt_q = nn.Linear(3 * d, d)
            self.tgt_k = nn.Linear(d, d)

            # Partial Value + Aux Mechanics Comprehension Heads
            self.vp_fc1 = nn.Linear(d, d // 2)
            self.vp_fc2 = nn.Linear(d // 2, 1)
            self.aux_fc1 = nn.Linear(d, d // 2)
            self.aux_fc2 = nn.Linear(d // 2, config.aux_dim)
            self.spd_fc = nn.Linear(d, 1)

            # Strictly isolated CTDE Omniscient Critic branch
            self.omni_ent_proj = nn.Linear(config.entity_dim, d)
            self.omni_blk = _TransformerBlock(d, config.n_heads, ff, config.dropout)
            self.vo_fc1 = nn.Linear(d, d // 2)
            self.vo_fc2 = nn.Linear(d // 2, 1)

        @staticmethod
        def masked_softmax(logits: "torch.Tensor", legal_mask: "torch.Tensor") -> "torch.Tensor":
            valid = legal_mask > 0.5
            safe = torch.where(valid, logits, torch.full_like(logits, -1e9))
            probs = torch.softmax(safe, dim=-1)
            probs = torch.where(valid, probs, torch.zeros_like(probs))
            denom = probs.sum(dim=-1, keepdim=True)
            return torch.where(denom > 0.0, probs / denom.clamp_min(1e-12), torch.zeros_like(probs))

        def encode_partial_scene(
            self,
            global_ctx: "torch.Tensor",
            partial_entities: "torch.Tensor",
            bench_pets: "torch.Tensor",
            semantic_catalog: "torch.Tensor",
        ) -> Tuple["torch.Tensor", "torch.Tensor", "torch.Tensor"]:
            b = global_ctx.shape[0]
            scene = (
                torch.cat(
                    [
                        self.glob_proj(global_ctx).unsqueeze(1),
                        self.ent_proj(partial_entities),
                        self.bench_proj(bench_pets),
                    ],
                    dim=1,
                )
                + self.pos_emb.unsqueeze(0)
            )
            cat_tok = self.cat_proj(semantic_catalog)  # [C, D]
            cat_batch = cat_tok.unsqueeze(0).expand(b, -1, -1)

            h = scene
            for blk in self.ent_blks:
                h = blk(h)
            for blk in self.cross_blks:
                h = blk(h, kv_override=cat_batch)
            return h[:, 0, :], h[:, 1 : 1 + self.config.num_entities, :], cat_tok

        def forward_omniscient_critic(
            self, omniscient_entities: "torch.Tensor"
        ) -> "torch.Tensor":
            h = self.omni_blk(self.omni_ent_proj(omniscient_entities))
            pooled = h.mean(dim=1)
            return torch.tanh(
                self.vo_fc2(F.gelu(self.vo_fc1(pooled), approximate="tanh")).squeeze(-1)
            )

        def forward(
            self,
            global_ctx: "torch.Tensor",
            partial_entities: "torch.Tensor",
            bench_pets: "torch.Tensor",
            semantic_catalog: "torch.Tensor",
            legal_catalog_mask: "torch.Tensor",
            legal_target_mask: "torch.Tensor",
            omniscient_entities: Optional["torch.Tensor"] = None,
            teacher_cat: Optional["torch.Tensor"] = None,
            teacher_tgt: Optional["torch.Tensor"] = None,
        ) -> Dict[str, "torch.Tensor"]:
            b = global_ctx.shape[0]
            d = self.config.d_model
            scale = 1.0 / math.sqrt(float(d))
            device = global_ctx.device

            global_h, entity_h, cat_tok = self.encode_partial_scene(
                global_ctx, partial_entities, bench_pets, semantic_catalog
            )
            skill_keys = self.skill_k(cat_tok)
            tgt_keys = self.tgt_k(entity_h)

            v_partial = torch.tanh(
                self.vp_fc2(F.gelu(self.vp_fc1(global_h), approximate="tanh")).squeeze(-1)
            )
            aux_pred = self.aux_fc2(F.gelu(self.aux_fc1(global_h), approximate="tanh"))
            spd_pred = self.spd_fc(entity_h).squeeze(-1)

            ally_spd = partial_entities[:, :10, 24]
            ally_alive = partial_entities[:, :10, 3] > 0.5
            slot_tie = torch.arange(10, device=device, dtype=ally_spd.dtype).unsqueeze(0) * 1e-4
            sort_key = torch.where(ally_alive, -ally_spd, torch.full_like(ally_spd, 10.0)) + slot_tie
            order = torch.argsort(sort_key, dim=1)

            skill_logits_all = torch.zeros(b, 10, self.config.catalog_size, device=device)
            skill_probs_all = torch.zeros(b, 10, self.config.catalog_size, device=device)
            tgt_logits_all = torch.zeros(b, 10, self.config.num_entities, device=device)
            tgt_probs_all = torch.zeros(b, 10, self.config.num_entities, device=device)
            h_coord = torch.zeros(b, d, device=device)
            batch_idx = torch.arange(b, device=device)

            for step in range(10):
                slot = order[:, step]
                unit_h = entity_h[batch_idx, slot]
                alive_step = ally_alive[batch_idx, slot]

                q_s = self.skill_q(torch.cat([unit_h, global_h, h_coord], dim=-1))
                s_logits = torch.matmul(q_s, skill_keys.t()) * scale
                s_probs = self.masked_softmax(s_logits, legal_catalog_mask[batch_idx, slot])
                c_idx = (
                    teacher_cat[batch_idx, slot]
                    if teacher_cat is not None
                    else torch.argmax(s_probs, dim=-1)
                )
                chosen_skill_emb = cat_tok[c_idx]

                q_t = self.tgt_q(torch.cat([unit_h, h_coord, chosen_skill_emb], dim=-1))
                t_logits = torch.einsum("bd,bed->be", q_t, tgt_keys) * scale
                t_probs = self.masked_softmax(t_logits, legal_target_mask[batch_idx, slot])
                t_idx = (
                    teacher_tgt[batch_idx, slot]
                    if teacher_tgt is not None
                    else torch.argmax(t_probs, dim=-1)
                )
                chosen_tgt_emb = entity_h[batch_idx, t_idx]

                next_coord = torch.tanh(
                    self.coord_proj(torch.cat([h_coord, chosen_skill_emb, chosen_tgt_emb], dim=-1))
                )
                h_coord = torch.where(alive_step.unsqueeze(-1), next_coord, h_coord)

                skill_logits_all[batch_idx, slot] = s_logits
                skill_probs_all[batch_idx, slot] = s_probs
                tgt_logits_all[batch_idx, slot] = t_logits
                tgt_probs_all[batch_idx, slot] = t_probs

            out = {
                "skill_logits": skill_logits_all,
                "skill_probs": skill_probs_all,
                "target_logits": tgt_logits_all,
                "target_probs": tgt_probs_all,
                "value_partial": v_partial,
                "aux_pred": aux_pred,
                "spd_pred": spd_pred,
            }
            if omniscient_entities is not None:
                out["value_omni"] = self.forward_omniscient_critic(omniscient_entities)
            return out

        def export_xamodel_dict(self) -> Dict[str, np.ndarray]:
            """Convert PyTorch weights to exact `XAMODEL1` / `NumpyCombatModel` parameter keys."""
            out: Dict[str, np.ndarray] = {}

            def put_lin(prefix: str, mod: "nn.Linear") -> None:
                out[f"{prefix}.W"] = mod.weight.detach().cpu().numpy().T.astype(np.float32)
                out[f"{prefix}.b"] = mod.bias.detach().cpu().numpy().astype(np.float32)

            def put_ln(prefix: str, mod: "nn.LayerNorm") -> None:
                out[f"{prefix}.g"] = mod.weight.detach().cpu().numpy().astype(np.float32)
                out[f"{prefix}.b"] = mod.bias.detach().cpu().numpy().astype(np.float32)

            def put_blk(prefix: str, blk: "_TransformerBlock") -> None:
                put_ln(f"{prefix}.ln1", blk.ln1)
                put_lin(f"{prefix}.wq", blk.attn.wq)
                put_lin(f"{prefix}.wk", blk.attn.wk)
                put_lin(f"{prefix}.wv", blk.attn.wv)
                put_lin(f"{prefix}.wo", blk.attn.wo)
                put_ln(f"{prefix}.ln2", blk.ln2)
                put_lin(f"{prefix}.ff1", blk.ff1)
                put_lin(f"{prefix}.ff2", blk.ff2)

            put_lin("ent_proj", self.ent_proj)
            put_lin("bench_proj", self.bench_proj)
            put_lin("glob_proj", self.glob_proj)
            put_lin("cat_proj", self.cat_proj)
            out["pos_emb"] = self.pos_emb.detach().cpu().numpy().astype(np.float32)
            for i, blk in enumerate(self.ent_blks):
                put_blk(f"ent_blk.{i}", blk)
            for i, blk in enumerate(self.cross_blks):
                put_blk(f"cross_blk.{i}", blk)
            put_lin("coord_proj", self.coord_proj)
            put_lin("skill_q", self.skill_q)
            put_lin("skill_k", self.skill_k)
            put_lin("tgt_q", self.tgt_q)
            put_lin("tgt_k", self.tgt_k)
            put_lin("vp_fc1", self.vp_fc1)
            put_lin("vp_fc2", self.vp_fc2)
            put_lin("aux_fc1", self.aux_fc1)
            put_lin("aux_fc2", self.aux_fc2)
            put_lin("spd_fc", self.spd_fc)
            put_lin("omni_ent_proj", self.omni_ent_proj)
            put_blk("omni_blk", self.omni_blk)
            put_lin("vo_fc1", self.vo_fc1)
            put_lin("vo_fc2", self.vo_fc2)
            return out

        def save_to_xamodel(self, path: Path | str, quant: str = "fp32") -> Path:
            return save_xamodel(path, self.config, self.export_xamodel_dict(), quant=quant)

        @classmethod
        def load_from_xamodel(cls, path: Path | str) -> "EntitySkillCombatNet":
            cfg, weights, _ = load_xamodel(path)
            model = cls(cfg)
            with torch.no_grad():
                def load_lin(prefix: str, mod: "nn.Linear") -> None:
                    mod.weight.copy_(torch.from_numpy(weights[f"{prefix}.W"].T))
                    mod.bias.copy_(torch.from_numpy(weights[f"{prefix}.b"]))

                def load_ln(prefix: str, mod: "nn.LayerNorm") -> None:
                    mod.weight.copy_(torch.from_numpy(weights[f"{prefix}.g"]))
                    mod.bias.copy_(torch.from_numpy(weights[f"{prefix}.b"]))

                def load_blk(prefix: str, blk: "_TransformerBlock") -> None:
                    load_ln(f"{prefix}.ln1", blk.ln1)
                    load_lin(f"{prefix}.wq", blk.attn.wq)
                    load_lin(f"{prefix}.wk", blk.attn.wk)
                    load_lin(f"{prefix}.wv", blk.attn.wv)
                    load_lin(f"{prefix}.wo", blk.attn.wo)
                    load_ln(f"{prefix}.ln2", blk.ln2)
                    load_lin(f"{prefix}.ff1", blk.ff1)
                    load_lin(f"{prefix}.ff2", blk.ff2)

                load_lin("ent_proj", model.ent_proj)
                load_lin("bench_proj", model.bench_proj)
                load_lin("glob_proj", model.glob_proj)
                load_lin("cat_proj", model.cat_proj)
                model.pos_emb.copy_(torch.from_numpy(weights["pos_emb"]))
                for i, blk in enumerate(model.ent_blks):
                    load_blk(f"ent_blk.{i}", blk)
                for i, blk in enumerate(model.cross_blks):
                    load_blk(f"cross_blk.{i}", blk)
                load_lin("coord_proj", model.coord_proj)
                load_lin("skill_q", model.skill_q)
                load_lin("skill_k", model.skill_k)
                load_lin("tgt_q", model.tgt_q)
                load_lin("tgt_k", model.tgt_k)
                load_lin("vp_fc1", model.vp_fc1)
                load_lin("vp_fc2", model.vp_fc2)
                load_lin("aux_fc1", model.aux_fc1)
                load_lin("aux_fc2", model.aux_fc2)
                load_lin("spd_fc", model.spd_fc)
                load_lin("omni_ent_proj", model.omni_ent_proj)
                load_blk("omni_blk", model.omni_blk)
                load_lin("vo_fc1", model.vo_fc1)
                load_lin("vo_fc2", model.vo_fc2)
            return model

else:

    class EntitySkillCombatNet:  # type: ignore[no-redef]
        """Stub raised only if explicitly instantiated without PyTorch installed."""

        def __init__(self, config: CombatModelConfig) -> None:
            raise ImportError(
                "PyTorch (`torch`) is not installed in this Python environment; "
                "use `ml.combat_model.NumpyCombatModel` for offline CPU training/testing."
            )
