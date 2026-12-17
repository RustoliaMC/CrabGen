//! Column extensions used on either side of the normal 26.4 material pass.
//!
//! Select the biome once at the original first unoccupied Y. In eroded
//! badlands, extend the noise column before choosing materials. In frozen
//! oceans, place ice and snow after choosing materials. All mutable state
//! is confined to the supplied column.

mod temperature;
#[cfg(test)]
mod tests;

use crate::{
    aquifer::Substance,
    density::{self, Router},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_worldgen::{
    noise::NormalNoise,
    random::{InvalidBound, PositionalRandom, RandomSource, Xoroshiro, XoroshiroFactory},
};
pub(crate) use temperature::Simplex;
pub use temperature::Temperature;

const SEA_LEVEL: i32 = 63;
const BOTTOM: i32 = -64;
const TOP: i32 = 319;
const HEIGHT: usize = 384;

/// Failure to initialize or apply a surface extension.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A named pillar noise could not be compiled.
    #[error(transparent)]
    Noise(#[from] density::Error),
    /// A required material is missing from the registry.
    #[error("missing extension material {0}")]
    MissingBlock(&'static str),
    /// A material column contains an unknown state ID.
    #[error("unknown block state ID {0:?}")]
    UnknownState(StateId),
    /// The random source rejected a draw.
    #[error(transparent)]
    Random(#[from] InvalidBound),
}

/// Immutable seeded inputs shared by all Overworld columns.
#[derive(Debug)]
pub struct Extensions {
    badlands: ExtensionNoises,
    iceberg: ExtensionNoises,
    random: XoroshiroFactory,
    temperature: Temperature,
    materials: Materials,
}

impl Extensions {
    /// Build both extensions with the same seed, router, cache and registry
    /// as [`crate::surface::Surface`].
    ///
    /// # Errors
    ///
    /// Rejects missing noise parameters, unavailable material states and
    /// invalid random bounds.
    pub fn new(
        seed: i64,
        router: &Router,
        data: &DataPack,
        registry: &BlockRegistry,
    ) -> Result<Self, Error> {
        Ok(Self {
            badlands: ExtensionNoises::new(router, data, "badlands")?,
            iceberg: ExtensionNoises::new(router, data, "iceberg")?,
            random: Xoroshiro::new(seed).fork_positional(),
            temperature: Temperature::new()?,
            materials: Materials::new(registry)?,
        })
    }

    /// Access the fixed samplers for temperature-dependent material rules.
    #[must_use]
    pub fn temperature(&self) -> &Temperature {
        &self.temperature
    }

    /// Determine whether the frozen ocean iceberg loses two blocks of relief.
    /// Use `deep = true` for `minecraft:deep_frozen_ocean`.
    #[must_use]
    pub fn melts(&self, x: i32, z: i32, deep: bool) -> bool {
        let base = if deep { 0.5 } else { 0.0 };
        self.temperature.at([x, SEA_LEVEL, z], base, true) > 0.1
    }

    /// Extend an eroded badlands column before material assignment. Indices
    /// 0 through 383 correspond to Y = −64 through 319, bottom first.
    pub fn eroded_badlands(&self, x: i32, z: i32, column: &mut [Substance; HEIGHT]) {
        let strength = self.badlands.strength(x, z, 0.2);
        if strength <= 0.0 {
            return;
        }
        let roof = (self.badlands.roof(x, z, 0.75) * 50.0).ceil() + 24.0;
        let top = 64.0 + (strength * strength * 2.5).min(roof);
        raise_badlands(column, truncate(top.floor()));
    }

    /// Apply the frozen ocean extension after filling the column with states.
    /// Positions use absolute X and Z and the same bottom-first Y order as
    /// [`Self::eroded_badlands`]. Use [`Self::melts`] for `melt_slightly`.
    ///
    /// `min_surface_level` is the floored preliminary surface at (X, 0, Z)
    /// plus [`crate::surface::Surface::depth`] minus eight.
    ///
    /// # Errors
    ///
    /// Rejects unknown IDs or invalid random draw bounds before any writes.
    pub fn frozen_ocean(
        &self,
        x: i32,
        z: i32,
        min_surface_level: i32,
        melt_slightly: bool,
        column: &mut [StateId; HEIGHT],
    ) -> Result<(), Error> {
        if let Some(&id) = column.iter().max()
            && usize::from(id.get()) >= self.materials.targets.len()
        {
            return Err(Error::UnknownState(id));
        }
        let strength = self.iceberg.strength(x, z, 1.28);
        if strength <= 1.8 {
            return Ok(());
        }
        let roof = (self.iceberg.roof(x, z, 1.17) * 40.0).ceil() + 14.0;
        let mut height = (strength * strength * 1.2).min(roof);
        if melt_slightly {
            height -= 2.0;
        }
        if height <= 2.0 {
            return Ok(());
        }
        let mut random = self.random.at(x, 0, z);
        self.materials
            .place(column, min_surface_level, height, &mut random)?;
        Ok(())
    }
}

#[derive(Debug)]
struct ExtensionNoises {
    surface: NormalNoise,
    pillar: NormalNoise,
    roof: NormalNoise,
}

impl ExtensionNoises {
    fn new(router: &Router, data: &DataPack, family: &str) -> Result<Self, density::Error> {
        let load = |part| router.noise(data, &format!("minecraft:{family}_{part}"));
        Ok(Self {
            surface: load("surface")?,
            pillar: load("pillar")?,
            roof: load("pillar_roof")?,
        })
    }

    fn strength(&self, x: i32, z: i32, frequency: f64) -> f64 {
        let (x, z) = (f64::from(x), f64::from(z));
        let surface = f64::from(self.surface.sample_2d(x, z)) * 8.25;
        // Only the pillar scale is applied in single precision.
        let pillar = self.pillar.sample_2d(x * frequency, z * frequency) * 15.0;
        surface.abs().min(f64::from(pillar))
    }

    fn roof(&self, x: i32, z: i32, frequency: f64) -> f64 {
        let value = self
            .roof
            .sample_2d(f64::from(x) * frequency, f64::from(z) * frequency);
        (f64::from(value) * 1.5).abs()
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Java narrows double to int toward zero"
)]
fn truncate(y: f64) -> i32 {
    y as i32
}

fn raise_badlands(column: &mut [Substance; HEIGHT], top: i32) {
    let first_air = column
        .iter()
        .rposition(|&cell| cell != Substance::Air)
        .map_or(0, |index| index + 1);
    let end = (top.clamp(BOTTOM - 1, TOP) - BOTTOM + 1).cast_unsigned() as usize;
    if end <= first_air {
        return;
    }
    // Check for exposed water all the way to the first solid, including
    // under a lava pocket. Fill only the uninterrupted run of air.
    if column[..first_air]
        .iter()
        .rev()
        .take_while(|&&cell| cell != Substance::Solid)
        .any(|&cell| cell == Substance::Water)
    {
        return;
    }
    column[first_air..end].fill(Substance::Solid);
}

#[derive(Debug, Clone, Copy)]
enum Target {
    Air,
    Water,
    Other,
}

#[derive(Debug)]
struct Materials {
    targets: Box<[Target]>,
    ice: StateId,
    snow: StateId,
}

impl Materials {
    fn new(registry: &BlockRegistry) -> Result<Self, Error> {
        let state = |name| {
            registry
                .default_state(name)
                .ok_or(Error::MissingBlock(name))
        };
        let mut targets = Vec::with_capacity(registry.state_count());
        for number in (0..=u16::MAX).take(registry.state_count()) {
            let id = StateId::new(number);
            let block = registry.state(id).ok_or(Error::UnknownState(id))?;
            targets.push(match block.name() {
                "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air" => Target::Air,
                "minecraft:water" => Target::Water,
                _ => Target::Other,
            });
        }
        Ok(Self {
            targets: targets.into_boxed_slice(),
            ice: state("minecraft:packed_ice")?,
            snow: state("minecraft:snow_block")?,
        })
    }

    fn place(
        &self,
        column: &mut [StateId; HEIGHT],
        min_surface_level: i32,
        height: f64,
        random: &mut Xoroshiro,
    ) -> Result<(), InvalidBound> {
        let upper = truncate(f64::from(SEA_LEVEL) + height);
        let lower = truncate(f64::from(SEA_LEVEL) - height - 7.0);
        let snow_limit = 2 + random.next_int_bound(4)?;
        let snow_line = SEA_LEVEL + 18 + random.next_int_bound(10)?;
        let mut snow_count = 0;
        // Above the upper cutoff neither predicate consumes random draws.
        // The original pre-fill top therefore cannot affect the result.
        for (y, state) in (BOTTOM..=TOP).rev().zip(column.iter_mut().rev()) {
            if y >= upper {
                continue;
            }
            if y < min_surface_level {
                break;
            }
            let replace = match self.targets[usize::from(state.get())] {
                Target::Air => random.next_double() > 0.01,
                Target::Water => y > lower && y < SEA_LEVEL && random.next_double() > 0.15,
                Target::Other => false,
            };
            if replace {
                if snow_count <= snow_limit && y > snow_line {
                    *state = self.snow;
                    snow_count += 1;
                } else {
                    *state = self.ice;
                }
            }
        }
        Ok(())
    }
}
