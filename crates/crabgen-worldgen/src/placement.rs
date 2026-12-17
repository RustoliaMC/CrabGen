//! Placement primitives for matching stock Java structure providers.
//!
//! Grid selection precedes frequency, exclusion and local start checks.
//! A packed reference set covers a single structure type. Each provider
//! owns the registry rules and the order between different structure types.

use crate::random::{InvalidBound, LegacyRandom, RandomSource, WorldgenRandom};

/// Placement input or coordinate failure.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Grid settings cannot define a positive draw range.
    #[error("invalid structure grid parameter {0}")]
    Field(&'static str),
    /// Absolute position is not representable in signed chunks.
    #[error("structure placement overflows chunk coordinates at {0:?}")]
    Coordinate([i32; 2]),
    /// The Java random source rejected a draw bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
}

/// Distribution of the two horizontal offsets in a random spread cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spread {
    /// One uniform draw per axis.
    Linear,
    /// Average two draws per axis, rounding down.
    Triangular,
}

/// An immutable grid for a single random spread placement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grid {
    spacing: i32,
    separation: i32,
    salt: i32,
    spread: Spread,
}

impl Grid {
    /// Validate stock random spread settings before drawing any positions.
    ///
    /// # Errors
    /// Spacing must be 1 through 4,096 chunks, separation must be at
    /// least zero and less than spacing, and the salt must be nonnegative.
    pub fn new(spacing: i32, separation: i32, salt: i32, spread: Spread) -> Result<Self, Error> {
        if !(1..=4096).contains(&spacing) {
            return Err(Error::Field("spacing"));
        }
        if !(0..spacing).contains(&separation) {
            return Err(Error::Field("separation"));
        }
        if salt < 0 {
            return Err(Error::Field("salt"));
        }
        Ok(Self {
            spacing,
            separation,
            salt,
            spread,
        })
    }

    /// Width of a cell in chunks.
    #[must_use]
    pub const fn spacing(self) -> i32 {
        self.spacing
    }

    /// Absolute cell coordinates. A chunk at −1 lies in cell −1.
    #[must_use]
    pub fn cell(self, chunk: [i32; 2]) -> [i32; 2] {
        chunk.map(|c| c.div_euclid(self.spacing))
    }

    /// Select the chunk for the cell containing the query.
    ///
    /// # Errors
    /// Returns an error for unrepresentable positions or invalid draws.
    pub fn candidate(self, seed: i64, chunk: [i32; 2]) -> Result<[i32; 2], Error> {
        self.position(seed, self.cell(chunk))
    }

    /// Draw X before Z in the specified absolute cell. Selection near the
    /// border may produce a chunk outside the playable world.
    ///
    /// # Errors
    /// Returns an error for unrepresentable positions or invalid draws.
    pub fn position(self, seed: i64, cell: [i32; 2]) -> Result<[i32; 2], Error> {
        let mut random = WorldgenRandom::new(LegacyRandom::new(0));
        random.set_large_feature_with_salt(seed, cell[0], cell[1], self.salt);
        let range = self.spacing - self.separation;
        let mut position = [0; 2];
        for (axis, result) in cell.into_iter().zip(&mut position) {
            let first = random.next_int_bound(range)?;
            let offset = match self.spread {
                Spread::Linear => first,
                Spread::Triangular => first.midpoint(random.next_int_bound(range)?),
            };
            let absolute = i64::from(axis) * i64::from(self.spacing) + i64::from(offset);
            *result = i32::try_from(absolute).map_err(|_| Error::Coordinate(cell))?;
        }
        Ok(position)
    }
}

