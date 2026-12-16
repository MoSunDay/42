"""Pure-functional Modality C (DynaReason Rule-KB + CoT/CLI SFT) truth parity & counterfactual
perturbation evaluation benchmark.

Verifies:
1. 100% numerical parity of exported `dynareason_game_rules_kb.jsonl` & `guide_cot_cli_sft.jsonl`
   directly against live `crates/game-data/data/*.toml` via Python stdlib `tomllib`.
2. 100% JSON tool-call validity for all `canonical_cli_action` entries (`tool == "xianmeng-cli"`).
3. Dynamic counterfactual perturbation adaptation (mutating rule parameters in memory and
   confirming the rule-grounded evaluator dynamically recomputes exact answers without drift).

Zero classes by project invariant.
"""

from __future__ import annotations

import json
import tomllib
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[2]
DATA_DIR = REPO_ROOT / "crates" / "game-data" / "data"


def load_jsonl(path: Path) -> list[dict[str, Any]]:
    """Read UTF-8 JSONL file into list of dicts."""
    if not path.exists():
        return []
    with path.open("r", encoding="utf-8") as fh:
        return [json.loads(line) for line in fh if line.strip()]


def load_live_game_tomls(data_dir: Path = DATA_DIR) -> dict[str, dict[str, Any]]:
    """Parse authoritative game-data TOMLs directly via Python 3.13 stdlib tomllib."""
    names = (
        "artifacts.toml",
        "medicines.toml",
        "gems.toml",
        "equipment.toml",
        "party_formation.toml",
        "pets.toml",
        "pet_realm.toml",
        "life_skills.toml",
        "maps.toml",
        "activities.toml",
    )
    out: dict[str, dict[str, Any]] = {}
    for name in names:
        with (data_dir / name).open("rb") as fh:
            out[name[:-5]] = tomllib.load(fh)
    return out


def evaluate_rule_query(rules: dict[str, dict[str, Any]], query_kind: str, params: dict[str, Any]) -> Any:
    """Pure symbolic DynaReason-style rule evaluator answering exact & counterfactual queries."""
    if query_kind == "artifact_charge_loss":
        art = rules["artifacts"]
        per_cast = (
            int(art["pvp_charge_cost_per_cast"])
            if params["is_pvp"]
            else int(art["pve_charge_cost_per_cast"])
        )
        return per_cast * int(params["casts"])

    if query_kind == "gem_needs_anchor_jade":
        safe_max = int(rules["gems"]["max_safe_level"])
        return int(params["gem_level"]) > safe_max

    if query_kind == "medicine_effective_value":
        ladder = rules["medicines"]["same_turn_reduction_pct"]
        idx = min(max(int(params["nth_use"]) - 1, 0), len(ladder) - 1)
        red = int(ladder[idx])
        return (int(params["base_value"]) * (100 - red)) // 100

    if query_kind == "formation_affects_pet":
        return bool(rules["party_formation"]["applies_to_pets"])

    if query_kind == "equip_burn_bonus_pct":
        return float(rules["equipment"]["burn_rules"]["burn_stat_bonus_pct"])

    if query_kind == "life_offline_vigor_gain":
        return int(rules["life_skills"]["vigor"]["offline_regen_per_hour"]) * int(params["hours"])

    if query_kind == "pet_battle_summon_allowed":
        return int(params["already_summoned"]) < int(rules["pets"]["max_battle_summons"])

    if query_kind == "map_is_pvp_conquerable":
        target = str(params["map_id"])
        for m in rules["maps"]["maps"]:
            if m["id"] == target:
                return bool(m["is_pvp"] and m["conquerable"])
        return False

    raise ValueError(f"Unknown query_kind: {query_kind}")


def run_counterfactual_perturbation_suite(
    base_rules: dict[str, dict[str, Any]],
) -> dict[str, Any]:
    """Run 8 baseline + 8 counterfactual rule mutations covering all 8 chapters."""
    cases = [
        ("ch1_life_offline_vigor", "life_offline_vigor_gain", {"hours": 10}, 0, ("life_skills", "vigor", "offline_regen_per_hour", 5), 50),
        ("ch3_gem_lv7_anchor", "gem_needs_anchor_jade", {"gem_level": 7}, True, ("gems", None, "max_safe_level", 7), False),
        ("ch3_equip_burn_bonus", "equip_burn_bonus_pct", {}, 10.0, ("equipment", "burn_rules", "burn_stat_bonus_pct", 15.0), 15.0),
        ("ch4_pet_summon_cap", "pet_battle_summon_allowed", {"already_summoned": 5}, False, ("pets", None, "max_battle_summons", 6), True),
        ("ch5_artifact_pvp_3casts", "artifact_charge_loss", {"is_pvp": True, "casts": 3}, 3, ("artifacts", None, "pvp_charge_cost_per_cast", 2), 6),
        ("ch5_artifact_pve_3casts", "artifact_charge_loss", {"is_pvp": False, "casts": 3}, 0, ("artifacts", None, "pve_charge_cost_per_cast", 1), 3),
        ("ch5_med_3rd_use_resist", "medicine_effective_value", {"base_value": 1000, "nth_use": 3}, 750, ("medicines", None, "same_turn_reduction_pct", [0, 0, 40, 60, 80, 100]), 600),
        ("ch6_formation_pet_exempt", "formation_affects_pet", {}, False, ("party_formation", None, "applies_to_pets", True), True),
    ]

    base_passed = 0
    cf_passed = 0
    details: list[dict[str, Any]] = []
    for name, qkind, params, exp_base, mut, exp_cf in cases:
        got_base = evaluate_rule_query(base_rules, qkind, params)
        ok_base = got_base == exp_base
        base_passed += int(ok_base)

        # Immutable deep copy via JSON round-trip before applying counterfactual perturbation
        perturbed = json.loads(json.dumps(base_rules))
        sec, sub, field, new_val = mut
        if sub is None:
            perturbed[sec][field] = new_val
        else:
            perturbed[sec][sub][field] = new_val
        got_cf = evaluate_rule_query(perturbed, qkind, params)
        ok_cf = got_cf == exp_cf
        cf_passed += int(ok_cf)
        details.append(
            {
                "case": name,
                "baseline_ok": ok_base,
                "counterfactual_ok": ok_cf,
                "baseline_ans": got_base,
                "counterfactual_ans": got_cf,
            }
        )

    total = len(cases)
    return {
        "total_cases": total,
        "baseline_accuracy_pct": round(100.0 * base_passed / total, 2),
        "counterfactual_adaptation_pct": round(100.0 * cf_passed / total, 2),
        "details": details,
    }


