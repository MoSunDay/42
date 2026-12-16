//! Single-Turn Optimal-Solution Tactical Oracle (`analyzer.rs`).
//!
//! Accepts any live `BattleEngine` or serialized `BattleSnapshot` (Omniscient or Fog-of-War),
//! runs Neural-Guided SM-MCTS / IS-MCTS + Entity↔Skill Attention extraction, and produces:
//! - Current win probability `V(s)`
//! - Top-3 recommended 10-unit human+pet joint plans with `Q(s, a)`, `ΔV`, `π_MCTS`, and
//!   human-readable Chinese command-by-command tactical explanations
//! - Principal Variation (PV) multi-turn continuation & neural attention highlights

use std::collections::BTreeMap;

use game_core::battle::{
    has_status, is_any_sealed, opposite_side, BattleEngine, BattleInitState, BattleUnitInit,
    StatusEffect,
};
use game_core::{generate_pet, ArtifactInstance, ArtifactLoadout, DeterministicRng};
use game_data::{ClassId, GameData, Grade};
use serde::{Deserialize, Serialize};
use shared_proto::{BattleSide, BattleSnapshot, CombatStats, TurnCommand, UnitRef};

use crate::dataset::schema::{extract_partial_obs, FogOfWarTracker};
use crate::loadout::default_ten_slot_artifacts;
use crate::ml::encode_partial_obs;
use crate::search::{
    NeuralGuidanceContext, NeuralIsMctsConfig, NeuralIsMctsSolver, NeuralSmMctsConfig,
    NeuralSmMctsSolver, OpponentBeliefTracker, SmMctsActionStat,
};

/// Information visibility mode for Oracle analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OraclePerspective {
    /// Full-board ground truth analysis (for post-match replay coaching & balance QA).
    Omniscient,
    /// Strict Fog-of-War analysis via Bayesian belief sampling (`NeuralIsMctsSolver`, zero leakage).
    FogOfWar,
}

/// Request payload accepted by `POST /api/oracle/analyze-turn`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OracleTurnRequest {
    pub snapshot: BattleSnapshot,
    #[serde(default = "default_side")]
    pub side: BattleSide,
    #[serde(default = "default_perspective")]
    pub perspective: OraclePerspective,
    #[serde(default = "default_oracle_sims")]
    pub simulations: u32,
    #[serde(default = "default_oracle_seed")]
    pub seed: u64,
}

fn default_side() -> BattleSide {
    BattleSide::TeamA
}

fn default_perspective() -> OraclePerspective {
    OraclePerspective::Omniscient
}

fn default_oracle_sims() -> u32 {
    64
}

fn default_oracle_seed() -> u64 {
    2026_2601
}

/// Human-readable Chinese breakdown of one unit's command inside a 10-unit plan.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnitCommandExplanation {
    pub actor: UnitRef,
    pub actor_name: String,
    pub is_pet: bool,
    pub command: TurnCommand,
    pub action_label_zh: String,
    pub target_label_zh: String,
    pub tactical_role_zh: String,
}

/// One of the Top-3 recommended 10-unit joint solutions emitted by the Oracle.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OraclePlanOption {
    pub rank: usize,
    pub source_tag: String,
    pub tactical_theme_zh: String,
    pub expected_win_prob: f32,
    /// Win-probability difference vs Rank #1 in percentage points (`0.0` for Rank #1, `<= 0` for others).
    pub delta_vs_best_pct: f32,
    pub policy_prob: f32,
    pub visits: u32,
    pub unit_commands: Vec<UnitCommandExplanation>,
    pub summary_zh: String,
}

/// One step along the Principal Variation translated into Chinese.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PvLineZh {
    pub depth: u8,
    pub turn: u16,
    pub my_theme_zh: String,
    pub opp_theme_zh: String,
    pub expected_win_prob: f32,
    pub visits: u32,
}

/// Entity↔Skill neural cross-attention highlight showing which skill semantics drove the model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttentionHighlight {
    pub entity_slot: u8,
    pub entity_name: String,
    pub top_skills: Vec<(String, f32)>,
}

/// Complete single-turn "Current Optimal Solution" analysis report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OracleTurnAnalysis {
    pub battle_id: u64,
    pub turn: u16,
    pub side: BattleSide,
    pub perspective: OraclePerspective,
    pub simulations_completed: u32,
    pub elapsed_ms: f64,
    pub current_win_prob: f32,
    pub neural_value_prob: f32,
    pub top_plans: Vec<OraclePlanOption>,
    pub principal_variation: Vec<PvLineZh>,
    pub attention_highlights: Vec<AttentionHighlight>,
    pub risk_alerts_zh: Vec<String>,
    pub overall_commentary_zh: String,
}

