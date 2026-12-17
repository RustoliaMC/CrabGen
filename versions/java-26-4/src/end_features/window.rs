//! Live End terrain, block entities and ordered requests.
use super::{Compound, Entity, Error, Features, OreWorld, Pos, StateId, end, ores};
use crate::{
    decoration::{HeightSource, PlacementContext},
    end_city_blocks::{self, Effect},
    heightmaps::{Heightmap, Heightmaps, Maps256},
    template_blocks::Effect as Template,
    template_entities,
};
use std::collections::BTreeMap;

/// Prepared End chunk. Only interior centers receive structure data.
/// Finish neighboring centers before encoding the chunk.
#[derive(Debug)]
pub struct DecorationChunk {
    pub(super) terrain: end::Chunk,
    seed: i64,
    maps: Maps256,
    marks: Vec<Pos>,
    payloads: BTreeMap<Pos, Compound>,
    entities: Vec<Entity>,
    pub(super) structures: Compound,
    pub(super) names: Vec<&'static str>,
    pub(super) visited: bool,
    #[cfg(test)]
    pub(super) trace: Vec<(String, i64)>,
}

impl DecorationChunk {
    /// Current materialized terrain, including neighboring writes.
    #[must_use]
    pub fn terrain(&self) -> &end::Chunk {
        &self.terrain
    }

    /// Four live save heightmaps with absolute bottom zero.
    #[must_use]
    pub fn live(&self) -> &Heightmaps {
        self.maps.live()
    }

    /// Original generation maps and live save maps.
    #[must_use]
    pub fn map(&self, source: HeightSource) -> &Heightmap {
        self.maps.map(source)
    }

    /// Saved structure starts and references. Empty before the center runs.
    #[must_use]
    pub fn structures(&self) -> &Compound {
        &self.structures
    }

    /// Live, normalized block entities by absolute position.
    #[must_use]
    pub fn block_entities(&self) -> &BTreeMap<Pos, Compound> {
        &self.payloads
    }

    /// Ordered spawn requests belonging to this chunk.
    #[must_use]
    pub fn entities(&self) -> &[Entity] {
        &self.entities
    }

    /// Ordered absolute post-processing positions.
    #[must_use]
    pub fn postprocessing(&self) -> &[Pos] {
        &self.marks
    }
}

impl Features<'_> {
    /// Prepare fresh unmodified End terrain from this world's worker.
    ///
    /// # Errors
    /// Rejects malformed dimensions, non-terrain states and unexpected marks.
    pub fn prepare(&self, terrain: end::Chunk) -> Result<DecorationChunk, Error> {
        let pos = terrain.position;
        if pos.iter().any(|c| !(-1_874_999..=1_874_998).contains(c))
            || terrain.blocks.len() != end::VOLUME
            || terrain.biomes.len() != end::VOLUME
            || terrain.updates.len() != end::VOLUME
            || terrain.updates.contains(&true)
            || terrain
                .blocks
                .iter()
                .any(|&b| b != self.palette.stone && b != self.palette.air)
        {
            return Err(Error::Chunk(pos));
        }
        let mut names = Vec::new();
        let mut seen = [false; 5];
        for &biome in &terrain.biomes {
            if !std::mem::replace(&mut seen[usize::from(biome.index())], true) {
                names.push(self.source.biomes().name(biome).ok_or(Error::Chunk(pos))?);
            }
        }
        Ok(DecorationChunk {
            maps: Maps256::new(&self.heights, &terrain.blocks)?,
            seed: self.source.seed(),
            terrain,
            names,
            marks: Vec::new(),
            payloads: BTreeMap::new(),
            entities: Vec::new(),
            structures: Compound::new(),
            visited: false,
            #[cfg(test)]
            trace: Vec::new(),
        })
    }
}

pub(super) struct Window<'a> {
    features: &'a Features<'a>,
    pub chunks: [&'a mut DecorationChunk; 9],
}

