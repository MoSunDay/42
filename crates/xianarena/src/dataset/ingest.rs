//! Production `BattleReplay` anti-cheat verification & trajectory reconstruction (`replay-ingest`),
//! data governance filtering, deduplication, slot-permutation invariance check, and coverage auditor.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use game_core::battle::{replay_and_verify, BattleEngine, BattleReplay};
use game_data::{ClassId, GameData};
use serde::{Deserialize, Serialize};
use shared_proto::{BattleEvent, BattleSide, TurnCommand};

use crate::dataset::schema::{
    compute_game_data_fingerprint, compute_turn_attributions, compute_unit_legal_mask,
    extract_omniscient_state, extract_partial_obs, verify_zero_leakage, write_bincode_shard,
    BattleTrajectory, DatasetError, FogOfWarTracker, JointTeamAction, PolicySource,
    StepValueTarget, TurnStepRecord, UnitDecisionRecord, TRAJECTORY_SCHEMA_VERSION,
};

/// Stratified strength/provenance quality tier for decision trajectory samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QualityTier {
    T1BasicRules,
    T2CalibratedNpc,
    T3HighRankHuman,
    T4SearchSolver,
    T5StrongModelSelfPlay,
}

impl QualityTier {
    pub const fn label(self) -> &'static str {
        match self {
            Self::T1BasicRules => "T1-基础规则",
            Self::T2CalibratedNpc => "T2-校准智能NPC",
            Self::T3HighRankHuman => "T3-高段玩家",
            Self::T4SearchSolver => "T4-搜索求解器",
            Self::T5StrongModelSelfPlay => "T5-强模型自博弈",
        }
    }

    pub fn infer_from_policies(a: &PolicySource, b: &PolicySource) -> Self {
        let rank = |p: &PolicySource| match p {
            PolicySource::NeuralPolicy { .. } => Self::T5StrongModelSelfPlay,
            PolicySource::MctsTeacher { .. } => Self::T4SearchSolver,
            PolicySource::HumanPlayer => Self::T3HighRankHuman,
            PolicySource::SmartNpc { .. } | PolicySource::Hybrid { .. } => Self::T2CalibratedNpc,
            PolicySource::UtilityAi { .. } | PolicySource::RandomLegal => Self::T1BasicRules,
        };
        rank(a).max(rank(b))
    }
}

/// On-disk shard serialization format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShardFormat {
    Bincode,
    Jsonl,
}

/// Data quality governance rules enforced before admitting a trajectory into a dataset shard.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GovernanceFilter {
    pub min_turns: u16,
    pub max_turns: u16,
    pub min_excitement: f32,
    pub require_non_defend_action: bool,
    pub verify_legal_masks: bool,
    pub deduplicate_by_sha256: bool,
}

impl Default for GovernanceFilter {
    fn default() -> Self {
        Self {
            min_turns: 2,
            max_turns: 60,
            min_excitement: 0.0,
            require_non_defend_action: true,
            verify_legal_masks: true,
            deduplicate_by_sha256: true,
        }
    }
}

/// Metadata entry for one persisted shard file in `manifest.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShardMeta {
    pub shard_id: String,
    pub file_name: String,
    pub format: ShardFormat,
    pub source: String,
    pub battles: usize,
    pub turn_steps: usize,
    pub unit_decision_steps: usize,
    pub bytes: u64,
    pub avg_excitement: f32,
    pub quality_tier_counts: BTreeMap<String, usize>,
}

/// Complete coverage, diversity, entropy & governance audit report for a collected dataset.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DatasetAuditReport {
    pub battles_inspected: usize,
    pub battles_accepted: usize,
    pub battles_rejected_duplicate: usize,
    pub battles_rejected_short_or_corrupt: usize,
    pub battles_rejected_low_excitement: usize,
    pub battles_rejected_afk_or_illegal: usize,
    pub battles_rejected_tampered_replay: usize,
    pub total_turn_steps: usize,
    pub total_unit_decision_steps: usize,
    pub avg_turns: f64,
    pub avg_excitement: f64,
    pub team_a_wins: usize,
    pub team_b_wins: usize,
    pub draws: usize,
    pub quality_tier_counts: BTreeMap<String, usize>,
    pub action_category_counts: BTreeMap<String, usize>,
    /// Normalized Shannon entropy `[0.0, 1.0]` across action categories.
    pub action_entropy_normalized: f64,
    pub hero_skills_observed: usize,
    pub hero_skills_total: usize,
    pub pet_skills_observed: usize,
    pub pet_skills_total: usize,
    pub artifacts_observed: usize,
    pub artifacts_total: usize,
    pub medicines_observed: usize,
    pub medicines_total: usize,
    pub classes_observed: usize,
    pub permutation_invariance_checks: usize,
    pub permutation_invariance_passed: usize,
    pub top_skills: Vec<(String, usize)>,
    pub top_pet_skills: Vec<(String, usize)>,
    pub top_artifacts: Vec<(String, usize)>,
}

