#!/usr/bin/env python3
"""Comprehensive test suite for XianArena Entity-Skill Transformer & 10-Unit AR Policy."""

from __future__ import annotations

import sys
import tempfile
import time
import unittest
from pathlib import Path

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
    load_xamodel,
    save_xamodel,
    verify_minimal_onnx,
)
from xianarena_ml.tokenizer import load_exported_tensor_dataset  # noqa: E402


def _make_synthetic_batch(
    cfg: CombatModelConfig, batch_size: int = 4, seed: int = 20261801
) -> dict:
    rng = np.random.default_rng(seed)
    global_ctx = rng.uniform(0.0, 1.0, size=(batch_size, cfg.global_dim)).astype(np.float32)
    partial_ent = rng.uniform(0.0, 1.0, size=(batch_size, cfg.num_entities, cfg.entity_dim)).astype(np.float32)
    partial_ent[:, :, 0] = 1.0  # present
    partial_ent[:, :10, 3] = 1.0  # all 10 ally units alive
    # Distinct ally speeds so speed-ordering is deterministic & non-trivial
    for slot in range(10):
        partial_ent[:, slot, 24] = np.float32(0.15 + 0.08 * ((slot * 7 + 3) % 10))
    # Strict zero-leakage on enemy hidden channels 18..28
    partial_ent[:, 10:, 18:28] = 0.0

    omni_ent = partial_ent.copy()
    omni_ent[:, 10:, 18:28] = rng.uniform(0.2, 1.0, size=(batch_size, 10, 10)).astype(np.float32)

    bench = rng.uniform(0.0, 1.0, size=(batch_size, cfg.num_bench, cfg.bench_dim)).astype(np.float32)
    catalog = rng.uniform(0.0, 1.0, size=(cfg.catalog_size, cfg.semantic_dim)).astype(np.float32)

    # Sparse legal masks (only ~8 legal skills & ~5 legal targets per unit)
    legal_cat_10 = np.zeros((batch_size, 10, cfg.catalog_size), dtype=np.float32)
    legal_tgt_10 = np.zeros((batch_size, 10, cfg.num_entities), dtype=np.float32)
    for b in range(batch_size):
        for s in range(10):
            c_idx = rng.choice(cfg.catalog_size, size=8, replace=False)
            t_idx = rng.choice(cfg.num_entities, size=5, replace=False)
            legal_cat_10[b, s, c_idx] = 1.0
            legal_tgt_10[b, s, t_idx] = 1.0

    return {
        "global_ctx": global_ctx,
        "partial_entities": partial_ent,
        "omniscient_entities": omni_ent,
        "bench_pets": bench,
        "semantic_catalog": catalog,
        "legal_catalog_mask_10": legal_cat_10,
        "legal_target_mask_10": legal_tgt_10,
    }


