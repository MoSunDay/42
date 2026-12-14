"""Multi-format dataset exporter (JSONL, optional Parquet, XianArena v1 NPZ tensors,
DynaReason Rule-KB & SFT shards), versioned manifest, and Markdown health report generator.

Zero classes: pure functional pipeline over dicts and paths.
"""

from __future__ import annotations

import hashlib
import importlib.util
import json
from collections import Counter
from pathlib import Path
from typing import Any, Iterable

import numpy as np

from .cleaner import (
    clean_combat_pairs,
    clean_macro_trajectories,
    scan_records_for_pii,
)
from .splitter import (
    SPLIT_NAMES,
    bucket_by_source_kind,
    sample_by_source_ratio,
    split_records_by_player,
    verify_cross_modality_alignment,
    verify_zero_player_leakage,
)

CHAPTER_ORDER: tuple[str, ...] = (
    "ch1",
    "ch2",
    "ch3",
    "ch4",
    "ch5",
    "ch6",
    "ch7",
    "ch8",
)


def sha256_file(path: Path) -> str:
    """Compute deterministic lowercase hex SHA-256 digest of a file on disk."""
    hasher = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(65536), b""):
            hasher.update(chunk)
    return hasher.hexdigest()


def write_jsonl(path: Path, records: Iterable[dict[str, Any]]) -> dict[str, Any]:
    """Write records to deterministic UTF-8 JSONL and return shard metadata."""
    path.parent.mkdir(parents=True, exist_ok=True)
    count = 0
    with path.open("w", encoding="utf-8") as fh:
        for rec in records:
            fh.write(json.dumps(rec, ensure_ascii=False, sort_keys=True))
            fh.write("\n")
            count += 1
    return {"path": str(path), "count": count, "sha256": sha256_file(path)}


def export_parquet_or_fallback(
    out_dir: Path,
    stem: str,
    records: list[dict[str, Any]],
) -> dict[str, Any]:
    """Write Parquet if pyarrow is installed, else gracefully fall back to JSONL."""
    out_dir.mkdir(parents=True, exist_ok=True)
    if importlib.util.find_spec("pyarrow") is not None and records:
        import pyarrow as pa
        import pyarrow.parquet as pq

        pq_path = out_dir / f"{stem}.parquet"
        flat = [
            {
                k: json.dumps(v, ensure_ascii=False, sort_keys=True)
                if isinstance(v, (dict, list))
                else v
                for k, v in rec.items()
            }
            for rec in records
        ]
        table = pa.Table.from_pylist(flat)
        pq.write_table(table, pq_path)
        return {
            "format": "parquet",
            "path": str(pq_path),
            "count": len(records),
            "sha256": sha256_file(pq_path),
        }

    jsonl_path = out_dir / f"{stem}.jsonl"
    meta = write_jsonl(jsonl_path, records)
    meta["format"] = "jsonl_fallback_no_pyarrow"
    return meta


def export_xianarena_combat_npz(
    out_path: Path,
    combat_records: list[dict[str, Any]],
) -> dict[str, Any]:
    """Pack XianArena TOKENIZER_SCHEMA_VERSION=1 float32 tensors & labels into compressed .npz."""
    out_path.parent.mkdir(parents=True, exist_ok=True)
    n = len(combat_records)
    global_ctx = np.zeros((n, 16), dtype=np.float32)
    entities = np.zeros((n, 20, 64), dtype=np.float32)
    bench_pets = np.zeros((n, 10, 16), dtype=np.float32)
    oracle_value_v = np.zeros((n,), dtype=np.float32)
    regret_delta = np.zeros((n,), dtype=np.float32)
    is_blunder = np.zeros((n,), dtype=np.uint8)

    for i, rec in enumerate(combat_records):
        obs = rec.get("obs_tensors", {})
        g = obs.get("global_ctx")
        if isinstance(g, list) and len(g) == 16:
            global_ctx[i] = np.asarray(g, dtype=np.float32)
        e = obs.get("entities")
        if isinstance(e, list) and len(e) == 20 * 64:
            entities[i] = np.asarray(e, dtype=np.float32).reshape(20, 64)
        b = obs.get("bench_pets")
        if isinstance(b, list) and len(b) == 10 * 16:
            bench_pets[i] = np.asarray(b, dtype=np.float32).reshape(10, 16)
        oracle_value_v[i] = float(rec.get("oracle_value_v", 0.0))
        regret_delta[i] = float(rec.get("regret_delta_v_pct", 0.0))
        is_blunder[i] = 1 if str(rec.get("decision_grade", "")).lower() == "blunder" else 0

    np.savez_compressed(
        out_path,
        tokenizer_schema_version=np.asarray([1], dtype=np.int32),
        global_ctx=global_ctx,
        entities=entities,
        bench_pets=bench_pets,
        oracle_value_v=oracle_value_v,
        regret_delta_v_pct=regret_delta,
        is_blunder=is_blunder,
    )
    return {
        "format": "npz_xianarena_v1",
        "path": str(out_path),
        "count": n,
        "shapes": {
            "global_ctx": list(global_ctx.shape),
            "entities": list(entities.shape),
            "bench_pets": list(bench_pets.shape),
        },
        "sha256": sha256_file(out_path),
    }


