#!/usr/bin/env python3
"""Versioned Cross-Patch Entity-Skill Semantic Tokenizer (TOKENIZER_SCHEMA_VERSION = 1).

Strictly mirrors `crates/xianarena/src/ml/tokenizer.rs` bit-for-bit (`max_abs_diff < 1e-6`).
Uses only Python 3.12 stdlib (`tomllib`, `json`, `argparse`) + `numpy`, so it runs 100% offline
with zero heavy runtime dependencies.
"""

from __future__ import annotations

import argparse
import json
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple

import numpy as np

TOKENIZER_SCHEMA_VERSION: int = 1
GLOBAL_DIM: int = 16
NUM_ENTITY_TOKENS: int = 20
ENTITY_DIM: int = 64
MAX_BENCH_TOKENS: int = 10
BENCH_DIM: int = 16
SEMANTIC_DIM: int = 48
MAX_SOFT_POLICY_K: int = 6
AUX_TARGET_DIM: int = 6

PET_ARCHETYPES: Tuple[str, ...] = (
    "pet_yunling",
    "pet_xuanjia_turtle",
    "pet_jiuwei_fox",
    "pet_cangyuan_chi",
    "pet_moyu_golem",
)

CLASS_INDEX_MAP: Dict[str, int] = {
    "lingxu": 5,
    "tianjian": 6,
    "xuanlei": 7,
    "jishi": 8,
}

SKILL_KIND_INDEX_MAP: Dict[str, int] = {
    "physical_attack": 5,
    "magic_attack": 6,
    "seal": 7,
    "heal": 8,
    "revive": 9,
    "cleanse": 10,
    "buff": 11,
    "debuff": 12,
    "counter_stance": 13,
    "charge_up": 14,
}

TARGET_SCOPE_INDEX_MAP: Dict[str, int] = {
    "self_only": 16,
    "enemy_single": 17,
    "enemy_multi": 18,
    "enemy_all": 19,
    "ally_single": 20,
    "ally_multi": 21,
    "ally_all": 22,
    "ally_dead_single": 23,
    "ally_dead_all": 23,
}

STATUS_CHANNEL_MAP: Dict[str, int] = {
    "seal_both": 34,
    "seal_magic": 35,
    "seal_magic_and_shred": 35,
    "seal_magic_artifact_and_shred": 35,
    "seal_artifact": 36,
    "seal_medicine": 37,
    "chaos": 38,
    "rest": 39,
    "anti_heal": 40,
    "seal_immune": 41,
    "phys_immune": 42,
    "magic_immune": 43,
    "magic_dmg_reduce": 44,
    "phys_dmg_reduce_and_shield": 45,
    "ally_all_spd_up": 46,
    "ally_spd_up": 47,
    "enemy_spd_down": 48,
    "spd_down": 48,
    "patk_pdef_up": 49,
    "ally_patk_up": 49,
    "ally_pdef_up": 49,
    "ally_all_pdef_up": 49,
    "matk_mdef_up": 50,
    "matk_crit_up": 50,
    "def_down_major": 51,
    "pdef_down": 51,
    "mdef_down": 51,
    "enemy_pdef_down": 51,
    "enemy_all_patk_down": 52,
    "enemy_dmg_down": 52,
    "patk_down": 52,
    "dmg_down": 52,
    "burn": 53,
    "poison": 53,
    "counter_stance": 53,
    "delayed_strike": 53,
}

SEAL_STATUS_KEYS = frozenset(
    {
        "seal_both",
        "seal_magic",
        "seal_magic_and_shred",
        "seal_magic_artifact_and_shred",
        "seal_artifact",
        "seal_medicine",
        "chaos",
    }
)


def _f32(val: float) -> np.float32:
    return np.float32(val)


def _clamp01(val: float) -> float:
    if val < 0.0:
        return 0.0
    if val > 1.0:
        return 1.0
    return val


@dataclass(frozen=True)
class SemanticCatalogEntry:
    index: int
    token_id: str
    source_kind: str
    features: np.ndarray  # shape [48], dtype float32


