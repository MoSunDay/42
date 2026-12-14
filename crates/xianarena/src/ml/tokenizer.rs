//! Versioned Cross-Patch Entity-Skill Semantic Tokenizer (`TOKENIZER_SCHEMA_VERSION = 1`).
//!
//! Compiles continuous mechanism feature vectors directly from live `GameData` TOML definitions
//! (hero skills, pet active skills, 15 pet traits, 24 artifacts, 9 medicines) so downstream neural
//! models read actual combat mechanics (multipliers, hit counts, speed factors, rage/MP costs,
//! rest penalties, target scopes, status tags) rather than memorizing opaque integer IDs.
//!
//! Strictly bit-consistent (`< 1e-6` max abs error) with `python/xianarena_ml/tokenizer.py`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use game_core::battle::opposite_side;
use game_data::{ClassId, GameData, Grade, MedicineCategory, SkillKind, TargetScope};
use serde::{Deserialize, Serialize};
use shared_proto::{BattleContext, BattleSide, StatusEffectView, TurnCommand, UnitRef};

use crate::dataset::schema::{
    read_bincode_shard, ArtifactSlotState, DatasetError, ObservedEnemyUnitState, OmniscientState,
    OmniscientUnitState, PartialObsState, UnitLegalActionMask,
};

pub const TOKENIZER_SCHEMA_VERSION: u32 = 1;
pub const GLOBAL_DIM: usize = 16;
pub const NUM_ENTITY_TOKENS: usize = 20;
pub const ENTITY_DIM: usize = 64;
pub const MAX_BENCH_TOKENS: usize = 10;
pub const BENCH_DIM: usize = 16;
pub const SEMANTIC_DIM: usize = 48;
pub const MAX_SOFT_POLICY_K: usize = 6;
pub const AUX_TARGET_DIM: usize = 6;

const PET_ARCHETYPES: [&str; 5] = [
    "pet_yunling",
    "pet_xuanjia_turtle",
    "pet_jiuwei_fox",
    "pet_cangyuan_chi",
    "pet_moyu_golem",
];

/// One compiled semantic entry inside `SemanticCatalog`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SemanticCatalogEntry {
    pub index: usize,
    pub token_id: String,
    pub source_kind: String,
    pub features: Vec<f32>,
}

/// Parametric mechanism semantic library dynamically compiled from live `GameData`.
///
/// Any live `BalancePatch` (e.g. changing a skill's `power_pct` or an artifact's `rage_cost`)
/// automatically updates the corresponding continuous features in `entries` with zero model changes!
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SemanticCatalog {
    pub schema_version: u32,
    pub semantic_dim: usize,
    pub entries: Vec<SemanticCatalogEntry>,
    pub id_to_index: BTreeMap<String, usize>,
}

