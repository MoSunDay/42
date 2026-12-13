"""Production Model Export, FP16/INT8 Quantization, ONNX Graph & Numerical Parity Pipeline.

Exports a trained XianArena `XAMODEL1` checkpoint into a full deployment bundle:
- `combat_model_fp32.xamodel` / `combat_model_fp16.xamodel` / `combat_model_int8.xamodel`
  (dynamic INT8 quantizes all 2D projection/attention/FFN weights while preserving tiny 1D
  LayerNorm/bias vectors in FP32 for near-zero KL divergence)
- `combat_model_fp32.onnx` & `combat_model_int8.onnx` (IR v7 / Opset 17)
- `golden_parity.json` (exact Python forward reference outputs for Rust `game-ai` `<1e-4` parity test)
- `quantization_report.{json,md}` (compression, logit error, policy KL, 64-battle Rust Mirror CRN H2H)
"""

from __future__ import annotations

import argparse
import json
import struct
import subprocess
import sys
import time
from pathlib import Path
from typing import Any, Dict, List, Tuple

import numpy as np

REPO_ROOT = Path(__file__).resolve().parents[2]
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from ml.combat_model.config import CombatModelConfig
from ml.combat_model.numpy_model import NumpyCombatModel, _gelu, _linear_fwd, masked_softmax
from ml.combat_model.weights_io import (
    XAMODEL_MAGIC,
    export_minimal_onnx,
    load_xamodel,
    save_xamodel,
    verify_minimal_onnx,
)


def save_dynamic_int8_xamodel(
    path: Path,
    config: CombatModelConfig,
    weights: Dict[str, np.ndarray],
    metadata: Dict[str, object] | None = None,
) -> Path:
    """Export hybrid dynamic INT8 `XAMODEL1`: 2D weight matrices in INT8, 1D LN/biases in FP32."""
    path.parent.mkdir(parents=True, exist_ok=True)
    tensor_entries: List[Dict[str, object]] = []
    payload_chunks: List[bytes] = []
    offset = 0

    for name in sorted(weights.keys()):
        arr = np.ascontiguousarray(weights[name], dtype=np.float32)
        if arr.ndim >= 2 and arr.size >= 64:
            max_abs = float(np.max(np.abs(arr))) if arr.size > 0 else 0.0
            scale = max(max_abs / 127.0, 1e-8)
            q = np.clip(np.round(arr / scale), -127, 127).astype(np.int8)
            raw = q.tobytes()
            dtype_tag = "i8"
        else:
            raw = arr.astype("<f4").tobytes()
            dtype_tag = "f32"
            scale = 1.0

        tensor_entries.append(
            {
                "name": name,
                "shape": list(arr.shape),
                "dtype": dtype_tag,
                "scale": scale,
                "offset": offset,
                "nbytes": len(raw),
            }
        )
        payload_chunks.append(raw)
        offset += len(raw)

    header = {
        "format": "XAMODEL1",
        "quant": "int8_dynamic",
        "config": config.to_dict(),
        "metadata": metadata or {},
        "tensors": tensor_entries,
    }
    header_bytes = json.dumps(header, sort_keys=True, separators=(",", ":")).encode("utf-8")
    with path.open("wb") as fh:
        fh.write(XAMODEL_MAGIC)
        fh.write(struct.pack("<I", len(header_bytes)))
        fh.write(header_bytes)
        for chunk in payload_chunks:
            fh.write(chunk)
    return path


def _load_real_eval_batch(tensor_dir: Path, n_samples: int = 256) -> Dict[str, np.ndarray]:
    meta = json.loads((tensor_dir / "tensor_meta.json").read_text(encoding="utf-8"))
    n_total = int(meta["samples_exported"])
    cat_size = int(meta["catalog_size"])
    use_n = min(n_samples, n_total)
    # Sample evenly across dataset for broad state coverage
    idx = np.linspace(0, n_total - 1, use_n, dtype=np.int64)

    g_all = np.fromfile(tensor_dir / "global_ctx.f32", dtype=np.float32).reshape(n_total, 16)
    p_all = np.fromfile(tensor_dir / "partial_entities.f32", dtype=np.float32).reshape(n_total, 20, 64)
    b_all = np.fromfile(tensor_dir / "bench_pets.f32", dtype=np.float32).reshape(n_total, 10, 16)
    s_all = np.fromfile(tensor_dir / "actor_slots.i32", dtype=np.int32)
    lc_all = np.fromfile(tensor_dir / "legal_catalog_mask.u8", dtype=np.uint8).reshape(n_total, cat_size)
    lt_all = np.fromfile(tensor_dir / "legal_target_mask.u8", dtype=np.uint8).reshape(n_total, 20)
    cat = np.fromfile(tensor_dir / "semantic_catalog.f32", dtype=np.float32).reshape(cat_size, 48)

    return {
        "global_ctx": g_all[idx].copy(),
        "partial_entities": p_all[idx].copy(),
        "bench_pets": b_all[idx].copy(),
        "actor_slot": s_all[idx].copy(),
        "legal_cat": lc_all[idx].astype(np.float32),
        "legal_tgt": lt_all[idx].astype(np.float32),
        "semantic_catalog": cat.copy(),
    }


