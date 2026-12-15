#!/usr/bin/env python3
"""Pure-functional Equipment Catalog SSOT Generator & Drift Guard (0 `class`, <= 360 lines).

Reads `crates/game-data/data/equipment_sets_manifest.json` + `crates/game-data/data/equipment.toml`
and deterministically generates / checks:
  1. `crates/game-data/data/equipment_appearances.toml` (52+ sets × 6 slots = 312+ pieces)
  2. `crates/game-data/data/items/equipment_items.toml` (1:1 `icon_asset_id == appearance_id`)
  3. `crates/game-data/data/items/legacy_aliases.toml` (preserves non-equipment aliases + 1:1 `app_* -> eq_*`)
"""

from __future__ import annotations

import argparse
import json
import re
import sys
import tomllib
from collections import Counter
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
MANIFEST_PATH = REPO_ROOT / "crates/game-data/data/equipment_sets_manifest.json"
EQUIP_TOML_PATH = REPO_ROOT / "crates/game-data/data/equipment.toml"
APPEARANCES_TOML_PATH = REPO_ROOT / "crates/game-data/data/equipment_appearances.toml"
EQUIP_ITEMS_TOML_PATH = REPO_ROOT / "crates/game-data/data/items/equipment_items.toml"
LEGACY_ALIASES_TOML_PATH = REPO_ROOT / "crates/game-data/data/items/legacy_aliases.toml"

CANONICAL_SLOTS = ("armor", "helmet", "weapon", "belt", "boots", "necklace")
CANONICAL_WEAPON_TYPES = ("sword", "spear", "orb", "fan")
WEAPON_ZH = {"sword": "剑", "spear": "枪", "orb": "珠", "fan": "折扇"}
SLOT_SORT_BASE = {
    "weapon": 10000,
    "helmet": 10200,
    "armor": 10400,
    "necklace": 10600,
    "belt": 10800,
    "boots": 11000,
}
SLOT_MAT_COUNTS = {
    "armor": (3, 2),
    "helmet": (2, 1),
    "weapon": (3, 2),
    "belt": (2, 1),
    "boots": (2, 1),
    "necklace": (2, 1),
}
SLOT_ZH = {
    "armor": "铠甲",
    "helmet": "头冠",
    "weapon": "武器",
    "belt": "腰带",
    "boots": "战靴",
    "necklace": "项链",
}
VALID_PRESETS = {
    "armor": {
        "robe_flowing", "armor_heavy", "vestment_wide_sleeve", "warrior_flame",
        "tunic_martial", "gown_celestial", "armor_imperial", "robe_lotus", "coat_shadow",
    },
    "helmet": {
        "crown_jade", "helm_warlord", "diadem_thunder", "headband_phoenix",
        "hat_bamboo", "hairpin_frost", "crown_imperial", "crown_lotus", "circlet_star", "hood_shadow",
    },
    "weapon": {
        "sword_frost", "sword_heavy", "sword_celestial", "sword_ancient",
        "spear_dragon", "spear_halberd", "spear_thunder", "spear_jade",
        "orb_thunder", "orb_jade", "orb_celestial", "orb_lotus",
        "fan_bamboo", "fan_feather", "fan_iron", "fan_celestial",
    },
    "belt": {
        "belt_sash", "belt_plate", "belt_cord", "belt_flame",
        "belt_leather", "belt_ribbon", "belt_imperial", "belt_lotus",
    },
    "boots": {
        "boots_cloud", "boots_plate", "boots_thunder", "boots_flame",
        "boots_swift", "boots_silk", "boots_imperial", "boots_lotus",
    },
    "necklace": {
        "neck_ribbon", "neck_mirror", "neck_beads", "neck_collar",
        "neck_pendant", "neck_shawl", "neck_halo", "neck_talisman",
    },
}
HEX_RE = re.compile(r"^#[0-9A-Fa-f]{6}$")
EXTRA_WEAPON_ALIASES = [
    ("app_weapon_zixiao_orb", "eq_weapon_xuanlei_staff", "紫霄引雷灵珠可读别名映射到规范装备ID"),
    ("app_weapon_bingxue_orb", "eq_weapon_jishi_gourd", "昆仑悬壶灵珠可读别名映射到规范装备ID"),
]


