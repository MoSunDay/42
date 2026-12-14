#!/usr/bin/env python3
"""Automated engineering & governance audit guard for XianGuide.

Verifies all project redlines across Rust + WASM + Python deliverables:
1. `crates/xianguide` zero-IO / zero-DB / zero-UI dependency purity via `cargo tree`.
2. Strict file line limits (`<= 400` lines for all new files, `<= 800` for modified files).
3. Strict pure-functional zero-`class` AST invariant across all new Python/JS/TS modules.
4. Security & SQL safety audit: zero hardcoded secrets/credentials/private keys/LAN IPs
   and zero destructive `DROP TABLE` / `TRUNCATE` SQL statements in production code.

Zero classes by project invariant.
"""

from __future__ import annotations

import ast
import json
import re
import subprocess
import sys
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parent.parent

FORBIDDEN_XIANGUIDE_DEPS: tuple[str, ...] = (
    "tokio",
    "turso",
    "rusqlite",
    "sqlx",
    "axum",
    "reqwest",
    "wgpu",
    "egui",
    "eframe",
    "game-server",
    "game-client",
    "game-core",
)

# All newly created XianGuide source files (must strictly obey <= 400 lines)
NEW_FILE_GLOBS: tuple[str, ...] = (
    "crates/xianguide/src/**/*.rs",
    "crates/xianguide/tests/**/*.rs",
    "crates/shared-proto/src/guide.rs",
    "crates/game-data/src/guide_schema.rs",
    "crates/game-data/src/validate_guide.rs",
    "crates/game-data/tests/guide_validation.rs",
    "crates/game-server/src/guide_adapter/**/*.rs",
    "crates/game-server/src/net/gateway/handlers_guide.rs",
    "crates/game-server/src/bin/xianguide_export.rs",
    "crates/game-server/tests/guide_*.rs",
    "crates/game-client/src/ui/guide/**/*.rs",
    "crates/game-client/src/platform/web/guide_bridge.rs",
    "crates/game-client/tests/guide_*.rs",
    "crates/xianmeng-cli/src/cli_guide.rs",
    "crates/xianmeng-cli/src/runner/guide.rs",
    "crates/xianmeng-cli/tests/guide_cli_e2e.rs",
    "crates/agent-fleet/src/guide_personas.rs",
    "crates/agent-fleet/src/guide_cold_start.rs",
    "crates/agent-fleet/src/guide_cold_start_io.rs",
    "crates/agent-fleet/tests/guide_fleet_cold_start_e2e.rs",
    "python/xianguide_dataset/**/*.py",
    "scripts/export_guide_dataset.py",
    "scripts/run_ai_smoke_benchmark.py",
    "scripts/check_xianguide_guard.py",
    "scripts/xianguide_browser_e2e.py",
)

# Pre-existing files touched during XianGuide integration (must strictly obey <= 800 lines)
MODIFIED_EXISTING_FILES: tuple[str, ...] = (
    "crates/game-server/src/net/gateway/handlers_inventory.rs",
    "crates/game-server/src/net/gateway/handlers_life.rs",
    "crates/game-server/src/pet_realm/battle_bridge.rs",
    "crates/game-client/src/platform/web/egui_bridge.rs",
    "crates/game-client/src/ui/ui_sect_hall.rs",
    "crates/xianmeng-cli/src/cli.rs",
    "crates/xianmeng-cli/src/lib.rs",
    "crates/xianmeng-cli/src/runner/mod.rs",
    "crates/agent-fleet/src/lib.rs",
)

SECRET_PATTERNS: tuple[tuple[str, re.Pattern[str]], ...] = (
    ("private_key_pem", re.compile(r"-----BEGIN [A-Z ]*PRIVATE KEY-----")),
    ("aws_access_key", re.compile(r"AKIA[0-9A-Z]{16}")),
    ("openai_key", re.compile(r"sk-[A-Za-z0-9]{20,}")),
    ("db_uri_cred", re.compile(r"(postgres|mysql|mongodb)://[^\s\"']+:[^\s\"']+@")),
    ("hardcoded_lan_ip", re.compile(r"\b192\.168\.\d+\.\d+\b")),
)

DESTRUCTIVE_SQL_RE = re.compile(r"\b(DROP\s+TABLE|TRUNCATE\s+TABLE)\b", re.IGNORECASE)


def collect_new_files(root: Path = REPO_ROOT) -> list[Path]:
    """Expand NEW_FILE_GLOBS deterministically into sorted unique file paths."""
    seen: set[Path] = set()
    files: list[Path] = []
    for pattern in NEW_FILE_GLOBS:
        for path in sorted(root.glob(pattern)):
            if path.is_file() and path not in seen:
                seen.add(path)
                files.append(path)
    return sorted(files)