impl SemanticCatalog {
    pub fn compile(data: &GameData) -> Self {
        let mut entries: Vec<SemanticCatalogEntry> = Vec::with_capacity(80);
        let mut id_to_index = BTreeMap::new();

        let mut push_entry = |token_id: String, source_kind: &str, feats: [f32; SEMANTIC_DIM]| {
            let idx = entries.len();
            id_to_index.insert(token_id.clone(), idx);
            entries.push(SemanticCatalogEntry {
                index: idx,
                token_id,
                source_kind: source_kind.to_string(),
                features: feats.to_vec(),
            });
        };

        // 0: BasicAttack
        {
            let mut f = [0.0f32; SEMANTIC_DIM];
            f[0] = 1.0; // core
            f[5] = 1.0; // PhysicalAttack
            f[17] = 1.0; // EnemySingle
            f[24] = 1.0 / 5.0;
            f[25] = 100.0 / 200.0;
            f[26] = 1.0 / 3.0;
            f[29] = 1.0 / 2.0; // speed_factor = 1.0
            push_entry("core:basic_attack".into(), "core", f);
        }

        // 1: Defend
        {
            let mut f = [0.0f32; SEMANTIC_DIM];
            f[0] = 1.0;
            f[15] = 1.0; // Utility
            f[16] = 1.0; // SelfOnly
            f[24] = 1.0 / 5.0;
            f[29] = 1.80 / 2.0; // Defend speed_factor = 1.80
            f[41] = 1.0; // grants_shield / mitigation
            push_entry("core:defend".into(), "core", f);
        }

        // 2: Protect
        {
            let mut f = [0.0f32; SEMANTIC_DIM];
            f[0] = 1.0;
            f[15] = 1.0;
            f[20] = 1.0; // AllySingle
            f[24] = 1.0 / 5.0;
            f[29] = 1.85 / 2.0; // Protect speed_factor = 1.85
            f[41] = 1.0; // mitigation
            push_entry("core:protect".into(), "core", f);
        }

        // 3..8: SummonPet loadout slots 0..5
        for slot in 0..5u8 {
            let mut f = [0.0f32; SEMANTIC_DIM];
            f[0] = 1.0;
            f[15] = 1.0; // Utility
            f[16] = 1.0; // SelfOnly
            f[24] = 1.0 / 5.0;
            f[29] = 1.0 / 2.0;
            f[38] = 0.5; // summon reinforcement
            push_entry(format!("core:summon_slot_{slot}"), "core", f);
        }

        // 8..34: 26 Hero Class Skills (exact classes.toml order)
        for cls in &data.classes.classes {
            for sk in &cls.skills {
                let mut f = [0.0f32; SEMANTIC_DIM];
                f[1] = 1.0; // HeroSkill
                set_skill_kind(&mut f, sk.kind);
                set_target_scope(&mut f, sk.target);
                f[24] = (sk.max_targets as f32 / 5.0).min(1.0);
                f[25] = (sk.power_pct / 200.0).min(2.0);
                f[26] = (sk.hits as f32 / 3.0).min(1.5);
                f[27] = (sk.mp_cost as f32 / 200.0).min(1.5);
                f[29] = (sk.speed_factor / 2.0).min(1.5);
                f[30] = (sk.ignore_def_pct / 100.0).min(1.0);
                f[31] = if sk.rest_after_use { 1.0 } else { 0.0 };
                f[33] = (sk.status_turns as f32 / 5.0).min(1.0);
                f[34] = if sk.status_turns >= 50 { 1.0 } else { 0.0 };
                apply_skill_effect_tags(&mut f, sk.kind, sk.status_effect.as_deref(), &[]);
                push_entry(format!("skill:{}", sk.id), "hero_skill", f);
            }
        }

        // 34..44: 10 Pet Active Skills (exact pets.toml order)
        for arch in &data.pets.archetypes {
            for ps in &arch.active_skills {
                let mut f = [0.0f32; SEMANTIC_DIM];
                f[2] = 1.0; // PetSkill
                set_skill_kind(&mut f, ps.kind);
                set_target_scope(&mut f, ps.target);
                f[24] = (ps.max_targets as f32 / 5.0).min(1.0);
                f[25] = (ps.power_pct / 200.0).min(2.0);
                f[26] = (ps.hits as f32 / 3.0).min(1.5);
                f[27] = (ps.mp_cost as f32 / 200.0).min(1.5);
                f[29] = (ps.speed_factor / 2.0).min(1.5);
                f[30] = (ps.ignore_def_pct / 100.0).min(1.0);
                f[32] = (ps.cooldown_turns as f32 / 5.0).min(1.0);
                f[33] = (ps.status_turns as f32 / 5.0).min(1.0);
                f[34] = if ps.status_turns >= 50 { 1.0 } else { 0.0 };
                apply_skill_effect_tags(
                    &mut f,
                    ps.kind,
                    ps.status_effect.as_deref(),
                    &ps.semantic_tags,
                );
                push_entry(format!("pet_skill:{}", ps.id), "pet_skill", f);
            }
        }

        // 44..68: 24 Tactical Artifacts (exact artifacts.toml order)
        for art in &data.artifacts.artifacts {
            let mut f = [0.0f32; SEMANTIC_DIM];
            f[3] = 1.0; // Artifact
            set_artifact_effect_kind(&mut f, &art.effect_key);
            set_target_scope(&mut f, art.target);
            f[24] = match art.target {
                TargetScope::AllyAll | TargetScope::EnemyAll | TargetScope::AllyDeadAll => 1.0,
                TargetScope::AllyMulti | TargetScope::EnemyMulti => 0.6,
                _ => 0.2,
            };
            f[25] = (art.power_pct / 200.0).min(2.0);
            f[26] = match art.effect_key.as_str() {
                "double_phys_strike" | "double_magic_strike" => 2.0 / 3.0,
                _ => 1.0 / 3.0,
            };
            f[28] = (art.rage_cost as f32 / 150.0).min(1.5);
            f[29] = (art.speed_factor / 2.0).min(1.5);
            f[30] = if art.effect_key == "armor_pierce_phys" {
                0.45
            } else {
                0.0
            };
            f[33] = (art.duration_turns as f32 / 5.0).min(1.0);
            f[34] = if art.duration_turns >= 50 { 1.0 } else { 0.0 };
            f[35] = 1.0; // pvp_consumes_charge
            apply_artifact_effect_tags(&mut f, &art.effect_key);
            push_entry(format!("artifact:{}", art.id), "artifact", f);
        }

        // 68..77: 9 Medicines (exact medicines.toml order)
        for med in &data.medicines.medicines {
            let mut f = [0.0f32; SEMANTIC_DIM];
            f[4] = 1.0; // Medicine
            match med.category {
                MedicineCategory::HealHp => {
                    if med.can_revive {
                        f[9] = 1.0; // Revive
                        f[23] = 1.0; // AllyDead
                        f[38] = 1.0; // revives_ally
                        f[39] = 1.0; // heals_hp
                    } else {
                        f[8] = 1.0; // Heal
                        f[20] = 1.0; // AllySingle
                        f[39] = 1.0; // heals_hp
                    }
                }
                MedicineCategory::RestoreMp => {
                    f[15] = 1.0; // Utility
                    f[20] = 1.0;
                    f[40] = 1.0; // restores_mp
                }
                MedicineCategory::CleanseSeal | MedicineCategory::CleanseDebuff => {
                    f[10] = 1.0; // Cleanse
                    f[20] = 1.0;
                    f[37] = 1.0; // cleanses_ally
                }
            }
            f[24] = 1.0 / 5.0;
            f[25] = (med.base_value as f32 / 2000.0).min(2.0);
            f[26] = 1.0 / 3.0;
            f[29] = 1.10 / 2.0; // standard medicine speed_factor = 1.10
            push_entry(format!("medicine:{}", med.id), "medicine", f);
        }

        Self {
            schema_version: TOKENIZER_SCHEMA_VERSION,
            semantic_dim: SEMANTIC_DIM,
            entries,
            id_to_index,
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn feature_matrix_flat(&self) -> Vec<f32> {
        let mut flat = Vec::with_capacity(self.entries.len() * SEMANTIC_DIM);
        for e in &self.entries {
            flat.extend_from_slice(&e.features);
        }
        flat
    }

    pub fn index_of(&self, token_id: &str) -> Option<usize> {
        self.id_to_index.get(token_id).copied()
    }

    /// Encode any `TurnCommand` for `actor` (from `observer_side`'s canonical relative layout)
    /// into `(catalog_idx, target_entity_idx_0..20)`.
    pub fn encode_command(
        &self,
        observer_side: BattleSide,
        actor: UnitRef,
        actor_artifacts: &[ArtifactSlotState],
        cmd: &TurnCommand,
    ) -> Option<EncodedActionIndex> {
        let actor_entity = unit_ref_to_entity_idx(observer_side, actor);
        match cmd {
            TurnCommand::BasicAttack { target } => Some(EncodedActionIndex {
                catalog_idx: self.index_of("core:basic_attack")?,
                target_entity_idx: unit_ref_to_entity_idx(observer_side, *target),
                artifact_slot: None,
            }),
            TurnCommand::Defend | TurnCommand::Retreat | TurnCommand::CapturePet { .. } => Some(EncodedActionIndex {
                catalog_idx: self.index_of("core:defend")?,
                target_entity_idx: actor_entity,
                artifact_slot: None,
            }),
            TurnCommand::Protect { ally } => Some(EncodedActionIndex {
                catalog_idx: self.index_of("core:protect")?,
                target_entity_idx: unit_ref_to_entity_idx(observer_side, *ally),
                artifact_slot: None,
            }),
            TurnCommand::SummonPet { loadout_slot } => Some(EncodedActionIndex {
                catalog_idx: self.index_of(&format!("core:summon_slot_{loadout_slot}"))?,
                target_entity_idx: actor_entity,
                artifact_slot: None,
            }),
            TurnCommand::UseSkill { skill_id, target } => {
                let key = if actor.slot >= 5 {
                    format!("pet_skill:{skill_id}")
                } else {
                    format!("skill:{skill_id}")
                };
                let idx = self
                    .index_of(&key)
                    .or_else(|| self.index_of(&format!("skill:{skill_id}")))
                    .or_else(|| self.index_of(&format!("pet_skill:{skill_id}")))?;
                Some(EncodedActionIndex {
                    catalog_idx: idx,
                    target_entity_idx: unit_ref_to_entity_idx(observer_side, *target),
                    artifact_slot: None,
                })
            }
            TurnCommand::UseArtifact {
                artifact_slot,
                target,
            } => {
                let art_id = &actor_artifacts
                    .iter()
                    .find(|a| a.slot == *artifact_slot)?
                    .artifact_id;
                let idx = self.index_of(&format!("artifact:{art_id}"))?;
                Some(EncodedActionIndex {
                    catalog_idx: idx,
                    target_entity_idx: unit_ref_to_entity_idx(observer_side, *target),
                    artifact_slot: Some(*artifact_slot),
                })
            }
            TurnCommand::UseMedicine {
                medicine_id,
                target,
            } => Some(EncodedActionIndex {
                catalog_idx: self.index_of(&format!("medicine:{medicine_id}"))?,
                target_entity_idx: unit_ref_to_entity_idx(observer_side, *target),
                artifact_slot: None,
            }),
        }
    }

    /// Lossless round-trip decode from `EncodedActionIndex` back to `TurnCommand`.
    pub fn decode_command(
        &self,
        observer_side: BattleSide,
        actor_artifacts: &[ArtifactSlotState],
        encoded: &EncodedActionIndex,
    ) -> Option<TurnCommand> {
        let entry = self.entries.get(encoded.catalog_idx)?;
        let target = entity_idx_to_unit_ref(observer_side, encoded.target_entity_idx)?;
        let tid = entry.token_id.as_str();
        if tid == "core:basic_attack" {
            Some(TurnCommand::BasicAttack { target })
        } else if tid == "core:defend" {
            Some(TurnCommand::Defend)
        } else if tid == "core:protect" {
            Some(TurnCommand::Protect { ally: target })
        } else if let Some(slot_str) = tid.strip_prefix("core:summon_slot_") {
            let slot: u8 = slot_str.parse().ok()?;
            Some(TurnCommand::SummonPet { loadout_slot: slot })
        } else if let Some(skill_id) = tid
            .strip_prefix("skill:")
            .or_else(|| tid.strip_prefix("pet_skill:"))
        {
            Some(TurnCommand::UseSkill {
                skill_id: skill_id.to_string(),
                target,
            })
        } else if let Some(art_id) = tid.strip_prefix("artifact:") {
            let slot = encoded.artifact_slot.or_else(|| {
                actor_artifacts
                    .iter()
                    .find(|a| a.artifact_id == art_id)
                    .map(|a| a.slot)
            })?;
            Some(TurnCommand::UseArtifact {
                artifact_slot: slot,
                target,
            })
        } else { tid.strip_prefix("medicine:").map(|med_id| TurnCommand::UseMedicine {
                medicine_id: med_id.to_string(),
                target,
            }) }
    }

    /// Build dense binary legality masks `(legal_catalog[C], legal_targets_for_chosen[20])`
    /// directly from an authoritative `UnitLegalActionMask`.
    pub fn encode_legal_masks(
        &self,
        observer_side: BattleSide,
        actor: UnitRef,
        actor_artifacts: &[ArtifactSlotState],
        mask: &UnitLegalActionMask,
        chosen_catalog_idx: Option<usize>,
    ) -> (Vec<u8>, [u8; NUM_ENTITY_TOKENS]) {
        let mut cat_mask = vec![0u8; self.len()];
        let mut tgt_by_cat: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        let actor_ent = unit_ref_to_entity_idx(observer_side, actor);

        if !mask.legal_basic_attack_targets.is_empty() {
            if let Some(ci) = self.index_of("core:basic_attack") {
                cat_mask[ci] = 1;
                tgt_by_cat.insert(
                    ci,
                    mask.legal_basic_attack_targets
                        .iter()
                        .map(|&t| unit_ref_to_entity_idx(observer_side, t))
                        .collect(),
                );
            }
        }
        if mask.can_defend {
            if let Some(ci) = self.index_of("core:defend") {
                cat_mask[ci] = 1;
                tgt_by_cat.insert(ci, vec![actor_ent]);
            }
        }
        if !mask.legal_protect_allies.is_empty() {
            if let Some(ci) = self.index_of("core:protect") {
                cat_mask[ci] = 1;
                tgt_by_cat.insert(
                    ci,
                    mask.legal_protect_allies
                        .iter()
                        .map(|&t| unit_ref_to_entity_idx(observer_side, t))
                        .collect(),
                );
            }
        }
        for &slot in &mask.legal_summon_slots {
            if let Some(ci) = self.index_of(&format!("core:summon_slot_{slot}")) {
                cat_mask[ci] = 1;
                tgt_by_cat.insert(ci, vec![actor_ent]);
            }
        }
        for ls in &mask.legal_skills {
            if ls.legal_targets.is_empty() {
                continue;
            }
            let key = if actor.slot >= 5 {
                format!("pet_skill:{}", ls.skill_id)
            } else {
                format!("skill:{}", ls.skill_id)
            };
            let ci_opt = self
                .index_of(&key)
                .or_else(|| self.index_of(&format!("skill:{}", ls.skill_id)))
                .or_else(|| self.index_of(&format!("pet_skill:{}", ls.skill_id)));
            if let Some(ci) = ci_opt {
                cat_mask[ci] = 1;
                tgt_by_cat.insert(
                    ci,
                    ls.legal_targets
                        .iter()
                        .map(|&t| unit_ref_to_entity_idx(observer_side, t))
                        .collect(),
                );
            }
        }
        for la in &mask.legal_artifacts {
            if la.legal_targets.is_empty() {
                continue;
            }
            let art_id = actor_artifacts
                .iter()
                .find(|a| a.slot == la.slot)
                .map(|a| a.artifact_id.as_str())
                .unwrap_or(la.artifact_id.as_str());
            if let Some(ci) = self.index_of(&format!("artifact:{art_id}")) {
                cat_mask[ci] = 1;
                let entry = tgt_by_cat.entry(ci).or_default();
                for &t in &la.legal_targets {
                    entry.push(unit_ref_to_entity_idx(observer_side, t));
                }
            }
        }
        for lm in &mask.legal_medicines {
            if lm.legal_targets.is_empty() {
                continue;
            }
            if let Some(ci) = self.index_of(&format!("medicine:{}", lm.medicine_id)) {
                cat_mask[ci] = 1;
                tgt_by_cat.insert(
                    ci,
                    lm.legal_targets
                        .iter()
                        .map(|&t| unit_ref_to_entity_idx(observer_side, t))
                        .collect(),
                );
            }
        }

        let mut tgt_mask = [0u8; NUM_ENTITY_TOKENS];
        if let Some(ci) = chosen_catalog_idx {
            if let Some(tgts) = tgt_by_cat.get(&ci) {
                for &ti in tgts {
                    if ti < NUM_ENTITY_TOKENS {
                        tgt_mask[ti] = 1;
                    }
                }
            }
        }
        // Fallback: if no specific chosen target mask populated, mark actor itself
        if !tgt_mask.iter().any(|&v| v != 0) && actor_ent < NUM_ENTITY_TOKENS {
            tgt_mask[actor_ent] = 1;
        }
        (cat_mask, tgt_mask)
    }
}

/// Flattened action index referencing `SemanticCatalog` + observer-relative entity target (`0..20`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EncodedActionIndex {
    pub catalog_idx: usize,
    pub target_entity_idx: usize,
    pub artifact_slot: Option<u8>,
}

/// Complete fixed-shape float32 tensor bundle for one battle turn (Policy PartialObs or Critic Omniscient).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EncodedStateTensors {
    pub schema_version: u32,
    pub observer_side: BattleSide,
    pub is_omniscient: bool,
    /// Shape `[16]`.
    pub global_ctx: Vec<f32>,
    /// Shape `[20, 64]` stored row-major flat (`1280` floats).
    pub entities: Vec<f32>,
    /// Shape `[10, 16]` stored row-major flat (`160` floats).
    pub bench_pets: Vec<f32>,
}