impl OracleTurnAnalysis {
    pub fn render_markdown(&self) -> String {
        let side_zh = match self.side {
            BattleSide::TeamA => "我方 (TeamA)",
            BattleSide::TeamB => "敌方 (TeamB)",
        };
        let persp_zh = match self.perspective {
            OraclePerspective::Omniscient => "全知复盘视角",
            OraclePerspective::FogOfWar => "战争迷雾实战视角 (零偷看)",
        };
        let mut md = format!(
            "# 仙盟斩道 · 当下最优解战术分析（第 {} 回合）\n\n\
             - **分析阵营**: {} | **视角**: {} | **搜索模拟**: `{} sims` (`{:.1} ms`)\n\
             - **当前局势胜率 `V(s)`**: **`{:.1}%`**（神经网络直觉估值 `{:.1}%`）\n\
             - **教练总评**: {}\n\n",
            self.turn,
            side_zh,
            persp_zh,
            self.simulations_completed,
            self.elapsed_ms,
            self.current_win_prob * 100.0,
            self.neural_value_prob * 100.0,
            self.overall_commentary_zh,
        );

        if !self.risk_alerts_zh.is_empty() {
            md.push_str("## 局势风险预警\n\n");
            for a in &self.risk_alerts_zh {
                md.push_str(&format!("- {}\n", a));
            }
            md.push('\n');
        }

        md.push_str("## Top-3 推荐 10 单位人宠协同方案\n\n");
        for plan in &self.top_plans {
            md.push_str(&format!(
                "### 方案 #{}：{}（预期胜率 **`{:.1}%`** | `ΔV {:+.1}%` | `π={:.1}%` | `visits={}`）\n\n\
                 > {}\n\n\
                 | 单位 | 类型 | 行动指令 | 目标 | 战术作用 |\n\
                 | :--- | :---: | :--- | :--- | :--- |\n",
                plan.rank,
                plan.tactical_theme_zh,
                plan.expected_win_prob * 100.0,
                plan.delta_vs_best_pct,
                plan.policy_prob * 100.0,
                plan.visits,
                plan.summary_zh
            ));
            for uc in &plan.unit_commands {
                md.push_str(&format!(
                    "| {} (`slot {}`) | {} | {} | {} | {} |\n",
                    uc.actor_name,
                    uc.actor.slot,
                    if uc.is_pet { "召唤兽" } else { "人物" },
                    uc.action_label_zh,
                    uc.target_label_zh,
                    uc.tactical_role_zh
                ));
            }
            md.push('\n');
        }

        if !self.principal_variation.is_empty() {
            md.push_str("## 主变多回合推演路径（Principal Variation）\n\n");
            for pv in &self.principal_variation {
                md.push_str(&format!(
                    "- **第 {} 回合 (Depth {})**：我方【{}】 vs 敌方【{}】 → 预期胜率 **`{:.1}%`**（{} 次验证）\n",
                    pv.turn,
                    pv.depth,
                    pv.my_theme_zh,
                    pv.opp_theme_zh,
                    pv.expected_win_prob * 100.0,
                    pv.visits
                ));
            }
            md.push('\n');
        }

        if !self.attention_highlights.is_empty() {
            md.push_str("## 神经网络 Entity↔Skill 技能语义注意力归因\n\n");
            for ah in &self.attention_highlights {
                let tops: Vec<String> = ah
                    .top_skills
                    .iter()
                    .map(|(n, w)| format!("`{n}` ({:.1}%)", w * 100.0))
                    .collect();
                md.push_str(&format!(
                    "- **{} (`slot {}`)** 重点关注：{}\n",
                    ah.entity_name,
                    ah.entity_slot,
                    tops.join("、")
                ));
            }
            md.push('\n');
        }

        md
    }
}

/// Core Tactical Oracle orchestrating single-turn optimal-play solving & replay coaching.
pub struct TacticalOracle;