@dataclass
class SemanticCatalog:
    schema_version: int
    semantic_dim: int
    entries: List[SemanticCatalogEntry]
    id_to_index: Dict[str, int]
    feature_matrix: np.ndarray  # shape [C, 48], dtype float32

    @classmethod
    def compile_from_toml_dir(cls, data_dir: Path | str) -> "SemanticCatalog":
        data_dir = Path(data_dir)
        with (data_dir / "classes.toml").open("rb") as fh:
            classes_cfg = tomllib.load(fh)
        with (data_dir / "pets.toml").open("rb") as fh:
            pets_cfg = tomllib.load(fh)
        with (data_dir / "artifacts.toml").open("rb") as fh:
            artifacts_cfg = tomllib.load(fh)
        with (data_dir / "medicines.toml").open("rb") as fh:
            medicines_cfg = tomllib.load(fh)

        entries: List[SemanticCatalogEntry] = []
        id_to_index: Dict[str, int] = {}

        def push_entry(token_id: str, source_kind: str, feats: np.ndarray) -> None:
            idx = len(entries)
            id_to_index[token_id] = idx
            entries.append(
                SemanticCatalogEntry(
                    index=idx,
                    token_id=token_id,
                    source_kind=source_kind,
                    features=feats.astype(np.float32, copy=True),
                )
            )

        # 0: BasicAttack
        f = np.zeros(SEMANTIC_DIM, dtype=np.float32)
        f[0] = 1.0
        f[5] = 1.0
        f[17] = 1.0
        f[24] = _f32(1.0 / 5.0)
        f[25] = _f32(100.0 / 200.0)
        f[26] = _f32(1.0 / 3.0)
        f[29] = _f32(1.0 / 2.0)
        push_entry("core:basic_attack", "core", f)

        # 1: Defend
        f = np.zeros(SEMANTIC_DIM, dtype=np.float32)
        f[0] = 1.0
        f[15] = 1.0
        f[16] = 1.0
        f[24] = _f32(1.0 / 5.0)
        f[29] = _f32(1.80 / 2.0)
        f[41] = 1.0
        push_entry("core:defend", "core", f)

        # 2: Protect
        f = np.zeros(SEMANTIC_DIM, dtype=np.float32)
        f[0] = 1.0
        f[15] = 1.0
        f[20] = 1.0
        f[24] = _f32(1.0 / 5.0)
        f[29] = _f32(1.85 / 2.0)
        f[41] = 1.0
        push_entry("core:protect", "core", f)

        # 3..8: SummonPet loadout slots 0..5
        for slot in range(5):
            f = np.zeros(SEMANTIC_DIM, dtype=np.float32)
            f[0] = 1.0
            f[15] = 1.0
            f[16] = 1.0
            f[24] = _f32(1.0 / 5.0)
            f[29] = _f32(1.0 / 2.0)
            f[38] = 0.5
            push_entry(f"core:summon_slot_{slot}", "core", f)

        # 8..34: 26 Hero Class Skills (exact classes.toml order)
        for cls_spec in classes_cfg.get("classes", []):
            for sk in cls_spec.get("skills", []):
                f = np.zeros(SEMANTIC_DIM, dtype=np.float32)
                f[1] = 1.0
                _set_skill_kind(f, sk["kind"])
                _set_target_scope(f, sk["target"])
                f[24] = _f32(min(float(sk["max_targets"]) / 5.0, 1.0))
                f[25] = _f32(min(float(sk["power_pct"]) / 200.0, 2.0))
                f[26] = _f32(min(float(sk["hits"]) / 3.0, 1.5))
                f[27] = _f32(min(float(sk["mp_cost"]) / 200.0, 1.5))
                f[29] = _f32(min(float(sk["speed_factor"]) / 2.0, 1.5))
                f[30] = _f32(min(float(sk["ignore_def_pct"]) / 100.0, 1.0))
                f[31] = 1.0 if bool(sk.get("rest_after_use", False)) else 0.0
                st_turns = int(sk.get("status_turns", 0))
                f[33] = _f32(min(float(st_turns) / 5.0, 1.0))
                f[34] = 1.0 if st_turns >= 50 else 0.0
                _apply_skill_effect_tags(f, sk["kind"], sk.get("status_effect"), [])
                push_entry(f"skill:{sk['id']}", "hero_skill", f)

        # 34..44: 10 Pet Active Skills (exact pets.toml order)
        for arch in pets_cfg.get("archetypes", []):
            for ps in arch.get("active_skills", []):
                f = np.zeros(SEMANTIC_DIM, dtype=np.float32)
                f[2] = 1.0
                _set_skill_kind(f, ps["kind"])
                _set_target_scope(f, ps["target"])
                f[24] = _f32(min(float(ps["max_targets"]) / 5.0, 1.0))
                f[25] = _f32(min(float(ps["power_pct"]) / 200.0, 2.0))
                f[26] = _f32(min(float(ps["hits"]) / 3.0, 1.5))
                f[27] = _f32(min(float(ps["mp_cost"]) / 200.0, 1.5))
                f[29] = _f32(min(float(ps["speed_factor"]) / 2.0, 1.5))
                f[30] = _f32(min(float(ps["ignore_def_pct"]) / 100.0, 1.0))
                f[32] = _f32(min(float(ps.get("cooldown_turns", 0)) / 5.0, 1.0))
                st_turns = int(ps.get("status_turns", 0))
                f[33] = _f32(min(float(st_turns) / 5.0, 1.0))
                f[34] = 1.0 if st_turns >= 50 else 0.0
                _apply_skill_effect_tags(
                    f,
                    ps["kind"],
                    ps.get("status_effect"),
                    ps.get("semantic_tags", []),
                )
                push_entry(f"pet_skill:{ps['id']}", "pet_skill", f)

        # 44..68: 24 Tactical Artifacts (exact artifacts.toml order)
        for art in artifacts_cfg.get("artifacts", []):
            f = np.zeros(SEMANTIC_DIM, dtype=np.float32)
            f[3] = 1.0
            eff = art["effect_key"]
            tgt = art["target"]
            _set_artifact_effect_kind(f, eff)
            _set_target_scope(f, tgt)
            if tgt in ("ally_all", "enemy_all", "ally_dead_all"):
                f[24] = 1.0
            elif tgt in ("ally_multi", "enemy_multi"):
                f[24] = _f32(0.6)
            else:
                f[24] = _f32(0.2)
            f[25] = _f32(min(float(art["power_pct"]) / 200.0, 2.0))
            if eff in ("double_phys_strike", "double_magic_strike"):
                f[26] = _f32(2.0 / 3.0)
            else:
                f[26] = _f32(1.0 / 3.0)
            f[28] = _f32(min(float(art["rage_cost"]) / 150.0, 1.5))
            f[29] = _f32(min(float(art["speed_factor"]) / 2.0, 1.5))
            f[30] = _f32(0.45) if eff == "armor_pierce_phys" else 0.0
            dur = int(art.get("duration_turns", 0))
            f[33] = _f32(min(float(dur) / 5.0, 1.0))
            f[34] = 1.0 if dur >= 50 else 0.0
            f[35] = 1.0
            _apply_artifact_effect_tags(f, eff)
            push_entry(f"artifact:{art['id']}", "artifact", f)

        # 68..77: 9 Medicines (exact medicines.toml order)
        for med in medicines_cfg.get("medicines", []):
            f = np.zeros(SEMANTIC_DIM, dtype=np.float32)
            f[4] = 1.0
            cat = med["category"]
            if cat == "heal_hp":
                if bool(med.get("can_revive", False)):
                    f[9] = 1.0
                    f[23] = 1.0
                    f[38] = 1.0
                    f[39] = 1.0
                else:
                    f[8] = 1.0
                    f[20] = 1.0
                    f[39] = 1.0
            elif cat == "restore_mp":
                f[15] = 1.0
                f[20] = 1.0
                f[40] = 1.0
            elif cat in ("cleanse_seal", "cleanse_debuff"):
                f[10] = 1.0
                f[20] = 1.0
                f[37] = 1.0
            f[24] = _f32(1.0 / 5.0)
            f[25] = _f32(min(float(med["base_value"]) / 2000.0, 2.0))
            f[26] = _f32(1.0 / 3.0)
            f[29] = _f32(1.10 / 2.0)
            push_entry(f"medicine:{med['id']}", "medicine", f)

        matrix = np.stack([e.features for e in entries], axis=0).astype(np.float32)
        return cls(
            schema_version=TOKENIZER_SCHEMA_VERSION,
            semantic_dim=SEMANTIC_DIM,
            entries=entries,
            id_to_index=id_to_index,
            feature_matrix=matrix,
        )

    def __len__(self) -> int:
        return len(self.entries)

    def index_of(self, token_id: str) -> Optional[int]:
        return self.id_to_index.get(token_id)


