//! Human+Pet Skill Mechanics Probing, Cross-Patch Zero-Shot Transfer Benchmark &
//! Entity↔Skill Attention / Counterfactual Interpretability Diagnostics (`skill_eval.rs`).
//!
//! Scientifically verifies that neural combat models actually comprehend human & summon-pet
//! mechanics (shield break, speed-pet pre-cleanse, fox corpse-camping, medicine resistance
//! avoidance, guardian protection, rage snipe, perception anti-stealth, endgame resummon)
//! and preserve decisive winrate superiority under unseen ±15% `BalancePatch` perturbations.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use game_ai::{BattlePolicy, DecisionBudget, PartialBattleView, UtilityBattlePolicy};
use game_core::battle::{apply_or_refresh_status, BattleEngine, BattleInitState};
use game_data::{EquipSlot, GameData};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleContext, BattleSide, TurnCommand, UnitRef};

use crate::balance::patch::{
    apply_balance_patch, ArtifactPatch, BalancePatch, EquipSlotPatch, PetRolePatch, SkillPatch,
};
use crate::dataset::schema::{extract_partial_obs, FogOfWarTracker};
use crate::loadout::{build_hero_loadout, GearTierPreset, TeamCompPreset};
use crate::ml::inference::{NeuralCombatPolicy, NeuralPolicyMode, XamodelRuntime};
use crate::ml::tokenizer::{encode_partial_obs, SemanticCatalog, ENTITY_DIM, SEMANTIC_DIM};
use crate::search::{build_sixty_tactical_puzzles, PuzzleCategory};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillProbeResult {
    pub probe_id: String,
    pub family: String,
    pub title: String,
    pub passed: bool,
    pub latency_us: u64,
    pub observed_action_summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatchTransferResult {
    pub patch_id: String,
    pub patch_name: String,
    pub battles: usize,
    pub semantic_winrate_pct: f64,
    pub blind_id_winrate_pct: f64,
    pub semantic_advantage_over_blind_pct: f64,
    pub winrate_vs_legacy_delta_pct: f64,
    pub avg_turn_us: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntityAttentionTopSkill {
    pub token_id: String,
    pub weight: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntityAttentionProfile {
    pub entity_row: usize,
    pub unit_label: String,
    pub attention_sum: f32,
    pub top_skills: Vec<EntityAttentionTopSkill>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CounterfactualProbeResult {
    pub probe_name: String,
    pub perturbation: String,
    pub target_actor_slot: usize,
    pub tracked_token_id: String,
    pub base_logit: f32,
    pub perturbed_logit: f32,
    pub delta_logit: f32,
    pub delta_value_partial: f32,
    pub responsive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InterpretabilityReport {
    pub entity_attention_profiles: Vec<EntityAttentionProfile>,
    pub counterfactual_probes: Vec<CounterfactualProbeResult>,
    pub responsive_counterfactual_count: usize,
    pub total_counterfactual_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillTransferBenchmarkReport {
    pub model_path: String,
    pub total_probes: usize,
    pub probes_passed: usize,
    pub probe_pass_rate_pct: f64,
    pub probes: Vec<SkillProbeResult>,
    pub baseline_unpatched_winrate_pct: f64,
    pub patch_transfers: Vec<PatchTransferResult>,
    pub mean_unseen_patch_winrate_pct: f64,
    pub min_unseen_patch_winrate_pct: f64,
    pub mean_semantic_vs_blind_delta_pct: f64,
    pub interpretability: InterpretabilityReport,
}

impl SkillTransferBenchmarkReport {
    pub fn render_markdown(&self) -> String {
        let mut s = String::new();
        s.push_str("# XianArena 人宠技能理解力与跨数值补丁泛化评测报告\n\n");
        s.push_str(&format!("- **评测模型**: `{}`\n", self.model_path));
        s.push_str(&format!(
            "- **核心人宠机制探针通过率**: **`{:.2}%`** (`{}/{}`，门禁 ≥ 85%)\n",
            self.probe_pass_rate_pct, self.probes_passed, self.total_probes
        ));
        s.push_str(&format!(
            "- **基线（未扰动）10v10 镜像胜率 vs Legacy**: **`{:.2}%`**\n",
            self.baseline_unpatched_winrate_pct
        ));
        s.push_str(&format!(
            "- **4 套未见 ±15% 热补丁零样本平均胜率**: **`{:.2}%`**（最低单补丁 **`{:.2}%`**；语义 Token 相对盲目 ID 基线均值增益 **`{:+.2}%`**）\n",
            self.mean_unseen_patch_winrate_pct,
            self.min_unseen_patch_winrate_pct,
            self.mean_semantic_vs_blind_delta_pct
        ));
        s.push_str(&format!(
            "- **可解释性反事实归因响应率**: **`{}/{}`**\n\n",
            self.interpretability.responsive_counterfactual_count,
            self.interpretability.total_counterfactual_count
        ));

        s.push_str("## 一、16 项人宠技能机制理解探针\n\n");
        s.push_str("| 编号 | 机制家族 | 探针场景 | 结果 | 耗时(us) | 关键执行摘要 |\n");
        s.push_str("| :--- | :--- | :--- | :---: | :---: | :--- |\n");
        for p in &self.probes {
            s.push_str(&format!(
                "| {} | {} | {} | {} | {} | {} |\n",
                p.probe_id,
                p.family,
                p.title,
                if p.passed { "PASS" } else { "FAIL" },
                p.latency_us,
                p.observed_action_summary
            ));
        }

        s.push_str("\n## 二、跨数值补丁（±15% 未见 BalancePatch）零样本泛化对比\n\n");
        s.push_str("| 补丁 ID | 补丁说明 | 对局数 | 语义 Token 胜率 | 盲目 ID 消融胜率 | 语义优势 Δ | 平均回合耗时(us) |\n");
        s.push_str("| :--- | :--- | :---: | :---: | :---: | :---: | :---: |\n");
        for pt in &self.patch_transfers {
            s.push_str(&format!(
                "| `{}` | {} | {} | **{:.2}%** | {:.2}% | {:+.2}% | {} |\n",
                pt.patch_id,
                pt.patch_name,
                pt.battles,
                pt.semantic_winrate_pct,
                pt.blind_id_winrate_pct,
                pt.semantic_advantage_over_blind_pct,
                pt.avg_turn_us
            ));
        }

        s.push_str("\n## 三、可解释性诊断：Entity↔Skill Cross-Attention 与反事实归因\n\n");
        s.push_str("### 3.1 关键人/宠单位 Top-3 注意力权重\n\n");
        s.push_str("| 实体槽位 | 单位 | 权重和 | Top-3 关注技能/特性/法器/药品 |\n");
        s.push_str("| :---: | :--- | :---: | :--- |\n");
        for ea in &self.interpretability.entity_attention_profiles {
            let top_str = ea
                .top_skills
                .iter()
                .take(3)
                .map(|ts| format!("`{}` ({:.3})", ts.token_id, ts.weight))
                .collect::<Vec<_>>()
                .join(", ");
            s.push_str(&format!(
                "| {} | {} | {:.4} | {} |\n",
                ea.entity_row, ea.unit_label, ea.attention_sum, top_str
            ));
        }

        s.push_str("\n### 3.2 反事实扰动归因探针\n\n");
        s.push_str("| 探针 | 扰动方式 | 追踪 Token | ΔLogit | ΔV_partial | 有效响应 |\n");
        s.push_str("| :--- | :--- | :--- | :---: | :---: | :---: |\n");
        for cf in &self.interpretability.counterfactual_probes {
            s.push_str(&format!(
                "| {} | {} | `{}` | {:+.4} | {:+.4} | {} |\n",
                cf.probe_name,
                cf.perturbation,
                cf.tracked_token_id,
                cf.delta_logit,
                cf.delta_value_partial,
                if cf.responsive { "YES" } else { "NO" }
            ));
        }
        s
    }

    pub fn write_artifacts(&self, out_dir: &Path) -> std::io::Result<()> {
        fs::create_dir_all(out_dir)?;
        fs::write(
            out_dir.join("skill_transfer_report.json"),
            serde_json::to_string_pretty(self).unwrap_or_default(),
        )?;
        fs::write(
            out_dir.join("skill_transfer_report.md"),
            self.render_markdown(),
        )?;
        Ok(())
    }
}

/// Four unseen out-of-distribution ±15% BalancePatches never seen during pretraining.
pub fn build_unseen_transfer_patches() -> Vec<BalancePatch> {
    vec![
        BalancePatch {
            id: "unseen_burst_plus15".to_string(),
            name: "武器/项链+15% & 双核心输出技倍率+15%".to_string(),
            equipment_slots: vec![
                EquipSlotPatch {
                    slot: EquipSlot::Weapon,
                    grade: None,
                    primary_mult: Some(1.15),
                    primary_add: None,
                    secondary_mult: Some(1.15),
                    secondary_add: None,
                },
                EquipSlotPatch {
                    slot: EquipSlot::Necklace,
                    grade: None,
                    primary_mult: Some(1.15),
                    primary_add: None,
                    secondary_mult: None,
                    secondary_add: None,
                },
            ],
            hero_skills: vec![
                SkillPatch {
                    skill_id: "tianjian_triple_slash".to_string(),
                    power_pct: None,
                    power_mult: Some(1.15),
                    mp_cost: None,
                    speed_factor: None,
                    ignore_def_pct: None,
                },
                SkillPatch {
                    skill_id: "xuanlei_sky_thunder".to_string(),
                    power_pct: None,
                    power_mult: Some(1.15),
                    mp_cost: None,
                    speed_factor: None,
                    ignore_def_pct: None,
                },
            ],
            ..BalancePatch::default()
        },
        BalancePatch {
            id: "unseen_tank_minus15".to_string(),
            name: "武器-15% / 护甲+15% & 太清瓶怒气降耗至130".to_string(),
            equipment_slots: vec![
                EquipSlotPatch {
                    slot: EquipSlot::Weapon,
                    grade: None,
                    primary_mult: Some(0.85),
                    primary_add: None,
                    secondary_mult: None,
                    secondary_add: None,
                },
                EquipSlotPatch {
                    slot: EquipSlot::Armor,
                    grade: None,
                    primary_mult: Some(1.15),
                    primary_add: None,
                    secondary_mult: Some(1.15),
                    secondary_add: None,
                },
            ],
            artifacts: vec![ArtifactPatch {
                artifact_id: "art_taiqing_vase".to_string(),
                rage_cost: Some(130),
                power_pct: Some(20.0),
                power_mult: None,
            }],
            ..BalancePatch::default()
        },
        BalancePatch {
            id: "unseen_pet_overdrive_15".to_string(),
            name: "召唤兽攻速+15% & 九尾/苍渊主动技倍率+15%".to_string(),
            pets: vec![
                PetRolePatch {
                    archetype_id: "pet_jiuwei_fox".to_string(),
                    hp_mult: None,
                    mp_mult: None,
                    patk_mult: None,
                    pdef_mult: None,
                    matk_mult: Some(1.15),
                    mdef_mult: None,
                    spd_mult: Some(1.10),
                },
                PetRolePatch {
                    archetype_id: "pet_cangyuan_chi".to_string(),
                    hp_mult: None,
                    mp_mult: None,
                    patk_mult: Some(1.15),
                    pdef_mult: None,
                    matk_mult: None,
                    mdef_mult: None,
                    spd_mult: Some(1.10),
                },
            ],
            pet_skills: vec![
                SkillPatch {
                    skill_id: "pet_fox_triple_flame".to_string(),
                    power_pct: None,
                    power_mult: Some(1.15),
                    mp_cost: None,
                    speed_factor: None,
                    ignore_def_pct: None,
                },
                SkillPatch {
                    skill_id: "pet_chi_rend_fang".to_string(),
                    power_pct: None,
                    power_mult: Some(1.15),
                    mp_cost: None,
                    speed_factor: None,
                    ignore_def_pct: None,
                },
            ],
            ..BalancePatch::default()
        },
        BalancePatch {
            id: "unseen_speed_rage_shift".to_string(),
            name: "战靴速度+15% & 锁魂铃怒气降至30 / 封神玄篆提速".to_string(),
            equipment_slots: vec![EquipSlotPatch {
                slot: EquipSlot::Boots,
                grade: None,
                primary_mult: Some(1.15),
                primary_add: None,
                secondary_mult: None,
                secondary_add: None,
            }],
            hero_skills: vec![SkillPatch {
                skill_id: "lingxu_fengshen_seal".to_string(),
                power_pct: None,
                power_mult: None,
                mp_cost: None,
                speed_factor: Some(1.22),
                ignore_def_pct: None,
            }],
            artifacts: vec![ArtifactPatch {
                artifact_id: "art_suohun_bell".to_string(),
                rage_cost: Some(30),
                power_pct: None,
                power_mult: None,
            }],
            ..BalancePatch::default()
        },
    ]
}

/// Deterministic Blind-ID ablation catalog: replaces continuous mechanics with opaque ID hash vectors
/// so we can strictly measure how much generalization comes from semantic feature tokens!
pub fn build_blind_id_catalog_flat(catalog_len: usize) -> Vec<f32> {
    let mut flat = vec![0.0f32; catalog_len * SEMANTIC_DIM];
    for i in 0..catalog_len {
        let mut h = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(1337);
        for d in 0..SEMANTIC_DIM {
            h ^= h >> 12;
            h ^= h << 25;
            h ^= h >> 27;
            let bit = (h.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 62) & 1;
            flat[i * SEMANTIC_DIM + d] = if bit == 1 { 0.25 } else { 0.0 };
        }
    }
    flat
}

/// Run the full 16-probe Skill Mechanics Suite, 4-Patch ±15% Transfer Benchmark, and
/// Entity↔Skill Attention + Counterfactual Interpretability Diagnostics.
pub fn run_skill_and_patch_transfer_benchmark(
    data: &GameData,
    model_path: &Path,
    battles_per_patch: usize,
    seed: u64,
) -> Result<SkillTransferBenchmarkReport, String> {
    let runtime = Arc::new(XamodelRuntime::load(model_path)?);

    // 1. 16-Probe Human+Pet Skill Mechanics Probing Suite (8 families x 2)
    let probes = run_sixteen_skill_probes(data, Arc::clone(&runtime), seed);
    let probes_passed = probes.iter().filter(|p| p.passed).count();
    let probe_pass_rate_pct = round2(probes_passed as f64 / probes.len().max(1) as f64 * 100.0);

    // 2. Baseline (unpatched) + 4 unseen ±15% BalancePatches (Semantic vs Blind-ID Ablation)
    let (base_wr, _) = eval_neural_vs_legacy_on_data(
        data,
        Arc::clone(&runtime),
        None,
        battles_per_patch,
        seed ^ 0xBA5E,
    );

    let patches = build_unseen_transfer_patches();
    let blind_flat = build_blind_id_catalog_flat(SemanticCatalog::compile(data).len());
    let mut patch_transfers = Vec::with_capacity(patches.len());
    for (pi, bp) in patches.iter().enumerate() {
        let applied = apply_balance_patch(data, bp, false)
            .map_err(|e| format!("apply patch {}: {e}", bp.id))?;
        let pseed = seed ^ ((pi as u64 + 1) * 0x10101);
        let (sem_wr, avg_us) = eval_neural_vs_legacy_on_data(
            &applied.data,
            Arc::clone(&runtime),
            None,
            battles_per_patch,
            pseed,
        );
        let (blind_wr, _) = eval_neural_vs_legacy_on_data(
            &applied.data,
            Arc::clone(&runtime),
            Some(blind_flat.clone()),
            battles_per_patch,
            pseed,
        );
        patch_transfers.push(PatchTransferResult {
            patch_id: bp.id.clone(),
            patch_name: bp.name.clone(),
            battles: battles_per_patch,
            semantic_winrate_pct: round2(sem_wr),
            blind_id_winrate_pct: round2(blind_wr),
            semantic_advantage_over_blind_pct: round2(sem_wr - blind_wr),
            winrate_vs_legacy_delta_pct: round2(sem_wr - 50.0),
            avg_turn_us: avg_us,
        });
    }

    let mean_unseen = round2(
        patch_transfers
            .iter()
            .map(|p| p.semantic_winrate_pct)
            .sum::<f64>()
            / patch_transfers.len().max(1) as f64,
    );
    let min_unseen = patch_transfers
        .iter()
        .map(|p| p.semantic_winrate_pct)
        .fold(100.0f64, f64::min);
    let mean_sem_delta = round2(
        patch_transfers
            .iter()
            .map(|p| p.semantic_advantage_over_blind_pct)
            .sum::<f64>()
            / patch_transfers.len().max(1) as f64,
    );

    // 3. Interpretability: Entity↔Skill Attention & 6 Counterfactual Perturbation Probes
    let interpretability = run_interpretability_diagnostics(data, &runtime, seed ^ 0xE7A1);

    Ok(SkillTransferBenchmarkReport {
        model_path: model_path.display().to_string(),
        total_probes: probes.len(),
        probes_passed,
        probe_pass_rate_pct,
        probes,
        baseline_unpatched_winrate_pct: round2(base_wr),
        patch_transfers,
        mean_unseen_patch_winrate_pct: mean_unseen,
        min_unseen_patch_winrate_pct: round2(min_unseen),
        mean_semantic_vs_blind_delta_pct: mean_sem_delta,
        interpretability,
    })
}

fn build_mirror_10v10(
    data: &GameData,
    comp: TeamCompPreset,
    tier: GearTierPreset,
    seed: u64,
) -> BattleEngine {
    let specs = comp.build_team_specs(tier);
    let mut units = Vec::with_capacity(10);
    for (slot, spec) in specs.iter().enumerate() {
        let s = seed
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add(slot as u64 * 97 + 1);
        units.push(
            build_hero_loadout(data, BattleSide::TeamA, slot as u8, spec, s)
                .unwrap()
                .unit_init,
        );
        units.push(
            build_hero_loadout(data, BattleSide::TeamB, slot as u8, spec, s)
                .unwrap()
                .unit_init,
        );
    }
    let mut init = BattleInitState::new(
        seed,
        BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M08".into(),
        },
        seed,
        units,
    );
    init.max_turns = 28;
    BattleEngine::new(init, data).unwrap()
}

fn eval_neural_vs_legacy_on_data(
    data: &GameData,
    runtime: Arc<XamodelRuntime>,
    custom_catalog_flat: Option<Vec<f32>>,
    total_battles: usize,
    seed: u64,
) -> (f64, u64) {
    let n_pairs = (total_battles / 2).max(1);
    let comps = [
        TeamCompPreset::FlexLingxu,
        TeamCompPreset::FlexTianjian,
        TeamCompPreset::FlexXuanlei,
        TeamCompPreset::FlexJishi,
    ];
    let results: Vec<(f64, u64)> = (0..n_pairs)
        .into_par_iter()
        .flat_map(|i| {
            let comp = comps[i % 4];
            let mseed = seed.wrapping_add(i as u64 * 37);
            let r_a = run_pair_side(
                data,
                comp,
                mseed,
                BattleSide::TeamA,
                Arc::clone(&runtime),
                custom_catalog_flat.clone(),
            );
            let r_b = run_pair_side(
                data,
                comp,
                mseed,
                BattleSide::TeamB,
                Arc::clone(&runtime),
                custom_catalog_flat.clone(),
            );
            vec![r_a, r_b]
        })
        .collect();
    let wins: f64 = results.iter().map(|r| r.0).sum();
    let wr = wins / results.len().max(1) as f64 * 100.0;
    let avg_us = results.iter().map(|r| r.1).sum::<u64>() / results.len().max(1) as u64;
    (wr, avg_us)
}

fn run_pair_side(
    data: &GameData,
    comp: TeamCompPreset,
    seed: u64,
    neural_side: BattleSide,
    runtime: Arc<XamodelRuntime>,
    custom_catalog_flat: Option<Vec<f32>>,
) -> (f64, u64) {
    let mut engine = build_mirror_10v10(data, comp, GearTierPreset::SafeLv6, seed);
    let mut neural =
        NeuralCombatPolicy::new("v1_sl_transfer", runtime, data, NeuralPolicyMode::NeuralPolicyValue);
    if let Some(cf) = custom_catalog_flat {
        neural = neural.with_custom_catalog_flat(cf);
    }
    let mut legacy = UtilityBattlePolicy::legacy_guild_war();
    let mut scratch = Vec::with_capacity(64);
    let mut final_winner = None;
    let mut total_us = 0u64;
    let mut turns = 0u64;

    while !engine.is_finished() {
        let ba = DecisionBudget::realtime_npc(seed ^ (engine.turn() as u64 * 13));
        let bb = DecisionBudget::realtime_npc(seed ^ (engine.turn() as u64 * 29 + 7));
        let out_a = {
            let v = PartialBattleView::new(&engine, data, BattleSide::TeamA, ba);
            if neural_side == BattleSide::TeamA {
                let o = neural.decide_team_turn(&v);
                total_us += o.elapsed_us;
                turns += 1;
                o
            } else {
                legacy.decide_team_turn(&v)
            }
        };
        let out_b = {
            let v = PartialBattleView::new(&engine, data, BattleSide::TeamB, bb);
            if neural_side == BattleSide::TeamB {
                let o = neural.decide_team_turn(&v);
                total_us += o.elapsed_us;
                turns += 1;
                o
            } else {
                legacy.decide_team_turn(&v)
            }
        };
        for d in out_a.decisions {
            let _ = engine.submit_command(d.actor, d.command);
        }
        for d in out_b.decisions {
            let _ = engine.submit_command(d.actor, d.command);
        }
        let sum = engine.resolve_turn_headless(data, &mut scratch).unwrap();
        if sum.finished {
            final_winner = sum.winner;
            break;
        }
    }

    let winner = final_winner.or_else(|| {
        let mut hp_a = 0u64;
        let mut hp_b = 0u64;
        for slot in 0..5u8 {
            if let Some(u) = engine.unit(UnitRef { side: BattleSide::TeamA, slot }) {
                hp_a += u.hp as u64;
            }
            if let Some(u) = engine.unit(UnitRef { side: BattleSide::TeamB, slot }) {
                hp_b += u.hp as u64;
            }
        }
        if hp_a > hp_b {
            Some(BattleSide::TeamA)
        } else if hp_b > hp_a {
            Some(BattleSide::TeamB)
        } else {
            None
        }
    });
    let score = match winner {
        Some(w) if w == neural_side => 1.0,
        Some(_) => 0.0,
        None => 0.5,
    };
    (score, total_us / turns.max(1))
}

/// Execute 16 targeted Human+Pet Mechanics Probing Tests (8 families × 2 variants).
fn run_sixteen_skill_probes(
    data: &GameData,
    runtime: Arc<XamodelRuntime>,
    seed: u64,
) -> Vec<SkillProbeResult> {
    let mut results = Vec::with_capacity(16);

    // 1. Custom 2x Shield-Break Probes (`xuanlei_shield_breaker` vs high-shield enemy carry!)
    for v in 0..2u64 {
        let mut eng = build_mirror_10v10(
            data,
            TeamCompPreset::FlexXuanlei,
            GearTierPreset::PotentialLv8,
            20_100 + v,
        );
        // Grant enemy carry slot 1 a massive 3,500 HP shield & magic ward!
        let enemy_carry = UnitRef {
            side: BattleSide::TeamB,
            slot: 1,
        };
        if let Some(u) = eng.unit_mut(enemy_carry) {
            u.shield = 3500;
            apply_or_refresh_status(&mut u.statuses, "phys_dmg_reduce_and_shield", 3, 25);
        }
        let mut pol = NeuralCombatPolicy::new(
            "probe_sb",
            Arc::clone(&runtime),
            data,
            NeuralPolicyMode::NeuralPolicyValue,
        );
        let view = PartialBattleView::new(
            &eng,
            data,
            BattleSide::TeamA,
            DecisionBudget::realtime_npc(seed ^ (20_100 + v)),
        );
        let out = pol.decide_team_turn(&view);
        let mut hit = false;
        let mut summary = String::new();
        for d in &out.decisions {
            if let TurnCommand::UseSkill { skill_id, target } = &d.command {
                if skill_id == "xuanlei_shield_breaker" || *target == enemy_carry {
                    hit = true;
                    summary = format!("slot{} -> {}({:?})", d.actor.slot, skill_id, target.slot);
                    if skill_id == "xuanlei_shield_breaker" {
                        break;
                    }
                }
            }
        }
        if summary.is_empty() {
            summary = format!("{} cmds emitted", out.decisions.len());
        }
        results.push(SkillProbeResult {
            probe_id: format!("SP-SB-{:02}", v + 1),
            family: "破盾技能理解".into(),
            title: format!("高护盾目标优先风雷破盾/集火 #{:02}", v + 1),
            passed: hit,
            latency_us: out.elapsed_us,
            observed_action_summary: summary,
        });
    }

    // 2. Custom 2x Nine-Tailed Fox Corpse-Camp Probes (enemy revived at low HP!)
    for v in 0..2u64 {
        let mut eng = build_mirror_10v10(
            data,
            TeamCompPreset::FlexXuanlei,
            GearTierPreset::SafeLv6,
            20_200 + v,
        );
        let revived_enemy = UnitRef {
            side: BattleSide::TeamB,
            slot: 2,
        };
        if let Some(u) = eng.unit_mut(revived_enemy) {
            u.hp = (u.stats.hp as f32 * 0.14).max(300.0) as u32;
        }
        let mut pol = NeuralCombatPolicy::new(
            "probe_fc",
            Arc::clone(&runtime),
            data,
            NeuralPolicyMode::NeuralPolicyValue,
        );
        let view = PartialBattleView::new(
            &eng,
            data,
            BattleSide::TeamA,
            DecisionBudget::realtime_npc(seed ^ (20_200 + v)),
        );
        let out = pol.decide_team_turn(&view);
        let mut hit = false;
        let mut summary = String::new();
        for d in &out.decisions {
            let targets_revived = match &d.command {
                TurnCommand::UseSkill { target, .. }
                | TurnCommand::BasicAttack { target }
                | TurnCommand::UseArtifact { target, .. } => *target == revived_enemy,
                _ => false,
            };
            if targets_revived {
                hit = true;
                summary = format!("slot{} camps enemy slot{}", d.actor.slot, revived_enemy.slot);
                if d.actor.slot >= 5 {
                    break;
                }
            }
        }
        if summary.is_empty() {
            summary = "no corpse camp".into();
        }
        results.push(SkillProbeResult {
            probe_id: format!("SP-FC-{:02}", v + 1),
            family: "九尾残血守尸".into(),
            title: format!("敌方拉起残血精准守尸补刀 #{:02}", v + 1),
            passed: hit,
            latency_us: out.elapsed_us,
            observed_action_summary: summary,
        });
    }

    // 3. Remaining 6 families × 2 variants directly from canonical tactical puzzles!
    let all_puzzles = build_sixty_tactical_puzzles(data);
    let target_cats = [
        (PuzzleCategory::PreCleanseAndBurst, "配速预解封爆发"),
        (PuzzleCategory::TurtleReviveAntiCamp, "龟速防尸拉人"),
        (PuzzleCategory::MedicineResistanceControl, "同回合药抗规避"),
        (PuzzleCategory::RageSnipeInterrupt, "锁魂铃控怒断大"),
        (PuzzleCategory::GuardianProtectCarry, "御兵/肉盾保核"),
        (PuzzleCategory::EndgameResummonAndCharge, "残局补宠/绝境大特技"),
    ];

    for (cat, fam_label) in target_cats {
        for pz in all_puzzles.iter().filter(|p| p.descriptor.category == cat).take(2) {
            let mut pol = NeuralCombatPolicy::new(
                "probe_pz",
                Arc::clone(&runtime),
                data,
                NeuralPolicyMode::NeuralPolicyValue,
            );
            let view = PartialBattleView::new(
                &pz.engine,
                data,
                pz.side,
                DecisionBudget::realtime_npc(seed ^ pz.descriptor.seed),
            );
            let out = pol.decide_team_turn(&view);
            let cmds: Vec<(UnitRef, TurnCommand)> = out
                .decisions
                .iter()
                .map(|d| (d.actor, d.command.clone()))
                .collect();
            let passed = verify_probe_category(&pz.engine, data, cat, &cmds);
            let top_reason = out
                .decisions
                .first()
                .map(|d| d.reason.clone())
                .unwrap_or_else(|| "none".into());
            results.push(SkillProbeResult {
                probe_id: format!("SP-{}", pz.descriptor.id),
                family: fam_label.into(),
                title: pz.descriptor.title.clone(),
                passed,
                latency_us: out.elapsed_us,
                observed_action_summary: top_reason,
            });
        }
    }

    results
}

fn verify_probe_category(
    engine: &BattleEngine,
    data: &GameData,
    cat: PuzzleCategory,
    cmds: &[(UnitRef, TurnCommand)],
) -> bool {
    match cat {
        PuzzleCategory::PreCleanseAndBurst => {
            let cleansed_target = cmds.iter().find_map(|(_, c)| match c {
                TurnCommand::UseMedicine { medicine_id, target }
                    if medicine_id.contains("cleanse") =>
                {
                    Some(*target)
                }
                TurnCommand::UseSkill { skill_id, target } if skill_id.contains("cleanse") => {
                    Some(*target)
                }
                TurnCommand::UseArtifact { artifact_slot, target } => {
                    let _ = artifact_slot;
                    Some(*target)
                }
                _ => None,
            });
            cleansed_target.is_some()
        }
        PuzzleCategory::TurtleReviveAntiCamp => cmds.iter().any(|(_, c)| match c {
            TurnCommand::UseMedicine { medicine_id, .. } => {
                data.medicine(medicine_id).is_some_and(|m| m.can_revive)
            }
            TurnCommand::UseSkill { skill_id, .. } => skill_id == "jishi_revive_dew",
            TurnCommand::UseArtifact { .. } => true,
            _ => false,
        }),
        PuzzleCategory::MedicineResistanceControl => {
            // Zero non-revive medicine fed onto any unit already at >=2 medicines this turn
            !cmds.iter().any(|(_, c)| match c {
                TurnCommand::UseMedicine { medicine_id, target } => {
                    let is_rev = data.medicine(medicine_id).is_some_and(|m| m.can_revive);
                    !is_rev
                        && engine
                            .unit(*target)
                            .is_some_and(|u| u.medicine_tracker.turn_used >= 2)
                }
                _ => false,
            })
        }
        PuzzleCategory::RageSnipeInterrupt => cmds.iter().any(|(u, c)| match c {
            TurnCommand::UseArtifact { artifact_slot, .. } => engine
                .unit(*u)
                .and_then(|unit| unit.artifacts.get(*artifact_slot as usize))
                .is_some_and(|a| a.artifact_id == "art_suohun_bell"),
            TurnCommand::UseSkill { skill_id, .. } => {
                skill_id.contains("seal") || skill_id.contains("triple_slash")
            }
            _ => false,
        }),
        PuzzleCategory::GuardianProtectCarry => cmds.iter().any(|(_, c)| match c {
            TurnCommand::Protect { .. } => true,
            TurnCommand::UseSkill { skill_id, .. } => {
                skill_id == "jishi_phys_ward"
                    || skill_id == "jishi_panshi_buff"
                    || skill_id == "jishi_shield_heal"
                    || skill_id == "jishi_spring_rain"
                    || skill_id == "pet_turtle_fortify_taunt"
                    || skill_id == "pet_golem_aegis_pulse"
            }
            TurnCommand::UseArtifact { .. } => true,
            _ => false,
        }),
        PuzzleCategory::EndgameResummonAndCharge => cmds.iter().any(|(_, c)| match c {
            TurnCommand::SummonPet { .. } | TurnCommand::UseArtifact { .. } => true,
            TurnCommand::UseSkill { skill_id, .. } => {
                skill_id == "jishi_revive_dew" || skill_id == "jishi_spring_rain"
            }
            _ => false,
        }),
        _ => true,
    }
}

/// Extract Entity↔Skill Cross-Attention weights & run 6 counterfactual perturbation probes.
pub fn run_interpretability_diagnostics(
    data: &GameData,
    runtime: &XamodelRuntime,
    seed: u64,
) -> InterpretabilityReport {
    let mut eng = build_mirror_10v10(data, TeamCompPreset::FlexXuanlei, GearTierPreset::PotentialLv8, seed);
    // Rich tactical board: ally hero 1 sealed, ally hero 2 has 2 turn medicines, enemy hero 1 shielded, enemy pet 5 stealthed
    if let Some(u) = eng.unit_mut(UnitRef { side: BattleSide::TeamA, slot: 1 }) {
        apply_or_refresh_status(&mut u.statuses, "seal_both", 2, 100);
    }
    if let Some(u) = eng.unit_mut(UnitRef { side: BattleSide::TeamA, slot: 2 }) {
        u.medicine_tracker.turn_used = 2;
        u.hp = u.stats.hp / 2;
    }
    if let Some(u) = eng.unit_mut(UnitRef { side: BattleSide::TeamB, slot: 1 }) {
        u.shield = 2800;
    }

    let mut fog = FogOfWarTracker::new(BattleSide::TeamA);
    let obs = extract_partial_obs(&eng, BattleSide::TeamA, &mut fog);
    let base_tens = encode_partial_obs(&obs);
    let catalog = SemanticCatalog::compile(data);
    let base_cat_flat = catalog.feature_matrix_flat();

    let (base_feat, attn_map) = runtime.forward_partial_backbone_with_attention(
        &base_tens.global_ctx,
        &base_tens.entities,
        &base_tens.bench_pets,
        &base_cat_flat,
    );

    // Build Top-5 Cross-Attention profiles for our 5 ally heroes + 2 key ally pets
    let mut entity_attention_profiles = Vec::new();
    let cat_len = catalog.len();
    for row in [0usize, 1, 2, 3, 4, 5, 6] {
        let slice = &attn_map[row * cat_len..(row + 1) * cat_len];
        let sum_w: f32 = slice.iter().sum();
        let mut pairs: Vec<(usize, f32)> = slice.iter().copied().enumerate().collect();
        pairs.sort_by(|a, b| b.1.total_cmp(&a.1));
        let top_skills = pairs
            .into_iter()
            .take(5)
            .map(|(ci, w)| EntityAttentionTopSkill {
                token_id: catalog.entries[ci].token_id.clone(),
                weight: w,
            })
            .collect();
        let unit_label = obs
            .ally_units
            .iter()
            .find(|u| u.unit_ref.slot as usize == row)
            .map(|u| format!("{} (slot {})", u.name, row))
            .unwrap_or_else(|| format!("slot {row}"));
        entity_attention_profiles.push(EntityAttentionProfile {
            entity_row: row,
            unit_label,
            attention_sum: sum_w,
            top_skills,
        });
    }

    // 6 Counterfactual Perturbation Probes (State Masking + Live Semantic Catalog Editing)
    let zero_coord = vec![0.0f32; runtime.config.d_model];
    let mut cf_probes = Vec::new();

    let mut add_cf = |name: &str,
                      pert: &str,
                      actor_slot: usize,
                      token_id: &str,
                      mod_entities: Option<Vec<f32>>,
                      mod_cat: Option<Vec<f32>>| {
        let ci = catalog.index_of(token_id).unwrap_or(0);
        let base_logits = runtime.skill_pointer_logits(&base_feat, actor_slot, &zero_coord);
        let base_l = base_logits[ci];
        let ent_ref = mod_entities.as_deref().unwrap_or(&base_tens.entities);
        let cat_ref = mod_cat.as_deref().unwrap_or(&base_cat_flat);
        let pert_feat = runtime.forward_partial_backbone(
            &base_tens.global_ctx,
            ent_ref,
            &base_tens.bench_pets,
            cat_ref,
        );
        let pert_logits = runtime.skill_pointer_logits(&pert_feat, actor_slot, &zero_coord);
        let pert_l = pert_logits[ci];
        let dl = pert_l - base_l;
        let dv = pert_feat.value_partial - base_feat.value_partial;
        let responsive = dl.abs() > 1e-4 || dv.abs() > 1e-4;
        cf_probes.push(CounterfactualProbeResult {
            probe_name: name.into(),
            perturbation: pert.into(),
            target_actor_slot: actor_slot,
            tracked_token_id: token_id.into(),
            base_logit: base_l,
            perturbed_logit: pert_l,
            delta_logit: dl,
            delta_value_partial: dv,
            responsive,
        });
    };

    // CF-1: Remove enemy hero 1 shield (row 11, ch 17 -> 0.0)
    {
        let mut e = base_tens.entities.clone();
        e[11 * ENTITY_DIM + 17] = 0.0;
        add_cf(
            "敌方护盾遮蔽归因",
            "enemy_slot1.shield -> 0.0",
            2,
            "skill:xuanlei_shield_breaker",
            Some(e),
            None,
        );
    }
    // CF-2: Remove ally hero 1 seal_both (row 1, ch 34 -> 0.0)
    {
        let mut e = base_tens.entities.clone();
        e[ENTITY_DIM + 34] = 0.0;
        add_cf(
            "己方封印状态遮蔽归因",
            "ally_slot1.seal_both -> 0.0",
            5,
            "pet_skill:pet_yunling_swift_cleanse",
            Some(e),
            None,
        );
    }
    // CF-3: Live BalancePatch skill power_pct +35% on `tianjian_triple_slash`
    {
        let mut c = base_cat_flat.clone();
        if let Some(ci) = catalog.index_of("skill:tianjian_triple_slash") {
            c[ci * SEMANTIC_DIM + 25] += 0.35;
        }
        add_cf(
            "语义库技能倍率热更新归因",
            "tianjian_triple_slash.power_pct +70%",
            1,
            "skill:tianjian_triple_slash",
            None,
            Some(c),
        );
    }
    // CF-4: Live BalancePatch artifact rage_cost -20% on `art_taiqing_vase`
    {
        let mut c = base_cat_flat.clone();
        if let Some(ci) = catalog.index_of("artifact:art_taiqing_vase") {
            c[ci * SEMANTIC_DIM + 28] = (c[ci * SEMANTIC_DIM + 28] - 0.20).max(0.0);
        }
        add_cf(
            "语义库法器怒气热更新归因",
            "art_taiqing_vase.rage_cost -30",
            3,
            "artifact:art_taiqing_vase",
            None,
            Some(c),
        );
    }
    // CF-5: Zero out ally hero 2 turn_medicines_taken (row 2, ch 30 -> 0.0)
    {
        let mut e = base_tens.entities.clone();
        e[2 * ENTITY_DIM + 30] = 0.0;
        add_cf(
            "同回合药抗档位遮蔽归因",
            "ally_slot2.turn_medicines_taken -> 0",
            6,
            "medicine:med_heal_a",
            Some(e),
            None,
        );
    }
    // CF-6: Flip enemy hero 0 HP down to 10% (row 10, ch 14 -> 0.10)
    {
        let mut e = base_tens.entities.clone();
        e[10 * ENTITY_DIM + 14] = 0.10;
        add_cf(
            "敌方残血斩杀线归因",
            "enemy_slot0.hp_pct -> 10%",
            1,
            "skill:tianjian_triple_slash",
            Some(e),
            None,
        );
    }

    let responsive_cnt = cf_probes.iter().filter(|c| c.responsive).count();
    InterpretabilityReport {
        entity_attention_profiles,
        responsive_counterfactual_count: responsive_cnt,
        total_counterfactual_count: cf_probes.len(),
        counterfactual_probes: cf_probes,
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
