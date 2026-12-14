#!/usr/bin/env python3
"""One-click pure-functional CLI for XianGuide offline dataset cleaning, leak-free splitting,
multi-format export (JSONL / optional Parquet / XianArena v1 NPZ / DynaReason Rule-KB & SFT),
and dataset health reporting.

Zero classes by project invariant.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parent.parent
PYTHON_DIR = REPO_ROOT / "python"
if str(PYTHON_DIR) not in sys.path:
    sys.path.insert(0, str(PYTHON_DIR))

from xianguide_dataset import export_full_dataset  # noqa: E402


def load_jsonl_files(paths: list[str]) -> list[dict[str, Any]]:
    """Load and concatenate records from zero or more UTF-8 JSONL files."""
    rows: list[dict[str, Any]] = []
    for raw_path in paths:
        p = Path(raw_path)
        if not p.exists():
            continue
        with p.open("r", encoding="utf-8") as fh:
            for line in fh:
                stripped = line.strip()
                if stripped:
                    rows.append(json.loads(stripped))
    return rows


def load_risk_flagged_ids(path: str | None) -> frozenset[str]:
    """Load newline-delimited xian-shield flagged anon_player_id entries."""
    if not path:
        return frozenset()
    p = Path(path)
    if not p.exists():
        return frozenset()
    return frozenset(
        line.strip()
        for line in p.read_text(encoding="utf-8").splitlines()
        if line.strip() and not line.strip().startswith("#")
    )


def build_arg_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="Export governed XianGuide AI training datasets with manifest & health report."
    )
    parser.add_argument("--out-dir", required=True, help="Output directory for dataset release")
    parser.add_argument("--version", default="v1.0.0", help="Semantic dataset release version")
    parser.add_argument(
        "--macro-jsonl", action="append", default=[], help="Input Modality A macro JSONL (repeatable)"
    )
    parser.add_argument(
        "--combat-jsonl", action="append", default=[], help="Input Modality B combat JSONL (repeatable)"
    )
    parser.add_argument(
        "--kb-jsonl", action="append", default=[], help="Input DynaReason Rule-KB JSONL (repeatable)"
    )
    parser.add_argument(
        "--sft-jsonl", action="append", default=[], help="Input CoT/CLI SFT JSONL (repeatable)"
    )
    parser.add_argument(
        "--risk-ids-file", default=None, help="Optional xian-shield flagged anon_player_id list file"
    )
    parser.add_argument(
        "--source-ratios-json",
        default=None,
        help='Optional JSON ratio map e.g. \'{"human_organic":0.6,"agent_fleet_persona":0.4}\'',
    )
    parser.add_argument(
        "--keep-incomplete-stubs",
        action="store_true",
        help="Keep single-step ungraduated trajectories instead of dropping disconnect stubs",
    )
    parser.add_argument("--seed", type=int, default=42, help="Deterministic sampling RNG seed")
    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_arg_parser().parse_args(argv)
    macro_rows = load_jsonl_files(args.macro_jsonl)
    combat_rows = load_jsonl_files(args.combat_jsonl)
    kb_rows = load_jsonl_files(args.kb_jsonl)
    sft_rows = load_jsonl_files(args.sft_jsonl)
    risk_ids = load_risk_flagged_ids(args.risk_ids_file)
    ratios = json.loads(args.source_ratios_json) if args.source_ratios_json else None

    manifest = export_full_dataset(
        macro_rows,
        combat_rows,
        kb_rows,
        sft_rows,
        args.out_dir,
        dataset_version=args.version,
        risk_flagged_ids=risk_ids,
        source_ratios=ratios,
        drop_incomplete_stubs=not args.keep_incomplete_stubs,
        seed=args.seed,
    )
    print(
        json.dumps(
            {
                "ok": True,
                "dataset_version": manifest["dataset_version"],
                "pii_verified_clean": manifest["pii_verified_clean"],
                "macro_splits": manifest["leakage_checks"]["macro"]["record_counts"],
                "combat_splits": manifest["leakage_checks"]["combat"]["record_counts"],
                "knowledge_counts": manifest["health_metrics"]["knowledge_counts"],
                "out_dir": str(Path(args.out_dir).resolve()),
            },
            ensure_ascii=False,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
