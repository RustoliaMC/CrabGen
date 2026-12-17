//! Mutable decoration inputs and diagnostic placement passes over carved terrain.
//!
//! Adjacent centers share actual chunk buffers. Serialize overlapping passes
//! and wait for all writes before encoding or lighting a target.

use crate::{
    branches::{self, Branches},
    columns::{self, Columns},
    decoration::{self, HeightSource, Modifiers, PlacementContext},
    deposits::{self, Deposits},
    freeze::{self, Freeze},
    geode::{self, Geode},
    heightmaps::{self, Heightmap, Heightmaps, Kind, Rules, VOLUME},
    ice_caves::{self, IceCaves},
    icebergs::{self, Icebergs},
    lake::{self, Lake},
    lush::{self, Lush},
    magma::{self, Magma},
    multiface::{self, Multiface},
    ores::{self, OreWorld, Ores},
    piles::{self, Piles},
    postprocess,
    rooms::{self, Rooms},
    simple_blocks::{self, SimpleBlocks},
    terrain::{Chunk, Terrain},
    trees::{self, Trees},
};
use crabgen_data::{DataPack, blocks::StateId};
use crabgen_worldgen::random::{WorldgenRandom, Xoroshiro};

mod dispatch;
mod pending;
mod springs;
mod structures;
mod templates;
use pending::Pending;
pub use pending::{BlockTick, FluidTick};
pub use structures::{ChestMinecart, ElderGuardian, StructurePass};
pub use templates::TemplateMob;

#[cfg(test)]
mod flat_tests;
#[cfg(test)]
mod tests;

