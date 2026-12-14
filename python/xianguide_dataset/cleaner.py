"""Pure-functional data cleaning, xian-shield risk filtering, blind-skip detection,
deduplication, and PII redline guardrails for XianGuide telemetry datasets.

Zero classes: every operation is a pure function returning new collections and reports.
"""

from __future__ import annotations

import json
from collections import defaultdict
from typing import Any, Callable, Iterable

FORBIDDEN_PII_MARKERS: tuple[str, ...] = (
    "password",
    "passwd",
    "session_token",
    "auth_token",
    "access_token",
    "bearer ",
    "private_key",
    "-----begin ",
    "api_key",
    "secret_key",
    "username",
    "account_name",
    "char_name",
    "192.168.",
    "127.0.0.1",
    "10.0.",
    "172.16.",
    "localhost:",
    "postgres://",
    "mysql://",
    "sqlite://",
    "turso://",
)

FORBIDDEN_PII_KEYS: frozenset[str] = frozenset(
    {
        "username",
        "password",
        "passwd",
        "token",
        "session_token",
        "auth_token",
        "account_id",
        "account_name",
        "char_name",
        "ip",
        "client_ip",
        "email",
    }
)

RISK_QUALITY_FLAGS: frozenset[str] = frozenset(
    {"bot_flagged", "risk_flagged", "shield_rejected", "corrupted"}
)


def contains_forbidden_pii(text: str) -> bool:
    """Return True if text contains any forbidden PII, secret, DB URI, or LAN IP marker."""
    lower = text.lower()
    return any(marker in lower for marker in FORBIDDEN_PII_MARKERS)


def scrub_pii_from_obj(obj: Any) -> Any:
    """Recursively strip forbidden PII/credential keys from arbitrary JSON-like objects."""
    if isinstance(obj, dict):
        cleaned: dict[str, Any] = {}
        for k, v in obj.items():
            kl = str(k).lower()
            if kl in FORBIDDEN_PII_KEYS or "secret" in kl or "password" in kl:
                continue
            cleaned[k] = scrub_pii_from_obj(v)
        return cleaned
    if isinstance(obj, list):
        return [scrub_pii_from_obj(item) for item in obj]
    return obj


def scan_records_for_pii(records: Iterable[dict[str, Any]]) -> list[str]:
    """Scan serialized records and return violation descriptions (empty list == clean)."""
    violations: list[str] = []
    for idx, rec in enumerate(records):
        raw = json.dumps(rec, ensure_ascii=False, sort_keys=True)
        if contains_forbidden_pii(raw):
            violations.append(f"record[{idx}] contains forbidden PII/secret marker")
    return violations


def is_flagged_risk_account(
    record: dict[str, Any],
    risk_flagged_ids: frozenset[str] = frozenset(),
) -> bool:
    """Return True if a record belongs to a xian-shield flagged/scripted account."""
    anon_id = str(record.get("anon_player_id", ""))
    if anon_id in risk_flagged_ids:
        return True
    if bool(record.get("shield_risk_flagged", False)):
        return True
    quality_flag = str(record.get("quality_flag", "clean")).lower()
    return quality_flag in RISK_QUALITY_FLAGS


def detect_blind_skip_players(
    macro_records: Iterable[dict[str, Any]],
    *,
    min_streak: int = 3,
    max_latency_ms: int = 300,
) -> frozenset[str]:
    """Identify players exhibiting >= min_streak consecutive steps with latency < max_latency_ms."""
    by_player: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for rec in macro_records:
        pid = str(rec.get("anon_player_id", ""))
        if pid:
            by_player[pid].append(rec)

    flagged: set[str] = set()
    for pid, steps in by_player.items():
        ordered = sorted(steps, key=lambda r: int(r.get("timestamp_ms", 0)))
        streak = 0
        for rec in ordered:
            lat = int(rec.get("decision_latency_ms", max_latency_ms))
            if lat < max_latency_ms:
                streak += 1
                if streak >= min_streak:
                    flagged.add(pid)
                    break
            else:
                streak = 0
    return frozenset(flagged)


def detect_disconnected_incomplete_players(
    macro_records: Iterable[dict[str, Any]],
    *,
    min_steps_if_ungraduated: int = 2,
) -> frozenset[str]:
    """Flag abrupt-disconnect single-step stub trajectories that neither progressed nor graduated."""
    by_player: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for rec in macro_records:
        pid = str(rec.get("anon_player_id", ""))
        if pid:
            by_player[pid].append(rec)

    incomplete: set[str] = set()
    for pid, steps in by_player.items():
        if len(steps) >= min_steps_if_ungraduated:
            continue
        graduated = any(
            str(s.get("guide_step_id", "")) == "ch8_02_graduation_5v5"
            or bool(s.get("post_obs_delta", {}).get("graduated", False))
            for s in steps
        )
        if not graduated:
            incomplete.add(pid)
    return frozenset(incomplete)