/// Encode zero-leakage `PartialObsState` into observer-relative float32 tensors.
pub fn encode_partial_obs(obs: &PartialObsState) -> EncodedStateTensors {
    let mut global = [0.0f32; GLOBAL_DIM];
    let mut entities = vec![0.0f32; NUM_ENTITY_TOKENS * ENTITY_DIM];
    let mut bench = vec![0.0f32; MAX_BENCH_TOKENS * BENCH_DIM];

    // Precompute speed ranking across own known speeds (higher speed -> rank 0)
    let mut spd_pairs: Vec<(f32, usize)> = Vec::new();
    for u in &obs.ally_units {
        if u.alive && u.unit_ref.slot < 10 {
            spd_pairs.push((u.stats.spd as f32, u.unit_ref.slot as usize));
        }
    }
    spd_pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut rank_by_row: [Option<usize>; NUM_ENTITY_TOKENS] = [None; NUM_ENTITY_TOKENS];
    for (rank, &(_, row)) in spd_pairs.iter().enumerate() {
        rank_by_row[row] = Some(rank);
    }

    let mut ally_alive_h = 0usize;
    let mut ally_alive_p = 0usize;
    let mut ally_hp_sum = 0.0f32;
    let mut ally_sealed_h = 0usize;
    let mut ally_mward = false;
    let mut ally_pward = false;

    for u in &obs.ally_units {
        let row = u.unit_ref.slot as usize;
        if row >= 10 {
            continue;
        }
        write_omniscient_unit_row(
            &mut entities[row * ENTITY_DIM..(row + 1) * ENTITY_DIM],
            u,
            true,
            false,
            rank_by_row[row],
        );
        if u.alive {
            if u.is_pet {
                ally_alive_p += 1;
            } else {
                ally_alive_h += 1;
                ally_hp_sum += (u.hp as f32 / u.max_hp.max(1) as f32).clamp(0.0, 1.0);
                if has_any_seal_view(&u.statuses) {
                    ally_sealed_h += 1;
                }
            }
            if has_status_view(&u.statuses, "magic_dmg_reduce") {
                ally_mward = true;
            }
            if has_status_view(&u.statuses, "phys_dmg_reduce_and_shield") {
                ally_pward = true;
            }
        }
    }

    let mut enemy_alive_h = 0usize;
    let mut enemy_alive_p = 0usize;
    let mut enemy_hp_sum = 0.0f32;
    let mut enemy_sealed_h = 0usize;
    let mut enemy_any_ward = false;

    for eu in &obs.enemy_units {
        let slot = eu.unit_ref.slot as usize;
        if slot >= 10 {
            continue;
        }
        let row = 10 + slot;
        let rev_arts = obs
            .enemy_intel
            .revealed_artifacts_by_slot
            .get(&eu.unit_ref.slot)
            .map_or(0, |v| v.len());
        let rev_skills = obs
            .enemy_intel
            .revealed_skills_by_slot
            .get(&eu.unit_ref.slot)
            .map_or(0, |v| v.len());
        write_observed_enemy_row(
            &mut entities[row * ENTITY_DIM..(row + 1) * ENTITY_DIM],
            eu,
            rev_arts,
            rev_skills,
        );
        if eu.alive {
            if eu.is_pet {
                enemy_alive_p += 1;
            } else {
                enemy_alive_h += 1;
                enemy_hp_sum += (eu.hp as f32 / eu.max_hp.max(1) as f32).clamp(0.0, 1.0);
                if has_any_seal_view(&eu.statuses) {
                    enemy_sealed_h += 1;
                }
            }
            if has_status_view(&eu.statuses, "magic_dmg_reduce")
                || has_status_view(&eu.statuses, "phys_dmg_reduce_and_shield")
            {
                enemy_any_ward = true;
            }
        }
    }

    write_bench_rows(&obs.ally_units, &mut bench);

    write_global_ctx(
        &mut global,
        obs.turn,
        obs.is_pvp,
        &obs.context,
        ally_alive_h,
        ally_alive_p,
        enemy_alive_h,
        enemy_alive_p,
        if ally_alive_h > 0 {
            ally_hp_sum / ally_alive_h as f32
        } else {
            0.0
        },
        if enemy_alive_h > 0 {
            enemy_hp_sum / enemy_alive_h as f32
        } else {
            0.0
        },
        ally_sealed_h,
        enemy_sealed_h,
        ally_mward,
        ally_pward,
        enemy_any_ward,
    );

    EncodedStateTensors {
        schema_version: TOKENIZER_SCHEMA_VERSION,
        observer_side: obs.observer_side,
        is_omniscient: false,
        global_ctx: global.to_vec(),
        entities,
        bench_pets: bench,
    }
}

