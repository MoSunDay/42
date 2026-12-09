//! Monte Carlo combat & economy simulator for 《仙盟问道》.

use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;

pub fn deterministic_sample(seed: u64) -> u64 {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    rng.random()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rng_seed_is_deterministic() {
        assert_eq!(deterministic_sample(2026), deterministic_sample(2026));
    }
}
