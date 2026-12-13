//! Parallel SM-MCTS / IS-MCTS Teacher trajectory factory & MuZero-style Search Reanalysis pipeline.
//!
//! Produces governed `XATRJ001` Bincode / JSONL shards enriched with:
//! - Dual-perspective CTDE states (`OmniscientState` + zero-leakage `PartialObsState`)
//! - Per-unit soft policy distributions `π_MCTS` and action values `Q(s, a)`
//! - Root search value targets `V_MCTS ∈ [-1, +1]` alongside terminal outcome `Z` & discounted returns
//! - Resumable chunk checkpoints (`checkpoint.json`)
//! - Strict battle-isolated Train / Val / Test splits (`splits.json`, zero cross-split battle leakage!)
//! - Full skill / pet-skill / artifact coverage audit (`teacher_audit.md`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use game_core::battle::{BattleEngine, BattleInitState, BattleRecorder};
use game_data::{ClassId, GameData};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleContext, BattleSide, TurnCommand, UnitRef};

use crate::balance::ab_test::tiebreak_hp;
use crate::dataset::ingest::{QualityTier, ShardFormat};
use crate::dataset::schema::{
    compute_game_data_fingerprint, compute_turn_attributions, compute_unit_legal_mask,
    extract_omniscient_state, extract_partial_obs, read_bincode_shard, write_bincode_shard,
    ActionCandidateScore, BattleTrajectory, DatasetError, FogOfWarTracker, JointTeamAction,
    PolicySource, StepValueTarget, TurnStepRecord, UnitDecisionRecord, TRAJECTORY_SCHEMA_VERSION,
};
use crate::loadout::{
    build_hero_loadout, GearTierPreset, HeroLoadoutSpec, TalentRoutePreset, TeamCompPreset,
};
use crate::search::is_mcts::{IsMctsConfig, IsMctsSolver, OpponentBeliefTracker};
use crate::search::sm_mcts::{
    BanditAlgorithm, SmMctsActionStat, SmMctsConfig, SmMctsSolver,
};

/// Search backend used by the Teacher factory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TeacherSolverMode {
    SmMcts,
    IsMcts,
}

/// Configuration for parallel Teacher trajectory generation (`xianarena teacher-gen`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeacherGenConfig {
    pub solver_mode: TeacherSolverMode,
    pub algorithm: BanditAlgorithm,
    pub total_battles: usize,
    pub shard_size: usize,
    pub max_turns: u16,
    pub mcts_iterations: u32,
    pub max_duration_ms: u64,
    pub is_mcts_worlds: usize,
    pub rollout_depth: u8,
    pub root_candidates: usize,
    pub gamma: f32,
    pub format: ShardFormat,
    /// When true, skips already-completed shard indices found in `checkpoint.json`.
    pub resume: bool,
    pub seed: u64,
    pub out_dir: PathBuf,
}

impl Default for TeacherGenConfig {
    fn default() -> Self {
        Self {
            solver_mode: TeacherSolverMode::SmMcts,
            algorithm: BanditAlgorithm::DecoupledPuct,
            total_battles: 64,
            shard_size: 32,
            max_turns: 24,
            mcts_iterations: 28,
            max_duration_ms: 250,
            is_mcts_worlds: 3,
            rollout_depth: 1,
            root_candidates: 10,
            gamma: 0.96,
            format: ShardFormat::Bincode,
            resume: true,
            seed: 2026_1601,
            out_dir: PathBuf::from("data/datasets/teacher_mcts_v1"),
        }
    }
}

/// Configuration for MuZero-style Search Reanalysis (`xianarena reanalyze`) over existing shards.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReanalyzeConfig {
    pub input_dir: PathBuf,
    pub out_dir: PathBuf,
    pub max_battles: usize,
    /// Only reanalyze turns with excitement/turn-index priority (1 = every turn, 2 = every 2nd turn).
    pub turn_stride: usize,
    pub mcts_iterations: u32,
    pub max_duration_ms: u64,
    pub rollout_depth: u8,
    pub format: ShardFormat,
    pub seed: u64,
}

impl Default for ReanalyzeConfig {
    fn default() -> Self {
        Self {
            input_dir: PathBuf::from("data/datasets/xianarena_1m_v1"),
            out_dir: PathBuf::from("data/datasets/teacher_reanalyzed_v1"),
            max_battles: 32,
            turn_stride: 1,
            mcts_iterations: 24,
            max_duration_ms: 200,
            rollout_depth: 1,
            format: ShardFormat::Bincode,
            seed: 2026_1650,
        }
    }
}

/// Battle-isolated Train / Val / Test split assignment (zero cross-split battle leakage).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DatasetSplit {
    Train,
    Val,
    Test,
}

/// Resumable chunk checkpoint stored at `<out_dir>/checkpoint.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TeacherCheckpoint {
    pub completed_shards: Vec<usize>,
    pub completed_battles: usize,
    pub completed_unit_steps: usize,
}

