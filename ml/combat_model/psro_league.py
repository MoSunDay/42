#!/usr/bin/env python3
"""AlphaStar / PSRO League Training System (`psro_league.py`).

Implements a 3-role competitive league over 10v10 《仙盟斩道》 combat:
  1. `MainAgent` — trained with Prioritized Fictitious Self-Play (PFSP, f_hard = (1 - p)^2)
     against all historical nodes, Main Exploiters, and League Exploiters to eliminate blind
     spots and prevent cyclic forgetting.
  2. `MainExploiter` — periodically reset from `v1-SL` and trained specifically to counter
     the current `MainAgent` with higher exploration, forcing robust counter-play.
  3. `LeagueExploiter` — reset from `v1-SL` and trained against the entire league's Nash
     meta-mixture (`sigma*`) to expose global meta blind spots and broken archetypes.

Computes exact Rust 10v10 Mirror CRN pairwise payoff matrices (`xianarena eval-h2h`),
Multiplicative Weights Update (MWU) Nash equilibrium weights, Bradley-Terry Elo ladder,
and per-generation Exploitability bounds.
"""

from __future__ import annotations

import argparse
import json
import math
import shutil
import sys
import tempfile
import time
from dataclasses import dataclass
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
from ml.combat_model.ppo_selfplay import (  # noqa: E402
    compute_gae,
    compute_ref_probs,
    run_rust_eval_h2h,
    run_rust_eval_puzzles,
)
from ml.combat_model.pretrain import _sample_batch, prepare_dataset_bundle  # noqa: E402
from ml.combat_model.vec_env import VecBattleEnv, resolve_xianarena_binary  # noqa: E402


@dataclass
class LeagueMember:
    member_id: str
    role: str  # "anchor_sl" | "anchor_rl" | "main" | "main_exploiter" | "league_exploiter"
    generation: int
    path: Path


def solve_symmetric_nash_mwu(
    winrate_mat: np.ndarray, iters: int = 2500, lr: float = 0.08
) -> Tuple[np.ndarray, float]:
    """Solve symmetric two-player zero-sum meta-game `M = W - 0.5` via MWU.

    Returns `(nash_weights[K], saddle_gap)` where `sum(nash_weights) == 1.0`.
    """
    k = winrate_mat.shape[0]
    if k == 1:
        return np.array([1.0], dtype=np.float64), 0.0
    payoff = winrate_mat.astype(np.float64) - 0.5
    w = np.full(k, 1.0 / k, dtype=np.float64)
    avg_w = np.zeros(k, dtype=np.float64)
    for _ in range(iters):
        u = payoff @ w
        w = w * np.exp(lr * u)
        w = np.maximum(w, 1e-12)
        w /= np.sum(w)
        avg_w += w
    sigma = avg_w / float(iters)
    sigma /= np.sum(sigma)
    br_val = float(np.max(payoff @ sigma))
    return sigma, max(br_val, 0.0)


def fit_bradley_terry_elo(winrate_mat: np.ndarray, base_elo: float = 1500.0) -> List[float]:
    """Fit iterative Bradley-Terry Elo ratings from empirical pairwise winrate matrix `[K, K]`."""
    k = winrate_mat.shape[0]
    ratings = np.full(k, base_elo, dtype=np.float64)
    if k <= 1:
        return [round(base_elo, 1)] * k
    for _ in range(120):
        for i in range(k):
            w_i = 0.0
            exp_i = 0.0
            for j in range(k):
                if i == j:
                    continue
                w_i += float(winrate_mat[i, j])
                exp_i += 1.0 / (1.0 + 10.0 ** ((ratings[j] - ratings[i]) / 400.0))
            ratings[i] += 28.0 * (w_i - exp_i) / max(k - 1, 1)
        ratings -= np.mean(ratings) - base_elo
    return [round(float(r), 1) for r in ratings]


def pfsp_sampling_weights(winrates_against_pool: np.ndarray, power: float = 2.0) -> np.ndarray:
    """AlphaStar PFSP `f_hard(x) = (1 - p)^power`: concentrates training on hardest counters."""
    hard = np.power(np.clip(1.0 - winrates_against_pool, 0.05, 1.0), power)
    return hard / np.sum(hard)


