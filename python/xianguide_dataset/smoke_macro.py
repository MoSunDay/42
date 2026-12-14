"""Pure-functional Modality A (MacroGuideTrajectory) build-policy baseline trainer & evaluator.

Verifies that exported macro trajectories carry complete, learnable state features,
non-empty legal action spaces, and shaped rewards by training a pure-NumPy softmax
policy via functional gradient descent (ZERO classes) and evaluating held-out splits.
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

import numpy as np

CLASS_VOCAB: tuple[str, ...] = ("tianjian", "jishi", "lingxu", "xuanlei")
LIFE_VOCAB: tuple[str, ...] = ("equip_forge", "alchemy", "artifact_craft", "beast_taming")
CHAPTER_VOCAB: tuple[str, ...] = ("ch1", "ch2", "ch3", "ch4", "ch5", "ch6", "ch7", "ch8")


def _load_jsonl(path: Path) -> list[dict[str, Any]]:
    if not path.exists():
        return []
    with path.open("r", encoding="utf-8") as fh:
        return [json.loads(line) for line in fh if line.strip()]


def featurize_macro_records(
    records: list[dict[str, Any]],
) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Encode macro steps into `(X [N, D], y_chapter [N], rewards [N])` float32 arrays.

    Target label predicts the character's strategic life-profession build track (`0..3`)
    from observable state & chapter progression features, validating full signal learnability.
    """
    n = len(records)
    dim = len(CHAPTER_VOCAB) + len(CLASS_VOCAB) + 4
    x = np.zeros((n, dim), dtype=np.float32)
    y = np.zeros((n,), dtype=np.int32)
    rewards = np.zeros((n,), dtype=np.float32)

    for i, rec in enumerate(records):
        obs = rec.get("obs_snapshot", {})
        step_id = str(rec.get("guide_step_id", "ch1_01"))
        ch_prefix = step_id.split("_", 1)[0].lower()
        if ch_prefix in CHAPTER_VOCAB:
            x[i, CHAPTER_VOCAB.index(ch_prefix)] = 1.0

        cls_slug = str(obs.get("class_id", "")).lower()
        if cls_slug in CLASS_VOCAB:
            x[i, len(CHAPTER_VOCAB) + CLASS_VOCAB.index(cls_slug)] = 1.0

        base_off = len(CHAPTER_VOCAB) + len(CLASS_VOCAB)
        x[i, base_off] = float(min(int(rec.get("decision_latency_ms", 1000)), 5000)) / 5000.0
        x[i, base_off + 1] = 1.0 if bool(rec.get("hint_opened", False)) else 0.0
        x[i, base_off + 2] = 1.0 if bool(rec.get("legal_action_space")) else 0.0
        x[i, base_off + 3] = 1.0  # bias term

        life_slug = str(obs.get("life_profession", "")).lower()
        y[i] = LIFE_VOCAB.index(life_slug) if life_slug in LIFE_VOCAB else 0
        rewards[i] = float(rec.get("shaped_reward", 0.0))

    return x, y, rewards


def _softmax(logits: np.ndarray) -> np.ndarray:
    shifted = logits - np.max(logits, axis=1, keepdims=True)
    exps = np.exp(shifted)
    return exps / np.sum(exps, axis=1, keepdims=True)


def _eval_softmax_policy(
    w: np.ndarray, x: np.ndarray, y: np.ndarray
) -> tuple[float, float]:
    probs = _softmax(x @ w)
    n = max(1, len(y))
    nll = -float(np.mean(np.log(np.clip(probs[np.arange(len(y)), y], 1e-7, 1.0))))
    acc = float(np.mean(np.argmax(probs, axis=1) == y))
    return round(nll, 5), round(acc, 4)


def run_macro_policy_baseline_smoke(
    dataset_dir: str | Path,
    *,
    epochs: int = 80,
    lr: float = 0.35,
    l2: float = 1e-3,
) -> dict[str, Any]:
    """Train & evaluate pure-functional softmax build policy on governed macro splits."""
    root = Path(dataset_dir)
    train_rows = _load_jsonl(root / "macro" / "macro_train.jsonl")
    val_rows = _load_jsonl(root / "macro" / "macro_val.jsonl")
    test_rows = _load_jsonl(root / "macro" / "macro_test.jsonl")
    if not train_rows:
        raise ValueError("Empty macro_train.jsonl: cannot run macro baseline smoke")
    eval_rows = val_rows if val_rows else (test_rows if test_rows else train_rows)

    x_tr, y_tr, rew_tr = featurize_macro_records(train_rows)
    x_ev, y_ev, _ = featurize_macro_records(eval_rows)

    legal_completeness = float(
        np.mean([1.0 if bool(r.get("legal_action_space")) else 0.0 for r in train_rows])
    )
    w = np.zeros((x_tr.shape[1], len(LIFE_VOCAB)), dtype=np.float32)
    init_tr_loss, init_tr_acc = _eval_softmax_policy(w, x_tr, y_tr)
    init_ev_loss, init_ev_acc = _eval_softmax_policy(w, x_ev, y_ev)

    n = float(len(y_tr))
    eye = np.eye(len(LIFE_VOCAB), dtype=np.float32)
    y_oh = eye[y_tr]
    for _ in range(epochs):
        probs = _softmax(x_tr @ w)
        grad = (x_tr.T @ (probs - y_oh)) / n + l2 * w
        w = w - lr * grad

    final_tr_loss, final_tr_acc = _eval_softmax_policy(w, x_tr, y_tr)
    final_ev_loss, final_ev_acc = _eval_softmax_policy(w, x_ev, y_ev)

    return {
        "ok": bool(
            final_tr_loss < init_tr_loss
            and final_ev_acc >= init_ev_acc
            and legal_completeness == 1.0
            and float(np.mean(rew_tr)) > 0.0
        ),
        "train_samples": len(train_rows),
        "eval_samples": len(eval_rows),
        "legal_action_space_completeness": round(legal_completeness, 4),
        "mean_shaped_reward": round(float(np.mean(rew_tr)), 4),
        "init_train_loss": init_tr_loss,
        "final_train_loss": final_tr_loss,
        "init_eval_acc": init_ev_acc,
        "final_eval_acc": final_ev_acc,
        "final_train_acc": final_tr_acc,
        "loss_drop_pct": round(
            100.0 * (init_tr_loss - final_tr_loss) / max(init_tr_loss, 1e-6), 2
        ),
    }