def load_material_sources() -> dict[str, tuple[list[str], list[str]]]:
    data = tomllib.loads(EQUIP_TOML_PATH.read_text(encoding="utf-8"))
    out: dict[str, tuple[list[str], list[str]]] = {}
    for m in data.get("crafting_materials", []):
        out[m["id"]] = (list(m.get("source_maps", [])), list(m.get("source_activities", [])))
    return out


def piece_app_id(s: dict, slot: str) -> str:
    custom = s.get("custom_ids", {})
    if slot in custom:
        return custom[slot]
    prefix = "neck" if slot == "necklace" else slot
    return f"app_{prefix}_{s['style_tag']}"


def piece_item_id(app_id: str) -> str:
    if not app_id.startswith("app_"):
        raise ValueError(f"appearance_id must start with app_: {app_id}")
    return "eq_" + app_id[4:]


def slot_colors(s: dict, slot: str) -> tuple[str, str, str]:
    pri, sec, acc = s["colors"]
    if slot == "helmet":
        return (pri, sec, acc)
    if slot == "weapon":
        return (pri, sec, acc)
    if slot == "boots":
        return (pri, sec, acc)
    if slot == "necklace":
        return (sec if s["presets"]["necklace"] == "neck_shawl" else pri, sec, acc)
    return (pri, sec, acc)


def piece_description(s: dict, slot: str) -> str:
    wzh = WEAPON_ZH[s["weapon_type"]]
    szh = SLOT_ZH[slot]
    if slot == "weapon":
        return f"【{s['set_name']} · {wzh}】{s['theme']}，专属{wzh}系神兵外观。"
    return f"【{s['set_name']} · {szh}】{s['theme']}，同品定值专属3D外观。"


def validate_manifest(sets: list[dict], mat_sources: dict[str, tuple[list[str], list[str]]]) -> list[str]:
    errors: list[str] = []
    if len(sets) < 50:
        errors.append(f"Expected >= 50 equipment sets, got {len(sets)}")
    seen_tags, seen_set_names, seen_ids, seen_names, seen_palettes = set(), set(), set(), set(), set()
    wt_counts: Counter[str] = Counter()

    for idx, s in enumerate(sets):
        tag = s.get("style_tag", "")
        sname = s.get("set_name", "")
        wt = s.get("weapon_type", "")
        if not tag or tag in seen_tags:
            errors.append(f"Set #{idx} invalid/duplicate style_tag '{tag}'")
        seen_tags.add(tag)
        if not sname or sname in seen_set_names:
            errors.append(f"Set '{tag}' invalid/duplicate set_name '{sname}'")
        seen_set_names.add(sname)
        if wt not in CANONICAL_WEAPON_TYPES:
            errors.append(f"Set '{tag}' invalid weapon_type '{wt}' (must be sword/spear/orb/fan)")
        else:
            wt_counts[wt] += 1

        colors = s.get("colors", [])
        if len(colors) != 3 or not all(HEX_RE.match(c) for c in colors):
            errors.append(f"Set '{tag}' invalid 3-color hex palette: {colors}")
        else:
            tup = tuple(c.upper() for c in colors)
            if tup in seen_palettes:
                errors.append(f"Set '{tag}' duplicates 3-color palette {tup}")
            seen_palettes.add(tup)

        mats = s.get("mats", [])
        if len(mats) != 2 or any(m not in mat_sources for m in mats):
            errors.append(f"Set '{tag}' invalid crafting materials: {mats}")

        for slot in CANONICAL_SLOTS:
            preset = s.get("presets", {}).get(slot, "")
            if preset not in VALID_PRESETS[slot]:
                errors.append(f"Set '{tag}' slot '{slot}' invalid visual_preset '{preset}'")
            if slot == "weapon" and not preset.startswith(f"{wt}_"):
                errors.append(f"Set '{tag}' weapon preset '{preset}' mismatches weapon_type '{wt}'")
            aid = piece_app_id(s, slot)
            if aid in seen_ids:
                errors.append(f"Duplicate appearance_id '{aid}'")
            seen_ids.add(aid)
            nm = s.get("names", {}).get(slot, "")
            if not nm or nm in seen_names:
                errors.append(f"Blank/duplicate piece name '{nm}' for '{aid}'")
            seen_names.add(nm)

    for wt in CANONICAL_WEAPON_TYPES:
        if wt_counts[wt] < 10:
            errors.append(f"WeaponType '{wt}' under-represented: {wt_counts[wt]} sets (< 10)")
    return errors


