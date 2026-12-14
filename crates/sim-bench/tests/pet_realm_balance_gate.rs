//! Automated Pet Progression Realm (`L01` 万灵栖境) Monte Carlo calibration gate:
//! - 10,000 hidden walking encounter rolls (step curve, 32-archetype uniformity, aptitude & skills)
//! - 2,000 hourly Bing+ guardian boss battles (1/3/5-player formed squads + bare control)
//! - 10-epoch 1,000-player pet economy steady-state & price stability verification

use game_data::GameData;
use sim_bench::{
    format_pet_realm_bench_markdown, run_pet_realm_full_benchmark, PetRealmFullBenchReport,
};

#[test]
fn pet_realm_10k_hidden_2k_hourly_and_10_epoch_economy_gates() {
    let data = GameData::load_embedded().expect("embedded GameData");
    let report: PetRealmFullBenchReport =
        run_pet_realm_full_benchmark(&data, 10_000, 2_000, 300, 1_000, 10, 2026_1214);

    let md = format_pet_realm_bench_markdown(&report);
    println!("{md}");

    // Verify JSON serialization round-trip for reproducible report archival
    let json = serde_json::to_string_pretty(&report).expect("serialize JSON report");
    assert!(json.contains("\"encounters_simulated\": 10000"));
    assert!(json.contains("\"geared_battles\": 2000"));

    // Hard domain redlines
    assert_eq!(report.hidden_10k.distinct_archetypes_seen, 32);
    assert_eq!(report.hourly_battles.non_bing_plus_hourly_leaks, 0);
    assert_eq!(report.hourly_battles.escrow_integrity_violations, 0);
    assert!(
        report.all_gates_passed,
        "Pet Realm calibration gates failed: {:?}",
        report.gate_failures
    );
}
