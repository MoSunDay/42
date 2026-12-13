//! Smoke & determinism test for the 5-member Party 5-Effect Round-Robin Monte Carlo Simulator.

use game_data::GameData;
use sim_bench::{format_party_balance_markdown, run_party_effect_balance_sim};

#[test]
fn party_effect_round_robin_sim_is_deterministic_and_verifies_pet_neutrality() {
    let data = GameData::load_embedded().expect("load embedded game-data");
    let r1 = run_party_effect_balance_sim(&data, 6, 20_26_12);
    let r2 = run_party_effect_balance_sim(&data, 6, 20_26_12);

    assert_eq!(r1.total_battles, 15 * 6);
    assert_eq!(r1.archetype_winrates_pct, r2.archetype_winrates_pct);
    assert!(r1.pet_neutrality_verified, "pets must never receive party effect modifiers");

    let md = format_party_balance_markdown(&r1);
    assert!(md.contains("全员均衡"));
    assert!(md.contains("全员输出"));
    assert!(md.contains("全员减伤"));
    assert!(md.contains("全员速度"));
    assert!(md.contains("全员血牛"));
    assert!(md.contains("经典混搭"));
}
