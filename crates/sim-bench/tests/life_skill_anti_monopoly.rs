//! Hard CI anti-monopoly & 10-epoch economic stability gate test for XianLife (`sim-bench`).

use game_data::GameData;
use sim_bench::{format_life_skill_bench_markdown, run_life_skill_full_benchmark};

#[test]
fn xianlife_four_track_10k_ev_10_epoch_anti_monopoly_and_counterfactual_gates_pass() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let rep = run_life_skill_full_benchmark(&data, 10_000, 1_000, 10, 202_663);
    let md = format_life_skill_bench_markdown(&rep);
    assert!(
        rep.gate_failures.is_empty(),
        "XianLife anti-monopoly gates failed:\n{}\n\nFull Report:\n{}",
        rep.gate_failures.join("\n"),
        md
    );
    assert_eq!(rep.track_ev_reports.len(), 4);
    assert_eq!(rep.economy_10_epoch.epoch_metrics.len(), 10);
    assert!(rep.economy_10_epoch.total_talismans_traded > 0);
    assert!(rep.economy_10_epoch.total_commissions_settled > 0);
}