def toml_escape(s: str) -> str:
    return s.replace("\\", "\\\\").replace('"', '\\"')


def slot_materials(s: dict, slot: str) -> list[dict]:
    cm = s.get("custom_mats", {})
    if slot in cm:
        return cm[slot]
    c1, c2 = SLOT_MAT_COUNTS[slot]
    m1, m2 = s["mats"]
    return [{"material_id": m1, "count": c1}, {"material_id": m2, "count": c2}]


def render_appearances_toml(sets: list[dict]) -> str:
    lines = [
        f"# {len(sets) * 6} Distinct Guofeng 3D Equipment Appearance Styles ({len(sets)} Sets x 6 Slots)",
        "# Canonical 4-archetype WeaponType lock: 剑 (sword) / 枪 (spear) / 珠 (orb) / 折扇 (fan).",
        "# Auto-generated from `equipment_sets_manifest.json` via `scripts/sync_equipment_catalog.py`.",
        "",
    ]
    for slot in CANONICAL_SLOTS:
        lines.append(f"# ==================== {SLOT_ZH[slot]} ({slot} · {len(sets)} 款) ====================")
        for s in sets:
            aid = piece_app_id(s, slot)
            pri, sec, acc = slot_colors(s, slot)
            reqs = slot_materials(s, slot)
            reqs_s = ", ".join(f'{{ material_id = "{r["material_id"]}", count = {r["count"]} }}' for r in reqs)
            lines.append("[[appearances]]")
            lines.append(f'id = "{aid}"')
            lines.append(f'slot = "{slot}"')
            lines.append(f'name = "{toml_escape(s["names"][slot])}"')
            lines.append(f'style_tag = "{s["style_tag"]}"')
            lines.append(f'set_name = "{toml_escape(s["set_name"])}"')
            if slot == "weapon":
                lines.append(f'weapon_type = "{s["weapon_type"]}"')
            lines.append(f'visual_preset = "{s["presets"][slot]}"')
            lines.append(f'primary_color = "{pri}"')
            lines.append(f'secondary_color = "{sec}"')
            lines.append(f'accent_color = "{acc}"')
            lines.append(f'required_materials = [{reqs_s}]')
            lines.append(f'description = "{toml_escape(piece_description(s, slot))}"')
            lines.append("")
    return "\n".join(lines)


def render_equipment_items_toml(
    sets: list[dict], mat_sources: dict[str, tuple[list[str], list[str]]]
) -> str:
    lines = [
        f"# 装备品类主字典（{len(sets)} 套 × 6 部位 = {len(sets) * 6} 件，1:1 绑定独立 appearance_id 程序化 3D 图标）",
        "# Auto-generated from `equipment_sets_manifest.json` via `scripts/sync_equipment_catalog.py`.",
        "",
        "items = [",
    ]
    for slot in ("weapon", "helmet", "armor", "necklace", "belt", "boots"):
        base = SLOT_SORT_BASE[slot]
        for idx, s in enumerate(sets, start=1):
            aid = piece_app_id(s, slot)
            iid = piece_item_id(aid)
            reqs = slot_materials(s, slot)
            smaps = sorted({mp for r in reqs for mp in mat_sources[r["material_id"]][0]})
            sacts = sorted({ac for r in reqs for ac in mat_sources[r["material_id"]][1]})
            smaps_s = ", ".join(f'"{x}"' for x in smaps)
            sacts_s = ", ".join(f'"{x}"' for x in sacts)
            w_note = f" · {WEAPON_ZH[s['weapon_type']]}系" if slot == "weapon" else ""
            lore = (
                f"套装「{s['set_name']}」（{s['faction']}{w_note}）专属锻造装备，"
                "同品同部位定值属性完全一致，唯一差异为3D外观与独立图标。"
            )
            desc = piece_description(s, slot)
            lines.append(
                f'  {{ id = "{iid}", name = "{toml_escape(s["names"][slot])}", '
                f'description = "{toml_escape(desc)}", lore = "{toml_escape(lore)}", '
                f'category = "equipment", sub_category = "{slot}", sort_order = {base + idx}, '
                f'storage_mode = "unique_instance", max_stack = 1, '
                f'trade_policy = {{ policy = "by_grade_bing_plus" }}, bind_policy = "unbound", '
                f'salvage_rule = {{ mode = "by_grade_equipment" }}, discardable = false, '
                f'war_epoch_sensitive = true, usable_context = "none", '
                f'icon_asset_id = "{aid}", source_maps = [{smaps_s}], '
                f'source_activities = [{sacts_s}], '
                f'domain_ref = {{ kind = "equipment", appearance_id = "{aid}", slot = "{slot}" }} }},'
            )
    lines.append("]")
    lines.append("")
    return "\n".join(lines)


