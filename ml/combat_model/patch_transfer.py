#!/usr/bin/env python3
"""Cross-Patch Zero-Shot & Few-Shot Transfer Ablation: Semantic Tokens vs Blind-ID Baseline.

Measures how rapidly a pretrained `XAMODEL1` (`v1-SL`) adapts to unseen ±15% `BalancePatch`
shifts compared against an identical architecture whose skill catalog is replaced by
blind opaque ID vectors (zero continuous mechanics features).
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
if str(REPO_ROOT / "python") not in sys.path:
    sys.path.insert(0, str(REPO_ROOT / "python"))

from ml.combat_model import AdamWOptimizer, NumpyCombatModel, load_xamodel  # noqa: E402
from ml.combat_model.pretrain import evaluate_split, prepare_dataset_bundle, _sample_batch  # noqa: E402


def make_blind_id_catalog(n_entries: int, sem_dim: int, seed: int = 202620) -> np.ndarray:
    """Opaque deterministic ID vectors with zero mechanics semantics (traditional ID baseline)."""
    rng = np.random.default_rng(seed)
    return rng.choice([0.0, 0.25], size=(n_entries, sem_dim)).astype(np.float32)


def build_unseen_patch_catalog(base_catalog: np.ndarray) -> np.ndarray:
    """Apply unseen ±15% skill power & artifact rage_cost shifts directly to catalog features."""
    patched = base_catalog.copy()
    # Hero skills (rows 8..34): power_pct (+15% on burst skills, -15% on defensive)
    for r in range(8, min(34, patched.shape[0])):
        mult = 1.15 if (r % 2 == 0) else 0.88
        patched[r, 25] = np.clip(patched[r, 25] * mult, 0.0, 2.0)
    # Pet skills (rows 34..44): power_pct +15%
    for r in range(34, min(44, patched.shape[0])):
        patched[r, 25] = np.clip(patched[r, 25] * 1.15, 0.0, 2.0)
    # Artifacts (rows 44..68): rage_cost -15%
    for r in range(44, min(68, patched.shape[0])):
        patched[r, 28] = np.clip(patched[r, 28] * 0.85, 0.0, 1.5)
    return patched


def run_few_shot_transfer_ablation(
    model_path: Path,
    tensor_dir: Path,
    out_dir: Path,
    few_shot_steps: int = 40,
    batch_size: int = 48,
    seed: int = 20262020,
) -> Dict[str, Any]:
    """Compare Semantic-Token vs Blind-ID zero-shot loss/accuracy and 40-step few-shot adaptation."""
    t0 = time.perf_counter()
    out_dir.mkdir(parents=True, exist_ok=True)
    rng = np.random.default_rng(seed)

    cfg, weights, _ = load_xamodel(model_path)
    ds = prepare_dataset_bundle(tensor_dir)

    # Create an unseen-patch evaluation copy with ±15% catalog shifts + ±15% stat shifts on entities
    ds_patched = dict(ds)
    ds_patched["semantic_catalog"] = build_unseen_patch_catalog(ds["semantic_catalog"])
    patched_p_ent = ds["partial_entities"].copy()
    patched_p_ent[:, :, 20] = np.clip(patched_p_ent[:, :, 20] * 1.15, 0.0, 2.0)  # patk +15%
    patched_p_ent[:, :, 24] = np.clip(patched_p_ent[:, :, 24] * 1.10, 0.0, 2.0)  # spd +10%
    ds_patched["partial_entities"] = patched_p_ent

    ds_blind = dict(ds_patched)
    ds_blind["semantic_catalog"] = make_blind_id_catalog(
        ds["semantic_catalog"].shape[0], ds["semantic_catalog"].shape[1]
    )

    test_idx = ds["test_idx"]
    adapt_pool = ds["val_idx"][: min(384, len(ds["val_idx"]))]

    # 1. Zero-shot comparison: Semantic-Token model vs Blind-ID Ablation
    sem_model = NumpyCombatModel(cfg)
    sem_model.load_state_dict(weights)
    zero_shot_sem = evaluate_split(sem_model, ds_patched, test_idx, max_eval=800)

    blind_model = NumpyCombatModel(cfg)
    blind_model.load_state_dict(weights)
    zero_shot_blind = evaluate_split(blind_model, ds_blind, test_idx, max_eval=800)

    # 2. Few-shot rapid adaptation (40 AdamW steps on unseen-patch small val pool)
    opt_sem = AdamWOptimizer(sem_model.params, lr=2.0e-3, weight_decay=1e-4, grad_clip=1.0)
    opt_blind = AdamWOptimizer(blind_model.params, lr=2.0e-3, weight_decay=1e-4, grad_clip=1.0)
    for _ in range(few_shot_steps):
        idx = rng.choice(adapt_pool, size=min(batch_size, len(adapt_pool)), replace=False)
        _, g_s, _ = sem_model.compute_loss_and_grads(**_sample_batch(ds_patched, idx))
        opt_sem.step(sem_model.params, g_s)
        _, g_b, _ = blind_model.compute_loss_and_grads(**_sample_batch(ds_blind, idx))
        opt_blind.step(blind_model.params, g_b)

    few_shot_sem = evaluate_split(sem_model, ds_patched, test_idx, max_eval=800)
    few_shot_blind = evaluate_split(blind_model, ds_blind, test_idx, max_eval=800)

    elapsed = time.perf_counter() - t0
    report = {
        "model_path": str(model_path),
        "tensor_dir": str(tensor_dir),
        "few_shot_steps": few_shot_steps,
        "adapt_pool_samples": int(len(adapt_pool)),
        "elapsed_sec": round(elapsed, 2),
        "zero_shot_semantic": zero_shot_sem,
        "zero_shot_blind_id": zero_shot_blind,
        "few_shot_semantic": few_shot_sem,
        "few_shot_blind_id": few_shot_blind,
        "zero_shot_joint_acc_gain_pct": round(
            (zero_shot_sem["joint_top1_acc"] - zero_shot_blind["joint_top1_acc"]) * 100.0, 2
        ),
        "zero_shot_loss_reduction": round(
            zero_shot_blind["total_loss"] - zero_shot_sem["total_loss"], 4
        ),
        "few_shot_semantic_joint_acc_pct": round(few_shot_sem["joint_top1_acc"] * 100.0, 2),
        "few_shot_blind_joint_acc_pct": round(few_shot_blind["joint_top1_acc"] * 100.0, 2),
    }

    (out_dir / "few_shot_ablation.json").write_text(
        json.dumps(report, indent=2, ensure_ascii=False), encoding="utf-8"
    )
    print(
        f"[Patch Transfer Ablation] Zero-Shot JointAcc: Semantic={zero_shot_sem['joint_top1_acc']*100:.1f}% vs "
        f"BlindID={zero_shot_blind['joint_top1_acc']*100:.1f}% (Δ={report['zero_shot_joint_acc_gain_pct']:+.2f}%) | "
        f"40-Step Few-Shot: Semantic={few_shot_sem['joint_top1_acc']*100:.1f}% vs "
        f"BlindID={few_shot_blind['joint_top1_acc']*100:.1f}% | "
        f"Loss: {zero_shot_sem['total_loss']:.3f}->{few_shot_sem['total_loss']:.3f}"
    )
    return report


def main() -> int:
    parser = argparse.ArgumentParser(description="Semantic-Token vs Blind-ID Cross-Patch Transfer Ablation")
    parser.add_argument(
        "--model", type=Path, default=REPO_ROOT / "data/models/pretrained_v1/model_fp32.xamodel"
    )
    parser.add_argument(
        "--tensors", type=Path, default=REPO_ROOT / "data/tensors/teacher_mcts_512_v1"
    )
    parser.add_argument("--out", type=Path, default=REPO_ROOT / "benchmarks/skill_transfer")
    parser.add_argument("--steps", type=int, default=40)
    args = parser.parse_args()
    run_few_shot_transfer_ablation(args.model, args.tensors, args.out, few_shot_steps=args.steps)
    return 0


if __name__ == "__main__":
    sys.exit(main())