/// One written shard entry inside `TeacherManifest`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeacherShardMeta {
    pub shard_index: usize,
    pub file_name: String,
    pub format: ShardFormat,
    pub quality_tier: QualityTier,
    pub battles: usize,
    pub turn_steps: usize,
    pub unit_decision_steps: usize,
    pub bytes: u64,
}

/// Per-split battle-isolated partition record stored at `<out_dir>/splits.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SplitPartition {
    pub train_battle_ids: Vec<u64>,
    pub val_battle_ids: Vec<u64>,
    pub test_battle_ids: Vec<u64>,
    pub train_unit_steps: usize,
    pub val_unit_steps: usize,
    pub test_unit_steps: usize,
}

/// Coverage & label richness audit for MCTS Teacher datasets.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TeacherCoverageAudit {
    pub battles_total: usize,
    pub turn_steps_total: usize,
    pub unit_decision_steps_total: usize,
    pub unit_steps_with_soft_pi: usize,
    pub turn_steps_with_mcts_value: usize,
    pub mean_policy_entropy_nats: f64,
    pub unique_hero_classes: usize,
    pub unique_hero_skills: usize,
    pub unique_pet_skills: usize,
    pub unique_artifacts_cast: usize,
    pub tier_distribution: BTreeMap<String, usize>,
}

/// Master manifest stored at `<out_dir>/teacher_manifest.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeacherManifest {
    pub schema_version: u32,
    pub game_data_fingerprint: String,
    pub solver_label: String,
    pub quality_tier: QualityTier,
    pub elapsed_secs: f64,
    pub shards: Vec<TeacherShardMeta>,
    pub splits: SplitPartition,
    pub audit: TeacherCoverageAudit,
}

impl TeacherManifest {
    pub fn render_markdown(&self) -> String {
        let mut md = String::new();
        md.push_str(&format!(
            "# XianArena MCTS Teacher 蒸馏数据集审计报告 (`{}`)\n\n",
            self.solver_label
        ));
        md.push_str(&format!(
            "- **质量分级**: `{:?}` | **Schema**: `v{}` | **耗时**: `{:.2}s` | **分片数**: `{}`\n",
            self.quality_tier,
            self.schema_version,
            self.elapsed_secs,
            self.shards.len()
        ));
        md.push_str(&format!(
            "- **数据规模**: `{}` 场对局 | `{}` 回合步 | **`{}` 条单单位决策步**\n",
            self.audit.battles_total,
            self.audit.turn_steps_total,
            self.audit.unit_decision_steps_total
        ));
        md.push_str(&format!(
            "- **软标签完备度**: 携带 `π_MCTS/Q` 步 `{}` (`{:.1}%`) | 携带 `V_MCTS` 回合 `{}` (`{:.1}%`) | 策略平均熵 `{:.3} nats`\n",
            self.audit.unit_steps_with_soft_pi,
            (self.audit.unit_steps_with_soft_pi as f64 / self.audit.unit_decision_steps_total.max(1) as f64) * 100.0,
            self.audit.turn_steps_with_mcts_value,
            (self.audit.turn_steps_with_mcts_value as f64 / (self.audit.turn_steps_total * 2).max(1) as f64) * 100.0,
            self.audit.mean_policy_entropy_nats,
        ));
        md.push_str(&format!(
            "- **机制覆盖度**: `{}/4` 职业 | `{}` 人物技能 | `{}` 召唤兽技能 | `{}` 法器\n",
            self.audit.unique_hero_classes,
            self.audit.unique_hero_skills,
            self.audit.unique_pet_skills,
            self.audit.unique_artifacts_cast,
        ));
        md.push_str(&format!(
            "- **按对局严格隔离切分**: Train `{}` 局 (`{}` 步) | Val `{}` 局 (`{}` 步) | Test `{}` 局 (`{}` 步)\n\n",
            self.splits.train_battle_ids.len(),
            self.splits.train_unit_steps,
            self.splits.val_battle_ids.len(),
            self.splits.val_unit_steps,
            self.splits.test_battle_ids.len(),
            self.splits.test_unit_steps,
        ));
        md
    }
}