@dataclass
class EncodedStateTensors:
    schema_version: int
    observer_side: str
    is_omniscient: bool
    global_ctx: np.ndarray  # [16], float32
    entities: np.ndarray  # [20, 64], float32
    bench_pets: np.ndarray  # [10, 16], float32


def unit_ref_to_entity_idx(observer_side: str, unit_ref: Dict[str, Any]) -> int:
    base = 0 if unit_ref["side"] == observer_side else 10
    return base + min(int(unit_ref["slot"]), 9)


def encode_partial_obs(obs: Dict[str, Any]) -> EncodedStateTensors:
    global_ctx = np.zeros(GLOBAL_DIM, dtype=np.float32)
    entities = np.zeros((NUM_ENTITY_TOKENS, ENTITY_DIM), dtype=np.float32)
    bench = np.zeros((MAX_BENCH_TOKENS, BENCH_DIM), dtype=np.float32)

    ally_units: List[Dict[str, Any]] = obs.get("ally_units", [])
    enemy_units: List[Dict[str, Any]] = obs.get("enemy_units", [])
    intel: Dict[str, Any] = obs.get("enemy_intel", {})
    rev_arts_map: Dict[str, Any] = intel.get("revealed_artifacts_by_slot", {})
    rev_skills_map: Dict[str, Any] = intel.get("revealed_skills_by_slot", {})

    spd_pairs: List[Tuple[float, int]] = []
    for u in ally_units:
        slot = int(u["unit_ref"]["slot"])
        if u["alive"] and slot < 10:
            spd_pairs.append((float(u["stats"]["spd"]), slot))
    spd_pairs.sort(key=lambda pair: (-pair[0], pair[1]))
    rank_by_row: List[Optional[int]] = [None] * NUM_ENTITY_TOKENS
    for rank, (_, row) in enumerate(spd_pairs):
        rank_by_row[row] = rank

    ally_alive_h = 0
    ally_alive_p = 0
    ally_hp_sum = np.float32(0.0)
    ally_sealed_h = 0
    ally_mward = False
    ally_pward = False

    for u in ally_units:
        row = int(u["unit_ref"]["slot"])
        if row >= 10:
            continue
        _write_omniscient_unit_row(entities[row], u, True, False, rank_by_row[row])
        if u["alive"]:
            statuses = u.get("statuses", [])
            if u["is_pet"]:
                ally_alive_p += 1
            else:
                ally_alive_h += 1
                hp_pct = _clamp01(float(u["hp"]) / float(max(int(u["max_hp"]), 1)))
                ally_hp_sum = _f32(float(ally_hp_sum) + float(_f32(hp_pct)))
                if _has_any_seal(statuses):
                    ally_sealed_h += 1
            if _has_status(statuses, "magic_dmg_reduce"):
                ally_mward = True
            if _has_status(statuses, "phys_dmg_reduce_and_shield"):
                ally_pward = True

    enemy_alive_h = 0
    enemy_alive_p = 0
    enemy_hp_sum = np.float32(0.0)
    enemy_sealed_h = 0
    enemy_any_ward = False

    for eu in enemy_units:
        slot = int(eu["unit_ref"]["slot"])
        if slot >= 10:
            continue
        row = 10 + slot
        rev_arts = len(rev_arts_map.get(str(slot), rev_arts_map.get(slot, [])))
        rev_skills = len(rev_skills_map.get(str(slot), rev_skills_map.get(slot, [])))
        _write_observed_enemy_row(entities[row], eu, rev_arts, rev_skills)
        if eu["alive"]:
            statuses = eu.get("statuses", [])
            if eu["is_pet"]:
                enemy_alive_p += 1
            else:
                enemy_alive_h += 1
                hp_pct = _clamp01(float(eu["hp"]) / float(max(int(eu["max_hp"]), 1)))
                enemy_hp_sum = _f32(float(enemy_hp_sum) + float(_f32(hp_pct)))
                if _has_any_seal(statuses):
                    enemy_sealed_h += 1
            if _has_status(statuses, "magic_dmg_reduce") or _has_status(
                statuses, "phys_dmg_reduce_and_shield"
            ):
                enemy_any_ward = True

    _write_bench_rows(ally_units, bench)
    _write_global_ctx(
        global_ctx,
        int(obs["turn"]),
        bool(obs["is_pvp"]),
        obs["context"],
        ally_alive_h,
        ally_alive_p,
        enemy_alive_h,
        enemy_alive_p,
        float(ally_hp_sum) / float(ally_alive_h) if ally_alive_h > 0 else 0.0,
        float(enemy_hp_sum) / float(enemy_alive_h) if enemy_alive_h > 0 else 0.0,
        ally_sealed_h,
        enemy_sealed_h,
        ally_mward,
        ally_pward,
        enemy_any_ward,
    )

    return EncodedStateTensors(
        schema_version=TOKENIZER_SCHEMA_VERSION,
        observer_side=str(obs["observer_side"]),
        is_omniscient=False,
        global_ctx=global_ctx,
        entities=entities,
        bench_pets=bench,
    )