impl TacticalOracle {
    /// Analyze any live `BattleEngine` turn and return Top-3 10-unit solutions + Chinese explanations.
    pub fn analyze_engine_turn(
        engine: &BattleEngine,
        data: &GameData,
        guidance: &NeuralGuidanceContext,
        side: BattleSide,
        perspective: OraclePerspective,
        simulations: u32,
        seed: u64,
    ) -> OracleTurnAnalysis {
        let sims = simulations.max(16);

        // 1. Extract neural partial value & Entity↔Skill attention map (strictly zero-leakage)
        let mut fog = FogOfWarTracker::new(side);
        let obs = extract_partial_obs(engine, side, &mut fog);
        let tensors = encode_partial_obs(&obs);
        let (feat, cross_attn) = guidance.runtime.forward_partial_backbone_with_attention(
            &tensors.global_ctx,
            &tensors.entities,
            &tensors.bench_pets,
            &guidance.catalog_flat,
        );
        let neural_value_prob = (0.5 * (feat.value_partial + 1.0)).clamp(0.0, 1.0);
        let attention_highlights =
            extract_attention_highlights(engine, data, side, &guidance.catalog, &cross_attn);

        // 2. Run Neural-Guided SM-MCTS (Omniscient) or Neural IS-MCTS (Fog-of-War)
        let (root_val, sims_done, elapsed_us, raw_actions, pv_steps) = match perspective {
            OraclePerspective::Omniscient => {
                let mut cfg = if sims >= 256 {
                    NeuralSmMctsConfig::deep_oracle(seed)
                } else {
                    NeuralSmMctsConfig::light_realtime(seed)
                };
                cfg.max_iterations = sims;
                cfg.max_duration_ms = (sims as u64 * 6).clamp(160, 1800);
                let res = NeuralSmMctsSolver::search(engine, data, guidance, side, &cfg);
                (
                    res.root_value,
                    res.iterations_completed,
                    res.elapsed_us,
                    res.root_actions,
                    res.principal_variation,
                )
            }
            OraclePerspective::FogOfWar => {
                let mut belief = OpponentBeliefTracker::new(side);
                belief.init_from_public_board(engine);
                let mut is_cfg = NeuralIsMctsConfig::fast_fog(seed);
                is_cfg.num_worlds = 4;
                is_cfg.per_world_mcts.max_iterations = (sims / 4).max(12);
                is_cfg.per_world_mcts.max_duration_ms = (sims as u64 * 4).clamp(160, 1200);
                let res = NeuralIsMctsSolver::search(engine, data, guidance, side, &belief, &is_cfg);
                (
                    res.expected_value,
                    res.total_iterations,
                    res.elapsed_us,
                    res.aggregated_actions,
                    Vec::new(),
                )
            }
        };

        // 3. Rank Top-3 distinct 10-unit plans by Q-value & build rich Chinese explanations
        let mut sorted_stats: Vec<SmMctsActionStat> = raw_actions
            .into_iter()
            .filter(|a| a.visits > 0 && !a.candidate.commands.is_empty())
            .collect();
        sorted_stats.sort_by(|a, b| {
            b.q_value
                .total_cmp(&a.q_value)
                .then_with(|| b.visits.cmp(&a.visits))
        });

        let best_q = sorted_stats
            .first()
            .map(|a| a.q_value)
            .unwrap_or(root_val)
            .clamp(0.0, 1.0);

        let mut top_plans = Vec::with_capacity(3);
        for (idx, stat) in sorted_stats.into_iter().take(3).enumerate() {
            let q = stat.q_value.clamp(0.0, 1.0);
            let delta_pct = (q - best_q) * 100.0;
            let theme = classify_plan_theme_zh(&stat.candidate.source_tag, &stat.candidate.commands, engine, data, side);
            let unit_commands = explain_plan_commands(&stat.candidate.commands, engine, data);
            let summary_zh = summarize_plan_zh(&theme, &unit_commands, q, delta_pct, idx + 1);
            top_plans.push(OraclePlanOption {
                rank: idx + 1,
                source_tag: stat.candidate.source_tag,
                tactical_theme_zh: theme,
                expected_win_prob: q,
                delta_vs_best_pct: (delta_pct * 10.0).round() / 10.0,
                policy_prob: stat.policy_prob,
                visits: stat.visits,
                unit_commands,
                summary_zh,
            });
        }

        let principal_variation: Vec<PvLineZh> = pv_steps
            .into_iter()
            .map(|p| PvLineZh {
                depth: p.depth,
                turn: p.turn,
                my_theme_zh: source_tag_to_zh(&p.my_source_tag),
                opp_theme_zh: source_tag_to_zh(&p.opp_source_tag),
                expected_win_prob: p.expected_value.clamp(0.0, 1.0),
                visits: p.visits,
            })
            .collect();

        let risk_alerts_zh = detect_board_risk_alerts_zh(engine, side);
        let overall_commentary_zh = build_overall_commentary_zh(
            best_q,
            &top_plans,
            &risk_alerts_zh,
            &attention_highlights,
        );

        OracleTurnAnalysis {
            battle_id: engine.battle_id(),
            turn: engine.turn(),
            side,
            perspective,
            simulations_completed: sims_done,
            elapsed_ms: (elapsed_us as f64 / 1000.0 * 100.0).round() / 100.0,
            current_win_prob: best_q,
            neural_value_prob,
            top_plans,
            principal_variation,
            attention_highlights,
            risk_alerts_zh,
            overall_commentary_zh,
        }
    }

    /// Analyze a serialized `BattleSnapshot` directly (used by CLI `analyze-turn` & HTTP API).
    pub fn analyze_snapshot(
        snapshot: &BattleSnapshot,
        data: &GameData,
        guidance: &NeuralGuidanceContext,
        side: BattleSide,
        perspective: OraclePerspective,
        simulations: u32,
        seed: u64,
    ) -> Result<OracleTurnAnalysis, String> {
        let engine = reconstruct_engine_from_snapshot(snapshot, data, seed)?;
        Ok(Self::analyze_engine_turn(
            &engine,
            data,
            guidance,
            side,
            perspective,
            simulations,
            seed,
        ))
    }
}