/// Failure building or modifying a fresh feature neighborhood.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Missing or incompatible default Superflat settings.
    #[error(transparent)]
    Flat(#[from] crate::flat::Error),
    /// A structure tile and feature pass use different generation presets.
    #[error("mismatched Superflat and noise-based decoration inputs")]
    Profile,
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
    /// The three rows of a working strip are incomplete or too short.
    #[error("expected three equal rows at least three chunks wide, received {0} chunks")]
    Rows(usize),
    /// Structure ownership or placement attempts did not match the selected world.
    #[error("structure tile seed {tile} differs from terrain seed {terrain}")]
    Seed {
        /// Seed used for the starts.
        tile: i64,
        /// Seed used for the terrain.
        terrain: i64,
    },
    /// Ocean monument placement failed.
    #[error(transparent)]
    Monument(#[from] crate::monument_blocks::Error),
    /// Stronghold placement or activation failed.
    #[error(transparent)]
    Stronghold(#[from] crate::stronghold_blocks::Error),
    /// A template or scattered structure failed.
    #[error(transparent)]
    Template(#[from] crate::template_blocks::Error),
    /// A selected feature has no implementation in this version.
    #[error("unsupported feature {id} in chunk {chunk:?}")]
    Unsupported {
        /// Configured feature name.
        id: String,
        /// Target chunk X, Z.
        chunk: [i32; 2],
    },
    /// Structure target or lookup failure.
    #[error(transparent)]
    Structure(#[from] crate::structures::Error),
    /// Mineshaft placement failed.
    #[error(transparent)]
    Mine(#[from] crate::mineshaft_blocks::Error),
    /// A speleothem or crevasse placement failed.
    #[error(transparent)]
    Caves(#[from] ice_caves::Error),
    /// A lush cave patch or root system failed.
    #[error(transparent)]
    Lush(#[from] lush::Error),
    /// A tree or fallen tree failed.
    #[error(transparent)]
    Tree(#[from] trees::Error),
    /// Multiface growth failed.
    #[error(transparent)]
    Multiface(#[from] multiface::Error),
    /// A nested placement has an unsupported terminal.
    #[error("no handler for nested feature {0}")]
    Leaf(String),
    /// A coral shape could not be placed.
    #[error(transparent)]
    Coral(#[from] crate::corals::Error),
    /// A surface rock or ice spike failed.
    #[error(transparent)]
    Outcrop(#[from] crate::outcrops::Error),
    /// A monster room failed.
    #[error(transparent)]
    Room(#[from] rooms::Error),
    /// A column placement failed.
    #[error(transparent)]
    Column(#[from] columns::Error),
    /// An iceberg or blue ice placement failed.
    #[error(transparent)]
    Ice(#[from] icebergs::Error),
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
    /// A village block pile placement failed.
    #[error(transparent)]
    Pile(#[from] piles::Error),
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

/// One scheduled structure or feature slot, including all its attempts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    /// Structure and feature indices use independent tables.
    pub kind: decoration::Kind,
    /// Index of the decoration step.
    pub step: u8,
    /// Original index within the step and kind.
    pub index: u16,
    /// Placement chain result, or whether any starts were linked to the structure slot.
    pub success: bool,
    /// Random draws through the shared wrapper during this slot.
    pub draws: i32,
}

/// Seeded, immutable rules. Reuse across overlapping centers.
#[derive(Debug)]
pub struct Features<'a> {
    source: &'a Terrain,
    flat_biome: Option<crate::biomes::BiomeId>,
    heights: Rules,
    modifiers: Modifiers,
    branches: Branches,
    piles: Piles,
    lake: Lake,
    geode: Geode,
    magma: Magma,
    simple: SimpleBlocks,
    columns: Columns,
    corals: crate::corals::Corals,
    outcrops: crate::outcrops::Outcrops,
    fossils: crate::fossils::Fossils,
    icebergs: Icebergs,
    rooms: Rooms,
    scattered: crate::scattered_blocks::ScatteredBlocks,
    springs: springs::Springs,
    caves: IceCaves,
    lush: Lush,
    trees: Trees,
    multiface: Multiface,
    ores: Ores,
    deposits: Deposits,
    freeze: Freeze,
    postprocess: postprocess::Rules,
    block_types: Box<[StateId]>,
    sulfur: StateId,
    fresh_entities: Box<[bool]>,
    void: StateId,
}

/// Reproducible feature subsets for individual parity tests.
/// Each pass adds to the previous selection. Always start with fresh
/// carved chunks. Structure slots have a separate selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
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
    /// Add direct block columns, icebergs and blue ice.
    Ocean,
    /// Add both monster room placements, including loot and spawners.
    Rooms,
    /// Add tree placements, flowers, seagrass and multiface growth.
    Vegetation,
    /// Add crevasses, speleothems, hanging vines and lush cave patches and roots.
    Caves,
    /// Run every selected feature. Reject the first missing implementation.
    /// This still requires separate structure, population and lighting work.
    AllFeatures,
}

impl<'a> Features<'a> {
    /// Bind a structure-only schedule to default Superflat. Supply chunks
    /// from [`crate::flat::Flat`] using these same terrain registry tables.
    /// Village placements can still invoke features from template pools.
    ///
    /// # Errors
    ///
    /// Rejects incompatible preset, registry or placement data.
    pub fn superflat(data: &DataPack, source: &'a Terrain) -> Result<Self, Error> {
        let flat = crate::flat::Flat::overworld(data, source.blocks(), source.biomes())?;
        let mut features = Self::new(data, source)?;
        features.flat_biome = Some(flat.biome());
        Ok(features)
    }

    /// Bind placement rules to a loaded normal Overworld.
    ///
    /// # Errors
    ///
    /// Rejects missing registry IDs or unsupported placement data.
    pub fn new(data: &DataPack, source: &'a Terrain) -> Result<Self, Error> {
        let blocks = source.blocks();
        let modifiers = Modifiers::with_blocks(data, blocks)?;
        let branches = Branches::load(data, blocks, &modifiers)?
            .with_settlement_placements(data, blocks)?
            .with_ancient_city(data, blocks)?;
        let ores = Ores::load(data, blocks)?.with_branches(blocks, &branches)?;
        Ok(Self {
            source,
            flat_biome: None,
            heights: Rules::load(data, blocks)?,
            modifiers,
            icebergs: Icebergs::load(data, blocks)?,
            rooms: Rooms::load(data, blocks)?,
            scattered: crate::scattered_blocks::ScatteredBlocks::overworld(
                data,
                blocks,
                source.seed(),
            )?,
            springs: springs::Springs::load(data, blocks, &branches)?,
            caves: IceCaves::load(data, blocks)?,
            lush: Lush::load(data, blocks, &branches)?,
            trees: Trees::load(data, blocks, &branches)?,
            multiface: Multiface::load(data, blocks)?,
            columns: Columns::load(data, blocks, &branches)?,
            corals: crate::corals::Corals::load(&branches)?,
            outcrops: crate::outcrops::Outcrops::load(data, blocks)?,
            fossils: crate::fossils::Fossils::overworld(data, blocks)?,
            simple: SimpleBlocks::load(data, blocks, &branches)?,
            geode: Geode::load(data, blocks, source.seed())?,
            magma: Magma::load(data, blocks)?,
            branches,
            piles: Piles::load(data, blocks)?,
            ores,
            lake: Lake::load(data, blocks)?,
            deposits: Deposits::load(data, blocks)?,
            freeze: Freeze::load(data, blocks)?,
            postprocess: postprocess::Rules::load(blocks)?,
            block_types: (0..=u16::MAX)
                .take(blocks.state_count())
                .map(|n| {
                    blocks
                        .state(StateId::new(n))
                        .and_then(|s| blocks.default_state(s.name()))
                        .ok_or(Error::Registry("block type"))
                })
                .collect::<Result<_, _>>()?,
            fresh_entities: (0..=u16::MAX)
                .take(blocks.state_count())
                .map(|n| {
                    blocks
                        .state(StateId::new(n))
                        .is_some_and(|s| crate::template_entities::has_default(s.name()))
                })
                .collect(),
            sulfur: blocks
                .default_state("potent_sulfur")
                .ok_or(Error::Registry("potent_sulfur"))?,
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
            if let Some(expected) = self.flat_biome {
                if id != expected {
                    return Err(Error::Chunk(terrain.position));
                }
                // Fixed plains still serves biome queries. The adjusted
                // Superflat biome contributes no decoration features.
                continue;
            }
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

    /// Decorate the inner centers of three equal, consecutive rows.
    /// Supply rows north to south, chunks west to east. The first and last
    /// column are for neighbor access. The next call can retire the northern
    /// row, retain the other two and append a new southern row. Each inner
    /// center produces a separate stream of diagnostic slot results.
    ///
    /// # Errors
    ///
    /// Rejects malformed strips and placement errors. Discard all affected
    /// chunks after an error, even when earlier centers succeeded.
    pub fn diagnostic_row(
        &self,
        rows: &mut [DecorationChunk],
        pass: Pass,
    ) -> Result<Vec<Vec<Slot>>, Error> {
        self.row_with_structures(rows, pass, None)
    }

    /// Run a row with optional structure placement interleaved by decoration step.
    /// Reuse the same structure pass through the ordered traversal.
    ///
    /// # Errors
    ///
    /// Rejects malformed rows, out-of-tile centers, seed mismatches and
    /// placement errors. Discard the affected buffers and progress on failure.
    pub fn row_with_structures(
        &self,
        rows: &mut [DecorationChunk],
        pass: Pass,
        mut structures: Option<&mut StructurePass<'_>>,
    ) -> Result<Vec<Vec<Slot>>, Error> {
        let length = rows.len();
        if length < 9 || !length.is_multiple_of(3) {
            return Err(Error::Rows(length));
        }
        let width = length / 3;
        let mut out = Vec::with_capacity(width - 2);
        for x in 0..width - 2 {
            let offsets = std::array::from_fn(|i| x + i % 3 + width * (i / 3));
            let chunks = rows
                .get_disjoint_mut(offsets)
                .map_err(|_| Error::Rows(length))?;
            out.push(self.run(chunks, pass, structures.as_deref_mut())?);
        }
        Ok(out)
    }

    /// Place every feature and the enabled structures at one center.
    /// Supply its nine terrain neighbors with X increasing fastest from
    /// the northwest. Reuse the same structure pass in placement order.
    ///
    /// # Errors
    ///
    /// Rejects misplaced neighbors, mismatched seeds and failed placement.
    /// Discard the affected chunks and structure progress on failure.
    pub fn decorate_center(
        &self,
        chunks: [&mut DecorationChunk; 9],
        structures: Option<&mut StructurePass<'_>>,
    ) -> Result<Vec<Slot>, Error> {
        self.run(chunks, Pass::AllFeatures, structures)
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
        self.run(chunks, pass, None)
    }

    fn run(
        &self,
        chunks: [&mut DecorationChunk; 9],
        pass: Pass,
        mut structures: Option<&mut StructurePass<'_>>,
    ) -> Result<Vec<Slot>, Error> {
        let mut window = Window::new(self, chunks)?;
        let center = window.center();
        let names = window
            .chunks
            .iter()
            .flat_map(|c| c.names.iter().map(String::as_str));
        let plan = self.modifiers.schedule().plan(
            self.source.seed(),
            center,
            names,
            structures.is_some(),
        )?;
        let mut random = WorldgenRandom::new(Xoroshiro::new(0));
        let mut slots = Vec::new();
        for entry in plan.entries() {
            if entry.kind == decoration::Kind::Structure {
                if let Some(rules) = structures.as_deref_mut()
                    && let Some(slot) = rules.place(&mut window, entry, &mut random)?
                {
                    slots.push(slot);
                }
                continue;
            }
            let id = self
                .modifiers
                .configured_id(entry.id)
                .ok_or(Error::Registry("placed feature"))?;
            let Some(handler) = self.handler(id, pass) else {
                if pass == Pass::AllFeatures {
                    return Err(Error::Unsupported {
                        id: id.to_owned(),
                        chunk: center,
                    });
                }
                continue;
            };
            let before = random.count();
            let success = self.modifiers.visit(
                entry,
                center,
                &mut random,
                &mut window,
                |world, feature, at, stream| self.place(world, handler, feature, at, stream),
            )?;
            slots.push(Slot {
                kind: entry.kind,
                step: entry.step,
                index: entry.index,
                success,
                draws: random.count().wrapping_sub(before),
            });
        }
        Ok(slots)
    }
}

impl Features<'_> {
    /// Place the optional initial bonus chest once after spawn selection.
    /// Pass nine decorated chunks in X-fast order, centered on the spawn
    /// chunk. A torch may replace a block in an adjacent chunk.
    ///
    /// # Errors
    ///
    /// Rejects malformed windows, mismatched spawn coordinates or invalid
    /// registry inputs. A failed write may leave earlier updates applied.
    pub fn place_bonus(
        &self,
        chest: &crate::bonus::BonusChest,
        chunks: [&mut DecorationChunk; 9],
        spawn: [i32; 3],
        stream: &mut impl crabgen_worldgen::random::RandomSource,
    ) -> Result<Option<crate::bonus::Placed>, crate::bonus::Error> {
        let mut world = Window::new(self, chunks)?;
        let center = world.center();
        if center != [spawn[0] >> 4, spawn[2] >> 4] {
            return Err(crate::bonus::Error::Spawn(spawn));
        }
        chest.place(&mut world, center, stream, |world, at, seed| {
            let entity = crate::template_entities::loot(at, crate::bonus::LOOT, seed);
            world.chunks[4].pending.entities.insert(at, entity);
        })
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
            if chunk.names.is_empty() != features.flat_biome.is_some() {
                return Err(Error::Profile);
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
        self.write(at, state, 2)
    }
}

impl Window<'_> {
    fn write(&mut self, at: [i32; 3], state: StateId, flags: u8) -> Result<(), ores::Error> {
        let index = self.index(at[0], at[2]).ok_or(ores::Error::Write(at))?;
        let cell = cell(at).ok_or(ores::Error::Write(at))?;
        let chunk = &mut *self.chunks[index];
        let old = chunk.terrain.blocks[cell];
        self.features
            .heights
            .replace(&mut chunk.live, &mut chunk.terrain.blocks, cell, state)
            .ok_or(ores::Error::Write(at))?;
        // Heightmap replacement validated both state IDs. Preserve a
        // block entity across property changes of the same block type.
        let types = &self.features.block_types;
        let block = types[usize::from(state.get())];
        if block != types[usize::from(old.get())] {
            chunk.pending.entities.remove(&at);
            if block == self.features.sulfur
                && let Some(tag) = lake::potent_sulfur(self.features.source.blocks(), at, state)
            {
                chunk.pending.entities.insert(at, tag);
            } else if self.features.fresh_entities[usize::from(state.get())] {
                let tag =
                    crate::template_entities::block(self.features.source.blocks(), at, state, None)
                        .map_err(|_| ores::Error::Write(at))?
                        .ok_or(ores::Error::Write(at))?;
                chunk.pending.entities.insert(at, tag);
            }
        }
        if let Some(target) = self
            .features
            .postprocess
            .target(at, state, i32::from(flags))
        {
            chunk.pending.marks.push(target);
        }
        Ok(())
    }
}
