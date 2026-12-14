"""Pytest acceptance suite for Todo #26: 3-modality AI dataset smoke training & evaluation.

Validates:
1. AST zero-class & <= 400 lines rule across all smoke training/evaluation files.
2. Live DynaReason Rule-KB + CoT/CLI SFT zero-hallucination TOML parity & counterfactual suite.
3. Real `ml/combat_model` (`NumpyCombatModel`) BC + DPO smoke convergence + 100% legal mask.
4. Pure-functional Macro Policy baseline convergence on held-out player splits.
"""

from __future__ import annotations

import ast
import hashlib
import json
import subprocess
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[3]
PKG_DIR = REPO_ROOT / "python" / "xianguide_dataset"
SMOKE_CLI = REPO_ROOT / "scripts" / "run_ai_smoke_benchmark.py"
if str(REPO_ROOT / "python") not in sys.path:
    sys.path.insert(0, str(REPO_ROOT / "python"))

from xianguide_dataset import export_full_dataset  # noqa: E402
from xianguide_dataset.smoke_combat import run_combat_bc_dpo_smoke  # noqa: E402
from xianguide_dataset.smoke_knowledge import run_knowledge_rule_benchmark  # noqa: E402
from xianguide_dataset.smoke_macro import run_macro_policy_baseline_smoke  # noqa: E402


def test_smoke_modules_obey_zero_class_and_400_line_limit() -> None:
    targets = [
        PKG_DIR / "smoke_combat.py",
        PKG_DIR / "smoke_knowledge.py",
        PKG_DIR / "smoke_macro.py",
        SMOKE_CLI,
        Path(__file__),
    ]
    for path in targets:
        src = path.read_text(encoding="utf-8")
        lines = src.splitlines()
        assert len(lines) <= 400, f"{path} exceeds 400 lines ({len(lines)})"
        tree = ast.parse(src, filename=str(path))
        classes = [n.name for n in ast.walk(tree) if isinstance(n, ast.ClassDef)]
        assert not classes, f"Forbidden class in {path}: {classes}"