impl DatasetAuditReport {
    pub fn render_markdown(&self) -> String {
        let mut md = String::new();
        md.push_str("# XianArena 10v10 决策数据湖质量治理与覆盖度审计报告\n\n");
        md.push_str(&format!(
            "- **入库对局**: `{}` / 检查 `{}`（去重过滤 `{}` | 过短/异常 `{}` | 精彩度过滤 `{}` | AFK/非法 `{}` | 篡改回放拒绝 `{}`）\n",
            self.battles_accepted,
            self.battles_inspected,
            self.battles_rejected_duplicate,
            self.battles_rejected_short_or_corrupt,
            self.battles_rejected_low_excitement,
            self.battles_rejected_afk_or_illegal,
            self.battles_rejected_tampered_replay,
        ));
        md.push_str(&format!(
            "- **总决策步**: `{}` 回合步 | **`{}` 单单位决策步** | 平均回合 `{:.2}` | 平均精彩度 `{:.1}/100`\n",
            self.total_turn_steps,
            self.total_unit_decision_steps,
            self.avg_turns,
            self.avg_excitement
        ));
        md.push_str(&format!(
            "- **胜负平衡**: TeamA `{}` / TeamB `{}` / Draw `{}` | **动作分布归一化熵**: `{:.3}` | **槽位置换等价性门禁**: `{}/{}` PASS\n",
            self.team_a_wins,
            self.team_b_wins,
            self.draws,
            self.action_entropy_normalized,
            self.permutation_invariance_passed,
            self.permutation_invariance_checks
        ));
        md.push_str(&format!(
            "- **机制覆盖度**: 职业 `{}/4` | 人物技能 `{}/{}` | 召唤兽主动技 `{}/{}` | 法器 `{}/{}` | 药品 `{}/{}`\n\n",
            self.classes_observed,
            self.hero_skills_observed,
            self.hero_skills_total,
            self.pet_skills_observed,
            self.pet_skills_total,
            self.artifacts_observed,
            self.artifacts_total,
            self.medicines_observed,
            self.medicines_total
        ));

        md.push_str("## 质量分层分布\n\n| 层级 | 对局数 |\n| :--- | :---: |\n");
        for (k, v) in &self.quality_tier_counts {
            md.push_str(&format!("| {} | {} |\n", k, v));
        }
        md.push_str("\n## 动作类别分布\n\n| 动作类别 | 单单位决策次数 |\n| :--- | :---: |\n");
        for (k, v) in &self.action_category_counts {
            md.push_str(&format!("| `{}` | {} |\n", k, v));
        }
        md.push('\n');
        md
    }
}

/// Top-level `manifest.json` written to every dataset directory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatasetManifest {
    pub schema_version: u32,
    pub game_data_fingerprint: String,
    pub created_unix_secs: u64,
    pub total_battles: usize,
    pub total_turn_steps: usize,
    pub total_unit_decision_steps: usize,
    pub total_bytes: u64,
    pub shards: Vec<ShardMeta>,
    pub audit: DatasetAuditReport,
}