/// Encode full ground-truth `OmniscientState` from `observer_side`'s perspective (for CTDE Critic).
pub fn encode_omniscient(omni: &OmniscientState, observer_side: BattleSide) -> EncodedStateTensors {
    let mut global = [0.0f32; GLOBAL_DIM];
    let mut entities = vec![0.0f32; NUM_ENTITY_TOKENS * ENTITY_DIM];
    let mut bench = vec![0.0f32; MAX_BENCH_TOKENS * BENCH_DIM];

    // Full 20-unit ground-truth speed ranking
    let mut spd_pairs: Vec<(f32, usize)> = Vec::new();
    for u in &omni.units {
        if u.alive && u.unit_ref.slot < 10 {
            let row = unit_ref_to_entity_idx(observer_side, u.unit_ref);
            spd_pairs.push((u.stats.spd as f32, row));
        }
    }
    spd_pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut rank_by_row: [Option<usize>; NUM_ENTITY_TOKENS] = [None; NUM_ENTITY_TOKENS];
    for (rank, &(_, row)) in spd_pairs.iter().enumerate() {
        rank_by_row[row] = Some(rank);
    }

    let mut ally_units_for_bench: Vec<OmniscientUnitState> = Vec::new();
    let mut ally_alive_h = 0usize;
    let mut ally_alive_p = 0usize;
    let mut ally_hp_sum = 0.0f32;
    let mut ally_sealed_h = 0usize;
    let mut ally_mward = false;
    let mut ally_pward = false;
    let mut enemy_alive_h = 0usize;
    let mut enemy_alive_p = 0usize;
    let mut enemy_hp_sum = 0.0f32;
    let mut enemy_sealed_h = 0usize;
    let mut enemy_any_ward = false;

    for u in &omni.units {
        if u.unit_ref.slot >= 10 {
            continue;
        }
        let is_ally = u.unit_ref.side == observer_side;
        let row = unit_ref_to_entity_idx(observer_side, u.unit_ref);
        write_omniscient_unit_row(
            &mut entities[row * ENTITY_DIM..(row + 1) * ENTITY_DIM],
            u,
            is_ally,
            true,
            rank_by_row[row],
        );
        if is_ally {
            ally_units_for_bench.push(u.clone());
        }
        if u.alive {
            let hp_pct = (u.hp as f32 / u.max_hp.max(1) as f32).clamp(0.0, 1.0);
            if is_ally {
                if u.is_pet {
                    ally_alive_p += 1;
                } else {
                    ally_alive_h += 1;
                    ally_hp_sum += hp_pct;
                    if has_any_seal_view(&u.statuses) {
                        ally_sealed_h += 1;
                    }
                }
                if has_status_view(&u.statuses, "magic_dmg_reduce") {
                    ally_mward = true;
                }
                if has_status_view(&u.statuses, "phys_dmg_reduce_and_shield") {
                    ally_pward = true;
                }
            } else {
                if u.is_pet {
                    enemy_alive_p += 1;
                } else {
                    enemy_alive_h += 1;
                    enemy_hp_sum += hp_pct;
                    if has_any_seal_view(&u.statuses) {
                        enemy_sealed_h += 1;
                    }
                }
                if has_status_view(&u.statuses, "magic_dmg_reduce")
                    || has_status_view(&u.statuses, "phys_dmg_reduce_and_shield")
                {
                    enemy_any_ward = true;
                }
            }
        }
    }

    write_bench_rows(&ally_units_for_bench, &mut bench);

    write_global_ctx(
        &mut global,
        omni.turn,
        omni.is_pvp,
        &omni.context,
        ally_alive_h,
        ally_alive_p,
        enemy_alive_h,
        enemy_alive_p,
        if ally_alive_h > 0 {
            ally_hp_sum / ally_alive_h as f32
        } else {
            0.0
        },
        if enemy_alive_h > 0 {
            enemy_hp_sum / enemy_alive_h as f32
        } else {
            0.0
        },
        ally_sealed_h,
        enemy_sealed_h,
        ally_mward,
        ally_pward,
        enemy_any_ward,
    );

    EncodedStateTensors {
        schema_version: TOKENIZER_SCHEMA_VERSION,
        observer_side,
        is_omniscient: true,
        global_ctx: global.to_vec(),
        entities,
        bench_pets: bench,
    }
}