impl Grid {
    /// Test that an inclusive square contains no candidate from this grid.
    /// Eligibility and final structure starts do not affect this exclusion.
    ///
    /// # Errors
    /// Rejects radii beyond 0 through 16 chunks or unrepresentable coordinates.
    pub fn clear_of_candidates(
        self,
        seed: i64,
        center: [i32; 2],
        radius: i32,
    ) -> Result<bool, Error> {
        if !(0..=16).contains(&radius) {
            return Err(Error::Field("chunk_count"));
        }
        let shift = |axis: i32, delta| axis.checked_add(delta).ok_or(Error::Coordinate(center));
        let [x, z] = center;
        let lo = [shift(x, -radius)?, shift(z, -radius)?];
        let hi = [shift(x, radius)?, shift(z, radius)?];
        let [min_x, min_z] = self.cell(lo);
        let [max_x, max_z] = self.cell(hi);
        // Only one position per village cell can be relevant. Check the
        // inclusive square against those cells instead of all 441 chunks.
        for gx in min_x..=max_x {
            for gz in min_z..=max_z {
                let [vx, vz] = self.position(seed, [gx, gz])?;
                if (lo[0]..=hi[0]).contains(&vx) && (lo[1]..=hi[1]).contains(&vz) {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
}

/// Java's `legacy_type_1` frequency test on a candidate chunk. The bound
/// is the reciprocal of the configured float frequency truncated to an integer.
///
/// # Errors
/// Fails for nonpositive bounds.
pub fn legacy_outpost(seed: i64, [x, z]: [i32; 2], bound: i32) -> Result<bool, InvalidBound> {
    let mut random = WorldgenRandom::new(LegacyRandom::new(0));
    let group = (x >> 4) ^ ((z >> 4) << 4);
    random.set_seed(seed ^ i64::from(group));
    // The historical reducer consumes one full int before the bounded draw.
    let _ = random.next_int();
    Ok(random.next_int_bound(bound)? == 0)
}

/// The historical `legacy_type_2` treasure test draws once with the
/// fixed salt 10387320, independent of the placement grid salt.
#[must_use]
pub fn legacy_treasure(seed: i64, [x, z]: [i32; 2], frequency: f32) -> bool {
    let mut random = WorldgenRandom::new(LegacyRandom::new(0));
    random.set_large_feature_with_salt(seed, x, z, 10_387_320);
    random.next_float() < frequency
}

/// Does an inclusive, already adjusted start box overlap the target's
/// horizontal footprint? Y is irrelevant to reference creation.
#[must_use]
pub fn intersects([cx, cz]: [i32; 2], min: [i32; 3], max: [i32; 3]) -> bool {
    let (x, z) = (i64::from(cx) * 16, i64::from(cz) * 16);
    i64::from(max[0]) >= x
        && i64::from(min[0]) <= x + 15
        && i64::from(max[2]) >= z
        && i64::from(min[2]) <= z + 15
}

/// Pack signed X in the low word and signed Z in the high word.
#[must_use]
pub fn pack([x, z]: [i32; 2]) -> i64 {
    (i64::from(z) << 32) | i64::from(x.cast_unsigned())
}

/// Return the packed reference array for one structure type in Java set
/// iteration order. The provider checks world bounds and supplies only
/// owners whose adjusted start boxes intersect the target. Ignore owners
/// beyond radius eight and repeated coordinates.
///
/// The set is bounded by the 17 by 17 footprint even with repeated inputs.
pub fn references(target: [i32; 2], owners: impl IntoIterator<Item = [i32; 2]>) -> Vec<i64> {
    let mut seen = [false; 17 * 17];
    let mut sources = Vec::new();
    for owner in owners {
        if owner[0].abs_diff(target[0]) > 8 || owner[1].abs_diff(target[1]) > 8 {
            continue;
        }
        let [x, z] = [0, 1].map(|i| (owner[i] - target[i] + 8).cast_unsigned() as usize);
        if !std::mem::replace(&mut seen[x * 17 + z], true) {
            sources.push(owner);
        }
    }
    // ChunkGenerator scans X in the outer loop, then Z.
    sources.sort_unstable();
    ordered(&sources)
}

// Match LongOpenHashSet.toLongArray. New chunk reference sets start with
// 32 slots. Zero is stored separately and visited first, followed by the
// occupied slots in descending order. Rehash visits the old slots in the
// same order. The eight-chunk halo permits at most 289 distinct sources.
fn ordered(sources: &[[i32; 2]]) -> Vec<i64> {
    if sources.is_empty() {
        return Vec::new();
    }
    if let [source] = sources {
        return vec![pack(*source)];
    }
    let mut slots = vec![0; 32];
    let mut zero = false;
    for (i, &source) in sources.iter().enumerate() {
        let value = pack(source);
        if value == 0 {
            zero = true;
        } else {
            insert(&mut slots, value);
        }
        if i + 1 > slots.len() * 3 / 4 {
            let mut larger = vec![0; slots.len() * 2];
            for &old in slots.iter().rev().filter(|&&v| v != 0) {
                insert(&mut larger, old);
            }
            slots = larger;
        }
    }
    let mut values = Vec::with_capacity(sources.len());
    if zero {
        values.push(0);
    }
    values.extend(slots.into_iter().rev().filter(|&v| v != 0));
    values
}

fn insert(slots: &mut [i64], value: i64) {
    let product = value.cast_unsigned().wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let hash = product ^ (product >> 32);
    let bytes = (hash ^ (hash >> 16)).to_le_bytes();
    // Only the low nine bits can be addressed within a single halo.
    let mask = slots.len() - 1;
    let mut index = usize::from(u16::from_le_bytes([bytes[0], bytes[1]])) & mask;
    while slots[index] != 0 {
        index = (index + 1) & mask;
    }
    slots[index] = value;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stock_trial_chamber_and_negative_cells() {
        let grid = Grid::new(34, 12, 94_251_327, Spread::Linear).unwrap();
        assert_eq!(grid.candidate(12345, [1024, 1024]).unwrap(), [1022, 1029]);
        assert_eq!(grid.cell([-1, -35]), [-1, -2]);
        assert_eq!(grid.cell([-34, -68]), [-1, -2]);
        assert!(matches!(
            grid.position(0, [i32::MAX, i32::MIN]),
            Err(Error::Coordinate(_))
        ));
    }

    #[test]
    fn invalid_grids_do_not_reach_java_random() {
        for (spacing, separation, salt) in
            [(0, 0, 1), (4097, 0, 0), (2, 2, 0), (2, -1, 0), (2, 1, -1)]
        {
            assert!(Grid::new(spacing, separation, salt, Spread::Triangular).is_err());
        }
        let exact = Grid::new(1, 0, 0, Spread::Linear).unwrap();
        let edge = [i32::MIN, i32::MAX];
        assert_eq!(exact.candidate(i64::MIN, edge).unwrap(), edge);
    }

    #[test]
    fn outpost_gate_and_candidate_box_include_the_last_chunk() {
        let grid = Grid::new(64, 63, 0, Spread::Linear).unwrap();
        assert!(!grid.clear_of_candidates(0, [-10, 10], 10).unwrap());
        assert!(grid.clear_of_candidates(0, [-11, 10], 10).unwrap());
        assert!(grid.clear_of_candidates(0, [i32::MAX, 0], 10).is_err());
        assert!(grid.clear_of_candidates(0, [0, 0], 17).is_err());
        assert!(legacy_outpost(12345, [-1_554_704, 809_517], 5).unwrap());
        assert!(legacy_outpost(0, [0, 0], 0).is_err());
    }

    #[test]
    fn references_clip_deduplicate_and_rehash_in_scan_order() {
        let all = (-8..=8)
            .flat_map(|x| (-8..=8).map(move |z| [x, z]))
            .collect::<Vec<_>>();
        let expected = references([0, 0], all.iter().copied());
        assert_eq!(expected.len(), 289);
        assert_eq!(expected[0], 0);
        let extra = [[-9, 0], [8, 9], [i32::MAX, i32::MIN]];
        let shuffled = all
            .iter()
            .rev()
            .copied()
            .chain(extra)
            .chain(all.iter().copied());
        assert_eq!(references([0, 0], shuffled), expected);
        assert_eq!(
            references([i32::MIN, 0], [[i32::MAX, 0], [i32::MIN, -1]]),
            [pack([i32::MIN, -1])]
        );
    }

    #[test]
    fn bounds_touching_a_negative_edge_include_the_chunk() {
        assert!(intersects([-1, 0], [-32, 50, 15], [-16, 60, 20]));
        assert!(!intersects([-1, 0], [-32, 50, 15], [-17, 60, 20]));
        assert!(!intersects([i32::MAX, i32::MIN], [0; 3], [1; 3]));
    }
}
