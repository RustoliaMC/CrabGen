//! The world stream draws the ring coordinates and forks once per search.

use super::{Error, InvalidBound, LegacyRandom, RandomSource};
use std::f64::consts::{PI, TAU};

/// Unrelocated ring position with an independent climate-search stream.
#[derive(Debug)]
pub struct Origin {
    chunk: [i32; 2],
    random: LegacyRandom,
}

impl Origin {
    /// Whether the 112-block biome search could select this owner chunk.
    #[must_use]
    pub fn near(&self, chunk: [i32; 2]) -> bool {
        (0..2).all(|i| self.chunk[i].abs_diff(chunk[i]) <= 7)
    }

    /// Use a fresh biome cursor for each search. Replaying this origin
    /// never affects the random state of other positions.
    ///
    /// # Errors
    /// Returns an error if a reservoir sampling bound is invalid.
    pub fn relocate(
        &self,
        preferred: impl FnMut([i32; 3]) -> bool,
    ) -> Result<[i32; 2], InvalidBound> {
        relocate(self.chunk, &mut self.random.clone(), preferred)
    }

    /// Relocate in a fixed preferred biome, drawing uniform block offsets.
    ///
    /// # Errors
    /// Returns an error if a random bound is invalid.
    pub fn flat(&self) -> Result<[i32; 2], InvalidBound> {
        let mut random = self.random.clone();
        let mut offset = |chunk: i32| -> Result<i32, InvalidBound> {
            Ok((chunk * 16 + 8 - 112 + random.next_int_bound(225)?).div_euclid(16))
        };
        let [x, z] = self.chunk;
        Ok([offset(x)?, offset(z)?])
    }
}

/// Draw all stock ring origins and fork their relocation streams in order.
///
/// # Errors
/// Rejects settings other than the supported distance, spread and count.
pub fn origins(
    seed: i64,
    distance: i32,
    mut spread: i32,
    count: i32,
) -> Result<Vec<Origin>, Error> {
    let mut positions = Vec::new();
    if (distance, spread, count) != (32, 3, 128) {
        return Err(Error::Field("concentric_rings"));
    }
    let mut random = LegacyRandom::new(seed);
    let mut angle = random.next_double() * PI * 2.0;
    let mut ring = 0;
    let mut index = 0;
    for i in 0..count {
        let radius = f64::from(4 * distance + distance * ring * 6)
            + (random.next_double() - 0.5) * (f64::from(distance) * 2.5);
        let pos = [rounded(angle.cos() * radius), rounded(angle.sin() * radius)];
        positions.push(Origin {
            chunk: pos,
            random: random.fork(),
        });
        angle += TAU / f64::from(spread);
        index += 1;
        if index == spread {
            ring += 1;
            index = 0;
            spread += 2 * spread / (ring + 1);
            spread = spread.min(count - i);
            angle += random.next_double() * PI * 2.0;
        }
    }
    Ok(positions)
}

// With the pinned ring count and distance both coordinates fit in an i32.
// Java Math.round chooses the larger integer at a half, even below zero.
#[expect(clippy::cast_possible_truncation, reason = "bounded stock rings")]
fn rounded(n: f64) -> i32 {
    let low = n.floor();
    (low + f64::from(n - low >= 0.5)) as i32
}

pub(super) fn relocate(
    [x, z]: [i32; 2],
    random: &mut LegacyRandom,
    mut preferred: impl FnMut([i32; 3]) -> bool,
) -> Result<[i32; 2], InvalidBound> {
    let mut target = [x, z];
    let mut count = 0;
    // The resolver sees block positions corresponding to quarts. Iterate
    // X fastest over the 112-block radius and reservoir-sample matching
    // quarts. The first match needs no random draw.
    for dz in -28..=28 {
        for dx in -28..=28 {
            let bx = x * 16 + 8 + dx * 4;
            let bz = z * 16 + 8 + dz * 4;
            if preferred([bx, 0, bz]) {
                count += 1;
                if count == 1 || random.next_int_bound(count)? == 0 {
                    target = [bx >> 4, bz >> 4];
                }
            }
        }
    }
    Ok(target)
}
