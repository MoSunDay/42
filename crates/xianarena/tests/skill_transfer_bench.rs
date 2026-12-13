use std::path::{Path, PathBuf};
use std::process::Command;

use game_data::GameData;
use xianarena::ml::run_skill_and_patch_transfer_benchmark;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

#[test]
fn skill_mechanics_probes_unseen_patch_transfer_and_interpretability_pass() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let root = workspace_root();
    let model_path = root.join("data/models/pretrained_v1/model_fp32.xamodel");
    assert!(
        model_path.exists(),
        "missing pretrained model at {}",
        model_path.display()
    );

    // 1. Run 16-probe Skill Mechanics Suite + 4 unseen ±15% BalancePatches + Interpretability
    //    Use multiples of 8 battles (4 mirror pairs = 1 full cycle of all 4 comps) for balanced CRN!
    let battles_per_patch = if cfg!(debug_assertions) { 16usize } else { 32usize };
    let rep = run_skill_and_patch_transfer_benchmark(&data, &model_path, battles_per_patch, 20262020)
        .expect("skill & patch transfer benchmark");

    println!("{}", rep.render_markdown());

    // Gate A: Core human+pet mechanics probes >= 85%
    assert_eq!(rep.total_probes, 16);
    assert!(
        rep.probe_pass_rate_pct >= 85.0,
        "core human+pet skill probe pass rate must be >= 85%, got {:.2}% ({}/{})",
        rep.probe_pass_rate_pct,
        rep.probes_passed,
        rep.total_probes
    );

    // Gate B: Stable winrate advantage over Legacy UtilityAI across all 4 unseen ±15% patches
    assert_eq!(rep.patch_transfers.len(), 4);
    assert!(
        rep.mean_unseen_patch_winrate_pct >= 62.0,
        "mean unseen ±15% patch winrate vs Legacy must stay >= 62%, got {:.2}%",
        rep.mean_unseen_patch_winrate_pct
    );
    let min_patch_floor = if cfg!(debug_assertions) { 50.0 } else { 55.0 };
    assert!(
        rep.min_unseen_patch_winrate_pct >= min_patch_floor,
        "minimum single unseen patch winrate vs Legacy must stay >= {min_patch_floor:.1}%, got {:.2}%",
        rep.min_unseen_patch_winrate_pct
    );

    // Gate C: Entity↔Skill attention normalization & 100% counterfactual attribution responsiveness
    assert_eq!(rep.interpretability.entity_attention_profiles.len(), 7);
    for prof in &rep.interpretability.entity_attention_profiles {
        assert!(
            (prof.attention_sum - 1.0).abs() < 1e-3,
            "attention weights for entity {} must sum to 1.0, got {}",
            prof.entity_row,
            prof.attention_sum
        );
        assert_eq!(prof.top_skills.len(), 5);
    }
    assert_eq!(
        rep.interpretability.responsive_counterfactual_count,
        rep.interpretability.total_counterfactual_count,
        "all 6 counterfactual probes must produce measurable attribution shifts"
    );

    // Gate D: Python Semantic-Token vs Blind-ID Zero-Shot & Few-Shot Transfer Ablation (temp dir)
    let py_script = root.join("ml/combat_model/patch_transfer.py");
    assert!(py_script.exists(), "missing {}", py_script.display());
    let out_dir = std::env::temp_dir().join("xianarena_skill_transfer_test");
    let _ = std::fs::remove_dir_all(&out_dir);
    let output = Command::new("python3")
        .arg(&py_script)
        .arg("--model")
        .arg(&model_path)
        .arg("--tensors")
        .arg(root.join("data/tensors/teacher_mcts_512_v1"))
        .arg("--out")
        .arg(&out_dir)
        .arg("--steps")
        .arg(if cfg!(debug_assertions) { "16" } else { "40" })
        .output()
        .expect("execute patch_transfer.py");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    println!("[Python Few-Shot Ablation]\n{stdout}\n{stderr}");
    assert!(
        output.status.success(),
        "patch_transfer.py failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );

    let ablation_json: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(out_dir.join("few_shot_ablation.json"))
            .expect("read few_shot_ablation.json"),
    )
    .expect("parse few_shot_ablation.json");
    let _ = std::fs::remove_dir_all(&out_dir);
    let zs_gain = ablation_json["zero_shot_joint_acc_gain_pct"]
        .as_f64()
        .unwrap_or(0.0);
    let zs_loss_red = ablation_json["zero_shot_loss_reduction"]
        .as_f64()
        .unwrap_or(0.0);
    assert!(
        zs_gain > 15.0 && zs_loss_red > 0.5,
        "Semantic-Token architecture must decisively outperform Blind-ID zero-shot (got acc gain {zs_gain:+.2}%, loss red {zs_loss_red:+.4})"
    );
}