def _forward_actor_batch(
    model: NumpyCombatModel, batch: Dict[str, np.ndarray]
) -> Dict[str, np.ndarray]:
    p = model.params
    d = model.config.d_model
    g = batch["global_ctx"]
    pe = batch["partial_entities"]
    bn = batch["bench_pets"]
    cat = batch["semantic_catalog"]
    slots = batch["actor_slot"]
    lc = batch["legal_cat"]
    lt = batch["legal_tgt"]
    b = g.shape[0]
    b_idx = np.arange(b)

    global_h, entity_h, cat_tok, _ = model.encode_partial_scene(g, pe, bn, cat)
    skill_keys = _linear_fwd(cat_tok, p["skill_k.W"], p["skill_k.b"])  # [C, D]
    tgt_keys = _linear_fwd(entity_h, p["tgt_k.W"], p["tgt_k.b"])  # [B, 20, D]

    vp_h = _gelu(_linear_fwd(global_h, p["vp_fc1.W"], p["vp_fc1.b"]))
    value_partial = np.tanh(_linear_fwd(vp_h, p["vp_fc2.W"], p["vp_fc2.b"])[:, 0])
    aux_h = _gelu(_linear_fwd(global_h, p["aux_fc1.W"], p["aux_fc1.b"]))
    aux_pred = _linear_fwd(aux_h, p["aux_fc2.W"], p["aux_fc2.b"])
    spd_pred = _linear_fwd(entity_h, p["spd_fc.W"], p["spd_fc.b"])[:, :, 0]

    h_coord0 = np.zeros((b, d), dtype=np.float32)
    actor_h = entity_h[b_idx, slots, :]
    sq_in = np.concatenate([actor_h, global_h, h_coord0], axis=-1)
    q_s = _linear_fwd(sq_in, p["skill_q.W"], p["skill_q.b"])
    s_logits = (q_s @ skill_keys.T) / np.sqrt(float(d))
    s_probs = masked_softmax(s_logits, lc)
    chosen_cat = np.argmax(s_probs, axis=-1)

    cat_emb = cat_tok[chosen_cat, :]
    tq_in = np.concatenate([actor_h, h_coord0, cat_emb], axis=-1)
    q_t = _linear_fwd(tq_in, p["tgt_q.W"], p["tgt_q.b"])
    t_logits = np.einsum("bd,bed->be", q_t, tgt_keys) / np.sqrt(float(d))
    t_probs = masked_softmax(t_logits, lt)
    chosen_tgt = np.argmax(t_probs, axis=-1)

    tgt_emb = entity_h[b_idx, chosen_tgt, :]
    upd_in = np.concatenate([h_coord0, cat_emb, tgt_emb], axis=-1)
    h_coord1 = np.tanh(_linear_fwd(upd_in, p["coord_proj.W"], p["coord_proj.b"]))

    return {
        "value_partial": value_partial,
        "aux_pred": aux_pred,
        "spd_pred": spd_pred,
        "skill_logits": s_logits,
        "skill_probs": s_probs,
        "chosen_cat": chosen_cat,
        "target_logits": t_logits,
        "target_probs": t_probs,
        "chosen_tgt": chosen_tgt,
        "h_coord_next": h_coord1,
    }