impl<'a> Window<'a> {
    pub(super) fn new(
        features: &'a Features<'a>,
        chunks: [&'a mut DecorationChunk; 9],
    ) -> Result<Self, Error> {
        let [x, z] = chunks[4].terrain.position;
        if chunks[4].visited {
            return Err(Error::Chunk([x, z]));
        }
        for (i, chunk) in (0_i32..).zip(&chunks) {
            if chunk.terrain.position != [x + i % 3 - 1, z + i / 3 - 1]
                || chunk.seed != features.source.seed()
            {
                return Err(Error::Chunk(chunk.terrain.position));
            }
        }
        Ok(Self { features, chunks })
    }
    pub(super) fn center(&self) -> [i32; 2] {
        self.chunks[4].terrain.position
    }

    fn index(&self, x: i32, z: i32) -> Option<usize> {
        let [cx, cz] = self.center();
        let dx = (x >> 4) - cx + 1;
        let dz = (z >> 4) - cz + 1;
        if !(0..3).contains(&dx) || !(0..3).contains(&dz) {
            return None;
        }
        usize::try_from(dx + dz * 3).ok()
    }

    pub(super) fn payload(&mut self, at: Pos, fields: Compound) -> Result<(), ores::Error> {
        let index = self.index(at[0], at[2]).ok_or(ores::Error::Write(at))?;
        if cell(at).is_some() {
            self.chunks[index].payloads.insert(at, fields);
        }
        Ok(())
    }

    pub(super) fn spawn(&mut self, entity: Entity) -> Result<(), ores::Error> {
        let at = entity.at();
        let index = self.index(at[0], at[2]).ok_or(ores::Error::Write(at))?;
        self.chunks[index].entities.push(entity);
        Ok(())
    }

    pub(super) fn city(&mut self, effect: Effect) -> Result<(), end_city_blocks::Error> {
        match effect {
            Effect::Shulker(at) => self.spawn(Entity::Shulker(at))?,
            Effect::Elytra { at, facing } => self.spawn(Entity::Elytra { at, facing })?,
            Effect::Template(Template::BlockEntity { at, state, nbt }) => {
                let fields =
                    template_entities::block(self.features.source.blocks(), at, state, Some(*nbt))?
                        .ok_or(end_city_blocks::Error::Effect(at))?;
                self.payload(at, fields)?;
            }
            Effect::Template(Template::Loot {
                at,
                table,
                loot_seed,
            }) => {
                self.payload(at, template_entities::loot(at, table, loot_seed))?;
            }
            Effect::Template(Template::Changed(_) | Template::Neighbors { .. }) => (),
            _ => return Err(end_city_blocks::Error::Field("End city effect")),
        }
        Ok(())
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
        let terrain = &self.chunks[self.index(x, z)?].terrain;
        self.features
            .source
            .biomes()
            .name(terrain.biomes[cell([x, y.clamp(0, 255), z])?])
    }
    fn height(&self, source: HeightSource, [x, z]: [i32; 2]) -> Option<i32> {
        Some(i32::from(
            self.chunks[self.index(x, z)?].maps.get(source)[column(x, z)],
        ))
    }
    fn block(&self, at: Pos) -> Option<StateId> {
        let terrain = &self.chunks[self.index(at[0], at[2])?].terrain;
        Some(cell(at).map_or(self.features.palette.void, |slot| terrain.blocks[slot]))
    }
}

impl OreWorld for Window<'_> {
    fn set_block(&mut self, at: Pos, state: StateId) -> Result<(), ores::Error> {
        let Some(slot) = cell(at) else { return Ok(()) };
        let index = self.index(at[0], at[2]).ok_or(ores::Error::Write(at))?;
        let chunk = &mut *self.chunks[index];
        let previous = chunk
            .maps
            .replace(
                &self.features.heights,
                &mut chunk.terrain.blocks,
                slot,
                state,
            )
            .ok_or(ores::Error::State(state))?;
        if previous != state && chunk.payloads.contains_key(&at) {
            let registry = self.features.source.blocks();
            let name = |id| {
                registry
                    .state(id)
                    .map(crabgen_data::blocks::BlockState::name)
            };
            if name(previous) != name(state) {
                chunk.payloads.remove(&at);
            }
        }
        if let Some(mark) = self.features.post.target(at, state, 2)
            && let Some(mark_slot) = cell(mark)
        {
            chunk.terrain.updates[mark_slot] = true;
            chunk.marks.push(mark);
        }
        Ok(())
    }
}