def _step_chapter_prefix(step_id: str) -> str:
    prefix = step_id.split("_", 1)[0].lower()
    return prefix if prefix in CHAPTER_ORDER else "other"


def compute_health_metrics(
    macro_records: list[dict[str, Any]],
    combat_records: list[dict[str, Any]],
    rule_kb_records: list[dict[str, Any]],
    sft_records: list[dict[str, Any]],
) -> dict[str, Any]:
    """Compute chapter funnel, quiz accuracy, combat blunder distribution, and fingerprint set."""
    chapter_players: dict[str, set[str]] = {c: set() for c in CHAPTER_ORDER}
    quiz_total = 0
    quiz_passed = 0
    fingerprints: set[str] = set()

    for rec in macro_records:
        fp = str(rec.get("game_data_sha256", ""))
        if fp:
            fingerprints.add(fp)
        ch = _step_chapter_prefix(str(rec.get("guide_step_id", "")))
        if ch in chapter_players:
            chapter_players[ch].add(str(rec.get("anon_player_id", "")))
        chosen = rec.get("chosen_action", {})
        if isinstance(chosen, dict) and "quiz_passed" in chosen:
            quiz_total += 1
            if bool(chosen["quiz_passed"]):
                quiz_passed += 1

    grade_counts: Counter[str] = Counter()
    regrets: list[float] = []
    for rec in combat_records:
        fp = str(rec.get("game_data_sha256", ""))
        if fp:
            fingerprints.add(fp)
        grade_counts[str(rec.get("decision_grade", "unknown")).lower()] += 1
        regrets.append(float(rec.get("regret_delta_v_pct", 0.0)))

    for rec in list(rule_kb_records) + list(sft_records):
        fp = str(rec.get("game_data_sha256", ""))
        if fp:
            fingerprints.add(fp)

    ch1_base = max(1, len(chapter_players["ch1"]))
    funnel = {
        ch: {
            "unique_players": len(chapter_players[ch]),
            "retention_vs_ch1_pct": round(100.0 * len(chapter_players[ch]) / ch1_base, 2)
            if chapter_players["ch1"]
            else 0.0,
        }
        for ch in CHAPTER_ORDER
    }

    blunder_rate = (
        round(100.0 * grade_counts.get("blunder", 0) / len(combat_records), 2)
        if combat_records
        else 0.0
    )
    mean_regret = round(float(np.mean(regrets)), 3) if regrets else 0.0

    return {
        "game_data_sha256_values": sorted(fingerprints),
        "single_game_data_version": len(fingerprints) <= 1,
        "chapter_funnel": funnel,
        "quiz_metrics": {
            "total_submissions": quiz_total,
            "passed": quiz_passed,
            "accuracy_pct": round(100.0 * quiz_passed / quiz_total, 2) if quiz_total else None,
        },
        "combat_grade_distribution": dict(sorted(grade_counts.items())),
        "combat_blunder_rate_pct": blunder_rate,
        "combat_mean_regret_delta_v_pct": mean_regret,
        "macro_source_distribution": {
            k: len(v) for k, v in bucket_by_source_kind(macro_records).items()
        },
        "combat_source_distribution": {
            k: len(v) for k, v in bucket_by_source_kind(combat_records).items()
        },
        "knowledge_counts": {
            "dynareason_rule_kb": len(rule_kb_records),
            "cot_cli_sft": len(sft_records),
        },
    }


def render_health_report_markdown(manifest: dict[str, Any]) -> str:
    """Render a deterministic Markdown health report summarizing quality & funnel telemetry."""
    health = manifest["health_metrics"]
    lines = [
        f"# XianGuide AI Dataset Health Report ({manifest['dataset_version']})",
        "",
        f"- **GameData SHA-256**: `{', '.join(health['game_data_sha256_values']) or 'N/A'}`",
        f"- **PII Redline Verdict**: `{'CLEAN (0 violations)' if manifest['pii_verified_clean'] else 'FAILED'}`",
        f"- **Zero-Leakage Player Split**: `macro={manifest['leakage_checks']['macro']['leakage_free']}`, "
        f"`combat={manifest['leakage_checks']['combat']['leakage_free']}`, "
        f"`cross_modality_aligned={manifest['leakage_checks']['cross_modality']['aligned']}`",
        "",
        "## Chapter Conversion Funnel",
        "",
        "| Chapter | Unique Players | Retention vs Ch1 (%) |",
        "| --- | ---: | ---: |",
    ]
    for ch in CHAPTER_ORDER:
        row = health["chapter_funnel"][ch]
        lines.append(f"| `{ch}` | {row['unique_players']} | {row['retention_vs_ch1_pct']:.2f}% |")

    lines.extend(
        [
            "",
            "## Combat Coach & Blunder Distribution",
            "",
            f"- **Blunder Rate**: {health['combat_blunder_rate_pct']:.2f}%",
            f"- **Mean Regret Delta-V**: {health['combat_mean_regret_delta_v_pct']:.3f}%",
            f"- **Grades**: `{json.dumps(health['combat_grade_distribution'], sort_keys=True)}`",
            "",
            "## Knowledge & SFT Corpus",
            "",
            f"- **DynaReason Typed Rule-KB**: {health['knowledge_counts']['dynareason_rule_kb']} cards",
            f"- **CoT / xianmeng-cli SFT**: {health['knowledge_counts']['cot_cli_sft']} samples",
            "",
        ]
    )
    return "\n".join(lines)