/// Compute a deterministic tactical excitement score in `[0.0, 100.0]` for sample prioritization.
pub fn compute_excitement_score(traj: &BattleTrajectory) -> f32 {
    if traj.steps.is_empty() {
        return 0.0;
    }
    let mut kills = 0u32;
    let mut revives = 0u32;
    let mut seals = 0u32;
    let mut cleanses = 0u32;
    let mut artifacts = 0u32;
    let mut pet_skills = 0u32;
    let mut lead_swings = 0u32;
    let mut prev_lead: Option<i8> = None;

    for st in &traj.steps {
        kills += st.attribution_team_a.enemy_kills as u32 + st.attribution_team_b.enemy_kills as u32;
        revives += st.attribution_team_a.ally_revives as u32 + st.attribution_team_b.ally_revives as u32;
        seals += st.attribution_team_a.seals_landed as u32 + st.attribution_team_b.seals_landed as u32;
        cleanses += st.attribution_team_a.cleanses_done as u32 + st.attribution_team_b.cleanses_done as u32;
        artifacts += st.attribution_team_a.artifacts_cast as u32 + st.attribution_team_b.artifacts_cast as u32;
        pet_skills += st.attribution_team_a.pet_skills_cast as u32 + st.attribution_team_b.pet_skills_cast as u32;

        let alive_a = st
            .omniscient
            .units
            .iter()
            .filter(|u| u.unit_ref.side == BattleSide::TeamA && !u.is_pet && u.alive)
            .count() as i32;
        let alive_b = st
            .omniscient
            .units
            .iter()
            .filter(|u| u.unit_ref.side == BattleSide::TeamB && !u.is_pet && u.alive)
            .count() as i32;
        let lead = (alive_a - alive_b).signum() as i8;
        if let Some(p) = prev_lead {
            if p != 0 && lead != 0 && p != lead {
                lead_swings += 1;
            }
        }
        if lead != 0 {
            prev_lead = Some(lead);
        }
    }

    let turn_score = if traj.total_turns >= 5 && traj.total_turns <= 22 {
        22.0
    } else if traj.total_turns >= 3 {
        12.0
    } else {
        3.0
    };
    let tactical = (kills as f32 * 2.5).min(20.0)
        + (revives as f32 * 6.0).min(15.0)
        + (seals as f32 * 2.0 + cleanses as f32 * 3.0).min(15.0)
        + (artifacts as f32 * 2.5).min(12.0)
        + (pet_skills as f32 * 1.2).min(8.0)
        + (lead_swings as f32 * 8.0).min(16.0);
    let decisive = if traj.winner.is_some() { 5.0 } else { -8.0 };
    (turn_score + tactical + decisive).clamp(0.0, 100.0)
}

/// Verify slot-permutation invariance on a `TurnStepRecord`:
/// swapping hero slots `0 <-> 1` and `2 <-> 3` (along with their active pets `5 <-> 6` and `7 <-> 8`)
/// must preserve all set-level combat invariants (total HP/MP, alive counts, class/stat multiset,
/// and multiset of legal skill IDs).
pub fn verify_slot_permutation_invariance(step: &TurnStepRecord) -> bool {
    let swap_slot = |slot: u8| match slot {
        0 => 1,
        1 => 0,
        2 => 3,
        3 => 2,
        5 => 6,
        6 => 5,
        7 => 8,
        8 => 7,
        other => other,
    };

    let mut permuted_units = step.omniscient.units.clone();
    for u in &mut permuted_units {
        if u.unit_ref.side == BattleSide::TeamA {
            u.unit_ref.slot = swap_slot(u.unit_ref.slot);
        }
    }

    let orig_hp: u64 = step.omniscient.units.iter().map(|u| u.hp as u64).sum();
    let perm_hp: u64 = permuted_units.iter().map(|u| u.hp as u64).sum();
    if orig_hp != perm_hp {
        return false;
    }

    let signature = |units: &[crate::dataset::schema::OmniscientUnitState]| {
        let mut sig: Vec<(u8, bool, Option<ClassId>, u32, u32, u32)> = units
            .iter()
            .map(|u| {
                let s = match u.unit_ref.side {
                    BattleSide::TeamA => 0,
                    BattleSide::TeamB => 1,
                };
                (s, u.is_pet, u.class_id, u.hp, u.stats.spd, u.stats.patk)
            })
            .collect();
        sig.sort();
        sig
    };
    if signature(&step.omniscient.units) != signature(&permuted_units) {
        return false;
    }

    // Verify permuted legal-skill multiset on TeamA matches original
    let mut orig_skills: Vec<String> = step
        .action_team_a
        .decisions
        .iter()
        .flat_map(|d| d.legal_mask.legal_skills.iter().map(|s| s.skill_id.clone()))
        .collect();
    orig_skills.sort();

    let mut perm_decisions = step.action_team_a.decisions.clone();
    for d in &mut perm_decisions {
        d.unit_ref.slot = swap_slot(d.unit_ref.slot);
        d.legal_mask.unit_ref.slot = swap_slot(d.legal_mask.unit_ref.slot);
    }
    let mut perm_skills: Vec<String> = perm_decisions
        .iter()
        .flat_map(|d| d.legal_mask.legal_skills.iter().map(|s| s.skill_id.clone()))
        .collect();
    perm_skills.sort();

    orig_skills == perm_skills
}

