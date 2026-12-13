use std::path::{Path, PathBuf};
use std::sync::Arc;

use game_ai::{BattlePolicy, DecisionBudget, PartialBattleView, UtilityBattlePolicy};
use game_core::battle::{BattleEngine, BattleInitState};
use game_data::GameData;
use rayon::prelude::*;
use shared_proto::{BattleContext, BattleSide, UnitRef};
use xianarena::loadout::{build_hero_loadout, GearTierPreset, TeamCompPreset};
use xianarena::ml::{
    encode_partial_obs, NeuralCombatPolicy, NeuralPolicyMode, SemanticCatalog, XamodelRuntime,
};
use xianarena::dataset::schema::{extract_partial_obs, FogOfWarTracker};
use xianarena::search::evaluate_puzzle_suite_with_factory;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn build_mirror_10v10(
    data: &GameData,
    comp: TeamCompPreset,
    tier: GearTierPreset,
    seed: u64,
    battle_id: u64,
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
        battle_id,
        BattleContext::GuildWar {
            war_epoch: 1,
            map_id: "M08".to_string(),
        },
        seed,
        units,
    );
    init.max_turns = 28;
    BattleEngine::new(init, data).unwrap()
}

fn run_single_match(
    data: &GameData,
    comp: TeamCompPreset,
    seed: u64,
    neural_side: BattleSide,
    runtime: Arc<XamodelRuntime>,
    mode: NeuralPolicyMode,
    prior_blend: f32,
) -> (f64, u64) {
    let mut engine = build_mirror_10v10(data, comp, GearTierPreset::SafeLv6, seed, seed);
    let mut neural = NeuralCombatPolicy::new("v1_sl", runtime, data, mode)
        .with_prior_blend(prior_blend);
    let mut legacy = UtilityBattlePolicy::legacy_guild_war();

    let mut total_neural_us = 0u64;
    let mut neural_turns = 0u64;
    let mut scratch = Vec::with_capacity(64);
    let mut final_winner = None;

    while !engine.is_finished() {
        let b_a = DecisionBudget::realtime_npc(seed ^ (engine.turn() as u64 * 13));
        let b_b = DecisionBudget::realtime_npc(seed ^ (engine.turn() as u64 * 29 + 7));
        let out_a = {
            let v = PartialBattleView::new(&engine, data, BattleSide::TeamA, b_a);
            if neural_side == BattleSide::TeamA {
                let o = neural.decide_team_turn(&v);
                total_neural_us += o.elapsed_us;
                neural_turns += 1;
                o
            } else {
                legacy.decide_team_turn(&v)
            }
        };
        let out_b = {
            let v = PartialBattleView::new(&engine, data, BattleSide::TeamB, b_b);
            if neural_side == BattleSide::TeamB {
                let o = neural.decide_team_turn(&v);
                total_neural_us += o.elapsed_us;
                neural_turns += 1;
                o
            } else {
                legacy.decide_team_turn(&v)
            }
        };
        for dec in out_a.decisions {
            let _ = engine.submit_command(dec.actor, dec.command);
        }
        for dec in out_b.decisions {
            let _ = engine.submit_command(dec.actor, dec.command);
        }
        let summary = engine.resolve_turn_headless(data, &mut scratch).unwrap();
        if summary.finished {
            final_winner = summary.winner;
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
    (score, total_neural_us / neural_turns.max(1))
}

#[test]
fn pretrained_v1_sl_loads_all_quants_and_beats_legacy_and_calibrated_baselines() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let root = workspace_root();
    let model_dir = root.join("data/models/pretrained_v1");
    let fp32_path = model_dir.join("model_fp32.xamodel");
    let fp16_path = model_dir.join("model_fp16.xamodel");
    let int8_path = model_dir.join("model_int8.xamodel");
    assert!(fp32_path.exists(), "missing pretrained model: {}", fp32_path.display());

    // 1. Verify FP32 / FP16 / INT8 XAMODEL1 load & numerical consistency in pure Rust
    let rt_fp32 = Arc::new(XamodelRuntime::load(&fp32_path).expect("load fp32 xamodel"));
    let rt_fp16 = XamodelRuntime::load(&fp16_path).expect("load fp16 xamodel");
    let rt_int8 = XamodelRuntime::load(&int8_path).expect("load int8 xamodel");

    let sample_eng = build_mirror_10v10(&data, TeamCompPreset::FlexTianjian, GearTierPreset::SafeLv6, 1901, 1901);
    let mut fog = FogOfWarTracker::new(BattleSide::TeamA);
    let obs = extract_partial_obs(&sample_eng, BattleSide::TeamA, &mut fog);
    let tens = encode_partial_obs(&obs);
    let cat_flat = SemanticCatalog::compile(&data).feature_matrix_flat();

    let f32_out = rt_fp32.forward_partial_backbone(&tens.global_ctx, &tens.entities, &tens.bench_pets, &cat_flat);
    let f16_out = rt_fp16.forward_partial_backbone(&tens.global_ctx, &tens.entities, &tens.bench_pets, &cat_flat);
    let i8_out = rt_int8.forward_partial_backbone(&tens.global_ctx, &tens.entities, &tens.bench_pets, &cat_flat);
    assert!((f32_out.value_partial - f16_out.value_partial).abs() < 0.02);
    assert!((f32_out.value_partial - i8_out.value_partial).abs() < 0.15);

    // 2. Verify held-out Test split (`split_ids == 2`) mechanics comprehension metrics in pretrain_report.json
    let report_json_path = model_dir.join("pretrain_report.json");
    assert!(
        report_json_path.exists(),
        "missing pretrain_report.json at {}",
        report_json_path.display()
    );
    let rep_val: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(&report_json_path).expect("read pretrain_report.json"),
    )
    .expect("parse pretrain_report.json");
    let test_m = &rep_val["heldout_test_mcts"];
    let spd_acc = test_m["spd_order_pairwise_acc"].as_f64().unwrap_or(0.0);
    let spd_cross = test_m["spd_order_cross_team_acc"].as_f64().unwrap_or(0.0);
    let kill_acc = test_m["kill_acc"].as_f64().unwrap_or(0.0);
    let v_omni_sign = test_m["value_omni_sign_acc"].as_f64().unwrap_or(0.0);
    let skill_top3 = test_m["skill_top3_acc"].as_f64().unwrap_or(0.0);
    println!(
        "[Held-out Test Mechanics] spd_order={:.1}% (cross-fog={:.1}%) | kill_acc={:.1}% | v_omni_sign={:.1}% | skill_top3={:.1}%",
        spd_acc * 100.0,
        spd_cross * 100.0,
        kill_acc * 100.0,
        v_omni_sign * 100.0,
        skill_top3 * 100.0,
    );
    assert!(spd_acc >= 0.85, "20-unit speed-order accuracy must be >= 85%, got {:.1}%", spd_acc * 100.0);
    assert!(spd_cross >= 0.85, "cross-team fog speed-order accuracy must be >= 85%, got {:.1}%", spd_cross * 100.0);
    assert!(kill_acc >= 0.70, "kill/lethal accuracy must be >= 70%, got {:.1}%", kill_acc * 100.0);
    assert!(v_omni_sign >= 0.85, "CTDE V_omni sign accuracy must be >= 85%, got {:.1}%", v_omni_sign * 100.0);
    assert!(skill_top3 >= 0.85, "skill Top-3 distillation accuracy must be >= 85%, got {:.1}%", skill_top3 * 100.0);

    // 3. Evaluate DirectAr, NeuralMacroRerank, and NeuralPolicyValue in 10v10 Mirror CRN vs Legacy UtilityAI!
    let comps = [
        TeamCompPreset::FlexLingxu,
        TeamCompPreset::FlexTianjian,
        TeamCompPreset::FlexXuanlei,
        TeamCompPreset::FlexJishi,
    ];
    let n_pairs = if cfg!(debug_assertions) { 16usize } else { 32usize };
    let mut pv_wr = 0.0f64;
    for (label, mode, blend) in [
        ("v1-SL DirectAr (pure neural)", NeuralPolicyMode::DirectAr, 0.0f32),
        ("v1-SL NeuralMacroRerank (pure log π_θ)", NeuralPolicyMode::NeuralMacroRerank, 0.0f32),
        ("v1-SL NeuralPolicyValue (π_θ + V_θ)", NeuralPolicyMode::NeuralPolicyValue, 0.0f32),
    ] {
        let results: Vec<(f64, u64)> = (0..n_pairs)
            .into_par_iter()
            .flat_map(|i| {
                let comp = comps[i % 4];
                let seed = 20261900 + i as u64 * 17;
                let r_a = run_single_match(&data, comp, seed, BattleSide::TeamA, Arc::clone(&rt_fp32), mode, blend);
                let r_b = run_single_match(&data, comp, seed, BattleSide::TeamB, Arc::clone(&rt_fp32), mode, blend);
                vec![r_a, r_b]
            })
            .collect();
        let total = results.len() as f64;
        let wins = results.iter().map(|r| r.0).sum::<f64>();
        let wr = wins / total * 100.0;
        let avg_us = results.iter().map(|r| r.1).sum::<u64>() / results.len() as u64;
        println!(
            "[10v10 Mirror CRN vs Legacy | {label}] WR = {wr:.2}% ({wins:.1}/{}) | avg_turn = {avg_us}us",
            results.len()
        );
        if mode == NeuralPolicyMode::NeuralPolicyValue {
            pv_wr = wr;
        }
    }
    assert!(
        pv_wr >= 65.0,
        "v1-SL NeuralPolicyValue must beat Legacy UtilityAI with >= 65% WR in 10v10 mirror CRN, got {pv_wr:.2}%"
    );

    // 4. Evaluate NeuralPolicyValue (π_θ + V_θ) on ALL 60 Tactical Endgame Puzzles!
    let rt_pz = Arc::clone(&rt_fp32);
    let data_pz = data.clone();
    let pz_limit = if cfg!(debug_assertions) { Some(24) } else { None };
    let pz_rep = evaluate_puzzle_suite_with_factory(
        &data,
        "v1-SL NeuralPolicyValue (π_θ + V_θ)",
        move || {
            Box::new(NeuralCombatPolicy::new(
                "v1_sl_pv",
                Arc::clone(&rt_pz),
                &data_pz,
                NeuralPolicyMode::NeuralPolicyValue,
            ))
        },
        pz_limit,
        20261515,
    );
    println!("\n{}", pz_rep.render_markdown());
    assert!(
        pz_rep.top1_hit_rate_pct >= 88.0,
        "v1-SL Top-1 puzzle hit rate must exceed Calibrated UtilityAI (86.67%), got {:.2}%",
        pz_rep.top1_hit_rate_pct
    );
    assert!(
        pz_rep.mean_q_loss < 0.070,
        "v1-SL mean Q-loss must beat Calibrated UtilityAI (0.0767), got {:.4}",
        pz_rep.mean_q_loss
    );
}