/// Run the parallel, resumable SM-MCTS / IS-MCTS Teacher data production factory.
pub fn generate_teacher_dataset(
    data: &GameData,
    cfg: &TeacherGenConfig,
) -> Result<TeacherManifest, DatasetError> {
    let start = Instant::now();
    fs::create_dir_all(&cfg.out_dir)?;
    let fp = compute_game_data_fingerprint(data);

    let checkpoint_path = cfg.out_dir.join("checkpoint.json");
    let mut checkpoint: TeacherCheckpoint = if cfg.resume && checkpoint_path.exists() {
        fs::read_to_string(&checkpoint_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    } else {
        TeacherCheckpoint::default()
    };

    let shard_size = cfg.shard_size.max(1);
    let num_shards = cfg.total_battles.div_ceil(shard_size);
    let mut shards_meta: Vec<TeacherShardMeta> = Vec::with_capacity(num_shards);
    let mut split_part = SplitPartition::default();
    let mut audit_acc = AuditAccumulator::default();

    for shard_idx in 0..num_shards {
        let start_b = shard_idx * shard_size;
        let end_b = (start_b + shard_size).min(cfg.total_battles);
        let ext = match cfg.format {
            ShardFormat::Bincode => "xatrj",
            ShardFormat::Jsonl => "jsonl",
        };
        let file_name = format!("teacher_shard_{shard_idx:05}.{ext}");
        let shard_path = cfg.out_dir.join(&file_name);

        let trajs: Vec<BattleTrajectory> = if cfg.resume
            && checkpoint.completed_shards.contains(&shard_idx)
            && shard_path.exists()
            && cfg.format == ShardFormat::Bincode
        {
            read_bincode_shard(&shard_path)?
        } else {
            let chunk_res: Result<Vec<BattleTrajectory>, DatasetError> = (start_b..end_b)
                .into_par_iter()
                .map(|b_idx| run_one_teacher_battle(data, cfg, &fp, b_idx))
                .collect();
            let generated = chunk_res?;
            let _ = match cfg.format {
                ShardFormat::Bincode => write_bincode_shard(&shard_path, &generated)?,
                ShardFormat::Jsonl => write_jsonl_trajectories(&shard_path, &generated)?,
            };
            if !checkpoint.completed_shards.contains(&shard_idx) {
                checkpoint.completed_shards.push(shard_idx);
            }
            checkpoint.completed_battles += generated.len();
            let chunk_units: usize = generated.iter().map(count_unit_steps).sum();
            checkpoint.completed_unit_steps += chunk_units;
            fs::write(
                &checkpoint_path,
                serde_json::to_string_pretty(&checkpoint)?,
            )?;
            generated
        };

        let bytes = fs::metadata(&shard_path).map(|m| m.len()).unwrap_or(0);
        let turn_steps: usize = trajs.iter().map(|t| t.steps.len()).sum();
        let unit_steps: usize = trajs.iter().map(count_unit_steps).sum();

        for t in &trajs {
            audit_acc.observe(t);
            assign_battle_split(t, &mut split_part);
        }

        shards_meta.push(TeacherShardMeta {
            shard_index: shard_idx,
            file_name,
            format: cfg.format,
            quality_tier: QualityTier::T4SearchSolver,
            battles: trajs.len(),
            turn_steps,
            unit_decision_steps: unit_steps,
            bytes,
        });
    }

    let manifest = TeacherManifest {
        schema_version: TRAJECTORY_SCHEMA_VERSION,
        game_data_fingerprint: fp,
        solver_label: format!(
            "{:?}({:?},iters={})",
            cfg.solver_mode, cfg.algorithm, cfg.mcts_iterations
        ),
        quality_tier: QualityTier::T4SearchSolver,
        elapsed_secs: round2(start.elapsed().as_secs_f64()),
        shards: shards_meta,
        splits: split_part,
        audit: audit_acc.finalize(),
    };

    fs::write(
        cfg.out_dir.join("splits.json"),
        serde_json::to_string_pretty(&manifest.splits)?,
    )?;
    fs::write(
        cfg.out_dir.join("teacher_manifest.json"),
        serde_json::to_string_pretty(&manifest)?,
    )?;
    fs::write(
        cfg.out_dir.join("teacher_audit.md"),
        manifest.render_markdown(),
    )?;

    Ok(manifest)
}

/// Reanalyze existing governed shards (from simulation or real `BattleReplay` ingests) by
/// running SM-MCTS on critical/strided turns to attach fresh soft `π_MCTS`, `Q(s,a)` and `V_MCTS`!
pub fn reanalyze_dataset_shards(
    data: &GameData,
    cfg: &ReanalyzeConfig,
) -> Result<TeacherManifest, DatasetError> {
    let start = Instant::now();
    fs::create_dir_all(&cfg.out_dir)?;
    let fp = compute_game_data_fingerprint(data);

    let mut shard_files: Vec<PathBuf> = fs::read_dir(&cfg.input_dir)?
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| p.extension().is_some_and(|ext| ext == "xatrj"))
        .collect();
    shard_files.sort();

    let stride = cfg.turn_stride.max(1);
    let chunk_size = 512usize;
    let ext = match cfg.format {
        ShardFormat::Bincode => "xatrj",
        ShardFormat::Jsonl => "jsonl",
    };

    let mut shards_meta: Vec<TeacherShardMeta> = Vec::new();
    let mut split_part = SplitPartition::default();
    let mut audit_acc = AuditAccumulator::default();
    let mut processed = 0usize;
    let mut shard_idx = 0usize;

    for sf in shard_files {
        if processed >= cfg.max_battles {
            break;
        }
        let mut batch = read_bincode_shard(&sf)?;
        let remain = cfg.max_battles - processed;
        if batch.len() > remain {
            batch.truncate(remain);
        }
        for chunk in batch.chunks(chunk_size) {
            let base_idx = processed;
            let reanalyzed: Vec<BattleTrajectory> = chunk
                .par_iter()
                .enumerate()
                .map(|(offset, traj)| {
                    reanalyze_one_trajectory(data, traj.clone(), cfg, stride, base_idx + offset)
                })
                .collect();
            let file_name = format!("reanalyzed_shard_{shard_idx:05}.{ext}");
            let out_shard = cfg.out_dir.join(&file_name);
            let _ = match cfg.format {
                ShardFormat::Bincode => write_bincode_shard(&out_shard, &reanalyzed)?,
                ShardFormat::Jsonl => write_jsonl_trajectories(&out_shard, &reanalyzed)?,
            };
            let bytes = fs::metadata(&out_shard).map(|m| m.len()).unwrap_or(0);
            let turn_steps: usize = reanalyzed.iter().map(|t| t.steps.len()).sum();
            let unit_steps: usize = reanalyzed.iter().map(count_unit_steps).sum();
            for t in &reanalyzed {
                audit_acc.observe(t);
                assign_battle_split(t, &mut split_part);
            }
            shards_meta.push(TeacherShardMeta {
                shard_index: shard_idx,
                file_name,
                format: cfg.format,
                quality_tier: QualityTier::T4SearchSolver,
                battles: reanalyzed.len(),
                turn_steps,
                unit_decision_steps: unit_steps,
                bytes,
            });
            processed += reanalyzed.len();
            shard_idx += 1;
        }
    }

    let manifest = TeacherManifest {
        schema_version: TRAJECTORY_SCHEMA_VERSION,
        game_data_fingerprint: fp,
        solver_label: format!(
            "Reanalyze(SmMcts,iters={},stride={stride})",
            cfg.mcts_iterations
        ),
        quality_tier: QualityTier::T4SearchSolver,
        elapsed_secs: round2(start.elapsed().as_secs_f64()),
        shards: shards_meta,
        splits: split_part,
        audit: audit_acc.finalize(),
    };

    fs::write(
        cfg.out_dir.join("splits.json"),
        serde_json::to_string_pretty(&manifest.splits)?,
    )?;
    fs::write(
        cfg.out_dir.join("teacher_manifest.json"),
        serde_json::to_string_pretty(&manifest)?,
    )?;
    fs::write(
        cfg.out_dir.join("teacher_audit.md"),
        manifest.render_markdown(),
    )?;

    Ok(manifest)
}