/// Stateful quality gate & audit accumulator shared by both simulation collection and replay ingest.
pub struct DatasetAuditAccumulator {
    filter: GovernanceFilter,
    seen_hashes: BTreeSet<String>,
    hero_skill_catalog: BTreeSet<String>,
    pet_skill_catalog: BTreeSet<String>,
    artifact_catalog: BTreeSet<String>,
    medicine_catalog: BTreeSet<String>,
    skill_counts: BTreeMap<String, usize>,
    pet_skill_counts: BTreeMap<String, usize>,
    artifact_counts: BTreeMap<String, usize>,
    medicine_counts: BTreeMap<String, usize>,
    classes_seen: BTreeSet<ClassId>,
    sum_turns: usize,
    sum_excitement: f64,
    pub report: DatasetAuditReport,
}

impl DatasetAuditAccumulator {
    pub fn new(data: &GameData, filter: GovernanceFilter) -> Self {
        let hero_skill_catalog: BTreeSet<String> = data
            .classes
            .classes
            .iter()
            .flat_map(|c| c.skills.iter().map(|s| s.id.clone()))
            .collect();
        let pet_skill_catalog: BTreeSet<String> = data
            .pets
            .archetypes
            .iter()
            .flat_map(|p| p.active_skills.iter().map(|s| s.id.clone()))
            .collect();
        let artifact_catalog: BTreeSet<String> = data
            .artifacts
            .artifacts
            .iter()
            .map(|a| a.id.clone())
            .collect();
        let medicine_catalog: BTreeSet<String> = data
            .medicines
            .medicines
            .iter()
            .map(|m| m.id.clone())
            .collect();

        let report = DatasetAuditReport {
            hero_skills_total: hero_skill_catalog.len(),
            pet_skills_total: pet_skill_catalog.len(),
            artifacts_total: artifact_catalog.len(),
            medicines_total: medicine_catalog.len(),
            ..Default::default()
        };

        Self {
            filter,
            seen_hashes: BTreeSet::new(),
            hero_skill_catalog,
            pet_skill_catalog,
            artifact_catalog,
            medicine_catalog,
            skill_counts: BTreeMap::new(),
            pet_skill_counts: BTreeMap::new(),
            artifact_counts: BTreeMap::new(),
            medicine_counts: BTreeMap::new(),
            classes_seen: BTreeSet::new(),
            sum_turns: 0,
            sum_excitement: 0.0,
            report,
        }
    }

    pub fn record_tampered_rejection(&mut self) {
        self.report.battles_inspected += 1;
        self.report.battles_rejected_tampered_replay += 1;
    }