/// Reconstruct a playable deterministic `BattleEngine` from any public `BattleSnapshot`.
pub fn reconstruct_engine_from_snapshot(
    snapshot: &BattleSnapshot,
    data: &GameData,
    seed: u64,
) -> Result<BattleEngine, String> {
    let mut rng = DeterministicRng::new(seed ^ snapshot.seed ^ 0x5A17_0001);
    let mut inits = Vec::with_capacity(snapshot.units.len());

    for u in &snapshot.units {
        let stats = infer_stats_from_snapshot(u);
        let mut init = if u.is_pet {
            let arch = infer_pet_archetype_from_name(&u.name, u.unit_ref.slot);
            let traits = data
                .pet(arch)
                .map(|p| p.traits.clone())
                .unwrap_or_default();
            BattleUnitInit::pet(u.unit_ref, u.name.clone(), u.asset_id.clone(), stats)
                .with_pet_meta(arch, traits)
        } else {
            let cid = u.class_id.unwrap_or(ClassId::Tianjian);
            let mut art_loadout = ArtifactLoadout::new();
            let art_ids = default_ten_slot_artifacts(cid);
            for (ai, aid) in art_ids.iter().enumerate() {
                if let Some(spec) = data.artifact(aid) {
                    let inst = ArtifactInstance {
                        item_id: (u.unit_ref.slot as u64 + 1) * 100 + ai as u64,
                        artifact_id: spec.id.clone(),
                        grade: Grade::Yi,
                        charges: 5,
                        max_charges: 5,
                        equipped_slot: Some(ai as u8),
                    };
                    let _ = art_loadout.equip(data, inst, ai);
                }
            }
            BattleUnitInit::hero(u.unit_ref, u.name.clone(), cid, u.asset_id.clone(), stats)
                .with_artifacts(art_loadout)
        };
        init.initial_hp = Some(if u.alive { u.hp.max(1) } else { 0 });
        init.initial_mp = Some(u.mp);
        init.initial_rage = u.rage;
        init.initial_shield = u.shield;
        init.initial_statuses = u
            .statuses
            .iter()
            .cloned()
            .map(StatusEffect::from_view)
            .collect();
        init.pet_roster = Vec::new();
        inits.push(init);
    }

    let mut b_init = BattleInitState::new(
        snapshot.battle_id,
        snapshot.context.clone(),
        snapshot.seed ^ seed,
        inits,
    );
    b_init.max_turns = snapshot.turn.saturating_add(30).max(40);
    let mut engine = BattleEngine::new(b_init, data).map_err(|e| format!("{e}"))?;

    // Hydrate exact snapshot runtime counters & default reserve bench pets for heroes
    let reserve_archs = [
        "pet_yunling",
        "pet_cangyuan_chi",
        "pet_jiuwei_fox",
        "pet_xuanjia_turtle",
        "pet_moyu_golem",
    ];
    for u in &snapshot.units {
        if let Some(live) = engine.unit_mut(u.unit_ref) {
            live.hp = u.hp;
            live.mp = u.mp;
            live.rage = u.rage;
            live.max_rage = u.max_rage.max(150);
            live.shield = u.shield;
            live.alive = u.alive;
            live.summons_used = u.summons_used;
            live.medicine_tracker.battle_used = u.medicines_used;
            live.medicine_tracker.turn_used = u.turn_medicines_taken;
            if !u.is_pet && u.summons_used < 5 {
                let mut roster = Vec::new();
                for ls in 0..3u8 {
                    let arch = reserve_archs[(u.unit_ref.slot as usize + ls as usize) % 5];
                    if let Ok(pet) = generate_pet(
                        data,
                        (u.unit_ref.slot as u64 + 1) * 1000 + ls as u64,
                        arch,
                        Grade::Yi,
                        &mut rng,
                    ) {
                        let mut entry = game_core::BattlePetEntry::new(ls, pet);
                        if ls == 0 {
                            entry.deployed_once = true;
                        }
                        roster.push(entry);
                    }
                }
                live.active_pet_loadout_slot = Some(0);
                live.pet_roster = roster;
            }
        }
    }

    Ok(engine)
}