def ppo_train_member_burst(
    init_weights: Dict[str, np.ndarray],
    sl_ref_model: NumpyCombatModel,
    cfg: Any,
    env: VecBattleEnv,
    opponent_pool: List[Tuple[str, Optional[Path], float]],  # (opp_name, path, prob)
    ds_anchor: Optional[Dict[str, Any]],
    rng: np.random.Generator,
    num_steps: int = 4,
    horizon: int = 12,
    lr: float = 1.1e-3,
    kl_coef: float = 0.04,
    ent_coef: float = 0.003,
    temp: float = 0.65,
    anchor_weight: float = 0.35,
    seed_offset: int = 0,
) -> Dict[str, np.ndarray]:
    """Train one league role (MainAgent / MainExploiter / LeagueExploiter) via online PPO bursts."""
    model = NumpyCombatModel(cfg)
    model.load_state_dict(init_weights)
    opt = AdamWOptimizer(model.params, lr=lr, weight_decay=5e-5, grad_clip=0.8)

    probs = np.array([x[2] for x in opponent_pool], dtype=np.float64)
    probs = probs / np.sum(probs)

    for step_i in range(num_steps):
        pick = int(rng.choice(len(opponent_pool), p=probs))
        opp_name, opp_path, _ = opponent_pool[pick]
        shaped_w = 0.08 * (1.0 - step_i / max(num_steps, 1))
        env.set_domain_rand(
            stat_jitter_pct=0.05,
            shaped_reward_weight=shaped_w,
            max_turns=22,
            randomize_comps=True,
            randomize_tiers=True,
        )
        env.set_opponent(opp_name, model_path=opp_path)
        obs = env.reset(20262300 + seed_offset * 100 + step_i * 17)
        b_slots = env.batch_slots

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
        buf_vo = np.zeros((horizon, b_slots), dtype=np.float32)
        buf_rew = np.zeros((horizon, b_slots), dtype=np.float32)
        buf_done = np.zeros((horizon, b_slots), dtype=np.float32)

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
            buf_vo[t] = samp["value_omni"]
            buf_rew[t] = next_obs["rewards"]
            buf_done[t] = next_obs["dones"].astype(np.float32)
            obs = next_obs

        next_vo, _ = model.forward_omniscient_critic(
            obs["global_ctx"].copy(), obs["omniscient_entities"].copy()
        )
        adv_tb, ret_tb = compute_gae(buf_rew, buf_done, buf_vo, next_vo)

        alive_coords = np.argwhere(buf_alive > 0.5)
        if len(alive_coords) == 0:
            continue
        if len(alive_coords) > 640:
            alive_coords = alive_coords[rng.choice(len(alive_coords), size=640, replace=False)]

        ts, bs, sl = alive_coords[:, 0], alive_coords[:, 1], alive_coords[:, 2].astype(np.int32)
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
        flat_adv = (flat_adv - np.mean(flat_adv)) / (np.std(flat_adv) + 1e-6)
        flat_ret = ret_tb[ts, bs]

        ref_s, ref_t = compute_ref_probs(
            sl_ref_model, flat_g, flat_p, flat_bn, env.semantic_catalog, sl, flat_lc, flat_lt,
            flat_ac, flat_pc, flat_pt
        )

        for _ in range(2):
            perm = rng.permutation(len(ts))
            for st in range(0, len(ts), 96):
                mb = perm[st : st + 96]
                if len(mb) < 8:
                    continue
                _, grads = model.compute_ppo_loss_and_grads(
                    flat_g[mb], flat_p[mb], flat_o[mb], flat_bn[mb], env.semantic_catalog,
                    sl[mb], flat_lc[mb], flat_lt[mb], flat_ac[mb], flat_at[mb], flat_lp[mb],
                    flat_adv[mb], flat_ret[mb], ref_skill_probs=ref_s[mb], ref_tgt_probs=ref_t[mb],
                    prev_coord_cat=flat_pc[mb], prev_coord_tgt=flat_pt[mb],
                    kl_coef=kl_coef, ent_coef=ent_coef,
                )
                opt.step(model.params, grads)

        if ds_anchor is not None and anchor_weight > 0.0 and len(ds_anchor["train_idx"]) >= 64:
            a_idx = rng.choice(ds_anchor["train_idx"], size=64, replace=False)
            _, ag, _ = model.compute_loss_and_grads(
                **_sample_batch(ds_anchor, a_idx),
                loss_weights={
                    "policy_skill": anchor_weight,
                    "policy_target": anchor_weight,
                    "value_partial": 0.35,
                    "value_omni": 0.35,
                    "aux": 0.2,
                    "spd_order": 0.2,
                },
            )
            opt.step(model.params, ag)

    return model.state_dict()