def encode_omniscient(omni: Dict[str, Any], observer_side: str) -> EncodedStateTensors:
    global_ctx = np.zeros(GLOBAL_DIM, dtype=np.float32)
    entities = np.zeros((NUM_ENTITY_TOKENS, ENTITY_DIM), dtype=np.float32)
    bench = np.zeros((MAX_BENCH_TOKENS, BENCH_DIM), dtype=np.float32)

    units: List[Dict[str, Any]] = omni.get("units", [])
    spd_pairs: List[Tuple[float, int]] = []
    for u in units:
        slot = int(u["unit_ref"]["slot"])
        if u["alive"] and slot < 10:
            row = unit_ref_to_entity_idx(observer_side, u["unit_ref"])
            spd_pairs.append((float(u["stats"]["spd"]), row))
    spd_pairs.sort(key=lambda pair: (-pair[0], pair[1]))
    rank_by_row: List[Optional[int]] = [None] * NUM_ENTITY_TOKENS
    for rank, (_, row) in enumerate(spd_pairs):
        rank_by_row[row] = rank

    ally_units_for_bench: List[Dict[str, Any]] = []
    ally_alive_h = 0
    ally_alive_p = 0
    ally_hp_sum = np.float32(0.0)
    ally_sealed_h = 0
    ally_mward = False
    ally_pward = False
    enemy_alive_h = 0
    enemy_alive_p = 0
    enemy_hp_sum = np.float32(0.0)
    enemy_sealed_h = 0
    enemy_any_ward = False

    for u in units:
        slot = int(u["unit_ref"]["slot"])
        if slot >= 10:
            continue
        is_ally = u["unit_ref"]["side"] == observer_side
        row = unit_ref_to_entity_idx(observer_side, u["unit_ref"])
        _write_omniscient_unit_row(entities[row], u, is_ally, True, rank_by_row[row])
        if is_ally:
            ally_units_for_bench.append(u)
        if u["alive"]:
            statuses = u.get("statuses", [])
            hp_pct = _clamp01(float(u["hp"]) / float(max(int(u["max_hp"]), 1)))
            if is_ally:
                if u["is_pet"]:
                    ally_alive_p += 1
                else:
                    ally_alive_h += 1
                    ally_hp_sum = _f32(float(ally_hp_sum) + float(_f32(hp_pct)))
                    if _has_any_seal(statuses):
                        ally_sealed_h += 1
                if _has_status(statuses, "magic_dmg_reduce"):
                    ally_mward = True
                if _has_status(statuses, "phys_dmg_reduce_and_shield"):
                    ally_pward = True
            else:
                if u["is_pet"]:
                    enemy_alive_p += 1
                else:
                    enemy_alive_h += 1
                    enemy_hp_sum = _f32(float(enemy_hp_sum) + float(_f32(hp_pct)))
                    if _has_any_seal(statuses):
                        enemy_sealed_h += 1
                if _has_status(statuses, "magic_dmg_reduce") or _has_status(
                    statuses, "phys_dmg_reduce_and_shield"
                ):
                    enemy_any_ward = True

    _write_bench_rows(ally_units_for_bench, bench)
    _write_global_ctx(
        global_ctx,
        int(omni["turn"]),
        bool(omni["is_pvp"]),
        omni["context"],
        ally_alive_h,
        ally_alive_p,
        enemy_alive_h,
        enemy_alive_p,
        float(ally_hp_sum) / float(ally_alive_h) if ally_alive_h > 0 else 0.0,
        float(enemy_hp_sum) / float(enemy_alive_h) if enemy_alive_h > 0 else 0.0,
        ally_sealed_h,
        enemy_sealed_h,
        ally_mward,
        ally_pward,
        enemy_any_ward,
    )

    return EncodedStateTensors(
        schema_version=TOKENIZER_SCHEMA_VERSION,
        observer_side=observer_side,
        is_omniscient=True,
        global_ctx=global_ctx,
        entities=entities,
        bench_pets=bench,
    )