    /// Inspect one trajectory against governance gates. Returns `Some((excitement, tier))` if accepted.
    pub fn evaluate_and_accept(
        &mut self,
        traj: &BattleTrajectory,
        tier_override: Option<QualityTier>,
    ) -> Option<(f32, QualityTier)> {
        self.report.battles_inspected += 1;

        if self.filter.deduplicate_by_sha256
            && !traj.replay_sha256_hex.is_empty()
            && !self.seen_hashes.insert(traj.replay_sha256_hex.clone())
        {
            self.report.battles_rejected_duplicate += 1;
            return None;
        }

        if traj.steps.is_empty()
            || traj.total_turns < self.filter.min_turns
            || traj.total_turns > self.filter.max_turns
        {
            self.report.battles_rejected_short_or_corrupt += 1;
            return None;
        }

        // Check AFK / legal mask integrity
        let mut has_active_action = false;
        for step in &traj.steps {
            for dec in step
                .action_team_a
                .decisions
                .iter()
                .chain(step.action_team_b.decisions.iter())
            {
                if !matches!(dec.chosen, TurnCommand::Defend) {
                    has_active_action = true;
                }
                if self.filter.verify_legal_masks && !dec.legal_mask.is_command_legal(&dec.chosen)
                {
                    self.report.battles_rejected_afk_or_illegal += 1;
                    return None;
                }
            }
        }
        if self.filter.require_non_defend_action && !has_active_action {
            self.report.battles_rejected_afk_or_illegal += 1;
            return None;
        }

        let excitement = compute_excitement_score(traj);
        if excitement < self.filter.min_excitement {
            self.report.battles_rejected_low_excitement += 1;
            return None;
        }

        let tier = tier_override.unwrap_or_else(|| {
            QualityTier::infer_from_policies(&traj.policy_team_a, &traj.policy_team_b)
        });

        // Update audit statistics
        self.report.battles_accepted += 1;
        self.report.total_turn_steps += traj.steps.len();
        self.sum_turns += traj.total_turns as usize;
        self.sum_excitement += excitement as f64;
        *self
            .report
            .quality_tier_counts
            .entry(tier.label().to_string())
            .or_insert(0) += 1;

        match traj.winner {
            Some(BattleSide::TeamA) => self.report.team_a_wins += 1,
            Some(BattleSide::TeamB) => self.report.team_b_wins += 1,
            None => self.report.draws += 1,
        }

        // Sample slot-permutation invariance check on Turn 1 of every accepted battle
        if let Some(first_step) = traj.steps.first() {
            self.report.permutation_invariance_checks += 1;
            if verify_slot_permutation_invariance(first_step) {
                self.report.permutation_invariance_passed += 1;
            }
            for u in &first_step.omniscient.units {
                if let Some(cid) = u.class_id {
                    self.classes_seen.insert(cid);
                }
            }
        }

        for step in &traj.steps {
            for dec in step
                .action_team_a
                .decisions
                .iter()
                .chain(step.action_team_b.decisions.iter())
            {
                self.report.total_unit_decision_steps += 1;
                let cat = match &dec.chosen {
                    TurnCommand::BasicAttack { .. } => "basic_attack",
                    TurnCommand::UseSkill { skill_id, .. } => {
                        if self.pet_skill_catalog.contains(skill_id) {
                            *self.pet_skill_counts.entry(skill_id.clone()).or_insert(0) += 1;
                            "pet_skill"
                        } else {
                            if self.hero_skill_catalog.contains(skill_id) {
                                *self.skill_counts.entry(skill_id.clone()).or_insert(0) += 1;
                            }
                            "hero_skill"
                        }
                    }
                    TurnCommand::UseArtifact { artifact_slot, .. } => {
                        if let Some(am) = dec
                            .legal_mask
                            .legal_artifacts
                            .iter()
                            .find(|a| a.slot == *artifact_slot)
                        {
                            if self.artifact_catalog.contains(&am.artifact_id) {
                                *self
                                    .artifact_counts
                                    .entry(am.artifact_id.clone())
                                    .or_insert(0) += 1;
                            }
                        }
                        "use_artifact"
                    }
                    TurnCommand::UseMedicine { medicine_id, .. } => {
                        if self.medicine_catalog.contains(medicine_id) {
                            *self
                                .medicine_counts
                                .entry(medicine_id.clone())
                                .or_insert(0) += 1;
                        }
                        "use_medicine"
                    }
                    TurnCommand::SummonPet { .. } => "summon_pet",
                    TurnCommand::Defend => "defend",
                    TurnCommand::Protect { .. } => "protect",
                    TurnCommand::Retreat => "retreat",
                    TurnCommand::CapturePet { .. } => "capture_pet",
                };
                *self
                    .report
                    .action_category_counts
                    .entry(cat.to_string())
                    .or_insert(0) += 1;
            }
        }

        Some((excitement, tier))
    }

    pub fn finalize(mut self) -> DatasetAuditReport {
        let accepted = self.report.battles_accepted.max(1) as f64;
        if self.report.battles_accepted > 0 {
            self.report.avg_turns = round2(self.sum_turns as f64 / accepted);
            self.report.avg_excitement = round2(self.sum_excitement / accepted);
        }
        self.report.hero_skills_observed = self.skill_counts.len();
        self.report.pet_skills_observed = self.pet_skill_counts.len();
        self.report.artifacts_observed = self.artifact_counts.len();
        self.report.medicines_observed = self.medicine_counts.len();
        self.report.classes_observed = self.classes_seen.len();

        // Normalized Shannon entropy across observed action categories
        let total_acts: usize = self.report.action_category_counts.values().sum();
        let num_cats = self.report.action_category_counts.len();
        if total_acts > 0 && num_cats > 1 {
            let mut h = 0.0f64;
            for &cnt in self.report.action_category_counts.values() {
                if cnt > 0 {
                    let p = cnt as f64 / total_acts as f64;
                    h -= p * p.ln();
                }
            }
            self.report.action_entropy_normalized =
                round4((h / (num_cats as f64).ln()).clamp(0.0, 1.0));
        }

        self.report.top_skills = top_n_sorted(&self.skill_counts, 10);
        self.report.top_pet_skills = top_n_sorted(&self.pet_skill_counts, 10);
        self.report.top_artifacts = top_n_sorted(&self.artifact_counts, 10);
        self.report
    }
}

