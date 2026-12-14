//! Self-contained v1 Cross-Patch Semantic Catalog & zero-leakage PartialObs tensor encoder
//! for `crates/game-ai` (bit-exact with `xianarena::ml::tokenizer` & `python/xianarena_ml/tokenizer.py`).

use std::collections::BTreeMap;

use game_core::battle::{opposite_side, BattleEngine, BattleUnit, StatusEffect};
use game_data::{ClassId, GameData, Grade, MedicineCategory, SkillKind, TargetScope};
use shared_proto::{BattleContext, BattleSide, TurnCommand, UnitRef};

pub const GLOBAL_DIM: usize = 16;
pub const NUM_ENTITY_TOKENS: usize = 20;
pub const ENTITY_DIM: usize = 64;
pub const MAX_BENCH_TOKENS: usize = 10;
pub const BENCH_DIM: usize = 16;
pub const SEMANTIC_DIM: usize = 48;

const PET_ARCHETYPES: [&str; 5] = [
    "pet_yunling",
    "pet_xuanjia_turtle",
    "pet_jiuwei_fox",
    "pet_cangyuan_chi",
    "pet_moyu_golem",
];

/// Compiled live `GameData` semantic action catalog (`77 x 48` continuous mechanism features).
#[derive(Debug, Clone)]
pub struct NeuralSemanticCatalog {
    pub token_ids: Vec<String>,
    pub features_flat: Vec<f32>,
    pub id_to_index: BTreeMap<String, usize>,
}

