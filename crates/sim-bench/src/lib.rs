//! Pure Rust Monte Carlo combat balance & multi-epoch economy consumption simulator (`sim-bench`)
//! for 《仙盟斩道》.

pub mod challenge_tier_bench;
pub mod challenge_tier_economy;
pub mod combat_sim;
pub mod economy_sim;
pub mod item_market_sim;
pub mod life_skill_bench;
pub mod life_skill_economy_sim;
pub mod party_balance_sim;
pub mod pet_realm_bench;
pub mod pet_realm_economy;
pub mod pet_realm_hourly_sim;
pub mod pet_realm_report;
pub mod pet_v2_sim;
pub mod report;

pub use challenge_tier_bench::{
    format_challenge_tier_bench_markdown, run_challenge_tier_full_bench,
    ChallengeTierBenchReport, ChallengeTierEconomyEpoch, ChallengeTierEconomyReport,
    ChallengeTierMatrixCell,
};
pub use combat_sim::{run_combat_balance_sim, ArtifactUsageStat, CombatTierReport, GearTier};
pub use economy_sim::{
    run_economy_sim, EconomySimConfig, EconomySimReport, EpochEconomySnapshot,
};
pub use life_skill_bench::{
    evaluate_life_skill_gates, format_life_skill_bench_markdown, run_life_skill_full_benchmark,
    CounterfactualRegimeRow, LifeSkillFullBenchReport, TierEvSample, Track10kEvReport,
};
pub use life_skill_economy_sim::{
    compute_gini, run_1000_agent_10_epoch_life_sim, Life10EpochEconomyReport,
    LifeEpochEconomyMetric, TrackMonopolyMetric,
};
pub use item_market_sim::{
    run_cross_category_economy_sim, CrossCategoryEconomyReport, CrossCategoryEpochMetric,
};
pub use party_balance_sim::{
    format_party_balance_markdown, run_party_effect_balance_sim, PartyEffectArchetype,
    PartyEffectBalanceReport, PartyMatchupStat,
};
pub use pet_realm_bench::{
    evaluate_pet_realm_gates, format_pet_realm_bench_markdown, run_hidden_encounter_10k_sim,
    run_hourly_guardian_battle_sim, run_pet_realm_10_epoch_economy_sim,
    run_pet_realm_full_benchmark, PetRealmBattleBreakdownRow, PetRealmEconomyEpoch,
    PetRealmEconomyReport, PetRealmFullBenchReport, PetRealmHiddenBenchReport,
    PetRealmHourlyBattleBenchReport,
};
pub use pet_v2_sim::{
    run_pet_v2_10_epoch_economy_sim, run_pet_v2_10v10_balance_sim, PetV2CombatReport,
    PetV2EconomyReport,
};
pub use report::{format_markdown_report, FullSimReport};

use game_data::GameData;
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;

/// Deterministic RNG sanity helper kept for backwards compatibility with early smoke checks.
pub fn deterministic_sample(seed: u64) -> u64 {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    rng.random()
}

/// Run the full combat (Safe Lv6 + Potential Lv8) and multi-epoch economy benchmark suite.
pub fn run_full_benchmark(
    data: &GameData,
    battles_per_tier: usize,
    econ_cfg: &EconomySimConfig,
    combat_seed: u64,
) -> FullSimReport {
    let safe_lv6_combat = run_combat_balance_sim(data, GearTier::SafeLv6, battles_per_tier, combat_seed);
    let potential_lv8_combat =
        run_combat_balance_sim(data, GearTier::PotentialLv8, battles_per_tier, combat_seed ^ 0xA5A5_5A5A);
    let economy_10_epoch = run_economy_sim(data, econ_cfg);

    FullSimReport {
        safe_lv6_combat,
        potential_lv8_combat,
        economy_10_epoch,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rng_seed_is_deterministic() {
        assert_eq!(deterministic_sample(2026), deterministic_sample(2026));
    }
}
