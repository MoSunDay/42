//! Acceptance test for `agent-fleet` 6-persona x 10-agent (= 60 fresh wanderers) automated
//! 8-chapter 28-step graduation + PII-free cold-start trajectory generation & governance export.

use std::path::Path;
use std::process::Command;

use agent_fleet::guide_cold_start::run_six_persona_cold_start_batch;
use agent_fleet::guide_personas::ALL_SIX_GUIDE_PERSONAS;

#[test]
fn six_newbie_personas_ten_agents_each_achieve_100_pct_graduation_and_clean_dataset_export() {
    let tmp_dir = std::env::temp_dir().join("xianguide_fleet_cold_start_e2e");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let raw_dir = tmp_dir.join("raw");
    let release_dir = tmp_dir.join("release");

    let summary = run_six_persona_cold_start_batch(10, Some(&raw_dir))
        .expect("run 6 personas x 10 fresh wanderers = 60 graduations");

    assert_eq!(summary.total_agents, 60);
    assert_eq!(summary.graduated_agents, 60, "100% graduation required with zero soft-locks");
    assert_eq!(summary.per_persona_graduated.len(), ALL_SIX_GUIDE_PERSONAS.len());
    for (tag, &cnt) in &summary.per_persona_graduated {
        assert_eq!(cnt, 10, "persona {tag} must graduate 10/10 agents");
    }
    assert_eq!(summary.sects_covered.len(), 4, "must cover all 4 sects");
    assert_eq!(summary.life_professions_covered.len(), 4, "must cover all 4 life skills");
    assert_eq!(summary.total_macro_records, 60 * 28);
    assert!(summary.total_combat_records >= 120, "must capture real XianArena v1 drill turns");
    assert!(summary.total_quiz_retries >= 1, "curious_newbie should produce realistic quiz retries");

    // Pipe raw cold-start JSONLs straight through Python governance toolchain (`export_guide_dataset.py`)
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let out = Command::new("python3")
        .arg(repo_root.join("scripts/export_guide_dataset.py"))
        .arg("--out-dir")
        .arg(&release_dir)
        .arg("--version")
        .arg("v1.0.0-cold-start")
        .arg("--macro-jsonl")
        .arg(raw_dir.join("macro_cold_start.jsonl"))
        .arg("--combat-jsonl")
        .arg(raw_dir.join("combat_cold_start.jsonl"))
        .output()
        .expect("run scripts/export_guide_dataset.py on cold-start batch");
    assert!(
        out.status.success(),
        "governance export failed!\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let manifest_raw = std::fs::read_to_string(release_dir.join("dataset_manifest.json")).unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&manifest_raw).unwrap();
    assert_eq!(manifest["pii_verified_clean"], true);
    assert_eq!(manifest["leakage_checks"]["macro"]["leakage_free"], true);
    assert_eq!(manifest["leakage_checks"]["combat"]["leakage_free"], true);
    assert_eq!(manifest["leakage_checks"]["cross_modality"]["aligned"], true);
    assert_eq!(manifest["cleaning_reports"]["macro"]["blind_skip_dropped"], 0);
    assert_eq!(manifest["cleaning_reports"]["macro"]["kept_count"], 60 * 28);
    assert_eq!(
        manifest["health_metrics"]["macro_source_distribution"]["agent_fleet_persona"],
        60 * 28
    );

    if let Ok(keep_dir) = std::env::var("XIANGUIDE_COLD_START_OUT") {
        let dst = Path::new(&keep_dir);
        let _ = std::fs::create_dir_all(dst);
        std::fs::copy(raw_dir.join("macro_cold_start.jsonl"), dst.join("macro_cold_start.jsonl")).unwrap();
        std::fs::copy(raw_dir.join("combat_cold_start.jsonl"), dst.join("combat_cold_start.jsonl")).unwrap();
    }
    let _ = std::fs::remove_dir_all(&tmp_dir);
}