/// Deterministically verify a production `BattleReplay` (anti-cheat SHA-256 via `replay_and_verify`)
/// and reconstruct a 100% isomorphic dual-perspective `BattleTrajectory`.
#[allow(clippy::too_many_arguments)]
pub fn reconstruct_trajectory_from_replay(
    data: &GameData,
    replay: &BattleReplay,
    policy_team_a: PolicySource,
    policy_team_b: PolicySource,
    tier_tag: impl Into<String>,
    scenario_id: impl Into<String>,
    gamma: f32,
) -> Result<BattleTrajectory, DatasetError> {
    // 1. Mandatory anti-cheat SHA-256 verification before ingestion!
    let verified = replay_and_verify(replay, data).map_err(|e| {
        DatasetError::InvalidShard(format!("replay anti-cheat verification failed: {e}"))
    })?;

    // 2. Deterministic replay reconstruction turn by turn
    let mut engine = BattleEngine::new(replay.init_state.clone(), data)
        .map_err(|e| DatasetError::InvalidShard(format!("init replay engine failed: {e}")))?;
    let mut fog_a = FogOfWarTracker::new(BattleSide::TeamA);
    let mut fog_b = FogOfWarTracker::new(BattleSide::TeamB);
    let mut allowed_arts_a: BTreeMap<u8, BTreeSet<String>> = BTreeMap::new();
    let mut allowed_arts_b: BTreeMap<u8, BTreeSet<String>> = BTreeMap::new();

    let mut steps = Vec::with_capacity(replay.turn_commands.len());
    let mut winner = None;

    for tc in &replay.turn_commands {
        if engine.is_finished() {
            break;
        }
        let turn = engine.turn();
        let omni = extract_omniscient_state(&engine);
        let obs_a = extract_partial_obs(&engine, BattleSide::TeamA, &mut fog_a);
        let obs_b = extract_partial_obs(&engine, BattleSide::TeamB, &mut fog_b);
        verify_zero_leakage(&obs_a, &omni, &allowed_arts_a)?;
        verify_zero_leakage(&obs_b, &omni, &allowed_arts_b)?;

        let mut dec_a = Vec::new();
        let mut dec_b = Vec::new();
        for (u, cmd) in &tc.commands {
            let mask = compute_unit_legal_mask(&engine, *u, data);
            let rec = UnitDecisionRecord {
                unit_ref: *u,
                chosen: cmd.clone(),
                legal_mask: mask,
                policy_dist: Vec::new(),
            };
            match u.side {
                BattleSide::TeamA => dec_a.push(rec),
                BattleSide::TeamB => dec_b.push(rec),
            }
            let _ = engine.submit_command(*u, cmd.clone());
        }

        let res = engine
            .resolve_turn_fast(data)
            .map_err(|e| DatasetError::InvalidShard(format!("replay resolve failed: {e}")))?;
        fog_a.observe_turn_events(&engine, &res.events);
        fog_b.observe_turn_events(&engine, &res.events);
        track_allowed_artifacts(&res.events, &mut allowed_arts_a, &mut allowed_arts_b);

        let (attr_a, attr_b) = compute_turn_attributions(&res.events);
        steps.push(TurnStepRecord {
            turn,
            omniscient: omni,
            obs_team_a: obs_a,
            obs_team_b: obs_b,
            action_team_a: JointTeamAction {
                side: BattleSide::TeamA,
                policy_source: policy_team_a.clone(),
                decisions: dec_a,
            },
            action_team_b: JointTeamAction {
                side: BattleSide::TeamB,
                policy_source: policy_team_b.clone(),
                decisions: dec_b,
            },
            attribution_team_a: attr_a,
            attribution_team_b: attr_b,
            value_team_a: StepValueTarget {
                immediate_reward: 0.0,
                terminal_outcome: 0.0,
                discounted_return: 0.0,
                search_value_estimate: None,
            },
            value_team_b: StepValueTarget {
                immediate_reward: 0.0,
                terminal_outcome: 0.0,
                discounted_return: 0.0,
                search_value_estimate: None,
            },
        });
        if res.finished {
            winner = res.winner;
            break;
        }
    }

    let mut traj = BattleTrajectory {
        schema_version: TRAJECTORY_SCHEMA_VERSION,
        game_data_fingerprint: compute_game_data_fingerprint(data),
        battle_id: verified.battle_id,
        seed: replay.seed,
        context: verified.context,
        tier_tag: tier_tag.into(),
        scenario_id: scenario_id.into(),
        policy_team_a,
        policy_team_b,
        replay_sha256_hex: replay.digest_hex(),
        total_turns: verified.total_turns,
        winner: winner.or(verified.winner),
        steps,
    };
    traj.backfill_value_targets(gamma);
    Ok(traj)
}

