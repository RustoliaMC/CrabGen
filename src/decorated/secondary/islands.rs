//! End islands, features and initial structure and spike entities.

use super::{
    BlockRegistry, DataPack, Dimension, Document, Error, Grid, HeightSource, Pos, Provider, Result,
    StateId, record, relevant,
};
use crate::save::entities::{self, Entity};
use crabgen_java_26_4::{
    end,
    end_city::Cities,
    end_features::{DecorationChunk, Entity as Spawn, Features},
    pieces,
};
use crabgen_nbt::Compound;
use std::collections::BTreeMap;

pub(super) struct Islands<'a> {
    terrain: &'a end::Terrain,
    features: Features<'a>,
    starts: Vec<pieces::Generated>,
}

impl<'a> Islands<'a> {
    pub(super) fn new(
        data: &DataPack,
        terrain: &'a end::Terrain,
        structures: bool,
        grid: &Grid,
    ) -> Result<Self> {
        let mut starts = Vec::new();
        if structures {
            let cities = Cities::new(data, terrain)?;
            let mut worker = terrain.worker();
            for x in grid.first[0] - 8..=grid.last[0] + 8 {
                for z in grid.first[1] - 8..=grid.last[1] + 8 {
                    let at = [x, z];
                    if at.iter().all(|v| (-1_874_999..=1_874_998).contains(v)) {
                        starts.extend(cities.generate(&mut worker, at)?);
                    }
                }
            }
        }
        Ok(Self {
            terrain,
            features: Features::new(data, terrain, structures)?,
            starts,
        })
    }
}

impl<'t> Provider for Islands<'t> {
    type Chunk = DecorationChunk;
    type Biome = end::BiomeId;
    type Worker = end::Worker<'t>;
    const DIMENSION: Dimension = Dimension::End;

    fn registry(&self) -> &BlockRegistry {
        self.terrain.blocks()
    }
    fn worker(&self) -> Self::Worker {
        self.terrain.worker()
    }
    fn prepare(&self, worker: &mut Self::Worker, at: Pos) -> Result<DecorationChunk> {
        Ok(self.features.prepare(worker.generate_terrain(at)?)?)
    }
    fn decorate(&mut self, window: [&mut DecorationChunk; 9]) -> Result<usize> {
        let starts = relevant(&self.starts, window[4].terrain().position, true);
        Ok(self.features.decorate_center(window, starts)?.len())
    }
    fn structures(&self, at: Pos, refs: bool) -> Result<Compound> {
        Ok(pieces::structures(at, relevant(&self.starts, at, refs))?)
    }
    fn blocks(chunk: &DecorationChunk) -> &[StateId] {
        &chunk.terrain().blocks
    }
    fn biome(&self, id: end::BiomeId) -> Option<&'static str> {
        self.terrain.biomes().name(id)
    }
    fn noise(worker: &mut Self::Worker, section: [i32; 3]) -> Result<[end::BiomeId; 64]> {
        Ok(worker.noise_section(section)?)
    }
    fn height(chunk: &DecorationChunk, kind: HeightSource) -> [i64; 37] {
        chunk.map(kind).packed()
    }
    fn fields<'a>(&self, chunk: &'a DecorationChunk) -> Result<record::Fields<'a, end::BiomeId>> {
        let terrain = chunk.terrain();
        let position = terrain.position;
        let structures = if chunk.structures().is_empty() {
            // Outer terrain-only neighbors have no decoration slot yet.
            self.structures(position, true)?
        } else {
            chunk.structures().clone()
        };
        Ok(record::Fields {
            position,
            blocks: &terrain.blocks,
            biomes: &terrain.biomes,
            structures,
            block_ticks: &[],
            fluid_ticks: &[],
            block_entities: chunk.block_entities(),
            marks: chunk.postprocessing(),
            maps: chunk.live(),
        })
    }
    fn residents(&self, chunk: &DecorationChunk) -> Result<Option<Document>> {
        let mut ordinals = BTreeMap::new();
        let mut entries = Vec::new();
        for &spawn in chunk.entities() {
            let count = ordinals.entry((spawn.at(), spawn.id())).or_insert(0u32);
            let uuid = entities::stable_uuid(
                self.terrain.seed(),
                Self::DIMENSION,
                spawn.at(),
                spawn.id(),
                *count,
            );
            *count = count
                .checked_add(1)
                .ok_or(Error::Incomplete("End entity count"))?;
            entries.push(match spawn {
                Spawn::Crystal { at, yaw } => Entity::end_crystal(at, yaw, uuid),
                Spawn::Elytra { at, facing } => Entity::elytra(at, facing, uuid),
                Spawn::Shulker(at) => Entity::shulker(at, uuid),
            });
        }
        Ok(entities::encode(chunk.terrain().position, entries)?)
    }
}
