//! Human+Pet tactical pattern & anti-pattern miner (`mine_dataset_patterns`) and
//! data-driven offline evolutionary `UtilityWeights` calibrator (`calibrate_utility_weights`).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use game_ai::{CombatProfile, StrategyConfig, TeamDecisionPlanner, UtilityWeights};
use game_core::battle::{BattleEngine, BattleInitState};
use game_core::DeterministicRng;
use game_data::GameData;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleContext, BattleSide, TurnCommand};

use crate::balance::ab_test::{
    collapse_mirror_pairs, paired_delta_stats, spec_a_win_indicator, tiebreak_hp,
    PairedMetricDelta,
};
use crate::dataset::ingest::DatasetManifest;
use crate::dataset::schema::{read_bincode_shard, BattleTrajectory, DatasetError};
use crate::loadout::{build_hero_loadout, GearTierPreset, TeamCompPreset};
use crate::telemetry::{SingleBattleTelemetry, TelemetryAccumulator};

/// One discovered human+pet tactical synergy pattern or anti-pattern from the trajectory lake.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TacticalPatternFinding {
    pub id: String,
    pub name: String,
    pub is_anti_pattern: bool,
    pub side_battles_triggered: usize,
    pub trigger_rate_pct: f64,
    pub total_events: usize,
    pub winrate_when_triggered_pct: f64,
    pub winrate_without_pct: f64,
    pub winrate_lift_pct: f64,
    pub recommendation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TacticalMiningReport {
    pub dataset_source: String,
    pub battles_analyzed: usize,
    pub turn_steps_analyzed: usize,
    pub avg_in_battle_pet_summons_per_side: f64,
    pub avg_medicine_waste_per_side: f64,
    pub avg_artifacts_cast_per_side: f64,
    pub patterns: Vec<TacticalPatternFinding>,
}

impl TacticalMiningReport {
    pub fn render_markdown(&self) -> String {
        let mut md = String::new();
        md.push_str(&format!(
            "# XianArena 人宠协同战术模式与反模式挖掘报告 (`{}`)\n\n",
            self.dataset_source
        ));
        md.push_str(&format!(
            "- **分析对局**: `{}` 场（`{}` 回合步）| 场均单方补宠 `{:.2}` | 场均单方药抗浪费 `{:.2}` | 场均单方法器释放 `{:.2}`\n\n",
            self.battles_analyzed,
            self.turn_steps_analyzed,
            self.avg_in_battle_pet_summons_per_side,
            self.avg_medicine_waste_per_side,
            self.avg_artifacts_cast_per_side,
        ));
        md.push_str("| 类别 | 模式 ID | 战术名称 | 触发对局占比 | 触发时胜率 | 未触发胜率 | Δ胜率增益 | 落地建议 |\n");
        md.push_str("| :---: | :--- | :--- | :---: | :---: | :---: | :---: | :--- |\n");
        for p in &self.patterns {
            let kind = if p.is_anti_pattern { "反模式" } else { "正协同" };
            md.push_str(&format!(
                "| {} | `{}` | {} | {:.1}% ({}) | {:.1}% | {:.1}% | **{:+.2}%** | {} |\n",
                kind,
                p.id,
                p.name,
                p.trigger_rate_pct,
                p.side_battles_triggered,
                p.winrate_when_triggered_pct,
                p.winrate_without_pct,
                p.winrate_lift_pct,
                p.recommendation,
            ));
        }
        md.push('\n');
        md
    }

    pub fn write_artifacts(&self, out_dir: &Path) -> Result<(), DatasetError> {
        fs::create_dir_all(out_dir)?;
        fs::write(
            out_dir.join("tactical_mining_report.json"),
            serde_json::to_string_pretty(self)?,
        )?;
        fs::write(out_dir.join("tactical_mining_report.md"), self.render_markdown())?;
        Ok(())
    }
}

#[derive(Default)]
struct PatternStats {
    triggered_sides: usize,
    triggered_wins: f64,
    untriggered_sides: usize,
    untriggered_wins: f64,
    total_events: usize,
}

impl PatternStats {
    fn observe_side(&mut self, events_in_battle: usize, win_val: f64) {
        self.total_events += events_in_battle;
        if events_in_battle > 0 {
            self.triggered_sides += 1;
            self.triggered_wins += win_val;
        } else {
            self.untriggered_sides += 1;
            self.untriggered_wins += win_val;
        }
    }

    fn to_finding(
        &self,
        id: &str,
        name: &str,
        is_anti_pattern: bool,
        recommendation: &str,
    ) -> TacticalPatternFinding {
        let total_sides = (self.triggered_sides + self.untriggered_sides).max(1) as f64;
        let wr_with = if self.triggered_sides > 0 {
            (self.triggered_wins / self.triggered_sides as f64) * 100.0
        } else {
            0.0
        };
        let wr_without = if self.untriggered_sides > 0 {
            (self.untriggered_wins / self.untriggered_sides as f64) * 100.0
        } else {
            0.0
        };
        let lift = if self.triggered_sides > 0 && self.untriggered_sides > 0 {
            wr_with - wr_without
        } else {
            0.0
        };
        TacticalPatternFinding {
            id: id.to_string(),
            name: name.to_string(),
            is_anti_pattern,
            side_battles_triggered: self.triggered_sides,
            trigger_rate_pct: round2((self.triggered_sides as f64 / total_sides) * 100.0),
            total_events: self.total_events,
            winrate_when_triggered_pct: round2(wr_with),
            winrate_without_pct: round2(wr_without),
            winrate_lift_pct: round2(lift),
            recommendation: recommendation.to_string(),
        }
    }
}

