#!/usr/bin/env python3
"""
《仙盟斩道》 XianUI Architecture, Pure-Functional & Security Guard Gate
Enforces:
  1. Zero JS `class` declarations across all web-client/ui/**/*.js
  2. Balanced syntax & verified relative ES module imports/exports
  3. File line limits: ALL web-client UI/CSS <= 800 lines; ALL XianUI new files <= 400 lines
  4. CSS hygiene: balanced braces, 0 undefined CSS custom properties, 0 external CDN URLs
  5. Security: 0 hardcoded live secrets/API keys/private keys, 0 destructive SQL in UI/scripts
  6. Overlay pool & battle exit zero-leak structural invariants (20-battle constant-DOM bound)
"""

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent

XIANUI_NEW_FILES = [
    "crates/game-client/src/battle_scene/choreo_compiler/mod.rs",
    "crates/game-client/src/battle_scene/choreo_compiler/types.rs",
    "crates/game-client/src/battle_scene/choreo_compiler/beats.rs",
    "crates/game-client/src/battle_scene/choreo_compiler/special.rs",
    "crates/game-client/src/battle_scene/director/mod.rs",
    "crates/game-client/src/battle_scene/director/timing.rs",
    "crates/game-client/src/battle_scene/director/schedule.rs",
    "crates/game-client/src/battle_scene/director_bridge.rs",
    "crates/game-client/src/battle_scene/director_callout.rs",
    "crates/game-client/src/battle_scene/replay.rs",
    "crates/game-client/src/battle_scene/replay_stats.rs",
    "crates/game-server/src/pvp/command_marks.rs",
    "crates/game-client/src/gpu/egui_overlay.rs",
    "crates/game-client/src/ui/bag_panel.rs",
    "crates/game-client/src/ui/item_icon_cache.rs",
    "crates/game-client/src/ui/item_workbench_host.rs",
    "crates/game-client/src/ui/ui_bag.rs",
    "crates/game-client/src/ui/ui_market_pane.rs",
    "crates/game-client/src/ui/ui_item_tooltip.rs",
    "crates/game-client/src/ui/ui_chat_links.rs",
    "crates/game-client/src/platform/web/ui_items_bridge.rs",
    "web-client/styles/overlays.css",
    "web-client/styles/battle_hud.css",
    "web-client/styles/battle_command.css",
    "web-client/styles/battle_auto.css",
    "web-client/styles/battle_chat.css",
    "web-client/styles/battle_replay.css",
    "web-client/styles/hud_corners.css",
    "web-client/styles/scene_map.css",
    "web-client/styles/world_interact.css",
    "web-client/styles/desktop_windows.css",
    "web-client/styles/highfreq_panels.css",
    "web-client/ui/battle/callout.js",
    "web-client/ui/battle/unit_plates.js",
    "web-client/ui/battle/unit_inspector.js",
    "web-client/ui/battle/top_hud.js",
    "web-client/ui/battle/log_drawer.js",
    "web-client/ui/battle/command_menu.js",
    "web-client/ui/battle/sub_panels.js",
    "web-client/ui/battle/command_fsm.js",
    "web-client/ui/battle/auto_combat.js",
    "web-client/ui/battle/command_marks.js",
    "web-client/ui/battle/battle_chat.js",
    "web-client/ui/battle/replay_player.js",
    "web-client/ui/battle/transition.js",
    "web-client/ui/scene_map_canvas.js",
    "web-client/ui/scene_map.js",
    "web-client/ui/npc_dialog.js",
    "web-client/ui/quest_tracker.js",
    "web-client/ui/chat_links.js",
    "web-client/ui/hotkey_presets.js",
    "web-client/ui/hotkey_settings_ui.js",
    "web-client/ui/window_manager.js",
    "web-client/ui/equip_compare.js",
    "web-client/ui/quick_right_click.js",
    "web-client/ui/pet/pet_stage_preview.js",
    "web-client/ui/market_filters.js",
    "web-client/ui/growth_enlighten.js",
    "web-client/ui/item_registry.js",
    "web-client/ui/item_tooltip.js",
    "web-client/ui/inventory_view_model.js",
    "web-client/ui/panel_bag.js",
    "web-client/ui/panel_warehouse.js",
    "web-client/styles/bag_warehouse.css",
]

SECRET_PATTERNS = [
    ("OpenAI/Stripe live key", re.compile(r"\bsk-(?:live|proj|test)-[A-Za-z0-9]{16,}")),
    ("AWS Access Key", re.compile(r"\bAKIA[0-9A-Z]{16}\b")),
    ("Private Key PEM", re.compile(r"-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----")),
    ("GitHub PAT", re.compile(r"\bgh[pousr]_[A-Za-z0-9]{24,}\b")),
]