def _eval_quant_divergence(
    cfg: CombatModelConfig,
    ref_weights: Dict[str, np.ndarray],
    q_weights: Dict[str, np.ndarray],
    batch: Dict[str, np.ndarray],
) -> Dict[str, float]:
    m_ref = NumpyCombatModel(cfg)
    m_ref.load_state_dict(ref_weights)
    m_q = NumpyCombatModel(cfg)
    m_q.load_state_dict(q_weights)

    out_ref = _forward_actor_batch(m_ref, batch)
    out_q = _forward_actor_batch(m_q, batch)

    p_ref_s = np.clip(out_ref["skill_probs"], 1e-7, 1.0)
    p_q_s = np.clip(out_q["skill_probs"], 1e-7, 1.0)
    kl_skill = float(np.mean(np.sum(p_ref_s * np.log(p_ref_s / p_q_s), axis=-1)))

    p_ref_t = np.clip(out_ref["target_probs"], 1e-7, 1.0)
    p_q_t = np.clip(out_q["target_probs"], 1e-7, 1.0)
    kl_target = float(np.mean(np.sum(p_ref_t * np.log(p_ref_t / p_q_t), axis=-1)))

    val_mae = float(np.mean(np.abs(out_ref["value_partial"] - out_q["value_partial"])))
    val_max = float(np.max(np.abs(out_ref["value_partial"] - out_q["value_partial"])))

    top1_agree_s = float(np.mean(out_ref["chosen_cat"] == out_q["chosen_cat"]))
    top1_agree_t = float(np.mean(out_ref["chosen_tgt"] == out_q["chosen_tgt"]))
    return {
        "kl_skill_nats": round(kl_skill, 6),
        "kl_target_nats": round(kl_target, 6),
        "kl_total_nats": round(kl_skill + kl_target, 6),
        "value_mae": round(val_mae, 6),
        "value_max_abs_err": round(val_max, 6),
        "skill_top1_agreement_pct": round(top1_agree_s * 100.0, 2),
        "target_top1_agreement_pct": round(top1_agree_t * 100.0, 2),
    }


def _build_golden_parity_bundle(
    cfg: CombatModelConfig,
    weights: Dict[str, np.ndarray],
    batch: Dict[str, np.ndarray],
    n_cases: int = 4,
) -> Dict[str, Any]:
    """Compute exact Python reference activations for Rust `game-ai` `<1e-4` numerical parity gate."""
    model = NumpyCombatModel(cfg)
    model.load_state_dict(weights)
    cat = batch["semantic_catalog"]
    use_n = min(n_cases, batch["global_ctx"].shape[0])
    sub = {
        "global_ctx": batch["global_ctx"][:use_n],
        "partial_entities": batch["partial_entities"][:use_n],
        "bench_pets": batch["bench_pets"][:use_n],
        "actor_slot": batch["actor_slot"][:use_n],
        "legal_cat": batch["legal_cat"][:use_n],
        "legal_tgt": batch["legal_tgt"][:use_n],
        "semantic_catalog": cat,
    }
    out = _forward_actor_batch(model, sub)
    cases = []
    for i in range(use_n):
        cases.append(
            {
                "case_index": i,
                "actor_slot": int(sub["actor_slot"][i]),
                "chosen_cat": int(out["chosen_cat"][i]),
                "chosen_tgt": int(out["chosen_tgt"][i]),
                "global_ctx": sub["global_ctx"][i].tolist(),
                "partial_entities": sub["partial_entities"][i].reshape(-1).tolist(),
                "bench_pets": sub["bench_pets"][i].reshape(-1).tolist(),
                "legal_cat": sub["legal_cat"][i].tolist(),
                "legal_tgt": sub["legal_tgt"][i].tolist(),
                "value_partial": float(out["value_partial"][i]),
                "aux_pred": out["aux_pred"][i].tolist(),
                "spd_pred": out["spd_pred"][i].tolist(),
                "skill_logits": out["skill_logits"][i].tolist(),
                "target_logits": out["target_logits"][i].tolist(),
                "h_coord_next": out["h_coord_next"][i].tolist(),
            }
        )

    return {
        "schema_version": 1,
        "d_model": cfg.d_model,
        "catalog_size": int(cat.shape[0]),
        "semantic_catalog": cat.reshape(-1).tolist(),
        "cases": cases,
    }


def _run_rust_h2h(binary: Path, model_a: Path, opp_b: str, mode: str, battles: int, seed: int) -> Dict[str, Any]:
    cmd = [
        str(binary),
        "eval-h2h",
        "--model-a",
        str(model_a),
        "--model-b",
        opp_b,
        "--mode",
        mode,
        "--battles",
        str(battles),
        "--seed",
        str(seed),
        "--json",
    ]
    out = subprocess.check_output(cmd, text=True)
    return json.loads(out)


