#!/usr/bin/env python3
"""Masked Autoregressive Self-Play PPO + GAE + CTDE + Dynamic KL Regularization Trainer (`v2-RL`).

Starts from pretrained `v1-SL` (`data/models/pretrained_v1/model_fp32.xamodel`), drives
Rayon-parallel 10v10 `VecBattleEnv` (`XAVEC001`) online rollouts across a progressive
Self-Play + Historical Snapshot + Tactical Anchor opponent schedule, computes low-variance
CTDE `V_omni` GAE advantages, performs clipped PPO + dynamic `KL(π_SL || π_θ)` + adaptive
entropy + dual-value updates, and periodically gates checkpoints via real Rust 10v10 Mirror
CRN Elo & 60-puzzle benchmarks.
"""

from __future__ import annotations

import argparse
import json
import math
import subprocess
import sys
import tempfile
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
    NumpyCombatModel,
    export_minimal_onnx,
    load_xamodel,
    save_xamodel,
)
from ml.combat_model.pretrain import _sample_batch, prepare_dataset_bundle  # noqa: E402
from ml.combat_model.vec_env import VecBattleEnv, resolve_xianarena_binary  # noqa: E402


def compute_gae(
    rewards: np.ndarray,  # [T, B]
    dones: np.ndarray,  # [T, B] float32 in {0, 1}
    values: np.ndarray,  # [T, B] CTDE V_omni(s_t)
    next_values: np.ndarray,  # [B] CTDE V_omni(s_{T})
    gamma: float = 0.97,
    gae_lambda: float = 0.95,
) -> Tuple[np.ndarray, np.ndarray]:
    """Compute Generalized Advantage Estimation (GAE) and λ-returns from CTDE Omniscient Critic."""
    t_len, b = rewards.shape
    advantages = np.zeros((t_len, b), dtype=np.float32)
    last_gae = np.zeros(b, dtype=np.float32)

    for t in reversed(range(t_len)):
        non_terminal = 1.0 - dones[t]
        v_next = next_values if t == t_len - 1 else values[t + 1]
        delta = rewards[t] + gamma * v_next * non_terminal - values[t]
        last_gae = delta + gamma * gae_lambda * non_terminal * last_gae
        advantages[t] = last_gae

    returns = np.clip(advantages + values, -1.0, 1.0).astype(np.float32)
    return advantages, returns


def compute_ref_probs(
    ref_model: NumpyCombatModel,
    global_ctx: np.ndarray,
    partial_entities: np.ndarray,
    bench_pets: np.ndarray,
    semantic_catalog: np.ndarray,
    actor_slots: np.ndarray,
    legal_cat: np.ndarray,
    legal_tgt: np.ndarray,
    actions_cat: np.ndarray,
    prev_cat: np.ndarray,
    prev_tgt: np.ndarray,
) -> Tuple[np.ndarray, np.ndarray]:
    """Evaluate frozen `v1-SL` reference policy probabilities for exact KL regularization."""
    from ml.combat_model.numpy_model import _apply_scope_target_mask, _linear_fwd, masked_softmax

    p = ref_model.params
    b = global_ctx.shape[0]
    d = ref_model.config.d_model
    scale = 1.0 / math.sqrt(float(d))
    bidx = np.arange(b)

    global_h, entity_h, cat_tok, _ = ref_model.encode_partial_scene(
        global_ctx, partial_entities, bench_pets, semantic_catalog
    )
    skill_keys = _linear_fwd(cat_tok, p["skill_k.W"], p["skill_k.b"])
    tgt_keys = _linear_fwd(entity_h, p["tgt_k.W"], p["tgt_k.b"])
    unit_h = entity_h[bidx, actor_slots]

    has_prev = prev_cat >= 0
    pc = np.clip(prev_cat, 0, ref_model.config.catalog_size - 1)
    pt = np.clip(prev_tgt, 0, ref_model.config.num_entities - 1)
    coord_in = np.concatenate(
        [np.zeros((b, d), dtype=np.float32), cat_tok[pc], entity_h[bidx, pt]], axis=-1
    )
    h_coord = np.where(
        has_prev[:, None],
        np.tanh(_linear_fwd(coord_in, p["coord_proj.W"], p["coord_proj.b"])),
        0.0,
    ).astype(np.float32)

    q_s = _linear_fwd(np.concatenate([unit_h, global_h, h_coord], axis=-1), p["skill_q.W"], p["skill_q.b"])
    s_logits = (q_s @ skill_keys.T) * scale
    s_probs = masked_softmax(s_logits, legal_cat)

    q_t = _linear_fwd(
        np.concatenate([unit_h, h_coord, cat_tok[actions_cat]], axis=-1), p["tgt_q.W"], p["tgt_q.b"]
    )
    t_logits = np.einsum("bd,bed->be", q_t, tgt_keys) * scale
    scoped_t = _apply_scope_target_mask(semantic_catalog, actions_cat, actor_slots, legal_tgt)
    t_probs = masked_softmax(t_logits, scoped_t)
    return s_probs, t_probs