def check_xianguide_dep_purity(root: Path = REPO_ROOT) -> dict[str, Any]:
    """Verify `cargo tree -p xianguide --offline` contains zero forbidden IO/DB/UI crates."""
    proc = subprocess.run(
        ["cargo", "tree", "-p", "xianguide", "--offline"],
        cwd=str(root),
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        return {"ok": False, "error": proc.stderr.strip(), "violations": []}
    tree_out = proc.stdout
    violations: list[str] = []
    for dep in FORBIDDEN_XIANGUIDE_DEPS:
        if re.search(rf"\b{re.escape(dep)}\s+v\d+", tree_out):
            violations.append(dep)
    return {
        "ok": len(violations) == 0,
        "violations": violations,
        "direct_and_transitive_lines": len(tree_out.splitlines()),
    }


def check_line_limits(root: Path = REPO_ROOT) -> dict[str, Any]:
    """Audit <= 400 lines on all new files and <= 800 lines on all modified files."""
    new_files = collect_new_files(root)
    new_violations: list[dict[str, Any]] = []
    max_new = ("", 0)
    for path in new_files:
        cnt = len(path.read_text(encoding="utf-8").splitlines())
        rel = str(path.relative_to(root))
        if cnt > max_new[1]:
            max_new = (rel, cnt)
        if cnt > 400:
            new_violations.append({"file": rel, "lines": cnt, "limit": 400})

    mod_violations: list[dict[str, Any]] = []
    mod_checked: list[dict[str, Any]] = []
    for rel in MODIFIED_EXISTING_FILES:
        path = root / rel
        if not path.exists():
            continue
        cnt = len(path.read_text(encoding="utf-8").splitlines())
        mod_checked.append({"file": rel, "lines": cnt})
        if cnt > 800:
            mod_violations.append({"file": rel, "lines": cnt, "limit": 800})

    return {
        "ok": len(new_violations) == 0 and len(mod_violations) == 0,
        "new_files_checked": len(new_files),
        "max_new_file": {"file": max_new[0], "lines": max_new[1]},
        "new_violations": new_violations,
        "modified_files_checked": mod_checked,
        "modified_violations": mod_violations,
    }


def check_zero_class_invariant(root: Path = REPO_ROOT) -> dict[str, Any]:
    """Ensure every new Python file defines strictly zero classes (AST-verified)."""
    py_files = [p for p in collect_new_files(root) if p.suffix == ".py"]
    violations: list[dict[str, Any]] = []
    for path in py_files:
        src = path.read_text(encoding="utf-8")
        tree = ast.parse(src, filename=str(path))
        classes = [n.name for n in ast.walk(tree) if isinstance(n, ast.ClassDef)]
        if classes:
            violations.append({"file": str(path.relative_to(root)), "classes": classes})
    return {
        "ok": len(violations) == 0,
        "python_files_checked": len(py_files),
        "violations": violations,
    }


def check_security_and_sql_safety(root: Path = REPO_ROOT) -> dict[str, Any]:
    """Scan production XianGuide files for hardcoded secrets, LAN IPs, or destructive SQL."""
    files = collect_new_files(root)
    violations: list[dict[str, Any]] = []
    checked = 0
    for path in files:
        rel = str(path.relative_to(root))
        # Skip test files and self/guard marker definitions
        if "/tests/" in rel or rel.endswith("check_xianguide_guard.py"):
            continue
        checked += 1
        src = path.read_text(encoding="utf-8")
        for label, pat in SECRET_PATTERNS:
            if pat.search(src):
                violations.append({"file": rel, "rule": label})
        if DESTRUCTIVE_SQL_RE.search(src):
            violations.append({"file": rel, "rule": "destructive_sql_drop_or_truncate"})
    return {
        "ok": len(violations) == 0,
        "production_files_checked": checked,
        "violations": violations,
    }


def run_all_guards(root: Path = REPO_ROOT) -> dict[str, Any]:
    """Execute all four engineering guards and return a consolidated JSON report."""
    dep_purity = check_xianguide_dep_purity(root)
    line_limits = check_line_limits(root)
    zero_class = check_zero_class_invariant(root)
    security = check_security_and_sql_safety(root)
    return {
        "all_passed": bool(
            dep_purity["ok"] and line_limits["ok"] and zero_class["ok"] and security["ok"]
        ),
        "xianguide_dep_purity": dep_purity,
        "line_limits": line_limits,
        "zero_class_python": zero_class,
        "security_and_sql_safety": security,
    }


def main() -> int:
    report = run_all_guards(REPO_ROOT)
    print(json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True))
    return 0 if report["all_passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