fn infer_stats_from_snapshot(u: &shared_proto::BattleUnitSnapshot) -> CombatStats {
    let max_hp = u.max_hp.max(u.hp).max(1500);
    let max_mp = u.max_mp.max(u.mp).max(600);
    if u.is_pet {
        let arch = infer_pet_archetype_from_name(&u.name, u.unit_ref.slot);
        let (patk, matk, spd, pdef) = match arch {
            "pet_yunling" => (820, 720, 1180, 680),
            "pet_xuanjia_turtle" => (680, 560, 260, 1120),
            "pet_jiuwei_fox" => (760, 1380, 860, 700),
            "pet_cangyuan_chi" => (1460, 620, 780, 740),
            _ => (940, 620, 620, 1080),
        };
        CombatStats {
            hp: max_hp,
            mp: max_mp,
            patk,
            pdef,
            matk,
            mdef: pdef,
            spd,
            crit_pct: 16,
            heal_pct: 0,
            seal_hit_pct: 0,
            seal_resist_pct: 10,
        }
    } else {
        match u.class_id.unwrap_or(ClassId::Tianjian) {
            ClassId::Lingxu => CombatStats {
                hp: max_hp,
                mp: max_mp,
                patk: 900,
                pdef: 920,
                matk: 1180,
                mdef: 950,
                spd: 1120,
                crit_pct: 12,
                heal_pct: 0,
                seal_hit_pct: 32,
                seal_resist_pct: 24,
            },
            ClassId::Tianjian => CombatStats {
                hp: max_hp,
                mp: max_mp,
                patk: 1680,
                pdef: 960,
                matk: 760,
                mdef: 840,
                spd: 820,
                crit_pct: 24,
                heal_pct: 0,
                seal_hit_pct: 5,
                seal_resist_pct: 14,
            },
            ClassId::Xuanlei => CombatStats {
                hp: max_hp,
                mp: max_mp,
                patk: 780,
                pdef: 860,
                matk: 1640,
                mdef: 1020,
                spd: 680,
                crit_pct: 20,
                heal_pct: 0,
                seal_hit_pct: 8,
                seal_resist_pct: 18,
            },
            ClassId::Jishi => CombatStats {
                hp: max_hp,
                mp: max_mp,
                patk: 760,
                pdef: 1060,
                matk: 1120,
                mdef: 1080,
                spd: 760,
                crit_pct: 10,
                heal_pct: 28,
                seal_hit_pct: 5,
                seal_resist_pct: 22,
            },
        }
    }
}

fn infer_pet_archetype_from_name(name: &str, slot: u8) -> &'static str {
    if name.contains("云灵") || name.contains("yunling") {
        "pet_yunling"
    } else if name.contains("玄甲") || name.contains("龟") || name.contains("turtle") {
        "pet_xuanjia_turtle"
    } else if name.contains("九尾") || name.contains("狐") || name.contains("fox") {
        "pet_jiuwei_fox"
    } else if name.contains("苍渊") || name.contains("螭") || name.contains("chi") {
        "pet_cangyuan_chi"
    } else if name.contains("墨玉") || name.contains("傀儡") || name.contains("golem") {
        "pet_moyu_golem"
    } else {
        match slot % 5 {
            0 => "pet_yunling",
            1 => "pet_cangyuan_chi",
            2 => "pet_jiuwei_fox",
            3 => "pet_xuanjia_turtle",
            _ => "pet_moyu_golem",
        }
    }
}

// ============================================================================
// Chinese Tactical Explanation & Neural Attention Attribution Helpers
// ============================================================================

pub fn source_tag_to_zh(tag: &str) -> String {
    if tag.contains("pre_cleanse") {
        "配速预解封 + 同回合核心爆发".into()
    } else if tag.contains("rage_snipe") || tag.contains("suohun") {
        "锁魂铃极速控怒 + 打断敌方大法器".into()
    } else if tag.contains("turtle_revive") || tag.contains("revive") {
        "龟速/治疗精准拉人 + 护盾/净重伤防守尸".into()
    } else if tag.contains("kill") || tag.contains("focus") || tag.contains("burst") {
        "人宠双核集火点杀残血".into()
    } else if tag.contains("protect") || tag.contains("guard") || tag.contains("ward") {
        "肉盾保护/法器护盾稳阵保核".into()
    } else if tag.contains("stealth") || tag.contains("perception") {
        "九尾感知反隐狙杀隐身宠".into()
    } else if tag.contains("resummon") || tag.contains("summon") {
        "残局及时补召召唤兽稳固前排".into()
    } else if tag.contains("neural_direct_ar") {
        "神经网络直觉 10 单位协同阵型".into()
    } else if tag.contains("calibrated") || tag.contains("baseline") {
        "均衡攻防标准协作方案".into()
    } else if tag.contains("seal") || tag.contains("control") {
        "高速封印压制 + 节奏控制".into()
    } else {
        format!("综合协同方案 ({tag})")
    }
}

