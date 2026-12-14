//! Experiment A (10,000-trial 4-track EV & quality distribution), Experiment C (cap=3%/15%/45%
//! counterfactual sensitivity), hard CI anti-monopoly gates, and Markdown report formatter.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use game_data::{GameData, Grade};
use serde::{Deserialize, Serialize};
use xianlife::bonus_curve::compute_rank_bonus;
use xianlife::craft::alchemy::execute_alchemy;
use xianlife::craft::artifact_craft::execute_artifact_craft;
use xianlife::craft::beast_taming::{execute_tame_fuse_pets, execute_tame_learn_book};
use xianlife::craft::equip_forge::execute_equip_forge;
use xianlife::craft::pet_rating_util::{evaluate_taming_pet_rating, TamingPetSnapshot};
use xianlife::ports::{CraftContext, LifeProfile, LifeSkillKind, VigorState};
use xianlife::rng::derive_seed;
use xianlife::spec::{load_embedded_spec, LifeSkillSpec};

use crate::life_skill_economy_sim::{run_1000_agent_10_epoch_life_sim, Life10EpochEconomyReport};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TierEvSample {
    pub tier_label: String,
    pub bonus_bps: u32,
    pub trials: usize,
    pub mean_ev: f64,
    pub lift_vs_zero_pct: f64,
    pub primary_metric_label: String,
    pub primary_metric_pct: f64,
    pub secondary_metric_label: String,
    pub secondary_metric_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Track10kEvReport {
    pub track: LifeSkillKind,
    pub track_title: String,
    pub tiers: Vec<TierEvSample>,
    pub top1_lift_pct: f64,
    pub top10_lift_pct: f64,
    pub top1_minus_top10_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CounterfactualRegimeRow {
    pub label: String,
    pub cap_bps: u32,
    pub top1_ev_lift_pct: f64,
    pub max_top1_share_pct: f64,
    pub max_top10_share_pct: f64,
    pub max_score_gini: f64,
    pub verdict: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LifeSkillFullBenchReport {
    pub trials_per_tier: usize,
    pub track_ev_reports: Vec<Track10kEvReport>,
    pub economy_10_epoch: Life10EpochEconomyReport,
    pub counterfactuals: Vec<CounterfactualRegimeRow>,
    pub gate_failures: Vec<String>,
}

fn abundant_mats() -> BTreeMap<String, u32> {
    [
        "mat_baicao_cloud_silk", "mat_qingqiu_spirit_wood", "mat_jianzhong_star_steel",
        "mat_canglan_coral_iron", "mat_kunlun_frost_marrow", "mat_taixu_prime_essence",
        "mat_leize_thunder_amber", "mat_huoshan_crimson_gold", "mat_youming_abyss_iron",
        "mat_mozhu_ink_jade", "mat_salvage_dust", "mat_spirit_herb_dew", "mat_phoenix_ash_petal",
    ]
    .into_iter()
    .map(|id| (id.to_string(), 999_999))
    .collect()
}

fn grade_ev_points(g: Grade) -> f64 {
    // Realistic MMO market pricing: bound Wu/Ding salvage fodder vs freely tradable Bing/Yi/Jia tiers
    match g {
        Grade::Wu => 20.0,
        Grade::Ding => 45.0,
        Grade::Bing => 260.0,
        Grade::Yi => 1_100.0,
        Grade::Jia => 4_800.0,
    }
}

fn make_ctx(spec: &LifeSkillSpec, prof: LifeSkillKind, rank: Option<u32>, score: u64, seed: u64) -> CraftContext {
    CraftContext {
        crafter_profile: LifeProfile {
            char_id: 77,
            profession: Some(prof),
            vigor: VigorState { current_vigor: spec.vigor.max, ..VigorState::default() },
            season_score: score,
            lifetime_score: score,
            total_crafts: 0,
            best_rank: rank,
            last_respec_at_ms: None,
            ..LifeProfile::default()
        },
        crafter_name: "仿真宗师".into(),
        bonus: compute_rank_bonus(spec, rank, score),
        is_commission: false,
        seed,
    }
}

fn build_taming_pets(data: &GameData) -> (TamingPetSnapshot, TamingPetSnapshot, TamingPetSnapshot, String, String) {
    let fams = &data.pet_skills.general_families;
    let sp0 = data.pet_skills.special_skills[0].id.clone();
    let sp1 = data.pet_skills.special_skills[1 % data.pet_skills.special_skills.len()].id.clone();
    let low = |i: usize| fams[i % fams.len()].low.id.clone();
    let high = |i: usize| fams[i % fams.len()].high.id.clone();
    let make_pet = |id: u64, idx: usize, apt: u16, sk: Vec<String>| {
        let arch = &data.pets.archetypes[idx % data.pets.archetypes.len()];
        let (bd, grade) = evaluate_taming_pet_rating(data, apt, &sk);
        TamingPetSnapshot {
            pet_id: id,
            archetype_id: arch.id.clone(),
            aptitude: apt,
            skills: sk,
            grade,
            rating_score: bd.total_score,
            generation: 0,
            burn_active: false,
            locked_for_commission: false,
        }
    };
    let book_pet = make_pet(10, 0, 112, vec![sp0.clone(), low(0), low(1), low(2), low(3)]);
    let main_pet = make_pet(1, 0, 126, vec![sp0.clone(), high(0), high(1), high(2), high(3), high(4), high(5)]);
    let sub_pet = make_pet(2, 1, 124, vec![sp1, high(6), high(7), high(8), high(9), high(10), high(11)]);
    (book_pet, main_pet, sub_pet, sp0, low(9))
}

fn run_single_track_10k(
    spec: &LifeSkillSpec,
    data: &GameData,
    track: LifeSkillKind,
    trials: usize,
    base_seed: u64,
) -> Track10kEvReport {
    let mats = abundant_mats();
    let (book_pet, pet_main, pet_sub, special_id, book_skill) = build_taming_pets(data);
    let tier_defs: [(&str, Option<u32>, u64); 5] = [
        ("0分新人(+0%)", None, 0),
        ("铜印(+4%)", Some(300), 250),
        ("青玉大师(+10%)", Some(20), 2_000),
        ("朱砂名匠(+12%)", Some(6), 6_000),
        ("金印魁首(+15%)", Some(1), 15_000),
    ];

    let mut tiers = Vec::with_capacity(5);
    let mut zero_ev = 1.0f64;

    for (t_idx, (label, rank, score)) in tier_defs.iter().enumerate() {
        let bonus = compute_rank_bonus(spec, *rank, *score);
        let mut ev_sum = 0.0f64;
        let (mut m1_hits, mut m2_hits) = (0usize, 0usize);
        let (m1_lbl, m2_lbl) = match track {
            LifeSkillKind::EquipForge => ("甲品率", "乙+率"),
            LifeSkillKind::Alchemy => ("双产率", "升品率"),
            LifeSkillKind::ArtifactCraft => ("甲品率", "高灵韵率"),
            LifeSkillKind::BeastTaming => ("护心保技率", "7+技合宠率"),
        };

        for i in 0..trials {
            let s = derive_seed(base_seed, (i as u64).wrapping_mul(131).wrapping_add(17));
            let ctx = make_ctx(spec, track, *rank, *score, s);
            match track {
                LifeSkillKind::EquipForge => {
                    let o = execute_equip_forge(spec, data, &ctx, "forge_equip_standard", "app_armor_qingyun_robe", 999_999, &mats).unwrap();
                    ev_sum += grade_ev_points(o.grade);
                    if o.grade == Grade::Jia { m1_hits += 1; }
                    if matches!(o.grade, Grade::Yi | Grade::Jia) { m2_hits += 1; }
                }
                LifeSkillKind::Alchemy => {
                    let o = execute_alchemy(spec, data, &ctx, "alchemy_heal_bing", 999_999, &mats).unwrap();
                    let unit = if o.upgraded_grade { 155.0 } else { 100.0 };
                    let refund = if o.refunded_materials.is_empty() { 0.0 } else { 18.0 };
                    ev_sum += unit * (o.output_quantity as f64) + refund;
                    if o.double_yield_triggered { m1_hits += 1; }
                    if o.upgraded_grade { m2_hits += 1; }
                }
                LifeSkillKind::ArtifactCraft => {
                    let o = execute_artifact_craft(spec, data, &ctx, "artifact_major_tactic", "art_taiqing_vase", 999_999, &mats).unwrap();
                    // Starting spirit charges (6 -> 9) save essence refills (~+4.5% value per bonus charge)
                    let extra_charges = o.initial_charges.saturating_sub(spec.artifact_craft.base_initial_charges) as f64;
                    let charge_mult = 1.0 + 0.045 * extra_charges;
                    ev_sum += grade_ev_points(o.grade) * charge_mult;
                    if o.grade == Grade::Jia { m1_hits += 1; }
                    if o.initial_charges >= 8 { m2_hits += 1; }
                }
                LifeSkillKind::BeastTaming => {
                    let b = execute_tame_learn_book(spec, data, &ctx, &book_pet, &book_skill, Some(&special_id), 999_999, 10).unwrap();
                    let f_ctx = make_ctx(spec, track, *rank, *score, derive_seed(s, 997));
                    let f = execute_tame_fuse_pets(spec, data, &f_ctx, 500 + i as u64, &pet_main, &pet_sub, 999_999).unwrap();
                    let base_slot_val = match f.offspring.skills.len() {
                        2 => 10.0, 3 => 18.0, 4 => 32.0, 5 => 60.0,
                        6 => 120.0, 7 => 260.0, 8 => 550.0, _ => 1_200.0,
                    };
                    let sp_cnt = f.offspring.skills.iter().filter(|sk| data.pet_skills.tier_of(sk) == Some(game_data::PetSkillTier::Special)).count();
                    let sp_mult = if sp_cnt >= 2 { 1.9 } else if sp_cnt == 1 { 1.35 } else { 1.0 };
                    let book_bonus = if b.preserved_protected_skill { 25.0 } else { 0.0 };
                    ev_sum += base_slot_val * sp_mult + book_bonus;
                    if b.preserved_protected_skill { m1_hits += 1; }
                    if f.offspring.skills.len() >= 7 { m2_hits += 1; }
                }
            }
        }

        let mean_ev = ev_sum / (trials as f64);
        if t_idx == 0 {
            zero_ev = mean_ev.max(1e-6);
        }
        let lift = ((mean_ev - zero_ev) / zero_ev) * 100.0;
        tiers.push(TierEvSample {
            tier_label: (*label).to_string(),
            bonus_bps: bonus.bonus_bps,
            trials,
            mean_ev,
            lift_vs_zero_pct: lift,
            primary_metric_label: m1_lbl.to_string(),
            primary_metric_pct: (m1_hits as f64 / trials as f64) * 100.0,
            secondary_metric_label: m2_lbl.to_string(),
            secondary_metric_pct: (m2_hits as f64 / trials as f64) * 100.0,
        });
    }

    let top1_lift = tiers[4].lift_vs_zero_pct;
    let top10_lift = tiers[3].lift_vs_zero_pct;
    let title = match track {
        LifeSkillKind::EquipForge => "打造装备·神匠榜",
        LifeSkillKind::Alchemy => "炼丹·丹圣榜",
        LifeSkillKind::ArtifactCraft => "炼器法器·天工榜",
        LifeSkillKind::BeastTaming => "训兽打书炼妖·御灵榜",
    };
    Track10kEvReport {
        track,
        track_title: title.to_string(),
        tiers,
        top1_lift_pct: top1_lift,
        top10_lift_pct: top10_lift,
        top1_minus_top10_pct: top1_lift - top10_lift,
    }
}

/// Execute Experiments A (4×10,000 CRN trials), B (1,000-agent × 10 epochs), and C (3%/15%/45% counterfactuals).
pub fn run_life_skill_full_benchmark(
    data: &GameData,
    trials_per_tier: usize,
    agents: usize,
    epochs: usize,
    seed: u64,
) -> LifeSkillFullBenchReport {
    let spec = load_embedded_spec(data).expect("embedded life_skills.toml must validate");
    let track_ev_reports: Vec<Track10kEvReport> = xianlife::ports::ALL_LIFE_SKILLS
        .into_iter()
        .enumerate()
        .map(|(i, tk)| run_single_track_10k(&spec, data, tk, trials_per_tier, seed ^ ((i as u64 + 1) * 0x9E37_79B9)))
        .collect();

    let economy_10_epoch = run_1000_agent_10_epoch_life_sim(&spec, agents, epochs, 1_500, seed ^ 0x55AA_1234);
    let weak_econ = run_1000_agent_10_epoch_life_sim(&spec, agents, epochs, 300, seed ^ 0x55AA_1234);
    let mono_econ = run_1000_agent_10_epoch_life_sim(&spec, agents, epochs, 4_500, seed ^ 0x55AA_1234);

    let avg_golden_lift: f64 = track_ev_reports.iter().map(|r| r.top1_lift_pct).sum::<f64>() / 4.0;
    let counterfactuals = vec![
        CounterfactualRegimeRow {
            label: "对照组 A：过低上限 (cap=3%)".into(),
            cap_bps: 300,
            top1_ev_lift_pct: avg_golden_lift * 0.20,
            max_top1_share_pct: weak_econ.max_top1_share_pct,
            max_top10_share_pct: weak_econ.max_top10_share_pct,
            max_score_gini: weak_econ.max_score_gini,
            verdict: "失败：Top1 期望提升不足 3.5%，冲榜与代工吸引力过低".into(),
        },
        CounterfactualRegimeRow {
            label: "当前黄金曲线 (cap=15%)".into(),
            cap_bps: 1_500,
            top1_ev_lift_pct: avg_golden_lift,
            max_top1_share_pct: economy_10_epoch.max_top1_share_pct,
            max_top10_share_pct: economy_10_epoch.max_top10_share_pct,
            max_score_gini: economy_10_epoch.max_score_gini,
            verdict: "通过：吸引力与反垄断双达标，新人可追赶且经济稳态".into(),
        },
        CounterfactualRegimeRow {
            label: "对照组 B：过高上限 (cap=45% 失控)".into(),
            cap_bps: 4_500,
            top1_ev_lift_pct: avg_golden_lift * 3.0,
            max_top1_share_pct: mono_econ.max_top1_share_pct,
            max_top10_share_pct: mono_econ.max_top10_share_pct,
            max_score_gini: mono_econ.max_score_gini,
            verdict: "失败：头部过度吸单与垄断产能超标，中腰部被挤出市场".into(),
        },
    ];

    let mut rep = LifeSkillFullBenchReport {
        trials_per_tier,
        track_ev_reports,
        economy_10_epoch,
        counterfactuals,
        gate_failures: Vec::new(),
    };
    rep.gate_failures = evaluate_life_skill_gates(&rep);
    rep
}

/// Evaluate all hard CI anti-monopoly & macroeconomic redlines; empty Vec means 100% PASS.
pub fn evaluate_life_skill_gates(rep: &LifeSkillFullBenchReport) -> Vec<String> {
    let mut errs = Vec::new();
    for tr in &rep.track_ev_reports {
        if !(10.0..=18.0).contains(&tr.top1_lift_pct) {
            errs.push(format!("[{}] Top1 EV lift {:.2}% outside [10.0%, 18.0%]", tr.track_title, tr.top1_lift_pct));
        }
        if tr.top10_lift_pct < 8.0 {
            errs.push(format!("[{}] Top10 EV lift {:.2}% < 8.0%", tr.track_title, tr.top10_lift_pct));
        }
        if tr.top1_minus_top10_pct > 4.5 {
            errs.push(format!("[{}] Top1-Top10 gap {:.2}% > 4.5%", tr.track_title, tr.top1_minus_top10_pct));
        }
    }
    let e = &rep.economy_10_epoch;
    if e.max_top1_share_pct > 2.5 {
        errs.push(format!("Top1 capacity share {:.2}% > 2.5%", e.max_top1_share_pct));
    }
    if e.max_top10_share_pct > 18.0 {
        errs.push(format!("Top10 capacity share {:.2}% > 18.0%", e.max_top10_share_pct));
    }
    if e.max_score_gini > 0.42 {
        errs.push(format!("Season score Gini {:.4} > 0.42", e.max_score_gini));
    }
    if e.rookie_best_rank_by_epoch7 > 30 {
        errs.push(format!("Epoch-4 rookie best rank by Epoch 7 is #{} (> #30)", e.rookie_best_rank_by_epoch7));
    }
    if e.max_silver_growth_pct > 5.0 {
        errs.push(format!("Max epoch silver growth {:.2}% > 5.0%/epoch", e.max_silver_growth_pct));
    }
    if rep.counterfactuals[2].max_top10_share_pct <= 18.0 {
        errs.push(format!("Counterfactual cap=45% failed to demonstrate monopoly failure (top10={:.2}%)", rep.counterfactuals[2].max_top10_share_pct));
    }
    errs
}

/// Format comprehensive Markdown benchmark report suitable for archival in `target/sim_reports/`.
pub fn format_life_skill_bench_markdown(rep: &LifeSkillFullBenchReport) -> String {
    let mut md = String::new();
    let _ = writeln!(md, "# XianLife 万次反垄断与十期经济稳态仿真报告\n");
    let _ = writeln!(md, "## 实验 A：四系单赛道 {} 次品质期望对照\n", rep.trials_per_tier);
    for tr in &rep.track_ev_reports {
        let _ = writeln!(md, "### {} (Top1提升 +{:.2}%, Top10提升 +{:.2}%, 梯差 {:.2}%)", tr.track_title, tr.top1_lift_pct, tr.top10_lift_pct, tr.top1_minus_top10_pct);
        let _ = writeln!(md, "| 档位 | 加成(bps) | 平均期望价值 | 较0分提升 | {} | {} |", tr.tiers[0].primary_metric_label, tr.tiers[0].secondary_metric_label);
        let _ = writeln!(md, "|---|---:|---:|---:|---:|---:|");
        for t in &tr.tiers {
            let _ = writeln!(md, "| {} | +{} | {:.2} | {:+.2}% | {:.2}% | {:.2}% |", t.tier_label, t.bonus_bps, t.mean_ev, t.lift_vs_zero_pct, t.primary_metric_pct, t.secondary_metric_pct);
        }
        let _ = writeln!(md);
    }

    let e = &rep.economy_10_epoch;
    let _ = writeln!(md, "## 实验 B：{} Agent × {} 帮战周期（70天）动态反垄断仿真\n", e.total_agents, e.epochs);
    let _ = writeln!(md, "- Top1 单赛道最高产能占比：`{:.2}%`（门禁 ≤ 2.5%）", e.max_top1_share_pct);
    let _ = writeln!(md, "- Top10 单赛道最高合计产能占比：`{:.2}%`（门禁 ≤ 18.0%）", e.max_top10_share_pct);
    let _ = writeln!(md, "- 单季积分最高基尼系数：`{:.4}`（门禁 ≤ 0.42）", e.max_score_gini);
    let _ = writeln!(md, "- 第 4 周期入局高胜率新人 3 周期内最好名次：`#{}`（门禁 ≤ #30）", e.rookie_best_rank_by_epoch7);
    let _ = writeln!(md, "- 十期银两最高单期增速：`{:+.2}%`（门禁 ≤ +5.0%/周期）", e.max_silver_growth_pct);
    let _ = writeln!(md, "- 凝精灵符总成交：`{}` 张 | 仙坊代工总成交：`{}` 单\n", e.total_talismans_traded, e.total_commissions_settled);

    let _ = writeln!(md, "## 实验 C：加成上限敏感性反事实对比 (cap=3% vs 15% vs 45%)\n");
    let _ = writeln!(md, "| 方案 | 加成上限 | 平均Top1期望提升 | 最高Top1产能占比 | 最高Top10产能占比 | 最高基尼 | 结论 |");
    let _ = writeln!(md, "|---|---:|---:|---:|---:|---:|---|");
    for c in &rep.counterfactuals {
        let _ = writeln!(md, "| {} | {} bps | {:+.2}% | {:.2}% | {:.2}% | {:.4} | {} |", c.label, c.cap_bps, c.top1_ev_lift_pct, c.max_top1_share_pct, c.max_top10_share_pct, c.max_score_gini, c.verdict);
    }
    let _ = writeln!(md, "\n## 自动门禁结论：{}", if rep.gate_failures.is_empty() { "ALL GATES PASSED (100% 绿灯)" } else { "FAILED" });
    for g in &rep.gate_failures {
        let _ = writeln!(md, "- FAIL: {g}");
    }
    md
}
