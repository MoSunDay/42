#!/usr/bin/env python3
"""End-to-end 3-modality AI dataset smoke training & evaluation runner for XianGuide.

Executes:
1. Modality B (`CombatTutorialShard`) BC + DPO smoke training on `ml/combat_model` (`NumpyCombatModel`).
2. Modality C (`DynaReason` Typed Rule-KB + CoT/CLI SFT) TOML zero-hallucination & counterfactual suite.
3. Modality A (`MacroGuideTrajectory`) pure-functional policy baseline training & evaluation.

Zero classes by project invariant.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT / "python") not in sys.path:
    sys.path.insert(0, str(REPO_ROOT / "python"))

from xianguide_dataset.smoke_combat import run_combat_bc_dpo_smoke  # noqa: E402
from xianguide_dataset.smoke_knowledge import run_knowledge_rule_benchmark  # noqa: E402
from xianguide_dataset.smoke_macro import run_macro_policy_baseline_smoke  # noqa: E402


def render_smoke_markdown(report: dict[str, Any]) -> str:
    """Format quantitative 3-modality smoke benchmark metrics as a Markdown table."""
    c = report["combat_bc_dpo"]
    k = report["knowledge_dynareason"]
    m = report["macro_policy_baseline"]
    lines = [
        "# XianGuide 3-Modality AI Dataset Smoke Training & Evaluation Report",
        "",
        f"- **Overall Verdict**: `{'PASS' if report['all_passed'] else 'FAIL'}`",
        f"- **Dataset Directory**: `{report['dataset_dir']}`",
        "",
        "## Quantitative Acceptance Matrix",
        "",
        "| Modality | Engine / Benchmark | Key Before -> After Metrics | Verdict |",
        "| --- | --- | --- | --- |",
        f"| **Modality B (Combat)** | `NumpyCombatModel` (`{c['model_preset']}`, {c['parameter_count']:,} params, BC+DPO {c['steps']} steps) | "
        f"Train Loss `{c['init_train']['total_loss']} -> {c['final_train']['total_loss']}` (-{c['loss_drop_pct']}%), "
        f"Val Top-1 `{c['init_val']['skill_top1_acc']*100:.1f}% -> {c['final_val']['skill_top1_acc']*100:.1f}%`, "
        f"Legal Mask `{c['final_val']['legal_mask_hit_rate']*100:.1f}%`, "
        f"DPO Margin `{c['init_train']['dpo_log_margin']} -> {c['final_train']['dpo_log_margin']}` | "
        f"`{'PASS' if c['ok'] else 'FAIL'}` |",
        f"| **Modality C (Rule-KB & SFT)** | DynaReason TOML Parity + Counterfactual Perturbation | "
        f"Rule-KB `{k['rule_kb_count']}`, SFT `{k['sft_sample_count']}`, "
        f"TOML Parity `{k['toml_parity_accuracy_pct']}%`, "
        f"Counterfactual Adaptation `{k['counterfactual_suite']['counterfactual_adaptation_pct']}%`, "
        f"CLI JSON Valid `{k['cli_tool_json_validity_pct']}%`, Hallucination `{k['hallucination_rate_pct']}%` | "
        f"`{'PASS' if k['ok'] else 'FAIL'}` |",
        f"| **Modality A (Macro Policy)** | Pure-Functional Softmax Build Baseline | "
        f"Train Loss `{m['init_train_loss']} -> {m['final_train_loss']}` (-{m['loss_drop_pct']}%), "
        f"Eval Acc `{m['init_eval_acc']*100:.1f}% -> {m['final_eval_acc']*100:.1f}%`, "
        f"Legal Actions `{m['legal_action_space_completeness']*100:.1f}%`, "
        f"Mean Reward `{m['mean_shaped_reward']}` | "
        f"`{'PASS' if m['ok'] else 'FAIL'}` |",
        "",
    ]
    return "\n".join(lines)


def run_all_smoke_benchmarks(
    dataset_dir: str | Path,
    *,
    combat_steps: int = 24,
) -> dict[str, Any]:
    """Execute all three modality smoke evaluations and aggregate verdicts."""
    combat = run_combat_bc_dpo_smoke(dataset_dir, steps=combat_steps)
    knowledge = run_knowledge_rule_benchmark(dataset_dir)
    macro = run_macro_policy_baseline_smoke(dataset_dir)
    return {
        "all_passed": bool(combat["ok"] and knowledge["ok"] and macro["ok"]),
        "dataset_dir": str(Path(dataset_dir)),
        "combat_bc_dpo": combat,
        "knowledge_dynareason": knowledge,
        "macro_policy_baseline": macro,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Run XianGuide 3-modality AI dataset smoke training & evaluation benchmarks."
    )
    parser.add_argument("--dataset-dir", required=True, help="Governed dataset release directory")
    parser.add_argument("--combat-steps", type=int, default=24, help="BC+DPO training steps")
    parser.add_argument("--out-json", default=None, help="Optional JSON metrics output path")
    parser.add_argument("--out-md", default=None, help="Optional Markdown report output path")
    args = parser.parse_args(argv)

    report = run_all_smoke_benchmarks(args.dataset_dir, combat_steps=args.combat_steps)
    if args.out_json:
        p = Path(args.out_json)
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    if args.out_md:
        p = Path(args.out_md)
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(render_smoke_markdown(report), encoding="utf-8")

    print(json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True))
    return 0 if report["all_passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