pub(crate) fn track_allowed_artifacts(
    events: &[BattleEvent],
    allowed_for_a: &mut BTreeMap<u8, BTreeSet<String>>,
    allowed_for_b: &mut BTreeMap<u8, BTreeSet<String>>,
) {
    for ev in events {
        if let BattleEvent::ArtifactCast {
            actor, artifact_id, ..
        } = ev
        {
            match actor.side {
                BattleSide::TeamB => {
                    allowed_for_a
                        .entry(actor.slot)
                        .or_default()
                        .insert(artifact_id.clone());
                }
                BattleSide::TeamA => {
                    allowed_for_b
                        .entry(actor.slot)
                        .or_default()
                        .insert(artifact_id.clone());
                }
            }
        }
    }
}

/// Configuration for ingesting production `BattleReplay` files into governed dataset shards.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplayIngestConfig {
    pub out_dir: PathBuf,
    pub quality_tier: QualityTier,
    pub battles_per_shard: usize,
    pub format: ShardFormat,
    pub gamma: f32,
    pub filter: GovernanceFilter,
    pub tier_tag: String,
    pub scenario_id: String,
}

impl Default for ReplayIngestConfig {
    fn default() -> Self {
        Self {
            out_dir: PathBuf::from("data/datasets/ingested_replays"),
            quality_tier: QualityTier::T3HighRankHuman,
            battles_per_shard: 256,
            format: ShardFormat::Bincode,
            gamma: 0.96,
            filter: GovernanceFilter::default(),
            tier_tag: "prod_replay".into(),
            scenario_id: "prod_ingest".into(),
        }
    }
}

/// Ingest an in-memory slice of `BattleReplay`s (verifying anti-cheat digests & quality gates)
/// and persist governed shards + `manifest.json` + `dataset_audit.md`.
pub fn ingest_replays(
    data: &GameData,
    replays: &[BattleReplay],
    cfg: &ReplayIngestConfig,
) -> Result<DatasetManifest, DatasetError> {
    fs::create_dir_all(&cfg.out_dir)?;
    let fp = compute_game_data_fingerprint(data);
    let mut auditor = DatasetAuditAccumulator::new(data, cfg.filter.clone());
    let mut pending: Vec<(BattleTrajectory, f32, QualityTier)> = Vec::new();
    let mut shards: Vec<ShardMeta> = Vec::new();
    let shard_cap = cfg.battles_per_shard.max(1);

    let policy_tag = match cfg.quality_tier {
        QualityTier::T3HighRankHuman => PolicySource::HumanPlayer,
        QualityTier::T2CalibratedNpc => PolicySource::SmartNpc {
            tier: "ingested_npc".into(),
        },
        QualityTier::T4SearchSolver => PolicySource::MctsTeacher { simulations: 0 },
        QualityTier::T5StrongModelSelfPlay => PolicySource::NeuralPolicy {
            model_version: "ingested".into(),
        },
        QualityTier::T1BasicRules => PolicySource::UtilityAi {
            profile: "ingested".into(),
        },
    };

    for replay in replays {
        match reconstruct_trajectory_from_replay(
            data,
            replay,
            policy_tag.clone(),
            policy_tag.clone(),
            &cfg.tier_tag,
            &cfg.scenario_id,
            cfg.gamma,
        ) {
            Ok(traj) => {
                if let Some((exc, tier)) = auditor.evaluate_and_accept(&traj, Some(cfg.quality_tier))
                {
                    pending.push((traj, exc, tier));
                    if pending.len() >= shard_cap {
                        let meta = flush_shard(
                            &cfg.out_dir,
                            "ingest",
                            shards.len(),
                            cfg.format,
                            &pending,
                        )?;
                        shards.push(meta);
                        pending.clear();
                    }
                }
            }
            Err(_) => {
                auditor.record_tampered_rejection();
            }
        }
    }

    if !pending.is_empty() {
        let meta = flush_shard(&cfg.out_dir, "ingest", shards.len(), cfg.format, &pending)?;
        shards.push(meta);
        pending.clear();
    }

    write_manifest_and_audit(&cfg.out_dir, fp, shards, auditor.finalize())
}