def _build_fixture_dataset(tmp_path: Path) -> Path:
    # Run real compiled `xianguide-export` KB + SFT if available, else generate via cargo
    kb_dir = tmp_path / "kb_live"
    subprocess.run(
        [
            "cargo",
            "run",
            "-p",
            "game-server",
            "--bin",
            "xianguide-export",
            "--offline",
            "--",
            "--out-dir",
            str(kb_dir),
        ],
        cwd=str(REPO_ROOT),
        check=True,
        capture_output=True,
        text=True,
    )
    kb_rows = [json.loads(l) for l in (kb_dir / "dynareason_game_rules_kb.jsonl").read_text(encoding="utf-8").splitlines() if l.strip()]
    sft_rows = [json.loads(l) for l in (kb_dir / "guide_cot_cli_sft.jsonl").read_text(encoding="utf-8").splitlines() if l.strip()]
    fp = kb_rows[0]["game_data_sha256"]

    class_life = [
        ("tianjian", "equip_forge"),
        ("jishi", "alchemy"),
        ("lingxu", "artifact_craft"),
        ("xuanlei", "beast_taming"),
    ]
    macro_rows = []
    combat_rows = []
    for p_idx in range(40):
        pid = hashlib.sha256(f"smoke-p:{p_idx}".encode("utf-8")).hexdigest()
        cls_slug, life_slug = class_life[p_idx % 4]
        for s_idx, step_id in enumerate(
            ("ch1_02_select_sect", "ch2_02_learn_life_skill", "ch5_02_artifact_recharge_rule", "ch8_02_graduation_trial")
        ):
            macro_rows.append(
                {
                    "schema_version": 1,
                    "game_data_sha256": fp,
                    "anon_player_id": pid,
                    "source_kind": "agent_fleet_persona",
                    "guide_step_id": step_id,
                    "obs_snapshot": {"class_id": cls_slug, "life_profession": life_slug},
                    "legal_action_space": ["complete_step", "open_hint"],
                    "chosen_action": {"op": "complete_step"},
                    "decision_latency_ms": 900 + (p_idx % 5) * 150,
                    "hint_opened": (p_idx % 3 == 0),
                    "post_obs_delta": {"graduated": s_idx == 3},
                    "shaped_reward": 1.0,
                    "quality_flag": "clean",
                    "timestamp_ms": 1_797_180_000_000 + p_idx * 10_000 + s_idx * 1_000,
                }
            )
        for turn in (1, 2, 3):
            is_blunder = (p_idx + turn) % 4 == 0
            # Distinctive deterministic battlefield state matching drill+turn
            gctx = [0.0] * 16
            gctx[0] = float(turn) / 10.0
            gctx[1] = 1.0 if p_idx % 2 == 0 else 0.0
            ent = [0.0] * (20 * 64)
            for u in range(20):
                ent[u * 64 + 0] = 1.0
                ent[u * 64 + 3] = 1.0
                ent[u * 64 + 24] = 0.2 + 0.03 * u
            combat_rows.append(
                {
                    "tokenizer_schema_version": 1,
                    "game_data_sha256": fp,
                    "anon_player_id": pid,
                    "source_kind": "agent_fleet_persona",
                    "battle_kind": "guide_drill",
                    "drill_id": "drill_graduation_5v5" if p_idx % 2 == 0 else "drill_first_spar",
                    "turn": turn,
                    "obs_tensors": {
                        "schema_version": 1,
                        "global_ctx": gctx,
                        "entities": ent,
                        "bench_pets": [0.1] * (10 * 16),
                    },
                    "legal_mask": [True, True],
                    "player_action": {"op": "attack" if is_blunder else "skill_burst"},
                    "oracle_action": {"op": "skill_burst"},
                    "oracle_policy_pi": [0.15, 0.85],
                    "oracle_value_v": 0.72 if not is_blunder else 0.42,
                    "regret_delta_v_pct": -12.5 if is_blunder else -0.4,
                    "decision_grade": "blunder" if is_blunder else "optimal",
                    "quality_flag": "clean",
                }
            )

    rel_dir = tmp_path / "release_smoke"
    export_full_dataset(macro_rows, combat_rows, kb_rows, sft_rows, rel_dir, dataset_version="v1.0.0-smoke")
    return rel_dir


def test_three_modality_end_to_end_smoke_training_and_evaluation(tmp_path: Path) -> None:
    rel_dir = _build_fixture_dataset(tmp_path)

    k_res = run_knowledge_rule_benchmark(rel_dir)
    assert k_res["ok"] is True, f"knowledge benchmark failed: {k_res}"
    assert k_res["toml_parity_accuracy_pct"] == 100.0
    assert k_res["counterfactual_suite"]["counterfactual_adaptation_pct"] == 100.0
    assert k_res["hallucination_rate_pct"] == 0.0

    m_res = run_macro_policy_baseline_smoke(rel_dir)
    assert m_res["ok"] is True, f"macro baseline failed: {m_res}"
    assert m_res["final_train_loss"] < m_res["init_train_loss"]
    assert m_res["final_eval_acc"] >= 0.90

    c_res = run_combat_bc_dpo_smoke(rel_dir, steps=20)
    assert c_res["ok"] is True, f"combat BC+DPO smoke failed: {c_res}"
    assert c_res["final_train"]["total_loss"] < c_res["init_train"]["total_loss"]
    assert c_res["final_val"]["legal_mask_hit_rate"] == 1.0
    assert c_res["final_train"]["dpo_log_margin"] > c_res["init_train"]["dpo_log_margin"]

    out_md = tmp_path / "smoke_report.md"
    proc = subprocess.run(
        [sys.executable, str(SMOKE_CLI), "--dataset-dir", str(rel_dir), "--combat-steps", "16", "--out-md", str(out_md)],
        check=True,
        capture_output=True,
        text=True,
    )
    payload = json.loads(proc.stdout)
    assert payload["all_passed"] is True
    assert "Quantitative Acceptance Matrix" in out_md.read_text(encoding="utf-8")
