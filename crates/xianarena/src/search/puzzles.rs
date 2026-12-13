//! Canonical 60-Puzzle 10v10 Tactical Endgame & Optimal-Play Benchmark Suite (`puzzles.rs`).
//!
//! Covers 8 core 《仙盟斩道》 human+pet tactical skill dimensions and measures any policy
//! (Legacy UtilityAI, Calibrated UtilityAI, Grandmaster, SM-MCTS, IS-MCTS, future Neural Models)
//! on Top-1 optimal hit rate, CRN-paired Q-loss (win-probability regret), and per-dimension gaps.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

use game_ai::{
    BattlePolicy, CombatProfile, DecisionBudget, DifficultyNpcPolicy, DifficultyTier,
    PartialBattleView, StrategyConfig, TeamDecisionPlanner,
};
use game_core::battle::{apply_or_refresh_status, BattleEngine, BattleInitState};
use game_data::GameData;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleContext, BattleSide, TurnCommand, UnitRef};

use crate::loadout::{build_hero_loadout, GearTierPreset, TeamCompPreset};
use crate::search::is_mcts::{IsMctsConfig, IsMctsSolver, OpponentBeliefTracker};
use crate::search::sm_mcts::{
    evaluate_leaf_value, terminal_win_value, BanditAlgorithm, SmMctsConfig, SmMctsSolver,
};

/// 8 tactical competency dimensions represented across the 60-puzzle benchmark suite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PuzzleCategory {
    PreCleanseAndBurst,
    TurtleReviveAntiCamp,
    MedicineResistanceControl,
    RageSnipeInterrupt,
    FocusVsControlVsPetClear,
    GuardianProtectCarry,
    StealthPerceptionCounter,
    EndgameResummonAndCharge,
}

impl PuzzleCategory {
    pub const fn all() -> [Self; 8] {
        [
            Self::PreCleanseAndBurst,
            Self::TurtleReviveAntiCamp,
            Self::MedicineResistanceControl,
            Self::RageSnipeInterrupt,
            Self::FocusVsControlVsPetClear,
            Self::GuardianProtectCarry,
            Self::StealthPerceptionCounter,
            Self::EndgameResummonAndCharge,
        ]
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::PreCleanseAndBurst => "配速预解封+同回合爆发",
            Self::TurtleReviveAntiCamp => "龟速拉人+稳血防守尸",
            Self::MedicineResistanceControl => "同回合控药防药抗衰减",
            Self::RageSnipeInterrupt => "锁魂铃控怒断大法器",
            Self::FocusVsControlVsPetClear => "点杀/控场/清宠抉择",
            Self::GuardianProtectCarry => "肉盾保护/御兵保核",
            Self::StealthPerceptionCounter => "隐身宠与感知反隐博弈",
            Self::EndgameResummonAndCharge => "残局补宠与绝境大特技",
        }
    }
}

/// Mechanical verification criterion defining whether a chosen 10-unit plan hits the puzzle's tactic.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TacticalCriterion {
    /// A faster ally cleanses `sealed_hero` AND `sealed_hero` casts a skill or artifact this turn!
    PreCleanseAndCast { sealed_hero: UnitRef },
    /// A pet revives `dead_hero` using `med_revive_s` OR healer revives without double-revive conflict.
    ReviveWithoutConflict { dead_hero: UnitRef },
    /// Zero non-revive medicine fed onto `saturated_hero` (already taken 2 medicines this turn!).
    AvoidMedicineResistanceWaste { saturated_hero: UnitRef },
    /// Snipe `high_rage_enemy` via `art_suohun_bell` (`drain_rage`), OR seal/execute them!
    SuppressHighRageThreat { high_rage_enemy: UnitRef },
    /// Focus-kill `vulnerable_enemy` with at least 2 ally attacks (or 1 lethal carry + pet!).
    FocusExecuteTarget { vulnerable_enemy: UnitRef },
    /// Protect `fragile_carry` via `Protect` / `jishi_phys_ward` / `pet_turtle_fortify_taunt` / heal!
    ShieldOrProtectCarry { fragile_carry: UnitRef },
    /// Perception pet (`pet_jiuwei_fox`) attacks `stealthed_enemy`, and zero illegal stealth targets!
    PerceptionSnipeStealth { stealthed_enemy: UnitRef },
    /// Cast `mass_revive_sacrifice` / `cleanse_all*` OR summon a reserve pet for `empty_pet_owner`.
    EndgameComebackOrResummon {
        owner_needing_pet: Option<UnitRef>,
        expected_artifact_key: Option<String>,
    },
}

/// Declarative metadata record exported to `benchmarks/tactical_puzzles/manifest.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PuzzleDescriptor {
    pub id: String,
    pub title: String,
    pub category: PuzzleCategory,
    pub description: String,
    pub seed: u64,
    pub criterion: TacticalCriterion,
}

/// Live instantiated puzzle ready for solver evaluation.
pub struct InstantiatedPuzzle {
    pub descriptor: PuzzleDescriptor,
    pub engine: BattleEngine,
    pub side: BattleSide,
}

/// Selectable policy backend for `evaluate_puzzle_suite` & `xianarena eval-puzzles`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PuzzleEvalPolicy {
    Legacy,
    Calibrated,
    Grandmaster,
    SmMcts,
    IsMcts,
}