/// Mine human+pet tactical synergy patterns and anti-patterns from a sharded dataset directory.
pub fn mine_dataset_directory(
    dataset_dir: &Path,
    max_shards: Option<usize>,
) -> Result<TacticalMiningReport, DatasetError> {
    let manifest_raw = fs::read_to_string(dataset_dir.join("manifest.json"))?;
    let manifest: DatasetManifest = serde_json::from_str(&manifest_raw)?;
    let limit = max_shards.unwrap_or(manifest.shards.len()).min(manifest.shards.len());

    let mut acc = MiningAccumulator::default();
    for shard in manifest.shards.iter().take(limit) {
        let path = dataset_dir.join(&shard.file_name);
        let trajs = read_bincode_shard(&path)?;
        for t in &trajs {
            acc.observe_trajectory(t);
        }
    }
    Ok(acc.finalize(dataset_dir.display().to_string()))
}

/// Mine tactical patterns directly from an in-memory slice of `BattleTrajectory` records.
pub fn mine_trajectories(label: &str, trajectories: &[BattleTrajectory]) -> TacticalMiningReport {
    let mut acc = MiningAccumulator::default();
    for t in trajectories {
        acc.observe_trajectory(t);
    }
    acc.finalize(label.to_string())
}

#[derive(Default)]
struct MiningAccumulator {
    battles: usize,
    turn_steps: usize,
    total_summons: usize,
    total_med_waste: usize,
    total_artifacts: usize,
    speed_pet_cleanse: PatternStats,
    turtle_revive_survive: PatternStats,
    pet_hero_focus_kill: PatternStats,
    pet_active_skill_tempo: PatternStats,
    suohun_rage_snipe: PatternStats,
    anti_med_resistance: PatternStats,
    anti_unreplaced_dead_pet: PatternStats,
}

impl MiningAccumulator {
    fn observe_trajectory(&mut self, traj: &BattleTrajectory) {
        self.battles += 1;
        self.turn_steps += traj.steps.len();

        for side in [BattleSide::TeamA, BattleSide::TeamB] {
            let win_val = match traj.winner {
                Some(w) if w == side => 1.0,
                Some(_) => 0.0,
                None => 0.5,
            };

            let mut ev_speed_cleanse = 0usize;
            let mut ev_turtle_revive = 0usize;
            let mut ev_focus_kill = 0usize;
            let mut ev_pet_skills = 0usize;
            let mut ev_rage_snipe = 0usize;
            let mut ev_med_waste = 0usize;
            let mut ev_dead_pet_idle = 0usize;
            let mut consecutive_dead_pet_turns: BTreeMap<u8, u8> = BTreeMap::new();

            for (step_idx, step) in traj.steps.iter().enumerate() {
                let (action, attr) = match side {
                    BattleSide::TeamA => (&step.action_team_a, &step.attribution_team_a),
                    BattleSide::TeamB => (&step.action_team_b, &step.attribution_team_b),
                };

                self.total_med_waste += attr.medicine_resistance_waste_count as usize;
                self.total_artifacts += attr.artifacts_cast as usize;
                ev_med_waste += attr.medicine_resistance_waste_count as usize;
                ev_pet_skills += attr.pet_skills_cast as usize;
                if attr.enemy_rage_drained >= 40 {
                    ev_rage_snipe += 1;
                }

                let mut pet_attacked = false;
                let mut hero_attacked = false;

                for dec in &action.decisions {
                    if dec.unit_ref.slot >= 5 {
                        // Pet decisions
                        match &dec.chosen {
                            TurnCommand::UseSkill { skill_id, .. }
                                if skill_id == "pet_yunling_swift_cleanse" =>
                            {
                                ev_speed_cleanse += 1;
                            }
                            TurnCommand::UseMedicine { medicine_id, target } => {
                                if medicine_id.contains("cleanse") {
                                    ev_speed_cleanse += 1;
                                } else if medicine_id.contains("revive") {
                                    // Check if revived ally survived into next turn!
                                    let survived_next = traj
                                        .steps
                                        .get(step_idx + 1)
                                        .and_then(|ns| {
                                            ns.omniscient
                                                .units
                                                .iter()
                                                .find(|u| u.unit_ref == *target)
                                        })
                                        .is_some_and(|u| u.alive);
                                    if survived_next {
                                        ev_turtle_revive += 1;
                                    }
                                }
                            }
                            TurnCommand::BasicAttack { .. } | TurnCommand::UseSkill { .. } => {
                                pet_attacked = true;
                            }
                            _ => {}
                        }
                    } else {
                        // Hero decisions
                        match &dec.chosen {
                            TurnCommand::SummonPet { .. } => {
                                self.total_summons += 1;
                            }
                            TurnCommand::BasicAttack { .. }
                            | TurnCommand::UseSkill { .. }
                            | TurnCommand::UseArtifact { .. } => {
                                hero_attacked = true;
                            }
                            _ => {}
                        }
                    }
                }

                if pet_attacked && hero_attacked && attr.enemy_kills > 0 {
                    ev_focus_kill += attr.enemy_kills as usize;
                }

                // Track idle dead-pet turns where hero still had legal summon slots
                for dec in &action.decisions {
                    if dec.unit_ref.slot < 5 {
                        let pet_slot = dec.unit_ref.slot + 5;
                        let pet_alive = step
                            .omniscient
                            .units
                            .iter()
                            .find(|u| u.unit_ref.side == side && u.unit_ref.slot == pet_slot)
                            .is_some_and(|u| u.alive);
                        if !pet_alive
                            && !dec.legal_mask.legal_summon_slots.is_empty()
                            && !matches!(dec.chosen, TurnCommand::SummonPet { .. })
                        {
                            let streak = consecutive_dead_pet_turns
                                .entry(dec.unit_ref.slot)
                                .or_insert(0);
                            *streak = streak.saturating_add(1);
                            if *streak >= 2 {
                                ev_dead_pet_idle += 1;
                            }
                        } else {
                            consecutive_dead_pet_turns.insert(dec.unit_ref.slot, 0);
                        }
                    }
                }
            }

            self.speed_pet_cleanse.observe_side(ev_speed_cleanse, win_val);
            self.turtle_revive_survive
                .observe_side(ev_turtle_revive, win_val);
            self.pet_hero_focus_kill
                .observe_side(ev_focus_kill, win_val);
            self.pet_active_skill_tempo
                .observe_side(usize::from(ev_pet_skills >= 3), win_val);
            self.suohun_rage_snipe.observe_side(ev_rage_snipe, win_val);
            self.anti_med_resistance.observe_side(ev_med_waste, win_val);
            self.anti_unreplaced_dead_pet
                .observe_side(ev_dead_pet_idle, win_val);
        }
    }