class TestEntitySkillCombatModel(unittest.TestCase):
    def test_1_production_param_budget_and_rtx4060ti_vram(self) -> None:
        prod = CombatModelConfig.production()
        lite = CombatModelConfig.lite()
        micro = CombatModelConfig.micro()

        # Verify analytical parameter estimate matches instantiated NumpyCombatModel EXACTLY!
        for cfg in (micro, lite):
            model = NumpyCombatModel(cfg)
            self.assertEqual(model.parameter_count(), cfg.estimate_parameter_count())

        prod_params = prod.estimate_parameter_count()
        self.assertGreaterEqual(prod_params, 4_000_000, f"prod params too small: {prod_params}")
        self.assertLessEqual(prod_params, 12_000_000, f"prod params too large: {prod_params}")

        vram_fp16_b64 = prod.estimate_gpu_vram_mb(batch_size=64, amp_fp16=True)
        self.assertLess(vram_fp16_b64, 4096.0, f"expected < 4GB VRAM on 8GB RTX 4060 Ti, got {vram_fp16_b64:.1f} MiB")
        print(
            f"[Arch Budget] production={prod_params:,} params | FP16 batch=64 VRAM≈{vram_fp16_b64:.1f} MiB | "
            f"lite={lite.estimate_parameter_count():,} | micro={micro.estimate_parameter_count():,}"
        )

    def test_2_forward_shapes_speed_order_and_zero_illegal_probability(self) -> None:
        cfg = CombatModelConfig.micro()
        model = NumpyCombatModel(cfg, seed=1802)
        batch = _make_synthetic_batch(cfg, batch_size=3, seed=1802)

        out = model.forward_joint_10unit(
            batch["global_ctx"],
            batch["partial_entities"],
            batch["bench_pets"],
            batch["semantic_catalog"],
            batch["legal_catalog_mask_10"],
            batch["legal_target_mask_10"],
            omniscient_entities=batch["omniscient_entities"],
        )

        self.assertEqual(out["skill_probs"].shape, (3, 10, cfg.catalog_size))
        self.assertEqual(out["target_probs"].shape, (3, 10, cfg.num_entities))
        self.assertEqual(out["value_partial"].shape, (3,))
        self.assertEqual(out["value_omni"].shape, (3,))
        self.assertEqual(out["aux_pred"].shape, (3, cfg.aux_dim))

        # Exact ZERO probability on every single illegal skill & illegal target!
        illegal_skill_probs = out["skill_probs"][batch["legal_catalog_mask_10"] < 0.5]
        illegal_tgt_probs = out["target_probs"][batch["legal_target_mask_10"] < 0.5]
        self.assertEqual(float(np.max(np.abs(illegal_skill_probs))), 0.0)
        self.assertEqual(float(np.max(np.abs(illegal_tgt_probs))), 0.0)

        # Every alive unit probability distribution sums strictly to 1.0
        self.assertTrue(np.allclose(np.sum(out["skill_probs"], axis=-1), 1.0, atol=1e-5))
        self.assertTrue(np.allclose(np.sum(out["target_probs"], axis=-1), 1.0, atol=1e-5))

        # Verify speed-ordered decoding permutation (faster ally units decoded first)
        order0 = out["speed_order"][0]
        speeds0 = batch["partial_entities"][0, order0, 24]
        self.assertTrue(np.all(speeds0[:-1] >= speeds0[1:] - 1e-6), "decoding order must be descending speed")

    def test_3_autoregressive_coordination_propagates_across_units(self) -> None:
        cfg = CombatModelConfig.micro()
        model = NumpyCombatModel(cfg, seed=1803)
        batch = _make_synthetic_batch(cfg, batch_size=2, seed=1803)

        # Force two different teacher decisions on the fastest unit; verify slower unit logits change!
        order = np.argsort(-batch["partial_entities"][:, :10, 24], axis=1)
        fastest_slot = int(order[0, 0])
        second_slot = int(order[0, 1])

        tc_a = np.zeros((2, 10), dtype=np.int32)
        tt_a = np.zeros((2, 10), dtype=np.int32)
        tc_b = tc_a.copy()
        tt_b = tt_a.copy()
        tc_a[:, fastest_slot] = 34  # e.g. pet_yunling_swift_cleanse
        tt_a[:, fastest_slot] = second_slot
        tc_b[:, fastest_slot] = 1   # e.g. core:defend
        tt_b[:, fastest_slot] = fastest_slot

        out_a = model.forward_joint_10unit(
            batch["global_ctx"],
            batch["partial_entities"],
            batch["bench_pets"],
            batch["semantic_catalog"],
            batch["legal_catalog_mask_10"],
            batch["legal_target_mask_10"],
            teacher_cat=tc_a,
            teacher_tgt=tt_a,
        )
        out_b = model.forward_joint_10unit(
            batch["global_ctx"],
            batch["partial_entities"],
            batch["bench_pets"],
            batch["semantic_catalog"],
            batch["legal_catalog_mask_10"],
            batch["legal_target_mask_10"],
            teacher_cat=tc_b,
            teacher_tgt=tt_b,
        )

        # Fastest unit saw identical pre-decision h_coord=0 -> bit-identical skill logits
        self.assertEqual(
            float(np.max(np.abs(out_a["skill_logits"][0, fastest_slot] - out_b["skill_logits"][0, fastest_slot]))),
            0.0,
        )
        # Slower teammate saw updated h_coord -> strictly different skill & target logits!
        shift_skill = float(
            np.max(np.abs(out_a["skill_logits"][0, second_slot] - out_b["skill_logits"][0, second_slot]))
        )
        shift_tgt = float(
            np.max(np.abs(out_a["target_logits"][0, second_slot] - out_b["target_logits"][0, second_slot]))
        )
        self.assertGreater(shift_skill, 1e-3, f"AR coord must shift downstream skill logits (got {shift_skill})")
        self.assertGreater(shift_tgt, 1e-3, f"AR coord must shift downstream target logits (got {shift_tgt})")

    def test_4_ctde_zero_leakage_masked_gradients_and_finite_diff_check(self) -> None:
        cfg = CombatModelConfig.micro()
        model = NumpyCombatModel(cfg, seed=1804)
        batch = _make_synthetic_batch(cfg, batch_size=3, seed=1804)

        # Perturb omniscient enemy hidden channels drastically -> Policy & V_partial MUST NOT change!
        omni_alt = batch["omniscient_entities"].copy()
        omni_alt[:, 10:, 18:28] += 1.5

        out1 = model.forward_joint_10unit(
            batch["global_ctx"],
            batch["partial_entities"],
            batch["bench_pets"],
            batch["semantic_catalog"],
            batch["legal_catalog_mask_10"],
            batch["legal_target_mask_10"],
            omniscient_entities=batch["omniscient_entities"],
        )
        out2 = model.forward_joint_10unit(
            batch["global_ctx"],
            batch["partial_entities"],
            batch["bench_pets"],
            batch["semantic_catalog"],
            batch["legal_catalog_mask_10"],
            batch["legal_target_mask_10"],
            omniscient_entities=omni_alt,
        )
        self.assertEqual(float(np.max(np.abs(out1["skill_logits"] - out2["skill_logits"]))), 0.0)
        self.assertEqual(float(np.max(np.abs(out1["value_partial"] - out2["value_partial"]))), 0.0)
        self.assertGreater(float(np.max(np.abs(out1["value_omni"] - out2["value_omni"]))), 1e-4)

        # Verify masked gradients are EXACTLY 0.0 on illegal logits + finite-difference backprop parity
        actor_slots = np.array([0, 3, 6], dtype=np.int32)
        lcat = batch["legal_catalog_mask_10"][np.arange(3), actor_slots]
        ltgt = batch["legal_target_mask_10"][np.arange(3), actor_slots]
        t_cat = np.array([int(np.argmax(lcat[i])) for i in range(3)], dtype=np.int32)
        t_tgt = np.array([int(np.argmax(ltgt[i])) for i in range(3)], dtype=np.int32)
        v_tgt = np.array([0.6, -0.4, 0.1], dtype=np.float32)
        aux_tgt = np.zeros((3, cfg.aux_dim), dtype=np.float32)
        prev_c = np.array([0, 34, -1], dtype=np.int32)
        prev_t = np.array([10, 1, -1], dtype=np.int32)

        def eval_loss() -> float:
            m, _, _ = model.compute_loss_and_grads(
                batch["global_ctx"],
                batch["partial_entities"],
                batch["bench_pets"],
                batch["semantic_catalog"],
                actor_slots,
                lcat,
                ltgt,
                t_cat,
                t_tgt,
                v_tgt,
                omniscient_entities=batch["omniscient_entities"],
                aux_targets=aux_tgt,
                prev_coord_cat=prev_c,
                prev_coord_tgt=prev_t,
            )
            return m["total_loss"]

        _, grads, dbg = model.compute_loss_and_grads(
            batch["global_ctx"],
            batch["partial_entities"],
            batch["bench_pets"],
            batch["semantic_catalog"],
            actor_slots,
            lcat,
            ltgt,
            t_cat,
            t_tgt,
            v_tgt,
            omniscient_entities=batch["omniscient_entities"],
            aux_targets=aux_tgt,
            prev_coord_cat=prev_c,
            prev_coord_tgt=prev_t,
        )

        # Illegal logit gradients MUST be identically 0.0
        self.assertEqual(float(np.max(np.abs(dbg["ds_logits"][lcat < 0.5]))), 0.0)
        self.assertEqual(float(np.max(np.abs(dbg["dt_logits"][ltgt < 0.5]))), 0.0)
        for name, g in grads.items():
            self.assertTrue(np.all(np.isfinite(g)), f"non-finite grad in {name}")

        # Numerical finite-difference gradient check across key architectural modules
        eps = 1e-3
        checked_keys = [
            "skill_q.W",
            "skill_k.W",
            "tgt_q.W",
            "coord_proj.W",
            "cross_blk.0.wq.W",
            "ent_blk.0.ff1.W",
            "omni_blk.wo.W",
            "aux_fc2.W",
        ]
        for key in checked_keys:
            w = model.params[key]
            idx = tuple(0 for _ in w.shape)
            orig = float(w[idx])
            w[idx] = np.float32(orig + eps)
            lp = eval_loss()
            w[idx] = np.float32(orig - eps)
            lm = eval_loss()
            w[idx] = np.float32(orig)
            num_g = (lp - lm) / (2.0 * eps)
            ana_g = float(grads[key][idx])
            abs_err = abs(num_g - ana_g)
            rel_err = abs_err / max(abs(num_g), abs(ana_g), 1e-4)
            self.assertLess(
                min(abs_err, rel_err),
                5e-2,
                f"grad check mismatch for {key}: ana={ana_g:.6f} num={num_g:.6f}",
            )

    def test_5_live_balance_patch_catalog_sensitivity(self) -> None:
        cfg = CombatModelConfig.micro()
        model = NumpyCombatModel(cfg, seed=1805)
        batch = _make_synthetic_batch(cfg, batch_size=2, seed=1805)

        out_base = model.forward_joint_10unit(
            batch["global_ctx"],
            batch["partial_entities"],
            batch["bench_pets"],
            batch["semantic_catalog"],
            batch["legal_catalog_mask_10"],
            batch["legal_target_mask_10"],
        )

        # Simulate live BalancePatch changing skill power_pct & artifact rage_cost in catalog
        patched_cat = batch["semantic_catalog"].copy()
        patched_cat[15, 25] += 0.45  # e.g., hero skill power_pct buffed
        patched_cat[44, 28] -= 0.15  # e.g., artifact rage_cost reduced
        out_patched = model.forward_joint_10unit(
            batch["global_ctx"],
            batch["partial_entities"],
            batch["bench_pets"],
            patched_cat,
            batch["legal_catalog_mask_10"],
            batch["legal_target_mask_10"],
        )
        diff = float(np.max(np.abs(out_base["skill_logits"] - out_patched["skill_logits"])))
        self.assertGreater(diff, 1e-3, "live semantic catalog edit must propagate into policy logits")

    def test_6_real_teacher_tensor_batch_overfit_convergence(self) -> None:
        tensor_dir = REPO_ROOT / "data" / "tensors" / "teacher_mcts_v1"
        if not (tensor_dir / "tensor_meta.json").exists():
            self.skipTest("teacher_mcts_v1 exported tensors not present")

        ds = load_exported_tensor_dataset(tensor_dir)
        n_batch = 32
        cfg = CombatModelConfig.micro()
        model = NumpyCombatModel(cfg, seed=1806)
        opt = AdamWOptimizer(model.params, lr=6e-3, weight_decay=1e-4, grad_clip=1.0)

        sl = slice(0, n_batch)
        g_ctx = ds["global_ctx"][sl]
        p_ent = ds["partial_entities"][sl]
        o_ent = ds["omniscient_entities"][sl]
        bench = ds["bench_pets"][sl]
        cat = ds["semantic_catalog"]
        slots = ds["actor_slots"][sl]
        lcat = ds["legal_catalog_mask"][sl].astype(np.float32)
        ltgt = ds["legal_target_mask"][sl].astype(np.float32)
        c_cat = ds["chosen_catalog"][sl]
        c_tgt = ds["chosen_target"][sl]
        v_tgt = ds["value_targets"][sl]
        s_cat = ds["soft_policy_cat"][sl]
        s_tgt = ds["soft_policy_tgt"][sl]
        s_prb = ds["soft_policy_prob"][sl]
        aux_t = ds["aux_targets"][sl]

        init_metrics, _, _ = model.compute_loss_and_grads(
            g_ctx, p_ent, bench, cat, slots, lcat, ltgt, c_cat, c_tgt, v_tgt,
            omniscient_entities=o_ent, soft_policy_cat=s_cat, soft_policy_tgt=s_tgt,
            soft_policy_prob=s_prb, aux_targets=aux_t,
        )
        final_metrics = init_metrics
        for _ in range(55):
            final_metrics, grads, _ = model.compute_loss_and_grads(
                g_ctx, p_ent, bench, cat, slots, lcat, ltgt, c_cat, c_tgt, v_tgt,
                omniscient_entities=o_ent, soft_policy_cat=s_cat, soft_policy_tgt=s_tgt,
                soft_policy_prob=s_prb, aux_targets=aux_t,
            )
            opt.step(model.params, grads)

        print(
            f"[Real Teacher Overfit] loss {init_metrics['total_loss']:.3f} -> {final_metrics['total_loss']:.3f} | "
            f"joint_acc {init_metrics['joint_acc']*100:.1f}% -> {final_metrics['joint_acc']*100:.1f}%"
        )
        self.assertLess(
            final_metrics["total_loss"],
            init_metrics["total_loss"] * 0.55,
            "multi-task loss must drop by >45% on real SM-MCTS teacher batch",
        )
        self.assertGreaterEqual(
            final_metrics["joint_acc"],
            0.70,
            f"expected >=70% joint skill+target accuracy after overfit, got {final_metrics['joint_acc']:.2%}",
        )

    def test_7_xamodel_quant_roundtrip_onnx_export_and_cpu_latency(self) -> None:
        cfg = CombatModelConfig.lite()
        model = NumpyCombatModel(cfg, seed=1807)
        batch = _make_synthetic_batch(cfg, batch_size=1, seed=1807)

        ref_out = model.forward_joint_10unit(
            batch["global_ctx"],
            batch["partial_entities"],
            batch["bench_pets"],
            batch["semantic_catalog"],
            batch["legal_catalog_mask_10"],
            batch["legal_target_mask_10"],
        )

        with tempfile.TemporaryDirectory() as tmp:
            tmp_dir = Path(tmp)
            # 1. FP32 XAMODEL1 bit-exact roundtrip
            p32 = save_xamodel(tmp_dir / "combat_lite.xamodel", cfg, model.state_dict(), quant="fp32")
            cfg_ld, w32, _ = load_xamodel(p32)
            self.assertEqual(cfg_ld, cfg)
            m2 = NumpyCombatModel(cfg_ld, seed=9999)
            m2.load_state_dict(w32)
            out2 = m2.forward_joint_10unit(
                batch["global_ctx"],
                batch["partial_entities"],
                batch["bench_pets"],
                batch["semantic_catalog"],
                batch["legal_catalog_mask_10"],
                batch["legal_target_mask_10"],
            )
            self.assertEqual(float(np.max(np.abs(ref_out["skill_logits"] - out2["skill_logits"]))), 0.0)

            # 2. INT8 quantized XAMODEL1 fidelity & compression ratio
            p8 = save_xamodel(tmp_dir / "combat_lite_i8.xamodel", cfg, model.state_dict(), quant="int8")
            self.assertLess(p8.stat().st_size, p32.stat().st_size * 0.35)
            _, w8, _ = load_xamodel(p8)
            m8 = NumpyCombatModel(cfg)
            m8.load_state_dict(w8)
            out8 = m8.forward_joint_10unit(
                batch["global_ctx"],
                batch["partial_entities"],
                batch["bench_pets"],
                batch["semantic_catalog"],
                batch["legal_catalog_mask_10"],
                batch["legal_target_mask_10"],
            )
            q_diff = float(np.max(np.abs(ref_out["skill_probs"] - out8["skill_probs"])))
            self.assertLess(q_diff, 0.05, f"INT8 probability drift too high: {q_diff}")

            # 3. Standard ONNX IR v7 / Opset 17 protobuf export & verification
            onnx_path = export_minimal_onnx(tmp_dir / "combat_lite.onnx", cfg, model.state_dict())
            info = verify_minimal_onnx(onnx_path)
            self.assertEqual(info["initializers"], len(model.params))
            self.assertEqual(info["inputs"], 6)
            self.assertEqual(info["outputs"], 4)

            # 4. Single-turn 10-unit CPU latency benchmark
            iters = 12
            t0 = time.perf_counter()
            for _ in range(iters):
                model.forward_joint_10unit(
                    batch["global_ctx"],
                    batch["partial_entities"],
                    batch["bench_pets"],
                    batch["semantic_catalog"],
                    batch["legal_catalog_mask_10"],
                    batch["legal_target_mask_10"],
                )
            ms_per_turn = (time.perf_counter() - t0) * 1000.0 / iters
            print(
                f"[Export & Latency] XAMODEL1 fp32={p32.stat().st_size/1024:.1f}KB int8={p8.stat().st_size/1024:.1f}KB | "
                f"ONNX opset={info['opset']} inits={info['initializers']} | lite CPU latency={ms_per_turn:.2f}ms/turn"
            )
            self.assertLess(ms_per_turn, 25.0, f"lite CPU latency unexpectedly slow: {ms_per_turn:.2f}ms")


if __name__ == "__main__":
    unittest.main(verbosity=2)