def deduplicate_records(
    records: Iterable[dict[str, Any]],
    key_fn: Callable[[dict[str, Any]], str],
) -> tuple[list[dict[str, Any]], int]:
    """Deterministically deduplicate records preserving first occurrence order."""
    seen: set[str] = set()
    unique: list[dict[str, Any]] = []
    dropped = 0
    for rec in records:
        key = key_fn(rec)
        if key in seen:
            dropped += 1
            continue
        seen.add(key)
        unique.append(rec)
    return unique, dropped


def _macro_dedup_key(rec: dict[str, Any]) -> str:
    return json.dumps(
        [
            rec.get("anon_player_id", ""),
            rec.get("guide_step_id", ""),
            rec.get("timestamp_ms", 0),
            rec.get("chosen_action", {}),
        ],
        ensure_ascii=False,
        sort_keys=True,
    )


def _combat_dedup_key(rec: dict[str, Any]) -> str:
    return json.dumps(
        [
            rec.get("anon_player_id", ""),
            rec.get("battle_kind", ""),
            rec.get("drill_id", ""),
            rec.get("turn", 0),
            rec.get("player_action", {}),
        ],
        ensure_ascii=False,
        sort_keys=True,
    )


def clean_macro_trajectories(
    records: Iterable[dict[str, Any]],
    *,
    risk_flagged_ids: frozenset[str] = frozenset(),
    blind_skip_streak: int = 3,
    blind_skip_ms: int = 300,
    drop_incomplete_stubs: bool = True,
) -> tuple[list[dict[str, Any]], dict[str, Any]]:
    """Run full pure cleaning pipeline over Modality A macro trajectory records."""
    raw_list = list(records)
    blind_players = detect_blind_skip_players(
        raw_list, min_streak=blind_skip_streak, max_latency_ms=blind_skip_ms
    )
    stub_players = (
        detect_disconnected_incomplete_players(raw_list)
        if drop_incomplete_stubs
        else frozenset()
    )

    stats = {
        "input_count": len(raw_list),
        "risk_flagged_dropped": 0,
        "blind_skip_dropped": 0,
        "incomplete_stub_dropped": 0,
        "pii_dropped": 0,
        "invalid_schema_dropped": 0,
        "duplicates_dropped": 0,
        "kept_count": 0,
        "blind_skip_players": sorted(blind_players),
        "incomplete_stub_players": sorted(stub_players),
    }

    filtered: list[dict[str, Any]] = []
    for rec in raw_list:
        pid = str(rec.get("anon_player_id", ""))
        if not pid or not str(rec.get("guide_step_id", "")).strip():
            stats["invalid_schema_dropped"] += 1
            continue
        if is_flagged_risk_account(rec, risk_flagged_ids):
            stats["risk_flagged_dropped"] += 1
            continue
        if pid in blind_players:
            stats["blind_skip_dropped"] += 1
            continue
        if pid in stub_players:
            stats["incomplete_stub_dropped"] += 1
            continue
        serialized = json.dumps(rec, ensure_ascii=False, sort_keys=True)
        if contains_forbidden_pii(serialized):
            stats["pii_dropped"] += 1
            continue
        filtered.append(dict(rec))

    deduped, dup_count = deduplicate_records(filtered, _macro_dedup_key)
    stats["duplicates_dropped"] = dup_count
    stats["kept_count"] = len(deduped)
    return deduped, stats


def clean_combat_pairs(
    records: Iterable[dict[str, Any]],
    *,
    risk_flagged_ids: frozenset[str] = frozenset(),
    excluded_players: frozenset[str] = frozenset(),
) -> tuple[list[dict[str, Any]], dict[str, Any]]:
    """Run full pure cleaning pipeline over Modality B XianArena combat pair records."""
    raw_list = list(records)
    stats = {
        "input_count": len(raw_list),
        "risk_flagged_dropped": 0,
        "excluded_player_dropped": 0,
        "pii_dropped": 0,
        "invalid_schema_dropped": 0,
        "duplicates_dropped": 0,
        "kept_count": 0,
    }

    filtered: list[dict[str, Any]] = []
    for rec in raw_list:
        pid = str(rec.get("anon_player_id", ""))
        schema_ver = int(rec.get("tokenizer_schema_version", 0))
        oracle_pi = rec.get("oracle_policy_pi", [])
        if not pid or schema_ver != 1 or not isinstance(oracle_pi, list) or not oracle_pi:
            stats["invalid_schema_dropped"] += 1
            continue
        if is_flagged_risk_account(rec, risk_flagged_ids):
            stats["risk_flagged_dropped"] += 1
            continue
        if pid in excluded_players:
            stats["excluded_player_dropped"] += 1
            continue
        serialized = json.dumps(rec, ensure_ascii=False, sort_keys=True)
        if contains_forbidden_pii(serialized):
            stats["pii_dropped"] += 1
            continue
        filtered.append(dict(rec))

    deduped, dup_count = deduplicate_records(filtered, _combat_dedup_key)
    stats["duplicates_dropped"] = dup_count
    stats["kept_count"] = len(deduped)
    return deduped, stats
