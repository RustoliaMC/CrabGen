//! Apply the Java 26.4 initial creature rules to a decorated, lit chunk.
//!
//! Use the center chunk after feature and light propagation. The generation
//! attempt's horizontal clamp keeps the collision box inside this chunk.
//! Each plan gets its own region stream, independent of feature decoration.
//! Persistence, live spawning and game ticks are separate operations.
//!
//! ```no_run
//! use crabgen_data::DataPack;
//! use crabgen_java_26_4::{
//!     light, neighborhood::DecorationChunk, population_rules::{Plan, Rules}, terrain::Terrain,
//! };
//!
//! fn plan(terrain: &Terrain, chunk: &DecorationChunk, light: &[light::Section; 26])
//!     -> Result<Plan, Box<dyn std::error::Error>>
//! {
//!     let data = DataPack::open("test/runs/data-dev/26.4")?;
//!     let rules = Rules::load(&data, terrain)?;
//!     Ok(rules.plan(terrain, chunk, light)?)
//! }
//! ```

mod blocks;
mod profiles;
mod species;
#[cfg(test)]
mod tests;

use crate::{
    decoration::{self, HeightSource, PlacementContext},
    heightmaps, light,
    neighborhood::DecorationChunk,
    population::{
        self, Bounds, Candidate, Creature, Inhabitant, Population, PopulationWorld, Screen, Summary,
    },
    simple_blocks::region_random,
    spawn_traits::SpawnTraits,
    terrain::Terrain,
};
use blocks::Cell;
pub(crate) use blocks::no_collision;
use crabgen_data::{DataPack, blocks::StateId};
use crabgen_worldgen::random::Xoroshiro;
pub use profiles::{Gene, Horn, Horse};
pub(crate) use species::farm_profile;
pub use species::{Appearance, SpeciesRules};

type Pos = [i32; 3];