def load_exported_tensor_dataset(tensor_dir: Path | str) -> Dict[str, Any]:
    """Memory-efficient loader for `xianarena export-tensors` binary directories."""
    tdir = Path(tensor_dir)
    with (tdir / "tensor_meta.json").open("r", encoding="utf-8") as fh:
        meta = json.load(fh)

    n = int(meta["samples_exported"])
    c = int(meta["catalog_size"])
    sdim = int(meta["semantic_shape"][1])
    k_soft = int(meta.get("soft_policy_k", MAX_SOFT_POLICY_K))
    aux_dim = int(meta.get("aux_target_dim", AUX_TARGET_DIM))

    out: Dict[str, Any] = {
        "meta": meta,
        "semantic_catalog": np.fromfile(tdir / "semantic_catalog.f32", dtype="<f4").reshape(c, sdim),
        "global_ctx": np.fromfile(tdir / "global_ctx.f32", dtype="<f4").reshape(n, GLOBAL_DIM),
        "partial_entities": np.fromfile(tdir / "partial_entities.f32", dtype="<f4").reshape(
            n, NUM_ENTITY_TOKENS, ENTITY_DIM
        ),
        "omniscient_entities": np.fromfile(tdir / "omniscient_entities.f32", dtype="<f4").reshape(
            n, NUM_ENTITY_TOKENS, ENTITY_DIM
        ),
        "bench_pets": np.fromfile(tdir / "bench_pets.f32", dtype="<f4").reshape(
            n, MAX_BENCH_TOKENS, BENCH_DIM
        ),
        "actor_slots": np.fromfile(tdir / "actor_slots.i32", dtype="<i4").reshape(n),
        "chosen_catalog": np.fromfile(tdir / "chosen_catalog.i32", dtype="<i4").reshape(n),
        "chosen_target": np.fromfile(tdir / "chosen_target.i32", dtype="<i4").reshape(n),
        "value_targets": np.fromfile(tdir / "value_targets.f32", dtype="<f4").reshape(n),
        "split_ids": np.fromfile(tdir / "split_ids.i32", dtype="<i4").reshape(n),
    }
    if (tdir / "turn_group_ids.i32").exists():
        out["turn_group_ids"] = np.fromfile(tdir / "turn_group_ids.i32", dtype="<i4").reshape(n)
    if (tdir / "legal_catalog_mask.u8").exists():
        out["legal_catalog_mask"] = np.fromfile(tdir / "legal_catalog_mask.u8", dtype=np.uint8).reshape(n, c)
    if (tdir / "legal_target_mask.u8").exists():
        out["legal_target_mask"] = np.fromfile(tdir / "legal_target_mask.u8", dtype=np.uint8).reshape(
            n, NUM_ENTITY_TOKENS
        )
    if (tdir / "soft_policy_cat.i32").exists():
        out["soft_policy_cat"] = np.fromfile(tdir / "soft_policy_cat.i32", dtype="<i4").reshape(n, k_soft)
        out["soft_policy_tgt"] = np.fromfile(tdir / "soft_policy_tgt.i32", dtype="<i4").reshape(n, k_soft)
        out["soft_policy_prob"] = np.fromfile(tdir / "soft_policy_prob.f32", dtype="<f4").reshape(n, k_soft)
    if (tdir / "aux_targets.f32").exists():
        out["aux_targets"] = np.fromfile(tdir / "aux_targets.f32", dtype="<f4").reshape(n, aux_dim)
    if (tdir / "semantic_catalog.json").exists():
        with (tdir / "semantic_catalog.json").open("r", encoding="utf-8") as fh:
            out["catalog_json"] = json.load(fh)
    return out


def verify_golden_bundle(bundle_path: Path | str, tol: float = 1e-6) -> Dict[str, float]:
    """Verify exact Rust↔Python parity (`max_abs_diff < tol`) on a Rust-exported GoldenTensorBundle."""
    with Path(bundle_path).open("r", encoding="utf-8") as fh:
        bundle = json.load(fh)

    assert int(bundle["schema_version"]) == TOKENIZER_SCHEMA_VERSION, "schema_version mismatch"

    py_cat = SemanticCatalog.compile_from_toml_dir(bundle["game_data_dir"])
    rs_entries = bundle["catalog"]["entries"]
    assert len(py_cat) == len(rs_entries), f"catalog len mismatch: py={len(py_cat)} rs={len(rs_entries)}"

    rs_mat = np.zeros((len(rs_entries), SEMANTIC_DIM), dtype=np.float32)
    for i, entry in enumerate(rs_entries):
        assert py_cat.entries[i].token_id == entry["token_id"], (
            f"token_id mismatch at {i}: py={py_cat.entries[i].token_id} rs={entry['token_id']}"
        )
        rs_mat[i] = np.array(entry["features"], dtype=np.float32)
    cat_diff = float(np.max(np.abs(py_cat.feature_matrix - rs_mat)))

    py_partial = encode_partial_obs(bundle["partial_obs"])
    rs_partial = bundle["partial_tensors"]
    p_glob_diff = float(
        np.max(np.abs(py_partial.global_ctx - np.array(rs_partial["global_ctx"], dtype=np.float32)))
    )
    p_ent_diff = float(
        np.max(
            np.abs(
                py_partial.entities.reshape(-1) - np.array(rs_partial["entities"], dtype=np.float32)
            )
        )
    )
    p_bench_diff = float(
        np.max(
            np.abs(
                py_partial.bench_pets.reshape(-1)
                - np.array(rs_partial["bench_pets"], dtype=np.float32)
            )
        )
    )

    obs_side = str(bundle["omniscient_tensors"]["observer_side"])
    py_omni = encode_omniscient(bundle["omniscient"], obs_side)
    rs_omni = bundle["omniscient_tensors"]
    o_glob_diff = float(
        np.max(np.abs(py_omni.global_ctx - np.array(rs_omni["global_ctx"], dtype=np.float32)))
    )
    o_ent_diff = float(
        np.max(
            np.abs(py_omni.entities.reshape(-1) - np.array(rs_omni["entities"], dtype=np.float32))
        )
    )
    o_bench_diff = float(
        np.max(
            np.abs(
                py_omni.bench_pets.reshape(-1) - np.array(rs_omni["bench_pets"], dtype=np.float32)
            )
        )
    )

    diffs = {
        "catalog_max_abs_diff": cat_diff,
        "partial_global_max_abs_diff": p_glob_diff,
        "partial_entities_max_abs_diff": p_ent_diff,
        "partial_bench_max_abs_diff": p_bench_diff,
        "omni_global_max_abs_diff": o_glob_diff,
        "omni_entities_max_abs_diff": o_ent_diff,
        "omni_bench_max_abs_diff": o_bench_diff,
    }
    overall = max(diffs.values())
    diffs["overall_max_abs_diff"] = overall
    if overall >= tol:
        raise AssertionError(f"Golden tensor parity failed (tol={tol}): {diffs}")
    return diffs


