//! Exclusive 3 x 3 view of fresh terrain. WG heights stay fixed.
use super::{
    BTreeMap, BlockTick, Chunk, Compound, Error, Features, Fluid, FluidTick, Pos, StateId, VOLUME,
    ores,
};
use crate::{
    decoration::{HeightSource, PlacementContext},
    heightmaps::Maps256,
    ores::OreWorld,
};

/// Nether chunk and ordered pending work. All positions use absolute coordinates.
#[derive(Debug)]
pub struct DecorationChunk {
    terrain: Chunk,
    seed: i64,
    pub(super) names: Vec<&'static str>,
    maps: Maps256,
    marks: Vec<Pos>,
    fluids: Vec<FluidTick>,
    ticks: Vec<BlockTick>,
    entities: BTreeMap<Pos, Compound>,
}

impl DecorationChunk {
    /// Current block states and zoomed biomes.
    #[must_use]
    pub fn terrain(&self) -> &Chunk {
        &self.terrain
    }

    /// Post-processing marks, retaining duplicate positions in request order.
    #[must_use]
    pub fn post_processing(&self) -> &[Pos] {
        &self.marks
    }

    /// Ordered pending fluid updates.
    #[must_use]
    pub fn fluid_ticks(&self) -> &[FluidTick] {
        &self.fluids
    }

    /// Ordered pending block updates.
    #[must_use]
    pub fn block_ticks(&self) -> &[BlockTick] {
        &self.ticks
    }

    /// Live block entities indexed by block position.
    #[must_use]
    pub fn block_entities(&self) -> &BTreeMap<Pos, Compound> {
        &self.entities
    }

    /// The four heightmaps as of the most recent placement.
    #[must_use]
    pub fn live(&self) -> &crate::heightmaps::Heightmaps {
        self.maps.live()
    }

    /// One frozen or live heightmap, suitable for packing.
    #[must_use]
    pub fn map(&self, source: HeightSource) -> &crate::heightmaps::Heightmap {
        self.maps.map(source)
    }

    /// First available absolute Y for each column, X varying fastest.
    #[must_use]
    pub fn heightmap(&self, source: HeightSource) -> &[u16; 256] {
        self.maps.get(source)
    }
}

impl Features<'_> {
    /// Own one fresh terrain chunk, snapshot the two generation heightmaps
    /// and rebuild the pending marks in terrain traversal order.
    ///
    /// # Errors
    ///
    /// Rejects invalid coordinates, arrays or block IDs.
    pub fn prepare(&self, terrain: Chunk) -> Result<DecorationChunk, Error> {
        let pos = terrain.position;
        if pos.iter().any(|p| !(-1_874_999..=1_874_998).contains(p))
            || terrain.blocks.len() != VOLUME
            || terrain.updates.len() != VOLUME
            || terrain.biomes.len() != VOLUME
        {
            return Err(Error::Chunk(pos));
        }
        let maps = Maps256::new(&self.heights, &terrain.blocks)?;
        let mut seen = [false; 5];
        let mut names = Vec::new();
        let mut marks = Vec::new();
        for x in 0..16 {
            for z in 0..16 {
                let column = (x + z * 16_i32).cast_unsigned() as usize;
                for y in (0..256_u16).rev() {
                    let slot = column + usize::from(y) * 256;
                    let id = terrain.biomes[slot];
                    if !std::mem::replace(&mut seen[usize::from(id.index())], true) {
                        names.push(self.source.biomes().name(id).ok_or(Error::Chunk(pos))?);
                    }
                    if terrain.updates[slot] {
                        marks.push([pos[0] * 16 + x, i32::from(y), pos[1] * 16 + z]);
                    }
                }
            }
        }
        Ok(DecorationChunk {
            terrain,
            seed: self.source.seed(),
            names,
            maps,
            marks,
            fluids: Vec::new(),
            ticks: Vec::new(),
            entities: BTreeMap::new(),
        })
    }
}

/// Exclusive live neighborhood during a structure or feature callback.
#[derive(Debug)]
pub struct Window<'a> {
    features: &'a Features<'a>,
    pub(super) chunks: [&'a mut DecorationChunk; 9],
}