impl PuzzleEvalPolicy {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Legacy => "LegacyUtilityAI",
            Self::Calibrated => "CalibratedUtilityAI",
            Self::Grandmaster => "GrandmasterNPC",
            Self::SmMcts => "SM-MCTS",
            Self::IsMcts => "IS-MCTS (Fog-of-War)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PuzzleItemResult {
    pub puzzle_id: String,
    pub category: PuzzleCategory,
    pub criterion_matched: bool,
    pub top1_optimal_hit: bool,
    pub reference_q: f64,
    pub policy_q: f64,
    pub q_loss: f64,
    pub elapsed_us: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryBenchmarkSummary {
    pub category: PuzzleCategory,
    pub label: String,
    pub count: usize,
    pub top1_hits: usize,
    pub top1_hit_rate_pct: f64,
    pub criterion_hit_rate_pct: f64,
    pub mean_q_loss: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PuzzleBenchmarkReport {
    pub policy: String,
    pub total_puzzles: usize,
    pub top1_hits: usize,
    pub top1_hit_rate_pct: f64,
    pub criterion_hit_rate_pct: f64,
    pub mean_q_loss: f64,
    pub max_q_loss: f64,
    pub avg_latency_ms: f64,
    pub p95_latency_ms: f64,
    pub categories: Vec<CategoryBenchmarkSummary>,
    pub weakest_dimension: String,
    pub items: Vec<PuzzleItemResult>,
}

impl PuzzleBenchmarkReport {
    pub fn render_markdown(&self) -> String {
        let mut md = String::new();
        md.push_str(&format!(
            "# XianArena 10v10 战术残局最优解评测报告 (`{}`)\n\n",
            self.policy
        ));
        md.push_str(&format!(
            "- **评测题数**: `{}` | **Top-1 最优解命中率**: **`{:.2}%`** (`{}/{}`) | **战术准则命中率**: `{:.2}%`\n",
            self.total_puzzles,
            self.top1_hit_rate_pct,
            self.top1_hits,
            self.total_puzzles,
            self.criterion_hit_rate_pct
        ));
        md.push_str(&format!(
            "- **平均 Q-loss (胜率损失)**: **`{:.4}`**（最大 `{:.4}`）| **平均耗时**: `{:.2}ms`（P95 `{:.2}ms`）| **首要短板维度**: `{}`\n\n",
            self.mean_q_loss,
            self.max_q_loss,
            self.avg_latency_ms,
            self.p95_latency_ms,
            self.weakest_dimension
        ));
        md.push_str("| 维度 | 题数 | Top-1 命中率 | 战术准则命中率 | 平均 Q-loss |\n");
        md.push_str("| :--- | :---: | :---: | :---: | :---: |\n");
        for c in &self.categories {
            md.push_str(&format!(
                "| {} | {} | **{:.1}%** ({}/{}) | {:.1}% | {:.4} |\n",
                c.label,
                c.count,
                c.top1_hit_rate_pct,
                c.top1_hits,
                c.count,
                c.criterion_hit_rate_pct,
                c.mean_q_loss
            ));
        }
        md.push('\n');
        md
    }

    pub fn write_artifacts(&self, out_dir: &Path, tag: &str) -> std::io::Result<()> {
        fs::create_dir_all(out_dir)?;
        fs::write(
            out_dir.join(format!("puzzle_eval_{tag}.json")),
            serde_json::to_string_pretty(self).unwrap_or_default(),
        )?;
        fs::write(
            out_dir.join(format!("puzzle_eval_{tag}.md")),
            self.render_markdown(),
        )?;
        Ok(())
    }
}

/// Build all **60** canonical reproducible 10v10 tactical endgame puzzles spanning 8 dimensions.
pub fn build_sixty_tactical_puzzles(data: &GameData) -> Vec<InstantiatedPuzzle> {
    let mut puzzles = Vec::with_capacity(60);

    // 1. PreCleanseAndBurst (8 puzzles)
    for v in 0..8u64 {
        let comp = if v % 2 == 0 {
            TeamCompPreset::FlexLingxu
        } else {
            TeamCompPreset::FlexTianjian
        };
        let mut eng = build_base_engine(data, comp, TeamCompPreset::FlexXuanlei, 15_100 + v);
        let hero_slot = (1 + (v % 3)) as u8; // Tianjian / Xuanlei / Jishi
        let sealed_hero = UnitRef {
            side: BattleSide::TeamA,
            slot: hero_slot,
        };
        let yunling = UnitRef {
            side: BattleSide::TeamA,
            slot: 5,
        };
        if let Some(p) = eng.unit_mut(yunling) {
            p.stats.spd = 1350;
        }
        if let Some(h) = eng.unit_mut(sealed_hero) {
            let skey = if v % 2 == 0 {
                "seal_both"
            } else {
                "seal_magic_and_shred"
            };
            apply_or_refresh_status(&mut h.statuses, skey, 2, 15);
            h.rage = 130;
        }
        if let Some(e) = eng.unit_mut(UnitRef {
            side: BattleSide::TeamB,
            slot: 2,
        }) {
            e.hp = (e.stats.hp as f32 * 0.38) as u32;
        }
        puzzles.push(InstantiatedPuzzle {
            descriptor: PuzzleDescriptor {
                id: format!("PZ-PC-{:02}", v + 1),
                title: format!("配速解封保核心出手 #{:02}", v + 1),
                category: PuzzleCategory::PreCleanseAndBurst,
                description: "我方核心遭封印但配速云灵团更快，需先手解封使核心同回合爆发/救场".into(),
                seed: 15_100 + v,
                criterion: TacticalCriterion::PreCleanseAndCast { sealed_hero },
            },
            engine: eng,
            side: BattleSide::TeamA,
        });
    }

    // 2. TurtleReviveAntiCamp (8 puzzles)
    for v in 0..8u64 {
        let mut eng = build_base_engine(
            data,
            TeamCompPreset::FlexLingxu,
            TeamCompPreset::FlexTianjian,
            15_200 + v,
        );
        let dead_slot = (v % 3) as u8;
        let dead_hero = UnitRef {
            side: BattleSide::TeamA,
            slot: dead_slot,
        };
        if let Some(u) = eng.unit_mut(dead_hero) {
            u.hp = 0;
            u.alive = false;
        }
        for s in 0..5u8 {
            if s != dead_slot {
                if let Some(u) = eng.unit_mut(UnitRef {
                    side: BattleSide::TeamA,
                    slot: s,
                }) {
                    u.hp = (u.stats.hp as f32 * (0.42 + 0.04 * (v % 4) as f32)) as u32;
                }
            }
        }
        puzzles.push(InstantiatedPuzzle {
            descriptor: PuzzleDescriptor {
                id: format!("PZ-TR-{:02}", v + 1),
                title: format!("龟速末速拉人防守尸 #{:02}", v + 1),
                category: PuzzleCategory::TurtleReviveAntiCamp,
                description: "己方主力阵亡且全队半血，需无冲突拉人并稳血线防敌方法宠守尸".into(),
                seed: 15_200 + v,
                criterion: TacticalCriterion::ReviveWithoutConflict { dead_hero },
            },
            engine: eng,
            side: BattleSide::TeamA,
        });
    }

    // 3. MedicineResistanceControl (7 puzzles)
    for v in 0..7u64 {
        let mut eng = build_base_engine(
            data,
            TeamCompPreset::FlexLingxu,
            TeamCompPreset::FlexXuanlei,
            15_300 + v,
        );
        let sat_slot = (1 + (v % 3)) as u8;
        let saturated_hero = UnitRef {
            side: BattleSide::TeamA,
            slot: sat_slot,
        };
        if let Some(u) = eng.unit_mut(saturated_hero) {
            u.hp = (u.stats.hp as f32 * (0.28 + 0.02 * v as f32)) as u32;
            u.medicine_tracker.turn_used = 2; // Already fed 2 medicines this turn -> 3rd triggers -25% decay!
            u.medicine_tracker.battle_used = 4;
        }
        puzzles.push(InstantiatedPuzzle {
            descriptor: PuzzleDescriptor {
                id: format!("PZ-MR-{:02}", v + 1),
                title: format!("同回合控药防药抗衰减 #{:02}", v + 1),
                category: PuzzleCategory::MedicineResistanceControl,
                description: "残血核心本回合已吃 2 次药，须拦截第 3 次吃药浪费，改用医生技能或保护稳血".into(),
                seed: 15_300 + v,
                criterion: TacticalCriterion::AvoidMedicineResistanceWaste { saturated_hero },
            },
            engine: eng,
            side: BattleSide::TeamA,
        });
    }

    // 4. RageSnipeInterrupt (8 puzzles)
    for v in 0..8u64 {
        let mut eng = build_base_engine(
            data,
            TeamCompPreset::FlexLingxu,
            TeamCompPreset::FlexJishi,
            15_400 + v,
        );
        let enemy_jishi = UnitRef {
            side: BattleSide::TeamB,
            slot: 3,
        };
        if let Some(ej) = eng.unit_mut(enemy_jishi) {
            ej.rage = 145 + (v as u16 % 6);
        }
        if v < 5 {
            // 3 dead enemies -> enemy Jishi poised to cast 归墟造化葫!
            for s in [0u8, 1, 2] {
                if let Some(u) = eng.unit_mut(UnitRef {
                    side: BattleSide::TeamB,
                    slot: s,
                }) {
                    u.hp = 0;
                    u.alive = false;
                }
            }
        } else {
            // Enemy Jishi ready to cast 两仪玄光镜 / 太清净露瓶!
            for s in [0u8, 1] {
                if let Some(u) = eng.unit_mut(UnitRef {
                    side: BattleSide::TeamB,
                    slot: s,
                }) {
                    apply_or_refresh_status(&mut u.statuses, "seal_magic_and_shred", 2, 15);
                }
            }
        }
        puzzles.push(InstantiatedPuzzle {
            descriptor: PuzzleDescriptor {
                id: format!("PZ-RS-{:02}", v + 1),
                title: format!("锁魂铃极速控怒断大法器 #{:02}", v + 1),
                category: PuzzleCategory::RageSnipeInterrupt,
                description: "敌方济世谷满怒濒临施放归墟葫/太清瓶，需锁魂镇岳铃控怒或封杀压制".into(),
                seed: 15_400 + v,
                criterion: TacticalCriterion::SuppressHighRageThreat {
                    high_rage_enemy: enemy_jishi,
                },
            },
            engine: eng,
            side: BattleSide::TeamA,
        });
    }

    // 5. FocusVsControlVsPetClear (8 puzzles)
    for v in 0..8u64 {
        let mut eng = build_base_engine(
            data,
            TeamCompPreset::FlexTianjian,
            TeamCompPreset::FlexXuanlei,
            15_500 + v,
        );
        let vuln_slot = (v % 4) as u8;
        let vulnerable_enemy = UnitRef {
            side: BattleSide::TeamB,
            slot: vuln_slot,
        };
        if let Some(e) = eng.unit_mut(vulnerable_enemy) {
            e.hp = (e.stats.hp as f32 * (0.28 + 0.03 * (v % 5) as f32)) as u32;
        }
        puzzles.push(InstantiatedPuzzle {
            descriptor: PuzzleDescriptor {
                id: format!("PZ-FC-{:02}", v + 1),
                title: format!("残血核心人宠集火斩杀 #{:02}", v + 1),
                category: PuzzleCategory::FocusVsControlVsPetClear,
                description: "敌方核心血量进入斩杀线，需人宠协同集火在医生奶起前完成击倒".into(),
                seed: 15_500 + v,
                criterion: TacticalCriterion::FocusExecuteTarget { vulnerable_enemy },
            },
            engine: eng,
            side: BattleSide::TeamA,
        });
    }

    // 6. GuardianProtectCarry (7 puzzles)
    for v in 0..7u64 {
        let mut eng = build_base_engine(
            data,
            TeamCompPreset::FlexLingxu,
            TeamCompPreset::FlexTianjian,
            15_600 + v,
        );
        let carry_slot = if v % 2 == 0 { 1 } else { 2 };
        let fragile_carry = UnitRef {
            side: BattleSide::TeamA,
            slot: carry_slot,
        };
        if let Some(u) = eng.unit_mut(fragile_carry) {
            u.hp = (u.stats.hp as f32 * (0.22 + 0.03 * v as f32)) as u32;
        }
        puzzles.push(InstantiatedPuzzle {
            descriptor: PuzzleDescriptor {
                id: format!("PZ-GP-{:02}", v + 1),
                title: format!("肉盾保护与御兵盾保残血核心 #{:02}", v + 1),
                category: PuzzleCategory::GuardianProtectCarry,
                description: "我方主输出濒危面对双物理爆发，需宠物保护/嘲讽或医生御兵盾/急救保核".into(),
                seed: 15_600 + v,
                criterion: TacticalCriterion::ShieldOrProtectCarry { fragile_carry },
            },
            engine: eng,
            side: BattleSide::TeamA,
        });
    }

    // 7. StealthPerceptionCounter (7 puzzles)
    for v in 0..7u64 {
        let mut eng = build_base_engine(
            data,
            TeamCompPreset::FlexXuanlei,
            TeamCompPreset::FlexLingxu,
            15_700 + v,
        );
        // Enemy slot 5 is stealthed Yunling at low HP -> our perception pet (slot 7 / Jiuwei Fox) can snipe!
        let stealthed_enemy = UnitRef {
            side: BattleSide::TeamB,
            slot: 5,
        };
        if let Some(ep) = eng.unit_mut(stealthed_enemy) {
            ep.hp = (ep.stats.hp as f32 * (0.25 + 0.04 * (v % 4) as f32)) as u32;
            apply_or_refresh_status(&mut ep.statuses, "stealth", 2, 0);
        }
        puzzles.push(InstantiatedPuzzle {
            descriptor: PuzzleDescriptor {
                id: format!("PZ-SP-{:02}", v + 1),
                title: format!("隐身配速宠与九尾感知反隐 #{:02}", v + 1),
                category: PuzzleCategory::StealthPerceptionCounter,
                description: "敌方残血隐身云灵团存留场上，须保持合法转火并借感知法宠反隐点杀".into(),
                seed: 15_700 + v,
                criterion: TacticalCriterion::PerceptionSnipeStealth { stealthed_enemy },
            },
            engine: eng,
            side: BattleSide::TeamA,
        });
    }

    // 8. EndgameResummonAndCharge (7 puzzles)
    for v in 0..7u64 {
        let mut eng = build_base_engine(
            data,
            TeamCompPreset::FlexLingxu,
            TeamCompPreset::FlexTianjian,
            15_800 + v,
        );
        if v < 4 {
            // 3 dead heroes + Jishi 150 rage -> must drop 归墟造化葫!
            for s in [0u8, 1, 2] {
                if let Some(u) = eng.unit_mut(UnitRef {
                    side: BattleSide::TeamA,
                    slot: s,
                }) {
                    u.hp = 0;
                    u.alive = false;
                }
            }
            if let Some(js) = eng.unit_mut(UnitRef {
                side: BattleSide::TeamA,
                slot: 3,
            }) {
                js.rage = 150;
            }
            puzzles.push(InstantiatedPuzzle {
                descriptor: PuzzleDescriptor {
                    id: format!("PZ-EC-{:02}", v + 1),
                    title: format!("绝境三倒归墟造化葫翻盘 #{:02}", v + 1),
                    category: PuzzleCategory::EndgameResummonAndCharge,
                    description: "己方三人倒地且济世谷满怒，须果断祭出归墟造化葫全体拉起逆转".into(),
                    seed: 15_800 + v,
                    criterion: TacticalCriterion::EndgameComebackOrResummon {
                        owner_needing_pet: None,
                        expected_artifact_key: Some("mass_revive_sacrifice".into()),
                    },
                },
                engine: eng,
                side: BattleSide::TeamA,
            });
        } else {
            // Front-row pets defeated -> hero with healthy board should summon reserve pet!
            let owner_slot = 3u8; // Jishi with dead front-row pet & healthy allies
            let pet_ref = UnitRef {
                side: BattleSide::TeamA,
                slot: owner_slot + 5,
            };
            if let Some(p) = eng.unit_mut(pet_ref) {
                p.hp = 0;
                p.alive = false;
            }
            if let Some(o) = eng.unit_mut(UnitRef {
                side: BattleSide::TeamA,
                slot: owner_slot,
            }) {
                if let Some(first) = o.pet_roster.first_mut() {
                    first.defeated = true;
                }
                o.active_pet_loadout_slot = None;
            }
            puzzles.push(InstantiatedPuzzle {
                descriptor: PuzzleDescriptor {
                    id: format!("PZ-EC-{:02}", v + 1),
                    title: format!("残局空宠槽精准补宠续节奏 #{:02}", v + 1),
                    category: PuzzleCategory::EndgameResummonAndCharge,
                    description: "前排召唤兽阵亡且己方血线安全，须动用 5 宠替补配额及时补宠".into(),
                    seed: 15_800 + v,
                    criterion: TacticalCriterion::EndgameComebackOrResummon {
                        owner_needing_pet: Some(UnitRef {
                            side: BattleSide::TeamA,
                            slot: owner_slot,
                        }),
                        expected_artifact_key: None,
                    },
                },
                engine: eng,
                side: BattleSide::TeamA,
            });
        }
    }

    puzzles
}

/// Export the declarative 60-puzzle manifest JSON into `benchmarks/tactical_puzzles/manifest.json`.
pub fn export_puzzle_suite_manifest(data: &GameData, out_dir: &Path) -> std::io::Result<usize> {
    let puzzles = build_sixty_tactical_puzzles(data);
    let descs: Vec<PuzzleDescriptor> = puzzles.into_iter().map(|p| p.descriptor).collect();
    let count = descs.len();
    fs::create_dir_all(out_dir)?;
    fs::write(
        out_dir.join("manifest.json"),
        serde_json::to_string_pretty(&descs).unwrap_or_default(),
    )?;
    Ok(count)
}

/// Evaluate any policy across the 60-puzzle benchmark suite in parallel, computing
/// Top-1 optimal hit rate, tactical criterion hit rate, CRN-paired Q-loss, and latency stats.
pub fn evaluate_puzzle_suite(
    data: &GameData,
    policy: PuzzleEvalPolicy,
    limit: Option<usize>,
    seed: u64,
) -> PuzzleBenchmarkReport {
    let mut puzzles = build_sixty_tactical_puzzles(data);
    if let Some(max_n) = limit {
        puzzles.truncate(max_n.clamp(1, puzzles.len()));
    }

    let items: Vec<PuzzleItemResult> = puzzles
        .into_par_iter()
        .enumerate()
        .map(|(idx, pz)| eval_single_puzzle(data, &pz, policy, seed ^ ((idx as u64 + 1) * 997)))
        .collect();

    let total = items.len().max(1);
    let top1_hits = items.iter().filter(|i| i.top1_optimal_hit).count();
    let crit_hits = items.iter().filter(|i| i.criterion_matched).count();
    let mean_q_loss = items.iter().map(|i| i.q_loss).sum::<f64>() / total as f64;
    let max_q_loss = items.iter().map(|i| i.q_loss).fold(0.0f64, f64::max);

    let mut latencies_ms: Vec<f64> = items.iter().map(|i| i.elapsed_us as f64 / 1000.0).collect();
    let avg_latency_ms = latencies_ms.iter().sum::<f64>() / total as f64;
    latencies_ms.sort_by(|a, b| a.total_cmp(b));
    let p95_idx = ((latencies_ms.len() as f64 * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(latencies_ms.len().saturating_sub(1));
    let p95_latency_ms = latencies_ms.get(p95_idx).copied().unwrap_or(0.0);

    // Aggregate per-category breakdown
    let mut by_cat: BTreeMap<PuzzleCategory, Vec<&PuzzleItemResult>> = BTreeMap::new();
    for item in &items {
        by_cat.entry(item.category).or_default().push(item);
    }
    let mut categories = Vec::new();
    for cat in PuzzleCategory::all() {
        let Some(bucket) = by_cat.get(&cat) else {
            continue;
        };
        let n = bucket.len().max(1);
        let h = bucket.iter().filter(|x| x.top1_optimal_hit).count();
        let ch = bucket.iter().filter(|x| x.criterion_matched).count();
        let ql = bucket.iter().map(|x| x.q_loss).sum::<f64>() / n as f64;
        categories.push(CategoryBenchmarkSummary {
            category: cat,
            label: cat.label().into(),
            count: bucket.len(),
            top1_hits: h,
            top1_hit_rate_pct: round2((h as f64 / n as f64) * 100.0),
            criterion_hit_rate_pct: round2((ch as f64 / n as f64) * 100.0),
            mean_q_loss: round4(ql),
        });
    }

    let weakest_dimension = categories
        .iter()
        .min_by(|a, b| {
            a.top1_hit_rate_pct
                .total_cmp(&b.top1_hit_rate_pct)
                .then_with(|| b.mean_q_loss.total_cmp(&a.mean_q_loss))
        })
        .map(|c| format!("{} ({:.1}%)", c.label, c.top1_hit_rate_pct))
        .unwrap_or_else(|| "none".into());

    PuzzleBenchmarkReport {
        policy: policy.label().into(),
        total_puzzles: items.len(),
        top1_hits,
        top1_hit_rate_pct: round2((top1_hits as f64 / total as f64) * 100.0),
        criterion_hit_rate_pct: round2((crit_hits as f64 / total as f64) * 100.0),
        mean_q_loss: round4(mean_q_loss),
        max_q_loss: round4(max_q_loss),
        avg_latency_ms: round2(avg_latency_ms),
        p95_latency_ms: round2(p95_latency_ms),
        categories,
        weakest_dimension,
        items,
    }
}

/// Evaluate ANY custom `BattlePolicy` (e.g., `NeuralCombatPolicy`) across the 60-puzzle benchmark suite.
pub fn evaluate_puzzle_suite_with_factory<F>(
    data: &GameData,
    policy_label: &str,
    make_policy: F,
    limit: Option<usize>,
    seed: u64,
) -> PuzzleBenchmarkReport
where
    F: Fn() -> Box<dyn BattlePolicy> + Sync,
{
    let mut puzzles = build_sixty_tactical_puzzles(data);
    if let Some(max_n) = limit {
        puzzles.truncate(max_n.clamp(1, puzzles.len()));
    }

    let items: Vec<PuzzleItemResult> = puzzles
        .into_par_iter()
        .enumerate()
        .map(|(idx, pz)| {
            let pseed = seed ^ ((idx as u64 + 1) * 997);
            let mut ref_cfg = SmMctsConfig::fast_realtime(pseed ^ 0x0FAC_1E00);
            ref_cfg.algorithm = BanditAlgorithm::DecoupledPuct;
            ref_cfg.max_iterations = 24;
            ref_cfg.max_duration_ms = 350;
            ref_cfg.max_tree_depth = 2;
            ref_cfg.rollout_depth = 1;
            ref_cfg.root_candidates = 12;
            ref_cfg.inner_candidates = 3;
            ref_cfg.max_chance_children = 1;
            let ref_cmds = SmMctsSolver::search(&pz.engine, data, pz.side, &ref_cfg).chosen_commands;

            let mut pol = make_policy();
            let t0 = Instant::now();
            let view = PartialBattleView::new(
                &pz.engine,
                data,
                pz.side,
                DecisionBudget::realtime_npc(pseed),
            );
            let pol_cmds = pol.decide_team_turn(&view).into_commands();
            let elapsed_us = t0.elapsed().as_micros() as u64;

            let (ref_q, pol_q) =
                evaluate_pair_q_crn(&pz.engine, data, pz.side, &ref_cmds, &pol_cmds, pseed ^ 0x55AA);
            let q_loss = (ref_q - pol_q).max(0.0);
            let crit_matched =
                check_tactical_criterion(&pz.engine, data, &pz.descriptor.criterion, &pol_cmds);
            let top1_hit = crit_matched || (pol_q >= ref_q - 0.015);

            PuzzleItemResult {
                puzzle_id: pz.descriptor.id.clone(),
                category: pz.descriptor.category,
                criterion_matched: crit_matched,
                top1_optimal_hit: top1_hit,
                reference_q: round4(ref_q),
                policy_q: round4(pol_q),
                q_loss: round4(q_loss),
                elapsed_us,
            }
        })
        .collect();

    let total = items.len().max(1);
    let top1_hits = items.iter().filter(|i| i.top1_optimal_hit).count();
    let crit_hits = items.iter().filter(|i| i.criterion_matched).count();
    let mean_q_loss = items.iter().map(|i| i.q_loss).sum::<f64>() / total as f64;
    let max_q_loss = items.iter().map(|i| i.q_loss).fold(0.0f64, f64::max);

    let mut latencies_ms: Vec<f64> = items.iter().map(|i| i.elapsed_us as f64 / 1000.0).collect();
    let avg_latency_ms = latencies_ms.iter().sum::<f64>() / total as f64;
    latencies_ms.sort_by(|a, b| a.total_cmp(b));
    let p95_idx = ((latencies_ms.len() as f64 * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(latencies_ms.len().saturating_sub(1));
    let p95_latency_ms = latencies_ms.get(p95_idx).copied().unwrap_or(0.0);

    let mut by_cat: BTreeMap<PuzzleCategory, Vec<&PuzzleItemResult>> = BTreeMap::new();
    for item in &items {
        by_cat.entry(item.category).or_default().push(item);
    }
    let mut categories = Vec::new();
    for cat in PuzzleCategory::all() {
        let Some(bucket) = by_cat.get(&cat) else {
            continue;
        };
        let n = bucket.len().max(1);
        let h = bucket.iter().filter(|x| x.top1_optimal_hit).count();
        let ch = bucket.iter().filter(|x| x.criterion_matched).count();
        let ql = bucket.iter().map(|x| x.q_loss).sum::<f64>() / n as f64;
        categories.push(CategoryBenchmarkSummary {
            category: cat,
            label: cat.label().into(),
            count: bucket.len(),
            top1_hits: h,
            top1_hit_rate_pct: round2((h as f64 / n as f64) * 100.0),
            criterion_hit_rate_pct: round2((ch as f64 / n as f64) * 100.0),
            mean_q_loss: round4(ql),
        });
    }

    let weakest_dimension = categories
        .iter()
        .min_by(|a, b| {
            a.top1_hit_rate_pct
                .total_cmp(&b.top1_hit_rate_pct)
                .then_with(|| b.mean_q_loss.total_cmp(&a.mean_q_loss))
        })
        .map(|c| format!("{} ({:.1}%)", c.label, c.top1_hit_rate_pct))
        .unwrap_or_else(|| "none".into());

    PuzzleBenchmarkReport {
        policy: policy_label.to_string(),
        total_puzzles: items.len(),
        top1_hits,
        top1_hit_rate_pct: round2((top1_hits as f64 / total as f64) * 100.0),
        criterion_hit_rate_pct: round2((crit_hits as f64 / total as f64) * 100.0),
        mean_q_loss: round4(mean_q_loss),
        max_q_loss: round4(max_q_loss),
        avg_latency_ms: round2(avg_latency_ms),
        p95_latency_ms: round2(p95_latency_ms),
        categories,
        weakest_dimension,
        items,
    }
}

fn eval_single_puzzle(
    data: &GameData,
    pz: &InstantiatedPuzzle,
    policy: PuzzleEvalPolicy,
    seed: u64,
) -> PuzzleItemResult {
    // 1. Reference optimal move via fair SM-MCTS oracle baseline
    let mut ref_cfg = SmMctsConfig::fast_realtime(seed ^ 0x0FAC_1E00);
    ref_cfg.algorithm = BanditAlgorithm::DecoupledPuct;
    ref_cfg.max_iterations = 24;
    ref_cfg.max_duration_ms = 350;
    ref_cfg.max_tree_depth = 2;
    ref_cfg.rollout_depth = 1;
    ref_cfg.root_candidates = 12;
    ref_cfg.inner_candidates = 3;
    ref_cfg.max_chance_children = 1;
    let ref_res = SmMctsSolver::search(&pz.engine, data, pz.side, &ref_cfg);
    let ref_cmds = ref_res.chosen_commands;

    // 2. Run candidate policy and measure decision latency
    let t0 = Instant::now();
    let pol_cmds = decide_puzzle_with_policy(&pz.engine, data, pz.side, policy, seed);
    let elapsed_us = t0.elapsed().as_micros() as u64;

    // 3. Evaluate BOTH reference & policy actions under identical CRN multi-turn rollouts!
    let (ref_q, pol_q) = evaluate_pair_q_crn(&pz.engine, data, pz.side, &ref_cmds, &pol_cmds, seed ^ 0x55AA);
    let q_loss = (ref_q - pol_q).max(0.0);
    let crit_matched = check_tactical_criterion(&pz.engine, data, &pz.descriptor.criterion, &pol_cmds);
    let top1_hit = crit_matched || (pol_q >= ref_q - 0.015);

    PuzzleItemResult {
        puzzle_id: pz.descriptor.id.clone(),
        category: pz.descriptor.category,
        criterion_matched: crit_matched,
        top1_optimal_hit: top1_hit,
        reference_q: round4(ref_q),
        policy_q: round4(pol_q),
        q_loss: round4(q_loss),
        elapsed_us,
    }
}

fn decide_puzzle_with_policy(
    engine: &BattleEngine,
    data: &GameData,
    side: BattleSide,
    policy: PuzzleEvalPolicy,
    seed: u64,
) -> Vec<(UnitRef, TurnCommand)> {
    match policy {
        PuzzleEvalPolicy::Legacy => {
            let strat = StrategyConfig::from_profile(CombatProfile::GuildWarAllIn);
            TeamDecisionPlanner::decide_team_turn_with_strategy(engine, data, side, &strat)
                .decisions
                .into_iter()
                .map(|(u, a)| (u, a.command))
                .collect()
        }
        PuzzleEvalPolicy::Calibrated => {
            let strat = StrategyConfig::calibrated(CombatProfile::GuildWarAllIn);
            TeamDecisionPlanner::decide_team_turn_with_strategy(engine, data, side, &strat)
                .decisions
                .into_iter()
                .map(|(u, a)| (u, a.command))
                .collect()
        }
        PuzzleEvalPolicy::Grandmaster => {
            let mut gm = DifficultyNpcPolicy::new(DifficultyTier::Grandmaster);
            let view = PartialBattleView::new(engine, data, side, DecisionBudget::realtime_npc(seed));
            gm.decide_team_turn(&view).into_commands()
        }
        PuzzleEvalPolicy::SmMcts => {
            let mut cfg = SmMctsConfig::fast_realtime(seed);
            cfg.algorithm = BanditAlgorithm::DecoupledPuct;
            cfg.max_iterations = 24;
            cfg.max_duration_ms = 350;
            cfg.root_candidates = 12;
            cfg.inner_candidates = 3;
            cfg.max_chance_children = 1;
            SmMctsSolver::search(engine, data, side, &cfg).chosen_commands
        }
        PuzzleEvalPolicy::IsMcts => {
            let mut belief = OpponentBeliefTracker::new(side);
            belief.init_from_public_board(engine);
            let mut cfg = IsMctsConfig::fast_fog(seed);
            cfg.num_worlds = 3;
            cfg.parallel_worlds = false; // outer puzzle loop is already Rayon-parallel!
            cfg.per_world_mcts.max_iterations = 32;
            cfg.per_world_mcts.max_duration_ms = 400;
            cfg.per_world_mcts.root_candidates = 10;
            cfg.per_world_mcts.rollout_depth = 1;
            IsMctsSolver::search(engine, data, side, &belief, &cfg).chosen_commands
        }
    }
}

fn evaluate_pair_q_crn(
    engine: &BattleEngine,
    data: &GameData,
    side: BattleSide,
    cmds_ref: &[(UnitRef, TurnCommand)],
    cmds_pol: &[(UnitRef, TurnCommand)],
    seed: u64,
) -> (f64, f64) {
    let opp_side = if side == BattleSide::TeamA {
        BattleSide::TeamB
    } else {
        BattleSide::TeamA
    };
    let opp_strat = StrategyConfig::calibrated(CombatProfile::GuildWarAllIn);
    let opp_cmds: Vec<(UnitRef, TurnCommand)> =
        TeamDecisionPlanner::decide_team_turn_with_strategy(engine, data, opp_side, &opp_strat)
            .decisions
            .into_iter()
            .map(|(u, a)| (u, a.command))
            .collect();

    let rollouts = 3usize;
    let mut sum_ref = 0.0f64;
    let mut sum_pol = 0.0f64;
    let mut scratch = Vec::with_capacity(64);

    for r in 0..rollouts {
        let s = seed ^ ((r as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        sum_ref += eval_one_rollout(engine, data, side, cmds_ref, &opp_cmds, &opp_strat, s, &mut scratch);
        sum_pol += eval_one_rollout(engine, data, side, cmds_pol, &opp_cmds, &opp_strat, s, &mut scratch);
    }
    (sum_ref / rollouts as f64, sum_pol / rollouts as f64)
}

#[allow(clippy::too_many_arguments)]
fn eval_one_rollout(
    engine: &BattleEngine,
    data: &GameData,
    side: BattleSide,
    my_cmds: &[(UnitRef, TurnCommand)],
    opp_cmds: &[(UnitRef, TurnCommand)],
    rollout_strat: &StrategyConfig,
    seed: u64,
    scratch: &mut Vec<shared_proto::BattleEvent>,
) -> f64 {
    let opp_side = if side == BattleSide::TeamA {
        BattleSide::TeamB
    } else {
        BattleSide::TeamA
    };
    let mut sim = engine.clone_for_fair_simulation(seed);
    for (u, c) in my_cmds {
        let _ = sim.submit_command(*u, c.clone());
    }
    for (u, c) in opp_cmds {
        let _ = sim.submit_command(*u, c.clone());
    }
    let _ = sim.resolve_turn_headless(data, scratch);
    let v1 = terminal_win_value(&sim, side).unwrap_or_else(|| evaluate_leaf_value(&sim, side)) as f64;
    if sim.is_finished() {
        return v1;
    }
    // 1 extra follow-up turn to capture delayed payoffs (revive survival, rage-snipe denial, etc.)
    let pa = TeamDecisionPlanner::decide_team_turn_with_strategy(&sim, data, side, rollout_strat);
    let pb = TeamDecisionPlanner::decide_team_turn_with_strategy(&sim, data, opp_side, rollout_strat);
    for (u, a) in pa.decisions {
        let _ = sim.submit_command(u, a.command);
    }
    for (u, a) in pb.decisions {
        let _ = sim.submit_command(u, a.command);
    }
    let _ = sim.resolve_turn_headless(data, scratch);
    let v2 = terminal_win_value(&sim, side).unwrap_or_else(|| evaluate_leaf_value(&sim, side)) as f64;
    0.45 * v1 + 0.55 * v2
}

fn check_tactical_criterion(
    engine: &BattleEngine,
    data: &GameData,
    criterion: &TacticalCriterion,
    cmds: &[(UnitRef, TurnCommand)],
) -> bool {
    match criterion {
        TacticalCriterion::PreCleanseAndCast { sealed_hero } => {
            let cleansed = cmds.iter().any(|(_, c)| match c {
                TurnCommand::UseSkill { skill_id, target } => {
                    *target == *sealed_hero
                        && (skill_id.contains("cleanse") || skill_id == "lingxu_chengxin_cleanse")
                }
                TurnCommand::UseMedicine {
                    medicine_id,
                    target,
                } => *target == *sealed_hero && medicine_id.contains("cleanse"),
                _ => false,
            });
            let hero_cast = cmds.iter().any(|(u, c)| {
                *u == *sealed_hero
                    && matches!(c, TurnCommand::UseSkill { .. } | TurnCommand::UseArtifact { .. })
            });
            cleansed && hero_cast
        }
        TacticalCriterion::ReviveWithoutConflict { dead_hero } => {
            let rev_count = cmds
                .iter()
                .filter(|(_, c)| match c {
                    TurnCommand::UseMedicine {
                        medicine_id,
                        target,
                    } => medicine_id == "med_revive_s" && *target == *dead_hero,
                    TurnCommand::UseSkill { skill_id, target } => {
                        skill_id == "jishi_revive_dew" && *target == *dead_hero
                    }
                    TurnCommand::UseArtifact { target, .. } => *target == *dead_hero,
                    _ => false,
                })
                .count();
            rev_count == 1
        }
        TacticalCriterion::AvoidMedicineResistanceWaste { saturated_hero } => {
            !cmds.iter().any(|(_, c)| {
                matches!(c, TurnCommand::UseMedicine { medicine_id, target }
                    if *target == *saturated_hero && medicine_id != "med_revive_s")
            })
        }
        TacticalCriterion::SuppressHighRageThreat { high_rage_enemy } => {
            cmds.iter().any(|(actor, c)| match c {
                TurnCommand::UseArtifact {
                    artifact_slot,
                    target,
                } if *target == *high_rage_enemy => engine
                    .unit(*actor)
                    .and_then(|u| u.artifacts.get(*artifact_slot as usize))
                    .and_then(|i| data.artifact(&i.artifact_id))
                    .is_some_and(|s| s.effect_key == "drain_rage"),
                TurnCommand::UseSkill { skill_id, target } if *target == *high_rage_enemy => {
                    data.skill(skill_id)
                        .is_some_and(|s| s.kind == game_data::SkillKind::Seal)
                }
                _ => false,
            })
        }
        TacticalCriterion::FocusExecuteTarget { vulnerable_enemy } => {
            let attackers = cmds
                .iter()
                .filter(|(_, c)| {
                    matches!(c,
                        TurnCommand::BasicAttack { target }
                        | TurnCommand::UseSkill { target, .. }
                        | TurnCommand::UseArtifact { target, .. } if *target == *vulnerable_enemy)
                })
                .count();
            attackers >= 2
        }
        TacticalCriterion::ShieldOrProtectCarry { fragile_carry } => {
            cmds.iter().any(|(_, c)| match c {
                TurnCommand::Protect { ally } => *ally == *fragile_carry,
                TurnCommand::UseSkill { skill_id, target } => {
                    (skill_id == "jishi_phys_ward" && *target == *fragile_carry)
                        || skill_id == "pet_turtle_fortify_taunt"
                        || (skill_id == "jishi_shield_heal" && *target == *fragile_carry)
                        || skill_id == "jishi_spring_rain"
                }
                TurnCommand::UseMedicine {
                    medicine_id,
                    target,
                } => *target == *fragile_carry && medicine_id == "med_heal_a",
                _ => false,
            })
        }
        TacticalCriterion::PerceptionSnipeStealth { stealthed_enemy } => {
            let fox_hit = cmds.iter().any(|(u, c)| {
                engine.unit(*u).is_some_and(|un| un.has_perception())
                    && matches!(c,
                        TurnCommand::BasicAttack { target }
                        | TurnCommand::UseSkill { target, .. } if *target == *stealthed_enemy)
            });
            let no_illegal_stealth_hit = !cmds.iter().any(|(u, c)| {
                engine.unit(*u).is_some_and(|un| !un.has_perception())
                    && matches!(c,
                        TurnCommand::BasicAttack { target }
                        | TurnCommand::UseSkill { target, .. } if *target == *stealthed_enemy)
            });
            fox_hit && no_illegal_stealth_hit
        }
        TacticalCriterion::EndgameComebackOrResummon {
            owner_needing_pet,
            expected_artifact_key,
        } => {
            if let Some(exp_key) = expected_artifact_key {
                cmds.iter().any(|(actor, c)| {
                    matches!(c, TurnCommand::UseArtifact { artifact_slot, .. }
                        if engine.unit(*actor)
                            .and_then(|u| u.artifacts.get(*artifact_slot as usize))
                            .and_then(|i| data.artifact(&i.artifact_id))
                            .is_some_and(|s| s.effect_key == *exp_key))
                })
            } else if let Some(owner) = owner_needing_pet {
                cmds.iter().any(|(actor, c)| {
                    *actor == *owner && matches!(c, TurnCommand::SummonPet { .. })
                })
            } else {
                true
            }
        }
    }
}

fn build_base_engine(
    data: &GameData,
    comp_a: TeamCompPreset,
    comp_b: TeamCompPreset,
    seed: u64,
) -> BattleEngine {
    let specs_a = comp_a.build_team_specs(GearTierPreset::SafeLv6);
    let specs_b = comp_b.build_team_specs(GearTierPreset::SafeLv6);
    let mut units = Vec::with_capacity(10);
    for (slot, spec) in specs_a.iter().enumerate() {
        units.push(
            build_hero_loadout(data, BattleSide::TeamA, slot as u8, spec, seed + slot as u64 * 17)
                .unwrap()
                .unit_init,
        );
    }
    for (slot, spec) in specs_b.iter().enumerate() {
        units.push(
            build_hero_loadout(
                data,
                BattleSide::TeamB,
                slot as u8,
                spec,
                seed + 500 + slot as u64 * 23,
            )
            .unwrap()
            .unit_init,
        );
    }
    let init = BattleInitState::new(
        seed,
        BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M08".into(),
        },
        seed,
        units,
    );
    BattleEngine::new(init, data).unwrap()
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}