pub fn classify_plan_theme_zh(
    source_tag: &str,
    commands: &[(UnitRef, TurnCommand)],
    engine: &BattleEngine,
    data: &GameData,
    side: BattleSide,
) -> String {
    let mut has_precleanse = false;
    let mut has_rage_drain = false;
    let mut has_revive = false;
    let mut has_resummon = false;
    let mut has_major_artifact = false;
    let mut attack_targets: BTreeMap<u8, usize> = BTreeMap::new();

    for (actor, cmd) in commands {
        match cmd {
            TurnCommand::UseMedicine { medicine_id, target } => {
                if medicine_id.contains("cleanse") && target.side == side {
                    if let Some(tu) = engine.unit(*target) {
                        if is_any_sealed(&tu.statuses) {
                            has_precleanse = true;
                        }
                    }
                } else if medicine_id.contains("revive") {
                    has_revive = true;
                }
            }
            TurnCommand::UseArtifact { artifact_slot, .. } => {
                if let Some(u) = engine.unit(*actor) {
                    if let Some(inst) = u.artifacts.get(*artifact_slot as usize) {
                        if let Some(spec) = data.artifact(&inst.artifact_id) {
                            if spec.effect_key == "drain_rage" {
                                has_rage_drain = true;
                            } else if spec.rage_cost >= 80 {
                                has_major_artifact = true;
                            }
                        }
                    }
                }
            }
            TurnCommand::UseSkill { skill_id, target } => {
                if skill_id.contains("revive") {
                    has_revive = true;
                } else if skill_id.contains("cleanse") && target.side == side {
                    has_precleanse = true;
                } else if target.side != side {
                    *attack_targets.entry(target.slot).or_default() += 1;
                }
            }
            TurnCommand::BasicAttack { target } if target.side != side => {
                *attack_targets.entry(target.slot).or_default() += 1;
            }
            TurnCommand::SummonPet { .. } => {
                has_resummon = true;
            }
            _ => {}
        }
    }

    let max_focus = attack_targets.values().copied().max().unwrap_or(0);
    if has_precleanse && max_focus >= 2 {
        "配速预解封 + 集火点杀联动".into()
    } else if has_rage_drain {
        "锁魂铃控怒断大法器 + 压制节奏".into()
    } else if has_revive && has_major_artifact {
        "绝境拉人 + 核心大法器翻盘".into()
    } else if has_revive {
        "精准复活拉人（注意拉起自带 3 回合重伤医疗 -70%，优先护盾或净化再抬血）".into()
    } else if has_major_artifact {
        "核心高怒大法器爆发/群净节奏".into()
    } else if has_resummon {
        "补召前排召唤兽 + 续战稳局".into()
    } else if max_focus >= 3 {
        "人宠多核集火秒杀关键目标".into()
    } else {
        source_tag_to_zh(source_tag)
    }
}

pub fn explain_plan_commands(
    commands: &[(UnitRef, TurnCommand)],
    engine: &BattleEngine,
    data: &GameData,
) -> Vec<UnitCommandExplanation> {
    let mut out = Vec::with_capacity(commands.len());
    for (actor, cmd) in commands {
        let Some(u) = engine.unit(*actor) else {
            continue;
        };
        let (action_zh, target_zh, role_zh) = explain_single_command(u, cmd, engine, data);
        out.push(UnitCommandExplanation {
            actor: *actor,
            actor_name: u.name.clone(),
            is_pet: u.is_pet,
            command: cmd.clone(),
            action_label_zh: action_zh,
            target_label_zh: target_zh,
            tactical_role_zh: role_zh,
        });
    }
    out
}

