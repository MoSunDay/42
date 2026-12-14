"""Pytest governance suite for XianGuide offline dataset cleaner, splitter, and exporter.

Enforces:
1. Pure-functional AST rule: ZERO `class` definitions and <= 400 lines per file.
2. Exact SHA-256 Rust-vs-Python split bucket parity & zero cross-split / cross-modality leakage.
3. xian-shield risk filtering, <300ms blind-skip streak removal, stub drop, dedup & PII redline.
4. End-to-end JSONL/NPZ/manifest/Markdown health report export & CLI execution.
"""

from __future__ import annotations

import ast
import hashlib
import json
import subprocess
import sys
from pathlib import Path

import numpy as np
import pytest

REPO_ROOT = Path(__file__).resolve().parents[3]
PKG_DIR = REPO_ROOT / "python" / "xianguide_dataset"
CLI_SCRIPT = REPO_ROOT / "scripts" / "export_guide_dataset.py"
if str(REPO_ROOT / "python") not in sys.path:
    sys.path.insert(0, str(REPO_ROOT / "python"))

from xianguide_dataset import (  # noqa: E402
    assign_split_bucket,
    clean_combat_pairs,
    clean_macro_trajectories,
    contains_forbidden_pii,
    export_full_dataset,
    sample_by_source_ratio,
    scrub_pii_from_obj,
    split_records_by_player,
    verify_cross_modality_alignment,
    verify_zero_player_leakage,
)


def _anon(i: int) -> str:
    return hashlib.sha256(f"test-salt:{i}".encode("utf-8")).hexdigest()


def _make_macro(
    pid: str,
    step_id: str,
    ts: int,
    *,
    latency_ms: int = 1200,
    source_kind: str = "human_organic",
    quality_flag: str = "clean",
    quiz_passed: bool | None = None,
) -> dict:
    chosen: dict = {"op": "complete_step"}
    if quiz_passed is not None:
        chosen["quiz_passed"] = quiz_passed
    return {
        "schema_version": 1,
        "game_data_sha256": "a" * 64,
        "anon_player_id": pid,
        "source_kind": source_kind,
        "guide_step_id": step_id,
        "obs_snapshot": {"silver": 100000},
        "legal_action_space": ["complete_step"],
        "chosen_action": chosen,
        "decision_latency_ms": latency_ms,
        "hint_opened": False,
        "post_obs_delta": {"graduated": step_id == "ch8_02_graduation_5v5"},
        "shaped_reward": 1.0,
        "quality_flag": quality_flag,
        "timestamp_ms": ts,
    }


def _make_combat(pid: str, turn: int, *, grade: str = "optimal", source_kind: str = "human_organic") -> dict:
    return {
        "tokenizer_schema_version": 1,
        "game_data_sha256": "a" * 64,
        "anon_player_id": pid,
        "source_kind": source_kind,
        "battle_kind": "guide_drill",
        "drill_id": "drill_graduation_5v5",
        "turn": turn,
        "obs_tensors": {
            "schema_version": 1,
            "global_ctx": [0.25] * 16,
            "entities": [0.5] * (20 * 64),
            "bench_pets": [0.1] * (10 * 16),
        },
        "legal_mask": [True, True],
        "player_action": {"op": "skill"},
        "oracle_action": {"op": "skill"},
        "oracle_policy_pi": [0.2, 0.8],
        "oracle_value_v": 0.65,
        "regret_delta_v_pct": -14.0 if grade == "blunder" else -0.5,
        "decision_grade": grade,
        "quality_flag": "clean",
    }


def test_pure_functional_zero_class_and_400_line_limit() -> None:
    py_files = sorted(PKG_DIR.rglob("*.py")) + [CLI_SCRIPT]
    for path in py_files:
        src = path.read_text(encoding="utf-8")
        lines = src.splitlines()
        assert len(lines) <= 400, f"{path} exceeds 400 lines ({len(lines)})"
        tree = ast.parse(src, filename=str(path))
        classes = [node.name for node in ast.walk(tree) if isinstance(node, ast.ClassDef)]
        assert not classes, f"Forbidden class definitions in {path}: {classes}"