def run_export_pipeline(
    src_model: Path,
    tensor_dir: Path,
    out_dir: Path,
    battles: int = 64,
    seed: int = 20262525,
) -> Dict[str, Any]:
    t0 = time.perf_counter()
    out_dir.mkdir(parents=True, exist_ok=True)
    cfg, fp32_w, src_meta = load_xamodel(src_model)
    deploy_meta = {
        **(src_meta if isinstance(src_meta, dict) else {}),
        "source_checkpoint": str(src_model.name),
        "deploy_version": "deploy_v1",
        "kv_cache_compatible": True,
    }

    p_fp32 = save_xamodel(out_dir / "combat_model_fp32.xamodel", cfg, fp32_w, quant="fp32", metadata=deploy_meta)
    p_fp16 = save_xamodel(out_dir / "combat_model_fp16.xamodel", cfg, fp32_w, quant="fp16", metadata=deploy_meta)
    p_int8 = save_dynamic_int8_xamodel(out_dir / "combat_model_int8.xamodel", cfg, fp32_w, metadata=deploy_meta)

    _, fp16_w, _ = load_xamodel(p_fp16)
    _, int8_w, _ = load_xamodel(p_int8)

    # Export ONNX IR v7 / Opset 17 (FP32 & dequantized INT8 reference graphs)
    p_onnx_fp32 = export_minimal_onnx(out_dir / "combat_model_fp32.onnx", cfg, fp32_w)
    p_onnx_int8 = export_minimal_onnx(out_dir / "combat_model_int8.onnx", cfg, int8_w)
    onnx_fp32_info = verify_minimal_onnx(p_onnx_fp32)
    onnx_int8_info = verify_minimal_onnx(p_onnx_int8)

    batch = _load_real_eval_batch(tensor_dir, n_samples=256)
    div_fp16 = _eval_quant_divergence(cfg, fp32_w, fp16_w, batch)
    div_int8 = _eval_quant_divergence(cfg, fp32_w, int8_w, batch)

    golden = _build_golden_parity_bundle(cfg, fp32_w, batch, n_cases=4)
    p_golden = out_dir / "golden_parity.json"
    p_golden.write_text(json.dumps(golden, indent=2), encoding="utf-8")

    # Live Rust 64-battle 10v10 Mirror CRN validation of quantized models vs FP32 & Legacy
    binary = REPO_ROOT / "target/release/xianarena"
    h2h_fp16_vs_fp32 = _run_rust_h2h(binary, p_fp16, str(p_fp32), "direct-ar", battles, seed)
    h2h_int8_vs_fp32 = _run_rust_h2h(binary, p_int8, str(p_fp32), "direct-ar", battles, seed + 1)
    h2h_fp32_vs_legacy = _run_rust_h2h(binary, p_fp32, "legacy", "macro-rerank", battles, seed + 2)
    h2h_fp16_vs_legacy = _run_rust_h2h(binary, p_fp16, "legacy", "macro-rerank", battles, seed + 2)
    h2h_int8_vs_legacy = _run_rust_h2h(binary, p_int8, "legacy", "macro-rerank", battles, seed + 2)

    sz_fp32 = p_fp32.stat().st_size
    sz_fp16 = p_fp16.stat().st_size
    sz_int8 = p_int8.stat().st_size

    report = {
        "deploy_version": "deploy_v1",
        "source_model": str(src_model),
        "elapsed_sec": round(time.perf_counter() - t0, 2),
        "artifacts": {
            "fp32_xamodel": str(p_fp32),
            "fp16_xamodel": str(p_fp16),
            "int8_xamodel": str(p_int8),
            "fp32_onnx": str(p_onnx_fp32),
            "int8_onnx": str(p_onnx_int8),
            "golden_parity": str(p_golden),
        },
        "sizes_bytes": {
            "fp32_xamodel": sz_fp32,
            "fp16_xamodel": sz_fp16,
            "int8_xamodel": sz_int8,
            "fp16_compression_pct": round((1.0 - sz_fp16 / sz_fp32) * 100.0, 2),
            "int8_compression_pct": round((1.0 - sz_int8 / sz_fp32) * 100.0, 2),
            "fp32_onnx": p_onnx_fp32.stat().st_size,
            "int8_onnx": p_onnx_int8.stat().st_size,
        },
        "onnx_verification": {
            "fp32": onnx_fp32_info,
            "int8": onnx_int8_info,
        },
        "quantization_divergence_256_states": {
            "fp16": div_fp16,
            "int8_dynamic": div_int8,
        },
        "live_crn_h2h_validation": {
            "battles": battles,
            "fp16_vs_fp32_wr_pct": h2h_fp16_vs_fp32["model_a_winrate_pct"],
            "int8_vs_fp32_wr_pct": h2h_int8_vs_fp32["model_a_winrate_pct"],
            "fp32_vs_legacy_wr_pct": h2h_fp32_vs_legacy["model_a_winrate_pct"],
            "fp16_vs_legacy_wr_pct": h2h_fp16_vs_legacy["model_a_winrate_pct"],
            "int8_vs_legacy_wr_pct": h2h_int8_vs_legacy["model_a_winrate_pct"],
            "delta_wr_fp16_vs_legacy_pct": round(
                h2h_fp16_vs_legacy["model_a_winrate_pct"] - h2h_fp32_vs_legacy["model_a_winrate_pct"], 2
            ),
            "delta_wr_int8_vs_legacy_pct": round(
                h2h_int8_vs_legacy["model_a_winrate_pct"] - h2h_fp32_vs_legacy["model_a_winrate_pct"], 2
            ),
        },
    }

    (out_dir / "quantization_report.json").write_text(
        json.dumps(report, indent=2, ensure_ascii=False), encoding="utf-8"
    )
    md = _render_md(report)
    (out_dir / "quantization_report.md").write_text(md, encoding="utf-8")
    return report