# ============================================================================
# Low-Level Deterministic Encoding Primitives (1:1 Mirror of tokenizer.rs)
# ============================================================================


def _write_global_ctx(
    g: np.ndarray,
    turn: int,
    is_pvp: bool,
    ctx: Any,
    ally_h: int,
    ally_p: int,
    enemy_h: int,
    enemy_p: int,
    ally_hp: float,
    enemy_hp: float,
    ally_sealed: int,
    enemy_sealed: int,
    ally_mward: bool,
    ally_pward: bool,
    enemy_ward: bool,
) -> None:
    g[0] = _f32(min(float(turn) / 50.0, 1.0))
    g[1] = 1.0 if is_pvp else 0.0
    if isinstance(ctx, dict):
        if "GuildWar" in ctx:
            g[2] = 1.0
        elif "PvpWild" in ctx:
            g[3] = 1.0
        elif "PveActivity" in ctx:
            g[4] = 1.0
    g[5] = _f32(float(ally_h) / 5.0)
    g[6] = _f32(float(ally_p) / 5.0)
    g[7] = _f32(float(enemy_h) / 5.0)
    g[8] = _f32(float(enemy_p) / 5.0)
    g[9] = _f32(ally_hp)
    g[10] = _f32(enemy_hp)
    g[11] = _f32(float(ally_sealed) / 5.0)
    g[12] = _f32(float(enemy_sealed) / 5.0)
    g[13] = 1.0 if ally_mward else 0.0
    g[14] = 1.0 if ally_pward else 0.0
    g[15] = 1.0 if enemy_ward else 0.0


def _write_omniscient_unit_row(
    row: np.ndarray,
    u: Dict[str, Any],
    is_ally: bool,
    is_omniscient: bool,
    spd_rank: Optional[int],
) -> None:
    row[0] = 1.0
    row[1] = 1.0 if is_ally else 0.0
    row[2] = 1.0 if u["is_pet"] else 0.0
    row[3] = 1.0 if u["alive"] else 0.0
    row[4] = _f32(float(int(u["unit_ref"]["slot"]) % 5) / 4.0)
    cid = u.get("class_id")
    if cid is not None and cid in CLASS_INDEX_MAP:
        row[CLASS_INDEX_MAP[cid]] = 1.0
    arch = u.get("pet_archetype_id")
    if arch is not None:
        _set_pet_arch_onehot(row, arch)

    max_hp = float(max(int(u["max_hp"]), 1))
    hp = float(u["hp"])
    row[14] = _f32(_clamp01(hp / max_hp))
    row[15] = _f32(min(hp / 10000.0, 2.0))
    row[16] = _f32(min(float(u["max_hp"]) / 10000.0, 2.0))
    row[17] = _f32(min(float(u["shield"]) / max_hp, 1.0))
    row[18] = _f32(_clamp01(float(u["mp"]) / float(max(int(u["max_mp"]), 1))))
    row[19] = _f32(min(float(u["rage"]) / 150.0, 1.0))

    st = u["stats"]
    row[20] = _f32(min(float(st["patk"]) / 2500.0, 2.0))
    row[21] = _f32(min(float(st["pdef"]) / 1800.0, 2.0))
    row[22] = _f32(min(float(st["matk"]) / 2500.0, 2.0))
    row[23] = _f32(min(float(st["mdef"]) / 1800.0, 2.0))
    row[24] = _f32(min(float(st["spd"]) / 1500.0, 2.0))
    row[25] = _f32(min(float(st["crit_pct"]) / 100.0, 1.0))
    row[26] = _f32(min(float(st["seal_hit_pct"]) / 100.0, 1.0))
    row[27] = _f32(min(float(st["seal_resist_pct"]) / 100.0, 1.0))

    row[28] = _f32(min(float(u["summons_used"]) / 5.0, 1.0))
    row[29] = _f32(min(float(u["medicines_used"]) / 10.0, 1.0))
    row[30] = _f32(min(float(u["turn_medicines_taken"]) / 5.0, 1.0))

    statuses = u.get("statuses", [])
    traits = u.get("pet_traits", [])
    row[31] = 1.0 if _has_status(statuses, "stealth") else 0.0
    row[32] = 1.0 if ("perception" in traits) else 0.0
    row[33] = 1.0 if _has_status(statuses, "pet_taunt_guard") else 0.0
    _write_status_channels(row, statuses)

    row[54] = (
        _f32(_clamp01(1.0 - (float(spd_rank) / 19.0))) if spd_rank is not None else np.float32(0.0)
    )
    row[55] = _f32(min(float(len(u.get("artifacts", []))) / 10.0, 1.0))
    alive_res = sum(1 for e in u.get("pet_roster", []) if not e["defeated"])
    row[56] = _f32(min(float(alive_res) / 5.0, 1.0))
    row[57] = _f32(2.0 / 6.0) if u["is_pet"] else np.float32(1.0)
    row[58] = 1.0 if is_omniscient else 0.0
    _write_pet_trait_flags(row, traits)


