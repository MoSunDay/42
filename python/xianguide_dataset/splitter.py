"""Deterministic leak-free player-level dataset splitting and source-kind ratio sampling.

Matches Rust `xianguide::telemetry::assign_split_bucket` byte-for-byte via SHA-256.
Zero classes: all functions are pure and non-mutating.
"""

from __future__ import annotations

import hashlib
import random
from collections import defaultdict
from typing import Any, Iterable

SPLIT_NAMES: tuple[str, str, str] = ("train", "val", "test")
KNOWN_SOURCE_KINDS: tuple[str, ...] = (
    "human_organic",
    "human_veteran_replay",
    "agent_fleet_persona",
    "oracle_synthetic",
)


def assign_split_bucket(anon_player_id: str) -> str:
    """Deterministically assign anon_player_id -> train(80%) / val(10%) / test(10%).

    Exact parity with Rust `xianguide::telemetry::assign_split_bucket`:
      digest = Sha256(anon_id.as_bytes())
      bucket_num = u16::from_le_bytes([digest[0], digest[1]]) % 100
    """
    digest = hashlib.sha256(anon_player_id.encode("utf-8")).digest()
    bucket_num = int.from_bytes(digest[0:2], byteorder="little", signed=False) % 100
    if bucket_num < 80:
        return "train"
    if bucket_num < 90:
        return "val"
    return "test"


def split_records_by_player(
    records: Iterable[dict[str, Any]],
) -> dict[str, list[dict[str, Any]]]:
    """Partition records strictly by anon_player_id consistent hash into train/val/test."""
    splits: dict[str, list[dict[str, Any]]] = {"train": [], "val": [], "test": []}
    for rec in records:
        pid = str(rec.get("anon_player_id", ""))
        if not pid:
            raise ValueError("Cannot split record missing anon_player_id")
        bucket = assign_split_bucket(pid)
        enriched = dict(rec)
        enriched["split_bucket"] = bucket
        splits[bucket].append(enriched)
    return splits


def verify_zero_player_leakage(
    splits: dict[str, list[dict[str, Any]]],
) -> dict[str, Any]:
    """Verify strict disjointness of anon_player_id sets across train, val, and test."""
    player_sets: dict[str, set[str]] = {
        name: {str(r.get("anon_player_id", "")) for r in splits.get(name, [])}
        for name in SPLIT_NAMES
    }
    overlaps = {
        "train_val": sorted(player_sets["train"] & player_sets["val"]),
        "train_test": sorted(player_sets["train"] & player_sets["test"]),
        "val_test": sorted(player_sets["val"] & player_sets["test"]),
    }
    leakage_free = all(len(v) == 0 for v in overlaps.values())
    return {
        "leakage_free": leakage_free,
        "unique_players": {name: len(player_sets[name]) for name in SPLIT_NAMES},
        "record_counts": {name: len(splits.get(name, [])) for name in SPLIT_NAMES},
        "overlaps": overlaps,
    }


def verify_cross_modality_alignment(
    macro_splits: dict[str, list[dict[str, Any]]],
    combat_splits: dict[str, list[dict[str, Any]]],
) -> dict[str, Any]:
    """Verify every player present in both macro and combat modalities occupies the same split."""
    macro_map: dict[str, str] = {}
    for split_name in SPLIT_NAMES:
        for rec in macro_splits.get(split_name, []):
            macro_map[str(rec["anon_player_id"])] = split_name

    mismatches: list[dict[str, str]] = []
    shared_players = 0
    seen_shared: set[str] = set()
    for split_name in SPLIT_NAMES:
        for rec in combat_splits.get(split_name, []):
            pid = str(rec["anon_player_id"])
            if pid in macro_map:
                if pid not in seen_shared:
                    seen_shared.add(pid)
                    shared_players += 1
                if macro_map[pid] != split_name:
                    mismatches.append(
                        {
                            "anon_player_id": pid,
                            "macro_split": macro_map[pid],
                            "combat_split": split_name,
                        }
                    )
    return {
        "aligned": len(mismatches) == 0,
        "shared_players": shared_players,
        "mismatches": mismatches,
    }


def bucket_by_source_kind(
    records: Iterable[dict[str, Any]],
) -> dict[str, list[dict[str, Any]]]:
    """Group records deterministically by source_kind provenance tag."""
    buckets: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for rec in records:
        kind = str(rec.get("source_kind", "unknown"))
        buckets[kind].append(dict(rec))
    return dict(sorted(buckets.items()))


def sample_by_source_ratio(
    records: Iterable[dict[str, Any]],
    ratios: dict[str, float],
    *,
    target_size: int | None = None,
    seed: int = 42,
) -> list[dict[str, Any]]:
    """Deterministically sample records matching desired source_kind mix weights.

    Only positive-weight present buckets are sampled (without replacement, capped by bucket size).
    """
    buckets = bucket_by_source_kind(records)
    active = {k: float(w) for k, w in ratios.items() if float(w) > 0.0 and buckets.get(k)}
    if not active:
        return []

    total_w = sum(active.values())
    norm_weights = {k: w / total_w for k, w in active.items()}
    if target_size is None:
        # Largest feasible total preserving exact requested ratios without oversampling
        target_size = int(
            min(len(buckets[k]) / norm_weights[k] for k in norm_weights)
        )
    if target_size <= 0:
        return []

    rng = random.Random(seed)
    sampled: list[dict[str, Any]] = []
    for kind in sorted(norm_weights.keys()):
        pool = list(buckets[kind])
        want = min(len(pool), max(1, round(target_size * norm_weights[kind])))
        rng.shuffle(pool)
        sampled.extend(pool[:want])

    sampled.sort(
        key=lambda r: (
            str(r.get("anon_player_id", "")),
            int(r.get("timestamp_ms", 0)),
            str(r.get("guide_step_id", r.get("drill_id", ""))),
        )
    )
    return sampled