def update_payoff_matrix(
    binary: Path,
    members: List[LeagueMember],
    cache: Dict[Tuple[str, str], float],
    battles_per_pair: int = 32,
    seed: int = 20262350,
) -> np.ndarray:
    """Incrementally evaluate any new pairs in the `K x K` 10v10 Mirror CRN winrate matrix."""
    k = len(members)
    mat = np.full((k, k), 0.5, dtype=np.float64)
    for i in range(k):
        for j in range(i + 1, k):
            mi, mj = members[i], members[j]
            key = (mi.member_id, mj.member_id)
            if key not in cache:
                rep = run_rust_eval_h2h(
                    binary,
                    mi.path,
                    str(mj.path),
                    mode="direct-ar",
                    battles=battles_per_pair,
                    seed=seed + i * 31 + j * 7,
                )
                wr = float(rep["model_a_winrate_pct"]) / 100.0
                cache[key] = wr
                cache[(mj.member_id, mi.member_id)] = 1.0 - wr
            mat[i, j] = cache[key]
            mat[j, i] = 1.0 - cache[key]
    return mat


def run_psro_league(
    sl_model_path: Path,
    rl_model_path: Path,
    mcts_anchor_dir: Optional[Path],
    out_dir: Path,
    generations: int = 3,
    num_envs: int = 20,
    battles_per_pair: int = 32,
    seed: int = 20262323,
    binary_path: Optional[Path] = None,
) -> Dict[str, Any]:
    """Execute full multi-generation PSRO League (Main + MainExploiter + LeagueExploiter)."""
    t0 = time.perf_counter()
    out_dir.mkdir(parents=True, exist_ok=True)
    pool_dir = out_dir / "pool"
    pool_dir.mkdir(parents=True, exist_ok=True)

    binary = resolve_xianarena_binary(binary_path)
    rng = np.random.default_rng(seed)

    cfg, sl_weights, _ = load_xamodel(sl_model_path)
    _, rl_weights, _ = load_xamodel(rl_model_path)

    sl_ref = NumpyCombatModel(cfg)
    sl_ref.load_state_dict(sl_weights)
    ds_anchor = (
        prepare_dataset_bundle(mcts_anchor_dir)
        if (mcts_anchor_dir is not None and mcts_anchor_dir.exists())
        else None
    )

    # Seed Gen-0 league pool with pretrained v1-SL & PPO v2-RL
    p_sl = pool_dir / "v1_sl.xamodel"
    p_rl = pool_dir / "v2_rl_main_g0.xamodel"
    shutil.copy2(sl_model_path, p_sl)
    shutil.copy2(rl_model_path, p_rl)

    members: List[LeagueMember] = [
        LeagueMember("v1_sl", "anchor_sl", 0, p_sl),
        LeagueMember("main_g0", "main", 0, p_rl),
    ]
    payoff_cache: Dict[Tuple[str, str], float] = {}
    mat = update_payoff_matrix(binary, members, payoff_cache, battles_per_pair=battles_per_pair, seed=seed)

    cur_main_idx = 1
    cur_main_weights = {k: v.copy() for k, v in rl_weights.items()}
    gen_summaries: List[Dict[str, Any]] = []
    exploiter_findings: List[Dict[str, Any]] = []

    with tempfile.TemporaryDirectory() as tmp_str:
        tmp_dir = Path(tmp_str)
        cand_main_path = tmp_dir / "cand_main.xamodel"

        with VecBattleEnv(
            num_envs=num_envs,
            opponent="self-play",
            stat_jitter=0.05,
            max_turns=22,
            seed=seed,
            binary_path=binary,
        ) as env:
            for gen in range(1, generations + 1):
                cur_main_member = members[cur_main_idx]
                sigma_before, _ = solve_symmetric_nash_mwu(mat)

                # ----------------------------------------------------------
                # Step A: Train MainExploiter specifically targeting current MainAgent
                # (perturbs away from Main with loose KL + high entropy to uncover genuine counter lines!)
                # ----------------------------------------------------------
                me_init = {
                    k: (v + rng.normal(0.0, 0.012, size=v.shape).astype(np.float32) if v.ndim >= 2 else v.copy())
                    for k, v in cur_main_weights.items()
                }
                me_weights = ppo_train_member_burst(
                    init_weights=me_init,
                    sl_ref_model=sl_ref,
                    cfg=cfg,
                    env=env,
                    opponent_pool=[("neural", cur_main_member.path, 1.0)],
                    ds_anchor=ds_anchor,
                    rng=rng,
                    num_steps=5,
                    horizon=12,
                    lr=1.2e-3,
                    kl_coef=0.012,
                    ent_coef=0.005,
                    temp=0.72,
                    anchor_weight=0.10,
                    seed_offset=gen * 100 + 1,
                )
                me_id = f"main_exp_g{gen}"
                me_path = pool_dir / f"{me_id}.xamodel"
                save_xamodel(me_path, cfg, me_weights, quant="fp32")
                members.append(LeagueMember(me_id, "main_exploiter", gen, me_path))

                # ----------------------------------------------------------
                # Step B: Train LeagueExploiter against full Nash Meta-Mixture of the League!
                # ----------------------------------------------------------
                le_init = {
                    k: (v + rng.normal(0.0, 0.015, size=v.shape).astype(np.float32) if v.ndim >= 2 else v.copy())
                    for k, v in cur_main_weights.items()
                }
                le_pool = [
                    ("neural", members[i].path, float(max(sigma_before[i], 0.05)))
                    for i in range(len(sigma_before))
                ]
                le_weights = ppo_train_member_burst(
                    init_weights=le_init,
                    sl_ref_model=sl_ref,
                    cfg=cfg,
                    env=env,
                    opponent_pool=le_pool,
                    ds_anchor=ds_anchor,
                    rng=rng,
                    num_steps=5,
                    horizon=12,
                    lr=1.1e-3,
                    kl_coef=0.015,
                    ent_coef=0.005,
                    temp=0.72,
                    anchor_weight=0.10,
                    seed_offset=gen * 100 + 2,
                )
                le_id = f"league_exp_g{gen}"
                le_path = pool_dir / f"{le_id}.xamodel"
                save_xamodel(le_path, cfg, le_weights, quant="fp32")
                members.append(LeagueMember(le_id, "league_exploiter", gen, le_path))

                # Evaluate Exploiters against pre-update MainAgent to quantify exposed exploitability!
                mat = update_payoff_matrix(
                    binary, members, payoff_cache, battles_per_pair=battles_per_pair, seed=seed
                )
                pre_main_row = mat[cur_main_idx, :]
                pre_worst_wr = float(np.min(np.delete(pre_main_row, cur_main_idx)))
                pre_exploitability = max(0.5 - pre_worst_wr, 0.0)
                me_idx = len(members) - 2
                le_idx = len(members) - 1
                me_vs_old_main = float(mat[me_idx, cur_main_idx])
                le_vs_old_main = float(mat[le_idx, cur_main_idx])

                # ----------------------------------------------------------
                # Step C: Train MainAgent_gen using PFSP (`f_hard = (1 - p)^2`) over ENTIRE League!
                # Evaluates 2 candidate bursts and selects the one maximizing worst-case floor + mean WR!
                # ----------------------------------------------------------
                pfsp_w = pfsp_sampling_weights(pre_main_row, power=2.0)
                main_pfsp_pool: List[Tuple[str, Optional[Path], float]] = [
                    ("neural", members[i].path, float(pfsp_w[i])) for i in range(len(members))
                ]
                # Also inject 20% pure self-play to keep sharpening mirror dominance
                main_pfsp_pool.append(("self-play", None, 0.25))

                best_cand_weights = cur_main_weights
                best_cand_score = -1e9
                best_cand_row = pre_main_row.copy()

                # Evaluate incumbent + 3 PFSP candidates on the EXACT same CRN seeds used by update_payoff_matrix
                k_new = len(members)
                inc_row = np.zeros(k_new, dtype=np.float64)
                for j, mj in enumerate(members):
                    if j == cur_main_idx:
                        inc_row[j] = 0.5
                    else:
                        r_j = run_rust_eval_h2h(
                            binary,
                            mj.path,
                            str(members[cur_main_idx].path),
                            mode="direct-ar",
                            battles=battles_per_pair,
                            seed=seed + j * 31 + k_new * 7,
                        )
                        inc_row[j] = 1.0 - float(r_j["model_a_winrate_pct"]) / 100.0
                inc_worst = float(np.min(inc_row))
                inc_mean = float(np.mean(inc_row))
                inc_vs_sl = float(inc_row[0])
                inc_sl_bonus = 0.25 if inc_vs_sl >= 0.60 else -0.50
                best_cand_score = 1.8 * inc_worst + 1.0 * inc_mean + inc_sl_bonus
                best_cand_row = inc_row

                for trial in range(3):
                    cand_w = ppo_train_member_burst(
                        init_weights=cur_main_weights,
                        sl_ref_model=sl_ref,
                        cfg=cfg,
                        env=env,
                        opponent_pool=main_pfsp_pool,
                        ds_anchor=ds_anchor,
                        rng=rng,
                        num_steps=4,
                        horizon=12,
                        lr=7.5e-4 * (0.85 ** (gen - 1)),
                        kl_coef=0.055,
                        ent_coef=0.002,
                        temp=0.55 - 0.06 * trial,
                        anchor_weight=0.35,
                        seed_offset=gen * 100 + 10 + trial,
                    )
                    save_xamodel(cand_main_path, cfg, cand_w, quant="fp32")
                    # Score candidate against EVERY league opponent using exact update_payoff_matrix CRN seeds!
                    cand_row = np.zeros(k_new, dtype=np.float64)
                    for j, mj in enumerate(members):
                        r_j = run_rust_eval_h2h(
                            binary,
                            mj.path,
                            str(cand_main_path),
                            mode="direct-ar",
                            battles=battles_per_pair,
                            seed=seed + j * 31 + k_new * 7,
                        )
                        cand_row[j] = 1.0 - float(r_j["model_a_winrate_pct"]) / 100.0
                    c_worst = float(np.min(cand_row))
                    c_mean = float(np.mean(cand_row))
                    c_vs_sl = float(cand_row[0])
                    sl_bonus = 0.25 if c_vs_sl >= 0.60 else -0.50
                    c_score = 1.8 * c_worst + 1.0 * c_mean + sl_bonus
                    if c_score > best_cand_score:
                        best_cand_score = c_score
                        best_cand_weights = cand_w
                        best_cand_row = cand_row

                main_id = f"main_g{gen}"
                main_path = pool_dir / f"{main_id}.xamodel"
                save_xamodel(main_path, cfg, best_cand_weights, quant="fp32")
                # Pre-populate exact payoff_cache from best_cand_row to avoid redundant eval calls!
                for j, mj in enumerate(members):
                    payoff_cache[(mj.member_id, main_id)] = 1.0 - float(best_cand_row[j])
                    payoff_cache[(main_id, mj.member_id)] = float(best_cand_row[j])
                members.append(LeagueMember(main_id, "main", gen, main_path))
                cur_main_idx = len(members) - 1
                cur_main_weights = best_cand_weights

                mat = update_payoff_matrix(
                    binary, members, payoff_cache, battles_per_pair=battles_per_pair, seed=seed
                )
                post_main_row = np.delete(mat[cur_main_idx, :], cur_main_idx)
                post_worst_wr = float(np.min(post_main_row))
                post_mean_wr = float(np.mean(post_main_row))
                post_exploitability = max(0.5 - post_worst_wr, 0.0)
                sigma_after, saddle_gap = solve_symmetric_nash_mwu(mat)

                exploiter_findings.append(
                    {
                        "generation": gen,
                        "main_exploiter_id": me_id,
                        "main_exploiter_wr_vs_prev_main_pct": round(me_vs_old_main * 100.0, 2),
                        "main_after_counter_wr_vs_me_pct": round(float(mat[cur_main_idx, me_idx]) * 100.0, 2),
                        "league_exploiter_id": le_id,
                        "league_exploiter_wr_vs_prev_main_pct": round(le_vs_old_main * 100.0, 2),
                        "main_after_counter_wr_vs_le_pct": round(float(mat[cur_main_idx, le_idx]) * 100.0, 2),
                    }
                )
                gen_rec = {
                    "generation": gen,
                    "league_size": len(members),
                    "pre_update_worst_wr_pct": round(pre_worst_wr * 100.0, 2),
                    "pre_update_exploitability": round(pre_exploitability, 4),
                    "post_update_worst_wr_pct": round(post_worst_wr * 100.0, 2),
                    "post_update_mean_wr_pct": round(post_mean_wr * 100.0, 2),
                    "post_update_exploitability": round(post_exploitability, 4),
                    "main_vs_v1_sl_pct": round(float(mat[cur_main_idx, 0]) * 100.0, 2),
                    "nash_weight_of_new_main": round(float(sigma_after[cur_main_idx]), 4),
                    "nash_saddle_gap": round(saddle_gap, 5),
                }
                gen_summaries.append(gen_rec)
                print(
                    f"[PSRO Gen {gen}/{generations} | pool={len(members)}] "
                    f"Exploiters vs prevMain: ME={me_vs_old_main*100:.1f}% LE={le_vs_old_main*100:.1f}% | "
                    f"Main_g{gen} vs Pool: mean={post_mean_wr*100:.1f}% worst={post_worst_wr*100:.1f}% "
                    f"exploitability={pre_exploitability:.3f}->{post_exploitability:.3f} | vs SL={mat[cur_main_idx, 0]*100:.1f}%"
                )

    # Final full-league Nash Equilibrium, Elo Ladder & Champion Artifact Export
    sigma_final, final_saddle = solve_symmetric_nash_mwu(mat)
    elo_ladder = fit_bradley_terry_elo(mat)

    # Select highest-robustness Main Agent across all generations (min exploitability + highest Elo)
    main_indices = [idx for idx, m in enumerate(members) if m.role == "main"]
    best_main_idx = max(
        main_indices,
        key=lambda idx: (
            1.8 * float(np.min(np.delete(mat[idx, :], idx)))
            + 1.0 * float(np.mean(np.delete(mat[idx, :], idx)))
            + 0.001 * elo_ladder[idx]
        ),
    )
    final_main = members[best_main_idx]
    final_me = [m for m in members if m.role == "main_exploiter"][-1]
    final_le = [m for m in members if m.role == "league_exploiter"][-1]

    _, main_w, _ = load_xamodel(final_main.path)
    p_main_fp32 = save_xamodel(out_dir / "main_agent_fp32.xamodel", cfg, main_w, quant="fp32")
    p_main_fp16 = save_xamodel(out_dir / "main_agent_fp16.xamodel", cfg, main_w, quant="fp16")
    p_main_int8 = save_xamodel(out_dir / "main_agent_int8.xamodel", cfg, main_w, quant="int8")
    p_main_onnx = export_minimal_onnx(out_dir / "main_agent.onnx", cfg, main_w)
    shutil.copy2(final_me.path, out_dir / "main_exploiter_fp32.xamodel")
    shutil.copy2(final_le.path, out_dir / "league_exploiter_fp32.xamodel")

    # External benchmarks for Champion Main Agent
    ext_vs_legacy = run_rust_eval_h2h(binary, p_main_fp32, "legacy", mode="policy-value", battles=64, seed=20262390)
    ext_vs_cal = run_rust_eval_h2h(binary, p_main_fp32, "calibrated", mode="policy-value", battles=64, seed=20262391)
    ext_vs_sl = run_rust_eval_h2h(binary, p_main_fp32, str(sl_model_path), mode="direct-ar", battles=64, seed=20262392)
    ext_puzzles = run_rust_eval_puzzles(binary, p_main_fp32, mode="policy-value", seed=20261515)

    elapsed = time.perf_counter() - t0
    member_table = []
    for idx, m in enumerate(members):
        row_other = np.delete(mat[idx, :], idx)
        member_table.append(
            {
                "member_id": m.member_id,
                "role": m.role,
                "generation": m.generation,
                "elo": elo_ladder[idx],
                "nash_weight": round(float(sigma_final[idx]), 4),
                "mean_league_wr_pct": round(float(np.mean(row_other)) * 100.0, 2),
                "worst_league_wr_pct": round(float(np.min(row_other)) * 100.0, 2),
                "exploitability": round(max(0.5 - float(np.min(row_other)), 0.0), 4),
            }
        )

    payoff_doc = {
        "members": [m.member_id for m in members],
        "winrate_matrix": np.round(mat, 4).tolist(),
        "nash_weights": [round(float(x), 4) for x in sigma_final],
        "nash_saddle_gap": round(final_saddle, 5),
        "elo_ladder": elo_ladder,
    }
    (out_dir / "league_payoff_matrix.json").write_text(
        json.dumps(payoff_doc, indent=2, ensure_ascii=False), encoding="utf-8"
    )

    report = {
        "league_tag": "xianarena_psro_league_v1",
        "generations": generations,
        "league_size": len(members),
        "battles_per_pair": battles_per_pair,
        "elapsed_sec": round(elapsed, 2),
        "champion_main_id": final_main.member_id,
        "artifacts": {
            "main_fp32": str(p_main_fp32),
            "main_fp16": str(p_main_fp16),
            "main_int8": str(p_main_int8),
            "main_onnx": str(p_main_onnx),
            "main_exploiter_fp32": str(out_dir / "main_exploiter_fp32.xamodel"),
            "league_exploiter_fp32": str(out_dir / "league_exploiter_fp32.xamodel"),
        },
        "generation_progression": gen_summaries,
        "exploiter_counter_findings": exploiter_findings,
        "member_standings": member_table,
        "external_benchmarks": {
            "vs_v1_sl_direct_ar": ext_vs_sl,
            "vs_legacy_policy_value": ext_vs_legacy,
            "vs_calibrated_policy_value": ext_vs_cal,
            "puzzles_60": {
                "top1_hit_rate_pct": ext_puzzles["top1_hit_rate_pct"],
                "mean_q_loss": ext_puzzles["mean_q_loss"],
                "avg_latency_ms": ext_puzzles["avg_latency_ms"],
            },
        },
    }
    (out_dir / "psro_report.json").write_text(
        json.dumps(report, indent=2, ensure_ascii=False), encoding="utf-8"
    )
    (out_dir / "psro_report.md").write_text(_render_markdown(report), encoding="utf-8")
    return report