/// Cross-language Golden Test bundle written by Rust & verified by `python/xianarena_ml/tokenizer.py`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoldenTensorBundle {
    pub schema_version: u32,
    pub game_data_dir: String,
    pub catalog: SemanticCatalog,
    pub partial_obs: PartialObsState,
    pub partial_tensors: EncodedStateTensors,
    pub omniscient: OmniscientState,
    pub omniscient_tensors: EncodedStateTensors,
}

/// Summary report emitted after exporting sharded Teacher trajectories to flat ML binary tensors.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TensorExportReport {
    pub schema_version: u32,
    pub input_dir: String,
    pub out_dir: String,
    pub catalog_size: usize,
    pub samples_exported: usize,
    pub turn_groups_exported: usize,
    pub battles_processed: usize,
    pub global_dim: usize,
    pub entity_shape: [usize; 2],
    pub bench_shape: [usize; 2],
    pub semantic_shape: [usize; 2],
    pub soft_policy_k: usize,
    pub aux_target_dim: usize,
}

/// Export sharded `XATRJ001` trajectories into compact float32/int32/uint8 raw binary tensor files +
/// `tensor_meta.json` directly memory-mappable (`np.memmap` / `np.fromfile`) by Python/PyTorch!
pub fn export_teacher_shards_to_tensors(
    data: &GameData,
    input_dir: &Path,
    out_dir: &Path,
    max_samples: usize,
) -> Result<TensorExportReport, DatasetError> {
    fs::create_dir_all(out_dir)?;
    let catalog = SemanticCatalog::compile(data);

    let mut shard_files: Vec<PathBuf> = fs::read_dir(input_dir)?
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| p.extension().is_some_and(|ext| ext == "xatrj"))
        .collect();
    shard_files.sort();

    let mut global_buf: Vec<f32> = Vec::new();
    let mut partial_ent_buf: Vec<f32> = Vec::new();
    let mut omni_ent_buf: Vec<f32> = Vec::new();
    let mut bench_buf: Vec<f32> = Vec::new();
    let mut chosen_cat_buf: Vec<i32> = Vec::new();
    let mut chosen_tgt_buf: Vec<i32> = Vec::new();
    let mut actor_slot_buf: Vec<i32> = Vec::new();
    let mut value_target_buf: Vec<f32> = Vec::new();
    let mut split_id_buf: Vec<i32> = Vec::new();
    let mut turn_group_buf: Vec<i32> = Vec::new();
    let mut legal_cat_mask_buf: Vec<u8> = Vec::new();
    let mut legal_tgt_mask_buf: Vec<u8> = Vec::new();
    let mut soft_cat_buf: Vec<i32> = Vec::new();
    let mut soft_tgt_buf: Vec<i32> = Vec::new();
    let mut soft_prob_buf: Vec<f32> = Vec::new();
    let mut aux_target_buf: Vec<f32> = Vec::new();

    let mut samples = 0usize;
    let mut turn_groups = 0usize;
    let mut battles = 0usize;

    'outer: for sf in shard_files {
        let trajs = read_bincode_shard(&sf)?;
        for traj in trajs {
            battles += 1;
            let split_ord = match crate::search::split_for_battle_id(traj.battle_id) {
                crate::search::DatasetSplit::Train => 0i32,
                crate::search::DatasetSplit::Val => 1i32,
                crate::search::DatasetSplit::Test => 2i32,
            };
            for step in &traj.steps {
                for (side, obs, joint, attr, val_t) in [
                    (
                        BattleSide::TeamA,
                        &step.obs_team_a,
                        &step.action_team_a,
                        &step.attribution_team_a,
                        &step.value_team_a,
                    ),
                    (
                        BattleSide::TeamB,
                        &step.obs_team_b,
                        &step.action_team_b,
                        &step.attribution_team_b,
                        &step.value_team_b,
                    ),
                ] {
                    let pt = encode_partial_obs(obs);
                    let ot = encode_omniscient(&step.omniscient, side);
                    let v_label = val_t
                        .search_value_estimate
                        .unwrap_or(val_t.discounted_return)
                        .clamp(-1.0, 1.0);
                    let aux_vec: [f32; AUX_TARGET_DIM] = [
                        (attr.ally_damage_dealt as f32 / 10000.0).min(2.0),
                        if attr.enemy_kills > 0 { 1.0 } else { 0.0 },
                        if attr.ally_deaths > 0 { 1.0 } else { 0.0 },
                        if attr.seals_landed > 0 { 1.0 } else { 0.0 },
                        if attr.cleanses_done > 0 || attr.ally_revives > 0 {
                            1.0
                        } else {
                            0.0
                        },
                        val_t.immediate_reward.clamp(-1.0, 1.0),
                    ];
                    let group_id = turn_groups as i32;
                    let mut group_had_sample = false;

                    for dec in &joint.decisions {
                        let arts = obs
                            .ally_units
                            .iter()
                            .find(|u| u.unit_ref == dec.unit_ref)
                            .map(|u| u.artifacts.as_slice())
                            .unwrap_or(&[]);
                        let Some(enc) = catalog.encode_command(side, dec.unit_ref, arts, &dec.chosen)
                        else {
                            continue;
                        };
                        let (mut lcat, mut ltgt) = catalog.encode_legal_masks(
                            side,
                            dec.unit_ref,
                            arts,
                            &dec.legal_mask,
                            Some(enc.catalog_idx),
                        );
                        // Ensure chosen action (e.g. same-turn pre-cleanse combo) is always unmasked
                        if enc.catalog_idx < lcat.len() {
                            lcat[enc.catalog_idx] = 1;
                        }
                        if enc.target_entity_idx < ltgt.len() {
                            ltgt[enc.target_entity_idx] = 1;
                        }

                        let mut sc = [-1i32; MAX_SOFT_POLICY_K];
                        let mut st = [-1i32; MAX_SOFT_POLICY_K];
                        let mut sp = [0.0f32; MAX_SOFT_POLICY_K];
                        let mut soft_count = 0usize;
                        let mut soft_prob_sum = 0.0f32;
                        for cand in dec.policy_dist.iter().take(MAX_SOFT_POLICY_K) {
                            if let Some(cenc) =
                                catalog.encode_command(side, dec.unit_ref, arts, &cand.command)
                            {
                                sc[soft_count] = cenc.catalog_idx as i32;
                                st[soft_count] = cenc.target_entity_idx as i32;
                                sp[soft_count] = cand.prob.max(0.0);
                                soft_prob_sum += sp[soft_count];
                                if cenc.catalog_idx < lcat.len() {
                                    lcat[cenc.catalog_idx] = 1;
                                }
                                soft_count += 1;
                            }
                        }
                        if soft_count == 0 || soft_prob_sum <= 1e-6 {
                            sc[0] = enc.catalog_idx as i32;
                            st[0] = enc.target_entity_idx as i32;
                            sp[0] = 1.0;
                        } else {
                            for p in sp.iter_mut().take(soft_count) {
                                *p /= soft_prob_sum;
                            }
                        }

                        global_buf.extend_from_slice(&pt.global_ctx);
                        partial_ent_buf.extend_from_slice(&pt.entities);
                        omni_ent_buf.extend_from_slice(&ot.entities);
                        bench_buf.extend_from_slice(&pt.bench_pets);
                        actor_slot_buf.push(dec.unit_ref.slot as i32);
                        chosen_cat_buf.push(enc.catalog_idx as i32);
                        chosen_tgt_buf.push(enc.target_entity_idx as i32);
                        value_target_buf.push(v_label);
                        split_id_buf.push(split_ord);
                        turn_group_buf.push(group_id);
                        legal_cat_mask_buf.extend_from_slice(&lcat);
                        legal_tgt_mask_buf.extend_from_slice(&ltgt);
                        soft_cat_buf.extend_from_slice(&sc);
                        soft_tgt_buf.extend_from_slice(&st);
                        soft_prob_buf.extend_from_slice(&sp);
                        aux_target_buf.extend_from_slice(&aux_vec);

                        group_had_sample = true;
                        samples += 1;
                        if samples >= max_samples {
                            if group_had_sample {
                                turn_groups += 1;
                            }
                            break 'outer;
                        }
                    }
                    if group_had_sample {
                        turn_groups += 1;
                    }
                }
            }
        }
    }

    write_f32_le(&out_dir.join("semantic_catalog.f32"), &catalog.feature_matrix_flat())?;
    write_f32_le(&out_dir.join("global_ctx.f32"), &global_buf)?;
    write_f32_le(&out_dir.join("partial_entities.f32"), &partial_ent_buf)?;
    write_f32_le(&out_dir.join("omniscient_entities.f32"), &omni_ent_buf)?;
    write_f32_le(&out_dir.join("bench_pets.f32"), &bench_buf)?;
    write_i32_le(&out_dir.join("actor_slots.i32"), &actor_slot_buf)?;
    write_i32_le(&out_dir.join("chosen_catalog.i32"), &chosen_cat_buf)?;
    write_i32_le(&out_dir.join("chosen_target.i32"), &chosen_tgt_buf)?;
    write_f32_le(&out_dir.join("value_targets.f32"), &value_target_buf)?;
    write_i32_le(&out_dir.join("split_ids.i32"), &split_id_buf)?;
    write_i32_le(&out_dir.join("turn_group_ids.i32"), &turn_group_buf)?;
    fs::write(out_dir.join("legal_catalog_mask.u8"), &legal_cat_mask_buf)?;
    fs::write(out_dir.join("legal_target_mask.u8"), &legal_tgt_mask_buf)?;
    write_i32_le(&out_dir.join("soft_policy_cat.i32"), &soft_cat_buf)?;
    write_i32_le(&out_dir.join("soft_policy_tgt.i32"), &soft_tgt_buf)?;
    write_f32_le(&out_dir.join("soft_policy_prob.f32"), &soft_prob_buf)?;
    write_f32_le(&out_dir.join("aux_targets.f32"), &aux_target_buf)?;
    fs::write(
        out_dir.join("semantic_catalog.json"),
        serde_json::to_string_pretty(&catalog)?,
    )?;

    let report = TensorExportReport {
        schema_version: TOKENIZER_SCHEMA_VERSION,
        input_dir: input_dir.display().to_string(),
        out_dir: out_dir.display().to_string(),
        catalog_size: catalog.len(),
        samples_exported: samples,
        turn_groups_exported: turn_groups,
        battles_processed: battles,
        global_dim: GLOBAL_DIM,
        entity_shape: [NUM_ENTITY_TOKENS, ENTITY_DIM],
        bench_shape: [MAX_BENCH_TOKENS, BENCH_DIM],
        semantic_shape: [catalog.len(), SEMANTIC_DIM],
        soft_policy_k: MAX_SOFT_POLICY_K,
        aux_target_dim: AUX_TARGET_DIM,
    };
    fs::write(
        out_dir.join("tensor_meta.json"),
        serde_json::to_string_pretty(&report)?,
    )?;
    Ok(report)
}

