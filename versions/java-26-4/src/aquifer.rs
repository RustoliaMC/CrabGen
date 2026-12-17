//! Fresh normal Overworld aquifers before carvers and material rules.
//!
//! Use one [`Aquifer`] per chunk. Center locations depend on the absolute
//! grid coordinates and seed, so neighboring chunks can run independently.
//! The sampler reads terrain outside the chunk without opening any saves.

mod level;

use crate::density::{AquiferField, Sampler};
use crabgen_worldgen::random::{InvalidBound, PositionalRandom, RandomSource, Xoroshiro};
use level::{Fluid, Surfaces};

/// Result of the pre-material terrain pass at a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Substance {
    /// Leave empty.
    Air,
    /// The later material rules choose the actual solid block.
    Solid,
    /// A still water source.
    Water,
    /// A still lava source.
    Lava,
}

/// Failure to prepare or sample an Overworld aquifer.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The chunk extends beyond the horizontal block limit.
    #[error("Overworld chunk {0:?} outside the 30 million block limit")]
    Chunk([i32; 2]),
    /// The supplied block is outside this chunk or its height range.
    #[error("block {0:?} outside this aquifer volume")]
    Block([i32; 3]),
    /// The supplied density cannot be used for classification.
    #[error("non-finite density at {0:?}")]
    Density([i32; 3]),
    /// The random source rejected an offset bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
}

#[derive(Debug)]
struct Center {
    position: [i32; 3],
    fluid: Option<Fluid>,
}

#[derive(Debug, Clone, Copy)]
struct Neighbor {
    distance: i32,
    index: usize,
}

impl Neighbor {
    const FAR: Self = Self {
        distance: i32::MAX,
        index: 0,
    };

    fn similarity(self, other: Self) -> f64 {
        1.0 - f64::from(other.distance - self.distance) / 25.0
    }
}

// One ring outside the chunk and one cell above and below its Y range.
const MIN_GRID_Y: i32 = -7;
const MAX_GRID_Y: i32 = 27;
const GRID_HEIGHT: usize = 35;

/// One 16 × 384 × 16 normal Overworld volume with private, bounded caches.
#[derive(Debug)]
pub struct Aquifer<'a> {
    chunk: [i32; 2],
    sampler: &'a Sampler<'a>,
    centers: Vec<Center>,
    surfaces: Surfaces,
    skip_above: i32,
}

impl<'a> Aquifer<'a> {
    /// Prepare a chunk using its X and Z **chunk** coordinates.
    ///
    /// Supply the same world seed used to build the density sampler.
    ///
    /// # Errors
    ///
    /// Rejects out-of-range chunk coordinates and invalid center draw bounds.
    pub fn new(seed: i64, chunk: [i32; 2], sampler: &'a Sampler<'a>) -> Result<Self, Error> {
        if chunk.iter().any(|c| !(-1_875_000..1_875_000).contains(c)) {
            return Err(Error::Chunk(chunk));
        }
        let key = Xoroshiro::new(seed)
            .fork_positional()
            .by_name("minecraft:aquifer")
            .fork_positional();
        let [cx, cz] = chunk;
        let mut centers = Vec::with_capacity(9 * GRID_HEIGHT);
        for x in cx - 1..=cx + 1 {
            for z in cz - 1..=cz + 1 {
                for y in MIN_GRID_Y..=MAX_GRID_Y {
                    let mut random = key.at(x, y, z);
                    centers.push(Center {
                        position: [
                            16 * x + random.next_int_bound(10)?,
                            12 * y + random.next_int_bound(9)?,
                            16 * z + random.next_int_bound(10)?,
                        ],
                        fluid: None,
                    });
                }
            }
        }
        let (surfaces, highest) = Surfaces::new(chunk, sampler);
        // Above the highest potentially relevant cell only the global
        // fluid picker matters. The surface padding is eight blocks.
        let skip_above = ((highest + 8 + 12).div_euclid(12) + 1) * 12 + 10;
        Ok(Self {
            chunk,
            sampler,
            centers,
            surfaces,
            skip_above,
        })
    }

    /// Classify a block using its absolute X, Y, Z and final volume density.
    ///
    /// The second result marks a fluid for postprocessing. This is the
    /// prepared column flag. Air and solid blocks always return `false`.
    /// Sampling at density zero also supports a later carver query.
    ///
    /// # Errors
    ///
    /// Rejects coordinates outside this chunk, Y outside `-64..=319`, or a
    /// non-finite density.
    pub fn sample(&mut self, at: [i32; 3], density: f32) -> Result<(Substance, bool), Error> {
        let [x, y, z] = at;
        if [x >> 4, z >> 4] != self.chunk || !(-64..=319).contains(&y) {
            return Err(Error::Block(at));
        }
        if !density.is_finite() {
            return Err(Error::Density(at));
        }
        if density > 0.0 {
            return Ok((Substance::Solid, false));
        }
        let global = Fluid::global(y).at(y);
        if y > self.skip_above || global == Substance::Lava {
            return Ok((global, false));
        }
        self.resolve(at, f64::from(density))
    }

