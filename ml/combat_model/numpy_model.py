"""Pure-NumPy Vectorized Entity-Skill Cross-Attention Transformer + 10-Unit AR Pointer Policy.

Implements the exact same architecture, parameter names, and `XAMODEL1` weight schema as
`torch_model.EntitySkillCombatNet`, with full analytical backpropagation and AdamW so every
forward, backward, masked-gradient, CTDE zero-leakage, pretraining, and RL loop runs 100%
offline on CPU+NumPy hosts.
"""

from __future__ import annotations

import math
from typing import Dict, List, Optional, Tuple

import numpy as np

from .config import CombatModelConfig


def _gelu(x: np.ndarray) -> np.ndarray:
    c = math.sqrt(2.0 / math.pi)
    return 0.5 * x * (1.0 + np.tanh(c * (x + 0.044715 * (x ** 3))))


def _gelu_grad(x: np.ndarray, dy: np.ndarray) -> np.ndarray:
    c = math.sqrt(2.0 / math.pi)
    x3 = x ** 3
    u = c * (x + 0.044715 * x3)
    th = np.tanh(u)
    sech2 = 1.0 - th * th
    du = c * (1.0 + 3.0 * 0.044715 * (x * x))
    return dy * (0.5 * (1.0 + th) + 0.5 * x * sech2 * du)


def _layernorm_fwd(
    x: np.ndarray, gamma: np.ndarray, beta: np.ndarray, eps: float = 1e-5
) -> Tuple[np.ndarray, Tuple[np.ndarray, np.ndarray, np.ndarray]]:
    mean = np.mean(x, axis=-1, keepdims=True)
    var = np.var(x, axis=-1, keepdims=True)
    inv_std = 1.0 / np.sqrt(var + eps)
    x_hat = (x - mean) * inv_std
    y = x_hat * gamma + beta
    return y.astype(np.float32), (x_hat, inv_std, gamma)


def _layernorm_bwd(
    dy: np.ndarray, cache: Tuple[np.ndarray, np.ndarray, np.ndarray]
) -> Tuple[np.ndarray, np.ndarray, np.ndarray]:
    x_hat, inv_std, gamma = cache
    axes = tuple(range(dy.ndim - 1))
    dgamma = np.sum(dy * x_hat, axis=axes)
    dbeta = np.sum(dy, axis=axes)
    dx_hat = dy * gamma
    d = x_hat.shape[-1]
    dx = (
        inv_std
        / float(d)
        * (
            d * dx_hat
            - np.sum(dx_hat, axis=-1, keepdims=True)
            - x_hat * np.sum(dx_hat * x_hat, axis=-1, keepdims=True)
        )
    )
    return dx, dgamma, dbeta


def _linear_fwd(x: np.ndarray, w: np.ndarray, b: np.ndarray) -> np.ndarray:
    return (x @ w + b).astype(np.float32)


def _linear_bwd(
    dy: np.ndarray, x: np.ndarray, w: np.ndarray
) -> Tuple[np.ndarray, np.ndarray, np.ndarray]:
    x_2d = x.reshape(-1, x.shape[-1])
    dy_2d = dy.reshape(-1, dy.shape[-1])
    dw = x_2d.T @ dy_2d
    db = np.sum(dy_2d, axis=0)
    dx = (dy_2d @ w.T).reshape(x.shape)
    return dx, dw, db


def _apply_scope_target_mask(
    semantic_catalog: np.ndarray,  # [C, 48]
    cat_idx: np.ndarray,  # [B] int
    actor_slot: np.ndarray,  # [B] int in 0..10
    base_tgt_mask: np.ndarray,  # [B, 20] float32
) -> np.ndarray:
    """Restrict union target mask to the chosen skill's exact TargetScope (Self / Enemy / Ally)."""
    b = cat_idx.shape[0]
    cat_f = semantic_catalog[cat_idx]  # [B, 48]
    is_self = cat_f[:, 16] > 0.5
    is_enemy = np.any(cat_f[:, 17:20] > 0.5, axis=-1)
    is_ally = np.any(cat_f[:, 20:24] > 0.5, axis=-1)

    scope_m = np.ones((b, 20), dtype=np.float32)
    bidx = np.arange(b)
    if np.any(is_self):
        self_m = np.zeros((b, 20), dtype=np.float32)
        self_m[bidx, actor_slot] = 1.0
        scope_m = np.where(is_self[:, None], self_m, scope_m)
    if np.any(is_enemy):
        en_m = np.zeros((1, 20), dtype=np.float32)
        en_m[0, 10:20] = 1.0
        scope_m = np.where(is_enemy[:, None], en_m, scope_m)
    if np.any(is_ally):
        al_m = np.zeros((1, 20), dtype=np.float32)
        al_m[0, 0:10] = 1.0
        scope_m = np.where(is_ally[:, None], al_m, scope_m)

    narrowed = base_tgt_mask * scope_m
    has_any = np.sum(narrowed, axis=-1, keepdims=True) > 0.5
    return np.where(has_any, narrowed, base_tgt_mask).astype(np.float32)


def masked_softmax(logits: np.ndarray, legal_mask: np.ndarray) -> np.ndarray:
    """Strictly zero-probability masked softmax (`probs[mask == 0] == 0.0` identically)."""
    valid = legal_mask > 0.5
    has_any = np.any(valid, axis=-1, keepdims=True)
    safe_logits = np.where(valid, logits, -1e9)
    max_val = np.max(safe_logits, axis=-1, keepdims=True)
    exp_val = np.where(valid, np.exp(np.clip(safe_logits - max_val, -60.0, 0.0)), 0.0)
    denom = np.sum(exp_val, axis=-1, keepdims=True)
    probs = np.where(has_any & (denom > 0.0), exp_val / np.maximum(denom, 1e-12), 0.0)
    return probs.astype(np.float32)


def _mha_fwd(
    q_in: np.ndarray,
    kv_in: np.ndarray,
    wq: np.ndarray,
    bq: np.ndarray,
    wk: np.ndarray,
    bk: np.ndarray,
    wv: np.ndarray,
    bv: np.ndarray,
    wo: np.ndarray,
    bo: np.ndarray,
    n_heads: int,
) -> Tuple[np.ndarray, Dict[str, np.ndarray]]:
    """Multi-head attention supporting both self-attention (`kv_in == q_in`) and cross-attention."""
    b, sq, d = q_in.shape
    sk = kv_in.shape[1]
    hd = d // n_heads
    scale = 1.0 / math.sqrt(float(hd))

    q = (q_in @ wq + bq).reshape(b, sq, n_heads, hd).transpose(0, 2, 1, 3)
    k = (kv_in @ wk + bk).reshape(b, sk, n_heads, hd).transpose(0, 2, 1, 3)
    v = (kv_in @ wv + bv).reshape(b, sk, n_heads, hd).transpose(0, 2, 1, 3)

    scores = np.matmul(q, k.transpose(0, 1, 3, 2)) * scale  # [B, H, Sq, Sk]
    scores_shift = scores - np.max(scores, axis=-1, keepdims=True)
    exp_s = np.exp(scores_shift)
    attn = exp_s / np.sum(exp_s, axis=-1, keepdims=True)

    ctx = np.matmul(attn, v)  # [B, H, Sq, Hd]
    ctx_cat = ctx.transpose(0, 2, 1, 3).reshape(b, sq, d)
    out = (ctx_cat @ wo + bo).astype(np.float32)

    cache = {
        "q_in": q_in,
        "kv_in": kv_in,
        "q": q,
        "k": k,
        "v": v,
        "attn": attn,
        "ctx_cat": ctx_cat,
    }
    return out, cache


def _mha_bwd(
    dout: np.ndarray,
    cache: Dict[str, np.ndarray],
    wq: np.ndarray,
    wk: np.ndarray,
    wv: np.ndarray,
    wo: np.ndarray,
    n_heads: int,
) -> Tuple[np.ndarray, np.ndarray, Dict[str, np.ndarray]]:
    q_in = cache["q_in"]
    kv_in = cache["kv_in"]
    q, k, v, attn, ctx_cat = cache["q"], cache["k"], cache["v"], cache["attn"], cache["ctx_cat"]
    b, sq, d = q_in.shape
    sk = kv_in.shape[1]
    hd = d // n_heads
    scale = 1.0 / math.sqrt(float(hd))

    dctx_cat, dwo, dbo = _linear_bwd(dout, ctx_cat, wo)
    dctx = dctx_cat.reshape(b, sq, n_heads, hd).transpose(0, 2, 1, 3)

    dattn = np.matmul(dctx, v.transpose(0, 1, 3, 2))
    dv = np.matmul(attn.transpose(0, 1, 3, 2), dctx)

    # Softmax backward: dscores = attn * (dattn - sum(dattn * attn))
    dot = np.sum(dattn * attn, axis=-1, keepdims=True)
    dscores = attn * (dattn - dot) * scale

    dq = np.matmul(dscores, k)
    dk = np.matmul(dscores.transpose(0, 1, 3, 2), q)

    dq_flat = dq.transpose(0, 2, 1, 3).reshape(b, sq, d)
    dk_flat = dk.transpose(0, 2, 1, 3).reshape(b, sk, d)
    dv_flat = dv.transpose(0, 2, 1, 3).reshape(b, sk, d)

    dq_in, dwq, dbq = _linear_bwd(dq_flat, q_in, wq)
    dkv_k, dwk, dbk = _linear_bwd(dk_flat, kv_in, wk)
    dkv_v, dwv, dbv = _linear_bwd(dv_flat, kv_in, wv)

    grads = {
        "wq.W": dwq,
        "wq.b": dbq,
        "wk.W": dwk,
        "wk.b": dbk,
        "wv.W": dwv,
        "wv.b": dbv,
        "wo.W": dwo,
        "wo.b": dbo,
    }
    return dq_in, dkv_k + dkv_v, grads