pub fn explain_single_command(
    actor: &game_core::battle::BattleUnit,
    cmd: &TurnCommand,
    engine: &BattleEngine,
    data: &GameData,
) -> (String, String, String) {
    let unit_label = |uref: UnitRef| -> String {
        let prefix = if uref.side == actor.unit_ref.side {
            "己方"
        } else {
            "敌方"
        };
        if let Some(tu) = engine.unit(uref) {
            format!("{prefix}{}[{}]", tu.name, uref.slot)
        } else {
            format!("{prefix}单位[{}]", uref.slot)
        }
    };

    match cmd {
        TurnCommand::BasicAttack { target } => (
            "普通攻击".into(),
            unit_label(*target),
            "零耗蓝补刀/触发连击".into(),
        ),
        TurnCommand::Defend => ("防御".into(), "自身".into(), "减伤 50% 抗点杀/保命".into()),
        TurnCommand::Retreat => ("撤退".into(), "自身".into(), "脱离战斗".into()),
        TurnCommand::CapturePet { target, .. } => ("捕捉灵兽".into(), unit_label(*target), "尝试收服秘境野生召唤兽".into()),
        TurnCommand::Protect { ally } => (
            "贴身保护".into(),
            unit_label(*ally),
            "为脆皮核心分摊物理爆发伤害".into(),
        ),
        TurnCommand::SummonPet { loadout_slot } => {
            let pet_name = actor
                .pet_roster
                .iter()
                .find(|e| e.loadout_slot == *loadout_slot)
                .map(|e| e.pet.name.as_str())
                .unwrap_or("备战召唤兽");
            (
                format!("召唤 {pet_name}"),
                format!("出战位 {}", actor.unit_ref.slot + 5),
                "补充前排火力与功能宠协同".into(),
            )
        }
        TurnCommand::UseSkill { skill_id, target } => {
            let (sk_name, role) = if actor.is_pet {
                let ps = actor
                    .pet_archetype_id
                    .as_deref()
                    .and_then(|arch| data.pet_skills_for(arch).iter().find(|s| s.id == *skill_id));
                match ps {
                    Some(s) => (
                        s.name.clone(),
                        format!("召唤兽技能（倍率 {:.0}% / 速率 {:.2}x）", s.power_pct, s.speed_factor),
                    ),
                    None => (skill_id.clone(), "召唤兽主动技能".into()),
                }
            } else {
                match data.skill(skill_id) {
                    Some(s) => {
                        let role = match s.kind {
                            game_data::SkillKind::Seal => "高速封印压制关键敌将",
                            game_data::SkillKind::Heal => "团队/单体稳血续航",
                            game_data::SkillKind::Revive => "复活倒地核心防滚雪球",
                            game_data::SkillKind::Cleanse => "净化解封解锁核心出手",
                            game_data::SkillKind::PhysicalAttack => "物理爆发点杀/破甲",
                            game_data::SkillKind::MagicAttack => "法系群攻压血线/点破",
                            _ => "战术增益/控场铺垫",
                        };
                        (s.name.clone(), role.into())
                    }
                    None => (skill_id.clone(), "职业主动技能".into()),
                }
            };
            (sk_name, unit_label(*target), role)
        }
        TurnCommand::UseArtifact {
            artifact_slot,
            target,
        } => {
            let art_spec = actor
                .artifacts
                .get(*artifact_slot as usize)
                .and_then(|inst| data.artifact(&inst.artifact_id));
            match art_spec {
                Some(spec) => {
                    let role = match spec.effect_key.as_str() {
                        "drain_rage" => "极速抽怒，打断敌方高怒大法器",
                        "mass_revive_sacrifice" => "绝境全队复活翻盘大特技",
                        "cleanse_all_and_heal_pct" | "cleanse_all" => "全队解封净控 + 稳血",
                        "magic_dmg_reduce" => "全队法系减伤罗汉护盾",
                        "phys_dmg_reduce_and_shield" => "全队物理减伤护盾稳阵",
                        _ => "消耗怒气释放战术法器",
                    };
                    (
                        format!("法器·{} (怒气{})", spec.name, spec.rage_cost),
                        unit_label(*target),
                        role.into(),
                    )
                }
                None => (
                    format!("法器槽#{artifact_slot}"),
                    unit_label(*target),
                    "释放战术法器".into(),
                ),
            }
        }
        TurnCommand::UseMedicine {
            medicine_id,
            target,
        } => {
            let med_name = data
                .medicine(medicine_id)
                .map(|m| m.name.as_str())
                .unwrap_or(medicine_id.as_str());
            let role = if medicine_id.contains("cleanse") {
                "配速喂药解封，解锁同回合爆发"
            } else if medicine_id.contains("revive") {
                "龟速/精准复活拉起倒地主力（拉起自带 3 回合重伤，医疗 -70%）"
            } else {
                "紧急抬血/补蓝稳住血线"
            };
            (format!("药品·{med_name}"), unit_label(*target), role.into())
        }
    }
}

fn summarize_plan_zh(
    theme: &str,
    cmds: &[UnitCommandExplanation],
    q: f32,
    delta_pct: f32,
    rank: usize,
) -> String {
    let key_moves: Vec<String> = cmds
        .iter()
        .filter(|c| !matches!(c.command, TurnCommand::Defend | TurnCommand::BasicAttack { .. }))
        .take(3)
        .map(|c| format!("{}→{}({})", c.actor_name, c.target_label_zh, c.action_label_zh))
        .collect();
    let moves_str = if key_moves.is_empty() {
        "全员以稳健普攻/防御控节奏".to_string()
    } else {
        key_moves.join("；")
    };
    if rank == 1 {
        format!(
            "【当下最优解】核心思路为「{theme}」，预期胜率 {:.1}%。关键配合：{moves_str}。",
            q * 100.0
        )
    } else {
        format!(
            "备选方案「{theme}」，预期胜率 {:.1}%（较最优解 ΔV {:+.1}%）。关键配合：{moves_str}。",
            q * 100.0,
            delta_pct
        )
    }
}

fn extract_attention_highlights(
    engine: &BattleEngine,
    data: &GameData,
    side: BattleSide,
    catalog: &crate::ml::SemanticCatalog,
    cross_attn: &[f32],
) -> Vec<AttentionHighlight> {
    let cat_len = catalog.len();
    if cat_len == 0 || cross_attn.len() < 10 * cat_len {
        return Vec::new();
    }
    let mut out = Vec::new();
    for slot in 0..10u8 {
        let Some(u) = engine.unit(UnitRef { side, slot }) else {
            continue;
        };
        if !u.alive {
            continue;
        }
        let row = &cross_attn[(slot as usize) * cat_len..(slot as usize + 1) * cat_len];
        let mut pairs: Vec<(usize, f32)> = row.iter().copied().enumerate().collect();
        pairs.sort_by(|a, b| b.1.total_cmp(&a.1));
        let top_skills: Vec<(String, f32)> = pairs
            .into_iter()
            .take(3)
            .filter_map(|(ci, w)| {
                let tid = &catalog.entries.get(ci)?.token_id;
                Some((catalog_token_to_zh(tid, data), (w * 1000.0).round() / 1000.0))
            })
            .collect();
        out.push(AttentionHighlight {
            entity_slot: slot,
            entity_name: u.name.clone(),
            top_skills,
        });
        if out.len() >= 4 {
            break;
        }
    }
    out
}