def _write_observed_enemy_row(
    row: np.ndarray,
    eu: Dict[str, Any],
    revealed_artifacts: int,
    revealed_skills: int,
) -> None:
    row[0] = 1.0
    row[1] = 0.0
    row[2] = 1.0 if eu["is_pet"] else 0.0
    row[3] = 1.0 if eu["alive"] else 0.0
    row[4] = _f32(float(int(eu["unit_ref"]["slot"]) % 5) / 4.0)
    cid = eu.get("class_id")
    if cid is not None and cid in CLASS_INDEX_MAP:
        row[CLASS_INDEX_MAP[cid]] = 1.0
    arch = eu.get("visible_pet_archetype_id")
    if arch is not None:
        _set_pet_arch_onehot(row, arch)

    max_hp = float(max(int(eu["max_hp"]), 1))
    hp = float(eu["hp"])
    row[14] = _f32(_clamp01(hp / max_hp))
    row[15] = _f32(min(hp / 10000.0, 2.0))
    row[16] = _f32(min(float(eu["max_hp"]) / 10000.0, 2.0))
    row[17] = _f32(min(float(eu["shield"]) / max_hp, 1.0))
    # [18..28] strictly 0.0 under Fog-of-War!
    row[28] = _f32(min(float(eu["summons_used"]) / 5.0, 1.0))
    row[29] = _f32(min(float(eu["medicines_used"]) / 10.0, 1.0))
    row[30] = _f32(min(float(eu["turn_medicines_taken"]) / 5.0, 1.0))

    statuses = eu.get("statuses", [])
    row[31] = 1.0 if eu["is_stealthed"] else 0.0
    row[32] = 1.0 if arch == "pet_jiuwei_fox" else 0.0
    row[33] = 1.0 if _has_status(statuses, "pet_taunt_guard") else 0.0
    _write_status_channels(row, statuses)

    row[54] = 0.0
    row[55] = _f32(min(float(revealed_artifacts) / 10.0, 1.0))
    row[56] = 0.0
    row[57] = _f32(min(float(revealed_skills) / 6.0, 1.0))
    row[58] = 0.0


def _write_bench_rows(ally_units: List[Dict[str, Any]], bench: np.ndarray) -> None:
    rows_written = 0
    heroes = [u for u in ally_units if (not u["is_pet"]) and int(u["unit_ref"]["slot"]) < 5]
    heroes.sort(key=lambda u: int(u["unit_ref"]["slot"]))

    grade_map = {
        "Wu": 0.125, "Ding": 0.25, "Bing": 0.50, "Yi": 0.75, "Jia": 1.00,
        "戊": 0.125, "丁": 0.25, "丙": 0.50, "乙": 0.75, "甲": 1.00,
        "D": 0.125, "C": 0.25, "B": 0.50, "A": 0.75, "S": 1.00,
    }

    for h in heroes:
        active_slot = h.get("active_pet_loadout_slot")
        reserves = [e for e in h.get("pet_roster", []) if active_slot != e["loadout_slot"]]
        reserves.sort(key=lambda e: (1 if e["defeated"] else 0, int(e["loadout_slot"])))
        for entry in reserves[:2]:
            if rows_written >= MAX_BENCH_TOKENS:
                return
            r = bench[rows_written]
            r[0] = 1.0
            r[1] = _f32(float(h["unit_ref"]["slot"]) / 4.0)
            r[2] = _f32(float(entry["loadout_slot"]) / 4.0)
            r[3] = 1.0 if entry["defeated"] else 0.0
            r[4] = 1.0 if entry["deployed_once"] else 0.0
            arch_id = entry["archetype_id"]
            for i, cand in enumerate(PET_ARCHETYPES):
                if arch_id == cand:
                    r[5 + i] = 1.0
            r[10] = _f32(grade_map.get(entry["grade"], 0.25))
            r[11] = _f32(min(float(entry["aptitude"]) / 150.0, 1.5))
            if arch_id == "pet_yunling":
                r[12] = 1.0
            elif arch_id == "pet_xuanjia_turtle":
                r[13] = 1.0
            elif arch_id == "pet_jiuwei_fox":
                r[14] = 1.0
            else:
                r[15] = 1.0
            rows_written += 1


def _set_pet_arch_onehot(row: np.ndarray, arch: str) -> None:
    for i, cand in enumerate(PET_ARCHETYPES):
        if arch == cand:
            row[9 + i] = 1.0
            break


def _write_status_channels(row: np.ndarray, statuses: List[Dict[str, Any]]) -> None:
    for s in statuses:
        dur = _f32(min(float(s["remaining_turns"]) / 5.0, 1.0))
        ch = STATUS_CHANNEL_MAP.get(s["key"])
        if ch is not None and dur > row[ch]:
            row[ch] = dur


def _write_pet_trait_flags(row: np.ndarray, traits: List[str]) -> None:
    for t in traits:
        if t == "double_strike":
            row[59] = 1.0
        elif t == "magic_burst":
            row[60] = 1.0
        elif t in ("blessed_revive_low", "blessed_revive_med"):
            row[61] = 1.0
        elif t in ("iron_shell", "guardian_shield"):
            row[62] = 1.0
        elif t == "swift_feed":
            row[63] = 1.0


def _set_skill_kind(f: np.ndarray, kind: str) -> None:
    idx = SKILL_KIND_INDEX_MAP.get(kind, 15)
    f[idx] = 1.0


def _set_target_scope(f: np.ndarray, scope: str) -> None:
    idx = TARGET_SCOPE_INDEX_MAP.get(scope, 16)
    f[idx] = 1.0