impl NeuralSemanticCatalog {
    pub fn compile(data: &GameData) -> Self {
        let mut token_ids = Vec::with_capacity(80);
        let mut features_flat = Vec::with_capacity(80 * SEMANTIC_DIM);
        let mut id_to_index = BTreeMap::new();

        let mut push_entry = |tid: String, feats: [f32; SEMANTIC_DIM]| {
            let idx = token_ids.len();
            id_to_index.insert(tid.clone(), idx);
            token_ids.push(tid);
            features_flat.extend_from_slice(&feats);
        };

        // 0: BasicAttack
        {
            let mut f = [0.0f32; SEMANTIC_DIM];
            f[0] = 1.0;
            f[5] = 1.0;
            f[17] = 1.0;
            f[24] = 1.0 / 5.0;
            f[25] = 100.0 / 200.0;
            f[26] = 1.0 / 3.0;
            f[29] = 1.0 / 2.0;
            push_entry("core:basic_attack".into(), f);
        }

        // 1: Defend
        {
            let mut f = [0.0f32; SEMANTIC_DIM];
            f[0] = 1.0;
            f[15] = 1.0;
            f[16] = 1.0;
            f[24] = 1.0 / 5.0;
            f[29] = 1.80 / 2.0;
            f[41] = 1.0;
            push_entry("core:defend".into(), f);
        }

        // 2: Protect
        {
            let mut f = [0.0f32; SEMANTIC_DIM];
            f[0] = 1.0;
            f[15] = 1.0;
            f[20] = 1.0;
            f[24] = 1.0 / 5.0;
            f[29] = 1.85 / 2.0;
            f[41] = 1.0;
            push_entry("core:protect".into(), f);
        }

        // 3..8: SummonPet loadout slots 0..5
        for slot in 0..5u8 {
            let mut f = [0.0f32; SEMANTIC_DIM];
            f[0] = 1.0;
            f[15] = 1.0;
            f[16] = 1.0;
            f[24] = 1.0 / 5.0;
            f[29] = 1.0 / 2.0;
            f[38] = 0.5;
            push_entry(format!("core:summon_slot_{slot}"), f);
        }

        // 8..34: 26 Hero Class Skills
        for cls in &data.classes.classes {
            for sk in &cls.skills {
                let mut f = [0.0f32; SEMANTIC_DIM];
                f[1] = 1.0;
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
                push_entry(format!("skill:{}", sk.id), f);
            }
        }

        // 34..44: 10 Pet Active Skills
        for arch in &data.pets.archetypes {
            for ps in &arch.active_skills {
                let mut f = [0.0f32; SEMANTIC_DIM];
                f[2] = 1.0;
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
                push_entry(format!("pet_skill:{}", ps.id), f);
            }
        }

        // 44..68: 24 Tactical Artifacts
        for art in &data.artifacts.artifacts {
            let mut f = [0.0f32; SEMANTIC_DIM];
            f[3] = 1.0;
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
            f[35] = 1.0;
            apply_artifact_effect_tags(&mut f, &art.effect_key);
            push_entry(format!("artifact:{}", art.id), f);
        }

        // 68..77: 9 Medicines
        for med in &data.medicines.medicines {
            let mut f = [0.0f32; SEMANTIC_DIM];
            f[4] = 1.0;
            match med.category {
                MedicineCategory::HealHp => {
                    if med.can_revive {
                        f[9] = 1.0;
                        f[23] = 1.0;
                        f[38] = 1.0;
                        f[39] = 1.0;
                    } else {
                        f[8] = 1.0;
                        f[20] = 1.0;
                        f[39] = 1.0;
                    }
                }
                MedicineCategory::RestoreMp => {
                    f[15] = 1.0;
                    f[20] = 1.0;
                    f[40] = 1.0;
                }
                MedicineCategory::CleanseSeal | MedicineCategory::CleanseDebuff => {
                    f[10] = 1.0;
                    f[20] = 1.0;
                    f[37] = 1.0;
                }
            }
            f[24] = 1.0 / 5.0;
            f[25] = (med.base_value as f32 / 2000.0).min(2.0);
            f[26] = 1.0 / 3.0;
            f[29] = 1.10 / 2.0;
            push_entry(format!("medicine:{}", med.id), f);
        }

        Self {
            token_ids,
            features_flat,
            id_to_index,
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.token_ids.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.token_ids.is_empty()
    }

    #[inline]
    pub fn feature_matrix_flat(&self) -> &[f32] {
        &self.features_flat
    }

    #[inline]
    pub fn index_of(&self, token_id: &str) -> Option<usize> {
        self.id_to_index.get(token_id).copied()
    }

    /// Encode any legal `TurnCommand` for `unit` into `(catalog_idx, target_entity_idx_0..20)`.
    pub fn encode_command_for_unit(
        &self,
        observer_side: BattleSide,
        unit: &BattleUnit,
        cmd: &TurnCommand,
    ) -> Option<(usize, usize)> {
        let actor_ent = unit_ref_to_entity_idx(observer_side, unit.unit_ref);
        match cmd {
            TurnCommand::BasicAttack { target } => Some((
                self.index_of("core:basic_attack")?,
                unit_ref_to_entity_idx(observer_side, *target),
            )),
            TurnCommand::Defend | TurnCommand::Retreat => {
                Some((self.index_of("core:defend")?, actor_ent))
            }
            TurnCommand::Protect { ally } => Some((
                self.index_of("core:protect")?,
                unit_ref_to_entity_idx(observer_side, *ally),
            )),
            TurnCommand::SummonPet { loadout_slot } => Some((
                self.index_of(&format!("core:summon_slot_{loadout_slot}"))?,
                actor_ent,
            )),
            TurnCommand::UseSkill { skill_id, target } => {
                let primary = if unit.is_pet {
                    format!("pet_skill:{skill_id}")
                } else {
                    format!("skill:{skill_id}")
                };
                let idx = self
                    .index_of(&primary)
                    .or_else(|| self.index_of(&format!("skill:{skill_id}")))
                    .or_else(|| self.index_of(&format!("pet_skill:{skill_id}")))?;
                Some((idx, unit_ref_to_entity_idx(observer_side, *target)))
            }
            TurnCommand::UseArtifact {
                artifact_slot,
                target,
            } => {
                let inst = unit.artifacts.get(*artifact_slot as usize)?;
                let idx = self.index_of(&format!("artifact:{}", inst.artifact_id))?;
                Some((idx, unit_ref_to_entity_idx(observer_side, *target)))
            }
            TurnCommand::UseMedicine {
                medicine_id,
                target,
            } => Some((
                self.index_of(&format!("medicine:{medicine_id}"))?,
                unit_ref_to_entity_idx(observer_side, *target),
            )),
            TurnCommand::CapturePet { .. } => None,
        }
    }
}

/// Strictly zero-leakage partial observation tensors extracted directly from `BattleEngine`.
#[derive(Debug, Clone)]
pub struct LivePartialTensors {
    pub global_ctx: [f32; GLOBAL_DIM],
    pub entities: Vec<f32>,
    pub bench_pets: Vec<f32>,
    pub ally_speed_order: Vec<usize>,
}

/// Extract zero-leakage partial observation tensors directly from `BattleEngine` for `observer_side`.
///
/// Strictly forbids inspecting opponent `mp`, `rage`, `stats`, `artifacts`, or `pet_roster`!
pub fn extract_live_partial_tensors(
    engine: &BattleEngine,
    observer_side: BattleSide,
) -> LivePartialTensors {
    let opp_side = opposite_side(observer_side);
    let mut global = [0.0f32; GLOBAL_DIM];
    let mut entities = vec![0.0f32; NUM_ENTITY_TOKENS * ENTITY_DIM];
    let mut bench = vec![0.0f32; MAX_BENCH_TOKENS * BENCH_DIM];

    // Own alive units speed ranking (higher speed -> rank 0)
    let mut spd_pairs: Vec<(f32, usize)> = Vec::with_capacity(10);
    for slot in 0..10u8 {
        if let Some(u) = engine.unit(UnitRef {
            side: observer_side,
            slot,
        }) {
            if u.alive {
                spd_pairs.push((u.stats.spd as f32, slot as usize));
            }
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

    for slot in 0..10u8 {
        let Some(u) = engine.unit(UnitRef {
            side: observer_side,
            slot,
        }) else {
            continue;
        };
        let row = slot as usize;
        write_ally_unit_row(
            &mut entities[row * ENTITY_DIM..(row + 1) * ENTITY_DIM],
            u,
            rank_by_row[row],
        );
        if u.alive {
            if u.is_pet {
                ally_alive_p += 1;
            } else {
                ally_alive_h += 1;
                ally_hp_sum += (u.hp as f32 / u.stats.hp.max(1) as f32).clamp(0.0, 1.0);
                if has_any_seal(&u.statuses) {
                    ally_sealed_h += 1;
                }
            }
            if has_status_key(&u.statuses, "magic_dmg_reduce") {
                ally_mward = true;
            }
            if has_status_key(&u.statuses, "phys_dmg_reduce_and_shield") {
                ally_pward = true;
            }
        }
    }

    let mut enemy_alive_h = 0usize;
    let mut enemy_alive_p = 0usize;
    let mut enemy_hp_sum = 0.0f32;
    let mut enemy_sealed_h = 0usize;
    let mut enemy_any_ward = false;

    for slot in 0..10u8 {
        let Some(u) = engine.unit(UnitRef {
            side: opp_side,
            slot,
        }) else {
            continue;
        };
        let row = 10 + slot as usize;
        write_public_enemy_row(&mut entities[row * ENTITY_DIM..(row + 1) * ENTITY_DIM], u);
        if u.alive {
            if u.is_pet {
                enemy_alive_p += 1;
            } else {
                enemy_alive_h += 1;
                enemy_hp_sum += (u.hp as f32 / u.stats.hp.max(1) as f32).clamp(0.0, 1.0);
                if has_any_seal(&u.statuses) {
                    enemy_sealed_h += 1;
                }
            }
            if has_status_key(&u.statuses, "magic_dmg_reduce")
                || has_status_key(&u.statuses, "phys_dmg_reduce_and_shield")
            {
                enemy_any_ward = true;
            }
        }
    }

    // Own bench reserve pets (up to 10 tokens)
    let mut rows_written = 0usize;
    'bench: for slot in 0..5u8 {
        let Some(h) = engine.unit(UnitRef {
            side: observer_side,
            slot,
        }) else {
            continue;
        };
        let mut reserves: Vec<_> = h
            .pet_roster
            .iter()
            .filter(|e| h.active_pet_loadout_slot != Some(e.loadout_slot))
            .collect();
        reserves.sort_by_key(|e| (e.defeated, e.loadout_slot));
        for entry in reserves.into_iter().take(2) {
            if rows_written >= MAX_BENCH_TOKENS {
                break 'bench;
            }
            let r = &mut bench[rows_written * BENCH_DIM..(rows_written + 1) * BENCH_DIM];
            r[0] = 1.0;
            r[1] = slot as f32 / 4.0;
            r[2] = entry.loadout_slot as f32 / 4.0;
            r[3] = if entry.defeated { 1.0 } else { 0.0 };
            r[4] = if entry.deployed_once { 1.0 } else { 0.0 };
            for (i, &arch) in PET_ARCHETYPES.iter().enumerate() {
                if entry.pet.archetype_id == arch {
                    r[5 + i] = 1.0;
                }
            }
            r[10] = match entry.pet.grade {
                Grade::Wu => 0.125,
                Grade::Ding => 0.25,
                Grade::Bing => 0.50,
                Grade::Yi => 0.75,
                Grade::Jia => 1.00,
            };
            r[11] = (entry.pet.aptitude as f32 / 150.0).min(1.5);
            match entry.pet.archetype_id.as_str() {
                "pet_yunling" => r[12] = 1.0,
                "pet_xuanjia_turtle" => r[13] = 1.0,
                "pet_jiuwei_fox" => r[14] = 1.0,
                _ => r[15] = 1.0,
            }
            rows_written += 1;
        }
    }

    global[0] = (engine.turn() as f32 / 50.0).min(1.0);
    global[1] = if engine.context().is_pvp() { 1.0 } else { 0.0 };
    match engine.context() {
        BattleContext::GuildWar { .. } => global[2] = 1.0,
        BattleContext::PvpWild { .. } => global[3] = 1.0,
        BattleContext::PveActivity { .. } | BattleContext::PetRealm { .. } => global[4] = 1.0,
    }
    global[5] = ally_alive_h as f32 / 5.0;
    global[6] = ally_alive_p as f32 / 5.0;
    global[7] = enemy_alive_h as f32 / 5.0;
    global[8] = enemy_alive_p as f32 / 5.0;
    global[9] = if ally_alive_h > 0 {
        ally_hp_sum / ally_alive_h as f32
    } else {
        0.0
    };
    global[10] = if enemy_alive_h > 0 {
        enemy_hp_sum / enemy_alive_h as f32
    } else {
        0.0
    };
    global[11] = ally_sealed_h as f32 / 5.0;
    global[12] = enemy_sealed_h as f32 / 5.0;
    global[13] = if ally_mward { 1.0 } else { 0.0 };
    global[14] = if ally_pward { 1.0 } else { 0.0 };
    global[15] = if enemy_any_ward { 1.0 } else { 0.0 };

    let mut order: Vec<(f32, usize)> = (0..10usize)
        .map(|s| {
            let alive = entities[s * ENTITY_DIM + 3] > 0.5;
            let spd = entities[s * ENTITY_DIM + 24];
            let key = if alive { -spd } else { 10.0 } + (s as f32) * 1e-4;
            (key, s)
        })
        .collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    let ally_speed_order = order.into_iter().map(|(_, s)| s).collect();

    LivePartialTensors {
        global_ctx: global,
        entities,
        bench_pets: bench,
        ally_speed_order,
    }
}

#[inline]
pub fn unit_ref_to_entity_idx(observer_side: BattleSide, u: UnitRef) -> usize {
    let base = if u.side == observer_side { 0 } else { 10 };
    base + (u.slot as usize).min(9)
}

fn write_ally_unit_row(row: &mut [f32], u: &BattleUnit, spd_rank: Option<usize>) {
    row[0] = 1.0;
    row[1] = 1.0; // ally
    row[2] = if u.is_pet { 1.0 } else { 0.0 };
    row[3] = if u.alive { 1.0 } else { 0.0 };
    row[4] = (u.unit_ref.slot % 5) as f32 / 4.0;
    if let Some(cid) = u.class_id {
        set_class_onehot(row, cid);
    }
    if let Some(ref arch) = u.pet_archetype_id {
        set_pet_arch_onehot(row, arch);
    }
    let max_hp = u.stats.hp.max(1) as f32;
    row[14] = (u.hp as f32 / max_hp).clamp(0.0, 1.0);
    row[15] = (u.hp as f32 / 10000.0).min(2.0);
    row[16] = (u.stats.hp as f32 / 10000.0).min(2.0);
    row[17] = (u.shield as f32 / max_hp).min(1.0);
    row[18] = (u.mp as f32 / u.stats.mp.max(1) as f32).clamp(0.0, 1.0);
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
    row[29] = (u.medicine_tracker.battle_used as f32 / 10.0).min(1.0);
    row[30] = (u.medicine_tracker.turn_used as f32 / 5.0).min(1.0);
    row[31] = if has_status_key(&u.statuses, "stealth") {
        1.0
    } else {
        0.0
    };
    row[32] = if u.pet_traits.iter().any(|t| t == "perception") {
        1.0
    } else {
        0.0
    };
    row[33] = if has_status_key(&u.statuses, "pet_taunt_guard") {
        1.0
    } else {
        0.0
    };
    write_status_channels(row, &u.statuses);
    row[54] = spd_rank.map_or(0.0, |r| (1.0 - (r as f32 / 19.0)).clamp(0.0, 1.0));
    let art_count = (0..10usize).filter(|&i| u.artifacts.get(i).is_some()).count();
    row[55] = (art_count as f32 / 10.0).min(1.0);
    let alive_res = u.pet_roster.iter().filter(|e| !e.defeated).count();
    row[56] = (alive_res as f32 / 5.0).min(1.0);
    row[57] = if u.is_pet { 2.0 / 6.0 } else { 1.0 };
    row[58] = 0.0; // partial obs
    for t in &u.pet_traits {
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

fn write_public_enemy_row(row: &mut [f32], u: &BattleUnit) {
    row[0] = 1.0;
    row[1] = 0.0; // enemy
    row[2] = if u.is_pet { 1.0 } else { 0.0 };
    row[3] = if u.alive { 1.0 } else { 0.0 };
    row[4] = (u.unit_ref.slot % 5) as f32 / 4.0;
    if let Some(cid) = u.class_id {
        set_class_onehot(row, cid);
    }
    if u.is_pet {
        if let Some(ref arch) = u.pet_archetype_id {
            set_pet_arch_onehot(row, arch);
        }
    }
    let max_hp = u.stats.hp.max(1) as f32;
    row[14] = (u.hp as f32 / max_hp).clamp(0.0, 1.0);
    row[15] = (u.hp as f32 / 10000.0).min(2.0);
    row[16] = (u.stats.hp as f32 / 10000.0).min(2.0);
    row[17] = (u.shield as f32 / max_hp).min(1.0);
    // [18..28] strictly 0.0 under Fog-of-War!
    row[28] = (u.summons_used as f32 / 5.0).min(1.0);
    row[29] = (u.medicine_tracker.battle_used as f32 / 10.0).min(1.0);
    row[30] = (u.medicine_tracker.turn_used as f32 / 5.0).min(1.0);
    row[31] = if u.is_stealthed() { 1.0 } else { 0.0 };
    row[32] = if u.pet_archetype_id.as_deref() == Some("pet_jiuwei_fox") {
        1.0
    } else {
        0.0
    };
    row[33] = if has_status_key(&u.statuses, "pet_taunt_guard") {
        1.0
    } else {
        0.0
    };
    write_status_channels(row, &u.statuses);
    // [54..59] strictly zero hidden enemy stats/bench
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

fn write_status_channels(row: &mut [f32], statuses: &[StatusEffect]) {
    for s in statuses {
        if s.remaining_turns == 0 {
            continue;
        }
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

fn has_status_key(statuses: &[StatusEffect], key: &str) -> bool {
    statuses
        .iter()
        .any(|s| s.key == key && s.remaining_turns > 0)
}

fn has_any_seal(statuses: &[StatusEffect]) -> bool {
    statuses.iter().any(|s| {
        s.remaining_turns > 0
            && matches!(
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
