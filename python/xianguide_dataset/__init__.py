"""Pure-functional offline dataset governance toolchain for XianGuide AI training data.

Zero classes by project invariant: all transforms are pure functions over immutable/plain dicts.
"""

from .cleaner import (
    FORBIDDEN_PII_KEYS,
    FORBIDDEN_PII_MARKERS,
    clean_combat_pairs,
    clean_macro_trajectories,
    contains_forbidden_pii,
    deduplicate_records,
    detect_blind_skip_players,
    detect_disconnected_incomplete_players,
    is_flagged_risk_account,
    scan_records_for_pii,
    scrub_pii_from_obj,
)
from .exporter import (
    compute_health_metrics,
    export_full_dataset,
    export_parquet_or_fallback,
    export_xianarena_combat_npz,
    render_health_report_markdown,
    sha256_file,
    write_jsonl,
)
from .splitter import (
    assign_split_bucket,
    bucket_by_source_kind,
    sample_by_source_ratio,
    split_records_by_player,
    verify_cross_modality_alignment,
    verify_zero_player_leakage,
)

__all__ = [
    "FORBIDDEN_PII_KEYS",
    "FORBIDDEN_PII_MARKERS",
    "assign_split_bucket",
    "bucket_by_source_kind",
    "clean_combat_pairs",
    "clean_macro_trajectories",
    "compute_health_metrics",
    "contains_forbidden_pii",
    "deduplicate_records",
    "detect_blind_skip_players",
    "detect_disconnected_incomplete_players",
    "export_full_dataset",
    "export_parquet_or_fallback",
    "export_xianarena_combat_npz",
    "is_flagged_risk_account",
    "render_health_report_markdown",
    "sample_by_source_ratio",
    "scan_records_for_pii",
    "scrub_pii_from_obj",
    "sha256_file",
    "split_records_by_player",
    "verify_cross_modality_alignment",
    "verify_zero_player_leakage",
    "write_jsonl",
]
