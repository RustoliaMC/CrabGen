//! Shared 26.4 mob finalization draws from the region stream.

mod enchantments;
use crabgen_worldgen::random::RandomSource;
pub use enchantments::{Armor, Enchantments};

/// Difficulty for new chunks with zero inhabited time. Use the four base
/// variants for a fresh save and [`Self::with_multiplier`] for an older world.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Difficulty {
    /// Skip hostile residents whose entity type rejects peaceful creation.
    Peaceful,
    /// The same initial equipment odds as normal.
    Easy,
    /// Ordinary initial spawn odds.
    #[default]
    Normal,
    /// Enables rare armor, enchantment and zombie bonuses.
    Hard,
    /// Adjusted resident odds for an existing world.
    Local(LocalDifficulty),
}

/// An adjusted Normal or Hard profile constructed by [`Difficulty::with_multiplier`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalDifficulty {
    hard: bool,
    // Validated, finite and positive. Preserve Java's binary32 value exactly.
    bits: u32,
}

/// A local multiplier outside the stock range for new, uninhabited chunks.
#[derive(Clone, Copy, Debug, PartialEq, thiserror::Error)]
#[error("Special multiplier {value} is impossible for new {base:?} chunks")]
pub struct InvalidMultiplier {
    base: Difficulty,
    value: f32,
}

impl Difficulty {
    /// Apply a 26.4 special multiplier while retaining the base world difficulty.
    /// The clock and moon phase can change this value even when the new
    /// chunk's inhabited time is zero.
    ///
    /// # Errors
    /// Rejects non-finite values and values outside the range of a new
    /// chunk. Peaceful and Easy take zero, Normal takes 0 through 0.25 and
    /// Hard takes 0.125 through 0.875.
    pub fn with_multiplier(self, value: f32) -> Result<Self, InvalidMultiplier> {
        let base = self.base();
        let hard = base == Self::Hard;
        let valid = if hard {
            (0.125..=0.875).contains(&value)
        } else if base == Self::Normal {
            (0.0..=0.25).contains(&value)
        } else {
            value == 0.0
        };
        if !valid {
            return Err(InvalidMultiplier { base, value });
        }
        if value == 0.0 || value.to_bits() == base.multiplier().to_bits() {
            return Ok(base);
        }
        Ok(Self::Local(LocalDifficulty {
            hard,
            bits: value.to_bits(),
        }))
    }

    /// World difficulty independent of the current local multiplier.
    #[must_use]
    pub const fn base(self) -> Self {
        match self {
            Self::Local(profile) if profile.hard => Self::Hard,
            Self::Local(_) => Self::Normal,
            base => base,
        }
    }

    /// Local special multiplier used by spawn finalization.
    #[must_use]
    pub const fn multiplier(self) -> f32 {
        match self {
            Self::Hard => 0.125,
            Self::Local(profile) => f32::from_bits(profile.bits),
            _ => 0.0,
        }
    }

    // Only the structure residents reachable in this provider are listed.
    // In particular piglins and shulkers can be created on Peaceful.
    pub(crate) fn allows(self, id: &str) -> bool {
        self != Self::Peaceful
            || !matches!(
                id,
                "minecraft:witch"
                    | "minecraft:elder_guardian"
                    | "minecraft:drowned"
                    | "minecraft:evoker"
                    | "minecraft:vindicator"
                    | "minecraft:zombie_villager"
                    | "minecraft:piglin_brute"
                    | "minecraft:hoglin"
            )
    }
}

/// Results of `Mob.finalizeSpawn` for a new mob without an existing
/// random spawn modifier. Other species-specific draws remain separate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpawnTraits {
    /// Permanent multiplier of the mob's base follow range.
    pub bonus: f64,
    /// Whether the mob uses its left hand.
    pub left_handed: bool,
}

impl SpawnTraits {
    /// Consume two doubles and one float from the current region stream.
    /// For a structure mob, call at insertion time in placement order.
    /// The structure's counted decoration stream is independent.
    #[must_use]
    pub fn draw(region: &mut impl RandomSource) -> Self {
        // Keep the exact binary64 scale used by 26.4's triangle call.
        let bonus = 0.114_850_000_000_000_01 * (region.next_double() - region.next_double());
        Self {
            bonus,
            left_handed: region.next_float() < 0.05,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simple_blocks::region_random;

    #[test]
    fn only_accepts_reachable_uninhabited_multipliers_and_preserves_the_base() {
        use Difficulty::{Easy, Hard, Normal, Peaceful};
        for (base, min, max) in [
            (Peaceful, 0.0, 0.0),
            (Easy, 0.0, 0.0),
            (Normal, 0.0, 0.25),
            (Hard, 0.125, 0.875),
        ] {
            assert_eq!(base.with_multiplier(min).unwrap(), base);
            let local = base.with_multiplier(max).unwrap();
            assert_eq!(local.base(), base);
            assert_eq!(local.multiplier().to_bits(), max.to_bits());
            assert_eq!(local.with_multiplier(min).unwrap(), base);
            for invalid in [min.next_down(), max.next_up(), f32::NAN, f32::INFINITY] {
                assert!(base.with_multiplier(invalid).is_err());
            }
        }
        assert_eq!(Normal.with_multiplier(-0.0).unwrap(), Normal);
        assert_ne!(Normal.with_multiplier(0.125).unwrap(), Hard);
    }

    #[test]
    fn finalization_matches_both_hands_and_preserves_the_next_region_draw() {
        // EntityVectors rows 0 and 28 exercise both hands and prior draws.
        for (chunk, prior, bits, hand, next) in [
            (
                [-10, 17],
                0,
                0x3fb7_ff28_df06_bf83,
                false,
                -9_004_926_067_220_167_608,
            ),
            (
                [20, -9],
                3,
                0x3fb2_01a7_ca81_e7e0,
                true,
                4_361_512_224_152_605_721,
            ),
        ] {
            let mut source = region_random(12_345, chunk);
            for _ in 0..prior {
                source.next_long();
            }
            let traits = SpawnTraits::draw(&mut source);
            assert_eq!(traits.bonus.to_bits(), bits);
            assert_eq!(traits.left_handed, hand);
            assert_eq!(source.next_long(), next);
        }
    }
}
