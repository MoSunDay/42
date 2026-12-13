#!/usr/bin/env python3
"""Two-Stage Multi-Task Mechanics Comprehension Pretraining Pipeline (`v1-SL`).

Trains `NumpyCombatModel` (exporting portable `XAMODEL1` FP32/FP16/INT8 + ONNX Opset 17)
with strict battle-isolated Train/Val/Test splits (`split_ids == 0/1/2`):
  - Stage 1 (Broad Foundation): mixed reanalyzed + SM-MCTS batches with strong auxiliary
    mechanics losses (20-unit battlefield speed-order inference under Fog-of-War, damage,
    lethal/kill, ally survival, seal/cleanse status outcomes, immediate tactical reward).
  - Stage 2 (SM-MCTS Tactical Distillation): high-weight soft KL policy distillation
    `KL(π_MCTS || π_θ)` + CTDE dual critic (`V_partial` + `V_omni`) + 1-step AR teammate
    coordination (`coord_proj`).
"""

from __future__ import annotations

import argparse
import json
import math
import sys
import time
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple

import numpy as np

REPO_ROOT = Path(__file__).resolve().parents[2]
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))
if str(REPO_ROOT / "python") not in sys.path:
    sys.path.insert(0, str(REPO_ROOT / "python"))

from ml.combat_model import (  # noqa: E402
    AdamWOptimizer,
    CombatModelConfig,
    NumpyCombatModel,
    export_minimal_onnx,
    save_xamodel,
)
from xianarena_ml.tokenizer import load_exported_tensor_dataset  # noqa: E402


def build_prev_coord_arrays(ds: Dict[str, Any]) -> Tuple[np.ndarray, np.ndarray]:
    """Derive 1-step speed-ordered AR teammate coordination `(prev_cat, prev_tgt)` per turn group."""
    n = len(ds["actor_slots"])
    prev_cat = np.full(n, -1, dtype=np.int32)
    prev_tgt = np.full(n, -1, dtype=np.int32)
    if "turn_group_ids" not in ds:
        return prev_cat, prev_tgt

    groups: Dict[int, List[int]] = {}
    tids = ds["turn_group_ids"]
    for idx in range(n):
        groups.setdefault(int(tids[idx]), []).append(idx)

    p_ent = ds["partial_entities"]
    slots = ds["actor_slots"]
    c_cat = ds["chosen_catalog"]
    c_tgt = ds["chosen_target"]

    for indices in groups.values():
        if len(indices) <= 1:
            continue
        # Sort by descending own speed (channel 24), tie-break by actor slot
        indices.sort(key=lambda i: (-float(p_ent[i, int(slots[i]), 24]), int(slots[i])))
        for pos in range(1, len(indices)):
            cur = indices[pos]
            prv = indices[pos - 1]
            prev_cat[cur] = int(c_cat[prv])
            prev_tgt[cur] = int(c_tgt[prv])
    return prev_cat, prev_tgt


def prepare_dataset_bundle(tensor_dir: Path) -> Dict[str, Any]:
    """Load exported binary tensors and attach derived AR coordination + split index arrays."""
    ds = load_exported_tensor_dataset(tensor_dir)
    prev_cat, prev_tgt = build_prev_coord_arrays(ds)
    ds["prev_coord_cat"] = prev_cat
    ds["prev_coord_tgt"] = prev_tgt
    splits = ds["split_ids"]
    ds["train_idx"] = np.where(splits == 0)[0]
    ds["val_idx"] = np.where(splits == 1)[0]
    ds["test_idx"] = np.where(splits == 2)[0]
    return ds