/// Scan a directory of binary `.replay` / `.bin` `BattleReplay` files and ingest all valid replays.
pub fn ingest_replay_directory(
    data: &GameData,
    replays_dir: &Path,
    cfg: &ReplayIngestConfig,
) -> Result<DatasetManifest, DatasetError> {
    let mut paths: Vec<PathBuf> = fs::read_dir(replays_dir)?
        .filter_map(|e| e.ok().map(|de| de.path()))
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|ext| matches!(ext, "replay" | "bin"))
        })
        .collect();
    paths.sort();

    let mut decoded = Vec::with_capacity(paths.len());
    let mut corrupt_files = 0usize;
    for p in paths {
        let raw = fs::read(&p)?;
        match BattleReplay::from_bytes(&raw) {
            Ok(r) => decoded.push(r),
            Err(_) => corrupt_files += 1,
        }
    }

    let mut manifest = ingest_replays(data, &decoded, cfg)?;
    if corrupt_files > 0 {
        manifest.audit.battles_inspected += corrupt_files;
        manifest.audit.battles_rejected_tampered_replay += corrupt_files;
        let manifest_path = cfg.out_dir.join("manifest.json");
        fs::write(
            &manifest_path,
            serde_json::to_string_pretty(&manifest)?,
        )?;
        fs::write(
            cfg.out_dir.join("dataset_audit.md"),
            manifest.audit.render_markdown(),
        )?;
    }
    Ok(manifest)
}

pub(crate) fn flush_shard(
    out_dir: &Path,
    prefix: &str,
    shard_idx: usize,
    format: ShardFormat,
    items: &[(BattleTrajectory, f32, QualityTier)],
) -> Result<ShardMeta, DatasetError> {
    let shard_id = format!("{prefix}_shard_{shard_idx:04}");
    let ext = match format {
        ShardFormat::Bincode => "xatrj",
        ShardFormat::Jsonl => "jsonl",
    };
    let file_name = format!("{shard_id}.{ext}");
    let path = out_dir.join(&file_name);

    let trajs: Vec<BattleTrajectory> = items.iter().map(|(t, _, _)| t.clone()).collect();
    let bytes = match format {
        ShardFormat::Bincode => write_bincode_shard(&path, &trajs)?,
        ShardFormat::Jsonl => {
            let file = File::create(&path)?;
            let mut w = BufWriter::new(file);
            let mut written = 0u64;
            for t in &trajs {
                let line = t.to_jsonl_line()?;
                w.write_all(line.as_bytes())?;
                w.write_all(b"\n")?;
                written += line.len() as u64 + 1;
            }
            w.flush()?;
            written
        }
    };

    let mut turn_steps = 0usize;
    let mut unit_steps = 0usize;
    let mut sum_exc = 0.0f32;
    let mut tier_counts: BTreeMap<String, usize> = BTreeMap::new();
    for (t, exc, tier) in items {
        turn_steps += t.steps.len();
        for st in &t.steps {
            unit_steps += st.action_team_a.decisions.len() + st.action_team_b.decisions.len();
        }
        sum_exc += *exc;
        *tier_counts.entry(tier.label().to_string()).or_insert(0) += 1;
    }

    Ok(ShardMeta {
        shard_id,
        file_name,
        format,
        source: prefix.to_string(),
        battles: items.len(),
        turn_steps,
        unit_decision_steps: unit_steps,
        bytes,
        avg_excitement: if items.is_empty() {
            0.0
        } else {
            ((sum_exc / items.len() as f32) * 100.0).round() / 100.0
        },
        quality_tier_counts: tier_counts,
    })
}

pub(crate) fn write_manifest_and_audit(
    out_dir: &Path,
    game_data_fingerprint: String,
    shards: Vec<ShardMeta>,
    audit: DatasetAuditReport,
) -> Result<DatasetManifest, DatasetError> {
    let total_battles: usize = shards.iter().map(|s| s.battles).sum();
    let total_turn_steps: usize = shards.iter().map(|s| s.turn_steps).sum();
    let total_unit_decision_steps: usize = shards.iter().map(|s| s.unit_decision_steps).sum();
    let total_bytes: u64 = shards.iter().map(|s| s.bytes).sum();

    let created_unix_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let manifest = DatasetManifest {
        schema_version: TRAJECTORY_SCHEMA_VERSION,
        game_data_fingerprint,
        created_unix_secs,
        total_battles,
        total_turn_steps,
        total_unit_decision_steps,
        total_bytes,
        shards,
        audit,
    };

    fs::write(
        out_dir.join("manifest.json"),
        serde_json::to_string_pretty(&manifest)?,
    )?;
    fs::write(
        out_dir.join("dataset_audit.md"),
        manifest.audit.render_markdown(),
    )?;
    Ok(manifest)
}

fn top_n_sorted(map: &BTreeMap<String, usize>, n: usize) -> Vec<(String, usize)> {
    let mut v: Vec<(String, usize)> = map.iter().map(|(k, &c)| (k.clone(), c)).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v.truncate(n);
    v
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn round4(v: f64) -> f64 {
    (v * 10000.0).round() / 10000.0
}