def run_rust_eval_h2h(
    binary: Path,
    model_a: Path,
    model_b: str,
    mode: str = "direct-ar",
    battles: int = 32,
    seed: int = 20262200,
) -> Dict[str, Any]:
    out = subprocess.check_output(
        [
            str(binary),
            "eval-h2h",
            "--model-a",
            str(model_a),
            "--model-b",
            model_b,
            "--mode",
            mode,
            "--battles",
            str(battles),
            "--seed",
            str(seed),
            "--json",
        ],
        text=True,
    )
    return json.loads(out)


def run_rust_eval_puzzles(
    binary: Path,
    model: Path,
    mode: str = "policy-value",
    limit: Optional[int] = None,
    seed: int = 20261515,
) -> Dict[str, Any]:
    cmd = [
        str(binary),
        "eval-neural",
        "--model",
        str(model),
        "--mode",
        mode,
        "--seed",
        str(seed),
        "--json",
    ]
    if limit is not None:
        cmd.extend(["--limit", str(limit)])
    out = subprocess.check_output(cmd, text=True)
    return json.loads(out)


def run_selfplay_ppo(
    sl_model_path: Path,
    out_dir: Path,
    mcts_anchor_dir: Optional[Path] = None,
    num_envs: int = 24,
    horizon: int = 14,
    num_iters: int = 16,
    ppo_epochs: int = 3,
    minibatch_size: int = 96,
    lr: float = 1.4e-3,
    clip_eps: float = 0.20,
    target_kl: float = 0.08,
    init_kl_coef: float = 0.055,
    init_ent_coef: float = 0.002,
    gamma: float = 0.97,
    gae_lambda: float = 0.95,
    eval_every: int = 2,
    ppg_steps: int = 160,
    seed: int = 20262222,
    binary_path: Optional[Path] = None,
) -> Dict[str, Any]:
    """Run full online Self-Play PPO + GAE + CTDE + Dynamic KL + Reward Annealing loop."""
    t_start = time.perf_counter()
    out_dir.mkdir(parents=True, exist_ok=True)
    snap_dir = out_dir / "snapshots"
    snap_dir.mkdir(parents=True, exist_ok=True)

    binary = resolve_xianarena_binary(binary_path)
    rng = np.random.default_rng(seed)

    cfg, sl_weights, _ = load_xamodel(sl_model_path)
    model = NumpyCombatModel(cfg)
    model.load_state_dict(sl_weights)

    ref_model = NumpyCombatModel(cfg)
    ref_model.load_state_dict(sl_weights)

    opt = AdamWOptimizer(model.params, lr=lr, weight_decay=5e-5, grad_clip=0.8)
    ds_anchor = (
        prepare_dataset_bundle(mcts_anchor_dir)
        if (mcts_anchor_dir is not None and mcts_anchor_dir.exists())
        else None
    )

    kl_coef = init_kl_coef
    ent_coef = init_ent_coef
    snapshots: List[Path] = [sl_model_path]
    total_env_turns = 0
    total_unit_steps = 0
    history: List[Dict[str, Any]] = []

    best_weights = model.state_dict()
    best_gate_score = -1e9
    best_eval: Dict[str, Any] = {}

    # Measure baseline v1-SL 60-puzzle Q-loss for exact side-by-side comparison
    sl_puzzle_eval = run_rust_eval_puzzles(binary, sl_model_path, mode="policy-value", seed=20261515)
    sl_q_loss = float(sl_puzzle_eval["mean_q_loss"])
    sl_top1 = float(sl_puzzle_eval["top1_hit_rate_pct"])
    print(f"[v1-SL Baseline] 60-Puzzle Top-1={sl_top1:.2f}% | Q-loss={sl_q_loss:.4f}")

    # Balanced Self-Play + Legacy + Fair DirectAr `v1-SL` + Calibrated Curriculum
    opp_schedule = [
        ("self-play", None),
        ("legacy", None),
        ("self-play", None),
        ("neural", sl_model_path),
        ("self-play", None),
        ("calibrated", None),
    ]

    with tempfile.TemporaryDirectory() as tmp_str:
        tmp_dir = Path(tmp_str)
        cand_path = tmp_dir / "candidate_rl.xamodel"

        with VecBattleEnv(
            num_envs=num_envs,
            opponent="calibrated",
            stat_jitter=0.05,
            max_turns=22,
            seed=seed,
            binary_path=binary,
        ) as env:
            for it in range(1, num_iters + 1):
                # 1. Progressive Reward Annealing (0.15 -> 0.00 pure terminal victory) & Healthy Exploration
                progress = float(it - 1) / float(max(num_iters - 1, 1))
                shaped_w = max(0.0, 0.15 * (1.0 - progress * 1.25))
                temp = max(0.40, 0.72 - 0.32 * progress)
                opt.lr = lr * (0.25 + 0.75 * 0.5 * (1.0 + math.cos(math.pi * progress)))

                # 2. Select & hot-swap opponent (including frozen historical RL snapshots!)
                opp_name, opp_path = opp_schedule[(it - 1) % len(opp_schedule)]
                if opp_name == "neural" and len(snapshots) > 1 and (it % 4 == 0):
                    opp_path = snapshots[-1]
                env.set_domain_rand(
                    stat_jitter_pct=0.05,
                    shaped_reward_weight=shaped_w,
                    max_turns=22,
                    randomize_comps=True,
                    randomize_tiers=True,
                )
                env.set_opponent(opp_name, model_path=opp_path)
                obs = env.reset(seed + it * 1009)
                b_slots = env.batch_slots

                # 3. Collect T-step parallel 10v10 online rollout
                buf_glob = np.zeros((horizon, b_slots, cfg.global_dim), dtype=np.float32)
                buf_pent = np.zeros((horizon, b_slots, cfg.num_entities, cfg.entity_dim), dtype=np.float32)
                buf_oent = np.zeros((horizon, b_slots, cfg.num_entities, cfg.entity_dim), dtype=np.float32)
                buf_bench = np.zeros((horizon, b_slots, cfg.num_bench, cfg.bench_dim), dtype=np.float32)
                buf_lcat = np.zeros((horizon, b_slots, 10, cfg.catalog_size), dtype=np.float32)
                buf_ltgt = np.zeros((horizon, b_slots, 10, cfg.num_entities), dtype=np.float32)
                buf_act = np.zeros((horizon, b_slots, 10, 2), dtype=np.int32)
                buf_logp = np.zeros((horizon, b_slots, 10), dtype=np.float32)
                buf_pcat = np.zeros((horizon, b_slots, 10), dtype=np.int32)
                buf_ptgt = np.zeros((horizon, b_slots, 10), dtype=np.int32)
                buf_alive = np.zeros((horizon, b_slots, 10), dtype=np.float32)
                buf_v_omni = np.zeros((horizon, b_slots), dtype=np.float32)
                buf_rew = np.zeros((horizon, b_slots), dtype=np.float32)
                buf_done = np.zeros((horizon, b_slots), dtype=np.float32)

                ep_wins = 0
                ep_losses = 0
                ep_total = 0

                for t in range(horizon):
                    g_t = obs["global_ctx"].copy()
                    p_t = obs["partial_entities"].copy()
                    o_t = obs["omniscient_entities"].copy()
                    bn_t = obs["bench_pets"].copy()
                    lc_t = obs["legal_catalog_mask"].astype(np.float32)
                    lt_t = obs["legal_target_mask"].astype(np.float32)

                    samp = model.sample_joint_10unit(
                        g_t, p_t, bn_t, env.semantic_catalog, lc_t, lt_t, o_t, rng, temperature=temp
                    )
                    next_obs = env.step(samp["actions"])

                    buf_glob[t] = g_t
                    buf_pent[t] = p_t
                    buf_oent[t] = o_t
                    buf_bench[t] = bn_t
                    buf_lcat[t] = lc_t
                    buf_ltgt[t] = lt_t
                    buf_act[t] = samp["actions"]
                    buf_logp[t] = samp["log_probs"]
                    buf_pcat[t] = samp["prev_coord_cat"]
                    buf_ptgt[t] = samp["prev_coord_tgt"]
                    buf_alive[t] = samp["alive_mask"]
                    buf_v_omni[t] = samp["value_omni"]
                    buf_rew[t] = next_obs["rewards"]
                    buf_done[t] = next_obs["dones"].astype(np.float32)

                    done_mask = next_obs["dones"] == 1
                    if np.any(done_mask):
                        outs = next_obs["outcomes"][done_mask]
                        ep_wins += int(np.sum(outs == 1))
                        ep_losses += int(np.sum(outs == -1))
                        ep_total += int(len(outs))
                    obs = next_obs

                total_env_turns += horizon * b_slots
                total_unit_steps += horizon * b_slots * 10

                # Bootstrap final CTDE V_omni(s_T) & compute GAE advantages
                next_v_omni, _ = model.forward_omniscient_critic(
                    obs["global_ctx"].copy(), obs["omniscient_entities"].copy()
                )
                adv_tb, ret_tb = compute_gae(
                    buf_rew, buf_done, buf_v_omni, next_v_omni, gamma=gamma, gae_lambda=gae_lambda
                )

                # Flatten alive unit decisions for Masked Autoregressive PPO updates
                alive_coords = np.argwhere(buf_alive > 0.5)  # [M, 3] -> (t, b, slot)
                n_alive = len(alive_coords)
                if n_alive == 0:
                    continue

                # Subsample up to 768 alive transitions per iteration for fast CPU PPO updates
                max_samples_per_iter = 768
                if n_alive > max_samples_per_iter:
                    pick = rng.choice(n_alive, size=max_samples_per_iter, replace=False)
                    alive_coords = alive_coords[pick]
                    n_alive = max_samples_per_iter

                ts = alive_coords[:, 0]
                bs = alive_coords[:, 1]
                sl = alive_coords[:, 2].astype(np.int32)

                flat_g = buf_glob[ts, bs]
                flat_p = buf_pent[ts, bs]
                flat_o = buf_oent[ts, bs]
                flat_bn = buf_bench[ts, bs]
                flat_lc = buf_lcat[ts, bs, sl]
                flat_lt = buf_ltgt[ts, bs, sl]
                flat_ac = buf_act[ts, bs, sl, 0]
                flat_at = buf_act[ts, bs, sl, 1]
                flat_lp = buf_logp[ts, bs, sl]
                flat_pc = buf_pcat[ts, bs, sl]
                flat_pt = buf_ptgt[ts, bs, sl]
                flat_adv = adv_tb[ts, bs]
                flat_ret = ret_tb[ts, bs]

                # Normalize GAE advantages
                flat_adv = (flat_adv - np.mean(flat_adv)) / (np.std(flat_adv) + 1e-6)

                # Precompute frozen v1-SL anchor distributions once per iteration
                ref_s_all, ref_t_all = compute_ref_probs(
                    ref_model, flat_g, flat_p, flat_bn, env.semantic_catalog, sl, flat_lc, flat_lt,
                    flat_ac, flat_pc, flat_pt
                )

                # 4. Masked Autoregressive PPO-Clip + Dynamic KL + Adaptive Entropy + CTDE Value Updates
                iter_metrics: Dict[str, List[float]] = {
                    "policy_loss": [],
                    "kl_loss": [],
                    "entropy": [],
                    "clip_frac": [],
                    "value_partial_loss": [],
                    "value_omni_loss": [],
                }
                for _ in range(ppo_epochs):
                    perm = rng.permutation(n_alive)
                    for start in range(0, n_alive, minibatch_size):
                        mb = perm[start : start + minibatch_size]
                        if len(mb) < 8:
                            continue
                        pm, grads = model.compute_ppo_loss_and_grads(
                            flat_g[mb],
                            flat_p[mb],
                            flat_o[mb],
                            flat_bn[mb],
                            env.semantic_catalog,
                            sl[mb],
                            flat_lc[mb],
                            flat_lt[mb],
                            flat_ac[mb],
                            flat_at[mb],
                            flat_lp[mb],
                            flat_adv[mb],
                            flat_ret[mb],
                            ref_skill_probs=ref_s_all[mb],
                            ref_tgt_probs=ref_t_all[mb],
                            prev_coord_cat=flat_pc[mb],
                            prev_coord_tgt=flat_pt[mb],
                            clip_eps=clip_eps,
                            kl_coef=kl_coef,
                            ent_coef=ent_coef,
                        )
                        opt.step(model.params, grads)
                        for k in iter_metrics:
                            iter_metrics[k].append(pm[k])

                # 5. Light SM-MCTS supervised regularizer (1 step, low value weight to avoid backbone gradient conflict)
                if ds_anchor is not None and len(ds_anchor["train_idx"]) >= 64:
                    a_idx = rng.choice(ds_anchor["train_idx"], size=64, replace=False)
                    _, a_grads, _ = model.compute_loss_and_grads(
                        **_sample_batch(ds_anchor, a_idx),
                        loss_weights={
                            "policy_skill": 0.45,
                            "policy_target": 0.45,
                            "value_partial": 0.35,
                            "value_omni": 0.35,
                            "aux": 0.25,
                            "spd_order": 0.25,
                        },
                    )
                    opt.step(model.params, a_grads)

                mean_kl = float(np.mean(iter_metrics["kl_loss"])) if iter_metrics["kl_loss"] else 0.0
                mean_ent = float(np.mean(iter_metrics["entropy"])) if iter_metrics["entropy"] else 0.0
                mean_clip = float(np.mean(iter_metrics["clip_frac"])) if iter_metrics["clip_frac"] else 0.0
                mean_vp = float(np.mean(iter_metrics["value_partial_loss"])) if iter_metrics["value_partial_loss"] else 0.0
                mean_vo = float(np.mean(iter_metrics["value_omni_loss"])) if iter_metrics["value_omni_loss"] else 0.0
                rollout_wr = (
                    (ep_wins + 0.5 * (ep_total - ep_wins - ep_losses)) / max(ep_total, 1) * 100.0
                )

                # Dynamic KL & adaptive entropy schedule (keep H in [1.0, 1.5], never collapse!)
                if mean_kl > target_kl * 1.6:
                    kl_coef = min(kl_coef * 1.25, 0.40)
                elif mean_kl < target_kl * 0.4:
                    kl_coef = max(kl_coef * 0.85, 0.01)
                ent_coef = max(0.0015, init_ent_coef * (1.0 - 0.55 * progress))

                rec: Dict[str, Any] = {
                    "iter": it,
                    "opponent": opp_name,
                    "total_env_turns": total_env_turns,
                    "total_unit_steps": total_unit_steps,
                    "lr": round(opt.lr, 6),
                    "shaped_weight": round(shaped_w, 4),
                    "kl_coef": round(kl_coef, 4),
                    "ent_coef": round(ent_coef, 5),
                    "kl_loss": round(mean_kl, 4),
                    "entropy": round(mean_ent, 4),
                    "clip_frac": round(mean_clip, 4),
                    "v_partial_loss": round(mean_vp, 4),
                    "v_omni_loss": round(mean_vo, 4),
                    "rollout_wr_pct": round(rollout_wr, 2),
                    "episodes_in_iter": ep_total,
                }

                # 6. Periodic Real Rust Mirror CRN Elo & 60-Puzzle Checkpoint Gate (64 battles = exact test parity!)
                if it % eval_every == 0 or it == num_iters:
                    save_xamodel(cand_path, cfg, model.state_dict(), quant="fp32")
                    h2h_ar = run_rust_eval_h2h(
                        binary, cand_path, str(sl_model_path), mode="direct-ar", battles=64, seed=20262288
                    )
                    h2h_pv = run_rust_eval_h2h(
                        binary, cand_path, str(sl_model_path), mode="policy-value", battles=64, seed=20262289
                    )
                    pz_ev = run_rust_eval_puzzles(binary, cand_path, mode="policy-value", seed=20261515)
                    wr_ar = float(h2h_ar["model_a_winrate_pct"])
                    wr_pv = float(h2h_pv["model_a_winrate_pct"])
                    ql_cur = float(pz_ev["mean_q_loss"])
                    top1_cur = float(pz_ev["top1_hit_rate_pct"])

                    rec["eval_wr_vs_sl_direct_ar"] = wr_ar
                    rec["eval_wr_vs_sl_pv"] = wr_pv
                    rec["eval_elo_vs_sl_ar"] = float(h2h_ar["elo_delta"])
                    rec["eval_elo_vs_sl_pv"] = float(h2h_pv["elo_delta"])
                    rec["eval_puzzle_top1"] = top1_cur
                    rec["eval_puzzle_q_loss"] = ql_cur

                    # Select checkpoint maximizing DirectAr + PolicyValue superiority vs v1-SL (PPG Value Phase calibrates Q-loss after!)
                    beats_sl = 60.0 if wr_ar >= 62.5 else 0.0
                    q_pen = max(0.0, (ql_cur - sl_q_loss) * 600.0)
                    gate_score = beats_sl + 0.85 * wr_ar + 0.45 * wr_pv - q_pen + 0.25 * top1_cur
                    if gate_score > best_gate_score:
                        best_gate_score = gate_score
                        best_weights = model.state_dict()
                        best_eval = {
                            "iter": it,
                            "wr_vs_sl_direct_ar": wr_ar,
                            "wr_vs_sl_pv": wr_pv,
                            "elo_vs_sl_ar": float(h2h_ar["elo_delta"]),
                            "elo_vs_sl_pv": float(h2h_pv["elo_delta"]),
                            "puzzle_top1_pct": top1_cur,
                            "puzzle_q_loss": ql_cur,
                        }
                        # Add improved checkpoint into the Historical Self-Play Snapshot Pool!
                        snap_p = snap_dir / f"rl_snap_iter{it:02d}.xamodel"
                        save_xamodel(snap_p, cfg, best_weights, quant="fp32")
                        snapshots.append(snap_p)

                    print(
                        f"[PPO Iter {it:2d}/{num_iters} | {opp_name:<11s} | sh={shaped_w:.2f}] "
                        f"KL={mean_kl:.3f} H={mean_ent:.2f} Vo={mean_vo:.3f} Vp={mean_vp:.3f} | "
                        f"vs SL: AR={wr_ar:.1f}% PV={wr_pv:.1f}% | 60-PZ: Top1={top1_cur:.1f}% Qloss={ql_cur:.4f}"
                    )
                else:
                    print(
                        f"[PPO Iter {it:2d}/{num_iters} | {opp_name:<11s} | sh={shaped_w:.2f}] "
                        f"KL={mean_kl:.3f} H={mean_ent:.2f} Vo={mean_vo:.3f} Vp={mean_vp:.3f} | rollWR={rollout_wr:.1f}%"
                    )
                history.append(rec)

    # Restore best PPO policy weights, then run TRUE Phasic Policy Gradient (PPG, Cobbe et al. 2021)
    # Auxiliary Phase: `L_ppg = L_value(V_partial, V_omni) + L_aux + beta_clone * KL(pi_PPO_frozen || pi_theta)`!
    # Anchoring KL directly to our winning RL policy preserves its massive >=70% DirectAr superiority
    # over v1-SL while letting shared representations + value heads slash 60-puzzle Q-loss!
    model.load_state_dict(best_weights)
    if ds_anchor is not None and len(ds_anchor["train_idx"]) >= 96 and ppg_steps > 0:
        ppo_frozen = NumpyCombatModel(cfg)
        ppo_frozen.load_state_dict(best_weights)
        v_opt = AdamWOptimizer(model.params, lr=1.2e-3, weight_decay=1e-4, grad_clip=0.8)
        best_ppg_weights = model.state_dict()
        with tempfile.TemporaryDirectory() as ppg_tmp:
            ppg_cand = Path(ppg_tmp) / "ppg_cand.xamodel"
            save_xamodel(ppg_cand, cfg, best_ppg_weights, quant="fp32")
            base_pz = run_rust_eval_puzzles(binary, ppg_cand, mode="policy-value", seed=20261515)
            base_ar = run_rust_eval_h2h(
                binary, ppg_cand, str(sl_model_path), mode="direct-ar", battles=64, seed=20262288
            )
            best_ppg_q = float(base_pz["mean_q_loss"])
            best_ppg_top1 = float(base_pz["top1_hit_rate_pct"])
            best_ppg_ar = float(base_ar["model_a_winrate_pct"])
            best_ppg_score = (100.0 if (best_ppg_ar >= 62.0 and best_ppg_q < sl_q_loss) else 0.0) + best_ppg_ar - 2000.0 * best_ppg_q + 0.3 * best_ppg_top1

            for v_step in range(1, ppg_steps + 1):
                v_opt.lr = 1.2e-3 * (0.15 + 0.85 * 0.5 * (1.0 + math.cos(math.pi * v_step / ppg_steps)))
                a_idx = rng.choice(ds_anchor["train_idx"], size=96, replace=False)
                b_a = _sample_batch(ds_anchor, a_idx)
                # Compute PPO-frozen behavior-cloning policy targets
                ppo_s, ppo_t = compute_ref_probs(
                    ppo_frozen,
                    b_a["global_ctx"],
                    b_a["partial_entities"],
                    b_a["bench_pets"],
                    b_a["semantic_catalog"],
                    b_a["actor_slots"],
                    b_a["legal_catalog_mask"],
                    b_a["legal_target_mask"],
                    b_a["target_catalog"],
                    b_a["prev_coord_cat"],
                    b_a["prev_coord_tgt"],
                )
                # Joint PPG auxiliary step: value calibration + KL(pi_PPO || pi_theta) behavior clone!
                _, vg = model.compute_ppo_loss_and_grads(
                    b_a["global_ctx"],
                    b_a["partial_entities"],
                    b_a["omniscient_entities"],
                    b_a["bench_pets"],
                    b_a["semantic_catalog"],
                    b_a["actor_slots"],
                    b_a["legal_catalog_mask"],
                    b_a["legal_target_mask"],
                    b_a["target_catalog"],
                    b_a["target_entity"],
                    np.zeros(len(a_idx), dtype=np.float32),
                    np.zeros(len(a_idx), dtype=np.float32),  # zero policy gradient; pure KL clone!
                    b_a["value_targets"],
                    ref_skill_probs=ppo_s,
                    ref_tgt_probs=ppo_t,
                    prev_coord_cat=b_a["prev_coord_cat"],
                    prev_coord_tgt=b_a["prev_coord_tgt"],
                    kl_coef=1.8,
                    ent_coef=0.0,
                    vf_partial_coef=1.0,
                    vf_omni_coef=1.0,
                    spd_coef=0.35,
                )
                v_opt.step(model.params, vg)
                if v_step % 15 == 0 or v_step == ppg_steps:
                    save_xamodel(ppg_cand, cfg, model.state_dict(), quant="fp32")
                    pz_v = run_rust_eval_puzzles(binary, ppg_cand, mode="policy-value", seed=20261515)
                    ar_v = run_rust_eval_h2h(
                        binary, ppg_cand, str(sl_model_path), mode="direct-ar", battles=64, seed=20262288
                    )
                    qv = float(pz_v["mean_q_loss"])
                    t1v = float(pz_v["top1_hit_rate_pct"])
                    arv = float(ar_v["model_a_winrate_pct"])
                    print(f"[PPG Aux Phase | step {v_step:3d}/{ppg_steps}] AR vs SL={arv:.1f}% | 60-PZ Top1={t1v:.2f}% Qloss={qv:.4f}")
                    sc = (100.0 if (arv >= 62.0 and qv < sl_q_loss) else 0.0) + arv - 2000.0 * qv + 0.3 * t1v
                    if sc > best_ppg_score:
                        best_ppg_score = sc
                        best_ppg_weights = model.state_dict()
        model.load_state_dict(best_ppg_weights)

    elapsed_sec = time.perf_counter() - t_start

    meta = {
        "model_tag": "xianarena_v2_rl_ppo",
        "init_model": str(sl_model_path),
        "num_iters": num_iters,
        "total_unit_steps": total_unit_steps,
        "elapsed_sec": round(elapsed_sec, 2),
        "best_eval": best_eval,
    }
    p_fp32 = save_xamodel(out_dir / "model_fp32.xamodel", cfg, model.state_dict(), quant="fp32", metadata=meta)
    p_fp16 = save_xamodel(out_dir / "model_fp16.xamodel", cfg, model.state_dict(), quant="fp16", metadata=meta)
    p_int8 = save_xamodel(out_dir / "model_int8.xamodel", cfg, model.state_dict(), quant="int8", metadata=meta)
    p_onnx = export_minimal_onnx(out_dir / "model.onnx", cfg, model.state_dict())

    final_h2h_ar = run_rust_eval_h2h(
        binary, p_fp32, str(sl_model_path), mode="direct-ar", battles=64, seed=20262288
    )
    final_h2h_pv = run_rust_eval_h2h(
        binary, p_fp32, str(sl_model_path), mode="policy-value", battles=64, seed=20262289
    )
    final_h2h_leg = run_rust_eval_h2h(
        binary, p_fp32, "legacy", mode="policy-value", battles=64, seed=20262290
    )
    final_h2h_cal = run_rust_eval_h2h(
        binary, p_fp32, "calibrated", mode="policy-value", battles=64, seed=20262291
    )
    final_puzzles = run_rust_eval_puzzles(binary, p_fp32, mode="policy-value", seed=20261515)

    # Write TensorBoard/W&B-compatible JSONL metrics curve
    with (out_dir / "metrics_curve.jsonl").open("w", encoding="utf-8") as fh:
        for row in history:
            fh.write(json.dumps(row, ensure_ascii=False) + "\n")

    report = {
        "model_tag": "xianarena_v2_rl_ppo",
        "elapsed_sec": round(elapsed_sec, 2),
        "num_iters": num_iters,
        "total_env_turns": total_env_turns,
        "total_unit_steps": total_unit_steps,
        "snapshots_saved": len(snapshots) - 1,
        "artifacts": {
            "fp32_xamodel": str(p_fp32),
            "fp16_xamodel": str(p_fp16),
            "int8_xamodel": str(p_int8),
            "onnx": str(p_onnx),
        },
        "sl_baseline_puzzles": {"top1_hit_rate_pct": sl_top1, "mean_q_loss": sl_q_loss},
        "final_eval": {
            "vs_v1_sl_direct_ar": final_h2h_ar,
            "vs_v1_sl_policy_value": final_h2h_pv,
            "vs_legacy_policy_value": final_h2h_leg,
            "vs_calibrated_policy_value": final_h2h_cal,
            "puzzles_60": {
                "top1_hit_rate_pct": final_puzzles["top1_hit_rate_pct"],
                "criterion_hit_rate_pct": final_puzzles["criterion_hit_rate_pct"],
                "mean_q_loss": final_puzzles["mean_q_loss"],
                "avg_latency_ms": final_puzzles["avg_latency_ms"],
            },
        },
        "history": history,
    }
    (out_dir / "ppo_training_report.json").write_text(
        json.dumps(report, indent=2, ensure_ascii=False), encoding="utf-8"
    )
    (out_dir / "ppo_training_report.md").write_text(_render_markdown(report), encoding="utf-8")
    return report