def _set_artifact_effect_kind(f: np.ndarray, eff: str) -> None:
    if eff in ("double_phys_strike", "armor_pierce_phys"):
        idx = 5
    elif eff == "double_magic_strike":
        idx = 6
    elif eff in ("group_heal_pct", "single_heal_pct"):
        idx = 8
    elif eff in ("mass_revive_sacrifice", "single_revive_pct"):
        idx = 9
    elif eff in (
        "cleanse_all_and_heal_pct",
        "cleanse_all",
        "single_cleanse_seal_immune",
        "single_cleanse_and_heal_pct",
    ):
        idx = 10
    elif eff in (
        "magic_dmg_reduce",
        "phys_dmg_reduce_and_shield",
        "ally_spd_up",
        "ally_all_spd_up",
        "ally_patk_up",
        "ally_pdef_up",
        "ally_all_pdef_up",
        "lifesteal_chase_buff",
    ):
        idx = 11
    elif eff in (
        "drain_rage",
        "enemy_spd_down",
        "enemy_dmg_down",
        "enemy_pdef_down",
        "enemy_all_patk_down",
    ):
        idx = 12
    else:
        idx = 15
    f[idx] = 1.0


def _apply_skill_effect_tags(
    f: np.ndarray,
    kind: str,
    status_effect: Optional[str],
    tags: List[str],
) -> None:
    if kind == "seal":
        f[36] = 1.0
    if kind == "cleanse":
        f[37] = 1.0
    if kind == "revive":
        f[38] = 1.0
    if kind == "heal":
        f[39] = 1.0
    if status_effect is not None:
        if status_effect in ("shield", "ally_pdef_and_shield", "phys_immune", "pet_taunt_guard"):
            f[41] = 1.0
        elif status_effect == "ally_spd_up":
            f[42] = 1.0
        elif status_effect in ("patk_pdef_up", "matk_mdef_up", "matk_crit_up"):
            f[43] = 1.0
            f[44] = 1.0
        elif status_effect in ("def_down_major", "pdef_down", "mdef_down", "seal_magic_and_shred"):
            f[44] = 1.0
        elif status_effect == "enemy_dmg_down":
            f[43] = 1.0
        elif status_effect == "drain_mp_and_rage":
            f[45] = 1.0
        elif status_effect in ("anti_heal", "burn"):
            f[46] = 1.0
    if any(t in ("preserves_stealth", "perception_hit") for t in tags):
        f[47] = 1.0


def _apply_artifact_effect_tags(f: np.ndarray, eff: str) -> None:
    if eff in ("cleanse_all_and_heal_pct", "single_cleanse_and_heal_pct"):
        f[37] = 1.0
        f[39] = 1.0
    elif eff in ("cleanse_all", "single_cleanse_seal_immune"):
        f[37] = 1.0
    elif eff in ("mass_revive_sacrifice", "single_revive_pct"):
        f[38] = 1.0
        f[39] = 1.0
    elif eff in ("group_heal_pct", "single_heal_pct"):
        f[39] = 1.0
    elif eff in ("magic_dmg_reduce", "phys_dmg_reduce_and_shield"):
        f[41] = 1.0
    elif eff in ("ally_spd_up", "ally_all_spd_up", "enemy_spd_down"):
        f[42] = 1.0
    elif eff in ("ally_patk_up", "enemy_all_patk_down", "enemy_dmg_down", "lifesteal_chase_buff"):
        f[43] = 1.0
    elif eff in ("ally_pdef_up", "ally_all_pdef_up", "enemy_pdef_down"):
        f[44] = 1.0
    elif eff == "drain_rage":
        f[45] = 1.0


def _has_status(statuses: List[Dict[str, Any]], key: str) -> bool:
    return any(s["key"] == key for s in statuses)


def _has_any_seal(statuses: List[Dict[str, Any]]) -> bool:
    return any(s["key"] in SEAL_STATUS_KEYS for s in statuses)


def main() -> int:
    parser = argparse.ArgumentParser(
        description="XianArena Cross-Patch Semantic Tokenizer (Python mirror & Golden verifier)"
    )
    parser.add_argument(
        "--verify-golden",
        type=Path,
        help="Path to Rust-exported GoldenTensorBundle JSON file",
    )
    parser.add_argument(
        "--tol",
        type=float,
        default=1e-6,
        help="Maximum allowed absolute float32 difference (default: 1e-6)",
    )
    parser.add_argument(
        "--inspect-tensors",
        type=Path,
        help="Optional directory exported by `xianarena export-tensors` to validate with NumPy",
    )
    args = parser.parse_args()

    if args.verify_golden is not None:
        diffs = verify_golden_bundle(args.verify_golden, tol=args.tol)
        print(json.dumps({"status": "ok", "diffs": diffs}, indent=2))
        return 0

    if args.inspect_tensors is not None:
        ds = load_exported_tensor_dataset(args.inspect_tensors)
        summary = {
            "status": "ok",
            "samples": int(ds["meta"]["samples_exported"]),
            "catalog_shape": list(ds["semantic_catalog"].shape),
            "partial_entities_shape": list(ds["partial_entities"].shape),
            "omni_entities_shape": list(ds["omniscient_entities"].shape),
            "bench_shape": list(ds["bench_pets"].shape),
            "legal_cat_mask_shape": list(ds["legal_catalog_mask"].shape)
            if "legal_catalog_mask" in ds
            else None,
            "soft_policy_shape": list(ds["soft_policy_prob"].shape)
            if "soft_policy_prob" in ds
            else None,
            "aux_targets_shape": list(ds["aux_targets"].shape) if "aux_targets" in ds else None,
        }
        print(json.dumps(summary, indent=2))
        return 0

    parser.print_help()
    return 0


if __name__ == "__main__":
    sys.exit(main())