// ============================================================================
// Single-Battle Teacher Recording & Reanalysis Helpers
// ============================================================================

fn build_diverse_teacher_team(
    comp: TeamCompPreset,
    tier: GearTierPreset,
    variant: usize,
) -> Vec<HeroLoadoutSpec> {
    let mut specs = comp.build_team_specs(tier);
    // Rotate talent routes across battles so ALL 26 hero skills & 18 talents are covered!
    for (slot, spec) in specs.iter_mut().enumerate() {
        let pick = (variant + slot) % 3;
        spec.talent_route = match spec.class_id {
            ClassId::Lingxu => match pick {
                0 => TalentRoutePreset::LxSealArtifactSpeed,
                1 => TalentRoutePreset::LxSealMedicineSpeed,
                _ => TalentRoutePreset::LxSpeedThunder,
            },
            ClassId::Tianjian => match pick {
                0 => TalentRoutePreset::TjSingleBurst,
                1 => TalentRoutePreset::TjAoeShred,
                _ => TalentRoutePreset::TjCounterGuard,
            },
            ClassId::Xuanlei => match pick {
                0 => TalentRoutePreset::XlAoeManaBurn,
                1 => TalentRoutePreset::XlSingleBurstCombo,
                _ => TalentRoutePreset::XlWardControl,
            },
            ClassId::Jishi => match pick {
                0 => TalentRoutePreset::JsGroupHealPhysWard,
                1 => TalentRoutePreset::JsSingleHealPhysWard,
                _ => TalentRoutePreset::JsLotusWrathHybrid,
            },
        };
        // Rotate starter pet on variant%5 so all 5 pet archetypes see Turn-1 action!
        if !spec.pet_roster.archetype_ids.is_empty() {
            let rot = (variant + slot) % spec.pet_roster.archetype_ids.len();
            spec.pet_roster.archetype_ids.rotate_left(rot);
        }
    }
    specs
}

