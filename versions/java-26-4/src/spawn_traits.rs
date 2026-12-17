//! Shared 26.4 mob finalization draws from the region stream.

use crabgen_worldgen::random::RandomSource;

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
