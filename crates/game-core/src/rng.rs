//! Cross-platform deterministic PRNG (SplitMix64) guaranteed bit-identical across Native & WASM.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeterministicRng {
    state: u64,
}

impl DeterministicRng {
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub const fn state(&self) -> u64 {
        self.state
    }

    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Inclusive range `[min, max]`.
    #[inline]
    pub fn gen_range_u32(&mut self, min: u32, max: u32) -> u32 {
        if min >= max {
            return min;
        }
        let span = (max - min) as u64 + 1;
        min + (self.next_u64() % span) as u32
    }

    /// Exclusive upper bound `[0, upper)`.
    #[inline]
    pub fn gen_index(&mut self, upper: usize) -> usize {
        if upper <= 1 {
            return 0;
        }
        (self.next_u64() % upper as u64) as usize
    }

    /// Uniform float in `[0.0, 1.0)`.
    #[inline]
    pub fn gen_f32(&mut self) -> f32 {
        // Use top 24 bits for exact IEEE-754 mantissa uniformity
        ((self.next_u64() >> 40) as f32) / ((1u32 << 24) as f32)
    }

    /// Uniform percentage in `[0.0, 100.0)`.
    #[inline]
    pub fn gen_pct(&mut self) -> f32 {
        self.gen_f32() * 100.0
    }
}
