//! Vanilla's counted bit-oriented generator and region seed recipes.

use super::RandomSource;

/// Counted bit-oriented stream used in structure placement and decoration.
///
/// A wrapped xoroshiro produces each Java `int` from the high word and
/// each `long` from two draws. Direct xoroshiro uses the low word for
/// `int` and needs one draw for `long`. Forks use the underlying source.
///
/// ```
/// use crabgen_worldgen::random::{RandomSource, WorldgenRandom, Xoroshiro};
/// let mut random = WorldgenRandom::new(Xoroshiro::new(0));
/// let seed = random.set_decoration_seed(12_345, 16_128, -16_640);
/// random.set_feature_seed(seed, 21, 8);
/// assert_eq!(random.next_long(), 1_123_621_556_705_924_704);
/// assert_eq!(random.count(), 6);
/// ```
#[derive(Debug, Clone)]
pub struct WorldgenRandom<R> {
    inner: R,
    count: i32,
}

impl<R: RandomSource> WorldgenRandom<R> {
    /// Wrap a seeded source with an initially zero draw count.
    #[must_use]
    pub fn new(inner: R) -> Self {
        Self { inner, count: 0 }
    }

    /// Number of bit draws through this wrapper, wrapping as a Java `int`.
    /// Reseeding preserves the count. Forks bypass the wrapper.
    #[must_use]
    pub fn count(&self) -> i32 {
        self.count
    }

    /// Reseed for decoration and return the derived seed for feature steps.
    /// Coordinates are the chunk's minimum block X and Z.
    pub fn set_decoration_seed(&mut self, seed: i64, block_x: i32, block_z: i32) -> i64 {
        self.set_seed(seed);
        let x = i64::from(block_x).wrapping_mul(self.next_long() | 1);
        let z = i64::from(block_z).wrapping_mul(self.next_long() | 1);
        let decoration = x.wrapping_add(z) ^ seed;
        self.set_seed(decoration);
        decoration
    }

    /// Reseed using the decoration seed, feature index and generation step.
    pub fn set_feature_seed(&mut self, decoration: i64, index: i32, step: i32) {
        let offset = i64::from(step.wrapping_mul(10_000));
        self.set_seed(
            decoration
                .wrapping_add(i64::from(index))
                .wrapping_add(offset),
        );
    }

    /// Reseed for a large feature at the given chunk coordinates.
    pub fn set_large_feature_seed(&mut self, seed: i64, chunk_x: i32, chunk_z: i32) {
        self.set_seed(seed);
        let x = i64::from(chunk_x).wrapping_mul(self.next_long());
        let z = i64::from(chunk_z).wrapping_mul(self.next_long());
        self.set_seed(seed ^ x ^ z);
    }

    /// Reseed for a salted large feature at the given placement grid coordinates.
    pub fn set_large_feature_with_salt(&mut self, seed: i64, x: i32, z: i32, salt: i32) {
        let salted = seed
            .wrapping_add(i64::from(salt))
            .wrapping_add(i64::from(x).wrapping_mul(341_873_128_712))
            .wrapping_add(i64::from(z).wrapping_mul(132_897_987_541));
        self.set_seed(salted);
    }
}

impl<R: RandomSource> RandomSource for WorldgenRandom<R> {
    type Fork = R::Fork;
    type Factory = R::Factory;

    fn set_seed(&mut self, seed: i64) {
        self.inner.set_seed(seed);
    }

    fn fork(&mut self) -> Self::Fork {
        self.inner.fork()
    }

    fn fork_positional(&mut self) -> Self::Factory {
        self.inner.fork_positional()
    }

    fn next_high_bits(&mut self) -> u32 {
        self.count = self.count.wrapping_add(1);
        self.inner.next_high_bits()
    }
}