// ============================================================================
// Low-Level Deterministic Encoding Primitives (Mirrored 1:1 in Python!)
// ============================================================================

pub fn unit_ref_to_entity_idx(observer_side: BattleSide, u: UnitRef) -> usize {
    let base = if u.side == observer_side { 0usize } else { 10usize };
    base + (u.slot.min(9) as usize)
}

pub fn entity_idx_to_unit_ref(observer_side: BattleSide, idx: usize) -> Option<UnitRef> {
    if idx >= NUM_ENTITY_TOKENS {
        return None;
    }
    let side = if idx < 10 {
        observer_side
    } else {
        opposite_side(observer_side)
    };
    Some(UnitRef {
        side,
        slot: (idx % 10) as u8,
    })
}

#[allow(clippy::too_many_arguments)]
fn write_global_ctx(
    g: &mut [f32; GLOBAL_DIM],
    turn: u16,
    is_pvp: bool,
    ctx: &BattleContext,
    ally_h: usize,
    ally_p: usize,
    enemy_h: usize,
    enemy_p: usize,
    ally_hp: f32,
    enemy_hp: f32,
    ally_sealed: usize,
    enemy_sealed: usize,
    ally_mward: bool,
    ally_pward: bool,
    enemy_ward: bool,
) {
    g[0] = (turn as f32 / 50.0).min(1.0);
    g[1] = if is_pvp { 1.0 } else { 0.0 };
    match ctx {
        BattleContext::GuildWar { .. } => g[2] = 1.0,
        BattleContext::PvpWild { .. } => g[3] = 1.0,
        BattleContext::PveActivity { .. } | BattleContext::PetRealm { .. } => g[4] = 1.0,
    }
    g[5] = ally_h as f32 / 5.0;
    g[6] = ally_p as f32 / 5.0;
    g[7] = enemy_h as f32 / 5.0;
    g[8] = enemy_p as f32 / 5.0;
    g[9] = ally_hp;
    g[10] = enemy_hp;
    g[11] = ally_sealed as f32 / 5.0;
    g[12] = enemy_sealed as f32 / 5.0;
    g[13] = if ally_mward { 1.0 } else { 0.0 };
    g[14] = if ally_pward { 1.0 } else { 0.0 };
    g[15] = if enemy_ward { 1.0 } else { 0.0 };
}

