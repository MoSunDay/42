#!/usr/bin/env python3
"""High-Throughput Rust↔Python Vectorized 10v10 Self-Play Environment Client (`XAVEC001`).

Connects to `xianarena vec-env-server` over a binary framed stdio channel, reading raw
contiguous little-endian tensor payloads directly into preallocated buffers via zero-copy
`np.frombuffer` views — delivering thousands of parallel 10v10 unit decision steps per second
with zero rule divergence from `crates/game-core::BattleEngine`.
"""

from __future__ import annotations

import argparse
import json
import os
import resource
import struct
import subprocess
import sys
import time
from pathlib import Path
from typing import Any, Dict, Optional

import numpy as np

REPO_ROOT = Path(__file__).resolve().parents[2]

VEC_ENV_MAGIC = b"XAVEC001"
VEC_FRAME_MAGIC = 0x58415643

OP_RESET = 0x01
OP_STEP = 0x02
OP_SET_OPPONENT = 0x03
OP_SET_DOMAIN_RAND = 0x04
OP_CLOSE = 0xFF

OPPONENT_CODE = {
    "legacy": 0,
    "calibrated": 1,
    "grandmaster": 2,
    "random": 3,
    "self-play": 4,
    "both-sides": 4,
    "neural": 5,
}


def resolve_xianarena_binary(explicit: Optional[Path] = None) -> Path:
    if explicit is not None and explicit.exists():
        return explicit
    for cand in (
        REPO_ROOT / "target" / "release" / "xianarena",
        REPO_ROOT / "target" / "debug" / "xianarena",
    ):
        if cand.exists():
            return cand
    raise FileNotFoundError(
        "xianarena binary not found in target/release/xianarena or target/debug/xianarena"
    )