class NumpyCombatModel:
    """Specialized 10v10 Entity-Skill Transformer + 10-Unit AR Pointer Policy + CTDE Critic."""

    def __init__(self, config: CombatModelConfig, seed: int = 20261818) -> None:
        self.config = config
        self.params: Dict[str, np.ndarray] = {}
        self._init_parameters(seed)

    def _init_parameters(self, seed: int) -> None:
        rng = np.random.default_rng(seed)
        c = self.config
        d = c.d_model
        ff = c.ffn_dim

        def init_lin(prefix: str, in_dim: int, out_dim: int, gain: float = 1.0) -> None:
            std = gain / math.sqrt(float(in_dim))
            self.params[f"{prefix}.W"] = rng.normal(0.0, std, size=(in_dim, out_dim)).astype(np.float32)
            self.params[f"{prefix}.b"] = np.zeros(out_dim, dtype=np.float32)

        def init_ln(prefix: str, dim: int) -> None:
            self.params[f"{prefix}.g"] = np.ones(dim, dtype=np.float32)
            self.params[f"{prefix}.b"] = np.zeros(dim, dtype=np.float32)

        def init_block(prefix: str) -> None:
            init_ln(f"{prefix}.ln1", d)
            init_lin(f"{prefix}.wq", d, d)
            init_lin(f"{prefix}.wk", d, d)
            init_lin(f"{prefix}.wv", d, d)
            init_lin(f"{prefix}.wo", d, d, gain=0.7)
            init_ln(f"{prefix}.ln2", d)
            init_lin(f"{prefix}.ff1", d, ff)
            init_lin(f"{prefix}.ff2", ff, d, gain=0.7)

        # Input projections
        init_lin("ent_proj", c.entity_dim, d)
        init_lin("bench_proj", c.bench_dim, d)
        init_lin("glob_proj", c.global_dim, d)
        init_lin("cat_proj", c.semantic_dim, d)
        self.params["pos_emb"] = rng.normal(
            0.0, 0.02, size=(1 + c.num_entities + c.num_bench, d)
        ).astype(np.float32)

        # Entity self-attention stack
        for i in range(c.n_entity_layers):
            init_block(f"ent_blk.{i}")

        # Entity <-> Skill cross-attention stack
        for i in range(c.n_cross_layers):
            init_block(f"cross_blk.{i}")

        # 10-Unit Autoregressive Coordination + Pointer Policy Heads
        init_lin("coord_proj", 3 * d, d, gain=0.8)
        init_lin("skill_q", 3 * d, d)
        init_lin("skill_k", d, d)
        init_lin("tgt_q", 3 * d, d)
        init_lin("tgt_k", d, d)

        # Partial Value Head & Auxiliary Mechanics Heads (training-only zero inference cost)
        init_lin("vp_fc1", d, d // 2)
        init_lin("vp_fc2", d // 2, 1, gain=0.5)
        init_lin("aux_fc1", d, d // 2)
        init_lin("aux_fc2", d // 2, c.aux_dim, gain=0.5)
        init_lin("spd_fc", d, 1, gain=0.5)

        # Strictly isolated Asymmetric Omniscient Critic branch (CTDE)
        init_lin("omni_ent_proj", c.entity_dim, d)
        init_block("omni_blk")
        init_lin("vo_fc1", d, d // 2)
        init_lin("vo_fc2", d // 2, 1, gain=0.5)

    def parameter_count(self) -> int:
        return int(sum(arr.size for arr in self.params.values()))

    def load_state_dict(self, weights: Dict[str, np.ndarray]) -> None:
        for k, v in weights.items():
            if k not in self.params:
                raise KeyError(f"Unexpected parameter key: {k}")
            if tuple(v.shape) != tuple(self.params[k].shape):
                raise ValueError(f"Shape mismatch for {k}: {v.shape} vs {self.params[k].shape}")
            self.params[k] = np.ascontiguousarray(v, dtype=np.float32)

    def state_dict(self) -> Dict[str, np.ndarray]:
        return {k: v.copy() for k, v in self.params.items()}

    # ------------------------------------------------------------------------
    # Backbone Forward & Backward
    # ------------------------------------------------------------------------

    def _block_fwd(
        self, prefix: str, x: np.ndarray, kv_override: Optional[np.ndarray] = None
    ) -> Tuple[np.ndarray, Dict[str, object]]:
        p = self.params
        x_norm1, ln1_c = _layernorm_fwd(x, p[f"{prefix}.ln1.g"], p[f"{prefix}.ln1.b"])
        kv = x_norm1 if kv_override is None else kv_override
        attn_out, mha_c = _mha_fwd(
            x_norm1,
            kv,
            p[f"{prefix}.wq.W"],
            p[f"{prefix}.wq.b"],
            p[f"{prefix}.wk.W"],
            p[f"{prefix}.wk.b"],
            p[f"{prefix}.wv.W"],
            p[f"{prefix}.wv.b"],
            p[f"{prefix}.wo.W"],
            p[f"{prefix}.wo.b"],
            self.config.n_heads,
        )
        h1 = x + attn_out
        h1_norm, ln2_c = _layernorm_fwd(h1, p[f"{prefix}.ln2.g"], p[f"{prefix}.ln2.b"])
        ff_pre = _linear_fwd(h1_norm, p[f"{prefix}.ff1.W"], p[f"{prefix}.ff1.b"])
        ff_act = _gelu(ff_pre)
        ff_out = _linear_fwd(ff_act, p[f"{prefix}.ff2.W"], p[f"{prefix}.ff2.b"])
        out = (h1 + ff_out).astype(np.float32)
        return out, {
            "x_norm1": x_norm1,
            "ln1_c": ln1_c,
            "mha_c": mha_c,
            "h1_norm": h1_norm,
            "ln2_c": ln2_c,
            "ff_pre": ff_pre,
            "ff_act": ff_act,
            "is_cross": kv_override is not None,
        }

    def _block_bwd(
        self, prefix: str, dout: np.ndarray, cache: Dict[str, object], grads: Dict[str, np.ndarray]
    ) -> Tuple[np.ndarray, Optional[np.ndarray]]:
        p = self.params
        dff_act, dff2_w, dff2_b = _linear_bwd(dout, cache["ff_act"], p[f"{prefix}.ff2.W"])  # type: ignore[arg-type]
        grads[f"{prefix}.ff2.W"] += dff2_w
        grads[f"{prefix}.ff2.b"] += dff2_b

        dff_pre = _gelu_grad(cache["ff_pre"], dff_act)  # type: ignore[arg-type]
        dh1_norm, dff1_w, dff1_b = _linear_bwd(dff_pre, cache["h1_norm"], p[f"{prefix}.ff1.W"])  # type: ignore[arg-type]
        grads[f"{prefix}.ff1.W"] += dff1_w
        grads[f"{prefix}.ff1.b"] += dff1_b

        dh1_ln, dln2_g, dln2_b = _layernorm_bwd(dh1_norm, cache["ln2_c"])  # type: ignore[arg-type]
        grads[f"{prefix}.ln2.g"] += dln2_g
        grads[f"{prefix}.ln2.b"] += dln2_b

        dh1 = dout + dh1_ln
        dq_in, dkv_in, mha_grads = _mha_bwd(
            dh1,
            cache["mha_c"],  # type: ignore[arg-type]
            p[f"{prefix}.wq.W"],
            p[f"{prefix}.wk.W"],
            p[f"{prefix}.wv.W"],
            p[f"{prefix}.wo.W"],
            self.config.n_heads,
        )
        for k, v in mha_grads.items():
            grads[f"{prefix}.{k}"] += v

        if cache["is_cross"]:
            dx_norm = dq_in
            dkv_out: Optional[np.ndarray] = dkv_in
        else:
            dx_norm = dq_in + dkv_in
            dkv_out = None

        dx_ln, dln1_g, dln1_b = _layernorm_bwd(dx_norm, cache["ln1_c"])  # type: ignore[arg-type]
        grads[f"{prefix}.ln1.g"] += dln1_g
        grads[f"{prefix}.ln1.b"] += dln1_b
        return dh1 + dx_ln, dkv_out

    def encode_partial_scene(
        self,
        global_ctx: np.ndarray,
        partial_entities: np.ndarray,
        bench_pets: np.ndarray,
        semantic_catalog: np.ndarray,
    ) -> Tuple[np.ndarray, np.ndarray, np.ndarray, Dict[str, object]]:
        """Encode PartialObs (`[B, 16]`, `[B, 20, 64]`, `[B, 10, 16]`) + live `catalog[77, 48]`."""
        p = self.params
        b = global_ctx.shape[0]
        g_tok = _linear_fwd(global_ctx, p["glob_proj.W"], p["glob_proj.b"])[:, None, :]  # [B, 1, D]
        e_tok = _linear_fwd(partial_entities, p["ent_proj.W"], p["ent_proj.b"])  # [B, 20, D]
        b_tok = _linear_fwd(bench_pets, p["bench_proj.W"], p["bench_proj.b"])  # [B, 10, D]
        scene = np.concatenate([g_tok, e_tok, b_tok], axis=1) + p["pos_emb"][None, :, :]

        cat_tok_single = _linear_fwd(semantic_catalog, p["cat_proj.W"], p["cat_proj.b"])  # [C, D]
        cat_tok = np.broadcast_to(cat_tok_single[None, :, :], (b, cat_tok_single.shape[0], cat_tok_single.shape[1])).copy()

        ent_caches: List[Dict[str, object]] = []
        h = scene
        for i in range(self.config.n_entity_layers):
            h, c_i = self._block_fwd(f"ent_blk.{i}", h)
            ent_caches.append(c_i)

        cross_caches: List[Dict[str, object]] = []
        for i in range(self.config.n_cross_layers):
            h, c_i = self._block_fwd(f"cross_blk.{i}", h, kv_override=cat_tok)
            cross_caches.append(c_i)

        global_h = h[:, 0, :]  # [B, D]
        entity_h = h[:, 1 : 1 + self.config.num_entities, :]  # [B, 20, D]

        cache: Dict[str, object] = {
            "global_ctx": global_ctx,
            "partial_entities": partial_entities,
            "bench_pets": bench_pets,
            "semantic_catalog": semantic_catalog,
            "ent_caches": ent_caches,
            "cross_caches": cross_caches,
            "cat_tok_single": cat_tok_single,
        }
        return global_h, entity_h, cat_tok_single, cache

    def _encode_partial_scene_bwd(
        self,
        dglobal_h: np.ndarray,
        dentity_h: np.ndarray,
        dcat_tok_single_direct: np.ndarray,
        cache: Dict[str, object],
        grads: Dict[str, np.ndarray],
    ) -> None:
        p = self.params
        b = dglobal_h.shape[0]
        d = self.config.d_model
        dh = np.zeros((b, 1 + self.config.num_entities + self.config.num_bench, d), dtype=np.float32)
        dh[:, 0, :] = dglobal_h
        dh[:, 1 : 1 + self.config.num_entities, :] = dentity_h

        dcat_total = dcat_tok_single_direct.copy()
        cross_caches: List[Dict[str, object]] = cache["cross_caches"]  # type: ignore[assignment]
        for i in reversed(range(self.config.n_cross_layers)):
            dh, dkv = self._block_bwd(f"cross_blk.{i}", dh, cross_caches[i], grads)
            if dkv is not None:
                dcat_total += np.sum(dkv, axis=0)

        ent_caches: List[Dict[str, object]] = cache["ent_caches"]  # type: ignore[assignment]
        for i in reversed(range(self.config.n_entity_layers)):
            dh, _ = self._block_bwd(f"ent_blk.{i}", dh, ent_caches[i], grads)

        grads["pos_emb"] += np.sum(dh, axis=0)

        dg_tok = dh[:, 0, :]
        de_tok = dh[:, 1 : 1 + self.config.num_entities, :]
        db_tok = dh[:, 1 + self.config.num_entities :, :]

        _, dwg, dbg = _linear_bwd(dg_tok, cache["global_ctx"], p["glob_proj.W"])  # type: ignore[arg-type]
        grads["glob_proj.W"] += dwg
        grads["glob_proj.b"] += dbg

        _, dwe, dbe = _linear_bwd(de_tok, cache["partial_entities"], p["ent_proj.W"])  # type: ignore[arg-type]
        grads["ent_proj.W"] += dwe
        grads["ent_proj.b"] += dbe

        _, dwb, dbb = _linear_bwd(db_tok, cache["bench_pets"], p["bench_proj.W"])  # type: ignore[arg-type]
        grads["bench_proj.W"] += dwb
        grads["bench_proj.b"] += dbb

        _, dwc, dbc = _linear_bwd(dcat_total, cache["semantic_catalog"], p["cat_proj.W"])  # type: ignore[arg-type]
        grads["cat_proj.W"] += dwc
        grads["cat_proj.b"] += dbc

    def forward_omniscient_critic(
        self, global_ctx: np.ndarray, omniscient_entities: np.ndarray
    ) -> Tuple[np.ndarray, Dict[str, object]]:
        """Asymmetric CTDE Critic `V_ϕ(s_full) ∈ [-1, 1]` strictly isolated from Policy weights."""
        p = self.params
        e_tok = _linear_fwd(omniscient_entities, p["omni_ent_proj.W"], p["omni_ent_proj.b"])  # [B, 20, D]
        h, blk_c = self._block_fwd("omni_blk", e_tok)
        pooled = np.mean(h, axis=1)  # [B, D]
        z1 = _linear_fwd(pooled, p["vo_fc1.W"], p["vo_fc1.b"])
        a1 = _gelu(z1)
        z2 = _linear_fwd(a1, p["vo_fc2.W"], p["vo_fc2.b"]).squeeze(-1)
        v_omni = np.tanh(z2).astype(np.float32)
        return v_omni, {
            "omniscient_entities": omniscient_entities,
            "blk_c": blk_c,
            "pooled": pooled,
            "z1": z1,
            "a1": a1,
            "v_omni": v_omni,
        }

    def _omniscient_critic_bwd(
        self, dv_omni: np.ndarray, cache: Dict[str, object], grads: Dict[str, np.ndarray]
    ) -> None:
        p = self.params
        v_omni: np.ndarray = cache["v_omni"]  # type: ignore[assignment]
        dz2 = (dv_omni * (1.0 - v_omni * v_omni))[:, None]
        da1, dw2, db2 = _linear_bwd(dz2, cache["a1"], p["vo_fc2.W"])  # type: ignore[arg-type]
        grads["vo_fc2.W"] += dw2
        grads["vo_fc2.b"] += db2

        dz1 = _gelu_grad(cache["z1"], da1)  # type: ignore[arg-type]
        dpooled, dw1, db1 = _linear_bwd(dz1, cache["pooled"], p["vo_fc1.W"])  # type: ignore[arg-type]
        grads["vo_fc1.W"] += dw1
        grads["vo_fc1.b"] += db1

        num_ent = self.config.num_entities
        dh = np.broadcast_to(dpooled[:, None, :] / float(num_ent), (dpooled.shape[0], num_ent, dpooled.shape[1])).copy()
        de_tok, _ = self._block_bwd("omni_blk", dh, cache["blk_c"], grads)  # type: ignore[arg-type]
        _, dwe, dbe = _linear_bwd(de_tok, cache["omniscient_entities"], p["omni_ent_proj.W"])  # type: ignore[arg-type]
        grads["omni_ent_proj.W"] += dwe
        grads["omni_ent_proj.b"] += dbe

    # ------------------------------------------------------------------------
    # 10-Unit Speed-Ordered Autoregressive Joint Policy Forward
    # ------------------------------------------------------------------------

    def forward_joint_10unit(
        self,
        global_ctx: np.ndarray,
        partial_entities: np.ndarray,
        bench_pets: np.ndarray,
        semantic_catalog: np.ndarray,
        legal_catalog_mask: np.ndarray,  # [B, 10, 77]
        legal_target_mask: np.ndarray,  # [B, 10, 20]
        omniscient_entities: Optional[np.ndarray] = None,
        teacher_cat: Optional[np.ndarray] = None,  # [B, 10] optional teacher forcing
        teacher_tgt: Optional[np.ndarray] = None,  # [B, 10] optional teacher forcing
    ) -> Dict[str, np.ndarray]:
        """Autoregressively decode all 10 ally units in descending speed order.

        At each step `k`, the team coordination hidden state `h_coord` carries embeddings of all
        faster teammates' already-selected `(skill, target)` decisions into the next unit's pointer
        queries, enabling native pet-cleanse -> hero-burst, anti-double-seal, and anti-medicine-waste.
        """
        p = self.params
        b = global_ctx.shape[0]
        d = self.config.d_model
        scale = 1.0 / math.sqrt(float(d))

        global_h, entity_h, cat_tok, _ = self.encode_partial_scene(
            global_ctx, partial_entities, bench_pets, semantic_catalog
        )
        skill_keys = _linear_fwd(cat_tok, p["skill_k.W"], p["skill_k.b"])  # [C, D]
        tgt_keys = _linear_fwd(entity_h, p["tgt_k.W"], p["tgt_k.b"])  # [B, 20, D]

        # Partial Value & Auxiliary Heads
        vp_a1 = _gelu(_linear_fwd(global_h, p["vp_fc1.W"], p["vp_fc1.b"]))
        v_partial = np.tanh(_linear_fwd(vp_a1, p["vp_fc2.W"], p["vp_fc2.b"]).squeeze(-1)).astype(np.float32)

        aux_a1 = _gelu(_linear_fwd(global_h, p["aux_fc1.W"], p["aux_fc1.b"]))
        aux_pred = _linear_fwd(aux_a1, p["aux_fc2.W"], p["aux_fc2.b"]).astype(np.float32)
        spd_pred = _linear_fwd(entity_h, p["spd_fc.W"], p["spd_fc.b"]).squeeze(-1).astype(np.float32)

        # Speed-ordered decoding permutation across ally slots 0..10 (higher spd channel [24] first)
        ally_spd = partial_entities[:, :10, 24]  # [B, 10]
        ally_alive = partial_entities[:, :10, 3] > 0.5  # [B, 10]
        # Dead units sort last; tie-break deterministically by slot index
        sort_key = np.where(ally_alive, -ally_spd, 10.0) + (np.arange(10, dtype=np.float32)[None, :] * 1e-4)
        order = np.argsort(sort_key, axis=1)  # [B, 10]

        skill_logits_all = np.zeros((b, 10, self.config.catalog_size), dtype=np.float32)
        skill_probs_all = np.zeros((b, 10, self.config.catalog_size), dtype=np.float32)
        tgt_logits_all = np.zeros((b, 10, self.config.num_entities), dtype=np.float32)
        tgt_probs_all = np.zeros((b, 10, self.config.num_entities), dtype=np.float32)
        chosen_cat_all = np.zeros((b, 10), dtype=np.int32)
        chosen_tgt_all = np.zeros((b, 10), dtype=np.int32)

        batch_idx = np.arange(b)
        h_coord = np.zeros((b, d), dtype=np.float32)

        for step in range(10):
            slot = order[:, step]  # [B]
            unit_h = entity_h[batch_idx, slot]  # [B, D]
            alive_step = ally_alive[batch_idx, slot]  # [B]

            # Pointer-Attention Skill Logits
            sq_in = np.concatenate([unit_h, global_h, h_coord], axis=-1)
            q_s = _linear_fwd(sq_in, p["skill_q.W"], p["skill_q.b"])  # [B, D]
            s_logits = (q_s @ skill_keys.T) * scale  # [B, C]
            s_mask = legal_catalog_mask[batch_idx, slot]  # [B, C]
            s_probs = masked_softmax(s_logits, s_mask)

            if teacher_cat is not None:
                c_idx = np.clip(teacher_cat[batch_idx, slot], 0, self.config.catalog_size - 1)
            else:
                c_idx = np.argmax(s_probs, axis=-1).astype(np.int32)

            chosen_skill_emb = cat_tok[c_idx]  # [B, D]

            # Pointer-Attention Target Logits conditioned on chosen skill + coordination state
            tq_in = np.concatenate([unit_h, h_coord, chosen_skill_emb], axis=-1)
            q_t = _linear_fwd(tq_in, p["tgt_q.W"], p["tgt_q.b"])  # [B, D]
            t_logits = np.einsum("bd,bed->be", q_t, tgt_keys) * scale  # [B, 20]
            t_mask = legal_target_mask[batch_idx, slot]  # [B, 20]
            t_probs = masked_softmax(t_logits, t_mask)

            if teacher_tgt is not None:
                t_idx = np.clip(teacher_tgt[batch_idx, slot], 0, self.config.num_entities - 1)
            else:
                t_idx = np.argmax(t_probs, axis=-1).astype(np.int32)

            chosen_tgt_emb = entity_h[batch_idx, t_idx]  # [B, D]

            # Update coordination memory ONLY for alive units that actually act
            coord_in = np.concatenate([h_coord, chosen_skill_emb, chosen_tgt_emb], axis=-1)
            next_coord = np.tanh(_linear_fwd(coord_in, p["coord_proj.W"], p["coord_proj.b"]))
            h_coord = np.where(alive_step[:, None], next_coord, h_coord)

            skill_logits_all[batch_idx, slot] = s_logits
            skill_probs_all[batch_idx, slot] = s_probs
            tgt_logits_all[batch_idx, slot] = t_logits
            tgt_probs_all[batch_idx, slot] = t_probs
            chosen_cat_all[batch_idx, slot] = c_idx
            chosen_tgt_all[batch_idx, slot] = t_idx

        out: Dict[str, np.ndarray] = {
            "skill_logits": skill_logits_all,
            "skill_probs": skill_probs_all,
            "target_logits": tgt_logits_all,
            "target_probs": tgt_probs_all,
            "chosen_catalog": chosen_cat_all,
            "chosen_target": chosen_tgt_all,
            "speed_order": order.astype(np.int32),
            "value_partial": v_partial,
            "aux_pred": aux_pred,
            "spd_pred": spd_pred,
        }
        if omniscient_entities is not None:
            v_omni, _ = self.forward_omniscient_critic(global_ctx, omniscient_entities)
            out["value_omni"] = v_omni
        return out

    def sample_joint_10unit(
        self,
        global_ctx: np.ndarray,
        partial_entities: np.ndarray,
        bench_pets: np.ndarray,
        semantic_catalog: np.ndarray,
        legal_catalog_mask: np.ndarray,  # [B, 10, 77]
        legal_target_mask: np.ndarray,  # [B, 10, 20]
        omniscient_entities: np.ndarray,  # [B, 20, 64]
        rng: np.random.Generator,
        temperature: float = 1.0,
    ) -> Dict[str, np.ndarray]:
        """Stochastic speed-ordered 10-unit AR rollout sampler returning actions, log-probs,
        prev-coord context, and CTDE `V_omni` / `V_partial` for online Self-Play PPO."""
        p = self.params
        b = global_ctx.shape[0]
        d = self.config.d_model
        scale = 1.0 / math.sqrt(float(d))
        inv_temp = 1.0 / max(temperature, 1e-3)

        global_h, entity_h, cat_tok, _ = self.encode_partial_scene(
            global_ctx, partial_entities, bench_pets, semantic_catalog
        )
        skill_keys = _linear_fwd(cat_tok, p["skill_k.W"], p["skill_k.b"])
        tgt_keys = _linear_fwd(entity_h, p["tgt_k.W"], p["tgt_k.b"])

        vp_a1 = _gelu(_linear_fwd(global_h, p["vp_fc1.W"], p["vp_fc1.b"]))
        v_partial = np.tanh(_linear_fwd(vp_a1, p["vp_fc2.W"], p["vp_fc2.b"]).squeeze(-1)).astype(np.float32)
        v_omni, _ = self.forward_omniscient_critic(global_ctx, omniscient_entities)

        ally_spd = partial_entities[:, :10, 24]
        ally_alive = partial_entities[:, :10, 3] > 0.5
        sort_key = np.where(ally_alive, -ally_spd, 10.0) + (np.arange(10, dtype=np.float32)[None, :] * 1e-4)
        order = np.argsort(sort_key, axis=1)

        actions = np.zeros((b, 10, 2), dtype=np.int32)
        log_probs = np.zeros((b, 10), dtype=np.float32)
        prev_cat_all = np.full((b, 10), -1, dtype=np.int32)
        prev_tgt_all = np.full((b, 10), -1, dtype=np.int32)
        alive_mask = ally_alive.astype(np.float32)

        batch_idx = np.arange(b)
        h_coord = np.zeros((b, d), dtype=np.float32)
        last_cat = np.full(b, -1, dtype=np.int32)
        last_tgt = np.full(b, -1, dtype=np.int32)

        for step in range(10):
            slot = order[:, step]
            unit_h = entity_h[batch_idx, slot]
            alive_step = ally_alive[batch_idx, slot]

            prev_cat_all[batch_idx, slot] = last_cat
            prev_tgt_all[batch_idx, slot] = last_tgt

            sq_in = np.concatenate([unit_h, global_h, h_coord], axis=-1)
            q_s = _linear_fwd(sq_in, p["skill_q.W"], p["skill_q.b"])
            s_logits = (q_s @ skill_keys.T) * scale
            s_mask = legal_catalog_mask[batch_idx, slot]
            s_probs_raw = masked_softmax(s_logits, s_mask)
            s_probs_samp = masked_softmax(s_logits * inv_temp, s_mask)

            # Vectorized categorical sampling via inverse-CDF
            u_s = rng.random(b, dtype=np.float32)[:, None]
            cdf_s = np.cumsum(s_probs_samp, axis=-1)
            c_idx = np.clip(np.sum(cdf_s < u_s, axis=-1), 0, self.config.catalog_size - 1).astype(np.int32)
            # Ensure sampled index is strictly legal (fallback argmax if numerical tail)
            s_valid = s_mask[batch_idx, c_idx] > 0.5
            c_idx = np.where(s_valid, c_idx, np.argmax(s_mask, axis=-1).astype(np.int32))
            p_s = np.maximum(s_probs_raw[batch_idx, c_idx], 1e-8)

            chosen_skill_emb = cat_tok[c_idx]
            tq_in = np.concatenate([unit_h, h_coord, chosen_skill_emb], axis=-1)
            q_t = _linear_fwd(tq_in, p["tgt_q.W"], p["tgt_q.b"])
            t_logits = np.einsum("bd,bed->be", q_t, tgt_keys) * scale
            t_mask = _apply_scope_target_mask(
                semantic_catalog, c_idx, slot, legal_target_mask[batch_idx, slot]
            )
            t_probs_raw = masked_softmax(t_logits, t_mask)
            t_probs_samp = masked_softmax(t_logits * inv_temp, t_mask)

            u_t = rng.random(b, dtype=np.float32)[:, None]
            cdf_t = np.cumsum(t_probs_samp, axis=-1)
            t_idx = np.clip(np.sum(cdf_t < u_t, axis=-1), 0, self.config.num_entities - 1).astype(np.int32)
            t_valid = t_mask[batch_idx, t_idx] > 0.5
            t_idx = np.where(t_valid, t_idx, np.argmax(t_mask, axis=-1).astype(np.int32))
            p_t = np.maximum(t_probs_raw[batch_idx, t_idx], 1e-8)

            actions[batch_idx, slot, 0] = c_idx
            actions[batch_idx, slot, 1] = t_idx
            log_probs[batch_idx, slot] = np.where(alive_step, np.log(p_s) + np.log(p_t), 0.0)

            chosen_tgt_emb = entity_h[batch_idx, t_idx]
            coord_in = np.concatenate([h_coord, chosen_skill_emb, chosen_tgt_emb], axis=-1)
            next_coord = np.tanh(_linear_fwd(coord_in, p["coord_proj.W"], p["coord_proj.b"]))
            h_coord = np.where(alive_step[:, None], next_coord, h_coord)
            last_cat = np.where(alive_step, c_idx, last_cat)
            last_tgt = np.where(alive_step, t_idx, last_tgt)

        return {
            "actions": actions,
            "log_probs": log_probs,
            "prev_coord_cat": prev_cat_all,
            "prev_coord_tgt": prev_tgt_all,
            "alive_mask": alive_mask,
            "value_partial": v_partial,
            "value_omni": v_omni,
        }

    # ------------------------------------------------------------------------
    # Analytical Backward & Multi-Task Supervised/Distillation Step
    # ------------------------------------------------------------------------

    def compute_loss_and_grads(
        self,
        global_ctx: np.ndarray,  # [B, 16]
        partial_entities: np.ndarray,  # [B, 20, 64]
        bench_pets: np.ndarray,  # [B, 10, 16]
        semantic_catalog: np.ndarray,  # [77, 48]
        actor_slots: np.ndarray,  # [B] int in 0..10
        legal_catalog_mask: np.ndarray,  # [B, 77]
        legal_target_mask: np.ndarray,  # [B, 20]
        target_catalog: np.ndarray,  # [B] int
        target_entity: np.ndarray,  # [B] int
        value_targets: np.ndarray,  # [B] float32 in [-1, 1]
        omniscient_entities: Optional[np.ndarray] = None,  # [B, 20, 64]
        soft_policy_cat: Optional[np.ndarray] = None,  # [B, K]
        soft_policy_tgt: Optional[np.ndarray] = None,  # [B, K]
        soft_policy_prob: Optional[np.ndarray] = None,  # [B, K]
        aux_targets: Optional[np.ndarray] = None,  # [B, 6]
        prev_coord_cat: Optional[np.ndarray] = None,  # [B] optional AR coord context
        prev_coord_tgt: Optional[np.ndarray] = None,  # [B]
        loss_weights: Optional[Dict[str, float]] = None,
    ) -> Tuple[Dict[str, float], Dict[str, np.ndarray], Dict[str, np.ndarray]]:
        """Full exact analytical forward + backward pass for multi-task training & gradient tests."""
        p = self.params
        b = global_ctx.shape[0]
        d = self.config.d_model
        scale = 1.0 / math.sqrt(float(d))
        batch_idx = np.arange(b)

        lw = {
            "policy_skill": 1.0,
            "policy_target": 1.0,
            "value_partial": 0.5,
            "value_omni": 0.5,
            "aux": 0.3,
            "spd_order": 0.4,
        }
        if loss_weights:
            lw.update(loss_weights)

        grads: Dict[str, np.ndarray] = {k: np.zeros_like(v) for k, v in p.items()}

        # 1. PartialObs Entity-Skill Transformer Backbone
        global_h, entity_h, cat_tok, scene_cache = self.encode_partial_scene(
            global_ctx, partial_entities, bench_pets, semantic_catalog
        )
        skill_keys = _linear_fwd(cat_tok, p["skill_k.W"], p["skill_k.b"])  # [C, D]
        tgt_keys = _linear_fwd(entity_h, p["tgt_k.W"], p["tgt_k.b"])  # [B, 20, D]

        unit_h = entity_h[batch_idx, actor_slots]  # [B, D]

        # Optional 1-step AR teammate coordination context (exercises `coord_proj` during flat batching)
        if prev_coord_cat is not None and prev_coord_tgt is not None:
            has_prev = prev_coord_cat >= 0
            pc = np.clip(prev_coord_cat, 0, self.config.catalog_size - 1)
            pt = np.clip(prev_coord_tgt, 0, self.config.num_entities - 1)
            coord_in = np.concatenate([np.zeros((b, d), dtype=np.float32), cat_tok[pc], entity_h[batch_idx, pt]], axis=-1)
            coord_pre = _linear_fwd(coord_in, p["coord_proj.W"], p["coord_proj.b"])
            h_coord = np.where(has_prev[:, None], np.tanh(coord_pre), 0.0).astype(np.float32)
        else:
            has_prev = None
            pc = pt = None
            coord_in = coord_pre = None
            h_coord = np.zeros((b, d), dtype=np.float32)

        # 2. Pointer Skill Head (with strict legal mask)
        sq_in = np.concatenate([unit_h, global_h, h_coord], axis=-1)
        q_s = _linear_fwd(sq_in, p["skill_q.W"], p["skill_q.b"])  # [B, D]
        s_logits = (q_s @ skill_keys.T) * scale  # [B, C]
        s_probs = masked_softmax(s_logits, legal_catalog_mask)

        # Construct soft or hard skill target distribution (strictly masked to legal entries)
        s_target_dist = np.zeros((b, self.config.catalog_size), dtype=np.float32)
        if soft_policy_cat is not None and soft_policy_prob is not None:
            for k_i in range(soft_policy_cat.shape[1]):
                ci = soft_policy_cat[:, k_i]
                pr = soft_policy_prob[:, k_i]
                valid_k = (ci >= 0) & (pr > 0.0)
                if np.any(valid_k):
                    np.add.at(s_target_dist, (batch_idx[valid_k], ci[valid_k]), pr[valid_k])
            s_target_dist *= (legal_catalog_mask > 0.5).astype(np.float32)
            row_sum = np.sum(s_target_dist, axis=-1, keepdims=True)
            fallback_mask = (row_sum[:, 0] <= 1e-6)
            if np.any(fallback_mask):
                s_target_dist[batch_idx[fallback_mask], target_catalog[fallback_mask]] = 1.0
                row_sum = np.sum(s_target_dist, axis=-1, keepdims=True)
            s_target_dist /= np.maximum(row_sum, 1e-8)
        else:
            s_target_dist[batch_idx, target_catalog] = 1.0

        skill_loss = float(-np.mean(np.sum(s_target_dist * np.log(np.maximum(s_probs, 1e-8)), axis=-1)))
        ds_logits = (
            lw["policy_skill"]
            * ((s_probs - s_target_dist) * (legal_catalog_mask > 0.5).astype(np.float32))
            / float(b)
        ).astype(np.float32)

        # 3. Pointer Target Head (conditioned on chosen skill semantic embedding)
        chosen_skill_emb = cat_tok[target_catalog]  # [B, D]
        tq_in = np.concatenate([unit_h, h_coord, chosen_skill_emb], axis=-1)
        q_t = _linear_fwd(tq_in, p["tgt_q.W"], p["tgt_q.b"])  # [B, D]
        t_logits = np.einsum("bd,bed->be", q_t, tgt_keys) * scale  # [B, 20]
        t_probs = masked_softmax(t_logits, legal_target_mask)

        t_target_dist = np.zeros((b, self.config.num_entities), dtype=np.float32)
        t_target_dist[batch_idx, target_entity] = 1.0
        target_loss = float(-np.mean(np.sum(t_target_dist * np.log(np.maximum(t_probs, 1e-8)), axis=-1)))
        dt_logits = (
            lw["policy_target"]
            * ((t_probs - t_target_dist) * (legal_target_mask > 0.5).astype(np.float32))
            / float(b)
        ).astype(np.float32)

        # 4. Partial Value Head
        vp_z1 = _linear_fwd(global_h, p["vp_fc1.W"], p["vp_fc1.b"])
        vp_a1 = _gelu(vp_z1)
        vp_z2 = _linear_fwd(vp_a1, p["vp_fc2.W"], p["vp_fc2.b"]).squeeze(-1)
        v_partial = np.tanh(vp_z2).astype(np.float32)
        vp_loss = float(np.mean((v_partial - value_targets) ** 2))
        dv_partial = (lw["value_partial"] * 2.0 * (v_partial - value_targets) / float(b)).astype(np.float32)

        # 5. Auxiliary Mechanics Comprehension Head (damage / kill / death / seal / cleanse / reward)
        aux_z1 = _linear_fwd(global_h, p["aux_fc1.W"], p["aux_fc1.b"])
        aux_a1 = _gelu(aux_z1)
        aux_pred = _linear_fwd(aux_a1, p["aux_fc2.W"], p["aux_fc2.b"]).astype(np.float32)
        if aux_targets is not None:
            aux_loss = float(np.mean((aux_pred - aux_targets) ** 2))
            daux_pred = (
                lw["aux"] * 2.0 * (aux_pred - aux_targets) / float(b * self.config.aux_dim)
            ).astype(np.float32)
        else:
            aux_loss = 0.0
            daux_pred = np.zeros_like(aux_pred)

        # 5b. 20-Unit Battlefield Speed-Order Auxiliary Head (supervises enemy+ally speed inference under Fog)
        spd_pred = _linear_fwd(entity_h, p["spd_fc.W"], p["spd_fc.b"]).squeeze(-1).astype(np.float32)
        if omniscient_entities is not None and lw.get("spd_order", 0.0) > 0.0:
            spd_true = omniscient_entities[:, :, 54]  # [B, 20], 1.0 - rank/19.0
            alive_mask = (omniscient_entities[:, :, 3] > 0.5).astype(np.float32)
            alive_cnt = max(float(np.sum(alive_mask)), 1.0)
            spd_err = (spd_pred - spd_true) * alive_mask
            spd_loss = float(np.sum(spd_err * spd_err) / alive_cnt)
            dspd_pred = (lw["spd_order"] * 2.0 * spd_err / alive_cnt).astype(np.float32)
        else:
            spd_loss = 0.0
            dspd_pred = np.zeros_like(spd_pred)

        # 6. Asymmetric Omniscient Critic Head (CTDE — zero gradients into PartialObs Policy!)
        if omniscient_entities is not None:
            v_omni, omni_cache = self.forward_omniscient_critic(global_ctx, omniscient_entities)
            vo_loss = float(np.mean((v_omni - value_targets) ** 2))
            dv_omni = (lw["value_omni"] * 2.0 * (v_omni - value_targets) / float(b)).astype(np.float32)
            self._omniscient_critic_bwd(dv_omni, omni_cache, grads)
        else:
            v_omni = np.zeros(b, dtype=np.float32)
            vo_loss = 0.0

        # -------------------- Analytical Backprop --------------------
        dglobal_h = np.zeros_like(global_h)
        dentity_h = np.zeros_like(entity_h)
        dcat_tok = np.zeros_like(cat_tok)
        dh_coord = np.zeros_like(h_coord)

        # Backprop Speed-Order Auxiliary Head
        if omniscient_entities is not None and lw.get("spd_order", 0.0) > 0.0:
            dentity_from_spd, dw_spd, db_spd = _linear_bwd(
                dspd_pred[:, :, None], entity_h, p["spd_fc.W"]
            )
            grads["spd_fc.W"] += dw_spd
            grads["spd_fc.b"] += db_spd
            dentity_h += dentity_from_spd

        # Backprop Auxiliary Head
        if aux_targets is not None:
            daux_a1, dw_a2, db_a2 = _linear_bwd(daux_pred, aux_a1, p["aux_fc2.W"])
            grads["aux_fc2.W"] += dw_a2
            grads["aux_fc2.b"] += db_a2
            daux_z1 = _gelu_grad(aux_z1, daux_a1)
            dg_aux, dw_a1, db_a1 = _linear_bwd(daux_z1, global_h, p["aux_fc1.W"])
            grads["aux_fc1.W"] += dw_a1
            grads["aux_fc1.b"] += db_a1
            dglobal_h += dg_aux

        # Backprop Partial Value Head
        dvp_z2 = (dv_partial * (1.0 - v_partial * v_partial))[:, None]
        dvp_a1, dw_v2, db_v2 = _linear_bwd(dvp_z2, vp_a1, p["vp_fc2.W"])
        grads["vp_fc2.W"] += dw_v2
        grads["vp_fc2.b"] += db_v2
        dvp_z1 = _gelu_grad(vp_z1, dvp_a1)
        dg_vp, dw_v1, db_v1 = _linear_bwd(dvp_z1, global_h, p["vp_fc1.W"])
        grads["vp_fc1.W"] += dw_v1
        grads["vp_fc1.b"] += db_v1
        dglobal_h += dg_vp

        # Backprop Target Pointer Head
        dq_t = np.einsum("be,bed->bd", dt_logits, tgt_keys) * scale
        dtgt_keys = np.einsum("be,bd->bed", dt_logits, q_t) * scale
        dentity_from_tk, dw_tk, db_tk = _linear_bwd(dtgt_keys, entity_h, p["tgt_k.W"])
        grads["tgt_k.W"] += dw_tk
        grads["tgt_k.b"] += db_tk
        dentity_h += dentity_from_tk

        dtq_in, dw_tq, db_tq = _linear_bwd(dq_t, tq_in, p["tgt_q.W"])
        grads["tgt_q.W"] += dw_tq
        grads["tgt_q.b"] += db_tq
        dunit_from_t = dtq_in[:, :d]
        dh_coord += dtq_in[:, d : 2 * d]
        dchosen_skill = dtq_in[:, 2 * d :]
        np.add.at(dcat_tok, target_catalog, dchosen_skill)

        # Backprop Skill Pointer Head
        dq_s = (ds_logits @ skill_keys) * scale
        dskill_keys = (ds_logits.T @ q_s) * scale
        dcat_from_sk, dw_sk, db_sk = _linear_bwd(dskill_keys, cat_tok, p["skill_k.W"])
        grads["skill_k.W"] += dw_sk
        grads["skill_k.b"] += db_sk
        dcat_tok += dcat_from_sk

        dsq_in, dw_sq, db_sq = _linear_bwd(dq_s, sq_in, p["skill_q.W"])
        grads["skill_q.W"] += dw_sq
        grads["skill_q.b"] += db_sq
        dunit_from_s = dsq_in[:, :d]
        dglobal_h += dsq_in[:, d : 2 * d]
        dh_coord += dsq_in[:, 2 * d :]

        # Scatter actor unit gradients back into entity_h
        np.add.at(dentity_h, (batch_idx, actor_slots), dunit_from_s + dunit_from_t)

        # Backprop AR coord projection if active
        if has_prev is not None and coord_in is not None and coord_pre is not None and pc is not None and pt is not None:
            dcoord_pre = np.where(has_prev[:, None], dh_coord * (1.0 - h_coord * h_coord), 0.0)
            dcoord_in, dw_cp, db_cp = _linear_bwd(dcoord_pre, coord_in, p["coord_proj.W"])
            grads["coord_proj.W"] += dw_cp
            grads["coord_proj.b"] += db_cp
            np.add.at(dcat_tok, pc, dcoord_in[:, d : 2 * d])
            np.add.at(dentity_h, (batch_idx, pt), dcoord_in[:, 2 * d :])

        # Backprop Entity-Skill Transformer Backbone
        self._encode_partial_scene_bwd(dglobal_h, dentity_h, dcat_tok, scene_cache, grads)

        total_loss = (
            lw["policy_skill"] * skill_loss
            + lw["policy_target"] * target_loss
            + lw["value_partial"] * vp_loss
            + lw["value_omni"] * vo_loss
            + lw["aux"] * aux_loss
            + lw.get("spd_order", 0.0) * spd_loss
        )
        skill_acc = float(np.mean(np.argmax(s_probs, axis=-1) == target_catalog))
        tgt_acc = float(np.mean(np.argmax(t_probs, axis=-1) == target_entity))
        joint_acc = float(
            np.mean((np.argmax(s_probs, axis=-1) == target_catalog) & (np.argmax(t_probs, axis=-1) == target_entity))
        )

        metrics = {
            "total_loss": total_loss,
            "skill_loss": skill_loss,
            "target_loss": target_loss,
            "value_partial_loss": vp_loss,
            "value_omni_loss": vo_loss,
            "aux_loss": aux_loss,
            "spd_order_loss": spd_loss,
            "skill_acc": skill_acc,
            "target_acc": tgt_acc,
            "joint_acc": joint_acc,
        }
        debug_tensors = {
            "skill_probs": s_probs,
            "target_probs": t_probs,
            "ds_logits": ds_logits,
            "dt_logits": dt_logits,
            "value_partial": v_partial,
            "value_omni": v_omni,
            "aux_pred": aux_pred,
            "spd_pred": spd_pred,
        }
        return metrics, grads, debug_tensors

    # ------------------------------------------------------------------------
    # Masked Autoregressive Self-Play PPO + CTDE Critic + SL-KL Regularization
    # ------------------------------------------------------------------------

    def compute_ppo_loss_and_grads(
        self,
        global_ctx: np.ndarray,  # [B, 16]
        partial_entities: np.ndarray,  # [B, 20, 64]
        omniscient_entities: np.ndarray,  # [B, 20, 64]
        bench_pets: np.ndarray,  # [B, 10, 16]
        semantic_catalog: np.ndarray,  # [77, 48]
        actor_slots: np.ndarray,  # [B] int in 0..10
        legal_catalog_mask: np.ndarray,  # [B, 77] float32
        legal_target_mask: np.ndarray,  # [B, 20] float32
        actions_cat: np.ndarray,  # [B] int32
        actions_tgt: np.ndarray,  # [B] int32
        old_log_probs: np.ndarray,  # [B] float32
        advantages: np.ndarray,  # [B] float32 (GAE from CTDE V_omni)
        returns: np.ndarray,  # [B] float32 in [-1, 1]
        ref_skill_probs: Optional[np.ndarray] = None,  # [B, 77] frozen v1-SL anchor
        ref_tgt_probs: Optional[np.ndarray] = None,  # [B, 20] frozen v1-SL anchor
        prev_coord_cat: Optional[np.ndarray] = None,
        prev_coord_tgt: Optional[np.ndarray] = None,
        clip_eps: float = 0.20,
        kl_coef: float = 0.05,
        ent_coef: float = 0.002,
        vf_partial_coef: float = 0.60,
        vf_omni_coef: float = 0.60,
        spd_coef: float = 0.20,
        neg_adv_scale: float = 1.0,
    ) -> Tuple[Dict[str, float], Dict[str, np.ndarray]]:
        """Exact analytical Masked PPO-Clip + KL(π_SL || π_θ) + Entropy + CTDE Dual Value backprop."""
        p = self.params
        b = global_ctx.shape[0]
        d = self.config.d_model
        scale = 1.0 / math.sqrt(float(d))
        batch_idx = np.arange(b)

        grads: Dict[str, np.ndarray] = {k: np.zeros_like(v) for k, v in p.items()}

        # 1. PartialObs Entity-Skill Transformer Backbone
        global_h, entity_h, cat_tok, scene_cache = self.encode_partial_scene(
            global_ctx, partial_entities, bench_pets, semantic_catalog
        )
        skill_keys = _linear_fwd(cat_tok, p["skill_k.W"], p["skill_k.b"])
        tgt_keys = _linear_fwd(entity_h, p["tgt_k.W"], p["tgt_k.b"])
        unit_h = entity_h[batch_idx, actor_slots]

        if prev_coord_cat is not None and prev_coord_tgt is not None:
            has_prev = prev_coord_cat >= 0
            pc = np.clip(prev_coord_cat, 0, self.config.catalog_size - 1)
            pt = np.clip(prev_coord_tgt, 0, self.config.num_entities - 1)
            coord_in = np.concatenate(
                [np.zeros((b, d), dtype=np.float32), cat_tok[pc], entity_h[batch_idx, pt]], axis=-1
            )
            coord_pre = _linear_fwd(coord_in, p["coord_proj.W"], p["coord_proj.b"])
            h_coord = np.where(has_prev[:, None], np.tanh(coord_pre), 0.0).astype(np.float32)
        else:
            has_prev = pc = pt = coord_in = coord_pre = None
            h_coord = np.zeros((b, d), dtype=np.float32)

        # 2. Masked Pointer Skill & Target Distributions
        sq_in = np.concatenate([unit_h, global_h, h_coord], axis=-1)
        q_s = _linear_fwd(sq_in, p["skill_q.W"], p["skill_q.b"])
        s_logits = (q_s @ skill_keys.T) * scale
        s_probs = masked_softmax(s_logits, legal_catalog_mask)

        chosen_skill_emb = cat_tok[actions_cat]
        tq_in = np.concatenate([unit_h, h_coord, chosen_skill_emb], axis=-1)
        q_t = _linear_fwd(tq_in, p["tgt_q.W"], p["tgt_q.b"])
        t_logits = np.einsum("bd,bed->be", q_t, tgt_keys) * scale
        scoped_t_mask = _apply_scope_target_mask(
            semantic_catalog, actions_cat, actor_slots, legal_target_mask
        )
        t_probs = masked_softmax(t_logits, scoped_t_mask)

        s_mask = (legal_catalog_mask > 0.5).astype(np.float32)
        t_mask = (scoped_t_mask > 0.5).astype(np.float32)

        logp_s = np.log(np.maximum(s_probs[batch_idx, actions_cat], 1e-8))
        logp_t = np.log(np.maximum(t_probs[batch_idx, actions_tgt], 1e-8))
        new_logp = logp_s + logp_t
        log_ratio = np.clip(new_logp - old_log_probs, -8.0, 8.0)
        ratio = np.exp(log_ratio)

        # Asymmetric Self-Imitation PPO advantage shaping: full credit to winning lines (A > 0),
        # damped push-down on losing lines (A < 0) so probability never sprays onto random skills!
        eff_adv = np.where(advantages >= 0.0, advantages, advantages * neg_adv_scale).astype(np.float32)

        clipped_ratio = np.clip(ratio, 1.0 - clip_eps, 1.0 + clip_eps)
        surr1 = ratio * eff_adv
        surr2 = clipped_ratio * eff_adv
        policy_loss = float(-np.mean(np.minimum(surr1, surr2)))

        # Exact subgradient indicator for PPO-Clip
        unclipped_active = (
            ((eff_adv >= 0.0) & (ratio <= 1.0 + clip_eps))
            | ((eff_adv < 0.0) & (ratio >= 1.0 - clip_eps))
        ).astype(np.float32)
        clip_frac = float(1.0 - np.mean(unclipped_active))
        dlogp = (-unclipped_active * ratio * eff_adv / float(b)).astype(np.float32)  # [B]

        # d(log p_a)/dz_j = (1_{j==a} - p_j) * mask_j
        one_s = np.zeros_like(s_probs)
        one_s[batch_idx, actions_cat] = 1.0
        ds_logits = (dlogp[:, None] * (one_s - s_probs) * s_mask).astype(np.float32)

        one_t = np.zeros_like(t_probs)
        one_t[batch_idx, actions_tgt] = 1.0
        dt_logits = (dlogp[:, None] * (one_t - t_probs) * t_mask).astype(np.float32)

        # 3. Dynamic KL Regularization anchored to frozen v1-SL: KL(π_SL || π_θ)
        if ref_skill_probs is not None and ref_tgt_probs is not None and kl_coef > 0.0:
            ref_s = ref_skill_probs * s_mask
            ref_s = ref_s / np.maximum(np.sum(ref_s, axis=-1, keepdims=True), 1e-8)
            ref_t = ref_tgt_probs * t_mask
            ref_t = ref_t / np.maximum(np.sum(ref_t, axis=-1, keepdims=True), 1e-8)

            kl_s = float(
                np.mean(
                    np.sum(
                        ref_s * (np.log(np.maximum(ref_s, 1e-8)) - np.log(np.maximum(s_probs, 1e-8))),
                        axis=-1,
                    )
                )
            )
            kl_t = float(
                np.mean(
                    np.sum(
                        ref_t * (np.log(np.maximum(ref_t, 1e-8)) - np.log(np.maximum(t_probs, 1e-8))),
                        axis=-1,
                    )
                )
            )
            kl_loss = max(kl_s + kl_t, 0.0)
            ds_logits += (kl_coef * (s_probs - ref_s) * s_mask / float(b)).astype(np.float32)
            dt_logits += (kl_coef * (t_probs - ref_t) * t_mask / float(b)).astype(np.float32)
        else:
            kl_loss = 0.0

        # 4. Adaptive Entropy Regularization (-ent_coef * H(π_θ))
        log_sp = np.where(s_mask > 0.5, np.log(np.maximum(s_probs, 1e-8)), 0.0)
        ent_s_row = -np.sum(s_probs * log_sp, axis=-1, keepdims=True)
        log_tp = np.where(t_mask > 0.5, np.log(np.maximum(t_probs, 1e-8)), 0.0)
        ent_t_row = -np.sum(t_probs * log_tp, axis=-1, keepdims=True)
        entropy_mean = float(np.mean(ent_s_row + ent_t_row))
        if ent_coef > 0.0:
            ds_logits += (ent_coef * s_probs * (log_sp + ent_s_row) * s_mask / float(b)).astype(np.float32)
            dt_logits += (ent_coef * t_probs * (log_tp + ent_t_row) * t_mask / float(b)).astype(np.float32)

        # 5. CTDE Dual Value Heads (`V_partial` + `V_omni`) & Auxiliary Speed-Order Anchor
        ret_clipped = np.clip(returns, -1.0, 1.0).astype(np.float32)
        vp_z1 = _linear_fwd(global_h, p["vp_fc1.W"], p["vp_fc1.b"])
        vp_a1 = _gelu(vp_z1)
        vp_z2 = _linear_fwd(vp_a1, p["vp_fc2.W"], p["vp_fc2.b"]).squeeze(-1)
        v_partial = np.tanh(vp_z2).astype(np.float32)
        vp_loss = float(np.mean((v_partial - ret_clipped) ** 2))
        dv_partial = (vf_partial_coef * 2.0 * (v_partial - ret_clipped) / float(b)).astype(np.float32)

        v_omni, omni_cache = self.forward_omniscient_critic(global_ctx, omniscient_entities)
        vo_loss = float(np.mean((v_omni - ret_clipped) ** 2))
        dv_omni = (vf_omni_coef * 2.0 * (v_omni - ret_clipped) / float(b)).astype(np.float32)
        self._omniscient_critic_bwd(dv_omni, omni_cache, grads)

        spd_pred = _linear_fwd(entity_h, p["spd_fc.W"], p["spd_fc.b"]).squeeze(-1).astype(np.float32)
        if spd_coef > 0.0:
            spd_true = omniscient_entities[:, :, 54]
            alive_m = (omniscient_entities[:, :, 3] > 0.5).astype(np.float32)
            alive_cnt = max(float(np.sum(alive_m)), 1.0)
            spd_err = (spd_pred - spd_true) * alive_m
            spd_loss = float(np.sum(spd_err * spd_err) / alive_cnt)
            dspd_pred = (spd_coef * 2.0 * spd_err / alive_cnt).astype(np.float32)
        else:
            spd_loss = 0.0
            dspd_pred = np.zeros_like(spd_pred)

        # -------------------- Backprop into Policy & Shared PartialObs Backbone --------------------
        dglobal_h = np.zeros_like(global_h)
        dentity_h = np.zeros_like(entity_h)
        dcat_tok = np.zeros_like(cat_tok)
        dh_coord = np.zeros_like(h_coord)

        if spd_coef > 0.0:
            de_spd, dw_spd, db_spd = _linear_bwd(dspd_pred[:, :, None], entity_h, p["spd_fc.W"])
            grads["spd_fc.W"] += dw_spd
            grads["spd_fc.b"] += db_spd
            dentity_h += de_spd

        dvp_z2 = (dv_partial * (1.0 - v_partial * v_partial))[:, None]
        dvp_a1, dw_v2, db_v2 = _linear_bwd(dvp_z2, vp_a1, p["vp_fc2.W"])
        grads["vp_fc2.W"] += dw_v2
        grads["vp_fc2.b"] += db_v2
        dvp_z1 = _gelu_grad(vp_z1, dvp_a1)
        dg_vp, dw_v1, db_v1 = _linear_bwd(dvp_z1, global_h, p["vp_fc1.W"])
        grads["vp_fc1.W"] += dw_v1
        grads["vp_fc1.b"] += db_v1
        dglobal_h += dg_vp

        dq_t = np.einsum("be,bed->bd", dt_logits, tgt_keys) * scale
        dtgt_keys = np.einsum("be,bd->bed", dt_logits, q_t) * scale
        de_tk, dw_tk, db_tk = _linear_bwd(dtgt_keys, entity_h, p["tgt_k.W"])
        grads["tgt_k.W"] += dw_tk
        grads["tgt_k.b"] += db_tk
        dentity_h += de_tk

        dtq_in, dw_tq, db_tq = _linear_bwd(dq_t, tq_in, p["tgt_q.W"])
        grads["tgt_q.W"] += dw_tq
        grads["tgt_q.b"] += db_tq
        dunit_t = dtq_in[:, :d]
        dh_coord += dtq_in[:, d : 2 * d]
        np.add.at(dcat_tok, actions_cat, dtq_in[:, 2 * d :])

        dq_s = (ds_logits @ skill_keys) * scale
        dskill_keys = (ds_logits.T @ q_s) * scale
        dcat_sk, dw_sk, db_sk = _linear_bwd(dskill_keys, cat_tok, p["skill_k.W"])
        grads["skill_k.W"] += dw_sk
        grads["skill_k.b"] += db_sk
        dcat_tok += dcat_sk

        dsq_in, dw_sq, db_sq = _linear_bwd(dq_s, sq_in, p["skill_q.W"])
        grads["skill_q.W"] += dw_sq
        grads["skill_q.b"] += db_sq
        dunit_s = dsq_in[:, :d]
        dglobal_h += dsq_in[:, d : 2 * d]
        dh_coord += dsq_in[:, 2 * d :]

        np.add.at(dentity_h, (batch_idx, actor_slots), dunit_s + dunit_t)

        if has_prev is not None and coord_in is not None and coord_pre is not None and pc is not None and pt is not None:
            dcoord_pre = np.where(has_prev[:, None], dh_coord * (1.0 - h_coord * h_coord), 0.0)
            dcoord_in, dw_cp, db_cp = _linear_bwd(dcoord_pre, coord_in, p["coord_proj.W"])
            grads["coord_proj.W"] += dw_cp
            grads["coord_proj.b"] += db_cp
            np.add.at(dcat_tok, pc, dcoord_in[:, d : 2 * d])
            np.add.at(dentity_h, (batch_idx, pt), dcoord_in[:, 2 * d :])

        self._encode_partial_scene_bwd(dglobal_h, dentity_h, dcat_tok, scene_cache, grads)

        total_loss = (
            policy_loss
            + kl_coef * kl_loss
            - ent_coef * entropy_mean
            + vf_partial_coef * vp_loss
            + vf_omni_coef * vo_loss
            + spd_coef * spd_loss
        )
        metrics = {
            "total_loss": total_loss,
            "policy_loss": policy_loss,
            "kl_loss": kl_loss,
            "entropy": entropy_mean,
            "clip_frac": clip_frac,
            "value_partial_loss": vp_loss,
            "value_omni_loss": vo_loss,
            "spd_loss": spd_loss,
            "approx_kl": float(np.mean((ratio - 1.0) - log_ratio)),
        }
        return metrics, grads


class AdamWOptimizer:
    """Standard decoupled AdamW optimizer with global L2 gradient-norm clipping."""

    def __init__(
        self,
        params: Dict[str, np.ndarray],
        lr: float = 3e-3,
        betas: Tuple[float, float] = (0.9, 0.999),
        weight_decay: float = 1e-4,
        grad_clip: float = 1.0,
        eps: float = 1e-8,
    ) -> None:
        self.lr = lr
        self.beta1, self.beta2 = betas
        self.weight_decay = weight_decay
        self.grad_clip = grad_clip
        self.eps = eps
        self.step_count = 0
        self.m: Dict[str, np.ndarray] = {k: np.zeros_like(v) for k, v in params.items()}
        self.v: Dict[str, np.ndarray] = {k: np.zeros_like(v) for k, v in params.items()}

    def step(self, params: Dict[str, np.ndarray], grads: Dict[str, np.ndarray]) -> float:
        self.step_count += 1
        total_sq = sum(float(np.sum(g * g)) for g in grads.values())
        grad_norm = math.sqrt(total_sq)
        clip_scale = min(1.0, self.grad_clip / max(grad_norm, 1e-8)) if self.grad_clip > 0 else 1.0

        bc1 = 1.0 - (self.beta1 ** self.step_count)
        bc2 = 1.0 - (self.beta2 ** self.step_count)

        for k, w in params.items():
            g = grads[k] * clip_scale
            self.m[k] = self.beta1 * self.m[k] + (1.0 - self.beta1) * g
            self.v[k] = self.beta2 * self.v[k] + (1.0 - self.beta2) * (g * g)
            m_hat = self.m[k] / bc1
            v_hat = self.v[k] / bc2
            # Decoupled weight decay on 2D weights only (never biases or LayerNorm scales)
            if w.ndim >= 2 and self.weight_decay > 0.0:
                w *= 1.0 - self.lr * self.weight_decay
            w -= (self.lr * m_hat / (np.sqrt(v_hat) + self.eps)).astype(np.float32)
        return grad_norm
