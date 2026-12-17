//! Ocean monument biome neighborhood and unplaced outer shell.

use crate::{
    random::{InvalidBound, RandomSource},
    templates::Bounds,
};
use crabgen_nbt::{Compound, Tag};

/// A validated chunk origin for monument eligibility and layout.
#[derive(Debug, Clone, Copy)]
pub struct Site {
    x: i32,
    z: i32,
}

impl Site {
    /// Validate a candidate inside the Overworld before block arithmetic.
    #[must_use]
    pub fn new([x, z]: [i32; 2]) -> Option<Self> {
        [x, z]
            .into_iter()
            .all(|n| (-1_875_000..1_875_000).contains(&n))
            .then(|| Self {
                x: x * 16,
                z: z * 16,
            })
    }

    /// Check all 3,600 surrounding quart positions, returning at the first
    /// rejected biome. Continue the same resolver through the floor lookup.
    /// `NoiseBiomeResolver` samples a closed box centered at local (9, 63, 9).
    /// Floor both endpoints to quarts. The traversal order matters at ties.
    pub fn surroundings(self, mut allowed: impl FnMut([i32; 3]) -> bool) -> bool {
        let range = |center: i32| (center - 29).div_euclid(4)..=(center + 29).div_euclid(4);
        for z in range(self.z + 9) {
            for x in range(self.x + 9) {
                for y in range(63) {
                    if !allowed([x * 4, y * 4, z * 4]) {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// Draw the single saved building from the seeded large-feature stream.
    /// Vanilla reconstructs the room graph at placement time.
    ///
    /// # Errors
    /// Returns an error if the direction draw fails.
    pub fn building(self, random: &mut impl RandomSource) -> Result<Building, InvalidBound> {
        let Self { x, z } = self;
        let orientation = (random.next_int_bound(4)? + 2) % 4;
        let bounds = Bounds {
            min: [x - 29, 39, z - 29],
            max: [x + 28, 61, z + 28],
        };
        Ok(Building {
            orientation,
            bounds,
        })
    }
}

/// The pre-placement outer monument piece and reference bounds.
#[derive(Debug, Clone, Copy)]
pub struct Building {
    orientation: i32,
    bounds: Bounds,
}

impl Building {
    /// Full inclusive bounds with no terrain inflation.
    #[must_use]
    pub fn bounds(self) -> Bounds {
        self.bounds
    }

    /// Materialize the only saved child.
    #[must_use]
    pub fn child(self) -> Compound {
        let Bounds { min, max } = self.bounds;
        Compound::from([
            ("id".into(), Tag::String("minecraft:omb".into())),
            ("GD".into(), Tag::Int(0)),
            ("O".into(), Tag::Int(self.orientation)),
            ("BB".into(), Tag::IntArray([min, max].concat())),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monuments_require_every_quart_even_at_the_far_edge() {
        assert!(Site::new([0, i32::MIN]).is_none());
        let mut visited = vec![];
        assert!(!Site::new([-1, 0]).unwrap().surroundings(|p| {
            visited.push(p);
            p != [20, 92, 36]
        }));
        assert_eq!(visited.len(), 15 * 16 * 15);
        assert_eq!(visited[0], [-36, 32, -20]);
        assert_eq!(visited[1], [-36, 36, -20]);
        assert_eq!(visited[16], [-32, 32, -20]);
        assert!(Site::new([0, 0]).unwrap().surroundings(|_| true));
    }
}