class VecBattleEnv:
    """Gym-style vectorized 10v10 battle environment backed by Rayon-parallel Rust `BattleEngine`."""

    def __init__(
        self,
        num_envs: int = 32,
        opponent: str = "calibrated",
        opponent_model: Optional[Path | str] = None,
        stat_jitter: float = 0.05,
        max_turns: int = 24,
        seed: int = 20262121,
        binary_path: Optional[Path] = None,
    ) -> None:
        self.binary = resolve_xianarena_binary(binary_path)
        cmd = [
            str(self.binary),
            "vec-env-server",
            "--num-envs",
            str(num_envs),
            "--opponent",
            opponent,
            "--stat-jitter",
            str(stat_jitter),
            "--max-turns",
            str(max_turns),
            "--seed",
            str(seed),
        ]
        if opponent_model is not None:
            cmd.extend(["--opponent-model", str(opponent_model)])

        self.proc = subprocess.Popen(
            cmd,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            bufsize=0,
        )
        assert self.proc.stdin is not None and self.proc.stdout is not None
        self._in = self.proc.stdin
        self._out = self.proc.stdout

        # Handshake
        magic = self._read_exact(8)
        if magic != VEC_ENV_MAGIC:
            err = self.proc.stderr.read().decode("utf-8", errors="replace") if self.proc.stderr else ""
            raise RuntimeError(f"Bad XAVEC001 handshake magic={magic!r}; stderr={err}")

        meta_len = struct.unpack("<I", self._read_exact(4))[0]
        self.meta: Dict[str, Any] = json.loads(self._read_exact(meta_len).decode("utf-8"))
        self.num_envs: int = int(self.meta["num_envs"])
        self.batch_slots: int = int(self.meta["batch_slots"])
        self.both_sides: bool = bool(self.meta["both_sides"])
        self.catalog_size: int = int(self.meta["catalog_size"])
        self.semantic_dim: int = int(self.meta["semantic_dim"])
        self.global_dim: int = int(self.meta["global_dim"])
        self.num_entities: int = int(self.meta["num_entities"])
        self.entity_dim: int = int(self.meta["entity_dim"])
        self.num_bench: int = int(self.meta["num_bench"])
        self.bench_dim: int = int(self.meta["bench_dim"])

        cat_bytes = self._read_exact(self.catalog_size * self.semantic_dim * 4)
        self.semantic_catalog: np.ndarray = (
            np.frombuffer(cat_bytes, dtype="<f4")
            .reshape(self.catalog_size, self.semantic_dim)
            .copy()
        )
        self._closed = False
        self._compute_frame_layout()

    def _compute_frame_layout(self) -> None:
        b = self.batch_slots
        c = self.catalog_size
        self._sections = [
            ("global_ctx", "<f4", (b, self.global_dim), b * self.global_dim * 4),
            (
                "partial_entities",
                "<f4",
                (b, self.num_entities, self.entity_dim),
                b * self.num_entities * self.entity_dim * 4,
            ),
            (
                "omniscient_entities",
                "<f4",
                (b, self.num_entities, self.entity_dim),
                b * self.num_entities * self.entity_dim * 4,
            ),
            (
                "bench_pets",
                "<f4",
                (b, self.num_bench, self.bench_dim),
                b * self.num_bench * self.bench_dim * 4,
            ),
            ("legal_catalog_mask", np.uint8, (b, 10, c), b * 10 * c),
            ("legal_target_mask", np.uint8, (b, 10, self.num_entities), b * 10 * self.num_entities),
            ("rewards", "<f4", (b,), b * 4),
            ("dones", np.uint8, (b,), b),
            ("outcomes", np.int8, (b,), b),
            ("turns", "<u2", (b,), b * 2),
            ("episode_ids", "<u4", (b,), b * 4),
        ]
        self._payload_bytes = sum(sec[3] for sec in self._sections)
        # Single reusable receive buffer -> zero per-step allocation churn!
        self._rx_buf = bytearray(self._payload_bytes)
        self._rx_mv = memoryview(self._rx_buf)

    def _read_exact(self, n: int) -> bytes:
        buf = bytearray(n)
        mv = memoryview(buf)
        got = 0
        while got < n:
            chunk = self._out.readinto(mv[got:])
            if not chunk:
                err = (
                    self.proc.stderr.read().decode("utf-8", errors="replace")
                    if self.proc.stderr
                    else ""
                )
                raise EOFError(f"XAVEC001 pipe closed early ({got}/{n} bytes); stderr={err}")
            got += chunk
        return bytes(buf)

    def _read_frame(self) -> Dict[str, Any]:
        hdr = self._read_exact(16)
        magic, step_seq, batch_slots, illegal_repairs = struct.unpack("<IIII", hdr)
        if magic != VEC_FRAME_MAGIC:
            raise RuntimeError(f"Corrupt XAVEC001 frame magic: {magic:#x}")
        if batch_slots != self.batch_slots:
            self.batch_slots = batch_slots
            self._compute_frame_layout()

        got = 0
        while got < self._payload_bytes:
            n = self._out.readinto(self._rx_mv[got:])
            if not n:
                raise EOFError("XAVEC001 frame payload truncated")
            got += n

        out: Dict[str, Any] = {
            "step_seq": step_seq,
            "batch_slots": batch_slots,
            "illegal_repairs": illegal_repairs,
            "semantic_catalog": self.semantic_catalog,
        }
        offset = 0
        for name, dtype, shape, nbytes in self._sections:
            # Zero-copy view into reusable buffer (caller copies only if buffering trajectories)
            out[name] = np.frombuffer(self._rx_mv[offset : offset + nbytes], dtype=dtype).reshape(
                shape
            )
            offset += nbytes
        return out

    def reset(self, seed: int = 20262121) -> Dict[str, Any]:
        self._in.write(struct.pack("<BQ", OP_RESET, int(seed) & 0xFFFFFFFFFFFFFFFF))
        self._in.flush()
        return self._read_frame()

    def step(self, actions: np.ndarray) -> Dict[str, Any]:
        """Advance all N parallel 10v10 environments by 1 turn.

        `actions`: int32 array of shape `[batch_slots, 10, 2]` where `[..., 0]` is `catalog_idx`
        and `[..., 1]` is `target_entity_idx`.
        """
        arr = np.ascontiguousarray(actions, dtype="<i4")
        expected = (self.batch_slots, 10, 2)
        if arr.shape != expected:
            raise ValueError(f"actions shape mismatch: got {arr.shape}, expected {expected}")
        self._in.write(bytes([OP_STEP]))
        self._in.write(arr.tobytes())
        self._in.flush()
        return self._read_frame()

    def set_opponent(self, opponent: str, model_path: Optional[Path | str] = None) -> None:
        code = OPPONENT_CODE[opponent]
        pbytes = str(model_path).encode("utf-8") if model_path is not None else b""
        self._in.write(struct.pack("<BBI", OP_SET_OPPONENT, code, len(pbytes)))
        if pbytes:
            self._in.write(pbytes)
        self._in.flush()
        ack = self._read_exact(1)
        if ack != b"\x01":
            raise RuntimeError(f"set_opponent({opponent}, {model_path}) rejected by server")
        self.both_sides = opponent in ("self-play", "both-sides")
        self.batch_slots = self.num_envs * (2 if self.both_sides else 1)
        self._compute_frame_layout()

    def set_domain_rand(
        self,
        stat_jitter_pct: float = 0.05,
        shaped_reward_weight: float = 0.15,
        max_turns: int = 24,
        randomize_comps: bool = True,
        randomize_tiers: bool = True,
        include_low_tiers: bool = False,
    ) -> None:
        flags = (
            (1 if randomize_comps else 0)
            | (2 if randomize_tiers else 0)
            | (4 if include_low_tiers else 0)
        )
        self._in.write(
            struct.pack(
                "<BffHBB",
                OP_SET_DOMAIN_RAND,
                float(stat_jitter_pct),
                float(shaped_reward_weight),
                int(max_turns),
                flags,
                0,
            )
        )
        self._in.flush()
        ack = self._read_exact(1)
        if ack != b"\x01":
            raise RuntimeError("set_domain_rand rejected by server")

    def close(self) -> None:
        if self._closed:
            return
        self._closed = True
        try:
            self._in.write(bytes([OP_CLOSE]))
            self._in.flush()
            self._in.close()
        except Exception:
            pass
        try:
            self.proc.wait(timeout=5.0)
        except Exception:
            self.proc.kill()

    def __enter__(self) -> "VecBattleEnv":
        return self

    def __exit__(self, *args: object) -> None:
        self.close()