def _sample_batch(ds: Dict[str, Any], indices: np.ndarray) -> Dict[str, np.ndarray]:
    return {
        "global_ctx": ds["global_ctx"][indices],
        "partial_entities": ds["partial_entities"][indices],
        "omniscient_entities": ds["omniscient_entities"][indices],
        "bench_pets": ds["bench_pets"][indices],
        "semantic_catalog": ds["semantic_catalog"],
        "actor_slots": ds["actor_slots"][indices],
        "legal_catalog_mask": ds["legal_catalog_mask"][indices].astype(np.float32),
        "legal_target_mask": ds["legal_target_mask"][indices].astype(np.float32),
        "target_catalog": ds["chosen_catalog"][indices],
        "target_entity": ds["chosen_target"][indices],
        "value_targets": ds["value_targets"][indices],
        "soft_policy_cat": ds["soft_policy_cat"][indices],
        "soft_policy_tgt": ds["soft_policy_tgt"][indices],
        "soft_policy_prob": ds["soft_policy_prob"][indices],
        "aux_targets": ds["aux_targets"][indices],
        "prev_coord_cat": ds["prev_coord_cat"][indices],
        "prev_coord_tgt": ds["prev_coord_tgt"][indices],
    }


def _compute_speed_concordance(
    spd_pred: np.ndarray, omni_entities: np.ndarray
) -> Tuple[float, float]:
    """Compute 20-unit pairwise speed-order concordance accuracy (overall & cross-team Fog-of-War)."""
    b = spd_pred.shape[0]
    all_correct = 0
    all_total = 0
    cross_correct = 0
    cross_total = 0

    for i in range(b):
        alive = omni_entities[i, :, 3] > 0.5
        true_rank = omni_entities[i, :, 54]
        pred_rank = spd_pred[i]
        alive_idx = np.where(alive)[0]
        m = len(alive_idx)
        for a_pos in range(m):
            u = int(alive_idx[a_pos])
            for b_pos in range(a_pos + 1, m):
                v = int(alive_idx[b_pos])
                dt = float(true_rank[u] - true_rank[v])
                if abs(dt) < 1e-4:
                    continue
                dp = float(pred_rank[u] - pred_rank[v])
                ok = (dt > 0.0 and dp > 0.0) or (dt < 0.0 and dp < 0.0)
                all_total += 1
                if ok:
                    all_correct += 1
                if (u < 10) != (v < 10):
                    cross_total += 1
                    if ok:
                        cross_correct += 1

    all_acc = float(all_correct) / float(max(all_total, 1))
    cross_acc = float(cross_correct) / float(max(cross_total, 1))
    return all_acc, cross_acc