/// An invalid profile, a missing live input or inconsistent group order.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The local cache could not supply required tags.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// The population tables or placement loop failed.
    #[error(transparent)]
    Population(#[from] population::Error),
    /// A shared block predicate was unavailable.
    #[error(transparent)]
    State(#[from] decoration::Error),
    /// A heightmap or block tag could not be loaded.
    #[error(transparent)]
    Tags(#[from] heightmaps::Error),
    /// A required biome tag could not be resolved.
    #[error(transparent)]
    Biomes(#[from] crate::placement::Error),
    /// Required registry content was missing or malformed.
    #[error("invalid population registry data for {0}")]
    Registry(&'static str),
    /// The preceding member did not match the current accepted population count.
    #[error("invalid initial population group order for {0:?}")]
    Group(Creature),
}

/// An accepted creature before UUID assignment and entity serialization.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Resident {
    /// Absolute location, yaw and placement attempt.
    pub request: Inhabitant,
    /// Region-derived follow range modifier and handedness.
    pub traits: SpawnTraits,
    /// Initial age in ticks, negative for juveniles.
    pub age: i32,
    /// Species-specific choices made during finalization.
    pub appearance: Appearance,
}

/// A populated chunk in insertion order.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// Totals for the initial population pass.
    pub summary: Summary,
    /// All accepted inhabitants, ordered by group and member.
    pub inhabitants: Vec<Resident>,
}

/// Share one immutable profile across the workers of a normal Overworld.
#[derive(Debug)]
pub struct Rules {
    population: Population,
    cells: Box<[Cell]>,
    void_air: StateId,
    variants: SpeciesRules,
}

impl Rules {
    /// Resolve the 26.4 placement rules from the same data as the terrain.
    ///
    /// # Errors
    ///
    /// Fails on incomplete or incompatible reports, tags or biome definitions.
    pub fn load(data: &DataPack, terrain: &Terrain) -> Result<Self, Error> {
        Ok(Self {
            population: Population::load(data)?,
            cells: blocks::load(data, terrain.blocks())?,
            void_air: terrain
                .blocks()
                .default_state("minecraft:void_air")
                .ok_or(Error::Registry("void air"))?,
            variants: SpeciesRules::load(data)?,
        })
    }

    /// Plan a fresh chunk's initial creatures with default spawning enabled.
    /// Supply the same registry and seed used to generate `chunk`.
    ///
    /// # Errors
    ///
    /// Returns an error on missing inputs, coordinate overflow or failed
    /// finalization. No entities are submitted if a plan fails.
    pub fn plan(
        &self,
        terrain: &Terrain,
        chunk: &DecorationChunk,
        light: &[light::Section; light::SECTIONS],
    ) -> Result<Plan, Error> {
        self.plan_with_border(terrain, chunk, light, &|at| {
            at.into_iter()
                .all(|v| (-29_999_984..29_999_984).contains(&v))
        })
    }

    /// Plan initial creatures with the world's configured horizontal border.
    ///
    /// `contains` checks the absolute integer X/Z of the original block.
    /// Include the minimum edges and exclude the maximum edges. Foxes and
    /// pandas use unrestricted placement, so they bypass this check. Skip
    /// the entire call when the `spawn_mobs` game rule is false.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`Self::plan`].
    pub fn plan_with_border(
        &self,
        terrain: &Terrain,
        chunk: &DecorationChunk,
        light: &[light::Section; light::SECTIONS],
        contains: &dyn Fn([i32; 2]) -> bool,
    ) -> Result<Plan, Error> {
        let position = chunk.terrain().position;
        let mut world = Live {
            rules: self,
            terrain,
            chunk,
            light,
            contains,
            region: region_random(terrain.seed(), position),
            inhabitants: Vec::new(),
            failure: None,
        };
        let summary = self
            .population
            .populate(&mut world, terrain.seed(), position);
        if let Some(error) = world.failure {
            return Err(error);
        }
        Ok(Plan {
            summary: summary?,
            inhabitants: world.inhabitants,
        })
    }
}

struct Live<'a> {
    rules: &'a Rules,
    terrain: &'a Terrain,
    chunk: &'a DecorationChunk,
    light: &'a [light::Section; light::SECTIONS],
    contains: &'a dyn Fn([i32; 2]) -> bool,
    region: Xoroshiro,
    inhabitants: Vec<Resident>,
    failure: Option<Error>,
}

impl<'a> Live<'a> {
    fn spawn_biome(&self, [x, y, z]: Pos) -> Option<&'a str> {
        let index = self.index([x, y.clamp(-64, 319), z])?;
        self.terrain
            .biomes()
            .name(*self.chunk.terrain().biomes.get(index)?)
    }

    fn index(&self, [x, y, z]: Pos) -> Option<usize> {
        if [x >> 4, z >> 4] != self.chunk.terrain().position || !(-64..320).contains(&y) {
            return None;
        }
        usize::try_from((y + 64) * 256 + (z & 15) * 16 + (x & 15)).ok()
    }

    fn cell(&self, at: Pos) -> Option<Cell> {
        self.rules
            .cells
            .get(usize::from(self.block(at)?.get()))
            .copied()
    }

    fn valid_ground(&self, candidate: Candidate) -> Option<bool> {
        let kind = candidate.group.creature;
        if !kind.on_ground() {
            return Some(true);
        }
        let [x, y, z] = candidate.block;
        Some(
            (self.contains)([x, z])
                && self.cell([x, y - 1, z])?.ground(kind)
                && self.cell(candidate.block)?.empty(kind)
                && self.cell([x, y + 1, z])?.empty(kind),
        )
    }

    fn valid_placement(&self, candidate: Candidate) -> Option<bool> {
        let kind = candidate.group.creature;
        let [x, y, z] = candidate.rule_block;
        let floor = self.cell([x, y - 1, z])?;
        let alternate = kind == Creature::PolarBear
            && self
                .rules
                .variants
                .polar
                .contains(self.biome(candidate.rule_block)?);
        Some(
            (kind != Creature::Turtle || y < 67)
                && floor.supports(kind, alternate)
                && brightness(self.light, candidate.rule_block) > 8,
        )
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "floored and ceiled coordinates remain inside a validated chunk"
    )]
    fn intersects(&self, bounds: Bounds, test: impl Fn(Cell, Pos) -> bool) -> Option<bool> {
        // Coordinates were width-clamped to this chunk. Java excludes touching faces.
        let [left, bottom, front] = bounds.min.map(|v| v.floor() as i32);
        let [right, top, back] = bounds.max.map(|v| v.ceil() as i32);
        for y in bottom..top {
            for z in front..back {
                for x in left..right {
                    let at = [x, y, z];
                    if test(self.cell(at)?, at) {
                        return Some(true);
                    }
                }
            }
        }
        Some(false)
    }
}