def sample_fast_legal_actions(
    legal_cat: np.ndarray, legal_tgt: np.ndarray, rng: np.random.Generator
) -> np.ndarray:
    """Vectorized legal action sampler for benchmarking & baseline exploration."""
    b = legal_cat.shape[0]
    actions = np.zeros((b, 10, 2), dtype="<i4")
    # Pick legal catalog & target index via masked Gumbel-max (vectorized, zero Python loops!)
    cat_noise = rng.random(legal_cat.shape, dtype=np.float32) * legal_cat.astype(np.float32)
    tgt_noise = rng.random(legal_tgt.shape, dtype=np.float32) * legal_tgt.astype(np.float32)
    actions[:, :, 0] = np.argmax(cat_noise, axis=-1).astype("<i4")
    actions[:, :, 1] = np.argmax(tgt_noise, axis=-1).astype("<i4")
    return actions


def benchmark_vec_env(
    num_envs: int = 64,
    steps: int = 200,
    opponent: str = "self-play",
    binary_path: Optional[Path] = None,
) -> Dict[str, Any]:
    """Measure end-to-end Rust↔Python throughput (env-turns/s & unit-steps/s) and memory stability."""
    rng = np.random.default_rng(202621)
    rss_start_kb = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss

    with VecBattleEnv(
        num_envs=num_envs,
        opponent=opponent,
        stat_jitter=0.05,
        max_turns=24,
        seed=20262121,
        binary_path=binary_path,
    ) as env:
        obs = env.reset(20262121)
        total_episodes = 0
        total_repairs = 0

        # Warmup 5 steps
        for _ in range(5):
            acts = sample_fast_legal_actions(obs["legal_catalog_mask"], obs["legal_target_mask"], rng)
            obs = env.step(acts)

        t0 = time.perf_counter()
        for _ in range(steps):
            acts = sample_fast_legal_actions(obs["legal_catalog_mask"], obs["legal_target_mask"], rng)
            obs = env.step(acts)
            total_episodes += int(np.sum(obs["dones"]))
            total_repairs += int(obs["illegal_repairs"])
        elapsed = time.perf_counter() - t0

        rss_end_kb = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
        total_team_turns = steps * env.batch_slots
        total_unit_steps = total_team_turns * 10
        return {
            "num_envs": num_envs,
            "batch_slots": env.batch_slots,
            "opponent": opponent,
            "steps": steps,
            "elapsed_sec": round(elapsed, 3),
            "team_turns_per_sec": round(total_team_turns / max(elapsed, 1e-6), 1),
            "unit_decision_steps_per_sec": round(total_unit_steps / max(elapsed, 1e-6), 1),
            "episodes_completed": total_episodes,
            "illegal_repairs": total_repairs,
            "rss_delta_mb": round((rss_end_kb - rss_start_kb) / 1024.0, 2),
        }


def main() -> int:
    parser = argparse.ArgumentParser(description="Benchmark Rust↔Python XAVEC001 VecBattleEnv bridge")
    parser.add_argument("--num-envs", type=int, default=64)
    parser.add_argument("--steps", type=int, default=200)
    parser.add_argument("--opponent", type=str, default="self-play")
    parser.add_argument("--binary", type=Path, default=None)
    args = parser.parse_args()
    res = benchmark_vec_env(args.num_envs, args.steps, args.opponent, args.binary)
    print(json.dumps(res, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