def evaluate_split(
    model: NumpyCombatModel,
    ds: Dict[str, Any],
    split_indices: np.ndarray,
    max_eval: int = 1024,
    batch_size: int = 128,
) -> Dict[str, float]:
    """Evaluate policy distillation, CTDE value calibration & mechanics auxiliary accuracy."""
    if len(split_indices) == 0:
        return {}
    if len(split_indices) > max_eval:
        stride = max(1, len(split_indices) // max_eval)
        eval_idx = split_indices[::stride][:max_eval]
    else:
        eval_idx = split_indices

    n = len(eval_idx)
    total_loss_sum = 0.0
    skill_loss_sum = 0.0
    target_loss_sum = 0.0
    vp_mse_sum = 0.0
    vo_mse_sum = 0.0
    aux_mse_sum = 0.0
    spd_mse_sum = 0.0

    skill_top1 = 0
    skill_top3 = 0
    target_top1 = 0
    joint_top1 = 0
    vp_sign_ok = 0
    vo_sign_ok = 0

    dmg_abs_err = 0.0
    kill_tp = kill_fp = kill_fn = kill_tn = 0
    seal_ok = 0
    cleanse_ok = 0

    spd_preds_list: List[np.ndarray] = []
    omni_list: List[np.ndarray] = []

    for start in range(0, n, batch_size):
        chunk = eval_idx[start : start + batch_size]
        batch = _sample_batch(ds, chunk)
        m, _, dbg = model.compute_loss_and_grads(**batch)
        bs = len(chunk)

        total_loss_sum += m["total_loss"] * bs
        skill_loss_sum += m["skill_loss"] * bs
        target_loss_sum += m["target_loss"] * bs
        vp_mse_sum += m["value_partial_loss"] * bs
        vo_mse_sum += m["value_omni_loss"] * bs
        aux_mse_sum += m["aux_loss"] * bs
        spd_mse_sum += m["spd_order_loss"] * bs

        s_probs = dbg["skill_probs"]
        t_probs = dbg["target_probs"]
        t_cat = batch["target_catalog"]
        t_ent = batch["target_entity"]

        pred_cat = np.argmax(s_probs, axis=-1)
        pred_tgt = np.argmax(t_probs, axis=-1)
        top3_cat = np.argsort(-s_probs, axis=-1)[:, :3]

        skill_top1 += int(np.sum(pred_cat == t_cat))
        skill_top3 += int(np.sum(np.any(top3_cat == t_cat[:, None], axis=-1)))
        target_top1 += int(np.sum(pred_tgt == t_ent))
        joint_top1 += int(np.sum((pred_cat == t_cat) & (pred_tgt == t_ent)))

        v_true = batch["value_targets"]
        vp_sign_ok += int(np.sum((dbg["value_partial"] >= 0.0) == (v_true >= 0.0)))
        vo_sign_ok += int(np.sum((dbg["value_omni"] >= 0.0) == (v_true >= 0.0)))

        aux_p = dbg["aux_pred"]
        aux_t = batch["aux_targets"]
        dmg_abs_err += float(np.sum(np.abs(aux_p[:, 0] - aux_t[:, 0])))

        kp = aux_p[:, 1] >= 0.5
        kt = aux_t[:, 1] >= 0.5
        kill_tp += int(np.sum(kp & kt))
        kill_fp += int(np.sum(kp & (~kt)))
        kill_fn += int(np.sum((~kp) & kt))
        kill_tn += int(np.sum((~kp) & (~kt)))

        seal_ok += int(np.sum((aux_p[:, 3] >= 0.5) == (aux_t[:, 3] >= 0.5)))
        cleanse_ok += int(np.sum((aux_p[:, 4] >= 0.5) == (aux_t[:, 4] >= 0.5)))

        # Subsample speed-order concordance (unique turns) to keep eval fast
        if len(spd_preds_list) < 2:
            spd_preds_list.append(dbg["spd_pred"][:64])
            omni_list.append(batch["omniscient_entities"][:64])

    spd_all_acc, spd_cross_acc = _compute_speed_concordance(
        np.concatenate(spd_preds_list, axis=0), np.concatenate(omni_list, axis=0)
    )
    kill_acc = float(kill_tp + kill_tn) / float(max(n, 1))
    kill_prec = float(kill_tp) / float(max(kill_tp + kill_fp, 1))
    kill_rec = float(kill_tp) / float(max(kill_tp + kill_fn, 1))
    kill_f1 = (2.0 * kill_prec * kill_rec) / max(kill_prec + kill_rec, 1e-8)

    return {
        "samples": float(n),
        "total_loss": total_loss_sum / n,
        "skill_loss": skill_loss_sum / n,
        "target_loss": target_loss_sum / n,
        "skill_top1_acc": skill_top1 / n,
        "skill_top3_acc": skill_top3 / n,
        "target_top1_acc": target_top1 / n,
        "joint_top1_acc": joint_top1 / n,
        "value_partial_mse": vp_mse_sum / n,
        "value_omni_mse": vo_mse_sum / n,
        "value_partial_sign_acc": vp_sign_ok / n,
        "value_omni_sign_acc": vo_sign_ok / n,
        "aux_mse": aux_mse_sum / n,
        "spd_order_mse": spd_mse_sum / n,
        "spd_order_pairwise_acc": spd_all_acc,
        "spd_order_cross_team_acc": spd_cross_acc,
        "damage_norm_mae": dmg_abs_err / n,
        "kill_acc": kill_acc,
        "kill_f1": kill_f1,
        "seal_acc": seal_ok / n,
        "cleanse_revive_acc": cleanse_ok / n,
    }


def cosine_lr(base_lr: float, min_lr: float, step: int, total_steps: int) -> float:
    if total_steps <= 1:
        return base_lr
    t = min(max(step / float(total_steps - 1), 0.0), 1.0)
    return min_lr + 0.5 * (base_lr - min_lr) * (1.0 + math.cos(math.pi * t))


def run_pretraining(
    mcts_dir: Path,
    reanalyzed_dir: Optional[Path],
    out_dir: Path,
    preset: str = "micro",
    stage1_steps: int = 300,
    stage2_steps: int = 360,
    batch_size: int = 64,
    lr_stage1: float = 5e-3,
    lr_stage2: float = 2.5e-3,
    eval_every: int = 60,
    seed: int = 20261919,
) -> Dict[str, Any]:
    """Execute full 2-stage curriculum multi-task pretraining and export `v1-SL` artifacts."""
    t_start = time.perf_counter()
    out_dir.mkdir(parents=True, exist_ok=True)
    rng = np.random.default_rng(seed)

    if preset == "micro":
        cfg = CombatModelConfig.micro()
    elif preset == "lite":
        cfg = CombatModelConfig.lite()
    elif preset == "production":
        cfg = CombatModelConfig.production()
    else:
        raise ValueError(f"Unknown preset: {preset}")

    ds_mcts = prepare_dataset_bundle(mcts_dir)
    ds_broad = prepare_dataset_bundle(reanalyzed_dir) if (reanalyzed_dir and reanalyzed_dir.exists()) else None

    model = NumpyCombatModel(cfg, seed=seed)
    opt = AdamWOptimizer(model.params, lr=lr_stage1, weight_decay=1e-4, grad_clip=1.0)

    init_val = evaluate_split(model, ds_mcts, ds_mcts["val_idx"], max_eval=640)
    best_val_score = -1e9
    best_weights = model.state_dict()
    history: List[Dict[str, Any]] = [
        {"stage": 0, "step": 0, "lr": lr_stage1, "val": init_val}
    ]

    # ---- Stage 1: Broad Foundation + Mechanics Auxiliary Comprehension ----
    # Note: on legacy/reanalyzed batches we supervise ONLY value + mechanics + speed-order
    # (policy weights = 0.0) so we NEVER imitate uncalibrated Legacy policy mistakes, while
    # SM-MCTS batches supervise full soft KL policy distillation + mechanics!
    lw_stage1_broad_mech = {
        "policy_skill": 0.0,
        "policy_target": 0.0,
        "value_partial": 0.60,
        "value_omni": 0.60,
        "aux": 0.90,
        "spd_order": 1.20,
    }
    lw_stage1_mcts = {
        "policy_skill": 1.25,
        "policy_target": 1.25,
        "value_partial": 0.55,
        "value_omni": 0.55,
        "aux": 0.65,
        "spd_order": 1.00,
    }
    for s in range(1, stage1_steps + 1):
        opt.lr = cosine_lr(lr_stage1, lr_stage1 * 0.25, s - 1, stage1_steps)
        use_broad = (ds_broad is not None) and (len(ds_broad["train_idx"]) >= batch_size) and (s % 2 == 1)
        src = ds_broad if use_broad else ds_mcts
        lw_cur = lw_stage1_broad_mech if use_broad else lw_stage1_mcts
        idx = rng.choice(src["train_idx"], size=min(batch_size, len(src["train_idx"])), replace=False)
        batch = _sample_batch(src, idx)
        tr_m, grads, _ = model.compute_loss_and_grads(**batch, loss_weights=lw_cur)
        opt.step(model.params, grads)

        if s % eval_every == 0 or s == stage1_steps:
            val_m = evaluate_split(model, ds_mcts, ds_mcts["val_idx"], max_eval=640)
            score = val_m["joint_top1_acc"] + 0.25 * val_m["spd_order_pairwise_acc"] - 0.12 * val_m["total_loss"]
            if score > best_val_score:
                best_val_score = score
                best_weights = model.state_dict()
            history.append(
                {"stage": 1, "step": s, "lr": opt.lr, "train_loss": tr_m["total_loss"], "val": val_m}
            )
            print(
                f"[Stage 1 | step {s:4d}/{stage1_steps}] lr={opt.lr:.5f} | "
                f"val_loss={val_m['total_loss']:.3f} skill={val_m['skill_top1_acc']*100:.1f}% "
                f"tgt={val_m['target_top1_acc']*100:.1f}% joint={val_m['joint_top1_acc']*100:.1f}% | "
                f"spd_ord={val_m['spd_order_pairwise_acc']*100:.1f}% kill={val_m['kill_acc']*100:.1f}%"
            )

    # ---- Stage 2: 100% Pure SM-MCTS Tactical Policy & Value Distillation ----
    lw_stage2 = {
        "policy_skill": 1.50,
        "policy_target": 1.50,
        "value_partial": 0.65,
        "value_omni": 0.65,
        "aux": 0.45,
        "spd_order": 0.70,
    }
    for s in range(1, stage2_steps + 1):
        opt.lr = cosine_lr(lr_stage2, lr_stage2 * 0.08, s - 1, stage2_steps)
        src = ds_mcts
        idx = rng.choice(src["train_idx"], size=min(batch_size, len(src["train_idx"])), replace=False)
        batch = _sample_batch(src, idx)
        tr_m, grads, _ = model.compute_loss_and_grads(**batch, loss_weights=lw_stage2)
        opt.step(model.params, grads)

        if s % eval_every == 0 or s == stage2_steps:
            val_m = evaluate_split(model, ds_mcts, ds_mcts["val_idx"], max_eval=640)
            score = val_m["joint_top1_acc"] + 0.25 * val_m["spd_order_pairwise_acc"] - 0.12 * val_m["total_loss"]
            if score > best_val_score:
                best_val_score = score
                best_weights = model.state_dict()
            history.append(
                {
                    "stage": 2,
                    "step": stage1_steps + s,
                    "lr": opt.lr,
                    "train_loss": tr_m["total_loss"],
                    "val": val_m,
                }
            )
            print(
                f"[Stage 2 | step {s:4d}/{stage2_steps}] lr={opt.lr:.5f} | "
                f"val_loss={val_m['total_loss']:.3f} skill={val_m['skill_top1_acc']*100:.1f}% "
                f"tgt={val_m['target_top1_acc']*100:.1f}% joint={val_m['joint_top1_acc']*100:.1f}% | "
                f"spd_ord={val_m['spd_order_pairwise_acc']*100:.1f}% kill={val_m['kill_acc']*100:.1f}%"
            )

    # Restore best validation checkpoint & evaluate strictly untouched Test split!
    model.load_state_dict(best_weights)
    final_val = evaluate_split(model, ds_mcts, ds_mcts["val_idx"], max_eval=2000)
    final_test = evaluate_split(model, ds_mcts, ds_mcts["test_idx"], max_eval=2000)
    broad_test = (
        evaluate_split(model, ds_broad, ds_broad["test_idx"], max_eval=1000)
        if ds_broad is not None
        else {}
    )

    elapsed_sec = time.perf_counter() - t_start
    meta = {
        "model_tag": "xianarena_v1_sl",
        "preset": preset,
        "seed": seed,
        "stage1_steps": stage1_steps,
        "stage2_steps": stage2_steps,
        "batch_size": batch_size,
        "elapsed_sec": round(elapsed_sec, 2),
        "test_metrics": final_test,
    }

    p_fp32 = save_xamodel(out_dir / "model_fp32.xamodel", cfg, model.state_dict(), quant="fp32", metadata=meta)
    p_fp16 = save_xamodel(out_dir / "model_fp16.xamodel", cfg, model.state_dict(), quant="fp16", metadata=meta)
    p_int8 = save_xamodel(out_dir / "model_int8.xamodel", cfg, model.state_dict(), quant="int8", metadata=meta)
    p_onnx = export_minimal_onnx(out_dir / "model.onnx", cfg, model.state_dict())

    report = {
        "model_tag": "xianarena_v1_sl",
        "preset": preset,
        "parameter_count": model.parameter_count(),
        "elapsed_sec": round(elapsed_sec, 2),
        "datasets": {
            "mcts_dir": str(mcts_dir),
            "mcts_train_samples": int(len(ds_mcts["train_idx"])),
            "mcts_val_samples": int(len(ds_mcts["val_idx"])),
            "mcts_test_samples": int(len(ds_mcts["test_idx"])),
            "reanalyzed_dir": str(reanalyzed_dir) if reanalyzed_dir else None,
            "reanalyzed_train_samples": int(len(ds_broad["train_idx"])) if ds_broad else 0,
        },
        "artifacts": {
            "fp32_xamodel": str(p_fp32),
            "fp16_xamodel": str(p_fp16),
            "int8_xamodel": str(p_int8),
            "onnx": str(p_onnx),
            "fp32_bytes": p_fp32.stat().st_size,
            "int8_bytes": p_int8.stat().st_size,
        },
        "init_val": init_val,
        "best_val": final_val,
        "heldout_test_mcts": final_test,
        "heldout_test_reanalyzed": broad_test,
        "history": history,
    }

    (out_dir / "pretrain_report.json").write_text(
        json.dumps(report, indent=2, ensure_ascii=False), encoding="utf-8"
    )
    (out_dir / "pretrain_report.md").write_text(_render_markdown(report), encoding="utf-8")
    return report


def _render_markdown(rep: Dict[str, Any]) -> str:
    iv = rep["init_val"]
    t = rep["heldout_test_mcts"]
    lines = [
        f"# XianArena 多任务力学理解预训练报告 (`{rep['model_tag']}` / `{rep['preset']}`)",
        "",
        f"- **参数量**: `{rep['parameter_count']:,}` | **总耗时**: `{rep['elapsed_sec']:.1f}s`",
        f"- **严格按对局切分 (MCTS)**: Train `{rep['datasets']['mcts_train_samples']}` / Val `{rep['datasets']['mcts_val_samples']}` / Test `{rep['datasets']['mcts_test_samples']}` (+ Stage-1 Reanalyzed Train `{rep['datasets']['reanalyzed_train_samples']}`)",
        f"- **导出产物**: FP32 `{rep['artifacts']['fp32_bytes']/1024:.1f} KB` | INT8 `{rep['artifacts']['int8_bytes']/1024:.1f} KB` | ONNX Opset 17",
        "",
        "## 独立未见对局测试集 (`split_ids == 2`) 核心指标",
        "",
        "| 指标维度 | 初始化基线 (Val) | 预训练后 (Held-out Test) |",
        "| :--- | :---: | :---: |",
        f"| 总多任务损失 (`total_loss`) | `{iv['total_loss']:.3f}` | **`{t['total_loss']:.3f}`** |",
        f"| 技能 Top-1 / Top-3 蒸馏准确率 | `{iv['skill_top1_acc']*100:.1f}%` / `{iv['skill_top3_acc']*100:.1f}%` | **`{t['skill_top1_acc']*100:.1f}%` / `{t['skill_top3_acc']*100:.1f}%`** |",
        f"| 目标选择 Top-1 准确率 | `{iv['target_top1_acc']*100:.1f}%` | **`{t['target_top1_acc']*100:.1f}%`** |",
        f"| 联合 `(技能+目标)` Top-1 准确率 | `{iv['joint_top1_acc']*100:.1f}%` | **`{t['joint_top1_acc']*100:.1f}%`** |",
        f"| 局部价值 `V_partial` 符号准确率 / MSE | `{iv['value_partial_sign_acc']*100:.1f}%` / `{iv['value_partial_mse']:.3f}` | **`{t['value_partial_sign_acc']*100:.1f}%` / `{t['value_partial_mse']:.3f}`** |",
        f"| 全知 CTDE Critic `V_omni` 符号准确率 / MSE | `{iv['value_omni_sign_acc']*100:.1f}%` / `{iv['value_omni_mse']:.3f}` | **`{t['value_omni_sign_acc']*100:.1f}%` / `{t['value_omni_mse']:.3f}`** |",
        f"| 20 单位全场速度序成对准确率 (全部 / 跨阵营迷雾) | `{iv['spd_order_pairwise_acc']*100:.1f}%` / `{iv['spd_order_cross_team_acc']*100:.1f}%` | **`{t['spd_order_pairwise_acc']*100:.1f}%` / `{t['spd_order_cross_team_acc']*100:.1f}%`** |",
        f"| 回合击杀/倒地预测准确率 / F1 | `{iv['kill_acc']*100:.1f}%` / `{iv['kill_f1']*100:.1f}%` | **`{t['kill_acc']*100:.1f}%` / `{t['kill_f1']*100:.1f}%`** |",
        f"| 伤害归一化 MAE | `{iv['damage_norm_mae']:.3f}` | **`{t['damage_norm_mae']:.3f}`** |",
        f"| 封印命中 / 净化复活状态准确率 | `{iv['seal_acc']*100:.1f}%` / `{iv['cleanse_revive_acc']*100:.1f}%` | **`{t['seal_acc']*100:.1f}%` / `{t['cleanse_revive_acc']*100:.1f}%`** |",
        "",
    ]
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description="XianArena Multi-Task Mechanics Pretraining (v1-SL)")
    parser.add_argument("--mcts-dir", type=Path, default=REPO_ROOT / "data/tensors/teacher_mcts_v1")
    parser.add_argument(
        "--reanalyzed-dir",
        type=Path,
        default=REPO_ROOT / "data/tensors/teacher_reanalyzed_35k_v1",
    )
    parser.add_argument("--out", type=Path, default=REPO_ROOT / "data/models/pretrained_v1")
    parser.add_argument("--preset", choices=["micro", "lite", "production"], default="micro")
    parser.add_argument("--stage1-steps", type=int, default=300)
    parser.add_argument("--stage2-steps", type=int, default=420)
    parser.add_argument("--batch-size", type=int, default=64)
    parser.add_argument("--lr-stage1", type=float, default=5e-3)
    parser.add_argument("--lr-stage2", type=float, default=2.5e-3)
    parser.add_argument("--eval-every", type=int, default=60)
    parser.add_argument("--seed", type=int, default=20261919)
    args = parser.parse_args()

    rep = run_pretraining(
        mcts_dir=args.mcts_dir,
        reanalyzed_dir=args.reanalyzed_dir,
        out_dir=args.out,
        preset=args.preset,
        stage1_steps=args.stage1_steps,
        stage2_steps=args.stage2_steps,
        batch_size=args.batch_size,
        lr_stage1=args.lr_stage1,
        lr_stage2=args.lr_stage2,
        eval_every=args.eval_every,
        seed=args.seed,
    )
    t = rep["heldout_test_mcts"]
    print(
        f"\n[DONE v1-SL] Test joint_acc={t['joint_top1_acc']*100:.1f}% "
        f"(skill={t['skill_top1_acc']*100:.1f}%, tgt={t['target_top1_acc']*100:.1f}%) | "
        f"spd_ord={t['spd_order_pairwise_acc']*100:.1f}% (cross-fog={t['spd_order_cross_team_acc']*100:.1f}%) | "
        f"kill_acc={t['kill_acc']*100:.1f}% | v_omni_sign={t['value_omni_sign_acc']*100:.1f}% | "
        f"saved -> {args.out}"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