fn catalog_token_to_zh(token_id: &str, data: &GameData) -> String {
    if token_id == "core:basic_attack" {
        "普通攻击".into()
    } else if token_id == "core:defend" {
        "防御".into()
    } else if token_id == "core:protect" {
        "保护".into()
    } else if let Some(s) = token_id.strip_prefix("core:summon_slot_") {
        format!("补召宠位#{s}")
    } else if let Some(sid) = token_id.strip_prefix("skill:") {
        data.skill(sid)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| sid.to_string())
    } else if let Some(pid) = token_id.strip_prefix("pet_skill:") {
        for arch in &data.pets.archetypes {
            if let Some(ps) = arch.active_skills.iter().find(|s| s.id == pid) {
                return ps.name.clone();
            }
        }
        pid.to_string()
    } else if let Some(aid) = token_id.strip_prefix("artifact:") {
        data.artifact(aid)
            .map(|a| format!("法器·{}", a.name))
            .unwrap_or_else(|| aid.to_string())
    } else if let Some(mid) = token_id.strip_prefix("medicine:") {
        data.medicine(mid)
            .map(|m| format!("药品·{}", m.name))
            .unwrap_or_else(|| mid.to_string())
    } else {
        token_id.to_string()
    }
}

pub fn detect_board_risk_alerts_zh(engine: &BattleEngine, side: BattleSide) -> Vec<String> {
    let opp = opposite_side(side);
    let mut alerts = Vec::new();
    for slot in 0..10u8 {
        if let Some(u) = engine.unit(UnitRef { side, slot }) {
            if u.alive && !u.is_pet && is_any_sealed(&u.statuses) {
                alerts.push(format!(
                    "己方核心 {}[{}] 当前被封印，建议优先配速喂净心丹或法器群净解锁出手。",
                    u.name, slot
                ));
            }
            if u.alive && u.medicine_tracker.turn_used >= 2 {
                alerts.push(format!(
                    "己方 {}[{}] 本回合已用药 {} 次，继续喂非复活药将触发高额药抗衰减。",
                    u.name, slot, u.medicine_tracker.turn_used
                ));
            }
            if !u.alive && !u.is_pet {
                alerts.push(format!(
                    "己方主力 {}[{}] 已倒地，需防敌方高速守尸，建议龟速宠或治疗配合稳血拉起。",
                    u.name, slot
                ));
            }
        }
        if let Some(eu) = engine.unit(UnitRef { side: opp, slot }) {
            if eu.alive && !eu.is_pet && eu.rage >= 100 {
                alerts.push(format!(
                    "敌方 {}[{}] 怒气高达 {}，随时可能释放大法器（归墟/罗汉/玉清），建议锁魂铃控怒或集火压制。",
                    eu.name, slot, eu.rage
                ));
            }
            if eu.alive && eu.is_pet && has_status(&eu.statuses, "stealth") {
                alerts.push(format!(
                    "敌方召唤兽 {}[{}] 处于隐身状态，普通单位无法选中，需依赖九尾狐【感知】反隐清理。",
                    eu.name, slot
                ));
            }
        }
    }
    alerts.truncate(5);
    alerts
}

fn build_overall_commentary_zh(
    best_q: f32,
    plans: &[OraclePlanOption],
    alerts: &[String],
    attn: &[AttentionHighlight],
) -> String {
    let posture = if best_q >= 0.65 {
        "我方占据明显优势，应稳扎稳打锁定胜局"
    } else if best_q >= 0.52 {
        "局势略占上风，关键在于人宠节奏衔接与防翻盘"
    } else if best_q >= 0.42 {
        "双方势均力敌，本回合决策将直接左右胜负拐点"
    } else {
        "我方处于劣势，需寻找高收益控怒/拉人/爆发翻盘线"
    };
    let gap_note = if plans.len() >= 2 {
        let gap = (plans[0].expected_win_prob - plans[1].expected_win_prob) * 100.0;
        if gap >= 4.0 {
            format!(
                "首选「{}」明显领先次选「{}」(+{:.1}% 胜率)，属于强必选战术解。",
                plans[0].tactical_theme_zh, plans[1].tactical_theme_zh, gap
            )
        } else {
            format!(
                "首选「{}」与次选「{}」差距较小 (+{:.1}%)，可视对手习惯灵活博弈。",
                plans[0].tactical_theme_zh, plans[1].tactical_theme_zh, gap
            )
        }
    } else {
        "已锁定唯一最优合法行动线。".into()
    };
    let alert_note = if let Some(first) = alerts.first() {
        format!(" 重点提醒：{first}")
    } else {
        String::new()
    };
    let attn_note = if let Some(first) = attn.first() {
        if let Some((sk, _)) = first.top_skills.first() {
            format!(" 模型注意力最高权重指向 {} 的「{}」。", first.entity_name, sk)
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    format!("{posture}。{gap_note}{alert_note}{attn_note}")
}