impl<'a> Window<'a> {
    pub(super) fn new(
        features: &'a Features<'a>,
        chunks: [&'a mut DecorationChunk; 9],
    ) -> Result<Self, Error> {
        let [x, z] = chunks[4].terrain.position;
        for (i, chunk) in (0..).zip(&chunks) {
            let expected = [x + i % 3 - 1, z + i / 3 - 1];
            if chunk.terrain.position != expected || chunk.seed != features.source.seed() {
                return Err(Error::Chunk(chunk.terrain.position));
            }
        }
        Ok(Self { features, chunks })
    }

    /// Absolute center chunk being decorated.
    #[must_use]
    pub fn center(&self) -> [i32; 2] {
        self.chunks[4].terrain.position
    }

    fn index(&self, x: i32, z: i32) -> Option<usize> {
        let [cx, cz] = self.center();
        let dx = (x >> 4) - cx + 1;
        let dz = (z >> 4) - cz + 1;
        if !(0..3).contains(&dx) || !(0..3).contains(&dz) {
            return None;
        }
        usize::try_from(dx + 3 * dz).ok()
    }

    fn chunk_mut(&mut self, at: Pos) -> Result<&mut DecorationChunk, ores::Error> {
        let i = self.index(at[0], at[2]).ok_or(ores::Error::Write(at))?;
        Ok(self.chunks[i])
    }

    /// Append an explicit post-processing mark at the requested coordinate.
    ///
    /// # Errors
    ///
    /// Rejects missing neighbor chunks or positions outside the build height.
    pub fn mark(&mut self, at: Pos) -> Result<(), ores::Error> {
        let slot = cell(at).ok_or(ores::Error::Write(at))?;
        let chunk = self.chunk_mut(at)?;
        chunk.marks.push(at);
        chunk.terrain.updates[slot] = true;
        Ok(())
    }

    /// Schedule the first lava tick at this position. Protochunks retain delay zero.
    ///
    /// # Errors
    ///
    /// Rejects a missing destination chunk.
    pub fn schedule_lava(&mut self, at: Pos) -> Result<(), ores::Error> {
        let pending = &mut self.chunk_mut(at)?.fluids;
        if !pending
            .iter()
            .any(|tick| tick.at == at && tick.fluid == Fluid::Lava)
        {
            pending.push(FluidTick {
                at,
                fluid: Fluid::Lava,
                delay: 0,
            });
        }
        Ok(())
    }

    /// Schedule the first tick for this position and block type, with delay zero.
    ///
    /// # Errors
    ///
    /// Rejects unknown states and missing destination chunks.
    pub fn schedule_block(&mut self, at: Pos, state: StateId) -> Result<(), ores::Error> {
        let registry = self.features.source.blocks();
        let block = registry
            .state(state)
            .and_then(|entry| registry.default_state(entry.name()))
            .ok_or(ores::Error::Write(at))?;
        let pending = &mut self.chunk_mut(at)?.ticks;
        if !pending
            .iter()
            .any(|tick| tick.at == at && tick.block == block)
        {
            pending.push(BlockTick {
                at,
                block,
                delay: 0,
            });
        }
        Ok(())
    }

    /// Insert or replace a normalized block entity payload.
    ///
    /// # Errors
    ///
    /// Rejects missing chunks or invalid heights.
    pub fn set_block_entity(&mut self, at: Pos, payload: Compound) -> Result<(), ores::Error> {
        cell(at).ok_or(ores::Error::Write(at))?;
        self.chunk_mut(at)?.entities.insert(at, payload);
        Ok(())
    }

    /// Read an entity saved by an earlier placement.
    #[must_use]
    pub fn block_entity(&self, at: Pos) -> Option<&Compound> {
        self.chunks[self.index(at[0], at[2])?].entities.get(&at)
    }
}

fn column(x: i32, z: i32) -> usize {
    ((x & 15) + 16 * (z & 15)).cast_unsigned() as usize
}
fn cell([x, y, z]: Pos) -> Option<usize> {
    (0..256)
        .contains(&y)
        .then(|| column(x, z) + 256 * (y.cast_unsigned() as usize))
}

impl PlacementContext for Window<'_> {
    fn biome(&self, [x, y, z]: Pos) -> Option<&str> {
        let chunk = &self.chunks[self.index(x, z)?].terrain;
        self.features
            .source
            .biomes()
            .name(chunk.biomes[cell([x, y.clamp(0, 255), z])?])
    }
    fn height(&self, source: HeightSource, [x, z]: [i32; 2]) -> Option<i32> {
        let chunk = &self.chunks[self.index(x, z)?];
        Some(i32::from(chunk.heightmap(source)[column(x, z)]))
    }
    fn block(&self, at: Pos) -> Option<StateId> {
        let chunk = &self.chunks[self.index(at[0], at[2])?].terrain;
        Some(cell(at).map_or(self.features.void, |slot| chunk.blocks[slot]))
    }
}

impl Window<'_> {
    pub(super) fn ore(
        &mut self,
        id: &str,
        at: Pos,
        random: &mut super::Random,
    ) -> Result<bool, Error> {
        let rules = &self.features.ores;
        Ok(rules.place(&mut Section(self), id, at, random)?)
    }

    fn replace(&mut self, at: Pos, state: StateId) -> Result<(), ores::Error> {
        let slot = cell(at).ok_or(ores::Error::Write(at))?;
        let index = self.index(at[0], at[2]).ok_or(ores::Error::Write(at))?;
        let chunk = &mut *self.chunks[index];
        let rules = &self.features.heights;
        let old = chunk
            .maps
            .replace(rules, &mut chunk.terrain.blocks, slot, state)
            .ok_or(ores::Error::Write(at))?;
        if old != state && !chunk.entities.is_empty() {
            let registry = self.features.source.blocks();
            if registry
                .state(old)
                .map(crabgen_data::blocks::BlockState::name)
                != registry
                    .state(state)
                    .map(crabgen_data::blocks::BlockState::name)
            {
                chunk.entities.remove(&at);
            }
        }
        Ok(())
    }
}

impl OreWorld for Window<'_> {
    fn set_block(&mut self, at: Pos, state: StateId) -> Result<(), ores::Error> {
        self.replace(at, state)?;
        if let Some(target) = self.features.post.target(at, state, 2)
            && target[1] < 256
        {
            self.mark(target)?;
        }
        Ok(())
    }
}

// OreFeature writes directly to a chunk section. The region's generic
// post-processing rules would otherwise mark every soul sand and magma ore.
struct Section<'a, 'b>(&'a mut Window<'b>);

impl PlacementContext for Section<'_, '_> {
    fn biome(&self, at: Pos) -> Option<&str> {
        self.0.biome(at)
    }
    fn height(&self, source: HeightSource, at: [i32; 2]) -> Option<i32> {
        self.0.height(source, at)
    }
    fn block(&self, at: Pos) -> Option<StateId> {
        self.0.block(at)
    }
}

impl OreWorld for Section<'_, '_> {
    fn set_block(&mut self, at: Pos, state: StateId) -> Result<(), ores::Error> {
        self.0.replace(at, state)
    }
}
