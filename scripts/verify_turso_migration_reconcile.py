#!/usr/bin/env python3
"""Pure-functional isolated Turso + Schema v7 hot-backup & 13-category reconciliation script.

Safety contract:
- NEVER opens `--source` read-write or mutates any live database file.
- Always copies `--source` (+ companion `-wal`/`-shm`) into an isolated temporary directory,
  creates a clean atomic SQLite backup snapshot via `sqlite3.Connection.backup`, computes exact
  per-character 13-asset checksums, and reconciles zero-diff conservation.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import sqlite3
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def copy_sqlite_bundle(src: Path, dst_dir: Path, name: str) -> Path:
    dst = dst_dir / name
    shutil.copy2(src, dst)
    for suffix in ("-wal", "-shm"):
        companion = Path(f"{src}{suffix}")
        if companion.exists():
            shutil.copy2(companion, Path(f"{dst}{suffix}"))
    return dst


def make_clean_hot_backup(src_copy: Path, backup_dst: Path) -> None:
    src_con = sqlite3.connect(str(src_copy))
    dst_con = sqlite3.connect(str(backup_dst))
    try:
        src_con.backup(dst_con)
    finally:
        dst_con.close()
        src_con.close()


def table_exists(cur: sqlite3.Cursor, table: str) -> bool:
    row = cur.execute(
        "SELECT COUNT(1) FROM sqlite_master WHERE type = 'table' AND name = ?", (table,)
    ).fetchone()
    return bool(row and row[0] > 0)


def col_exists(cur: sqlite3.Cursor, table: str, col: str) -> bool:
    rows = cur.execute(f"PRAGMA table_info({table})").fetchall()
    return any(r[1] == col for r in rows)


def scalar_i64(cur: sqlite3.Cursor, sql: str, cid: int) -> int:
    row = cur.execute(sql, (cid,)).fetchone()
    return int(row[0]) if row and row[0] is not None else 0


def audit_sqlite_snapshot(db_path: Path) -> dict[str, Any]:
    con = sqlite3.connect(str(db_path))
    try:
        cur = con.cursor()
        integrity = [r[0] for r in cur.execute("PRAGMA integrity_check").fetchall()]
        migrations = (
            [r[0] for r in cur.execute("SELECT version FROM schema_migrations ORDER BY version").fetchall()]
            if table_exists(cur, "schema_migrations")
            else []
        )
        has_dust = col_exists(cur, "characters", "salvage_dust")
        has_jade = col_exists(cur, "characters", "spirit_anchor_jades")
        has_burn = col_exists(cur, "characters", "burn_renewal_elixirs")
        has_wash = col_exists(cur, "characters", "wash_pills")
        has_pill = col_exists(cur, "characters", "pet_upgrade_pills")
        has_inv_stacks = table_exists(cur, "inventory_stacks")
        has_mats = table_exists(cur, "character_materials")
        has_books = table_exists(cur, "character_pet_books")
        has_v7_stacks = table_exists(cur, "character_inventory_stacks")

        chars: dict[str, dict[str, int]] = {}
        for cid, silver in cur.execute("SELECT char_id, silver FROM characters ORDER BY char_id").fetchall():
            rec = {
                "silver": int(silver),
                "equipment": scalar_i64(cur, "SELECT COUNT(1) FROM items_equipment WHERE owner_char_id = ?", cid),
                "artifacts": scalar_i64(cur, "SELECT COUNT(1) FROM character_artifacts WHERE owner_char_id = ?", cid),
                "artifact_charges": scalar_i64(cur, "SELECT COALESCE(SUM(charges), 0) FROM character_artifacts WHERE owner_char_id = ?", cid),
                "pets": scalar_i64(cur, "SELECT COUNT(1) FROM character_pets WHERE owner_char_id = ?", cid),
                "gems": scalar_i64(cur, "SELECT COALESCE(SUM(count), 0) FROM inventory_stacks WHERE owner_char_id = ? AND item_kind = 'gem'", cid) if has_inv_stacks else 0,
                "enlightenment_stones": scalar_i64(cur, "SELECT COALESCE(SUM(count), 0) FROM inventory_stacks WHERE owner_char_id = ? AND item_kind = 'enlightenment_stone'", cid) if has_inv_stacks else 0,
                "medicines": scalar_i64(cur, "SELECT COALESCE(SUM(count), 0) FROM inventory_stacks WHERE owner_char_id = ? AND item_kind = 'medicine'", cid) if has_inv_stacks else 0,
                "crafting_materials": scalar_i64(cur, "SELECT COALESCE(SUM(count), 0) FROM character_materials WHERE owner_char_id = ?", cid) if has_mats else 0,
                "pet_skill_books": scalar_i64(cur, "SELECT COALESCE(SUM(count), 0) FROM character_pet_books WHERE char_id = ?", cid) if has_books else 0,
                "salvage_dust": scalar_i64(cur, "SELECT COALESCE(salvage_dust, 0) FROM characters WHERE char_id = ?", cid) if has_dust else 0,
                "spirit_anchor_jades": scalar_i64(cur, "SELECT COALESCE(spirit_anchor_jades, 0) FROM characters WHERE char_id = ?", cid) if has_jade else 0,
                "burn_renewal_elixirs": scalar_i64(cur, "SELECT COALESCE(burn_renewal_elixirs, 0) FROM characters WHERE char_id = ?", cid) if has_burn else 0,
                "wash_pills": scalar_i64(cur, "SELECT COALESCE(wash_pills, 0) FROM characters WHERE char_id = ?", cid) if has_wash else 0,
                "pet_upgrade_pills": scalar_i64(cur, "SELECT COALESCE(pet_upgrade_pills, 0) FROM characters WHERE char_id = ?", cid) if has_pill else 0,
            }
            rec["legacy_stack_total"] = (
                rec["gems"]
                + rec["enlightenment_stones"]
                + rec["medicines"]
                + rec["crafting_materials"]
                + rec["pet_skill_books"]
                + rec["salvage_dust"]
                + rec["spirit_anchor_jades"]
                + rec["burn_renewal_elixirs"]
                + rec["wash_pills"]
                + rec["pet_upgrade_pills"]
            )
            if has_v7_stacks:
                rec["unified_v7_stack_total"] = scalar_i64(
                    cur, "SELECT COALESCE(SUM(count), 0) FROM character_inventory_stacks WHERE owner_char_id = ?", cid
                )
            chars[str(cid)] = rec

        return {
            "integrity_ok": integrity == ["ok"],
            "integrity_messages": integrity,
            "schema_migrations": migrations,
            "characters_count": len(chars),
            "characters": chars,
        }
    finally:
        con.close()


def diff_audits(pre: dict[str, Any], post: dict[str, Any]) -> list[str]:
    diffs: list[str] = []
    if set(pre["characters"].keys()) != set(post["characters"].keys()):
        diffs.append("character id set mismatch")
        return diffs
    for cid, p_rec in pre["characters"].items():
        q_rec = post["characters"][cid]
        for key, val in p_rec.items():
            if key == "unified_v7_stack_total":
                continue
            if q_rec.get(key) != val:
                diffs.append(f"char {cid} field {key}: pre={val} post={q_rec.get(key)}")
        if "unified_v7_stack_total" in q_rec and q_rec["unified_v7_stack_total"] != p_rec["legacy_stack_total"]:
            diffs.append(
                f"char {cid} v7 stack conservation: expected={p_rec['legacy_stack_total']} actual={q_rec['unified_v7_stack_total']}"
            )
    return diffs


def run_turso_rust_drill(repo_root: Path) -> int:
    proc = subprocess.run(
        [
            "cargo",
            "test",
            "--manifest-path",
            str(repo_root / "Cargo.toml"),
            "-p",
            "game-server",
            "--test",
            "turso_prod_migration_reconcile",
            "--test",
            "turso_50_restart_stress",
            "--offline",
        ],
        capture_output=True,
        text=True,
    )
    if proc.returncode != 0:
        sys.stderr.write(proc.stdout + proc.stderr)
    return proc.returncode


def main() -> int:
    parser = argparse.ArgumentParser(description="Isolated Turso + Schema v7 migration reconciliation drill")
    parser.add_argument(
        "--source",
        default="backups/pre_turso_20261212/xianmeng.sqlite",
        help="Read-only source legacy SQLite archive (never modified)",
    )
    parser.add_argument("--migrated", default="", help="Optional post-migration WAL SQLite copy to reconcile against")
    parser.add_argument("--run-rust-drill", action="store_true", help="Also run Rust Turso migration + 50-restart stress test")
    args = parser.parse_args()

    repo_root = Path(__file__).resolve().parent.parent
    src_path = Path(args.source)
    if not src_path.is_absolute():
        src_path = repo_root / src_path
    if not src_path.exists():
        print(json.dumps({"ok": False, "error": f"source not found: {src_path}"}, ensure_ascii=False))
        return 2

    with tempfile.TemporaryDirectory(prefix="xianmeng_reconcile_") as td_str:
        td = Path(td_str)
        src_copy = copy_sqlite_bundle(src_path, td, "src_copy.sqlite")
        clean_backup = td / "clean_hot_backup.sqlite"
        make_clean_hot_backup(src_copy, clean_backup)
        pre_audit = audit_sqlite_snapshot(clean_backup)
        result: dict[str, Any] = {
            "ok": pre_audit["integrity_ok"],
            "source_readonly": str(src_path),
            "hot_backup_sha256": sha256_file(clean_backup),
            "pre_migration": pre_audit,
            "diffs": [],
        }
        if args.migrated:
            mig_src = Path(args.migrated)
            if not mig_src.is_absolute():
                mig_src = repo_root / mig_src
            mig_copy = copy_sqlite_bundle(mig_src, td, "mig_copy.sqlite")
            post_audit = audit_sqlite_snapshot(mig_copy)
            diffs = diff_audits(pre_audit, post_audit)
            result["post_migration"] = post_audit
            result["diffs"] = diffs
            result["ok"] = result["ok"] and post_audit["integrity_ok"] and len(diffs) == 0

        if args.run_rust_drill:
            rc = run_turso_rust_drill(repo_root)
            result["rust_turso_50_restart_drill_ok"] = rc == 0
            result["ok"] = result["ok"] and rc == 0

        print(json.dumps(result, ensure_ascii=False, indent=2))
        return 0 if result["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
