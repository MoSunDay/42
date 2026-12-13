use std::fs;
use std::path::PathBuf;

use game_data::GameData;
use xianarena::balance::advisor::{
    load_archive_history, run_full_balance_diagnostic, BalanceReportConfig,
};
use xianarena::balance::patch::{apply_balance_patch, load_patch_from_file, BalancePatch};
use xianarena::loadout::GearTierPreset;

#[test]
fn full_balance_diagnostic_generates_recommendations_valid_patch_offline_html_and_history() {
    let data = GameData::load_embedded().unwrap();
    let patch_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("patches")
        .join("liufeng_speed_nerf.toml");
    let sample_patch = load_patch_from_file(&patch_path).expect("load example patch");

    let work_root = std::env::temp_dir().join("xianarena_test_advisor_runs");
    let _ = fs::remove_dir_all(&work_root);
    let out1 = work_root.join("run_v1");
    let out2 = work_root.join("run_v2");

    let mut cfg = BalanceReportConfig::default();
    cfg.sensitivity.tiers = vec![GearTierPreset::SafeLv6];
    cfg.sensitivity.perturb_pcts = vec![8.0, 16.0];
    cfg.sensitivity.speed_deltas_team = vec![-30, 0, 30];
    cfg.sensitivity.speed_deltas_sealer = vec![-20, 0, 20];
    cfg.sensitivity.run_class_matrix = false;
    cfg.sensitivity.battles_per_point = 16;
    cfg.sensitivity.seed = 2026_8100;

    cfg.meta.tier = GearTierPreset::SafeLv6;
    cfg.meta.generations = 1;
    cfg.meta.offspring_per_gen = 4;
    cfg.meta.evo_battles_per_anchor = 4;
    cfg.meta.top_k = 4;
    cfg.meta.rr_battles_per_pair = 6;
    cfg.meta.seed = 2026_8200;

    cfg.candidate_patches = vec![sample_patch];
    cfg.ab_battles = 16;
    cfg.run_id_override = Some("test_run_v1".into());

    // Run 1: generate full bundle + archive index
    let bundle1 = run_full_balance_diagnostic(&data, &cfg, Some(&work_root))
        .expect("full diagnostic run 1 must succeed");
    assert!(!bundle1.recommendations.is_empty());
    assert!((0.0..=100.0).contains(&bundle1.health_score));

    // Suggested patch TOML must round-trip and pass strict redline validation!
    let parsed_patch: BalancePatch =
        toml::from_str(&bundle1.suggested_patch_toml).expect("suggested patch must be valid TOML");
    let applied = apply_balance_patch(&data, &parsed_patch, true)
        .expect("suggested patch must pass strict GameData redlines");
    assert!(applied.redlines_passed);

    let paths1 = bundle1
        .write_bundle(&out1, Some(&work_root))
        .expect("write bundle 1");
    assert!(paths1.md_path.exists());
    assert!(paths1.json_path.exists());
    assert!(paths1.html_path.exists());
    assert!(paths1.patch_toml_path.exists());
    assert!(paths1.meta_json_path.exists());
    assert!(paths1.archive_index_path.as_ref().unwrap().exists());

    // Verify zero external CDN links & all inline SVG visualizations present
    let html1 = fs::read_to_string(&paths1.html_path).unwrap();
    assert!(!html1.contains("https://"), "HTML must have zero external HTTPS links");
    assert!(!html1.contains("<script src="), "HTML must have zero external scripts");
    assert!(!html1.contains("<link "), "HTML must have zero external stylesheets");
    assert!(html1.contains("<svg"), "HTML must contain inline SVG charts");
    assert!(html1.contains("test_run_v1"));
    assert!(html1.contains("liufeng_speed_nerf"));
    assert!(html1.contains("TuningAdvisor"));

    // Run 2: verify history automatically picks up run 1 and archives run 2
    cfg.run_id_override = Some("test_run_v2".into());
    let bundle2 = run_full_balance_diagnostic(&data, &cfg, Some(&work_root))
        .expect("full diagnostic run 2 must succeed");
    assert_eq!(bundle2.history.len(), 1);
    assert_eq!(bundle2.history[0].run_id, "test_run_v1");
    let html2 = bundle2.render_html();
    assert!(html2.contains("test_run_v1"));
    bundle2.write_bundle(&out2, Some(&work_root)).unwrap();

    let final_history = load_archive_history(&work_root);
    assert_eq!(final_history.len(), 2);

    let _ = fs::remove_dir_all(&work_root);
}
