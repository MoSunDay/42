//! Acceptance stress tests for TODO #17:
//! - 10v10 Pet System v2 balance across all 32 species + burned +10% power ceiling
//! - 500-player × 10-epoch Pet Fusion / 化灵丹 / World Guild War atomic burn settlement

use game_data::GameData;
use sim_bench::{run_pet_v2_10_epoch_economy_sim, run_pet_v2_10v10_balance_sim};

#[test]
fn pet_v2_10v10_balance_and_10_epoch_economy_pass_all_redlines() {
    let data = GameData::load_embedded().expect("GameData");
    let battles: usize = std::env::var("PET_V2_SIM_BATTLES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(200);

    let combat = run_pet_v2_10v10_balance_sim(&data, battles, 2026_1211);
    let econ = run_pet_v2_10_epoch_economy_sim(&data, 500, 10, 2026_1211);

    println!("PET_V2_COMBAT_JSON={}", serde_json::to_string(&combat).unwrap());
    println!("PET_V2_ECONOMY_JSON={}", serde_json::to_string(&econ).unwrap());

    assert_eq!(combat.battles_simulated, battles);
    assert_eq!(combat.distinct_species_deployed, 32, "all 32 original pet species must deploy");
    assert!(
        combat.max_unburned_pet_vs_lv8_hero_ratio_pct <= 82.0,
        "unburned peak-aptitude pet must stay <= 82% of Lv8 potential hero: {:.2}%",
        combat.max_unburned_pet_vs_lv8_hero_ratio_pct
    );
    assert!(
        combat.max_burned_pet_vs_lv9_hero_ratio_pct <= 82.0,
        "burned +10% peak-aptitude pet must stay <= 82% of Lv9 potential hero: {:.2}%",
        combat.max_burned_pet_vs_lv9_hero_ratio_pct
    );
    assert!(
        combat.avg_burned_pet_vs_lv8_hero_ratio_pct <= 78.0,
        "average burned pet vs Lv8 hero power ratio should stay <= 78%: {:.2}%",
        combat.avg_burned_pet_vs_lv8_hero_ratio_pct
    );
    assert!(
        combat.total_special_pet_skill_casts > 0 && combat.distinct_special_skills_cast >= 3,
        "AI must actively cast multiple distinct special pet skills: {:?}",
        combat
    );
    assert!(
        combat.burned_team_winrate_pct >= 50.0,
        "burned +10% pet team should show meaningful tactical edge: {:.2}%",
        combat.burned_team_winrate_pct
    );

    assert_eq!(econ.total_fusions, 5000);
    assert!(econ.max_skills_observed <= 9, "hard 9-skill ceiling breached");
    assert!(econ.max_specials_observed <= 2, "hard 2-special ceiling breached");
    assert!(econ.total_pills_consumed > 0);
    assert!(econ.pill_grade_promotions > 0);
    assert_eq!(
        econ.total_burned_destroyed_post_war, econ.total_pets_burned,
        "100% of burned pets must be atomically destroyed after World Guild War"
    );
    assert!((econ.burn_clearance_rate_pct - 100.0).abs() < 1e-6);
}
