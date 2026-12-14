//! Pure-functional, bit-identical SplitMix64 PRNG across Native & WASM.
//!
//! Every transition accepts an immutable `u64` seed and returns `(output, next_seed)`,
//! avoiding hidden mutable state and guaranteeing 100% deterministic replay and testing.

use crate::BPS_SCALE;

/// Advance SplitMix64 by one step, returning `(random_u64, next_seed)`.
#[inline]
pub const fn next_u64(seed: u64) -> (u64, u64) {
    let next_seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = next_seed;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (z ^ (z >> 31), next_seed)
}

/// Derive an isolated sub-seed from `(base_seed, salt)` without correlation.
#[inline]
pub const fn derive_seed(base_seed: u64, salt: u64) -> u64 {
    let (mixed, _) = next_u64(base_seed ^ salt.wrapping_mul(0xD1B5_4A32_D192_ED03));
    mixed
}

/// Uniform integer in inclusive range `[min, max]`, returning `(value, next_seed)`.
#[inline]
pub const fn roll_range_u32(seed: u64, min: u32, max: u32) -> (u32, u64) {
    if min >= max {
        return (min, seed);
    }
    let (raw, next) = next_u64(seed);
    let span = (max - min) as u64 + 1;
    (min + (raw % span) as u32, next)
}

/// Uniform basis-point roll in `[0, 9999]`, returning `(bps_roll, next_seed)`.
#[inline]
pub const fn roll_bps(seed: u64) -> (u32, u64) {
    roll_range_u32(seed, 0, BPS_SCALE - 1)
}

/// Uniform index in `[0, upper)`, returning `(index, next_seed)`.
#[inline]
pub const fn roll_index(seed: u64, upper: usize) -> (usize, u64) {
    if upper <= 1 {
        return (0, seed);
    }
    let (raw, next) = next_u64(seed);
    ((raw % upper as u64) as usize, next)
}

/// Pure Fisher-Yates deterministic shuffle returning a freshly permuted `Vec<T>` and `next_seed`.
pub fn shuffle_deterministic<T: Clone>(seed: u64, items: &[T]) -> (Vec<T>, u64) {
    let mut out = items.to_vec();
    let mut cur_seed = seed;
    if out.len() <= 1 {
        return (out, cur_seed);
    }
    for i in (1..out.len()).rev() {
        let (j_u32, next) = roll_range_u32(cur_seed, 0, i as u32);
        cur_seed = next;
        out.swap(i, j_u32 as usize);
    }
    (out, cur_seed)
}

/// Pure weighted index selection over positive `u32` weights.
/// Returns `None` only when `weights` is empty or sums to `0`.
pub fn weighted_pick_index(seed: u64, weights: &[u32]) -> Option<(usize, u64)> {
    let total: u64 = weights.iter().map(|&w| u64::from(w)).sum();
    if total == 0 {
        return None;
    }
    let (raw, next) = next_u64(seed);
    let mut cursor = raw % total;
    for (idx, &w) in weights.iter().enumerate() {
        let w64 = u64::from(w);
        if cursor < w64 {
            return Some((idx, next));
        }
        cursor -= w64;
    }
    Some((weights.len() - 1, next))
}