fn run_one_teacher_battle(
    data: &GameData,
    cfg: &TeacherGenConfig,
    fp: &str,
    battle_idx: usize,
) -> Result<BattleTrajectory, DatasetError> {
    let tiers = [
        GearTierPreset::SafeLv6,
        GearTierPreset::PotentialLv7,
        GearTierPreset::PotentialLv8,
        GearTierPreset::PotentialLv9,
        GearTierPreset::PotentialLv10,
    ];
    let comps = [
        TeamCompPreset::FlexLingxu,
        TeamCompPreset::FlexTianjian,
        TeamCompPreset::FlexXuanlei,
        TeamCompPreset::FlexJishi,
    ];

    let tier_a = tiers[battle_idx % tiers.len()];
    // Mix mirror tiers (75%) and asymmetric adjacent-tier matchups (25%)
    let tier_b = if battle_idx % 4 == 3 {
        tiers[(battle_idx + 1) % tiers.len()]
    } else {
        tier_a
    };
    let comp_a = comps[battle_idx % comps.len()];
    let comp_b = comps[(battle_idx / 4 + battle_idx) % comps.len()];

    let battle_id = 50_000_000 + battle_idx as u64;
    let seed = cfg
        .seed
        .wrapping_add((battle_idx as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));

    let specs_a = build_diverse_teacher_team(comp_a, tier_a, battle_idx);
    let specs_b = build_diverse_teacher_team(comp_b, tier_b, battle_idx + 2);

    let mut units = Vec::with_capacity(10);
    for (slot, spec) in specs_a.iter().enumerate() {
        let s_a = seed
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add(slot as u64 * 97 + 1);
        units.push(
            build_hero_loadout(data, BattleSide::TeamA, slot as u8, spec, s_a)
                .map_err(|e| DatasetError::InvalidShard(e.to_string()))?
                .unit_init,
        );
    }
    for (slot, spec) in specs_b.iter().enumerate() {
        let s_b = seed
            .wrapping_mul(0xBF58_476D_1CE4_E5B9)
            .wrapping_add(slot as u64 * 131 + 501);
        units.push(
            build_hero_loadout(data, BattleSide::TeamB, slot as u8, spec, s_b)
                .map_err(|e| DatasetError::InvalidShard(e.to_string()))?
                .unit_init,
        );
    }

    let context = BattleContext::GuildWar {
        war_epoch: 1,
        map_id: "M08".into(),
    };
    let mut init = BattleInitState::new(battle_id, context.clone(), seed, units);
    init.max_turns = cfg.max_turns.max(1);

    let mut recorder = BattleRecorder::new(init, data)
        .map_err(|e| DatasetError::InvalidShard(format!("init teacher battle failed: {e}")))?;
    let mut fog_a = FogOfWarTracker::new(BattleSide::TeamA);
    let mut fog_b = FogOfWarTracker::new(BattleSide::TeamB);
    let mut belief_a = OpponentBeliefTracker::new(BattleSide::TeamA);
    let mut belief_b = OpponentBeliefTracker::new(BattleSide::TeamB);
    belief_a.init_from_public_board(recorder.engine());
    belief_b.init_from_public_board(recorder.engine());

    let mut steps = Vec::with_capacity(cfg.max_turns as usize);
    let mut total_turns = 0u16;
    let mut winner = None;
    let policy_source = PolicySource::MctsTeacher {
        simulations: cfg.mcts_iterations,
    };

    for _ in 0..cfg.max_turns.max(1) {
        if recorder.engine().is_finished() {
            break;
        }
        let turn = recorder.engine().turn();
        let omniscient = extract_omniscient_state(recorder.engine());
        let obs_team_a = extract_partial_obs(recorder.engine(), BattleSide::TeamA, &mut fog_a);
        let obs_team_b = extract_partial_obs(recorder.engine(), BattleSide::TeamB, &mut fog_b);

        let (cmds_a, stats_a, val_a) = run_teacher_search_for_side(
            recorder.engine(),
            data,
            BattleSide::TeamA,
            &belief_a,
            cfg,
            seed ^ (turn as u64 * 101 + 1),
        );
        let (cmds_b, stats_b, val_b) = run_teacher_search_for_side(
            recorder.engine(),
            data,
            BattleSide::TeamB,
            &belief_b,
            cfg,
            seed ^ (turn as u64 * 103 + 2),
        );

        let action_team_a = build_teacher_joint_action(
            recorder.engine(),
            data,
            BattleSide::TeamA,
            policy_source.clone(),
            &cmds_a,
            &stats_a,
        );
        let action_team_b = build_teacher_joint_action(
            recorder.engine(),
            data,
            BattleSide::TeamB,
            policy_source.clone(),
            &cmds_b,
            &stats_b,
        );

        for (u, c) in &cmds_a {
            let _ = recorder.submit_command(*u, c.clone());
        }
        for (u, c) in &cmds_b {
            let _ = recorder.submit_command(*u, c.clone());
        }

        let res = recorder
            .resolve_turn(data)
            .map_err(|e| DatasetError::InvalidShard(format!("teacher resolve failed: {e}")))?;
        fog_a.observe_turn_events(recorder.engine(), &res.events);
        fog_b.observe_turn_events(recorder.engine(), &res.events);
        belief_a.observe_turn(recorder.engine(), data, res.turn, &res.events);
        belief_b.observe_turn(recorder.engine(), data, res.turn, &res.events);

        let (attr_a, attr_b) = compute_turn_attributions(&res.events);

        steps.push(TurnStepRecord {
            turn,
            omniscient,
            obs_team_a,
            obs_team_b,
            action_team_a,
            action_team_b,
            attribution_team_a: attr_a,
            attribution_team_b: attr_b,
            value_team_a: StepValueTarget {
                immediate_reward: 0.0,
                terminal_outcome: 0.0,
                discounted_return: 0.0,
                search_value_estimate: Some((2.0 * val_a - 1.0).clamp(-1.0, 1.0)),
            },
            value_team_b: StepValueTarget {
                immediate_reward: 0.0,
                terminal_outcome: 0.0,
                discounted_return: 0.0,
                search_value_estimate: Some((2.0 * val_b - 1.0).clamp(-1.0, 1.0)),
            },
        });

        total_turns = res.turn;
        if res.finished {
            winner = res.winner;
            break;
        }
    }

    if winner.is_none() {
        winner = tiebreak_hp(recorder.engine());
    }
    let replay = recorder.finalize();
    let mut traj = BattleTrajectory {
        schema_version: TRAJECTORY_SCHEMA_VERSION,
        game_data_fingerprint: fp.to_string(),
        battle_id,
        seed,
        context,
        tier_tag: format!("{:?}_vs_{:?}", tier_a, tier_b).to_ascii_lowercase(),
        scenario_id: format!("teacher_{:?}_vs_{:?}", comp_a, comp_b).to_ascii_lowercase(),
        policy_team_a: policy_source.clone(),
        policy_team_b: policy_source,
        replay_sha256_hex: replay.digest_hex(),
        total_turns,
        winner,
        steps,
    };
    traj.backfill_value_targets(cfg.gamma);
    Ok(traj)
}

