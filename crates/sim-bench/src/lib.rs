//! Pure Rust Monte Carlo combat balance & multi-epoch economy consumption simulator (`sim-bench`)
//! for 《仙盟问道》.

pub mod combat_sim;
pub mod economy_sim;
pub mod report;

pub use combat_sim::{run_combat_balance_sim, ArtifactUsageStat, CombatTierReport, GearTier};
pub use economy_sim::{
    run_economy_sim, EconomySimConfig, EconomySimReport, EpochEconomySnapshot,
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