def export_full_dataset(
    macro_records: Iterable[dict[str, Any]],
    combat_records: Iterable[dict[str, Any]],
    rule_kb_records: Iterable[dict[str, Any]],
    sft_records: Iterable[dict[str, Any]],
    out_dir: str | Path,
    *,
    dataset_version: str = "v1.0.0",
    risk_flagged_ids: frozenset[str] = frozenset(),
    source_ratios: dict[str, float] | None = None,
    drop_incomplete_stubs: bool = True,
    seed: int = 42,
) -> dict[str, Any]:
    """Run complete cleaning, leak-free splitting, multi-format export, and manifest generation."""
    root = Path(out_dir)
    root.mkdir(parents=True, exist_ok=True)

    clean_macro, macro_clean_report = clean_macro_trajectories(
        macro_records,
        risk_flagged_ids=risk_flagged_ids,
        drop_incomplete_stubs=drop_incomplete_stubs,
    )
    excluded_players = frozenset(macro_clean_report["blind_skip_players"])
    clean_combat, combat_clean_report = clean_combat_pairs(
        combat_records,
        risk_flagged_ids=risk_flagged_ids,
        excluded_players=excluded_players,
    )
    kb_list = list(rule_kb_records)
    sft_list = list(sft_records)

    if source_ratios:
        clean_macro = sample_by_source_ratio(clean_macro, source_ratios, seed=seed)
        if clean_combat:
            sampled_combat = sample_by_source_ratio(clean_combat, source_ratios, seed=seed)
            if sampled_combat:
                clean_combat = sampled_combat

    pii_violations = (
        scan_records_for_pii(clean_macro)
        + scan_records_for_pii(clean_combat)
        + scan_records_for_pii(kb_list)
        + scan_records_for_pii(sft_list)
    )
    if pii_violations:
        raise ValueError(f"PII redline violation detected: {pii_violations[:3]}")

    macro_splits = split_records_by_player(clean_macro)
    combat_splits = split_records_by_player(clean_combat)
    macro_leak = verify_zero_player_leakage(macro_splits)
    combat_leak = verify_zero_player_leakage(combat_splits)
    cross_align = verify_cross_modality_alignment(macro_splits, combat_splits)
    if not (macro_leak["leakage_free"] and combat_leak["leakage_free"] and cross_align["aligned"]):
        raise ValueError("Dataset split leakage invariant failed")

    artifacts: dict[str, Any] = {"macro": {}, "combat": {}, "combat_npz": {}, "knowledge": {}}
    for split in SPLIT_NAMES:
        artifacts["macro"][split] = export_parquet_or_fallback(
            root / "macro", f"macro_{split}", macro_splits[split]
        )
        artifacts["combat"][split] = export_parquet_or_fallback(
            root / "combat", f"combat_{split}", combat_splits[split]
        )
        artifacts["combat_npz"][split] = export_xianarena_combat_npz(
            root / "combat" / f"combat_{split}_xianarena_v1.npz", combat_splits[split]
        )

    artifacts["knowledge"]["dynareason_game_rules_kb"] = write_jsonl(
        root / "knowledge" / "dynareason_game_rules_kb.jsonl", kb_list
    )
    artifacts["knowledge"]["guide_cot_cli_sft"] = write_jsonl(
        root / "knowledge" / "guide_cot_cli_sft.jsonl", sft_list
    )

    health = compute_health_metrics(clean_macro, clean_combat, kb_list, sft_list)
    manifest: dict[str, Any] = {
        "dataset_version": dataset_version,
        "schema_version": 1,
        "tokenizer_schema_version": 1,
        "pii_verified_clean": True,
        "cleaning_reports": {"macro": macro_clean_report, "combat": combat_clean_report},
        "leakage_checks": {
            "macro": macro_leak,
            "combat": combat_leak,
            "cross_modality": cross_align,
        },
        "health_metrics": health,
        "artifacts": artifacts,
    }

    manifest_path = root / "dataset_manifest.json"
    manifest_path.write_text(
        json.dumps(manifest, ensure_ascii=False, indent=2, sort_keys=True) + "\n",
        encoding="utf-8",
    )
    report_path = root / "dataset_health_report.md"
    report_path.write_text(render_health_report_markdown(manifest), encoding="utf-8")
    return manifest