def _render_markdown(rep: Dict[str, Any]) -> str:
    ext = rep["external_benchmarks"]
    lines = [
        f"# XianArena PSRO 联盟博弈训练报告 (`{rep['league_tag']}`)",
        "",
        f"- **联盟代数**: `{rep['generations']}` 代闭环 | **联盟总成员**: `{rep['league_size']}` 个模型（Main + MainExploiter + LeagueExploiter + 历史锚点）| **总耗时**: `{rep['elapsed_sec']:.1f}s`",
        f"- **冠军主力模型**: `{rep['champion_main_id']}` -> `main_agent_fp32.xamodel`",
        f"- **冠军主力外部基线实测（64 局镜像 CRN）**: vs `v1-SL` **`{ext['vs_v1_sl_direct_ar']['model_a_winrate_pct']:.2f}%`** (`{ext['vs_v1_sl_direct_ar']['elo_delta']:+.1f}` Elo) | vs `Legacy` **`{ext['vs_legacy_policy_value']['model_a_winrate_pct']:.2f}%`** | vs `Calibrated` **`{ext['vs_calibrated_policy_value']['model_a_winrate_pct']:.2f}%`** | 60 题残局 Top-1 **`{ext['puzzles_60']['top1_hit_rate_pct']:.2f}%`** / Q-loss **`{ext['puzzles_60']['mean_q_loss']:.4f}`**",
        "",
        "## 一、三代 PSRO 闭环可利用度（Exploitability）演进",
        "",
        "| 代数 | 联盟规模 | 更新前最差胜率 / 可利用度 | 更新后最差胜率 / 可利用度 | 全联盟均值胜率 | vs `v1-SL` | 新 Main Nash 权重 |",
        "| :---: | :---: | :---: | :---: | :---: | :---: | :---: |",
    ]
    for g in rep["generation_progression"]:
        lines.append(
            f"| Gen {g['generation']} | {g['league_size']} | {g['pre_update_worst_wr_pct']:.1f}% / `{g['pre_update_exploitability']:.3f}` | "
            f"**{g['post_update_worst_wr_pct']:.1f}%** / **`{g['post_update_exploitability']:.3f}`** | **{g['post_update_mean_wr_pct']:.1f}%** | "
            f"**{g['main_vs_v1_sl_pct']:.1f}%** | `{g['nash_weight_of_new_main']:.3f}` |"
        )

    lines.extend(
        [
            "",
            "## 二、Exploiter 漏洞挖掘与 Main Agent 反制修复闭环",
            "",
            "| 代数 | MainExploiter vs 旧 Main | 新 Main 反制胜率 | LeagueExploiter vs 旧 Main | 新 Main 反制胜率 |",
            "| :---: | :---: | :---: | :---: | :---: |",
        ]
    )
    for ef in rep["exploiter_counter_findings"]:
        lines.append(
            f"| Gen {ef['generation']} | `{ef['main_exploiter_id']}`: {ef['main_exploiter_wr_vs_prev_main_pct']:.1f}% | "
            f"**{ef['main_after_counter_wr_vs_me_pct']:.1f}%** | `{ef['league_exploiter_id']}`: {ef['league_exploiter_wr_vs_prev_main_pct']:.1f}% | "
            f"**{ef['main_after_counter_wr_vs_le_pct']:.1f}%** |"
        )

    lines.extend(
        [
            "",
            "## 三、全联盟天梯排名（Bradley-Terry Elo & MWU Nash 混合均衡）",
            "",
            "| 成员 ID | 角色 | 代数 | Elo | Nash 权重 | 联盟均值胜率 | 最差对阵胜率 | 可利用度 |",
            "| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: |",
        ]
    )
    for m in sorted(rep["member_standings"], key=lambda x: -x["elo"]):
        lines.append(
            f"| `{m['member_id']}` | {m['role']} | G{m['generation']} | **{m['elo']:.1f}** | `{m['nash_weight']:.3f}` | "
            f"{m['mean_league_wr_pct']:.1f}% | {m['worst_league_wr_pct']:.1f}% | `{m['exploitability']:.3f}` |"
        )
    lines.append("")
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description="XianArena 3-Generation PSRO League Trainer")
    parser.add_argument(
        "--sl-model", type=Path, default=REPO_ROOT / "data/models/pretrained_v1/model_fp32.xamodel"
    )
    parser.add_argument(
        "--rl-model", type=Path, default=REPO_ROOT / "data/models/rl_ppo_v1/model_fp32.xamodel"
    )
    parser.add_argument(
        "--mcts-anchor", type=Path, default=REPO_ROOT / "data/tensors/teacher_mcts_512_v1"
    )
    parser.add_argument("--out", type=Path, default=REPO_ROOT / "data/models/league_psro_v1")
    parser.add_argument("--generations", type=int, default=3)
    parser.add_argument("--num-envs", type=int, default=20)
    parser.add_argument("--battles-per-pair", type=int, default=32)
    parser.add_argument("--seed", type=int, default=20262323)
    args = parser.parse_args()

    rep = run_psro_league(
        sl_model_path=args.sl_model,
        rl_model_path=args.rl_model,
        mcts_anchor_dir=args.mcts_anchor,
        out_dir=args.out,
        generations=args.generations,
        num_envs=args.num_envs,
        battles_per_pair=args.battles_per_pair,
        seed=args.seed,
    )
    ext = rep["external_benchmarks"]
    champ = [m for m in rep["member_standings"] if m["member_id"] == rep["champion_main_id"]][0]
    print(
        f"\n[DONE PSRO League ({rep['league_size']} agents)] Champion={champ['member_id']} "
        f"Elo={champ['elo']:.1f} meanWR={champ['mean_league_wr_pct']:.1f}% worstWR={champ['worst_league_wr_pct']:.1f}% "
        f"exploitability={champ['exploitability']:.3f} | vs SL={ext['vs_v1_sl_direct_ar']['model_a_winrate_pct']:.1f}% | "
        f"60-PZ Top1={ext['puzzles_60']['top1_hit_rate_pct']:.1f}% Qloss={ext['puzzles_60']['mean_q_loss']:.4f}"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