    fn finalize(self, source: String) -> TacticalMiningReport {
        let sides = (self.battles * 2).max(1) as f64;
        let patterns = vec![
            self.pet_hero_focus_kill.to_finding(
                "pet_hero_focus_kill",
                "人宠同回合集火击杀协同",
                false,
                "提高 lethal_kill_scale 与 focus_fire_scale，让宠与人物紧跟黑板集火目标完成点杀",
            ),
            self.speed_pet_cleanse.to_finding(
                "speed_pet_pre_cleanse_combo",
                "配速宠先手解封保出手",
                false,
                "上调 speed_pet_combo_bonus 与 cleanse_priority_scale，确保云灵团先于被封核心解控",
            ),
            self.turtle_revive_survive.to_finding(
                "turtle_slow_revive_survive",
                "龟速宠末速拉人躲守尸",
                false,
                "维持 revive_priority_scale 并通过黑板防止龟速拉人与医生救人冲突",
            ),
            self.suohun_rage_snipe.to_finding(
                "suohun_bell_rage_snipe",
                "锁魂镇岳铃预判控怒打断",
                false,
                "上调 rage_snipe_scale 精准压制敌方高怒大特技（归墟葫/太清瓶/两仪镜）",
            ),
            self.pet_active_skill_tempo.to_finding(
                "pet_active_skill_tempo",
                "召唤兽高频主动技节奏 (>=3次/局)",
                false,
                "上调 pet_skill_scale 优先释放苍渊螭龙怒/九尾狐三味真火/玄甲龟嘲讽护阵",
            ),
            self.anti_med_resistance.to_finding(
                "anti_pattern_medicine_resistance_waste",
                "同回合药抗衰减浪费 (>=3次吃药)",
                true,
                "黑板严格拦截第 3 次同回合非复活喂药，将药抗浪费压至近 0",
            ),
            self.anti_unreplaced_dead_pet.to_finding(
                "anti_pattern_unreplaced_dead_pet",
                "前排宠阵亡>=2回合不补宠（替补闲置）",
                true,
                "上调 pet_resummon_bonus 并在黑板限制单回合最多 1~2 人补宠，兼顾召唤轮换与输出节奏",
            ),
        ];

        TacticalMiningReport {
            dataset_source: source,
            battles_analyzed: self.battles,
            turn_steps_analyzed: self.turn_steps,
            avg_in_battle_pet_summons_per_side: round2(self.total_summons as f64 / sides),
            avg_medicine_waste_per_side: round2(self.total_med_waste as f64 / sides),
            avg_artifacts_cast_per_side: round2(self.total_artifacts as f64 / sides),
            patterns,
        }
    }
}

/// Configuration for offline evolutionary `UtilityWeights` calibration against legacy baseline.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationConfig {
    pub tier: GearTierPreset,
    pub profile: CombatProfile,
    pub max_turns: u16,
    pub generations: usize,
    pub population_size: usize,
    /// Mirror-swapped CRN battles per candidate evaluation during search.
    pub eval_battles: usize,
    /// Held-out out-of-sample mirror-swapped CRN battles for final statistical verification.
    pub validation_battles: usize,
    pub seed: u64,
}

