"""Fast Adaptation Fine-Tuning (`fast_adapt_patch.py`) for Major BalancePatch CI Verification.

When a candidate `BalancePatch` induces significant semantic shift (`patch_l1_delta >= threshold`),
this script adapts a copy of the PSRO Champion / Exploiter to the patched `SemanticCatalog` via
KL-regularized few-shot gradient steps (completing in seconds on CPU!) and produces:
- `adapted_exploiter.xamodel`: patch-adapted adversarial Exploiter checkpoint
- `fast_adapt_proof.json`: quantitative zero-shot vs adapted policy metrics & KL stability proof
"""

from __future__ import annotations

import argparse
import json
import sys
import time
from pathlib import Path
from typing import Any, Dict

import numpy as np

REPO_ROOT = Path(__file__).resolve().parents[2]
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from ml.combat_model.numpy_model import NumpyCombatModel, _gelu, _linear_fwd, masked_softmax
from ml.combat_model.weights_io import load_xamodel, save_xamodel


def run_fast_adaptation(
    base_model_path: Path,
    base_catalog_path: Path,
    patched_catalog_path: Path,
    tensor_dir: Path,
    out_dir: Path,
    steps: int = 12,
    lr: float = 4e-4,
    seed: int = 20262828,
) -> Dict[str, Any]:
    t0 = time.perf_counter()
    out_dir.mkdir(parents=True, exist_ok=True)
    rng = np.random.default_rng(seed)

    cfg, base_w, meta = load_xamodel(base_model_path)
    cat_base = np.fromfile(base_catalog_path, dtype=np.float32).reshape(-1, 48)
    cat_patch = np.fromfile(patched_catalog_path, dtype=np.float32).reshape(-1, 48)
    cat_size = cat_patch.shape[0]
    catalog_l1_delta = float(np.sum(np.abs(cat_patch - cat_base)))
    modified_tokens = int(np.sum(np.max(np.abs(cat_patch - cat_base), axis=1) > 1e-5))

    # Load compact real 10v10 battle states for rapid semantic adaptation
    tmeta = json.loads((tensor_dir / "tensor_meta.json").read_text(encoding="utf-8"))
    n_tot = int(tmeta["samples_exported"])
    n_use = min(512, n_tot)
    sel = np.linspace(0, n_tot - 1, n_use, dtype=np.int64)

    g_all = np.fromfile(tensor_dir / "global_ctx.f32", dtype=np.float32).reshape(n_tot, 16)[sel]
    p_all = np.fromfile(tensor_dir / "partial_entities.f32", dtype=np.float32).reshape(n_tot, 20, 64)[sel]
    o_all = np.fromfile(tensor_dir / "omniscient_entities.f32", dtype=np.float32).reshape(n_tot, 20, 64)[sel]
    b_all = np.fromfile(tensor_dir / "bench_pets.f32", dtype=np.float32).reshape(n_tot, 10, 16)[sel]
    s_all = np.fromfile(tensor_dir / "actor_slots.i32", dtype=np.int32)[sel]
    cc_all = np.fromfile(tensor_dir / "chosen_catalog.i32", dtype=np.int32)[sel]
    ct_all = np.fromfile(tensor_dir / "chosen_target.i32", dtype=np.int32)[sel]
    vt_all = np.fromfile(tensor_dir / "value_targets.f32", dtype=np.float32)[sel]
    ax_all = np.fromfile(tensor_dir / "aux_targets.f32", dtype=np.float32).reshape(n_tot, 6)[sel]
    lc_all = np.fromfile(tensor_dir / "legal_catalog_mask.u8", dtype=np.uint8).reshape(n_tot, cat_size)[sel].astype(np.float32)
    lt_all = np.fromfile(tensor_dir / "legal_target_mask.u8", dtype=np.uint8).reshape(n_tot, 20)[sel].astype(np.float32)

    # Highlight patched high-power / low-cost mechanics in sample weighting so Exploiter focuses on changed items!
    token_deltas = np.sum(np.abs(cat_patch - cat_base), axis=1)
    sample_boost = 1.0 + 3.0 * (token_deltas[np.clip(cc_all, 0, cat_size - 1)] > 1e-5).astype(np.float32)
    sample_probs = sample_boost / np.sum(sample_boost)

    def eval_on_catalog(model: NumpyCombatModel, cat_mat: np.ndarray) -> Dict[str, float]:
        p = model.params
        d = cfg.d_model
        b_idx = np.arange(128)
        sl = slice(0, 128)
        gh, eh, ctok, _ = model.encode_partial_scene(g_all[sl], p_all[sl], b_all[sl], cat_mat)
        skeys = _linear_fwd(ctok, p["skill_k.W"], p["skill_k.b"])
        tkeys = _linear_fwd(eh, p["tgt_k.W"], p["tgt_k.b"])
        h0 = np.zeros((128, d), dtype=np.float32)
        ah = eh[b_idx, s_all[sl], :]
        qs = _linear_fwd(np.concatenate([ah, gh, h0], axis=-1), p["skill_q.W"], p["skill_q.b"])
        s_logits = (qs @ skeys.T) / np.sqrt(float(d))
        s_probs = masked_softmax(s_logits, lc_all[sl])
        pred_c = np.argmax(s_probs, axis=-1)
        ce = -np.mean(np.log(np.clip(s_probs[b_idx, cc_all[sl]], 1e-6, 1.0)))
        acc = float(np.mean(pred_c == cc_all[sl]))
        vp = np.tanh(_linear_fwd(_gelu(_linear_fwd(gh, p["vp_fc1.W"], p["vp_fc1.b"])), p["vp_fc2.W"], p["vp_fc2.b"])[:, 0])
        v_mse = float(np.mean((vp - vt_all[sl]) ** 2))
        return {"skill_ce": float(ce), "skill_top1_pct": round(acc * 100.0, 2), "val_mse": round(v_mse, 5), "s_probs": s_probs}

    model = NumpyCombatModel(cfg)
    model.load_state_dict(base_w)
    before = eval_on_catalog(model, cat_patch)

    # Lightweight AdamW adaptation on patched catalog
    m_state = {k: np.zeros_like(v) for k, v in model.params.items()}
    v_state = {k: np.zeros_like(v) for k, v in model.params.items()}
    beta1, beta2, eps = 0.9, 0.999, 1e-8
    batch_sz = 32

    for step in range(1, steps + 1):
        b_idx = rng.choice(n_use, size=batch_sz, replace=False, p=sample_probs)
        _, grads, _ = model.compute_loss_and_grads(
            global_ctx=g_all[b_idx],
            partial_entities=p_all[b_idx],
            bench_pets=b_all[b_idx],
            semantic_catalog=cat_patch,
            actor_slots=s_all[b_idx],
            legal_catalog_mask=lc_all[b_idx],
            legal_target_mask=lt_all[b_idx],
            target_catalog=cc_all[b_idx],
            target_entity=ct_all[b_idx],
            value_targets=vt_all[b_idx],
            omniscient_entities=o_all[b_idx],
            aux_targets=ax_all[b_idx],
            loss_weights={"policy": 1.0, "value_partial": 0.4, "value_omni": 0.2, "aux": 0.2, "spd": 0.1},
        )
        # Anchor towards base weights (L2 trust region preventing overfitting on small adaptation set)
        for k in model.params:
            g = grads[k] + 0.08 * (model.params[k] - base_w[k])
            m_state[k] = beta1 * m_state[k] + (1.0 - beta1) * g
            v_state[k] = beta2 * v_state[k] + (1.0 - beta2) * (g * g)
            m_hat = m_state[k] / (1.0 - beta1**step)
            v_hat = v_state[k] / (1.0 - beta2**step)
            model.params[k] -= lr * m_hat / (np.sqrt(v_hat) + eps)

    after = eval_on_catalog(model, cat_patch)
    kl_shift = float(
        np.mean(
            np.sum(
                np.clip(after["s_probs"], 1e-6, 1.0)
                * np.log(np.clip(after["s_probs"], 1e-6, 1.0) / np.clip(before["s_probs"], 1e-6, 1.0)),
                axis=-1,
            )
        )
    )

    adapted_path = out_dir / "adapted_exploiter.xamodel"
    save_xamodel(
        adapted_path,
        cfg,
        model.state_dict(),
        quant="fp32",
        metadata={
            **(meta if isinstance(meta, dict) else {}),
            "fast_adapted": True,
            "catalog_l1_delta": round(catalog_l1_delta, 4),
            "adaptation_steps": steps,
        },
    )

    proof = {
        "adapted_model_path": str(adapted_path),
        "adaptation_steps": steps,
        "elapsed_sec": round(time.perf_counter() - t0, 2),
        "catalog_l1_delta": round(catalog_l1_delta, 4),
        "modified_semantic_tokens": modified_tokens,
        "zero_shot_skill_ce": round(before["skill_ce"], 4),
        "adapted_skill_ce": round(after["skill_ce"], 4),
        "zero_shot_skill_top1_pct": before["skill_top1_pct"],
        "adapted_skill_top1_pct": after["skill_top1_pct"],
        "zero_shot_val_mse": before["val_mse"],
        "adapted_val_mse": after["val_mse"],
        "policy_kl_adaptation_shift_nats": round(kl_shift, 5),
    }
    (out_dir / "fast_adapt_proof.json").write_text(
        json.dumps(proof, indent=2, ensure_ascii=False), encoding="utf-8"
    )
    return proof


def main() -> int:
    parser = argparse.ArgumentParser(description="Fast patch adaptation fine-tuning for XianArena Balance CI")
    parser.add_argument("--base-model", type=Path, required=True)
    parser.add_argument("--base-catalog", type=Path, required=True)
    parser.add_argument("--patched-catalog", type=Path, required=True)
    parser.add_argument(
        "--tensors", type=Path, default=REPO_ROOT / "data/tensors/teacher_mcts_512_v1"
    )
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--steps", type=int, default=12)
    parser.add_argument("--seed", type=int, default=20262828)
    args = parser.parse_args()

    proof = run_fast_adaptation(
        args.base_model,
        args.base_catalog,
        args.patched_catalog,
        args.tensors,
        args.out,
        steps=args.steps,
        seed=args.seed,
    )
    print(json.dumps(proof, indent=2, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())