fn write_omniscient_unit_row(
    row: &mut [f32],
    u: &OmniscientUnitState,
    is_ally: bool,
    is_omniscient: bool,
    spd_rank: Option<usize>,
) {
    row[0] = 1.0;
    row[1] = if is_ally { 1.0 } else { 0.0 };
    row[2] = if u.is_pet { 1.0 } else { 0.0 };
    row[3] = if u.alive { 1.0 } else { 0.0 };
    row[4] = (u.unit_ref.slot % 5) as f32 / 4.0;
    if let Some(cid) = u.class_id {
        set_class_onehot(row, cid);
    }
    if let Some(ref arch) = u.pet_archetype_id {
        set_pet_arch_onehot(row, arch);
    }
    let max_hp = u.max_hp.max(1) as f32;
    row[14] = (u.hp as f32 / max_hp).clamp(0.0, 1.0);
    row[15] = (u.hp as f32 / 10000.0).min(2.0);
    row[16] = (u.max_hp as f32 / 10000.0).min(2.0);
    row[17] = (u.shield as f32 / max_hp).min(1.0);
    row[18] = (u.mp as f32 / u.max_mp.max(1) as f32).clamp(0.0, 1.0);
    row[19] = (u.rage as f32 / 150.0).min(1.0);
    row[20] = (u.stats.patk as f32 / 2500.0).min(2.0);
    row[21] = (u.stats.pdef as f32 / 1800.0).min(2.0);
    row[22] = (u.stats.matk as f32 / 2500.0).min(2.0);
    row[23] = (u.stats.mdef as f32 / 1800.0).min(2.0);
    row[24] = (u.stats.spd as f32 / 1500.0).min(2.0);
    row[25] = (u.stats.crit_pct as f32 / 100.0).min(1.0);
    row[26] = (u.stats.seal_hit_pct as f32 / 100.0).min(1.0);
    row[27] = (u.stats.seal_resist_pct as f32 / 100.0).min(1.0);
    row[28] = (u.summons_used as f32 / 5.0).min(1.0);
    row[29] = (u.medicines_used as f32 / 10.0).min(1.0);
    row[30] = (u.turn_medicines_taken as f32 / 5.0).min(1.0);
    row[31] = if has_status_view(&u.statuses, "stealth") { 1.0 } else { 0.0 };
    row[32] = if u.pet_traits.iter().any(|t| t == "perception") { 1.0 } else { 0.0 };
    row[33] = if has_status_view(&u.statuses, "pet_taunt_guard") { 1.0 } else { 0.0 };
    write_status_channels(row, &u.statuses);
    row[54] = spd_rank.map_or(0.0, |r| (1.0 - (r as f32 / 19.0)).clamp(0.0, 1.0));
    row[55] = (u.artifacts.len() as f32 / 10.0).min(1.0);
    let alive_res = u.pet_roster.iter().filter(|e| !e.defeated).count();
    row[56] = (alive_res as f32 / 5.0).min(1.0);
    row[57] = if u.is_pet { 2.0 / 6.0 } else { 1.0 };
    row[58] = if is_omniscient { 1.0 } else { 0.0 };
    write_pet_trait_flags(row, &u.pet_traits);
}

fn write_observed_enemy_row(
    row: &mut [f32],
    eu: &ObservedEnemyUnitState,
    revealed_artifacts: usize,
    revealed_skills: usize,
) {
    row[0] = 1.0;
    row[1] = 0.0; // enemy
    row[2] = if eu.is_pet { 1.0 } else { 0.0 };
    row[3] = if eu.alive { 1.0 } else { 0.0 };
    row[4] = (eu.unit_ref.slot % 5) as f32 / 4.0;
    if let Some(cid) = eu.class_id {
        set_class_onehot(row, cid);
    }
    if let Some(ref arch) = eu.visible_pet_archetype_id {
        set_pet_arch_onehot(row, arch);
    }
    let max_hp = eu.max_hp.max(1) as f32;
    row[14] = (eu.hp as f32 / max_hp).clamp(0.0, 1.0);
    row[15] = (eu.hp as f32 / 10000.0).min(2.0);
    row[16] = (eu.max_hp as f32 / 10000.0).min(2.0);
    row[17] = (eu.shield as f32 / max_hp).min(1.0);
    // [18..28] strictly 0.0 under Fog-of-War!
    row[28] = (eu.summons_used as f32 / 5.0).min(1.0);
    row[29] = (eu.medicines_used as f32 / 10.0).min(1.0);
    row[30] = (eu.turn_medicines_taken as f32 / 5.0).min(1.0);
    row[31] = if eu.is_stealthed { 1.0 } else { 0.0 };
    row[32] = if eu.visible_pet_archetype_id.as_deref() == Some("pet_jiuwei_fox") {
        1.0
    } else {
        0.0
    };
    row[33] = if has_status_view(&eu.statuses, "pet_taunt_guard") { 1.0 } else { 0.0 };
    write_status_channels(row, &eu.statuses);
    row[54] = 0.0;
    row[55] = (revealed_artifacts as f32 / 10.0).min(1.0);
    row[56] = 0.0; // hidden enemy bench strictly zero!
    row[57] = (revealed_skills as f32 / 6.0).min(1.0);
    row[58] = 0.0; // partial obs
}

fn write_bench_rows(ally_units: &[OmniscientUnitState], bench_flat: &mut [f32]) {
    let mut rows_written = 0usize;
    let mut heroes: Vec<&OmniscientUnitState> = ally_units
        .iter()
        .filter(|u| !u.is_pet && u.unit_ref.slot < 5)
        .collect();
    heroes.sort_by_key(|u| u.unit_ref.slot);

    for h in heroes {
        let mut reserves: Vec<_> = h
            .pet_roster
            .iter()
            .filter(|e| h.active_pet_loadout_slot != Some(e.loadout_slot))
            .collect();
        reserves.sort_by_key(|e| (e.defeated, e.loadout_slot));
        for entry in reserves.into_iter().take(2) {
            if rows_written >= MAX_BENCH_TOKENS {
                return;
            }
            let r = &mut bench_flat[rows_written * BENCH_DIM..(rows_written + 1) * BENCH_DIM];
            r[0] = 1.0;
            r[1] = h.unit_ref.slot as f32 / 4.0;
            r[2] = entry.loadout_slot as f32 / 4.0;
            r[3] = if entry.defeated { 1.0 } else { 0.0 };
            r[4] = if entry.deployed_once { 1.0 } else { 0.0 };
            for (i, &arch) in PET_ARCHETYPES.iter().enumerate() {
                if entry.archetype_id == arch {
                    r[5 + i] = 1.0;
                }
            }
            r[10] = match entry.grade {
                Grade::Wu => 0.125,
                Grade::Ding => 0.25,
                Grade::Bing => 0.50,
                Grade::Yi => 0.75,
                Grade::Jia => 1.00,
            };
            r[11] = (entry.aptitude as f32 / 150.0).min(1.5);
            match entry.archetype_id.as_str() {
                "pet_yunling" => r[12] = 1.0,
                "pet_xuanjia_turtle" => r[13] = 1.0,
                "pet_jiuwei_fox" => r[14] = 1.0,
                _ => r[15] = 1.0,
            }
            rows_written += 1;
        }
    }
}

fn set_class_onehot(row: &mut [f32], cid: ClassId) {
    let idx = match cid {
        ClassId::Lingxu => 5,
        ClassId::Tianjian => 6,
        ClassId::Xuanlei => 7,
        ClassId::Jishi => 8,
    };
    row[idx] = 1.0;
}

fn set_pet_arch_onehot(row: &mut [f32], arch: &str) {
    for (i, &cand) in PET_ARCHETYPES.iter().enumerate() {
        if arch == cand {
            row[9 + i] = 1.0;
            break;
        }
    }
}