def test_cleaner_filters_risk_blind_skip_stubs_pii_and_duplicates() -> None:
    p_good = _anon(1)
    p_risk = _anon(2)
    p_blind = _anon(3)
    p_stub = _anon(4)
    p_pii = _anon(5)

    good_s1 = _make_macro(p_good, "ch1_01_world_hud", 1000)
    good_s2 = _make_macro(p_good, "ch1_02_select_sect", 2000)
    pii_bad = _make_macro(p_pii, "ch1_01_world_hud", 1000)
    pii_bad["obs_snapshot"]["note"] = "leaked 192.168.31.159"
    pii_s2 = _make_macro(p_pii, "ch1_02_select_sect", 2000)

    raw = [
        good_s1,
        dict(good_s1),  # exact duplicate
        good_s2,
        _make_macro(p_risk, "ch1_01_world_hud", 1000),
        _make_macro(p_risk, "ch1_02_select_sect", 2000),
        _make_macro(p_blind, "ch1_01_world_hud", 1000, latency_ms=120),
        _make_macro(p_blind, "ch1_02_select_sect", 1150, latency_ms=150),
        _make_macro(p_blind, "ch1_03_allocate_talent", 1300, latency_ms=180),
        _make_macro(p_stub, "ch1_01_world_hud", 1000),
        pii_bad,
        pii_s2,
    ]

    cleaned, report = clean_macro_trajectories(raw, risk_flagged_ids=frozenset({p_risk}))
    assert report["risk_flagged_dropped"] == 2
    assert report["blind_skip_dropped"] == 3
    assert report["incomplete_stub_dropped"] == 1
    assert report["pii_dropped"] == 1
    assert report["duplicates_dropped"] == 1
    assert report["kept_count"] == 3
    assert all(r["anon_player_id"] in {p_good, p_pii} for r in cleaned)

    scrubbed = scrub_pii_from_obj({"username": "alice", "nested": {"password": "pw", "ok": 1}})
    assert scrubbed == {"nested": {"ok": 1}}
    assert contains_forbidden_pii("Bearer secret_token")

    c_clean, c_rep = clean_combat_pairs(
        [_make_combat(p_good, 1), _make_combat(p_good, 1), _make_combat(p_blind, 1)],
        excluded_players=frozenset(report["blind_skip_players"]),
    )
    assert c_rep["duplicates_dropped"] == 1
    assert c_rep["excluded_player_dropped"] == 1
    assert len(c_clean) == 1


def test_zero_leakage_split_cross_modality_alignment_and_ratio_sampling() -> None:
    macro_rows = []
    combat_rows = []
    for idx in range(200):
        pid = _anon(100 + idx)
        src = "human_organic" if idx % 2 == 0 else "agent_fleet_persona"
        macro_rows.append(_make_macro(pid, "ch1_01_world_hud", 1000 + idx, source_kind=src))
        macro_rows.append(_make_macro(pid, "ch8_02_graduation_5v5", 2000 + idx, source_kind=src))
        combat_rows.append(_make_combat(pid, 1, source_kind=src))

    m_splits = split_records_by_player(macro_rows)
    c_splits = split_records_by_player(combat_rows)
    m_check = verify_zero_player_leakage(m_splits)
    c_check = verify_zero_player_leakage(c_splits)
    x_check = verify_cross_modality_alignment(m_splits, c_splits)

    assert m_check["leakage_free"] is True
    assert c_check["leakage_free"] is True
    assert x_check["aligned"] is True
    assert x_check["shared_players"] == 200
    assert 135 <= m_check["unique_players"]["train"] <= 185

    # Exact deterministic Rust parity check on known SHA-256 vector
    pid0 = _anon(0)
    digest = hashlib.sha256(pid0.encode("utf-8")).digest()
    expected = (
        "train"
        if int.from_bytes(digest[0:2], "little") % 100 < 80
        else ("val" if int.from_bytes(digest[0:2], "little") % 100 < 90 else "test")
    )
    assert assign_split_bucket(pid0) == expected

    sampled = sample_by_source_ratio(
        macro_rows, {"human_organic": 0.75, "agent_fleet_persona": 0.25}, target_size=80, seed=7
    )
    h_cnt = sum(1 for r in sampled if r["source_kind"] == "human_organic")
    a_cnt = sum(1 for r in sampled if r["source_kind"] == "agent_fleet_persona")
    assert (h_cnt, a_cnt) == (60, 20)