    fn nearest(&self, at: [i32; 3]) -> Result<[Neighbor; 4], Error> {
        let [x, y, z] = at;
        let [cx, cz] = self.chunk;
        // The public bounds check makes the local grid offsets nonnegative.
        let gx = ((x - 5) >> 4) - cx + 1;
        let gy = (y + 1).div_euclid(12) - 1 - MIN_GRID_Y;
        let gz = ((z - 5) >> 4) - cz + 1;
        let base =
            ((gx * 3 + gz).cast_unsigned() as usize) * GRID_HEIGHT + gy.cast_unsigned() as usize;
        let mut nearest = [Neighbor::FAR; 4];
        // X, Y, Z loop order is observable. A later center wins a tie.
        for dx in 0..2 {
            for dy in 0..3 {
                for dz in 0..2 {
                    let index = base + (dx * 3 + dz) * GRID_HEIGHT + dy;
                    let center = self.centers.get(index).ok_or(Error::Block(at))?;
                    let [sx, sy, sz] = center.position;
                    let distance = (x - sx).pow(2) + (y - sy).pow(2) + (z - sz).pow(2);
                    insert(&mut nearest, Neighbor { distance, index });
                }
            }
        }
        Ok(nearest)
    }

    fn fluid(&mut self, neighbor: Neighbor, at: [i32; 3]) -> Result<Fluid, Error> {
        let center = self
            .centers
            .get_mut(neighbor.index)
            .ok_or(Error::Block(at))?;
        Ok(*center
            .fluid
            .get_or_insert_with(|| self.surfaces.fluid(self.sampler, center.position)))
    }

    fn resolve(&mut self, at: [i32; 3], density: f64) -> Result<(Substance, bool), Error> {
        // Vanilla's threshold is the similarity of squared distances 10² and 12².
        const FLOW: f64 = 1.0 - 44.0 / 25.0;
        let height = at[1];
        let [a, b, c, d] = self.nearest(at)?;
        let first = self.fluid(a, at)?;
        let block = first.at(height);
        let ab = a.similarity(b);
        if ab <= 0.0 {
            let update = block != Substance::Air && ab >= FLOW && first != self.fluid(b, at)?;
            return Ok((block, update));
        }
        if block == Substance::Water && Fluid::global(height - 1).at(height - 1) == Substance::Lava
        {
            return Ok((block, true));
        }

        let second = self.fluid(b, at)?;
        let third = self.fluid(c, at)?;
        let ac = a.similarity(c);
        let bc = b.similarity(c);
        let mut barrier = None;
        for (factor, left, right) in [
            (ab, first, second),
            (ab * ac, first, third),
            (ab * bc, second, third),
        ] {
            if factor > 0.0 {
                let pressure = left.pressure(right, height, || {
                    *barrier.get_or_insert_with(|| {
                        f64::from(self.sampler.aquifer(AquiferField::Barrier, at))
                    })
                });
                if density + factor * pressure > 0.0 {
                    return Ok((Substance::Solid, false));
                }
            }
        }
        let update = block != Substance::Air
            && (first != second
                || (bc >= FLOW && second != third)
                || (ac >= FLOW && first != third)
                || (ac >= FLOW && a.similarity(d) >= FLOW && first != self.fluid(d, at)?));
        Ok((block, update))
    }
}

fn insert(nearest: &mut [Neighbor; 4], candidate: Neighbor) {
    if let Some(i) = nearest
        .iter()
        .position(|n| n.distance >= candidate.distance)
    {
        nearest[i..].rotate_right(1);
        nearest[i] = candidate;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::density::Router;
    use crabgen_data::DataPack;

    #[test]
    fn later_center_wins_an_equal_distance() {
        let mut neighbors = [Neighbor::FAR; 4];
        for (index, distance) in [8, 9, 5, 15, 8, 8, 100, 5].into_iter().enumerate() {
            insert(&mut neighbors, Neighbor { distance, index });
        }
        assert_eq!(neighbors.map(|n| n.index), [7, 2, 5, 4]);
    }

    #[test]
    #[ignore = "requires pinned 26.4 data in CRABGEN_DATA"]
    fn reverse_traversal_and_bounds() {
        let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
        let graph = Router::overworld(&data, 12_345).unwrap();
        let sampler = graph.volume_sampler();
        let build = |chunk| Aquifer::new(12_345, chunk, &sampler);
        for chunk in [[1_875_000, 0], [0, -1_875_001], [i32::MIN, i32::MAX]] {
            assert!(matches!(build(chunk), Err(Error::Chunk(_))));
        }
        let mut forward = build([-1, -1]).unwrap();
        for at in [[0, 0, -1], [-1, -65, -1], [-1, 320, -1], [-1, 0, -17]] {
            assert!(matches!(forward.sample(at, 0.0), Err(Error::Block(_))));
        }
        assert!(matches!(
            forward.sample([-1, 0, -1], f32::NAN),
            Err(Error::Density(_))
        ));
        let mut reference = Vec::new();
        for x in -16..0 {
            for z in -16..0 {
                for y in (-64..320).step_by(5) {
                    let at = [x, y, z];
                    reference.push((at, forward.sample(at, 0.0).unwrap()));
                }
            }
        }
        let mut reverse = build([-1, -1]).unwrap();
        for (at, expected) in reference.into_iter().rev() {
            assert_eq!(reverse.sample(at, 0.0).unwrap(), expected, "{at:?}");
        }
    }
}
