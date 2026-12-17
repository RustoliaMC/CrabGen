//! Seeded ring layout and pre-zoom preferred biome search.

use super::{Error, Rings};
use crate::biomes::Biomes;
use crabgen_worldgen::random::{LegacyRandom, RandomSource};
use std::f64::consts::TAU;

#[derive(Debug)]
struct Origin {
    chunk: [i32; 2],
    random: LegacyRandom,
}

impl Rings {
    /// Generate all normal Overworld stronghold candidates in ring order.
    ///
    /// Use the world seed that initialized `biomes`. The search tests raw
    /// climate samples at block Y zero, before biome zoom. It visits each
    /// candidate with its own climate cursor and deterministic random fork.
    /// Compute the list once per world and share it across chunk workers.
    /// This method runs on the calling thread.
    ///
    /// # Errors
    ///
    /// Returns an error for unsupported settings, unknown preferred biomes
    /// or an invalid random draw bound.
    pub fn positions(&self, seed: i64, biomes: &Biomes) -> Result<Vec<[i32; 2]>, Error> {
        let preferred = self
            .preferred_biomes
            .iter()
            .map(|name| biomes.id(name).ok_or(Error::Field("preferred_biomes")))
            .collect::<Result<Vec<_>, _>>()?;
        self.origins(seed)?
            .into_iter()
            .map(|origin| {
                let mut lookup = biomes.noise_cursor();
                origin.relocate(|at| preferred.contains(&lookup(at)))
            })
            .collect()
    }

    fn origins(&self, seed: i64) -> Result<Vec<Origin>, Error> {
        if !(1..=4095).contains(&self.count)
            || !(1..=1023).contains(&self.spread)
            || !(0..=1023).contains(&self.distance)
        {
            return Err(Error::Field("stronghold rings"));
        }
        let mut random = LegacyRandom::new(seed);
        let mut positions = Vec::with_capacity(self.count.cast_unsigned() as usize);
        let mut angle = random.next_double() * TAU;
        let mut ring = 0;
        let mut spread = self.spread;
        let mut occupied = 0;
        for index in 0..self.count {
            let radius = f64::from(self.distance * (4 + ring * 6))
                + (random.next_double() - 0.5) * (f64::from(self.distance) * 2.5);
            let chunk = [
                round_chunk(angle.cos() * radius),
                round_chunk(angle.sin() * radius),
            ];
            // Fork before stepping the angle, even if no preferred biome exists.
            positions.push(Origin {
                chunk,
                random: random.fork(),
            });
            angle += TAU / f64::from(spread);
            occupied += 1;
            if occupied == spread {
                ring += 1;
                occupied = 0;
                // The final angular step uses the remaining count including
                // the current zero-based index. Changing this rotates the tail.
                spread = (spread + 2 * spread / (ring + 1)).min(self.count - index);
                angle += random.next_double() * TAU;
            }
        }
        Ok(positions)
    }
}

impl Origin {
    fn relocate(mut self, mut preferred: impl FnMut([i32; 3]) -> bool) -> Result<[i32; 2], Error> {
        // The search starts at block 8 in each horizontal axis and spans a
        // square of radius 112 blocks. Both endpoints are included.
        let [cx, cz] = self.chunk.map(|c| c * 16 + 8);
        let mut selected = self.chunk;
        let mut matches = 0;
        for z in (cz - 112..=cz + 112).step_by(4) {
            for x in (cx - 112..=cx + 112).step_by(4) {
                if preferred([x, 0, z]) {
                    matches += 1;
                    // Reservoir sampling takes no random draw for the first hit.
                    if matches == 1 || self.random.next_int_bound(matches)? == 0 {
                        selected = [x.div_euclid(16), z.div_euclid(16)];
                    }
                }
            }
        }
        Ok(selected)
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "The bounded ring radius fits in signed chunk coordinates"
)]
fn round_chunk(value: f64) -> i32 {
    // Java Math.round chooses the larger integer on a half-way tie.
    let lower = value.floor();
    lower as i32 + i32::from(value - lower >= 0.5)
}

#[cfg(test)]
mod tests;
