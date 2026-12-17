//! Java Edition seeded random streams, deterministic position and named forks.
//!
//! Position factories are immutable. A new stream at a fixed location does
//! not depend on which other locations a worker has already visited.

mod worldgen;

pub use worldgen::WorldgenRandom;

/// Java's signed `String.hashCode()` over UTF-16 code units.
///
/// Supplementary characters contribute both halves of the surrogate pair.
/// No trimming, normalization or seed parsing is performed here.
///
/// ```
/// use crabgen_worldgen::random::java_string_hash;
/// assert_eq!(java_string_hash("abc"), 96_354);
/// ```
#[must_use]
pub fn java_string_hash(text: &str) -> i32 {
    text.encode_utf16().fold(0_i32, |hash, unit| {
        hash.wrapping_mul(31).wrapping_add(i32::from(unit))
    })
}

/// Derive the signed position seed used by both stream factories.
///
/// In 26.4, the X product wraps as a Java `int` before promotion. The Z
/// product uses a `long`. The final arithmetic shift preserves the sign.
#[must_use]
pub fn coordinate_seed(x: i32, y: i32, z: i32) -> i64 {
    let value = i64::from(x.wrapping_mul(3_129_871))
        ^ i64::from(z).wrapping_mul(116_129_781)
        ^ i64::from(y);
    value
        .wrapping_mul(value)
        .wrapping_mul(42_317_861)
        .wrapping_add(value.wrapping_mul(11))
        >> 16
}

/// An invalid exclusive upper bound for a Java integer draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidBound(pub i32);

impl std::fmt::Display for InvalidBound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "random integer bound must be positive, got {}", self.0)
    }
}

impl std::error::Error for InvalidBound {}

/// Independent random streams derived from a fixed parent key.
pub trait PositionalRandom {
    /// Source produced by each independent lookup.
    type Source: RandomSource;

    /// Derive a stream at an integer X, Y, Z position.
    #[must_use]
    fn at(&self, x: i32, y: i32, z: i32) -> Self::Source;

    /// Derive a named stream. Include the namespace exactly as used by the caller.
    #[must_use]
    fn by_name(&self, name: &str) -> Self::Source;

    /// Derive a stream using Java's `fromSeed` convention for this algorithm.
    #[must_use]
    fn by_seed(&self, seed: i64) -> Self::Source;
}

/// Mutable random source with Java Edition draw order and seed semantics.
///
/// Default methods follow the Java bit-based generator. Direct xoroshiro
/// draws override the methods where Java uses a different part of the word.
pub trait RandomSource {
    /// Independent source returned by a fork.
    type Fork: RandomSource;
    /// Immutable key obtained by drawing a positional fork.
    type Factory: PositionalRandom<Source = Self::Fork>;

    /// Replace the seed for subsequent draws.
    fn set_seed(&mut self, seed: i64);

    /// Draw a new independent stream, advancing the parent.
    fn fork(&mut self) -> Self::Fork;

    /// Draw a positional key, advancing the parent.
    fn fork_positional(&mut self) -> Self::Factory;

    /// Advance once and return the most significant 32 random bits.
    fn next_high_bits(&mut self) -> u32;

    /// Draw a signed Java `int` across its full range.
    fn next_int(&mut self) -> i32 {
        self.next_high_bits().cast_signed()
    }

    /// Draw an integer in `0..bound` using the source's rejection sampling.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidBound`] without drawing when `bound <= 0`.
    fn next_int_bound(&mut self, bound: i32) -> Result<i32, InvalidBound> {
        if bound <= 0 {
            return Err(InvalidBound(bound));
        }
        if bound.cast_unsigned().is_power_of_two() {
            let sample = self.next_high_bits() >> 1;
            return Ok((sample >> (31 - bound.ilog2())).cast_signed());
        }
        loop {
            let bits = (self.next_high_bits() >> 1).cast_signed();
            let result = bits % bound;
            // Only accept complete groups of `bound` values in the 31-bit range.
            if (bits - result).checked_add(bound - 1).is_some() {
                return Ok(result);
            }
        }
    }

