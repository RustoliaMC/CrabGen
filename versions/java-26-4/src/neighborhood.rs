//! Mutable decoration inputs and diagnostic placement passes over carved terrain.
//!
//! Adjacent centers share actual chunk buffers. Serialize overlapping passes
//! and wait for all writes before encoding or lighting a target.

use crate::{
    branches::{self, Branches},
    decoration::{self, HeightSource, Modifiers, PlacementContext},
    deposits::{self, Deposits},
    freeze::{self, Freeze},
    geode::{self, Geode},
    heightmaps::{self, Heightmap, Heightmaps, Kind, Rules, VOLUME},
    lake::{self, Lake},
    magma::{self, Magma},
    ores::{self, OreWorld, Ores},
    postprocess,
    simple_blocks::{self, SimpleBlocks},
    terrain::{Chunk, Terrain},
};
use crabgen_data::{DataPack, blocks::StateId};
use crabgen_worldgen::random::{WorldgenRandom, Xoroshiro};

mod pending;
use pending::Pending;
pub use pending::{BlockTick, FluidTick};

#[cfg(test)]
mod tests;

/// Failure building or modifying a fresh feature neighborhood.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Missing registry input.
    #[error("required registry entry not found: {0}")]
    Registry(&'static str),
    /// Inconsistent chunk data.
    #[error("invalid decoration input for chunk {0:?}")]
    Chunk([i32; 2]),
    /// Invalid neighborhood order or missing neighbor.
    #[error("expected chunk {expected:?}, got {actual:?}")]
    Position {
        /// Required chunk X and Z.
        expected: [i32; 2],
        /// Provided chunk X and Z.
        actual: [i32; 2],
    },
    /// Could not prime terrain heightmaps.
    #[error(transparent)]
    Heights(#[from] heightmaps::Error),
    /// Invalid feature selection or placement chain.
    #[error(transparent)]
    Placement(#[from] decoration::Error),
    /// A configured selector or sequence failed.
    #[error(transparent)]
    Branch(#[from] branches::Error),
    /// A lava lake failed.
    #[error(transparent)]
    Lake(#[from] lake::Error),
    /// An amethyst geode failed.
    #[error(transparent)]
    Geode(#[from] geode::Error),
    /// An underwater magma feature failed.
    #[error(transparent)]
    Magma(#[from] magma::Error),
    /// A simple block provider or placement failed.
    #[error(transparent)]
    Simple(#[from] simple_blocks::Error),
    /// A configured ore failed.
    #[error(transparent)]
    Ore(#[from] ores::Error),
    /// A spring or disk failed.
    #[error(transparent)]
    Deposit(#[from] deposits::Error),
    /// A snow or ice placement failed.
    #[error(transparent)]
    Freeze(#[from] freeze::Error),
    /// Required postprocessing states are missing.
    #[error(transparent)]
    Block(#[from] crabgen_data::blocks::Error),
}

/// A mutable terrain chunk between carving and completion of nearby decorations.
#[derive(Debug)]
pub struct DecorationChunk {
    terrain: Chunk,
    pending: Pending,
    live: Heightmaps,
    surface: Heightmap,
    floor: Heightmap,
    names: Vec<String>,
    seed: i64,
}

impl DecorationChunk {
    /// Blocks include all writes received from nearby centers so far.
    #[must_use]
    pub const fn terrain(&self) -> &Chunk {
        &self.terrain
    }

    /// Current maps, updated on every block replacement.
    #[must_use]
    pub const fn live(&self) -> &Heightmaps {
        &self.live
    }

    /// Read a frozen generation or live heightmap.
    #[must_use]
    pub fn heightmap(&self, source: HeightSource) -> &Heightmap {
        match source {
            HeightSource::OceanFloorWg => &self.floor,
            HeightSource::WorldSurfaceWg => &self.surface,
            HeightSource::Live(kind) => self.live.get(kind),
        }
    }
}

/// One scheduled ore feature, including all its modifier attempts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    /// Index of the decoration step.
    pub step: u8,
    /// Original placed feature index within this step.
    pub index: u16,
    /// Return value from the complete placement chain.
    pub success: bool,
    /// Random draws through the shared wrapper during this slot.
    pub draws: i32,
}

/// Seeded, immutable rules. Reuse across overlapping centers.
#[derive(Debug)]
pub struct Features<'a> {
    source: &'a Terrain,
    heights: Rules,
    modifiers: Modifiers,
    branches: Branches,
    lake: Lake,
    geode: Geode,
    magma: Magma,
    simple: SimpleBlocks,
    ores: Ores,
    deposits: Deposits,
    freeze: Freeze,
    postprocess: postprocess::Rules,
    void: StateId,
}

/// Reproducible feature subsets for individual parity tests.
/// Each pass starts with fresh carved chunks and omits structure writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Pass {
    /// Regular and scattered ores only.
    Ores,
    /// Ores, disks and springs.
    Deposits,
    /// Ores, disks and springs plus top-layer snow and ice.
    Freeze,
    /// Also include the nested ice-cave ore sequences and lava lakes.
    Lakes,
    /// Add underwater magma, amethyst geodes and direct simple block features.
    Plants,
}

enum Handler {
    Ore,
    Sequence,
    Magma,
    Geode,
    Simple,
    Lake,
    Deposit,
    Freeze,
}

impl<'a> Features<'a> {
    /// Bind placement rules to a loaded normal Overworld.
    ///
    /// # Errors
    ///
    /// Rejects missing registry IDs or unsupported placement data.
    pub fn new(data: &DataPack, source: &'a Terrain) -> Result<Self, Error> {
        let blocks = source.blocks();
        let modifiers = Modifiers::with_blocks(data, blocks)?;
        let branches = Branches::load(data, blocks, &modifiers)?;
        let ores = Ores::load(data, blocks)?.with_branches(blocks, &branches)?;
        Ok(Self {
            source,
            heights: Rules::load(data, blocks)?,
            modifiers,
            simple: SimpleBlocks::load(data, blocks, &branches)?,
            geode: Geode::load(data, blocks, source.seed())?,
            magma: Magma::load(data, blocks)?,
            branches,
            ores,
            lake: Lake::load(data, blocks)?,
            deposits: Deposits::load(data, blocks)?,
            freeze: Freeze::load(data, blocks)?,
            postprocess: postprocess::Rules::load(blocks)?,
            void: blocks
                .default_state("void_air")
                .ok_or(Error::Registry("void_air"))?,
        })
    }

    /// Prime a fresh terrain chunk once, before any placement writes.
    /// Supply terrain generated by this same world.
    ///
    /// # Errors
    ///
    /// Rejects incomplete arrays, invalid positions and unknown state or biome IDs.
    pub fn prepare(&self, terrain: Chunk) -> Result<DecorationChunk, Error> {
        if terrain.biomes.len() != VOLUME
            || terrain.updates.len() != VOLUME
            || terrain
                .position
                .iter()
                .any(|c| !(-1_875_000..1_875_000).contains(c))
        {
            return Err(Error::Chunk(terrain.position));
        }
        let live = self.heights.compute(&terrain.blocks)?;
        let mut seen = 0_u64;
        let mut names = Vec::new();
        for &id in &terrain.biomes {
            let mask = 1_u64
                .checked_shl(u32::from(id.index()))
                .ok_or(Error::Chunk(terrain.position))?;
            if seen & mask == 0 {
                names.push(
                    self.source
                        .biomes()
                        .name(id)
                        .ok_or(Error::Chunk(terrain.position))?
                        .to_owned(),
                );
                seen |= mask;
            }
        }
        Ok(DecorationChunk {
            surface: live.get(Kind::WorldSurface).clone(),
            floor: live.get(Kind::OceanFloor).clone(),
            live,
            pending: Pending::terrain(&terrain),
            terrain,
            names,
            seed: self.source.seed(),
        })
    }

    /// Place all selected ore slots of the center, skipping every other
    /// feature and all structures. This reduced pass is for parity testing.
    /// Inputs are nine exclusive chunks, X varying fastest, northwest first.
    ///
    /// # Errors
    ///
    /// Rejects misordered or mixed-seed inputs and failed placements. On
    /// failure discard the affected working set. Writes are not rolled back.
    pub fn ores_only(&self, chunks: [&mut DecorationChunk; 9]) -> Result<Vec<Slot>, Error> {
        self.diagnostic(chunks, Pass::Ores)
    }

    /// Place ores, springs and disks together in schedule order. Use fresh
    /// chunks instead of first running [`Self::ores_only`]. The neighborhood
    /// layout and discard-on-failure policy are the same for both passes.
    ///
    /// # Errors
    ///
    /// Rejects misordered or mixed-seed inputs and failed placements.
    pub fn with_deposits(&self, chunks: [&mut DecorationChunk; 9]) -> Result<Vec<Slot>, Error> {
        self.diagnostic(chunks, Pass::Deposits)
    }

    fn handler(&self, id: &str, pass: Pass) -> Option<Handler> {
        if self.ores.supports(id) {
            Some(Handler::Ore)
        } else if pass != Pass::Ores && self.deposits.supports(id) {
            Some(Handler::Deposit)
        } else if matches!(pass, Pass::Freeze | Pass::Lakes | Pass::Plants)
            && id == "minecraft:freeze_top_layer"
        {
            Some(Handler::Freeze)
        } else if matches!(pass, Pass::Lakes | Pass::Plants) && id == "minecraft:lake_lava" {
            Some(Handler::Lake)
        } else if matches!(pass, Pass::Lakes | Pass::Plants)
            && id.starts_with("minecraft:ice_cave_ore_")
        {
            Some(Handler::Sequence)
        } else if pass == Pass::Plants && id == "minecraft:amethyst_geode" {
            Some(Handler::Geode)
        } else if pass == Pass::Plants && id == "minecraft:underwater_magma" {
            Some(Handler::Magma)
        } else if pass == Pass::Plants && self.simple.supports(id) {
            Some(Handler::Simple)
        } else {
            None
        }
    }

    /// Run a fixed subset of the schedule at the center of nine exclusive
    /// chunks, X increasing fastest from the northwest. Use the same subset
    /// at every center. No subset produces completed terrain.
    ///
    /// # Errors
    ///
    /// Rejects misordered or mixed-seed inputs and failed placements.
    /// Discard all affected chunks on failure.
    pub fn diagnostic(
        &self,
        chunks: [&mut DecorationChunk; 9],
        pass: Pass,
    ) -> Result<Vec<Slot>, Error> {
        let mut window = Window::new(self, chunks)?;
        let center = window.center();
        let names = window
            .chunks
            .iter()
            .flat_map(|c| c.names.iter().map(String::as_str));
        let plan = self
            .modifiers
            .schedule()
            .plan(self.source.seed(), center, names, false)?;
        let mut random = WorldgenRandom::new(Xoroshiro::new(0));
        let mut slots = Vec::new();
        for entry in plan.entries() {
            let id = self
                .modifiers
                .configured_id(entry.id)
                .ok_or(Error::Registry("placed feature"))?;
            let Some(handler) = self.handler(id, pass) else {
                continue;
            };
            let before = random.count();
            let success = self.modifiers.visit(
                entry,
                center,
                &mut random,
                &mut window,
                |world, feature, at, stream| -> Result<bool, Error> {
                    match handler {
                        Handler::Sequence => self.branches.visit(
                            &self.modifiers,
                            world,
                            feature,
                            at,
                            stream,
                            |world, leaf, at, stream| {
                                Ok(self.ores.place(world, leaf.id, at, stream)?)
                            },
                        ),
                        Handler::Geode => Ok(self.geode.place(world, at, stream)?),
                        Handler::Magma => Ok(self.magma.place(world, at, stream)?),
                        Handler::Simple => Ok(self.simple.place(world, feature, at, stream)?),
                        Handler::Lake => Ok(self.lake.place(world, at, stream)?),
                        Handler::Ore => Ok(self.ores.place(world, feature, at, stream)?),
                        Handler::Deposit => Ok(self.deposits.place(world, feature, at, stream)?),
                        Handler::Freeze => Ok(self.freeze.place(world, at)?),
                    }
                },
            )?;
            slots.push(Slot {
                step: entry.step,
                index: entry.index,
                success,
                draws: random.count().wrapping_sub(before),
            });
        }
        Ok(slots)
    }
}

struct Window<'a> {
    features: &'a Features<'a>,
    region: Xoroshiro,
    chunks: [&'a mut DecorationChunk; 9],
}

impl<'a> Window<'a> {
    fn new(
        features: &'a Features<'a>,
        chunks: [&'a mut DecorationChunk; 9],
    ) -> Result<Self, Error> {
        let [cx, cz] = chunks[4].terrain.position;
        for (i, chunk) in (0..9).zip(&chunks) {
            let expected = [cx + i % 3 - 1, cz + i / 3 - 1];
            let actual = chunk.terrain.position;
            if expected != actual {
                return Err(Error::Position { expected, actual });
            }
            if chunk.seed != features.source.seed() {
                return Err(Error::Chunk(actual));
            }
        }
        let region = simple_blocks::region_random(features.source.seed(), [cx, cz]);
        Ok(Self {
            features,
            region,
            chunks,
        })
    }

    fn center(&self) -> [i32; 2] {
        self.chunks[4].terrain.position
    }

    fn index(&self, x: i32, z: i32) -> Option<usize> {
        let [cx, cz] = self.center();
        neighbor(cx, cz, x, z)
    }
}

fn neighbor(cx: i32, cz: i32, x: i32, z: i32) -> Option<usize> {
    let dx = (x >> 4) - cx + 1;
    let dz = (z >> 4) - cz + 1;
    if !(0..3).contains(&dx) || !(0..3).contains(&dz) {
        return None;
    }
    usize::try_from(dx + 3 * dz).ok()
}

fn cell([x, y, z]: [i32; 3]) -> Option<usize> {
    if !(-64..320).contains(&y) {
        return None;
    }
    usize::try_from((x & 15) + 16 * (z & 15) + 256 * (y + 64)).ok()
}

impl PlacementContext for Window<'_> {
    fn biome(&self, [x, y, z]: [i32; 3]) -> Option<&str> {
        let chunk = &self.chunks[self.index(x, z)?].terrain;
        let id = chunk.biomes[cell([x, y.clamp(-64, 319), z])?];
        self.features.source.biomes().name(id)
    }
    fn height(&self, source: HeightSource, [x, z]: [i32; 2]) -> Option<i32> {
        let chunk = &self.chunks[self.index(x, z)?];
        chunk
            .heightmap(source)
            .first_available(u8::try_from(x & 15).ok()?, u8::try_from(z & 15).ok()?)
    }
    fn block(&self, at: [i32; 3]) -> Option<StateId> {
        let chunk = &self.chunks[self.index(at[0], at[2])?].terrain;
        Some(cell(at).map_or(self.features.void, |index| chunk.blocks[index]))
    }
}

impl freeze::FreezeWorld for Window<'_> {}

impl OreWorld for Window<'_> {
    fn set_block(&mut self, at: [i32; 3], state: StateId) -> Result<(), ores::Error> {
        let index = self.index(at[0], at[2]).ok_or(ores::Error::Write(at))?;
        let cell = cell(at).ok_or(ores::Error::Write(at))?;
        let chunk = &mut *self.chunks[index];
        self.features
            .heights
            .replace(&mut chunk.live, &mut chunk.terrain.blocks, cell, state)
            .ok_or(ores::Error::Write(at))?;
        // None of the normal Overworld bulk ore outputs has a region
        // postprocessing target. Ordinary disk and spring writes use flag 2.
        if let Some(target) = self.features.postprocess.target(at, state, 2) {
            chunk.pending.marks.push(target);
        }
        Ok(())
    }
}
