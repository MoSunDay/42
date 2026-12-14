//! Pure-functional deterministic SplitMix64 PRNG with explicit state threading (zero hidden state).

use crate::BPS_SCALE;

/// Derive an isolated sub-seed by mixing a base seed with a domain salt.
pub const fn derive_seed(base_seed: u64, domain_salt: u64) -> u64 {
    let (_, mixed) = next_u64(base_seed ^ domain_salt.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    mixed
}

/// Pure SplitMix64 step returning `(next_state, random_u64)`.
pub const fn next_u64(state: u64) -> (u64, u64) {
    let next = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = next;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    let out = z ^ (z >> 31);
    (next, out)
}

/// Deterministic inclusive range `[min, max]` returning `(next_state, value)`.
pub const fn roll_range_u32(state: u64, min: u32, max: u32) -> (u64, u32) {
    if min >= max {
        return (state, min);
    }
    let (next, raw) = next_u64(state);
    let span = (max - min) as u64 + 1;
    let val = min + (raw % span) as u32;
    (next, val)
}

/// Deterministic index in `0..len` returning `(next_state, index)`.
pub const fn roll_index(state: u64, len: usize) -> (u64, usize) {
    if len <= 1 {
        return (state, 0);
    }
    let (next, raw) = next_u64(state);
    (next, (raw as usize) % len)
}

/// Deterministic basis-point probability roll (`chance_bps / 10_000`) returning `(next_state, hit)`.
pub const fn roll_bps(state: u64, chance_bps: u32) -> (u64, bool) {
    if chance_bps == 0 {
        return (state, false);
    }
    if chance_bps >= BPS_SCALE {
        return (state, true);
    }
    let (next, raw) = next_u64(state);
    (next, (raw % (BPS_SCALE as u64)) < (chance_bps as u64))
}

/// Deterministic FNV-1a 64-bit hash for stable string-to-seed mixing across platforms.
pub const fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
        i += 1;
    }
    h
}