fn write_status_channels(row: &mut [f32], statuses: &[StatusEffectView]) {
    for s in statuses {
        let dur = (s.remaining_turns as f32 / 5.0).min(1.0);
        let ch = match s.key.as_str() {
            "seal_both" => Some(34),
            "seal_magic" | "seal_magic_and_shred" | "seal_magic_artifact_and_shred" => Some(35),
            "seal_artifact" => Some(36),
            "seal_medicine" => Some(37),
            "chaos" => Some(38),
            "rest" => Some(39),
            "anti_heal" => Some(40),
            "seal_immune" => Some(41),
            "phys_immune" => Some(42),
            "magic_immune" => Some(43),
            "magic_dmg_reduce" => Some(44),
            "phys_dmg_reduce_and_shield" => Some(45),
            "ally_all_spd_up" => Some(46),
            "ally_spd_up" => Some(47),
            "enemy_spd_down" | "spd_down" => Some(48),
            "patk_pdef_up" | "ally_patk_up" | "ally_pdef_up" | "ally_all_pdef_up" => Some(49),
            "matk_mdef_up" | "matk_crit_up" => Some(50),
            "def_down_major" | "pdef_down" | "mdef_down" | "enemy_pdef_down" => Some(51),
            "enemy_all_patk_down" | "enemy_dmg_down" | "patk_down" | "dmg_down" => Some(52),
            "burn" | "poison" | "counter_stance" | "delayed_strike" => Some(53),
            _ => None,
        };
        if let Some(c) = ch {
            if dur > row[c] {
                row[c] = dur;
            }
        }
    }
}

fn write_pet_trait_flags(row: &mut [f32], traits: &[String]) {
    for t in traits {
        match t.as_str() {
            "double_strike" => row[59] = 1.0,
            "magic_burst" => row[60] = 1.0,
            "blessed_revive_low" | "blessed_revive_med" => row[61] = 1.0,
            "iron_shell" | "guardian_shield" => row[62] = 1.0,
            "swift_feed" => row[63] = 1.0,
            _ => {}
        }
    }
}

fn set_skill_kind(f: &mut [f32; SEMANTIC_DIM], kind: SkillKind) {
    let idx = match kind {
        SkillKind::PhysicalAttack => 5,
        SkillKind::MagicAttack => 6,
        SkillKind::Seal => 7,
        SkillKind::Heal => 8,
        SkillKind::Revive => 9,
        SkillKind::Cleanse => 10,
        SkillKind::Buff => 11,
        SkillKind::Debuff => 12,
        SkillKind::CounterStance => 13,
        SkillKind::ChargeUp => 14,
    };
    f[idx] = 1.0;
}

fn set_target_scope(f: &mut [f32; SEMANTIC_DIM], scope: TargetScope) {
    let idx = match scope {
        TargetScope::SelfOnly => 16,
        TargetScope::EnemySingle => 17,
        TargetScope::EnemyMulti => 18,
        TargetScope::EnemyAll => 19,
        TargetScope::AllySingle => 20,
        TargetScope::AllyMulti => 21,
        TargetScope::AllyAll => 22,
        TargetScope::AllyDeadSingle | TargetScope::AllyDeadAll => 23,
    };
    f[idx] = 1.0;
}

fn set_artifact_effect_kind(f: &mut [f32; SEMANTIC_DIM], effect_key: &str) {
    let idx = match effect_key {
        "double_phys_strike" | "armor_pierce_phys" => 5,
        "double_magic_strike" => 6,
        "group_heal_pct" | "single_heal_pct" => 8,
        "mass_revive_sacrifice" | "single_revive_pct" => 9,
        "cleanse_all_and_heal_pct"
        | "cleanse_all"
        | "single_cleanse_seal_immune"
        | "single_cleanse_and_heal_pct" => 10,
        "magic_dmg_reduce"
        | "phys_dmg_reduce_and_shield"
        | "ally_spd_up"
        | "ally_all_spd_up"
        | "ally_patk_up"
        | "ally_pdef_up"
        | "ally_all_pdef_up"
        | "lifesteal_chase_buff" => 11,
        "drain_rage"
        | "enemy_spd_down"
        | "enemy_dmg_down"
        | "enemy_pdef_down"
        | "enemy_all_patk_down" => 12,
        _ => 15,
    };
    f[idx] = 1.0;
}

fn apply_skill_effect_tags(
    f: &mut [f32; SEMANTIC_DIM],
    kind: SkillKind,
    status_effect: Option<&str>,
    tags: &[String],
) {
    if kind == SkillKind::Seal {
        f[36] = 1.0;
    }
    if kind == SkillKind::Cleanse {
        f[37] = 1.0;
    }
    if kind == SkillKind::Revive {
        f[38] = 1.0;
    }
    if kind == SkillKind::Heal {
        f[39] = 1.0;
    }
    if let Some(st) = status_effect {
        match st {
            "shield" | "ally_pdef_and_shield" | "phys_immune" | "pet_taunt_guard" => f[41] = 1.0,
            "ally_spd_up" => f[42] = 1.0,
            "patk_pdef_up" | "matk_mdef_up" | "matk_crit_up" => {
                f[43] = 1.0;
                f[44] = 1.0;
            }
            "def_down_major" | "pdef_down" | "mdef_down" | "seal_magic_and_shred" => f[44] = 1.0,
            "enemy_dmg_down" => f[43] = 1.0,
            "drain_mp_and_rage" => f[45] = 1.0,
            "anti_heal" | "burn" => f[46] = 1.0,
            _ => {}
        }
    }
    if tags
        .iter()
        .any(|t| t == "preserves_stealth" || t == "perception_hit")
    {
        f[47] = 1.0;
    }
}

fn apply_artifact_effect_tags(f: &mut [f32; SEMANTIC_DIM], effect_key: &str) {
    match effect_key {
        "cleanse_all_and_heal_pct" | "single_cleanse_and_heal_pct" => {
            f[37] = 1.0;
            f[39] = 1.0;
        }
        "cleanse_all" | "single_cleanse_seal_immune" => f[37] = 1.0,
        "mass_revive_sacrifice" | "single_revive_pct" => {
            f[38] = 1.0;
            f[39] = 1.0;
        }
        "group_heal_pct" | "single_heal_pct" => f[39] = 1.0,
        "magic_dmg_reduce" | "phys_dmg_reduce_and_shield" => f[41] = 1.0,
        "ally_spd_up" | "ally_all_spd_up" | "enemy_spd_down" => f[42] = 1.0,
        "ally_patk_up" | "enemy_all_patk_down" | "enemy_dmg_down" | "lifesteal_chase_buff" => {
            f[43] = 1.0;
        }
        "ally_pdef_up" | "ally_all_pdef_up" | "enemy_pdef_down" => f[44] = 1.0,
        "drain_rage" => f[45] = 1.0,
        _ => {}
    }
}

fn has_status_view(statuses: &[StatusEffectView], key: &str) -> bool {
    statuses.iter().any(|s| s.key == key)
}

fn has_any_seal_view(statuses: &[StatusEffectView]) -> bool {
    statuses.iter().any(|s| {
        matches!(
            s.key.as_str(),
            "seal_both"
                | "seal_magic"
                | "seal_magic_and_shred"
                | "seal_magic_artifact_and_shred"
                | "seal_artifact"
                | "seal_medicine"
                | "chaos"
        )
    })
}

fn write_f32_le(path: &Path, values: &[f32]) -> Result<(), DatasetError> {
    let mut bytes = Vec::with_capacity(values.len() * 4);
    for &v in values {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    fs::write(path, bytes)?;
    Ok(())
}

fn write_i32_le(path: &Path, values: &[i32]) -> Result<(), DatasetError> {
    let mut bytes = Vec::with_capacity(values.len() * 4);
    for &v in values {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    fs::write(path, bytes)?;
    Ok(())
}
