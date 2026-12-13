//! 10-epoch cross-category unified item economy stability verification (`sim-bench`).

use game_data::GameData;
use sim_bench::{run_cross_category_economy_sim, EconomySimConfig};

#[test]
fn ten_epoch_cross_category_item_economy_maintains_inflation_and_war_consumption_balance() {
    let data = GameData::load_embedded().expect("game-data");
    let report = run_cross_category_economy_sim(&data, &EconomySimConfig::default());

    assert_eq!(report.epochs.len(), 10);
    assert!(report.canonical_tracked_item_defs.len() >= 8);
    assert!(
        report.base_economy.healthy_no_runaway_inflation,
        "base gem/jade economy failed: {:?}",
        report.base_economy
    );
    assert!(
        report.silver_inflation_ratio <= 1.85,
        "silver inflation exceeded ceiling: {}",
        report.silver_inflation_ratio
    );
    assert!(
        report.avg_burn_consumption_rate_pct >= 75.0,
        "burn gear war consumption dropped too low: {}%",
        report.avg_burn_consumption_rate_pct
    );
    assert!(
        (0.65..=1.85).contains(&report.late_material_price_index),
        "material price index drifted: {}",
        report.late_material_price_index
    );
    assert!(
        (0.65..=1.85).contains(&report.late_elixir_price_index),
        "elixir price index drifted: {}",
        report.late_elixir_price_index
    );
    assert!(report.total_cross_cat_tax_sunk_silver > 0);
    assert!(
        report.healthy_cross_category_balance,
        "cross-category balance check failed: {report:?}"
    );
}