def render_legacy_aliases_toml(sets: list[dict]) -> str:
    existing = tomllib.loads(LEGACY_ALIASES_TOML_PATH.read_text(encoding="utf-8"))
    non_eq = [a for a in existing.get("aliases", []) if not a["legacy_id"].startswith("app_")]
    lines = [
        "# XianItem 历史兼容别名映射表（仅用于旧存档/旧请求平滑迁移，业务核心唯一使用规范 ItemDefId）",
        "# Equipment `app_* -> eq_*` rows are auto-synced via `scripts/sync_equipment_catalog.py`.",
        "",
        "aliases = [",
    ]
    for a in non_eq:
        lines.append(
            f'  {{ legacy_id = "{a["legacy_id"]}", target_id = "{a["target_id"]}", note = "{toml_escape(a.get("note", ""))}" }},'
        )
    for slot in CANONICAL_SLOTS:
        for s in sets:
            aid = piece_app_id(s, slot)
            iid = piece_item_id(aid)
            lines.append(
                f'  {{ legacy_id = "{aid}", target_id = "{iid}", note = "装备外观ID映射至规范装备模板ID" }},'
            )
    for leg, tgt, note in EXTRA_WEAPON_ALIASES:
        lines.append(f'  {{ legacy_id = "{leg}", target_id = "{tgt}", note = "{note}" }},')
    lines.append("]")
    lines.append("")
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description="Sync/check 42 equipment catalog TOMLs from manifest.")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--write", action="store_true", help="Regenerate TOML files from manifest")
    mode.add_argument("--check", action="store_true", help="Verify TOML files match manifest with zero drift")
    args = parser.parse_args()

    manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
    sets = manifest.get("sets", [])
    mat_sources = load_material_sources()
    errors = validate_manifest(sets, mat_sources)
    if errors:
        for e in errors:
            print(f"[ERROR] {e}", file=sys.stderr)
        return 1

    expected = {
        APPEARANCES_TOML_PATH: render_appearances_toml(sets),
        EQUIP_ITEMS_TOML_PATH: render_equipment_items_toml(sets, mat_sources),
        LEGACY_ALIASES_TOML_PATH: render_legacy_aliases_toml(sets),
    }

    if args.write:
        for path, content in expected.items():
            path.write_text(content, encoding="utf-8")
        wt = Counter(s["weapon_type"] for s in sets)
        print(
            json.dumps(
                {
                    "status": "written",
                    "sets": len(sets),
                    "pieces": len(sets) * 6,
                    "weapon_counts": dict(wt),
                },
                ensure_ascii=False,
            )
        )
        return 0

    drifted = []
    for path, content in expected.items():
        cur = path.read_text(encoding="utf-8") if path.exists() else ""
        if cur != content:
            drifted.append(str(path.relative_to(REPO_ROOT)))
    if drifted:
        print(f"[DRIFT] Out-of-sync files (run --write): {', '.join(drifted)}", file=sys.stderr)
        return 2
    wt = Counter(s["weapon_type"] for s in sets)
    print(
        json.dumps(
            {
                "status": "ok",
                "sets": len(sets),
                "pieces": len(sets) * 6,
                "weapon_counts": dict(wt),
            },
            ensure_ascii=False,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