def test_end_to_end_export_and_cli_manifest_npz_and_markdown_report(tmp_path: Path) -> None:
    macro_in = tmp_path / "in_macro.jsonl"
    combat_in = tmp_path / "in_combat.jsonl"
    kb_in = tmp_path / "in_kb.jsonl"
    sft_in = tmp_path / "in_sft.jsonl"

    macro_rows = []
    combat_rows = []
    for idx in range(30):
        pid = _anon(500 + idx)
        macro_rows.append(_make_macro(pid, "ch1_01_world_hud", 1000, quiz_passed=True))
        macro_rows.append(_make_macro(pid, "ch5_02_artifact_recharge_quiz", 2000, quiz_passed=(idx % 3 != 0)))
        macro_rows.append(_make_macro(pid, "ch8_02_graduation_5v5", 3000))
        combat_rows.append(_make_combat(pid, 1, grade="blunder" if idx % 5 == 0 else "optimal"))

    kb_rows = [{"rule_id": "kb:1", "game_data_sha256": "a" * 64, "subject": "法器", "relation": "pve_cost", "object": "0"}]
    sft_rows = [{"sample_id": "sft:1", "game_data_sha256": "a" * 64, "question_zh": "PVE扣几层?", "canonical_answer_zh": "0"}]

    for path, rows in [(macro_in, macro_rows), (combat_in, combat_rows), (kb_in, kb_rows), (sft_in, sft_rows)]:
        path.write_text("\n".join(json.dumps(r, ensure_ascii=False) for r in rows) + "\n", encoding="utf-8")

    out_dir = tmp_path / "release_v1"
    proc = subprocess.run(
        [
            sys.executable,
            str(CLI_SCRIPT),
            "--out-dir",
            str(out_dir),
            "--version",
            "v1.0.0-test",
            "--macro-jsonl",
            str(macro_in),
            "--combat-jsonl",
            str(combat_in),
            "--kb-jsonl",
            str(kb_in),
            "--sft-jsonl",
            str(sft_in),
        ],
        check=True,
        capture_output=True,
        text=True,
    )
    summary = json.loads(proc.stdout.strip())
    assert summary["ok"] is True
    assert summary["pii_verified_clean"] is True

    manifest = json.loads((out_dir / "dataset_manifest.json").read_text(encoding="utf-8"))
    report_md = (out_dir / "dataset_health_report.md").read_text(encoding="utf-8")
    assert manifest["pii_verified_clean"] is True
    assert manifest["health_metrics"]["combat_blunder_rate_pct"] == pytest.approx(20.0)
    assert manifest["health_metrics"]["chapter_funnel"]["ch1"]["unique_players"] == 30
    assert manifest["health_metrics"]["chapter_funnel"]["ch8"]["retention_vs_ch1_pct"] == pytest.approx(100.0)
    assert "XianGuide AI Dataset Health Report (v1.0.0-test)" in report_md

    npz_path = Path(manifest["artifacts"]["combat_npz"]["train"]["path"])
    with np.load(npz_path) as data:
        assert int(data["tokenizer_schema_version"][0]) == 1
        assert data["global_ctx"].shape[1] == 16
        assert data["entities"].shape[1:] == (20, 64)
        assert data["bench_pets"].shape[1:] == (10, 16)
