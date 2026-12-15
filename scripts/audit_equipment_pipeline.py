#!/usr/bin/env python3
"""Pure-functional one-shot audit for the XianEquip 4-weapon, 52-set & 3D icon pipeline.

Checks:
  1. Manifest integrity (>= 50 sets, 6 slots/set, balanced 剑/枪/珠/折扇, unique names & palettes).
  2. Zero drift between equipment_sets_manifest.json and generated TOML files.
  3. 1:1 icon binding (icon_asset_id == appearance_id) for all equipment ItemDefs.
  4. Font coverage telemetry (0 missing glyphs, 0 UI emoji violations, <= 320 KiB extra fonts).
  5. Line-count caps (<= 400 new / item TOMLs, <= 800 iterated) & 0 `class` in Python/JS scripts.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path
from typing import Dict, List, Tuple

ALLOWED_WEAPONS = ("sword", "spear", "orb", "fan")
REQUIRED_SLOTS = ("armor", "helmet", "weapon", "belt", "boots", "necklace")
PRESET_PREFIX_MAP = {
    "sword": "sword",
    "spear": "spear",
    "orb": "orb",
    "fan": "fan",
}
ITEM_TOML_LIMIT = 400
EXTRA_FONT_BUDGET_BYTES = 320 * 1024

OWNED_NEW_FILES = (
    "crates/xianforge-core/src/builders/gear/weapon_variants.rs",
    "crates/xianforge-core/src/builders/gear/weapon_variants_orb_fan.rs",
    "crates/xianforge-core/src/builders/gear/paperdoll/slot_extras.rs",
    "crates/xianforge-core/src/builders/gear/paperdoll/icon_model.rs",
    "crates/game-client/src/assets/catalog_validation.rs",
    "crates/game-client/src/ui/equip_icon_ui.rs",
    "crates/game-client/tests/equipment_52_sets_and_icons_gate.rs",
    "scripts/sync_equipment_catalog.py",
)

OWNED_ITERATED_FILES = (
    "crates/game-client/src/assets/catalog.rs",
    "crates/game-client/src/rendering/atlas.rs",
    "crates/game-client/src/ui/item_icon_cache.rs",
    "crates/game-client/src/ui/ui_item_tooltip.rs",
    "crates/game-client/src/ui/social_panel.rs",
    "crates/xianforge-studio/src/server/api_paperdoll.rs",
    "crates/xianforge-studio/src/render/item_icon_preview.rs",
    "crates/xianforge-studio/src/render/item_binding_audit.rs",
    "crates/xianforge-studio/src/render/item_workshop.rs",
    "crates/xianforge-studio/src/render/paperdoll_audit.rs",
    "web/console/tabs/paperdoll.js",
)

FUNC_SCRIPT_FILES = (
    "scripts/sync_equipment_catalog.py",
    "web/console/tabs/paperdoll.js",
)


def audit_manifest(repo: Path, min_sets: int) -> Tuple[List[str], Dict[str, int]]:
    errors: List[str] = []
    manifest_path = repo / "crates/game-data/data/equipment_sets_manifest.json"
    if not manifest_path.is_file():
        return [f"Missing manifest: {manifest_path}"], {}

    data = json.loads(manifest_path.read_text(encoding="utf-8"))
    sets = data.get("sets", [])
    if len(sets) < min_sets:
        errors.append(f"Set count {len(sets)} < required minimum {min_sets}")

    weapon_counts = {w: 0 for w in ALLOWED_WEAPONS}
    seen_tags = set()
    seen_palettes = set()
    seen_names = set()

    for s in sets:
        tag = s.get("style_tag", "")
        if not tag or tag in seen_tags:
            errors.append(f"Duplicate or empty style_tag: '{tag}'")
        seen_tags.add(tag)

        wt = s.get("weapon_type", "")
        if wt not in ALLOWED_WEAPONS:
            errors.append(f"Set '{tag}' has illegal weapon_type '{wt}' (allowed: {ALLOWED_WEAPONS})")
        else:
            weapon_counts[wt] += 1

        pal = tuple(str(c).upper() for c in s.get("colors", s.get("palette", [])))
        if len(pal) != 3 or pal in seen_palettes:
            errors.append(f"Set '{tag}' has invalid or duplicate 3-color palette: {pal}")
        seen_palettes.add(pal)

        presets = s.get("presets", {})
        w_preset = str(presets.get("weapon", ""))
        if wt in PRESET_PREFIX_MAP and not w_preset.startswith(PRESET_PREFIX_MAP[wt]):
            errors.append(f"Set '{tag}' weapon preset '{w_preset}' mismatches weapon_type '{wt}'")

        names = s.get("names", {})
        for slot in REQUIRED_SLOTS:
            nm = str(names.get(slot, "")).strip()
            if not nm:
                errors.append(f"Set '{tag}' missing name for slot '{slot}'")
            elif nm in seen_names:
                errors.append(f"Duplicate equipment piece name '{nm}' in set '{tag}'")
            else:
                seen_names.add(nm)

    if sets:
        counts = list(weapon_counts.values())
        if max(counts) - min(counts) > 1:
            errors.append(f"Weapon distribution unbalanced: {weapon_counts}")

    metrics = {
        "sets": len(sets),
        "pieces": len(sets) * 6,
        **{f"weapon_{k}": v for k, v in weapon_counts.items()},
    }
    return errors, metrics


def audit_toml_sync_and_binding(repo: Path) -> List[str]:
    errors: List[str] = []
    sync_script = repo / "scripts/sync_equipment_catalog.py"
    if not sync_script.is_file():
        errors.append(f"Missing sync script: {sync_script}")
    else:
        proc = subprocess.run(
            [sys.executable, str(sync_script), "--check"],
            cwd=str(repo),
            capture_output=True,
            text=True,
        )
        if proc.returncode != 0:
            errors.append(f"sync_equipment_catalog.py --check failed: {proc.stderr.strip() or proc.stdout.strip()}")

    eq_items_toml = repo / "crates/game-data/data/items/equipment_items.toml"
    if eq_items_toml.is_file():
        src = eq_items_toml.read_text(encoding="utf-8")
        line_cnt = len(src.splitlines())
        if line_cnt > ITEM_TOML_LIMIT:
            errors.append(f"equipment_items.toml has {line_cnt} lines (> {ITEM_TOML_LIMIT})")
        icon_pat = re.compile(r'icon_asset_id\s*=\s*"([^"]+)"')
        app_pat = re.compile(r'appearance_id\s*=\s*"([^"]+)"')
        checked = 0
        for line in src.splitlines():
            if line.lstrip().startswith("#") or "appearance_id" not in line:
                continue
            im = icon_pat.search(line)
            am = app_pat.search(line)
            if not im or not am or im.group(1) != am.group(1):
                errors.append(f"1:1 icon binding mismatch in equipment_items.toml: {line[:120]}")
            checked += 1
        if checked < 300:
            errors.append(f"Expected >= 300 equipment items in equipment_items.toml, found {checked}")
    else:
        errors.append(f"Missing {eq_items_toml}")

    return errors


def audit_fonts(repo: Path) -> Tuple[List[str], Dict[str, int]]:
    errors: List[str] = []
    rep_path = repo / "web-client/fonts/font_coverage_report.json"
    if not rep_path.is_file():
        return [f"Missing font report: {rep_path}"], {}

    rep = json.loads(rep_path.read_text(encoding="utf-8"))
    missing = int(rep.get("missing_count", -1))
    emoji = int(rep.get("ui_emoji_violations", -1))
    extra_gz = int(rep.get("extra_multi_font_gzip_bytes", rep.get("extra_fonts_gzip_bytes", 0)))
    if missing != 0:
        errors.append(f"Font coverage has {missing} missing glyphs")
    if emoji != 0:
        errors.append(f"Font report flagged {emoji} UI emoji violations")
    if extra_gz > EXTRA_FONT_BUDGET_BYTES:
        errors.append(f"Extra font gzip {extra_gz} B exceeds {EXTRA_FONT_BUDGET_BYTES} B budget")
    return errors, {"font_unique_chars": int(rep.get("repo_unique_chars", rep.get("unique_chars", 0))), "extra_fonts_gz": extra_gz}


def audit_code_hygiene(repo: Path) -> List[str]:
    errors: List[str] = []
    class_re = re.compile(r"^\s*(?:export\s+)?class\s+\w+", re.MULTILINE)

    for rel in OWNED_NEW_FILES:
        p = repo / rel
        if not p.is_file():
            errors.append(f"Expected file missing: {rel}")
            continue
        lines = len(p.read_text(encoding="utf-8").splitlines())
        if lines > 400:
            errors.append(f"New file exceeds 400 lines: {rel} ({lines} lines)")

    for rel in OWNED_ITERATED_FILES:
        p = repo / rel
        if not p.is_file():
            continue
        lines = len(p.read_text(encoding="utf-8").splitlines())
        if lines > 800:
            errors.append(f"Iterated file exceeds 800 lines: {rel} ({lines} lines)")

    for rel in FUNC_SCRIPT_FILES:
        p = repo / rel
        if p.is_file() and class_re.search(p.read_text(encoding="utf-8")):
            errors.append(f"Forbidden OOP class declaration found in {rel}")

    return errors


def run_audit(repo: Path, min_sets: int) -> int:
    errors: List[str] = []
    manifest_errs, metrics = audit_manifest(repo, min_sets)
    errors.extend(manifest_errs)
    errors.extend(audit_toml_sync_and_binding(repo))
    font_errs, font_metrics = audit_fonts(repo)
    errors.extend(font_errs)
    metrics.update(font_metrics)
    errors.extend(audit_code_hygiene(repo))

    summary = json.dumps({"ok": len(errors) == 0, "metrics": metrics, "errors": errors}, ensure_ascii=False, indent=2)
    print(summary)
    return 0 if not errors else 1


def main() -> int:
    parser = argparse.ArgumentParser(description="Audit 4-weapon, 52-set & 3D equipment icon pipeline")
    parser.add_argument("--repo", default=".", help="Path to repository root (default: .)")
    parser.add_argument("--min-sets", type=int, default=50, help="Minimum required complete equipment sets")
    args = parser.parse_args()
    return run_audit(Path(args.repo).resolve(), args.min_sets)


if __name__ == "__main__":
    raise SystemExit(main())
