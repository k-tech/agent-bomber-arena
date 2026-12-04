//! Deterministic match RNG (SplitMix64). Every random decision of a match goes through one
//! instance owned by the `GameState`, in a fixed order, so the same seed + the same action
//! log always reproduces the same match on every platform.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MatchRng {
    state: u64,
}

impl MatchRng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed ^ 0x9E37_79B9_7F4A_7C15 }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform integer in `0..n` (`n > 0`).
    pub fn below(&mut self, n: u64) -> u64 {
        assert!(n > 0);
        ((self.next_u64() as u128 * n as u128) >> 64) as u64
    }

    /// `true` with probability `pct`/100. Integer based: no floating point in the engine.
    pub fn chance_pct(&mut self, pct: u32) -> bool {
        self.below(100) < pct.min(100) as u64
    }

    /// Picks an index according to integer weights. Returns `None` if all weights are 0.
    pub fn weighted(&mut self, weights: &[u32]) -> Option<usize> {
        let total: u64 = weights.iter().map(|w| *w as u64).sum();
        if total == 0 {
            return None;
        }
        let mut r = self.below(total);
        for (i, w) in weights.iter().enumerate() {
            if r < *w as u64 {
                return Some(i);
            }
            r -= *w as u64;
        }
        unreachable!()
    }

    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.below(i as u64 + 1) as usize;
            v.swap(i, j);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_sequence() {
        let mut a = MatchRng::new(42);
        let mut b = MatchRng::new(42);
        for _ in 0..1000 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
        let mut c = MatchRng::new(43);
        assert_ne!(MatchRng::new(42).next_u64(), c.next_u64());
    }

    #[test]
    fn below_in_range() {
        let mut r = MatchRng::new(7);
        for n in 1..50 {
            for _ in 0..50 {
                assert!(r.below(n) < n);
            }
        }
    }

    #[test]
    fn weighted_skips_zero() {
        let mut r = MatchRng::new(1);
        for _ in 0..200 {
            assert_ne!(r.weighted(&[0, 5, 0, 1]), Some(0));
        }
        assert_eq!(r.weighted(&[0, 0]), None);
    }
}