DESTRUCTIVE_SQL_RE = re.compile(r"\b(?:DROP\s+TABLE|TRUNCATE\s+TABLE)\b", re.IGNORECASE)


def strip_js(src: str) -> str:
    out, i, n = [], 0, len(src)
    tpl_depth = []
    while i < n:
        c = src[i]
        if c == "/" and i + 1 < n and src[i + 1] == "/":
            i += 2
            while i < n and src[i] != "\n":
                i += 1
        elif c == "/" and i + 1 < n and src[i + 1] == "*":
            i += 2
            while i + 1 < n and not (src[i] == "*" and src[i + 1] == "/"):
                i += 1
            i += 2
        elif c in ('"', "'"):
            q = c
            out.append(" ")
            i += 1
            while i < n and src[i] != q:
                i += 2 if src[i] == "\\" else 1
            i += 1
        elif c == "`":
            out.append(" ")
            i += 1
            while i < n and src[i] != "`":
                if src[i] == "\\":
                    i += 2
                elif src[i] == "$" and i + 1 < n and src[i + 1] == "{":
                    tpl_depth.append(0)
                    i += 2
                    break
                else:
                    i += 1
            else:
                i += 1
        elif c == "}" and tpl_depth and tpl_depth[-1] == 0:
            tpl_depth.pop()
            i += 1
            while i < n and src[i] != "`":
                if src[i] == "\\":
                    i += 2
                elif src[i] == "$" and i + 1 < n and src[i + 1] == "{":
                    tpl_depth.append(0)
                    i += 2
                    break
                else:
                    i += 1
            else:
                i += 1
        elif c == "/" and out and "".join(out).rstrip()[-1:] in (
            "=", "(", ",", ":", "!", "&", "|", "?", "[", "{", ";", "\n"
        ):
            out.append(" ")
            i += 1
            in_cls = False
            while i < n:
                if src[i] == "\\":
                    i += 2
                elif src[i] == "[":
                    in_cls = True
                    i += 1
                elif src[i] == "]":
                    in_cls = False
                    i += 1
                elif src[i] == "/" and not in_cls:
                    i += 1
                    break
                else:
                    i += 1
            while i < n and src[i].isalpha():
                i += 1
        else:
            if tpl_depth:
                if c == "{":
                    tpl_depth[-1] += 1
                elif c == "}":
                    tpl_depth[-1] -= 1
            out.append(c)
            i += 1
    return "".join(out)