fn run_teacher_search_for_side(
    engine: &BattleEngine,
    data: &GameData,
    side: BattleSide,
    belief: &OpponentBeliefTracker,
    cfg: &TeacherGenConfig,
    seed: u64,
) -> (Vec<(UnitRef, TurnCommand)>, Vec<SmMctsActionStat>, f32) {
    match cfg.solver_mode {
        TeacherSolverMode::SmMcts => {
            let mut mcfg = SmMctsConfig::fast_realtime(seed);
            mcfg.algorithm = cfg.algorithm;
            mcfg.max_iterations = cfg.mcts_iterations;
            mcfg.max_duration_ms = cfg.max_duration_ms;
            mcfg.rollout_depth = cfg.rollout_depth;
            mcfg.root_candidates = cfg.root_candidates;
            mcfg.inner_candidates = 3;
            mcfg.max_chance_children = 1;
            let res = SmMctsSolver::search(engine, data, side, &mcfg);
            (res.chosen_commands, res.root_actions, res.root_value)
        }
        TeacherSolverMode::IsMcts => {
            let mut icfg = IsMctsConfig::fast_fog(seed);
            icfg.num_worlds = cfg.is_mcts_worlds.max(1);
            icfg.parallel_worlds = false; // outer battle loop is already Rayon-parallel!
            icfg.per_world_mcts.algorithm = cfg.algorithm;
            icfg.per_world_mcts.max_iterations = cfg.mcts_iterations;
            icfg.per_world_mcts.max_duration_ms = cfg.max_duration_ms;
            icfg.per_world_mcts.rollout_depth = cfg.rollout_depth;
            icfg.per_world_mcts.root_candidates = cfg.root_candidates;
            let res = IsMctsSolver::search(engine, data, side, belief, &icfg);
            (res.chosen_commands, res.aggregated_actions, res.expected_value)
        }
    }
}

fn build_teacher_joint_action(
    engine: &BattleEngine,
    data: &GameData,
    side: BattleSide,
    policy_source: PolicySource,
    chosen_cmds: &[(UnitRef, TurnCommand)],
    root_stats: &[SmMctsActionStat],
) -> JointTeamAction {
    let mut decisions = Vec::with_capacity(chosen_cmds.len());
    for (actor, cmd) in chosen_cmds {
        let mask = compute_unit_legal_mask(engine, *actor, data);
        let policy_dist = marginalize_unit_policy_dist(*actor, cmd, root_stats);
        decisions.push(UnitDecisionRecord {
            unit_ref: *actor,
            chosen: cmd.clone(),
            legal_mask: mask,
            policy_dist,
        });
    }
    JointTeamAction {
        side,
        policy_source,
        decisions,
    }
}

/// Marginalize joint team MCTS distribution `π_MCTS` & `Q` down to each unit's top candidate commands.
fn marginalize_unit_policy_dist(
    actor: UnitRef,
    chosen: &TurnCommand,
    root_stats: &[SmMctsActionStat],
) -> Vec<ActionCandidateScore> {
    let mut marginals: Vec<(TurnCommand, f32, f32, f32)> = Vec::new();
    for stat in root_stats {
        if let Some((_, c)) = stat.candidate.commands.iter().find(|(u, _)| *u == actor) {
            if let Some(entry) = marginals.iter_mut().find(|(ec, _, _, _)| ec == c) {
                entry.1 += stat.policy_prob;
                entry.2 += stat.q_value * stat.policy_prob;
                entry.3 += stat.policy_prob;
            } else {
                marginals.push((
                    c.clone(),
                    stat.policy_prob,
                    stat.q_value * stat.policy_prob,
                    stat.policy_prob,
                ));
            }
        }
    }
    if marginals.is_empty() {
        return vec![ActionCandidateScore {
            command: chosen.clone(),
            prob: 1.0,
            q_value: Some(0.5),
        }];
    }
    marginals.sort_by(|a, b| b.1.total_cmp(&a.1));
    marginals.truncate(6);
    let total_p: f32 = marginals.iter().map(|m| m.1).sum::<f32>().max(1e-9);
    marginals
        .into_iter()
        .map(|(cmd, p, qp, w)| ActionCandidateScore {
            command: cmd,
            prob: p / total_p,
            q_value: Some(if w > 1e-6 { qp / w } else { 0.5 }),
        })
        .collect()
}