impl Default for CalibrationConfig {
    fn default() -> Self {
        Self {
            tier: GearTierPreset::SafeLv6,
            profile: CombatProfile::GuildWarAllIn,
            max_turns: 28,
            generations: 4,
            population_size: 8,
            eval_battles: 32,
            validation_battles: 128,
            seed: 2026_1111,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenerationTrace {
    pub generation: usize,
    pub best_eval_winrate_pct: f64,
    pub avg_eval_winrate_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationReport {
    pub tier: GearTierPreset,
    pub profile: CombatProfile,
    pub seed: u64,
    pub generations_run: usize,
    pub candidates_evaluated: usize,
    pub validation_battles: usize,
    pub best_weights: UtilityWeights,
    /// Held-out out-of-sample CRN paired winrate delta vs `UtilityWeights::legacy_baseline()`.
    pub held_out_winrate_delta: PairedMetricDelta,
    pub baseline_pet_summons_per_battle: f64,
    pub calibrated_pet_summons_per_battle: f64,
    pub baseline_artifacts_per_battle: f64,
    pub calibrated_artifacts_per_battle: f64,
    pub baseline_med_waste_per_battle: f64,
    pub calibrated_med_waste_per_battle: f64,
    pub generation_history: Vec<GenerationTrace>,
}

impl CalibrationReport {
    pub fn render_markdown(&self) -> String {
        let mut md = String::new();
        md.push_str(&format!(
            "# XianArena `game-ai` 智能 NPC 权重数据驱动自动校准报告 (`{}` · `{:?}`)\n\n",
            self.tier.label(),
            self.profile
        ));
        md.push_str(&format!(
            "- **进化代数**: `{}` | **评估候选数**: `{}` | **独立验证场次 (CRN 镜像)**: `{}`\n",
            self.generations_run, self.candidates_evaluated, self.validation_battles
        ));
        md.push_str(&format!(
            "- **独立验证集胜率 (vs 原版硬编码 UtilityAI)**: **`{:.2}%`**（Δ `{:+.2}%` 95% CI `[{:+.2}%, {:+.2}%]`，`{}` `p={:.4}`）\n",
            self.held_out_winrate_delta.candidate_mean,
            self.held_out_winrate_delta.delta_mean,
            self.held_out_winrate_delta.ci95_low,
            self.held_out_winrate_delta.ci95_high,
            self.held_out_winrate_delta.significance,
            self.held_out_winrate_delta.p_value,
        ));
        md.push_str(&format!(
            "- **战术行为改善**：场均战中补宠 `{:.2}` -> `{:.2}` | 场均法器释放 `{:.2}` -> `{:.2}` | 场均药抗浪费 `{:.2}` -> `{:.2}`\n\n",
            self.baseline_pet_summons_per_battle,
            self.calibrated_pet_summons_per_battle,
            self.baseline_artifacts_per_battle,
            self.calibrated_artifacts_per_battle,
            self.baseline_med_waste_per_battle,
            self.calibrated_med_waste_per_battle,
        ));

        md.push_str("## 进化收敛曲线\n\n| 代数 | 最优搜索胜率 | 种群均胜率 |\n| :---: | :---: | :---: |\n");
        for g in &self.generation_history {
            md.push_str(&format!(
                "| Gen {} | **{:.2}%** | {:.2}% |\n",
                g.generation, g.best_eval_winrate_pct, g.avg_eval_winrate_pct
            ));
        }
        md.push_str("\n## 最优 `UtilityWeights` 参数 (TOML)\n\n```toml\n");
        md.push_str(&toml::to_string_pretty(&self.best_weights).unwrap_or_default());
        md.push_str("\n```\n");
        md
    }

    pub fn write_artifacts(&self, out_dir: &Path) -> Result<(), DatasetError> {
        fs::create_dir_all(out_dir)?;
        let weights_toml = toml::to_string_pretty(&self.best_weights)
            .map_err(|e| DatasetError::InvalidShard(e.to_string()))?;
        fs::write(out_dir.join("calibrated_utility_weights.toml"), weights_toml)?;
        fs::write(
            out_dir.join("calibrated_utility_weights.json"),
            serde_json::to_string_pretty(&self.best_weights)?,
        )?;
        fs::write(
            out_dir.join("calibration_report.json"),
            serde_json::to_string_pretty(self)?,
        )?;
        fs::write(out_dir.join("calibration_report.md"), self.render_markdown())?;
        Ok(())
    }
}

/// Offline evolutionary `(μ + λ)` optimizer for `UtilityWeights` against `UtilityWeights::legacy_baseline()`
/// with held-out out-of-sample CRN paired statistical validation.
pub fn calibrate_utility_weights(
    data: &GameData,
    cfg: &CalibrationConfig,
) -> Result<CalibrationReport, DatasetError> {
    let mut rng = DeterministicRng::new(cfg.seed);
    let legacy = UtilityWeights::legacy_baseline();
    let eval_even = {
        let b = cfg.eval_battles.max(4);
        b - (b % 2)
    };
    let val_even = {
        let b = cfg.validation_battles.max(8);
        b - (b % 2)
    };

    // Curated initial seed population spanning tactical hypotheses
    let mut population = initial_weight_population();
    let target_pop = cfg.population_size.max(4);
    while population.len() < target_pop {
        let base = population[rng.gen_index(population.len())].clone();
        population.push(mutate_weights(&base, &mut rng, 0.25));
    }
    population.truncate(target_pop);

    let mut total_evaluated = 0usize;
    let mut history = Vec::with_capacity(cfg.generations + 1);
    let train_seed = cfg.seed ^ 0x1000;

    let mut scored: Vec<(UtilityWeights, f64)> = Vec::with_capacity(population.len());
    for w in population {
        let wr = eval_weights_vs_legacy(
            data,
            &w,
            &legacy,
            cfg.tier,
            cfg.profile,
            cfg.max_turns,
            eval_even,
            train_seed,
        )?;
        total_evaluated += 1;
        scored.push((w, wr));
    }
    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut best_overall = scored[0].clone();
    history.push(GenerationTrace {
        generation: 0,
        best_eval_winrate_pct: round2(scored[0].1),
        avg_eval_winrate_pct: round2(
            scored.iter().map(|(_, v)| *v).sum::<f64>() / scored.len().max(1) as f64,
        ),
    });

    for gen in 1..=cfg.generations {
        let sigma = (0.28 / (1.0 + 0.35 * gen as f32)).max(0.08);
        let elite_count = (target_pop / 2).max(2);
        let mut gen_scored: Vec<(UtilityWeights, f64)> = scored
            .iter()
            .take(elite_count)
            .cloned()
            .collect();

        while gen_scored.len() < target_pop {
            let p1 = &scored[rng.gen_index(elite_count)].0;
            let p2 = &scored[rng.gen_index(elite_count)].0;
            let child = mutate_weights(&crossover_weights(p1, p2, &mut rng), &mut rng, sigma);
            let wr = eval_weights_vs_legacy(
                data,
                &child,
                &legacy,
                cfg.tier,
                cfg.profile,
                cfg.max_turns,
                eval_even,
                train_seed,
            )?;
            total_evaluated += 1;
            gen_scored.push((child, wr));
        }
        gen_scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        if gen_scored[0].1 > best_overall.1 {
            best_overall = gen_scored[0].clone();
        }
        history.push(GenerationTrace {
            generation: gen,
            best_eval_winrate_pct: round2(gen_scored[0].1),
            avg_eval_winrate_pct: round2(
                gen_scored.iter().map(|(_, v)| *v).sum::<f64>() / gen_scored.len().max(1) as f64,
            ),
        });
        scored = gen_scored;
    }

    let best_weights = best_overall.0;

    // Held-out out-of-sample mirror-swapped CRN validation on completely unseen seeds!
    let val_seed = cfg.seed ^ 0xDEAD_BEEF_CAFE_1111;
    let (wr_delta, base_sum, cal_sum, base_art, cal_art, base_waste, cal_waste) =
        validate_weights_crn(
            data,
            &best_weights,
            &legacy,
            cfg.tier,
            cfg.profile,
            cfg.max_turns,
            val_even,
            val_seed,
        )?;

    Ok(CalibrationReport {
        tier: cfg.tier,
        profile: cfg.profile,
        seed: cfg.seed,
        generations_run: cfg.generations,
        candidates_evaluated: total_evaluated,
        validation_battles: val_even,
        best_weights,
        held_out_winrate_delta: wr_delta,
        baseline_pet_summons_per_battle: round2(base_sum),
        calibrated_pet_summons_per_battle: round2(cal_sum),
        baseline_artifacts_per_battle: round2(base_art),
        calibrated_artifacts_per_battle: round2(cal_art),
        baseline_med_waste_per_battle: round2(base_waste),
        calibrated_med_waste_per_battle: round2(cal_waste),
        generation_history: history,
    })
}

fn initial_weight_population() -> Vec<UtilityWeights> {
    let mut hero_exec_blitz = UtilityWeights::calibrated_v1();
    hero_exec_blitz.coordinated_focus_bonus = 95.0;
    hero_exec_blitz.hero_target_bonus = 18.0;
    hero_exec_blitz.speed_artifact_score = 115.0;
    hero_exec_blitz.stat_artifact_score = 85.0;
    hero_exec_blitz.proactive_support_buff_bonus = 95.0;
    hero_exec_blitz.pet_resummon_bonus = 62.0;
    hero_exec_blitz.rest_skill_penalty = 4.0;
    hero_exec_blitz.seal_priority_scale = 1.45;

    let mut team_speed_flag = UtilityWeights::calibrated_v1();
    team_speed_flag.coordinated_focus_bonus = 75.0;
    team_speed_flag.hero_target_bonus = 8.0;
    team_speed_flag.speed_artifact_score = 220.0;
    team_speed_flag.proactive_support_buff_bonus = 110.0;
    team_speed_flag.pet_resummon_bonus = 66.0;
    team_speed_flag.rest_skill_penalty = 12.0;

    let mut sustain_resummon = UtilityWeights::calibrated_v1();
    sustain_resummon.coordinated_focus_bonus = 60.0;
    sustain_resummon.hero_target_bonus = 0.0;
    sustain_resummon.speed_artifact_score = 95.0;
    sustain_resummon.stat_artifact_score = 80.0;
    sustain_resummon.proactive_support_buff_bonus = 85.0;
    sustain_resummon.heal_urgency_scale = 1.40;
    sustain_resummon.revive_priority_scale = 1.50;
    sustain_resummon.cleanse_priority_scale = 1.40;
    sustain_resummon.emergency_artifact_score = 145.0;
    sustain_resummon.pet_resummon_bonus = 65.0;
    sustain_resummon.rest_skill_penalty = 14.0;

    let mut zero_focus_buffs = UtilityWeights::calibrated_v1();
    zero_focus_buffs.coordinated_focus_bonus = 0.0;
    zero_focus_buffs.hero_target_bonus = 0.0;
    zero_focus_buffs.speed_artifact_score = 90.0;
    zero_focus_buffs.stat_artifact_score = 75.0;
    zero_focus_buffs.proactive_support_buff_bonus = 90.0;
    zero_focus_buffs.pet_resummon_bonus = 62.0;
    zero_focus_buffs.rest_skill_penalty = 10.0;

    vec![
        UtilityWeights::legacy_baseline(),
        UtilityWeights::calibrated_v1(),
        hero_exec_blitz,
        team_speed_flag,
        sustain_resummon,
        zero_focus_buffs,
    ]
}

fn crossover_weights(
    a: &UtilityWeights,
    b: &UtilityWeights,
    rng: &mut DeterministicRng,
) -> UtilityWeights {
    let pick = |x: f32, y: f32, r: &mut DeterministicRng| {
        if r.gen_index(2) == 0 {
            x
        } else {
            y
        }
    };
    UtilityWeights {
        lethal_kill_scale: pick(a.lethal_kill_scale, b.lethal_kill_scale, rng),
        focus_fire_scale: pick(a.focus_fire_scale, b.focus_fire_scale, rng),
        overkill_penalty_scale: pick(a.overkill_penalty_scale, b.overkill_penalty_scale, rng),
        seal_priority_scale: pick(a.seal_priority_scale, b.seal_priority_scale, rng),
        heal_urgency_scale: pick(a.heal_urgency_scale, b.heal_urgency_scale, rng),
        revive_priority_scale: pick(a.revive_priority_scale, b.revive_priority_scale, rng),
        cleanse_priority_scale: pick(a.cleanse_priority_scale, b.cleanse_priority_scale, rng),
        pet_resummon_bonus: pick(a.pet_resummon_bonus, b.pet_resummon_bonus, rng),
        max_same_turn_pet_summons: if rng.gen_index(2) == 0 {
            a.max_same_turn_pet_summons
        } else {
            b.max_same_turn_pet_summons
        },
        pet_skill_scale: pick(a.pet_skill_scale, b.pet_skill_scale, rng),
        speed_artifact_score: pick(a.speed_artifact_score, b.speed_artifact_score, rng),
        stat_artifact_score: pick(a.stat_artifact_score, b.stat_artifact_score, rng),
        emergency_artifact_score: pick(a.emergency_artifact_score, b.emergency_artifact_score, rng),
        rage_snipe_scale: pick(a.rage_snipe_scale, b.rage_snipe_scale, rng),
        medicine_feed_scale: pick(a.medicine_feed_scale, b.medicine_feed_scale, rng),
        speed_pet_combo_bonus: pick(a.speed_pet_combo_bonus, b.speed_pet_combo_bonus, rng),
        hero_target_bonus: pick(a.hero_target_bonus, b.hero_target_bonus, rng),
        healer_focus_bonus: pick(a.healer_focus_bonus, b.healer_focus_bonus, rng),
        rage_snipe_min_rage: if rng.gen_index(2) == 0 {
            a.rage_snipe_min_rage
        } else {
            b.rage_snipe_min_rage
        },
        aoe_damage_scale: pick(a.aoe_damage_scale, b.aoe_damage_scale, rng),
        coordinated_focus_bonus: pick(a.coordinated_focus_bonus, b.coordinated_focus_bonus, rng),
        proactive_support_buff_bonus: pick(
            a.proactive_support_buff_bonus,
            b.proactive_support_buff_bonus,
            rng,
        ),
        rest_skill_penalty: pick(a.rest_skill_penalty, b.rest_skill_penalty, rng),
    }
}

fn mutate_weights(
    base: &UtilityWeights,
    rng: &mut DeterministicRng,
    sigma: f32,
) -> UtilityWeights {
    let mut w = base.clone();
    let jitter = |val: f32, step: f32, r: &mut DeterministicRng| -> f32 {
        if r.gen_f32() < 0.45 {
            val + (r.gen_f32() * 2.0 - 1.0) * step
        } else {
            val
        }
    };
    w.lethal_kill_scale = jitter(w.lethal_kill_scale, sigma * 1.1, rng);
    w.focus_fire_scale = jitter(w.focus_fire_scale, sigma * 1.1, rng);
    w.overkill_penalty_scale = jitter(w.overkill_penalty_scale, sigma, rng);
    w.seal_priority_scale = jitter(w.seal_priority_scale, sigma, rng);
    w.heal_urgency_scale = jitter(w.heal_urgency_scale, sigma, rng);
    w.revive_priority_scale = jitter(w.revive_priority_scale, sigma, rng);
    w.cleanse_priority_scale = jitter(w.cleanse_priority_scale, sigma, rng);
    w.pet_resummon_bonus = jitter(w.pet_resummon_bonus, sigma * 45.0, rng);
    if rng.gen_f32() < 0.25 {
        w.max_same_turn_pet_summons = (1 + rng.gen_index(3)) as u8;
    }
    w.pet_skill_scale = jitter(w.pet_skill_scale, sigma, rng);
    w.speed_artifact_score = jitter(w.speed_artifact_score, sigma * 70.0, rng);
    w.stat_artifact_score = jitter(w.stat_artifact_score, sigma * 65.0, rng);
    w.emergency_artifact_score = jitter(w.emergency_artifact_score, sigma * 65.0, rng);
    w.rage_snipe_scale = jitter(w.rage_snipe_scale, sigma, rng);
    w.medicine_feed_scale = jitter(w.medicine_feed_scale, sigma * 0.8, rng);
    w.speed_pet_combo_bonus = jitter(w.speed_pet_combo_bonus, sigma * 25.0, rng);
    w.hero_target_bonus = jitter(w.hero_target_bonus, sigma * 45.0, rng);
    w.healer_focus_bonus = jitter(w.healer_focus_bonus, sigma * 40.0, rng);
    if rng.gen_f32() < 0.45 {
        let delta = ((rng.gen_f32() * 2.0 - 1.0) * (sigma * 60.0)).round() as i32;
        w.rage_snipe_min_rage = (w.rage_snipe_min_rage as i32 + delta).clamp(60, 145) as u16;
    }
    w.aoe_damage_scale = jitter(w.aoe_damage_scale, sigma * 0.8, rng);
    w.coordinated_focus_bonus = jitter(w.coordinated_focus_bonus, sigma * 55.0, rng);
    w.proactive_support_buff_bonus = jitter(w.proactive_support_buff_bonus, sigma * 55.0, rng);
    w.rest_skill_penalty = jitter(w.rest_skill_penalty, sigma * 45.0, rng);
    w.clamp_safe();
    w
}

#[allow(clippy::too_many_arguments)]
fn eval_weights_vs_legacy(
    data: &GameData,
    candidate: &UtilityWeights,
    legacy: &UtilityWeights,
    tier: GearTierPreset,
    profile: CombatProfile,
    max_turns: u16,
    even_battles: usize,
    seed: u64,
) -> Result<f64, DatasetError> {
    let pairs = even_battles / 2;
    let comps = [
        TeamCompPreset::FlexLingxu,
        TeamCompPreset::FlexTianjian,
        TeamCompPreset::FlexXuanlei,
        TeamCompPreset::FlexJishi,
    ];
    let strat_cand = StrategyConfig::from_profile(profile).with_weights(candidate.clone());
    let strat_base = StrategyConfig::from_profile(profile).with_weights(legacy.clone());

    let results: Result<Vec<f64>, DatasetError> = (0..pairs)
        .into_par_iter()
        .map(|p| {
            let comp = comps[p % comps.len()];
            let s = seed ^ ((p as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let t1 = run_strategy_duel(data, tier, comp, &strat_cand, &strat_base, max_turns, s, p as u64 * 2 + 1)?;
            let t2 = run_strategy_duel(data, tier, comp, &strat_base, &strat_cand, max_turns, s, p as u64 * 2 + 2)?;
            let w1 = spec_a_win_indicator(t1.winner, false);
            let w2 = spec_a_win_indicator(t2.winner, true);
            Ok(0.5 * (w1 + w2) * 100.0)
        })
        .collect();
    let pair_wrs = results?;
    Ok(pair_wrs.iter().sum::<f64>() / pair_wrs.len().max(1) as f64)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn validate_weights_crn(
    data: &GameData,
    candidate: &UtilityWeights,
    legacy: &UtilityWeights,
    tier: GearTierPreset,
    profile: CombatProfile,
    max_turns: u16,
    even_battles: usize,
    seed: u64,
) -> Result<(PairedMetricDelta, f64, f64, f64, f64, f64, f64), DatasetError> {
    let pairs = even_battles / 2;
    let comps = [
        TeamCompPreset::FlexLingxu,
        TeamCompPreset::FlexTianjian,
        TeamCompPreset::FlexXuanlei,
        TeamCompPreset::FlexJishi,
    ];
    let strat_cand = StrategyConfig::from_profile(profile).with_weights(candidate.clone());
    let strat_base = StrategyConfig::from_profile(profile).with_weights(legacy.clone());

    let pair_obs: Result<Vec<(SingleBattleTelemetry, SingleBattleTelemetry, SingleBattleTelemetry, SingleBattleTelemetry)>, DatasetError> = (0..pairs)
        .into_par_iter()
        .map(|p| {
            let comp = comps[p % comps.len()];
            let s = seed ^ ((p as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9));
            let ctrl1 = run_strategy_duel(data, tier, comp, &strat_base, &strat_base, max_turns, s, p as u64 * 4 + 1)?;
            let ctrl2 = run_strategy_duel(data, tier, comp, &strat_base, &strat_base, max_turns, s, p as u64 * 4 + 2)?;
            let cand1 = run_strategy_duel(data, tier, comp, &strat_cand, &strat_base, max_turns, s, p as u64 * 4 + 3)?;
            let cand2 = run_strategy_duel(data, tier, comp, &strat_base, &strat_cand, max_turns, s, p as u64 * 4 + 4)?;
            Ok((ctrl1, ctrl2, cand1, cand2))
        })
        .collect();
    let pair_obs = pair_obs?;

    let mut wr_b = Vec::with_capacity(even_battles);
    let mut wr_c = Vec::with_capacity(even_battles);
    let mut base_sum = 0.0f64;
    let mut cal_sum = 0.0f64;
    let mut base_art = 0.0f64;
    let mut cal_art = 0.0f64;
    let mut base_waste = 0.0f64;
    let mut cal_waste = 0.0f64;

    for (ctrl1, ctrl2, cand1, cand2) in &pair_obs {
        wr_b.push(spec_a_win_indicator(ctrl1.winner, false) * 100.0);
        wr_b.push(spec_a_win_indicator(ctrl2.winner, true) * 100.0);
        wr_c.push(spec_a_win_indicator(cand1.winner, false) * 100.0);
        wr_c.push(spec_a_win_indicator(cand2.winner, true) * 100.0);

        // Compare calibrated side vs legacy opponent in the same battles
        cal_sum += cand1.team_a.pets_summoned_in_battle as f64 + cand2.team_b.pets_summoned_in_battle as f64;
        base_sum += cand1.team_b.pets_summoned_in_battle as f64 + cand2.team_a.pets_summoned_in_battle as f64;
        cal_art += cand1.team_a.artifacts_cast as f64 + cand2.team_b.artifacts_cast as f64;
        base_art += cand1.team_b.artifacts_cast as f64 + cand2.team_a.artifacts_cast as f64;
        cal_waste += cand1.team_a.medicine_resistance_triggers as f64 + cand2.team_b.medicine_resistance_triggers as f64;
        base_waste += cand1.team_b.medicine_resistance_triggers as f64 + cand2.team_a.medicine_resistance_triggers as f64;
    }

    let wr_b_cl = collapse_mirror_pairs(&wr_b);
    let wr_c_cl = collapse_mirror_pairs(&wr_c);
    let delta = paired_delta_stats(
        "calibrated_vs_legacy_winrate_pct",
        &wr_b_cl,
        &wr_c_cl,
        seed ^ 0xCA1B,
    );
    let denom = even_battles.max(1) as f64;
    Ok((
        delta,
        base_sum / denom,
        cal_sum / denom,
        base_art / denom,
        cal_art / denom,
        base_waste / denom,
        cal_waste / denom,
    ))
}

#[allow(clippy::too_many_arguments)]
fn run_strategy_duel(
    data: &GameData,
    tier: GearTierPreset,
    comp: TeamCompPreset,
    strat_a: &StrategyConfig,
    strat_b: &StrategyConfig,
    max_turns: u16,
    seed: u64,
    battle_id: u64,
) -> Result<SingleBattleTelemetry, DatasetError> {
    let specs = comp.build_team_specs(tier);
    let mut units = Vec::with_capacity(10);
    for (slot, spec) in specs.iter().enumerate() {
        let s_a = seed
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add(slot as u64 * 97 + 1);
        let built = build_hero_loadout(data, BattleSide::TeamA, slot as u8, spec, s_a)
            .map_err(|e| DatasetError::InvalidShard(format!("build TeamA failed: {e}")))?;
        units.push(built.unit_init);
    }
    for (slot, spec) in specs.iter().enumerate() {
        let s_b = seed
            .wrapping_mul(0xBF58_476D_1CE4_E5B9)
            .wrapping_add(slot as u64 * 131 + 501);
        let built = build_hero_loadout(data, BattleSide::TeamB, slot as u8, spec, s_b)
            .map_err(|e| DatasetError::InvalidShard(format!("build TeamB failed: {e}")))?;
        units.push(built.unit_init);
    }

    let mut init = BattleInitState::new(
        battle_id,
        BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M08".into(),
        },
        seed,
        units,
    );
    init.max_turns = max_turns.max(1);
    let mut engine = BattleEngine::new(init, data)
        .map_err(|e| DatasetError::InvalidShard(format!("init duel engine failed: {e}")))?;

    let mut acc = TelemetryAccumulator::new();
    let mut scratch = Vec::with_capacity(64);
    let mut turns = 0u16;
    let mut winner = None;

    for _ in 0..max_turns.max(1) {
        if engine.is_finished() {
            break;
        }
        let plan_a = TeamDecisionPlanner::decide_team_turn_with_strategy(
            &engine,
            data,
            BattleSide::TeamA,
            strat_a,
        );
        let plan_b = TeamDecisionPlanner::decide_team_turn_with_strategy(
            &engine,
            data,
            BattleSide::TeamB,
            strat_b,
        );
        for (u, act) in plan_a.decisions {
            let _ = engine.submit_command(u, act.command);
        }
        for (u, act) in plan_b.decisions {
            let _ = engine.submit_command(u, act.command);
        }
        let summary = engine
            .resolve_turn_headless(data, &mut scratch)
            .map_err(|e| DatasetError::InvalidShard(format!("resolve duel turn failed: {e}")))?;
        turns = summary.turn;
        acc.observe_events(data, summary.turn, &scratch, Some(&engine));
        if summary.finished {
            winner = summary.winner;
            break;
        }
    }

    let decided_by_cap = winner.is_none() && turns >= max_turns;
    if winner.is_none() {
        winner = tiebreak_hp(&engine);
    }
    Ok(acc.finalize(
        &engine,
        battle_id,
        seed,
        turns,
        winner,
        decided_by_cap,
        None,
    ))
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