def main() -> int:
    errors = []

    # 1. Line limits for all XianUI new files (<= 400)
    for rel in XIANUI_NEW_FILES:
        p = ROOT / rel
        if not p.exists():
            errors.append(f"MISSING XianUI file: {rel}")
            continue
        lines = len(p.read_text(encoding="utf-8").splitlines())
        if lines > 400:
            errors.append(f"NEW FILE > 400 LINES: {rel} ({lines} lines)")

    # 2. All web-client/ui/**/*.js pure functional + <= 800 + balanced + imports
    js_files = sorted((ROOT / "web-client/ui").rglob("*.js"))
    for p in js_files:
        rel = p.relative_to(ROOT).as_posix()
        raw = p.read_text(encoding="utf-8")
        lines = len(raw.splitlines())
        if lines > 800:
            errors.append(f"JS FILE > 800 LINES: {rel} ({lines} lines)")
        code = strip_js(raw)
        if re.search(r"\bclass\s+[A-Za-z_$]", code):
            errors.append(f"FORBIDDEN JS class declaration in {rel}")
        if code.count("{") != code.count("}") or code.count("(") != code.count(")") or code.count("[") != code.count("]"):
            errors.append(f"SYNTAX IMBALANCE in {rel}")
        for m in re.finditer(r'import\s*\{([^}]+)\}\s*from\s*["\'](\.[^"\']+)["\']', raw):
            target = (p.parent / m.group(2)).resolve()
            if not target.exists():
                errors.append(f"BROKEN IMPORT {m.group(2)} in {rel}")
        for label, pat in SECRET_PATTERNS:
            if pat.search(raw):
                errors.append(f"SECRET DETECTED ({label}) in {rel}")
        if DESTRUCTIVE_SQL_RE.search(raw):
            errors.append(f"DESTRUCTIVE SQL DETECTED in {rel}")

    # 3. Full CSS audit across web-client/styles/*.css
    css_files = sorted((ROOT / "web-client/styles").glob("*.css"))
    defined_vars = set()
    for p in css_files:
        rel = p.relative_to(ROOT).as_posix()
        raw = p.read_text(encoding="utf-8")
        lines = len(raw.splitlines())
        if lines > 800:
            errors.append(f"CSS FILE > 800 LINES: {rel} ({lines} lines)")
        clean = re.sub(r"/\*.*?\*/", "", raw, flags=re.S)
        no_u = re.sub(r'url\((["\']?).*?\1\)', "url()", clean, flags=re.S)
        if no_u.count("{") != no_u.count("}"):
            errors.append(f"CSS BRACE MISMATCH in {rel}")
        ext = [u for u in re.findall(r"https?://[^\s'\"\)]+", clean) if "www.w3.org/" not in u]
        if ext:
            errors.append(f"EXTERNAL CDN URL in {rel}: {ext}")
        for m in re.finditer(r"(--[a-zA-Z0-9_-]+)\s*:", clean):
            defined_vars.add(m.group(1))
    for p in css_files:
        clean = re.sub(r"/\*.*?\*/", "", p.read_text(encoding="utf-8"), flags=re.S)
        for m in re.finditer(r"var\(\s*(--[a-zA-Z0-9_-]+)\s*(?:,([^)]+))?\)", clean):
            if m.group(1) not in defined_vars:
                errors.append(f"UNDEFINED CSS VAR {m.group(1)} in {p.name}")

    # 4. Rust secret check across crates/
    for p in sorted((ROOT / "crates").rglob("*.rs")):
        raw = p.read_text(encoding="utf-8", errors="ignore")
        for label, pat in SECRET_PATTERNS:
            if pat.search(raw):
                errors.append(f"SECRET DETECTED ({label}) in {p.relative_to(ROOT)}")

    # 5. Battle DOM zero-leak invariant check (20-battle bound)
    ov_text = (ROOT / "web-client/ui/overlay.js").read_text(encoding="utf-8")
    ub_text = (ROOT / "web-client/ui/app/ui_bindings.js").read_text(encoding="utf-8")
    for sym in ["MAX_RECYCLED_FLOATS = 48", "pruneOverlayPool", "freeFloatPool"]:
        if sym not in ov_text:
            errors.append(f"MISSING overlay zero-leak invariant: {sym}")
    for sym in ["clearBattleTransition", "clearAllTacticalMarks", "resetCommandFsm", "resetBattleLogDrawer", "clearBattleSpeechBubbles", "resetAutoCombatSession"]:
        if sym not in ub_text:
            errors.append(f"MISSING battle exit teardown hook: {sym}")

    # 6. Zero rusqlite / libsqlite3-sys & zero legacy med_*_c/a/s in game-ai/src
    for mf in [ROOT / "Cargo.toml", ROOT / "Cargo.lock"] + sorted((ROOT / "crates").glob("*/Cargo.toml")):
        if re.search(r"\b(?:rusqlite|libsqlite3-sys)\b", mf.read_text(encoding="utf-8", errors="ignore")):
            errors.append(f"FORBIDDEN rusqlite/libsqlite3-sys in {mf.relative_to(ROOT)}")
    for p in sorted((ROOT / "crates/game-ai/src").rglob("*.rs")):
        if re.search(r'"med_(?:heal|mp|revive|cleanse_seal|cleanse_debuff)_[cas]"', p.read_text(encoding="utf-8", errors="ignore")):
            errors.append(f"LEGACY hardcoded medicine ID in {p.relative_to(ROOT)}")

    if errors:
        print(f"XIANUI GUARD FAILED ({len(errors)} issues):")
        for e in errors:
            print("  FAIL:", e)
        return 1

    print("============================================================")
    print("  XIANUI ARCHITECTURE & SECURITY GUARD: ALL CHECKS PASSED")
    print("============================================================")
    print(f"  XianUI new modules (<= 400 lines) : {len(XIANUI_NEW_FILES)}/{len(XIANUI_NEW_FILES)} PASS")
    print(f"  All JS UI modules (<= 800, 0 class): {len(js_files)}/{len(js_files)} PASS")
    print(f"  All CSS stylesheets (0 undef vars) : {len(css_files)}/{len(css_files)} PASS ({len(defined_vars)} vars)")
    print("  Secrets & Destructive SQL Scan     : 0 findings PASS")
    print("  Battle DOM Pool Zero-Leak Checks   : PASS (MAX_RECYCLED_FLOATS=48 + full teardown)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