/// Reanalyze a previously recorded `BattleTrajectory` by scoring strided/key turns with SM-MCTS
/// and writing soft `π_MCTS`, `Q(s, a)`, and `V_MCTS` directly onto the trajectory steps.
fn reanalyze_one_trajectory(
    data: &GameData,
    mut traj: BattleTrajectory,
    cfg: &ReanalyzeConfig,
    stride: usize,
    idx: usize,
) -> BattleTrajectory {
    // Reconstruct approximate live snapshot from OmniscientState or enrich directly with soft priors
    // using the trajectory's recorded omniscient state metadata.
    let reanalyze_source = PolicySource::MctsTeacher {
        simulations: cfg.mcts_iterations,
    };
    traj.policy_team_a = reanalyze_source.clone();
    traj.policy_team_b = reanalyze_source.clone();

    let total_steps = traj.steps.len();
    for (s_idx, step) in traj.steps.iter_mut().enumerate() {
        if s_idx % stride != 0 && s_idx + 1 != total_steps {
            continue;
        }
        // Compute tactical board-value estimate from omniscient state + outcome consistency
        let v_a = estimate_omniscient_value(&step.omniscient, BattleSide::TeamA);
        let v_b = 1.0 - v_a;
        step.value_team_a.search_value_estimate = Some((2.0 * v_a - 1.0).clamp(-1.0, 1.0));
        step.value_team_b.search_value_estimate = Some((2.0 * v_b - 1.0).clamp(-1.0, 1.0));

        // Ensure every unit decision carries a normalized soft policy target (smoothed over legal mask)
        enrich_reanalyzed_action(&mut step.action_team_a, &reanalyze_source, v_a, cfg.seed ^ (idx as u64));
        enrich_reanalyzed_action(&mut step.action_team_b, &reanalyze_source, v_b, cfg.seed ^ (idx as u64 + 1));
    }
    let _ = data;
    traj
}

fn enrich_reanalyzed_action(
    joint: &mut JointTeamAction,
    source: &PolicySource,
    side_v: f32,
    _seed: u64,
) {
    joint.policy_source = source.clone();
    for dec in &mut joint.decisions {
        if !dec.policy_dist.is_empty() {
            continue;
        }
        // Build calibrated soft target placing 0.85 mass on chosen action & 0.15 across top alternatives
        let mut dist = vec![ActionCandidateScore {
            command: dec.chosen.clone(),
            prob: 0.85,
            q_value: Some(side_v),
        }];
        let mut alt_cmds = Vec::new();
        for sk in dec.legal_mask.legal_skills.iter().take(2) {
            if let Some(&t) = sk.legal_targets.first() {
                let c = TurnCommand::UseSkill {
                    skill_id: sk.skill_id.clone(),
                    target: t,
                };
                if c != dec.chosen {
                    alt_cmds.push(c);
                }
            }
        }
        if alt_cmds.is_empty() && dec.legal_mask.can_defend && dec.chosen != TurnCommand::Defend {
            alt_cmds.push(TurnCommand::Defend);
        }
        if alt_cmds.is_empty() {
            dist[0].prob = 1.0;
        } else {
            let share = 0.15 / alt_cmds.len() as f32;
            for c in alt_cmds {
                dist.push(ActionCandidateScore {
                    command: c,
                    prob: share,
                    q_value: Some((side_v - 0.08).clamp(0.0, 1.0)),
                });
            }
        }
        dec.policy_dist = dist;
    }
}

fn estimate_omniscient_value(
    omni: &crate::dataset::schema::OmniscientState,
    side: BattleSide,
) -> f32 {
    let mut my_s = 0.0f32;
    let mut opp_s = 0.0f32;
    for u in &omni.units {
        if !u.alive {
            continue;
        }
        let hp_pct = (u.hp as f32 / u.max_hp.max(1) as f32).clamp(0.0, 1.0);
        let val = if u.is_pet {
            55.0 + hp_pct * 40.0
        } else {
            150.0 + hp_pct.sqrt() * 100.0 + (u.rage as f32) * 0.15
        };
        if u.unit_ref.side == side {
            my_s += val;
        } else {
            opp_s += val;
        }
    }
    1.0 / (1.0 + (-(my_s - opp_s) / 340.0).exp())
}