impl PlacementContext for Live<'_> {
    fn biome(&self, at: Pos) -> Option<&str> {
        self.spawn_biome(at)
    }

    fn height(&self, source: HeightSource, [x, z]: [i32; 2]) -> Option<i32> {
        let HeightSource::Live(kind) = source else {
            return None;
        };
        self.index([x, 0, z])?;
        self.chunk
            .live()
            .get(kind)
            .first_available(u8::try_from(x & 15).ok()?, u8::try_from(z & 15).ok()?)
    }

    fn block(&self, at: Pos) -> Option<StateId> {
        if !(-64..320).contains(&at[1]) {
            return Some(self.rules.void_air);
        }
        self.chunk.terrain().blocks.get(self.index(at)?).copied()
    }
}

impl PopulationWorld for Live<'_> {
    fn land_pathfindable(&self, at: Pos) -> Result<bool, population::Error> {
        Ok(self.cell(at).ok_or(population::Error::Path(at))?.path())
    }

    fn screen(&mut self, c: Candidate) -> Result<Screen, population::Error> {
        let missing = || population::Error::Screen(c.block);
        if !self.valid_ground(c).ok_or_else(missing)? {
            return Ok(Screen::Blocked);
        }
        if self
            .intersects(c.bounds, |cell, at| cell.collides(at, c.bounds))
            .ok_or_else(missing)?
            || !self.valid_placement(c).ok_or_else(missing)?
        {
            return Ok(Screen::Retry);
        }
        Ok(Screen::Ready)
    }

    fn spawn(&mut self, request: Inhabitant) -> Result<bool, population::Error> {
        let c = request.candidate;
        if self
            .intersects(c.bounds, |cell, _| cell.liquid())
            .ok_or(population::Error::Spawn(c.block))?
        {
            return Ok(false);
        }
        let biome = self
            .spawn_biome(c.rule_block)
            .ok_or(population::Error::Biome(c.rule_block))?;
        let previous = self.inhabitants.last().filter(|_| c.accepted != 0);
        match self
            .rules
            .variants
            .finalize(request, biome, previous, &mut self.region)
        {
            Ok(resident) => {
                self.inhabitants.push(resident);
                Ok(true)
            }
            Err(error) => {
                self.failure = Some(error);
                Err(population::Error::Spawn(c.block))
            }
        }
    }
}

fn brightness(light: &[light::Section; light::SECTIONS], [x, y, z]: Pos) -> u8 {
    let index = y.div_euclid(16) - i32::from(light::MIN_SECTION);
    let Some((index, section)) = usize::try_from(index)
        .ok()
        .and_then(|i| light.get(i).map(|s| (i, s)))
    else {
        return if y >= 320 { 15 } else { 0 };
    };
    let cell = ((x & 15) + 16 * (z & 15) + 256 * (y & 15)).cast_unsigned() as usize;
    let nibble = |layer: &light::Layer| (layer[cell / 2] >> ((cell & 1) * 4)) & 15;
    let sky = section.sky.as_ref().map_or_else(
        || {
            if light.iter().skip(index + 1).any(|s| s.sky.is_some()) {
                0
            } else {
                15
            }
        },
        nibble,
    );
    sky.max(section.block.as_ref().map_or(0, nibble))
}