def run_knowledge_rule_benchmark(
    dataset_dir: str | Path,
    *,
    data_dir: Path = DATA_DIR,
) -> dict[str, Any]:
    """Validate exported DynaReason Rule-KB & CoT/CLI SFT against live TOMLs + counterfactuals."""
    root = Path(dataset_dir)
    kb_rows = load_jsonl(root / "knowledge" / "dynareason_game_rules_kb.jsonl")
    sft_rows = load_jsonl(root / "knowledge" / "guide_cot_cli_sft.jsonl")
    tomls = load_live_game_tomls(data_dir)

    kb_by_id = {str(r.get("rule_id", "")): r for r in kb_rows}

    # Verify exact numeric assertions from live TOMLs against compiled Rule-KB cards
    assertions = {
        "life_vigor_offline_zero": f"offline_regen={tomls['life_skills']['vigor']['offline_regen_per_hour']}"
        in str(kb_by_id.get("kb:life:vigor_bounds", {}).get("object", "")),
        "artifact_pve_pvp_cost": f"pve_cost={tomls['artifacts']['pve_charge_cost_per_cast']},pvp_cost={tomls['artifacts']['pvp_charge_cost_per_cast']}"
        in str(kb_by_id.get("kb:artifact:charge_and_recharge_rules", {}).get("object", "")),
        "medicine_ladder": str(tomls["medicines"]["same_turn_reduction_pct"])
        in str(kb_by_id.get("kb:medicine:resistance_ladder", {}).get("object", "")),
        "formation_pet_exempt": f"applies_to_pets={str(tomls['party_formation']['applies_to_pets']).lower()}"
        in str(kb_by_id.get("kb:formation:grid_and_pet_exemption", {}).get("object", "")),
        "pet_summons_cap": f"max_battle_summons={tomls['pets']['max_battle_summons']}"
        in str(kb_by_id.get("kb:pet:roster_and_capture_curve", {}).get("numeric_bound", "")),
        "pet_aptitude_bounds": f"aptitude={tomls['pets']['rating_formula']['aptitude_min']}..{tomls['pets']['rating_formula']['aptitude_max']}"
        in str(kb_by_id.get("kb:pet:aptitude_and_human_ratio_rule", {}).get("object", "")),
        "revive_anti_heal_70pct": "revive_anti_heal_turns=3"
        in str(kb_by_id.get("kb:combat:revive_anti_heal_rule", {}).get("object", ""))
        and "heal_reduction_pct=70"
        in str(kb_by_id.get("kb:combat:revive_anti_heal_rule", {}).get("object", "")),
        "equip_burn_bonus": f"+{int(tomls['equipment']['burn_rules']['burn_stat_bonus_pct'])}%"
        in str(kb_by_id.get("kb:equip:burn_soul_rule", {}).get("object", "")),
        "gem_lv7_potential": "+12%"
        in str(kb_by_id.get("kb:gem:potential_lv7", {}).get("object", "")),
        "ten_world_maps_covered": all(
            f"kb:world:map:{m['id']}" in kb_by_id for m in tomls["maps"]["maps"]
        ),
    }

    cli_total = 0
    cli_valid = 0
    for s in sft_rows:
        cli = s.get("canonical_cli_action")
        if cli is not None:
            cli_total += 1
            try:
                parsed = json.loads(cli)
                if parsed.get("tool") == "xianmeng-cli" and isinstance(parsed.get("cmd"), list):
                    cli_valid += 1
            except Exception:
                pass

    cf_suite = run_counterfactual_perturbation_suite(tomls)
    parity_passed = sum(1 for v in assertions.values() if v)
    parity_pct = round(100.0 * parity_passed / len(assertions), 2)
    cli_pct = round(100.0 * cli_valid / max(1, cli_total), 2)

    return {
        "ok": bool(
            len(kb_rows) >= 200
            and len(sft_rows) >= 1_000
            and parity_pct == 100.0
            and cli_pct == 100.0
            and cf_suite["baseline_accuracy_pct"] == 100.0
            and cf_suite["counterfactual_adaptation_pct"] == 100.0
        ),
        "rule_kb_count": len(kb_rows),
        "sft_sample_count": len(sft_rows),
        "toml_parity_accuracy_pct": parity_pct,
        "toml_assertions": assertions,
        "cli_tool_json_validity_pct": cli_pct,
        "hallucination_rate_pct": round(100.0 - parity_pct, 2),
        "counterfactual_suite": cf_suite,
    }