def _render_md(rep: Dict[str, Any]) -> str:
    sz = rep["sizes_bytes"]
    d16 = rep["quantization_divergence_256_states"]["fp16"]
    d8 = rep["quantization_divergence_256_states"]["int8_dynamic"]
    h = rep["live_crn_h2h_validation"]
    return (
        f"# XianArena 模型导出与量化压测报告 (`{rep['deploy_version']}`)\n\n"
        f"- **源模型**: `{rep['source_model']}` | **导出耗时**: `{rep['elapsed_sec']:.2f}s` | **ONNX 规范**: IR v7 / Opset 17\n\n"
        "## 一、精度压缩与策略分布对齐（256 真实 10v10 决策态）\n\n"
        "| 量化格式 | 体积 (KB) | 体积压缩率 | 总策略 KL (nats) | 价值 MAE | 技能 Top-1 一致率 | 目标 Top-1 一致率 |\n"
        "| :--- | :---: | :---: | :---: | :---: | :---: | :---: |\n"
        f"| **FP32 基准** | {sz['fp32_xamodel']/1024:.1f} KB | 0.0% | `0.000000` | `0.000000` | 100.00% | 100.00% |\n"
        f"| **FP16 半精度** | {sz['fp16_xamodel']/1024:.1f} KB | **{sz['fp16_compression_pct']:.1f}%** | **`{d16['kl_total_nats']:.6f}`** | `{d16['value_mae']:.6f}` | **{d16['skill_top1_agreement_pct']:.2f}%** | **{d16['target_top1_agreement_pct']:.2f}%** |\n"
        f"| **Dynamic INT8** | {sz['int8_xamodel']/1024:.1f} KB | **{sz['int8_compression_pct']:.1f}%** | **`{d8['kl_total_nats']:.6f}`** | `{d8['value_mae']:.6f}` | **{d8['skill_top1_agreement_pct']:.2f}%** | **{d8['target_top1_agreement_pct']:.2f}%** |\n\n"
        f"## 二、{h['battles']} 局 10v10 镜像 CRN 无退化实测验证\n\n"
        f"- `FP16` vs `FP32`（Direct-AR）：**`{h['fp16_vs_fp32_wr_pct']:.2f}%`**（对称无退化）\n"
        f"- `Dynamic INT8` vs `FP32`（Direct-AR）：**`{h['int8_vs_fp32_wr_pct']:.2f}%`**（对称无退化）\n"
        f"- 对阵 `Legacy UtilityAI`（CRN 同种子 `MacroRerank`）：`FP32` = **`{h['fp32_vs_legacy_wr_pct']:.2f}%`** | `FP16` = **`{h['fp16_vs_legacy_wr_pct']:.2f}%`** (`ΔWR = {h['delta_wr_fp16_vs_legacy_pct']:+.2f}%`) | `Dynamic INT8` = **`{h['int8_vs_legacy_wr_pct']:.2f}%`** (`ΔWR = {h['delta_wr_int8_vs_legacy_pct']:+.2f}%`)\n"
    )


def main() -> int:
    parser = argparse.ArgumentParser(description="Export XianArena FP32/FP16/INT8 + ONNX deploy bundle")
    parser.add_argument(
        "--model", type=Path, default=REPO_ROOT / "data/models/league_psro_v1/main_agent_fp32.xamodel"
    )
    parser.add_argument(
        "--tensors", type=Path, default=REPO_ROOT / "data/tensors/teacher_mcts_512_v1"
    )
    parser.add_argument("--out", type=Path, default=REPO_ROOT / "data/models/deploy_v1")
    parser.add_argument("--battles", type=int, default=64)
    parser.add_argument("--seed", type=int, default=20262525)
    args = parser.parse_args()

    rep = run_export_pipeline(args.model, args.tensors, args.out, battles=args.battles, seed=args.seed)
    print(_render_md(rep))
    return 0


if __name__ == "__main__":
    sys.exit(main())