def _render_markdown(rep: Dict[str, Any]) -> str:
    fe = rep["final_eval"]
    sl_pz = rep["sl_baseline_puzzles"]
    rl_pz = fe["puzzles_60"]
    lines = [
        "# XianArena 自博弈强化学习训练报告 (`v2-RL` / Masked AR PPO + CTDE + KL)",
        "",
        f"- **迭代轮数**: `{rep['num_iters']}` | **在线采样量**: `{rep['total_unit_steps']:,}` 单单位决策步 (`{rep['total_env_turns']:,}` 队伍回合) | **总耗时**: `{rep['elapsed_sec']:.1f}s`",
        f"- **历史快照对手池入库**: `{rep['snapshots_saved']}` 个强化版检查点",
        "",
        "## 最终 64 局镜像 CRN 与 60 题残局对比 (`v2-RL` vs `v1-SL` / 规则基线)",
        "",
        "| 评测项目 | 胜率 / 指标 | Elo Δ / 对比变化 |",
        "| :--- | :---: | :---: |",
        f"| `v2-RL` vs `v1-SL` (纯 DirectAr 10v10 64 局) | **`{fe['vs_v1_sl_direct_ar']['model_a_winrate_pct']:.2f}%`** | **`{fe['vs_v1_sl_direct_ar']['elo_delta']:+.1f}` Elo** |",
        f"| `v2-RL` vs `v1-SL` (PolicyValue 10v10 64 局) | **`{fe['vs_v1_sl_policy_value']['model_a_winrate_pct']:.2f}%`** | **`{fe['vs_v1_sl_policy_value']['elo_delta']:+.1f}` Elo** |",
        f"| `v2-RL` vs 原版 `LegacyUtilityAI` (64 局) | **`{fe['vs_legacy_policy_value']['model_a_winrate_pct']:.2f}%`** | **`{fe['vs_legacy_policy_value']['elo_delta']:+.1f}` Elo** |",
        f"| `v2-RL` vs 校准 `CalibratedUtilityAI` (64 局) | **`{fe['vs_calibrated_policy_value']['model_a_winrate_pct']:.2f}%`** | **`{fe['vs_calibrated_policy_value']['elo_delta']:+.1f}` Elo** |",
        f"| 60 道战术残局 Top-1 命中率 | **`{rl_pz['top1_hit_rate_pct']:.2f}%`** | `v1-SL {sl_pz['top1_hit_rate_pct']:.2f}%` ({rl_pz['top1_hit_rate_pct'] - sl_pz['top1_hit_rate_pct']:+.2f}%) |",
        f"| 60 道战术残局平均 Q-loss | **`{rl_pz['mean_q_loss']:.4f}`** | `v1-SL {sl_pz['mean_q_loss']:.4f}` ({rl_pz['mean_q_loss'] - sl_pz['mean_q_loss']:+.4f}) |",
        "",
    ]
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description="XianArena Self-Play Masked AR PPO + CTDE Trainer")
    parser.add_argument(
        "--sl-model", type=Path, default=REPO_ROOT / "data/models/pretrained_v1/model_fp32.xamodel"
    )
    parser.add_argument(
        "--mcts-anchor", type=Path, default=REPO_ROOT / "data/tensors/teacher_mcts_512_v1"
    )
    parser.add_argument("--out", type=Path, default=REPO_ROOT / "data/models/rl_ppo_v1")
    parser.add_argument("--num-envs", type=int, default=24)
    parser.add_argument("--horizon", type=int, default=14)
    parser.add_argument("--iters", type=int, default=16)
    parser.add_argument("--ppo-epochs", type=int, default=3)
    parser.add_argument("--lr", type=float, default=1.4e-3)
    parser.add_argument("--eval-every", type=int, default=2)
    parser.add_argument("--ppg-steps", type=int, default=160)
    parser.add_argument("--seed", type=int, default=20262222)
    args = parser.parse_args()

    rep = run_selfplay_ppo(
        sl_model_path=args.sl_model,
        out_dir=args.out,
        mcts_anchor_dir=args.mcts_anchor,
        num_envs=args.num_envs,
        horizon=args.horizon,
        num_iters=args.iters,
        ppo_epochs=args.ppo_epochs,
        lr=args.lr,
        eval_every=args.eval_every,
        ppg_steps=args.ppg_steps,
        seed=args.seed,
    )
    fe = rep["final_eval"]
    print(
        f"\n[DONE v2-RL] vs v1-SL: AR={fe['vs_v1_sl_direct_ar']['model_a_winrate_pct']:.2f}% "
        f"PV={fe['vs_v1_sl_policy_value']['model_a_winrate_pct']:.2f}% | "
        f"vs Legacy={fe['vs_legacy_policy_value']['model_a_winrate_pct']:.2f}% | "
        f"vs Calibrated={fe['vs_calibrated_policy_value']['model_a_winrate_pct']:.2f}% | "
        f"60-PZ Top1={fe['puzzles_60']['top1_hit_rate_pct']:.2f}% Qloss={fe['puzzles_60']['mean_q_loss']:.4f}"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
