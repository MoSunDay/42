//! Todo #22 acceptance gate: 7×7 XianTier real `BattleEngine` 10v10 combat matrix
//! (`>= 9,800` battles) and 10-epoch 1,000-player macro economy steady-state calibration.

use std::path::Path;

use game_data::GameData;
use sim_bench::{format_challenge_tier_bench_markdown, run_challenge_tier_full_bench};

#[test]
fn xiantier_7x7_9800_battle_matrix_and_10_epoch_economy_meet_all_redlines() {
    let data = GameData::load_embedded().expect("embedded game data");
    let report = run_challenge_tier_full_bench(&data, 200, 2026_1214);
    let md = format_challenge_tier_bench_markdown(&report);

    if std::env::var("WRITE_XIANTIER_BENCH_REPORT").ok().as_deref() == Some("1") {
        let out_path = std::env::var("XIANTIER_BENCH_REPORT_OUT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| {
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../target/sim_reports/xiantier_sim_bench_report.md")
            });
        if let Some(parent) = out_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(&out_path, &md).expect("write xiantier_sim_bench_report.md");
    }

    assert_eq!(report.total_battles, 9_800, "must run full 7x7x200 = 9,800 battles");
    assert!(
        report.combat_redlines_passed,
        "combat calibration redlines failed:
{}",
        md.split("## 4.").next().unwrap_or(&md)
    );
    assert!(
        report.economy.economy_guardrails_passed,
        "10-epoch economy guardrails failed: {:?}",
        report.economy
    );
    assert!(report.all_gates_passed);
}