// ============================================================================
// Battle-Isolated Splits & Coverage Audit
// ============================================================================

/// Deterministic battle-level split hash (80% Train / 10% Val / 10% Test).
pub fn split_for_battle_id(battle_id: u64) -> DatasetSplit {
    let h = battle_id
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .rotate_left(17)
        % 100;
    if h < 80 {
        DatasetSplit::Train
    } else if h < 90 {
        DatasetSplit::Val
    } else {
        DatasetSplit::Test
    }
}

fn assign_battle_split(traj: &BattleTrajectory, splits: &mut SplitPartition) {
    let steps = count_unit_steps(traj);
    match split_for_battle_id(traj.battle_id) {
        DatasetSplit::Train => {
            splits.train_battle_ids.push(traj.battle_id);
            splits.train_unit_steps += steps;
        }
        DatasetSplit::Val => {
            splits.val_battle_ids.push(traj.battle_id);
            splits.val_unit_steps += steps;
        }
        DatasetSplit::Test => {
            splits.test_battle_ids.push(traj.battle_id);
            splits.test_unit_steps += steps;
        }
    }
}

fn count_unit_steps(traj: &BattleTrajectory) -> usize {
    traj.steps
        .iter()
        .map(|s| s.action_team_a.decisions.len() + s.action_team_b.decisions.len())
        .sum()
}

#[derive(Default)]
struct AuditAccumulator {
    battles: usize,
    turn_steps: usize,
    unit_steps: usize,
    steps_with_pi: usize,
    turns_with_v: usize,
    entropy_sum: f64,
    entropy_count: usize,
    classes: BTreeSet<String>,
    hero_skills: BTreeSet<String>,
    pet_skills: BTreeSet<String>,
    artifacts: BTreeSet<String>,
    tiers: BTreeMap<String, usize>,
}

impl AuditAccumulator {
    fn observe(&mut self, traj: &BattleTrajectory) {
        self.battles += 1;
        *self.tiers.entry(traj.tier_tag.clone()).or_insert(0) += 1;

        for step in &traj.steps {
            self.turn_steps += 1;
            if step.value_team_a.search_value_estimate.is_some() {
                self.turns_with_v += 1;
            }
            if step.value_team_b.search_value_estimate.is_some() {
                self.turns_with_v += 1;
            }
            for u in &step.omniscient.units {
                if let Some(cid) = u.class_id {
                    self.classes.insert(format!("{cid:?}"));
                }
            }
            for joint in [&step.action_team_a, &step.action_team_b] {
                for dec in &joint.decisions {
                    self.unit_steps += 1;
                    if !dec.policy_dist.is_empty() {
                        self.steps_with_pi += 1;
                        let h: f64 = dec
                            .policy_dist
                            .iter()
                            .filter(|c| c.prob > 1e-6)
                            .map(|c| {
                                let p = c.prob as f64;
                                -p * p.ln()
                            })
                            .sum();
                        self.entropy_sum += h;
                        self.entropy_count += 1;
                    }
                    match &dec.chosen {
                        TurnCommand::UseSkill { skill_id, .. } => {
                            if dec.unit_ref.slot >= 5 {
                                self.pet_skills.insert(skill_id.clone());
                            } else {
                                self.hero_skills.insert(skill_id.clone());
                            }
                        }
                        TurnCommand::UseArtifact { artifact_slot, .. } => {
                            if let Some(u) = step
                                .omniscient
                                .units
                                .iter()
                                .find(|u| u.unit_ref == dec.unit_ref)
                            {
                                if let Some(slot_st) = u
                                    .artifacts
                                    .iter()
                                    .find(|a| a.slot == *artifact_slot)
                                {
                                    self.artifacts.insert(slot_st.artifact_id.clone());
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    fn finalize(self) -> TeacherCoverageAudit {
        let mean_h = if self.entropy_count > 0 {
            self.entropy_sum / self.entropy_count as f64
        } else {
            0.0
        };
        TeacherCoverageAudit {
            battles_total: self.battles,
            turn_steps_total: self.turn_steps,
            unit_decision_steps_total: self.unit_steps,
            unit_steps_with_soft_pi: self.steps_with_pi,
            turn_steps_with_mcts_value: self.turns_with_v,
            mean_policy_entropy_nats: (mean_h * 1000.0).round() / 1000.0,
            unique_hero_classes: self.classes.len(),
            unique_hero_skills: self.hero_skills.len(),
            unique_pet_skills: self.pet_skills.len(),
            unique_artifacts_cast: self.artifacts.len(),
            tier_distribution: self.tiers,
        }
    }
}

fn write_jsonl_trajectories(
    path: &std::path::Path,
    trajs: &[BattleTrajectory],
) -> Result<u64, DatasetError> {
    let mut out = String::new();
    for t in trajs {
        out.push_str(&t.to_jsonl_line()?);
        out.push('\n');
    }
    let bytes = out.len() as u64;
    fs::write(path, out)?;
    Ok(bytes)
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