    /// Draw a signed Java `long` across its full range.
    fn next_long(&mut self) -> i64 {
        let high = i64::from(self.next_int()) << 32;
        // Both inputs are sign-extended before Java adds them.
        high.wrapping_add(i64::from(self.next_int()))
    }

    /// Draw one Boolean value.
    fn next_bool(&mut self) -> bool {
        self.next_high_bits() >> 31 != 0
    }

    /// Draw a uniformly spaced 24-bit sample in `[0, 1)`.
    #[expect(
        clippy::cast_precision_loss,
        reason = "24 random bits fit exactly in f32"
    )]
    fn next_float(&mut self) -> f32 {
        (self.next_high_bits() >> 8) as f32 / 16_777_216.0
    }

    /// Draw a uniformly spaced 53-bit sample in `[0, 1)`.
    fn next_double(&mut self) -> f64 {
        let high = self.next_high_bits() >> 6;
        let low = self.next_high_bits() >> 5;
        unit_double((u64::from(high) << 27) | u64::from(low))
    }

    /// Advance as if `count` calls to [`Self::next_int`] were made.
    fn consume(&mut self, count: u32) {
        for _ in 0..count {
            self.next_int();
        }
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "53 random bits fit exactly in f64"
)]
fn unit_double(bits: u64) -> f64 {
    debug_assert!(bits < (1 << 53));
    bits as f64 / 9_007_199_254_740_992.0
}

// Java long-to-int narrowing deliberately preserves only the low word.
#[expect(clippy::cast_possible_truncation, reason = "extract the low 32 bits")]
fn low_word(bits: u64) -> u32 {
    bits as u32
}

/// The legacy 48-bit linear congruential stream.
///
/// ```
/// use crabgen_worldgen::random::{LegacyRandom, RandomSource};
/// let mut source = LegacyRandom::new(12_345);
/// assert_eq!(source.next_long(), 6_674_089_274_190_705_457);
/// ```
#[derive(Debug, Clone)]
pub struct LegacyRandom {
    state: u64,
}

impl LegacyRandom {
    const MASK: u64 = (1 << 48) - 1;
    const MULTIPLIER: u64 = 0x5_deec_e66d;

    /// Initialize from the low 48 bits of a signed seed.
    #[must_use]
    pub fn new(seed: i64) -> Self {
        Self {
            state: (seed.cast_unsigned() ^ Self::MULTIPLIER) & Self::MASK,
        }
    }
}

impl RandomSource for LegacyRandom {
    type Fork = Self;
    type Factory = LegacyFactory;

    fn set_seed(&mut self, seed: i64) {
        *self = Self::new(seed);
    }

    fn fork(&mut self) -> Self {
        Self::new(self.next_long())
    }

    fn fork_positional(&mut self) -> LegacyFactory {
        LegacyFactory(self.next_long())
    }

    fn next_high_bits(&mut self) -> u32 {
        self.state = self.state.wrapping_mul(Self::MULTIPLIER).wrapping_add(11) & Self::MASK;
        low_word(self.state >> 16)
    }
}

/// One immutable key drawn from [`LegacyRandom`].
#[derive(Debug, Clone, Copy)]
pub struct LegacyFactory(i64);

impl PositionalRandom for LegacyFactory {
    type Source = LegacyRandom;

    fn at(&self, x: i32, y: i32, z: i32) -> LegacyRandom {
        LegacyRandom::new(self.0 ^ coordinate_seed(x, y, z))
    }

    fn by_name(&self, name: &str) -> LegacyRandom {
        LegacyRandom::new(self.0 ^ i64::from(java_string_hash(name)))
    }

    fn by_seed(&self, seed: i64) -> LegacyRandom {
        // Vanilla's legacy fromSeed discards the positional key.
        LegacyRandom::new(seed)
    }
}

/// The xoroshiro128++ stream with Java Edition's 64-bit seed expansion.
///
/// ```
/// use crabgen_worldgen::random::{PositionalRandom, RandomSource, Xoroshiro};
/// let key = Xoroshiro::new(12_345).fork_positional();
/// let mut noise = key.by_name("minecraft:temperature");
/// assert_eq!(noise.next_long(), 5_634_266_678_086_618_857);
/// ```
#[derive(Debug, Clone)]
pub struct Xoroshiro {
    low: u64,
    high: u64,
}

fn mix_stafford13(word: u64) -> u64 {
    let word = (word ^ (word >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let word = (word ^ (word >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    word ^ (word >> 31)
}

impl Xoroshiro {
    const GOLDEN: u64 = 0x9e37_79b9_7f4a_7c15;
    const SILVER: u64 = 0x6a09_e667_f3bc_c909;

    /// Expand a signed seed into two independent state words.
    #[must_use]
    pub fn new(seed: i64) -> Self {
        let low = seed.cast_unsigned() ^ Self::SILVER;
        Self::from_words(
            mix_stafford13(low),
            mix_stafford13(low.wrapping_add(Self::GOLDEN)),
        )
    }

    /// Use an existing pair of seed words with the game's all-zero fallback.
    #[must_use]
    pub fn from_words(low: u64, high: u64) -> Self {
        if low | high == 0 {
            Self {
                low: Self::GOLDEN,
                high: Self::SILVER,
            }
        } else {
            Self { low, high }
        }
    }

    fn draw(&mut self) -> u64 {
        let sum = self.low.wrapping_add(self.high);
        let result = sum.rotate_left(17).wrapping_add(self.low);
        let xor = self.high ^ self.low;
        self.low = self.low.rotate_left(49) ^ xor ^ (xor << 21);
        self.high = xor.rotate_left(28);
        result
    }
}

impl RandomSource for Xoroshiro {
    type Fork = Self;
    type Factory = XoroshiroFactory;

    fn set_seed(&mut self, seed: i64) {
        *self = Self::new(seed);
    }

    fn fork(&mut self) -> Self {
        Self::from_words(self.draw(), self.draw())
    }

    fn fork_positional(&mut self) -> XoroshiroFactory {
        XoroshiroFactory {
            low: self.draw(),
            high: self.draw(),
        }
    }

    fn next_high_bits(&mut self) -> u32 {
        low_word(self.draw() >> 32)
    }

    fn next_int(&mut self) -> i32 {
        low_word(self.draw()).cast_signed()
    }

    fn next_int_bound(&mut self, bound: i32) -> Result<i32, InvalidBound> {
        if bound <= 0 {
            return Err(InvalidBound(bound));
        }
        let bound = bound.cast_unsigned();
        loop {
            let product = u64::from(low_word(self.draw())) * u64::from(bound);
            let low = low_word(product);
            // The rejection threshold is 2^32 mod bound. Skip division for
            // the common case where the low word already exceeds it.
            if low >= bound || low >= bound.wrapping_neg() % bound {
                return Ok(low_word(product >> 32).cast_signed());
            }
        }
    }

    fn next_long(&mut self) -> i64 {
        self.draw().cast_signed()
    }

    fn next_bool(&mut self) -> bool {
        self.draw() & 1 != 0
    }

    fn next_double(&mut self) -> f64 {
        unit_double(self.draw() >> 11)
    }
}

/// Two immutable key words drawn from [`Xoroshiro`].
#[derive(Debug, Clone, Copy)]
pub struct XoroshiroFactory {
    low: u64,
    high: u64,
}

impl PositionalRandom for XoroshiroFactory {
    type Source = Xoroshiro;

    fn at(&self, x: i32, y: i32, z: i32) -> Xoroshiro {
        let salt = coordinate_seed(x, y, z).cast_unsigned();
        Xoroshiro::from_words(self.low ^ salt, self.high)
    }

    fn by_name(&self, name: &str) -> Xoroshiro {
        // Java's name key is the UTF-8 MD5 digest interpreted as two
        // big-endian words. Used only to reproduce the game's stream names.
        let digest = md5::compute(name.as_bytes()).0;
        let (words, _) = digest.as_chunks::<8>();
        Xoroshiro::from_words(
            self.low ^ u64::from_be_bytes(words[0]),
            self.high ^ u64::from_be_bytes(words[1]),
        )
    }

    fn by_seed(&self, seed: i64) -> Xoroshiro {
        let seed = seed.cast_unsigned();
        Xoroshiro::from_words(self.low ^ seed, self.high ^ seed)
    }
}
